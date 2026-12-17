use super::*;

fn read_report(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut val = column(r, 3)?;
    val["id"] = json!(r.get::<_, i64>(0)?);
    val["kind"] = json!(r.get::<_, String>(1)?);
    val["actor"] = column(r, 2)?;
    val["created_at"] = json!(r.get::<_, i64>(4)?);
    val["ticket_id"] = json!(r.get::<_, i64>(5)?);
    Ok(val)
}
impl Context<'_, '_> {
    pub(super) fn list_reports(&self, id: i64, v: &Value) -> Result<Value> {
        let (limit, offset) = page(v)?;
        let mut stmt = self.tx.prepare_cached(
            "SELECT id,kind,actor,fields,created_at,ticket_id FROM ticket_reports
             WHERE ticket_id=? ORDER BY id DESC LIMIT ? OFFSET ?",
        )?;
        let rows = stmt.query_map([id, limit + 1, offset], read_report)?;
        paged(rows.map(|r| r.map_err(Error::from)), limit, offset)
    }
    pub(super) fn get_handoff(&self, id: i64) -> Result<Value> {
        let row = self
            .tx
            .query_row(
                "SELECT id,kind,actor,fields,created_at,ticket_id FROM ticket_reports
             WHERE ticket_id=? AND kind='save_handoff' ORDER BY id DESC LIMIT 1",
                [id],
                read_report,
            )
            .optional()?;
        Ok(json!({"handoff":row}))
    }

    pub(super) fn report(&self, id: i64, v: &Value, op: &str) -> Result<Value> {
        self.ensure_lease("ticket", id, v, true)?;
        let finish = matches!(op, "submit_work" | "complete_ticket");
        let message = if finish {
            opt_text(v, "text", 8192)?
        } else {
            nonempty(v, "text", 8192)?
        };
        let mut fields = json!({"text":message,"links":strings(v,"links",16,1024)?,"evidence":opt_text(v,"evidence",8192)?});
        if op == "save_handoff" {
            for key in [
                "completed",
                "remaining",
                "failed_attempts",
                "branch",
                "blockers",
                "next_steps",
            ] {
                fields[key] = json!(opt_text(v, key, 4096)?);
            }
            fields["files"] = json!(strings(v, "files", 64, 512)?);
        }
        if v.get("criteria").is_some() {
            fields["criteria"] = tickets::validate_criteria(v)?;
        }
        if fields.to_string().len() > 65536 {
            return Err(Error::bad("Report too large"));
        }
        let report_id:i64=self.tx.query_row("INSERT INTO ticket_reports(ticket_id,kind,actor,fields,created_at) VALUES(?,?,?,?,?) RETURNING id",params![id,op,who(self.actor).to_string(),fields.to_string(),now()],|r|r.get(0))?;
        if finish {
            let category = if op == "submit_work" {
                "review"
            } else {
                "done"
            };
            // Several custom columns may belong to the same category. Never
            // pick a disallowed column just because it happens to sort first.
            let target = self
                .tx
                .query_row(
                    "SELECT s.name FROM ticket_states s JOIN ticket_transitions tr ON
                 s.project_id=tr.project_id AND s.name=tr.dst JOIN tickets t
                 ON t.project_id=tr.project_id AND tr.src=t.status
                 WHERE t.id=? AND s.category=? ORDER BY s.position,s.name LIMIT 1",
                    params![id, category],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(transition)?;
            let mut changes = json!({"status":target,"expected_revision":v["expected_revision"],"claim_id":v["claim_id"]});
            if let Some(criteria) = fields.get("criteria") {
                changes["criteria"] = criteria.clone();
            }
            if v.get("links").is_some() {
                let links =
                    self.tx
                        .query_row("SELECT links FROM tickets WHERE id=?", [id], |r| {
                            column(r, 0)
                        })?;
                let mut current = links.as_array().cloned().unwrap_or_default();
                for link in strings(v, "links", 16, 1024)? {
                    if !current.contains(link) {
                        current.push(link.clone());
                    }
                }
                changes["links"] = Value::Array(current);
            }
            self.edit_ticket(id, &changes, op)
        } else {
            self.event("ticket", id, op, &json!({"report_id":report_id}))?;
            Ok(self.tx.query_row(
                "SELECT id,kind,actor,fields,created_at,ticket_id FROM ticket_reports WHERE id=?",
                [report_id],
                read_report,
            )?)
        }
    }
}
