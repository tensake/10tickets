use super::*;
use rusqlite::types::Value as Param;

// Parameter values never become part of this SQL. Lists select only the light
// summary fields; checks use the same projection as the readiness indicator.
const SUMMARY:&str = "SELECT t.id,t.project_id,t.key,t.title,t.status,s.category,t.type,t.priority,
 t.assignee_id,t.labels,t.parent_id,t.milestone_id,t.estimate,t.due_at,t.revision,t.archived,t.created_at,t.updated_at,
 c.actor,c.expires_at,c.files,EXISTS(SELECT 1 FROM ticket_links l JOIN tickets b ON l.other_id=b.id
 JOIN ticket_states bs ON bs.project_id=b.project_id AND bs.name=b.status
 WHERE l.ticket_id=t.id AND l.kind='blocked_by' AND bs.category NOT IN ('done','cancelled')) AS has_blockers
 FROM tickets t JOIN ticket_states s ON s.project_id=t.project_id AND s.name=t.status
 LEFT JOIN claims c ON c.entity='ticket' AND c.entity_id=t.id
";

fn summary(r: &rusqlite::Row<'_>, at: i64) -> rusqlite::Result<Value> {
    let i = |n: usize| r.get::<_, i64>(n);
    let s = |n: usize| r.get::<_, String>(n);
    let opt = |n: usize| r.get::<_, Option<i64>>(n);
    let claim = if let Some(exp) = opt(19)? {
        json!({"actor":column(r,18)?,"expires_at":exp,"stale":exp<=at,"files":column(r,20)?})
    } else {
        Value::Null
    };
    let category = s(5)?;
    let archived = i(15)? != 0;
    let reason = if archived {
        "archived"
    } else if i(21)? != 0 || category == "blocked" {
        "blocked"
    } else if claim["stale"] == false {
        "claimed"
    } else if category != "ready" {
        "not_ready"
    } else {
        "ready"
    };
    Ok(json!({
        "id":i(0)?,"project_id":i(1)?,"key":s(2)?,"title":s(3)?,"status":s(4)?,"category":category,
        "type":s(6)?,"priority":i(7)?,"assignee_id":opt(8)?,"labels":column(r,9)?,"parent_id":opt(10)?,
        "milestone_id":opt(11)?,"estimate":opt(12)?,"due_at":opt(13)?,"revision":i(14)?,
        "archived":archived,"created_at":i(16)?,"updated_at":i(17)?,"claim":claim,
        "available":reason=="ready","availability_reason":reason,
    }))
}

// json_each accepts either one numeric project ID or a server-resolved array.
pub(super) fn list(
    tx: &Tx<'_>,
    actor: &Actor,
    projects: &str,
    v: &Value,
    ready: bool,
) -> Result<Value> {
    let (limit, offset) = page(v)?;
    let at = now();
    let mut sql = String::from(SUMMARY);
    let mut values: Vec<Param> = vec![projects.to_owned().into()];
    sql.push_str(" WHERE t.project_id IN (SELECT value FROM json_each(?)) AND t.archived=?");
    values.push((flag(v, "archived")? as i64).into());
    for (key, col) in [
        ("status", "t.status"),
        ("type", "t.type"),
        ("category", "s.category"),
    ] {
        if v.get(key).is_some() {
            sql.push_str(&format!(" AND {col}=?"));
            values.push(text(v, key, 100)?.to_owned().into());
        }
    }
    for key in ["priority", "assignee_id", "milestone_id", "parent_id"] {
        if v.get(key).is_some() {
            sql.push_str(&format!(" AND t.{key} IS ?"));
            values.push(if v[key].is_null() {
                Param::Null
            } else {
                required_int(v, key)?.into()
            });
        }
    }
    if flag(v, "exclude_done")? {
        sql.push_str(" AND s.category!='done'");
    }
    if flag(v, "mine")? {
        // Revision one records the original creator even after edits or imports.
        sql.push_str(" AND (t.assignee_id=? OR (c.expires_at>? AND json_extract(c.actor,'$.user_id')=?)
                OR EXISTS (SELECT 1 FROM ticket_revisions r WHERE r.ticket_id=t.id AND r.revision=1 AND json_extract(r.actor,'$.user_id')=?))");
        let uid = actor.user_id;
        values.extend([uid.into(), at.into(), uid.into(), uid.into()]);
    }
    if flag(v, "claimed")? {
        sql.push_str(" AND c.expires_at>?");
        values.push(at.into());
    }
    if flag(v, "current")? {
        sql.push_str(" AND s.category NOT IN ('done','cancelled') AND t.type!='Idea'");
    }
    // Skills are ordinary project labels rather than a second taxonomy.
    for key in ["label", "skill"] {
        if v.get(key).is_some() {
            sql.push_str(" AND EXISTS(SELECT 1 FROM json_each(t.labels) WHERE value=?)");
            values.push(nonempty(v, key, 80)?.to_owned().into());
        }
    }
    if v.get("max_minutes").is_some() {
        let max = required_int(v, "max_minutes")?;
        if max < 0 {
            return Err(Error::bad("Invalid max_minutes"));
        }
        sql.push_str(" AND t.estimate<=?");
        values.push(max.into());
    }
    if v.get("blocked").is_some() {
        sql.push_str(" AND (has_blockers OR s.category='blocked')=?");
        values.push((flag(v, "blocked")? as i64).into());
    }
    if let Some(q) = v.get("q") {
        let q = q
            .as_str()
            .filter(|q| q.len() <= 512)
            .ok_or_else(|| Error::bad("Invalid query"))?;
        sql.push_str(" AND instr(lower(t.title || char(10) || t.key || char(10) || t.description),lower(?))>0");
        values.push(q.to_owned().into());
    }
    if ready || v.get("available").is_some() {
        sql.push_str(" AND (t.archived=0 AND s.category='ready' AND NOT has_blockers AND COALESCE(c.expires_at,0)<=?)=?");
        values.push(at.into());
        values.push(((ready || flag(v, "available")?) as i64).into());
    }
    if ready && !strings(v, "files", 64, 512)?.is_empty() {
        sql.push_str(" AND NOT EXISTS(SELECT 1 FROM claims fc JOIN json_each(fc.files) fs JOIN json_each(?) input ON fs.value=input.value WHERE fc.project_id=t.project_id AND fc.expires_at>?)");
        values.push(v["files"].to_string().into());
        values.push(at.into());
    }
    sql.push_str(" ORDER BY ");
    sql.push_str(match if ready{"priority"}else{opt_text(v,"sort",32)?}{
            ""|"newest"=>"t.id DESC","oldest"=>"t.id",
            "priority"=>"t.priority DESC,t.milestone_id IS NULL,COALESCE((SELECT due_at FROM milestones m WHERE m.id=t.milestone_id),9223372036854775807),t.milestone_id,(SELECT COUNT(*) FROM ticket_links l WHERE l.other_id=t.id AND l.kind='blocked_by') DESC,t.id",
            "title"=>"t.title COLLATE NOCASE,t.id","updated"=>"t.updated_at DESC,t.id DESC",
            _=>return Err(Error::bad("Unsupported sort field"))
        });
    sql.push_str(" LIMIT ? OFFSET ?");
    values.push((limit + 1).into());
    values.push(offset.into());
    let mut stmt = tx.prepare_cached(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(&values), |r| summary(r, at))?;
    paged(rows.map(|r| r.map_err(Error::from)), limit, offset)
}

impl Context<'_, '_> {
    pub(super) fn list_tickets(&self, v: &Value, ready: bool) -> Result<Value> {
        list(self.tx, self.actor, &self.project.to_string(), v, ready)
    }
    pub(super) fn summary(&self, id: i64) -> Result<Value> {
        let at = now();
        self.tx
            .prepare_cached(&format!("{SUMMARY} WHERE t.project_id=? AND t.id=?"))?
            .query_row([self.project, id], |r| summary(r, at))
            .optional()?
            .ok_or_else(missing)
    }

    fn fields(&self, id: i64) -> Result<Value> {
        self.tx.query_row("SELECT title,description,status,type,priority,assignee_id,parent_id,milestone_id,
        estimate,due_at,labels,criteria,links FROM tickets WHERE id=? AND project_id=?",[id,self.project],|r|{
            let opt=|n:usize|r.get::<_,Option<i64>>(n);
            let s=|n:usize|r.get::<_,String>(n);
            Ok(json!({"title":s(0)?,"description":s(1)?,"status":s(2)?,"type":s(3)?,"priority":opt(4)?,
                "assignee_id":opt(5)?,"parent_id":opt(6)?,"milestone_id":opt(7)?,"estimate":opt(8)?,"due_at":opt(9)?,
                "labels":column(r,10)?,"criteria":column(r,11)?,"links":column(r,12)?}))
        }).optional()?.ok_or_else(missing)
    }

    pub(super) fn ticket(&self, id: i64) -> Result<Value> {
        let mut t = self.summary(id)?;
        let fields = self.fields(id)?;
        for k in ["description", "criteria", "links"] {
            t[k] = fields[k].clone();
        }
        t["allowed_transitions"]=json!(self.tx.prepare_cached("SELECT tr.dst FROM ticket_transitions tr JOIN ticket_states s ON tr.dst=s.name AND s.project_id=tr.project_id WHERE tr.project_id=? AND tr.src=? ORDER BY s.position,tr.dst")?.query_map(params![self.project,t["status"].as_str()],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
        for (key, query) in [
            (
                "children",
                "SELECT id FROM tickets WHERE parent_id=? AND archived=0 ORDER BY id LIMIT 200",
            ),
            (
                "blocked_by",
                "SELECT other_id FROM ticket_links WHERE ticket_id=? AND kind='blocked_by' ORDER BY other_id LIMIT 200",
            ),
            (
                "blocks",
                "SELECT ticket_id FROM ticket_links WHERE other_id=? AND kind='blocked_by' ORDER BY ticket_id LIMIT 200",
            ),
            (
                "related",
                "SELECT other_id FROM ticket_links WHERE ticket_id=?1 AND kind='related' UNION SELECT ticket_id FROM ticket_links WHERE other_id=?1 AND kind='related' LIMIT 200",
            ),
            (
                "duplicate",
                "SELECT other_id FROM ticket_links WHERE ticket_id=? AND kind='duplicate' ORDER BY other_id LIMIT 200",
            ),
            (
                "duplicates",
                "SELECT ticket_id FROM ticket_links WHERE other_id=? AND kind='duplicate' ORDER BY ticket_id LIMIT 200",
            ),
            (
                "source_ids",
                "SELECT inbox_id FROM inbox_tickets WHERE ticket_id=? ORDER BY inbox_id DESC LIMIT 200",
            ),
        ] {
            t[key] = json!(ids(self.tx, query, id)?);
        }
        let mut reports = self.list_reports(id, &json!({"limit":10}))?;
        t["reports"] = reports["items"].take();
        t["reports_cursor"] = reports["next_cursor"].take();
        t["actor"] = self
            .tx
            .query_row(
                "SELECT actor FROM ticket_revisions WHERE ticket_id=? AND revision=1",
                [id],
                |r| column(r, 0),
            )
            .optional()?
            .unwrap_or(Value::Null);
        t["github_links"] = json!(crate::github::ticket_links(self.tx, id)?);
        Ok(t)
    }

    pub(super) fn history(&self, id: i64, v: &Value) -> Result<Value> {
        let (limit, offset) = page(v)?;
        let mut stmt = self.tx.prepare_cached(
            "SELECT revision,actor,action,snapshot,created_at FROM ticket_revisions
             WHERE ticket_id=? ORDER BY revision DESC LIMIT ? OFFSET ?",
        )?;
        let rows=stmt.query_map([id,limit+1,offset],|r|Ok(json!({
            "revision":r.get::<_,i64>(0)?, "actor":column(r,1)?,
            "action":r.get::<_,String>(2)?, "snapshot":column(r,3)?, "created_at":r.get::<_,i64>(4)?
        })))?;
        paged(rows.map(|r| r.map_err(Error::from)), limit, offset)
    }

    pub(super) fn record(&self, id: i64, rev: i64, action: &str, extra: &Value) -> Result<()> {
        let mut fields = self.fields(id)?;
        fields["relations"] = self.tx.query_row(
            "SELECT json_group_array(json_object('kind',kind,'other_id',other_id))
             FROM ticket_links WHERE ticket_id=?",
            [id],
            |r| column(r, 0),
        )?;
        self.tx.execute("INSERT INTO ticket_revisions(ticket_id,revision,actor,action,snapshot,created_at) VALUES(?,?,?,?,?,?)",
            params![id,rev,who(self.actor).to_string(),action,fields.to_string(),now()])?;
        self.event(
            "ticket",
            id,
            action,
            &json!({"revision":rev,"status":fields["status"],"detail":extra}),
        )
    }

    fn merged(&self, v: &Value, old: Option<i64>) -> Result<Value> {
        let mut f = if let Some(id) = old {
            self.fields(id)?
        } else {
            let initial: String = self.tx.query_row(
                "SELECT name FROM ticket_states WHERE project_id=? AND initial=1",
                [self.project],
                |r| r.get(0),
            )?;
            json!({"title":"","description":"","type":"Task","status":initial,"priority":2,"labels":[],"criteria":[],"links":[]})
        };
        let previous_assignee = f["assignee_id"].as_i64();
        for key in [
            "title",
            "description",
            "status",
            "type",
            "priority",
            "assignee_id",
            "parent_id",
            "milestone_id",
            "due_at",
            "estimate",
            "labels",
            "criteria",
            "links",
        ] {
            if let Some(val) = v.get(key) {
                f[key] = val.clone();
            }
        }
        nonempty(&f, "title", 512)?;
        text(&f, "description", 32768)?;
        if !(0..=4).contains(&required_int(&f, "priority")?) {
            return Err(Error::bad("Priority must be 0 to 4"));
        }
        for key in [
            "assignee_id",
            "parent_id",
            "milestone_id",
            "due_at",
            "estimate",
        ] {
            if !f[key].is_null() && required_int(&f, key)? < 0 {
                return Err(Error::bad(format!("Invalid {key}")));
            }
        }
        strings(&f, "labels", 32, 80)?;
        strings(&f, "links", 16, 1024)?;
        f["criteria"] = validate_criteria(&f)?;
        if let Some(parent) = f["parent_id"].as_i64() {
            self.require_ticket(parent)?;
            if let Some(id) = old {
                let cycle:bool=self.tx.query_row("WITH RECURSIVE path(id) AS (VALUES(?) UNION SELECT t.parent_id FROM path JOIN tickets t ON t.id=path.id WHERE t.parent_id IS NOT NULL) SELECT EXISTS(SELECT 1 FROM path WHERE id=?)",[parent,id],|r|r.get(0))?;
                if cycle {
                    return Err(Error::bad("Parent cycle"));
                }
            }
        }
        if let Some(m) = f["milestone_id"].as_i64()
            && !self.tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM milestones WHERE project_id=? AND id=?)",
                [self.project, m],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(missing());
        }
        // An existing assignment is historical data, not a grant. If access
        // changes, unrelated edits must still work; fresh assignments always
        // require current project visibility, including during a restore.
        if let Some(uid) = f["assignee_id"].as_i64()
            && Some(uid) != previous_assignee
            && !self.tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_visibility WHERE user_id=? AND project_id=?)",
                [uid, self.project],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(Error::bad("Assignee has no project access"));
        }
        let kind = nonempty(&f, "type", 100)?;
        let state = nonempty(&f, "status", 100)?;
        let valid:bool=self.tx.query_row("SELECT EXISTS(SELECT 1 FROM ticket_states s JOIN ticket_types k ON s.project_id=k.project_id WHERE s.project_id=? AND s.name=? AND k.name=?)",params![self.project,state,kind],|r|r.get(0))?;
        if !valid {
            return Err(Error::bad("Unknown project status or type"));
        }
        Ok(f)
    }

    pub(super) fn require_ticket(&self, id: i64) -> Result<()> {
        if !self.tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM tickets WHERE project_id=? AND id=?)",
            [self.project, id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(missing());
        }
        Ok(())
    }

    pub(super) fn create_ticket(&self, v: &Value) -> Result<Value> {
        reject_identity(v)?;
        let f = self.merged(v, None)?;
        let (seq,key):(i64,String)=self.tx.query_row("UPDATE ticket_sequence SET last_seq=last_seq+1 WHERE project_id=? RETURNING last_seq,(SELECT key FROM projects WHERE id=?) || '-' || last_seq",[self.project,self.project],|r|Ok((r.get(0)?,r.get(1)?)))?;
        let at = now();
        let id:i64=self.tx.query_row("INSERT INTO tickets(project_id,seq,key,title,description,status,type,priority,assignee_id,parent_id,milestone_id,due_at,estimate,labels,criteria,links,created_at,updated_at)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?) RETURNING id",params![self.project,seq,key,f["title"].as_str(),f["description"].as_str(),f["status"].as_str(),f["type"].as_str(),f["priority"].as_i64(),
        f["assignee_id"].as_i64(),f["parent_id"].as_i64(),f["milestone_id"].as_i64(),f["due_at"].as_i64(),f["estimate"].as_i64(),f["labels"].to_string(),f["criteria"].to_string(),f["links"].to_string(),at,at],|r|r.get(0))?;
        self.record(id, 1, "create_ticket", &Value::Null)?;
        crate::collab::ticket_mentions(
            self.tx,
            self.actor,
            self.project,
            id,
            text(&f, "description", 32768)?,
            "",
        )?;
        self.ticket(id)
    }

    pub(super) fn edit_ticket(&self, id: i64, v: &Value, op: &str) -> Result<Value> {
        reject_identity(v)?;
        let old = self.summary(id)?;
        let rev = required_int(&old, "revision")?;
        revision(v, rev)?;
        self.ensure_lease("ticket", id, v, false)?;
        if old["archived"] == true && op != "restore_ticket" {
            return Err(transition());
        }
        if op == "transition_ticket" {
            nonempty(v, "status", 100)?;
        }
        let replacement;
        let changes = match op {
            "restore_ticket" if v.get("revision").is_some() => {
                replacement = self
                    .tx
                    .query_row(
                        "SELECT snapshot FROM ticket_revisions WHERE ticket_id=? AND revision=?",
                        [id, required_int(v, "revision")?],
                        |r| column(r, 0),
                    )
                    .optional()?
                    .ok_or_else(missing)?;
                &replacement
            }
            "archive_ticket" | "restore_ticket" | "link_tickets" => &Value::Null,
            _ => v,
        };
        let f = self.merged(changes, Some(id))?;
        if let Some(new) = changes.get("description").and_then(Value::as_str) {
            let previous: String =
                self.tx
                    .query_row("SELECT description FROM tickets WHERE id=?", [id], |r| {
                        r.get(0)
                    })?;
            if previous != new {
                crate::collab::ticket_mentions(
                    self.tx,
                    self.actor,
                    self.project,
                    id,
                    new,
                    &previous,
                )?;
            }
        }
        let mut detail = Value::Null;
        if op == "restore_ticket" && changes.get("relations").is_some() {
            // Only outgoing links are part of the edited ticket's revision.
            // Re-run cycle checks because the rest of the graph may have changed.
            self.tx
                .execute("DELETE FROM ticket_links WHERE ticket_id=?", [id])?;
            for edge in array(changes, "relations", 200)? {
                self.link(
                    id,
                    required_int(edge, "other_id")?,
                    nonempty(edge, "kind", 40)?,
                    false,
                )?;
            }
            detail = json!({"restored_revision":v["revision"]});
        }
        if op == "link_tickets" {
            let other = required_int(v, "other_id")?;
            let kind = nonempty(v, "kind", 40)?;
            let remove = flag(v, "remove")?;
            self.link(id, other, kind, remove)?;
            detail = json!({"other_id":other,"kind":kind,"remove":remove});
        }
        let changed_status = old["status"] != f["status"];
        if changed_status {
            let valid:bool=self.tx.query_row("SELECT EXISTS(SELECT 1 FROM ticket_transitions WHERE project_id=? AND src=? AND dst=?)",params![self.project,old["status"].as_str(),f["status"].as_str()],|r|r.get(0))?;
            if !valid {
                return Err(transition());
            }
        }
        let n=self.tx.execute("UPDATE tickets SET title=?,description=?,status=?,type=?,priority=?,assignee_id=?,parent_id=?,milestone_id=?,due_at=?,estimate=?,labels=?,criteria=?,links=?,archived=?,revision=revision+1,updated_at=? WHERE id=? AND revision=?",
        params![f["title"].as_str(),f["description"].as_str(),f["status"].as_str(),f["type"].as_str(),f["priority"].as_i64(),
        f["assignee_id"].as_i64(),f["parent_id"].as_i64(),f["milestone_id"].as_i64(),f["due_at"].as_i64(),f["estimate"].as_i64(),
        f["labels"].to_string(),f["criteria"].to_string(),f["links"].to_string(),op=="archive_ticket",now(),id,rev])?;
        if n != 1 {
            return Err(Error::new("stale_revision", "This ticket has changed"));
        }
        if op == "archive_ticket"
            || matches!(op, "submit_work" | "complete_ticket")
            || (changed_status && self.is_closed(id)?)
        {
            self.clear_lease("ticket", id)?;
        }
        self.record(id, rev + 1, op, &detail)?;
        self.ticket(id)
    }
    fn is_closed(&self, id: i64) -> Result<bool> {
        Ok(self.tx.query_row("SELECT s.category IN ('done','cancelled') FROM tickets t JOIN ticket_states s ON s.name=t.status AND s.project_id=t.project_id WHERE t.id=?",[id],|r|r.get(0))?)
    }

    fn link(&self, id: i64, other: i64, kind: &str, remove: bool) -> Result<()> {
        self.require_ticket(other)?;
        if other == id || !matches!(kind, "related" | "duplicate" | "blocked_by") {
            return Err(Error::bad("Invalid ticket link"));
        }
        if remove {
            self.tx.execute(
                "DELETE FROM ticket_links WHERE ticket_id=? AND other_id=? AND kind=?",
                params![id, other, kind],
            )?;
            return Ok(());
        }
        if self.tx.query_row(
            "SELECT count(*) FROM ticket_links WHERE ticket_id=?",
            [id],
            |r| r.get::<_, i64>(0),
        )? >= 200
        {
            return Err(Error::bad("Maximum 200 outgoing links per ticket"));
        }
        if kind == "blocked_by" {
            let cycle:bool=self.tx.query_row("WITH RECURSIVE path(id) AS (VALUES(?) UNION SELECT l.other_id FROM path JOIN ticket_links l ON l.ticket_id=path.id WHERE l.kind='blocked_by') SELECT EXISTS(SELECT 1 FROM path WHERE id=?)",[other,id],|r|r.get(0))?;
            if cycle {
                return Err(Error::bad("Blocking dependency cycle"));
            }
        }
        self.tx.execute("INSERT OR IGNORE INTO ticket_links(project_id,ticket_id,other_id,kind) VALUES(?,?,?,?)",params![self.project,id,other,kind])?;
        Ok(())
    }
}

pub(super) fn validate_criteria(v: &Value) -> Result<Value> {
    let mut result = Vec::new();
    for x in array(v, "criteria", 64)? {
        if let Some(s) = x.as_str() {
            if s.trim().is_empty() || s.len() > 512 || s.contains('\0') {
                return Err(Error::bad("Invalid criterion"));
            }
            result.push(json!({"text":s,"met":false,"evidence":""}));
        } else {
            result.push(json!({"text":nonempty(x,"text",512)?,"met":flag(x,"met")?,"evidence":opt_text(x,"evidence",1024)?}));
        }
    }
    Ok(Value::Array(result))
}
