//! The Inbox only records an external harness's decisions. Source text and
//! attribution are immutable, even when processing is retried or restored.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Context<'_, '_> {
    pub(super) fn create_inbox(&self, v: &Value) -> Result<Value> {
        let at = now();
        let item:i64=self.tx.query_row("INSERT INTO inbox(project_id,title,text,actor,created_at,updated_at) VALUES(?,?,?,?,?,?) RETURNING id",
            params![self.project,opt_text(v,"title",512)?,nonempty(v,"text",65536)?,who(self.actor).to_string(),at,at],|r|r.get(0))?;
        self.tx.execute("INSERT INTO notifications(project_id,recipient_id,user_id,username,token_id,badge,entity,entity_id,kind,created_at)
            SELECT ?1,user_id,?2,?3,?4,?5,'inbox',?6,'inbox',?7 FROM project_visibility WHERE project_id=?1 AND user_id!=?2",
            params![self.project,self.actor.user_id,self.actor.username,self.actor.token_id,self.actor.badge,item,at])?;
        self.event("inbox", item, "create_inbox_item", &json!({"revision":1}))?;
        self.inbox(item)
    }

    pub(super) fn inbox(&self, id: i64) -> Result<Value> {
        let mut out=self.tx.prepare_cached("SELECT i.title,i.text,i.actor,i.status,i.revision,i.notes,i.created_at,i.updated_at,c.actor,c.expires_at
            FROM inbox i LEFT JOIN claims c ON c.entity='inbox' AND c.entity_id=i.id WHERE i.project_id=? AND i.id=?")?
            .query_row([self.project,id],|r|{
                let s=|i:usize|r.get::<_,String>(i);
                let n=|i:usize|r.get::<_,i64>(i);
                let claim=if let Some(until)=r.get::<_,Option<i64>>(9)?{json!({"actor":column(r,8)?,"expires_at":until,"stale":until<=now(),"files":[]})}else{Value::Null};
                Ok(json!({"id":id,"project_id":self.project,"title":s(0)?,"text":s(1)?,"actor":column(r,2)?,"status":s(3)?,
                    "revision":n(4)?,"notes":s(5)?,"created_at":n(6)?,"updated_at":n(7)?,"claim":claim}))
            }).optional()?.ok_or_else(missing)?;
        out["linked_ticket_ids"] = json!(ids(
            self.tx,
            "SELECT ticket_id FROM inbox_tickets WHERE inbox_id=? ORDER BY ticket_id",
            id
        )?);
        Ok(out)
    }

    pub(super) fn list_inbox(&self, v: &Value) -> Result<Value> {
        let (limit, offset) = page(v)?;
        let status = opt_text(v, "status", 20)?;
        if !matches!(
            status,
            "" | "unprocessed" | "processing" | "processed" | "archived"
        ) {
            return Err(Error::bad("Unknown Inbox status"));
        }
        let mut stmt=self.tx.prepare_cached("SELECT id FROM inbox WHERE project_id=?1 AND ((?2='' AND status!='archived') OR status=?2) ORDER BY id DESC LIMIT ?3 OFFSET ?4")?;
        let rows = stmt.query_map(params![self.project, status, limit + 1, offset], |r| {
            r.get::<_, i64>(0)
        })?;
        paged(rows.map(|id| self.inbox(id?)), limit, offset)
    }

    pub(super) fn change_inbox(&self, id: i64, v: &Value, op: &str) -> Result<Value> {
        let item = self.inbox(id)?;
        let rev = required_int(&item, "revision")?;
        let state = nonempty(&item, "status", 20)?;
        if !matches!(op, "claim_inbox_item" | "release_inbox_item")
            || v.get("expected_revision").is_some()
        {
            revision(v, rev)?;
        }
        let mut created = Vec::new();
        let status = match op {
            "claim_inbox_item" if matches!(state, "unprocessed" | "processing") => {
                let mut lease = self.acquire("inbox", id, v)?;
                self.tx.execute("UPDATE inbox SET status='processing',revision=revision+1,updated_at=? WHERE id=?",[now(),id])?;
                lease["revision"] = json!(rev + 1);
                return Ok(lease);
            }
            "release_inbox_item" if state == "processing" => {
                self.ensure_lease("inbox", id, v, true)?;
                "unprocessed".to_owned()
            }
            "archive_inbox_item" if state != "archived" => {
                self.ensure_lease("inbox", id, v, false)?;
                self.tx.execute("UPDATE inbox SET previous_status=CASE WHEN status='processing' THEN 'unprocessed' ELSE status END WHERE id=?",[id])?;
                "archived".to_owned()
            }
            "restore_inbox_item" if state == "archived" => self.tx.query_row(
                "SELECT COALESCE(previous_status,'unprocessed') FROM inbox WHERE id=?",
                [id],
                |r| r.get(0),
            )?,
            "process_inbox_item" if state == "processing" => {
                self.ensure_lease("inbox", id, v, true)?;
                nonempty(v, "idempotency_key", 128)?;
                created = self.process(id, v)?;
                self.tx.execute(
                    "UPDATE inbox SET notes=? WHERE id=?",
                    params![opt_text(v, "notes", 8192)?, id],
                )?;
                "processed".to_owned()
            }
            _ => return Err(transition()),
        };
        self.clear_lease("inbox", id)?;
        self.tx.execute(
            "UPDATE inbox SET status=?,revision=revision+1,updated_at=? WHERE id=?",
            params![status, now(), id],
        )?;
        let mut out = self.inbox(id)?;
        self.event(
            "inbox",
            id,
            op,
            &json!({"revision":rev+1,"status":status,"linked_ticket_ids":out["linked_ticket_ids"]}),
        )?;
        if op == "process_inbox_item" {
            out["created"] = Value::Array(created);
        }
        Ok(out)
    }

    fn process(&self, id: i64, v: &Value) -> Result<Vec<Value>> {
        let mut refs = BTreeMap::new();
        let mut linked = BTreeSet::new();
        let mut created = Vec::new();
        for row in array(v, "create", 32)? {
            let ticket = self.create_ticket(row)?;
            let tid = required_int(&ticket, "id")?;
            if row.get("ref").is_some() {
                let local = nonempty(row, "ref", 80)?;
                if refs.insert(local, tid).is_some() {
                    return Err(Error::bad("Duplicate local ref"));
                }
            }
            linked.insert(tid);
            created.push(tid);
        }
        for row in array(v, "update", 32)? {
            let tid = required_int(row, "ticket_id")?;
            self.edit_ticket(tid, row, "update_ticket")?;
            linked.insert(tid);
        }
        for key in array(v, "link", 100)? {
            let tid = key
                .as_i64()
                .ok_or_else(|| Error::bad("Expected a ticket ID"))?;
            self.require_ticket(tid)?;
            linked.insert(tid);
        }
        let ideas = strings(v, "ideas", 32, 512)?;
        if !ideas.is_empty() {
            let w = self.tx.query_row(
                "SELECT workspace_id FROM projects WHERE id=?",
                [self.project],
                |r| r.get(0),
            )?;
            for title in ideas {
                workspace::insert(
                    self.tx,
                    self.actor,
                    w,
                    title
                        .as_str()
                        .ok_or_else(|| Error::bad("Expected idea title"))?,
                    "",
                )?;
            }
        } else if linked.is_empty() {
            return Err(Error::bad(
                "Link at least one ticket or add a workspace idea",
            ));
        }
        let resolve = |x: &Value| {
            x.as_i64()
                .or_else(|| x.as_str().and_then(|k| refs.get(k).copied()))
                .filter(|id| linked.contains(id))
                .ok_or_else(|| Error::bad("Expected a linked ticket or local ref"))
        };
        for edge in array(v, "dependencies", 64)? {
            let from = resolve(&edge["ticket"])?;
            let to = resolve(&edge["blocked_by"])?;
            // New tickets are private to the batch. Existing tickets still
            // need an expected revision and any active lease credential.
            let expected = if created.contains(&from) {
                required_int(&self.summary(from)?, "revision")?
            } else {
                required_int(edge, "expected_revision")?
            };
            let mut changes =
                json!({"expected_revision":expected,"other_id":to,"kind":"blocked_by"});
            if let Some(lease) = edge.get("claim_id") {
                changes["claim_id"] = lease.clone();
            }
            self.edit_ticket(from, &changes, "link_tickets")?;
        }
        for tid in linked {
            self.tx.execute(
                "INSERT INTO inbox_tickets(project_id,inbox_id,ticket_id) VALUES(?,?,?)",
                [self.project, id, tid],
            )?;
            self.event("ticket", tid, "link_inbox_item", &json!({"inbox_id":id}))?;
        }
        created.into_iter().map(|id| self.ticket(id)).collect()
    }
}
