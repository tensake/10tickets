use super::*;

impl Request<'_, '_> {
    pub(super) fn search(&self) -> Result<Value> {
        let project = optional_id(self.args, "project_id")?;
        if let Some(project) = project {
            self.access(project, false)?;
        }
        let q = string(self.args, "query", 240, true)?.trim();
        let kind = string(self.args, "kind", 24, false)?;
        let exclude_inbox = boolean(self.args, "exclude_inbox", false)?;
        let exclude_docs = boolean(self.args, "exclude_docs_and_discussions", false)?;
        if !matches!(
            kind,
            "" | "ticket" | "inbox" | "document" | "comment" | "discussion"
        ) {
            return Err(Error::bad("Unknown content kind"));
        }
        let (cursor, limit) = self.page()?;
        // Quote inputs as data, not user-controlled FTS5 expressions. Use literal
        // substrings for short fragments (including punctuation) or unsegmented CJK.
        let parts = q
            .split_whitespace()
            .filter(|s| s.chars().any(char::is_alphanumeric))
            .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
            .collect::<Vec<_>>();
        if parts.len() > 24 {
            return Err(Error::bad("Too many search terms"));
        }
        let literal = q.chars().count() < 3
            || parts.is_empty()
            || q.chars().any(|ch| {
                matches!(ch as u32,
            0x3000..=0x30ff|0x3400..=0x9fff|0xf900..=0xfaff|0xff66..=0xff9f|0x20000..=0x323af)
            });
        let (join, filter, snippet) = if literal {
            (
                "",
                "(instr(lower(s.title),lower(?1))>0 OR instr(lower(s.body),lower(?1))>0)",
                "substr(s.body,max(1,instr(lower(s.body),lower(?1))-48),180)",
            )
        } else {
            (
                "JOIN search_fts ON search_fts.rowid=s.id",
                "search_fts MATCH ?1",
                "substr(snippet(search_fts,1,'','','…',20),1,180)",
            )
        };
        let query = if literal {
            q.to_string()
        } else {
            parts.join(" AND ")
        };
        // The explicit project scope was authorized above, inside this same
        // transaction. Otherwise filter against every current membership.
        // Order by the FTS virtual table's rowid so SQLite need not sort all
        // matching rows before it can apply this page's limit.
        let visibility = if project.is_some() {
            "s.project_id=?3"
        } else {
            "EXISTS(SELECT 1 FROM project_visibility v WHERE v.project_id=s.project_id AND v.user_id=?2)"
        };
        let order = if literal { "s.id" } else { "search_fts.rowid" };
        let sql=format!("SELECT s.id,s.kind,s.entity_id,s.project_id,substr(s.title,1,240),{snippet},
                c.ticket_id,c.discussion_id FROM search_content s {join}
            LEFT JOIN comments c ON s.kind='comment' AND c.id=s.entity_id
            WHERE {filter} AND {visibility} AND (?4='' OR s.kind=?4) AND (NOT ?7 OR s.kind!='inbox')
                AND (NOT ?8 OR (s.kind NOT IN ('document','discussion') AND c.discussion_id IS NULL))
                AND {order}<?5 AND (s.kind!='comment'
                    OR EXISTS(SELECT 1 FROM tickets t WHERE t.id=c.ticket_id AND t.archived=0)
                    OR EXISTS(SELECT 1 FROM discussions d WHERE d.id=c.discussion_id AND d.archived=0))
            ORDER BY {order} DESC LIMIT ?6");
        let mut stmt = self.tx.prepare_cached(&sql)?;
        let items=stmt.query_map(params![query,self.actor.user_id,project,kind,cursor,limit+1,exclude_inbox,exclude_docs],|r|Ok(json!({
            "_cursor":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"id":r.get::<_,i64>(2)?,
            "project_id":r.get::<_,i64>(3)?,"title":r.get::<_,String>(4)?,"snippet":r.get::<_,String>(5)?,
            "ticket_id":r.get::<_,Option<i64>>(6)?,"discussion_id":r.get::<_,Option<i64>>(7)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(page(items, limit, "_cursor"))
    }
}
