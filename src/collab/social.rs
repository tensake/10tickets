use super::*;
use std::collections::BTreeSet;

pub fn ticket_mentions(
    tx: &Transaction<'_>,
    actor: &Actor,
    project: i64,
    ticket: i64,
    body: &str,
    previous: &str,
) -> Result<()> {
    let req = Request {
        tx,
        actor,
        args: &Value::Null,
    };
    req.notify_mentions(project, "ticket", ticket, body, previous, None)
}

// Usernames follow auth::username. Avoid treating an email address as a mention.
fn mentioned(body: &str) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for (offset, _) in body.match_indices('@') {
        if body[..offset]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '@'))
        {
            continue;
        }
        let name = body[offset + 1..]
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '.' | '-'))
            .next()
            .unwrap_or("")
            .trim_end_matches('.');
        if (2..=48).contains(&name.len()) {
            names.insert(name.to_ascii_lowercase());
            if names.len() > 64 {
                return Err(Error::bad("Too many mentions"));
            }
        }
    }
    Ok(names)
}

impl Request<'_, '_> {
    pub(super) fn notify_mentions(
        &self,
        project: i64,
        entity: &str,
        target: i64,
        body: &str,
        previous: &str,
        mut reply: Option<i64>,
    ) -> Result<()> {
        let before = mentioned(previous)?;
        let next = mentioned(body)?;
        let mut find = self.tx.prepare_cached(
            "SELECT u.id FROM users u JOIN project_visibility v ON u.id=v.user_id
            WHERE u.username=? AND v.project_id=?",
        )?;
        for name in next.difference(&before) {
            let recipient: Option<i64> = find
                .query_row(params![name, project], |r| r.get(0))
                .optional()?;
            if let Some(recipient) = recipient {
                self.notify(project, entity, target, "mention", recipient)?;
                if reply == Some(recipient) {
                    reply = None;
                }
            }
        }
        if let Some(recipient) = reply {
            self.notify(project, entity, target, "reply", recipient)?;
        }
        Ok(())
    }

    fn notify(
        &self,
        project: i64,
        entity: &str,
        target: i64,
        kind: &str,
        recipient: i64,
    ) -> Result<()> {
        let a = self.actor;
        if a.user_id != recipient {
            self.tx.execute("INSERT INTO notifications(project_id,recipient_id,user_id,username,token_id,badge,entity,entity_id,kind,created_at)
                SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10 FROM project_visibility WHERE project_id=?1 AND user_id=?2",
                params![project,recipient,a.user_id,a.username,a.token_id,a.badge,entity,target,kind,now()])?;
        }
        Ok(())
    }

    pub(super) fn reactions(&self, comment: i64) -> Result<Value> {
        let mut stmt=self.tx.prepare_cached("SELECT emoji,count(*),max(user_id=?1) FROM reactions WHERE comment_id=?2 GROUP BY emoji ORDER BY emoji")?;
        let values=stmt.query_map([self.actor.user_id,comment],|r|Ok(json!({
            "emoji":r.get::<_,String>(0)?,"count":r.get::<_,i64>(1)?,"mine":r.get::<_,bool>(2)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(values))
    }

    pub(super) fn react(&self) -> Result<Value> {
        let comment = id(self.args, "comment_id")?;
        let (project, author) = self.tx.query_row(
            "SELECT project_id,author_id FROM comments WHERE id=? AND archived=0",
            [comment],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        self.access(project, true)?;
        let a = self.actor;
        let emoji = string(self.args, "emoji", 24, true)?;
        if !matches!(emoji, "👍" | "👎" | "❤️" | "🎉" | "😄" | "🚀" | "👀" | "✅")
        {
            return Err(Error::bad("Unsupported reaction"));
        }
        let active = self.args["active"]
            .as_bool()
            .ok_or_else(|| Error::bad("Expected active flag"))?;
        let changed = if active {
            self.tx.execute(
                "INSERT INTO reactions(comment_id,user_id,emoji,token_id,badge,created_at)
                   VALUES(?,?,?,?,?,?) ON CONFLICT(comment_id,user_id,emoji) DO NOTHING",
                params![comment, a.user_id, emoji, a.token_id, a.badge, now()],
            )?
        } else {
            self.tx.execute(
                "DELETE FROM reactions WHERE comment_id=? AND user_id=? AND emoji=?",
                params![comment, a.user_id, emoji],
            )?
        };
        if changed > 0 {
            if active {
                self.notify(project, "comment", comment, "reaction", author)?;
            }
            emit(
                self.tx,
                a,
                project,
                "comment",
                comment,
                "reaction",
                &json!({"emoji":emoji,"active":active}),
            )?;
        }
        Ok(json!({"id":comment,"reactions":self.reactions(comment)?}))
    }

    pub(super) fn notifications(&self) -> Result<Value> {
        let (cursor, limit) = self.page()?;
        let project = optional_id(self.args, "project_id")?;
        if let Some(project) = project {
            self.access(project, false)?;
        }
        let unread = boolean(self.args, "unread_only", false)?;
        let exclude_inbox = boolean(self.args, "exclude_inbox", false)?;
        let exclude_docs = boolean(self.args, "exclude_docs_and_discussions", false)?;
        let mut stmt=self.tx.prepare_cached(
            "SELECT n.id,n.project_id,n.user_id,n.username,n.token_id,n.badge,n.entity,n.entity_id,n.kind,n.created_at,n.read_at IS NOT NULL,
                c.ticket_id,c.discussion_id,p.key,
                coalesce(nullif(i.title,''),substr(i.text,1,160),t.title,b.title,d.title,'')
             FROM notifications n JOIN project_visibility v ON v.project_id=n.project_id AND v.user_id=n.recipient_id
             JOIN projects p ON p.id=n.project_id
             LEFT JOIN inbox i ON n.entity='inbox' AND i.project_id=n.project_id AND i.id=n.entity_id
             LEFT JOIN comments c ON c.project_id=n.project_id AND n.entity='comment' AND n.entity_id=c.id
             LEFT JOIN tickets t ON t.project_id=n.project_id AND t.id=CASE WHEN n.entity='ticket' THEN n.entity_id ELSE c.ticket_id END
             LEFT JOIN discussions b ON b.project_id=n.project_id AND b.id=CASE WHEN n.entity='discussion' THEN n.entity_id ELSE c.discussion_id END
             LEFT JOIN documents d ON n.entity='document' AND d.project_id=n.project_id AND d.id=n.entity_id
             WHERE n.recipient_id=?1 AND (?2 IS NULL OR n.project_id=?2) AND (?3=0 OR n.read_at IS NULL)
                AND (NOT ?6 OR n.kind!='inbox')
                AND (NOT ?7 OR (n.entity NOT IN ('document','discussion') AND c.discussion_id IS NULL))
                AND n.id<?4 ORDER BY n.id DESC LIMIT ?5")?;
        let items=stmt.query_map(params![self.actor.user_id,project,unread,cursor,limit+1,exclude_inbox,exclude_docs],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"project_id":r.get::<_,i64>(1)?,"user_id":r.get::<_,i64>(2)?,
            "username":r.get::<_,String>(3)?,"token_id":r.get::<_,Option<i64>>(4)?,"badge":r.get::<_,Option<String>>(5)?,
            "entity":r.get::<_,String>(6)?,"entity_id":r.get::<_,i64>(7)?,"kind":r.get::<_,String>(8)?,
            "created_at":r.get::<_,i64>(9)?,"read":r.get::<_,bool>(10)?,"ticket_id":r.get::<_,Option<i64>>(11)?,
            "discussion_id":r.get::<_,Option<i64>>(12)?,
            "project_key":r.get::<_,String>(13)?,"title":r.get::<_,String>(14)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(page(items, limit, "id"))
    }

    pub(super) fn mark_all_read(&self) -> Result<Value> {
        if !self.actor.writable {
            return Err(Error::forbidden());
        }
        let exclude_inbox = boolean(self.args, "exclude_inbox", false)?;
        let exclude_docs = boolean(self.args, "exclude_docs_and_discussions", false)?;
        let count = self.tx.execute(
            "UPDATE notifications SET read_at=?1 WHERE recipient_id=?2 AND read_at IS NULL
            AND (NOT ?3 OR kind!='inbox')
            AND (NOT ?4 OR (entity NOT IN ('document','discussion') AND
                (entity!='comment' OR NOT EXISTS(SELECT 1 FROM comments c WHERE c.id=notifications.entity_id AND c.discussion_id IS NOT NULL))))
            AND project_id IN (SELECT project_id FROM project_visibility WHERE user_id=?2)",
            params![now(), self.actor.user_id, exclude_inbox, exclude_docs],
        )?;
        Ok(json!({"marked":count}))
    }

    pub(super) fn mark_read(&self) -> Result<Value> {
        let note = id(self.args, "notification_id")?;
        let project = self.tx.query_row(
            "SELECT project_id FROM notifications WHERE id=? AND recipient_id=?",
            [note, self.actor.user_id],
            |r| r.get(0),
        )?;
        self.access(project, false)?;
        if !self.actor.writable {
            return Err(Error::forbidden());
        }
        // Read status is personal, not a project-visible activity.
        self.tx.execute(
            "UPDATE notifications SET read_at=? WHERE id=? AND read_at IS NULL",
            [now(), note],
        )?;
        Ok(json!({"id":note,"read":true}))
    }
}
