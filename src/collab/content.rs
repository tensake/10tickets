use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entity {
    Document,
    Discussion,
    Comment,
}

impl Entity {
    pub(super) fn from_args(args: &Value) -> Result<Self> {
        let mut found = None;
        for entity in [Self::Document, Self::Discussion, Self::Comment] {
            if optional_id(args, entity.key())?.is_some() && found.replace(entity).is_some() {
                return Err(Error::bad("Expected one revision target"));
            }
        }
        found.ok_or_else(|| Error::bad("Expected document_id, discussion_id or comment_id"))
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Discussion => "discussion",
            Self::Comment => "comment",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Document => "document_id",
            Self::Discussion => "discussion_id",
            Self::Comment => "comment_id",
        }
    }
    fn table(self) -> &'static str {
        match self {
            Self::Document => "documents",
            Self::Discussion => "discussions",
            Self::Comment => "comments",
        }
    }

    // The projection and table are always constants. Never interpolate caller input.
    fn select(self, list: bool) -> String {
        let columns = match self {
            Self::Document => "c.title,c.kind,c.parent_id,NULL,NULL",
            Self::Discussion => "c.title,'discussion',NULL,NULL,NULL",
            Self::Comment => "NULL,'comment',c.parent_id,c.ticket_id,c.discussion_id",
        };
        let body = if list && self != Self::Comment {
            "''"
        } else {
            "c.body"
        };
        format!(
            "SELECT c.id,c.project_id,c.author_id,u.username,c.token_id,c.badge,
            c.revision,c.archived,c.created_at,c.updated_at,{body},{columns}
            FROM {} c JOIN users u ON u.id=c.author_id",
            self.table()
        )
    }
}

// Only editable data is versioned. An old version cannot overwrite the actor,
// immutable discussion/ticket binding, or revision counter of the current head.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    body: String,
    title: Option<String>,
    kind: String,
    parent_id: Option<i64>,
    archived: bool,
}

#[derive(Serialize)]
struct Entry {
    id: i64,
    project_id: i64,
    author_id: i64,
    username: String,
    token_id: Option<i64>,
    badge: Option<String>,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    ticket_id: Option<i64>,
    discussion_id: Option<i64>,
    #[serde(flatten)]
    data: Snapshot,
}

impl Entry {
    fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            author_id: row.get(2)?,
            username: row.get(3)?,
            token_id: row.get(4)?,
            badge: row.get(5)?,
            revision: row.get(6)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
            ticket_id: row.get(14)?,
            discussion_id: row.get(15)?,
            data: Snapshot {
                archived: row.get(7)?,
                body: row.get(10)?,
                title: row.get(11)?,
                kind: row.get(12)?,
                parent_id: row.get(13)?,
            },
        })
    }
}

struct Thread {
    project: i64,
    ticket: Option<i64>,
    discussion: Option<i64>,
}

impl Request<'_, '_> {
    fn thread(&self, write: bool) -> Result<Thread> {
        let ticket = optional_id(self.args, "ticket_id")?;
        let discussion = optional_id(self.args, "discussion_id")?;
        let (sql, target) = match (ticket, discussion) {
            (Some(t), None) => ("SELECT project_id,archived FROM tickets WHERE id=?", t),
            (None, Some(d)) => ("SELECT project_id,archived FROM discussions WHERE id=?", d),
            _ => return Err(Error::bad("Expected ticket_id or discussion_id")),
        };
        let (project, archived) = self
            .tx
            .query_row(sql, [target], |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)))?;
        self.access(project, write)?;
        if write && archived {
            return Err(Error::bad("Restore the thread before replying"));
        }
        Ok(Thread {
            project,
            ticket,
            discussion,
        })
    }

    fn entry(&self, entity: Entity, target: i64, write: bool) -> Result<Entry> {
        let entry = self.tx.query_row(
            &format!("{} WHERE c.id=?1", entity.select(false)),
            [target],
            Entry::row,
        )?;
        let role = self.access(entry.project_id, write)?;
        if write
            && entity != Entity::Document
            && entry.author_id != self.actor.user_id
            && !matches!(role.as_str(), "owner" | "admin")
        {
            return Err(Error::forbidden());
        }
        Ok(entry)
    }

    fn present(&self, entity: Entity, row: &Entry, list: bool) -> Result<Value> {
        let mut value = serde_json::to_value(row)?;
        if list
            && entity != Entity::Comment
            && let Some(obj) = value.as_object_mut()
        {
            obj.remove("body");
        }
        if entity == Entity::Comment {
            value["reactions"] = self.reactions(row.id)?;
        }
        if entity == Entity::Document && !list {
            for (name, field, other) in [
                ("backlinks", "target_id", "source_id"),
                ("links", "source_id", "target_id"),
            ] {
                let mut stmt = self.tx.prepare_cached(&format!(
                    "SELECT d.id,d.title FROM document_links l JOIN documents d ON d.id=l.{other}
                     WHERE l.{field}=? AND d.project_id=? AND d.archived=0 ORDER BY d.id LIMIT 100"
                ))?;
                value[name] = Value::Array(
                    stmt.query_map([row.id, row.project_id], |r| {
                        Ok(json!({"id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?}))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?,
                );
            }
        }
        Ok(value)
    }

    pub(super) fn get(&self, entity: Entity) -> Result<Value> {
        let row = self.entry(entity, id(self.args, entity.key())?, false)?;
        self.present(entity, &row, false)
    }

    pub(super) fn list(&self, entity: Entity) -> Result<Value> {
        let (cursor, mut limit) = self.page()?;
        let archived = boolean(self.args, "archived", false)?;
        let (project, filter, value) = match entity {
            Entity::Comment => {
                limit = limit.min(30);
                let thread = self.thread(false)?;
                if let Some(t) = thread.ticket {
                    (thread.project, "c.ticket_id=?5", t.to_string())
                } else {
                    (
                        thread.project,
                        "c.discussion_id=?5",
                        id(self.args, "discussion_id")?.to_string(),
                    )
                }
            }
            _ => {
                let project = id(self.args, "project_id")?;
                self.access(project, false)?;
                let kind = string(self.args, "kind", 32, false)?;
                if !matches!(kind, "" | "page" | "decision" | "instructions") {
                    return Err(Error::bad("Invalid document kind"));
                }
                (
                    project,
                    if entity == Entity::Document {
                        "(?5='' OR c.kind=?5)"
                    } else {
                        "?5=''"
                    },
                    kind.to_owned(),
                )
            }
        };
        let sql = format!(
            "{} WHERE c.project_id=?1 AND c.archived=?2 AND c.id<?3 AND {filter} ORDER BY c.id DESC LIMIT ?4",
            entity.select(true)
        );
        let mut stmt = self.tx.prepare_cached(&sql)?;
        let rows = stmt.query_map(
            params![project, archived, cursor, limit + 1, value],
            Entry::row,
        )?;
        let mut items = Vec::new();
        for row in rows {
            items.push(self.present(entity, &row?, true)?);
        }
        Ok(page(items, limit, "id"))
    }

    fn check_parent(&self, project: i64, current: Option<i64>, parent: Option<i64>) -> Result<()> {
        let Some(parent) = parent else { return Ok(()) };
        let valid: bool = self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE project_id=? AND id=? AND archived=0)",
            [project, parent],
            |r| r.get(0),
        )?;
        if !valid {
            return Err(Error::bad("Invalid parent document"));
        }
        if let Some(current) = current {
            let cycle:bool=self.tx.query_row(
                "WITH RECURSIVE ancestors(id,parent) AS (
                    SELECT id,parent_id FROM documents WHERE id=?1 AND project_id=?2
                    UNION SELECT d.id,d.parent_id FROM documents d JOIN ancestors a ON d.id=a.parent WHERE d.project_id=?2
                 ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id=?3)",[parent,project,current],|r|r.get(0))?;
            if cycle {
                return Err(Error::bad("Parent would create a document cycle"));
            }
        }
        Ok(())
    }

    pub(super) fn create(&self, entity: Entity, decision: bool) -> Result<Value> {
        let s = self.actor;
        let args = self.args;
        let timestamp = now();
        let mut reply = None;
        match entity {
            Entity::Document | Entity::Discussion => {
                let project = id(args, "project_id")?;
                self.access(project, true)?;
                let title = string(args, "title", 400, true)?;
                if entity == Entity::Document {
                    let body = string(args, "body", 131072, false)?;
                    let kind = if decision {
                        "decision"
                    } else {
                        match string(args, "kind", 32, false)? {
                            "" | "page" => "page",
                            k @ ("decision" | "instructions") => k,
                            _ => return Err(Error::bad("Invalid document kind")),
                        }
                    };
                    let parent = optional_id(args, "parent_id")?;
                    self.check_parent(project, None, parent)?;
                    self.tx.execute(
                        "INSERT INTO documents(project_id,author_id,token_id,badge,title,body,kind,parent_id,created_at,updated_at)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                        params![project,s.user_id,s.token_id,s.badge,title,body,kind,parent,timestamp])?;
                } else {
                    let body = string(args, "body", 32768, true)?;
                    self.tx.execute(
                        "INSERT INTO discussions(project_id,author_id,token_id,badge,title,body,created_at,updated_at)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
                        params![project,s.user_id,s.token_id,s.badge,title,body,timestamp])?;
                }
            }
            Entity::Comment => {
                let Thread {
                    project,
                    ticket,
                    discussion,
                } = self.thread(true)?;
                let body = string(args, "body", 8192, true)?;
                let parent = optional_id(args, "parent_id")?;
                if let Some(parent) = parent {
                    reply=Some(self.tx.query_row(
                        "SELECT author_id FROM comments WHERE id=? AND project_id=? AND ticket_id IS ?
                            AND discussion_id IS ? AND archived=0",
                        params![parent,project,ticket,discussion],|r|r.get(0))
                        .optional()?.ok_or_else(||Error::bad("Invalid comment parent"))?);
                } else if let Some(d) = discussion {
                    reply = Some(self.tx.query_row(
                        "SELECT author_id FROM discussions WHERE id=?",
                        [d],
                        |r| r.get(0),
                    )?);
                }
                self.tx.execute(
                    "INSERT INTO comments(project_id,ticket_id,discussion_id,parent_id,author_id,token_id,badge,body,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
                    params![project,ticket,discussion,parent,s.user_id,s.token_id,s.badge,body,timestamp])?;
            }
        }
        let row = self.entry(entity, self.tx.last_insert_rowid(), false)?;
        self.record(entity, row, "created", reply, "")
    }

    pub(super) fn edit(&self, entity: Entity, restore: bool) -> Result<Value> {
        let args = self.args;
        let target = id(args, entity.key())?;
        let mut entry = self.entry(entity, target, true)?;
        if id(args, "expected_revision")? != entry.revision {
            return Err(Error::new(
                "stale_revision",
                format!("Current revision is {}", entry.revision),
            ));
        }
        let old = entry.data;
        let mut data = if restore {
            let snapshot:String=self.tx.query_row(
                "SELECT snapshot FROM content_revisions WHERE project_id=? AND entity=? AND entity_id=? AND revision=?",
                params![entry.project_id,entity.name(),target,id(args,"revision")?],|r|r.get(0))?;
            serde_json::from_str::<Snapshot>(&snapshot)?
        } else {
            if !["title", "parent_id", "body", "archived", "kind"]
                .iter()
                .any(|f| args.get(f).is_some())
            {
                return Err(Error::bad("No edit provided"));
            }
            if entity != Entity::Document
                && (args.get("parent_id").is_some() || args.get("kind").is_some())
                || entity == Entity::Comment && args.get("title").is_some()
            {
                return Err(Error::bad("Unsupported edit"));
            }
            let body = if args.get("body").is_some() {
                let max = match entity {
                    Entity::Document => 131072,
                    Entity::Discussion => 32768,
                    Entity::Comment => 8192,
                };
                string(args, "body", max, entity != Entity::Document)?.to_owned()
            } else {
                old.body.clone()
            };
            let title = if args.get("title").is_some() {
                Some(string(args, "title", 400, true)?.to_owned())
            } else {
                old.title.clone()
            };
            Snapshot {
                body,
                title,
                kind: if args.get("kind").is_some() {
                    match string(args, "kind", 32, true)? {
                        k @ ("page" | "decision" | "instructions") => k.to_owned(),
                        _ => return Err(Error::bad("Invalid document kind")),
                    }
                } else {
                    old.kind.clone()
                },
                parent_id: old.parent_id,
                archived: boolean(args, "archived", old.archived)?,
            }
        };
        if !restore && entity == Entity::Document && args.get("parent_id").is_some() {
            data.parent_id = optional_id(args, "parent_id")?;
        }
        entry.updated_at = now();
        let action = if restore {
            "restored"
        } else if !old.archived && data.archived {
            "archived"
        } else if old.archived && !data.archived {
            "unarchived"
        } else {
            "updated"
        };
        let n = match entity {
            Entity::Document => {
                if data.parent_id != old.parent_id {
                    self.check_parent(entry.project_id, Some(target), data.parent_id)?;
                }
                self.tx.execute(
                    "UPDATE documents SET title=?,body=?,kind=?,parent_id=?,archived=?,revision=revision+1,updated_at=?
                     WHERE id=? AND revision=?",
                    params![data.title, data.body, data.kind, data.parent_id, data.archived, entry.updated_at, target, entry.revision],
                )?
            }
            Entity::Discussion => self.tx.execute(
                "UPDATE discussions SET title=?,body=?,archived=?,revision=revision+1,updated_at=?
                 WHERE id=? AND revision=?",
                params![
                    data.title,
                    data.body,
                    data.archived,
                    entry.updated_at,
                    target,
                    entry.revision
                ],
            )?,
            Entity::Comment => self.tx.execute(
                "UPDATE comments SET body=?,archived=?,revision=revision+1,updated_at=?
                 WHERE id=? AND revision=?",
                params![
                    data.body,
                    data.archived,
                    entry.updated_at,
                    target,
                    entry.revision
                ],
            )?,
        };
        if n != 1 {
            return Err(Error::new("stale_revision", "Revision changed"));
        }
        entry.data = data;
        entry.revision += 1;
        self.record(entity, entry, action, None, &old.body)
    }

    fn record(
        &self,
        entity: Entity,
        row: Entry,
        action: &str,
        reply: Option<i64>,
        old_body: &str,
    ) -> Result<Value> {
        let actor = self.actor;
        let project = row.project_id;
        self.tx.execute("INSERT INTO content_revisions(project_id,entity,entity_id,revision,user_id,username,token_id,badge,action,snapshot,created_at)
            VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![project,entity.name(),row.id,row.revision,actor.user_id,actor.username,actor.token_id,
            actor.badge,action,serde_json::to_string(&row.data)?,row.updated_at])?;
        if entity == Entity::Document {
            self.tx
                .execute("DELETE FROM document_links WHERE source_id=?", [row.id])?;
            let mut refs = BTreeSet::new();
            for piece in row.data.body.split("[[doc:").skip(1) {
                if let Some((digits, _)) = piece.split_once("]]")
                    && let Ok(target) = digits.parse::<i64>()
                    && target > 0
                    && target != row.id
                {
                    refs.insert(target);
                    if refs.len() > 100 {
                        return Err(Error::bad("Too many references"));
                    }
                }
            }
            // Unknown and cross-project targets stay literal text. No data about their existence is returned.
            for target in refs {
                self.tx.execute(
                    "INSERT INTO document_links(project_id,source_id,target_id)
                    SELECT ?1,?2,id FROM documents WHERE project_id=?1 AND id=?3",
                    [project, row.id, target],
                )?;
            }
        }
        if !row.data.archived {
            self.notify_mentions(
                project,
                entity.name(),
                row.id,
                &row.data.body,
                old_body,
                reply,
            )?;
        }
        emit(
            self.tx,
            actor,
            project,
            entity.name(),
            row.id,
            action,
            &json!({"revision":row.revision,"archived":row.data.archived,"ticket_id":row.ticket_id,"discussion_id":row.discussion_id}),
        )?;
        self.present(entity, &row, false)
    }

    pub(super) fn revisions(&self, list: bool) -> Result<Value> {
        let entity = Entity::from_args(self.args)?;
        let target = id(self.args, entity.key())?;
        let entry = self.entry(entity, target, false)?;
        let (cursor, limit) = if list {
            self.page()?
        } else {
            (id(self.args, "revision")?, 1)
        };
        let sql = if list {
            "SELECT revision,action,user_id,username,token_id,badge,created_at,NULL FROM content_revisions
             WHERE project_id=?1 AND entity=?2 AND entity_id=?3 AND revision<?4 ORDER BY revision DESC LIMIT ?5"
        } else {
            "SELECT revision,action,user_id,username,token_id,badge,created_at,snapshot FROM content_revisions
             WHERE project_id=?1 AND entity=?2 AND entity_id=?3 AND revision=?4 LIMIT ?5"
        };
        let mut stmt = self.tx.prepare_cached(sql)?;
        let mut rows = stmt.query(params![
            entry.project_id,
            entity.name(),
            target,
            cursor,
            limit + 1
        ])?;
        let mut items = Vec::new();
        while let Some(r) = rows.next()? {
            let mut item = json!({"revision":r.get::<_,i64>(0)?,"action":r.get::<_,String>(1)?,
                "user_id":r.get::<_,i64>(2)?,"username":r.get::<_,String>(3)?,"token_id":r.get::<_,Option<i64>>(4)?,
                "badge":r.get::<_,Option<String>>(5)?,"created_at":r.get::<_,i64>(6)?});
            if !list {
                item["snapshot"] = serde_json::from_str(&r.get::<_, String>(7)?)?;
                return Ok(item);
            }
            items.push(item);
        }
        if !list {
            return Err(missing());
        }
        Ok(page(items, limit, "revision"))
    }
}
