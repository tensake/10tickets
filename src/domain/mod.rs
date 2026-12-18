//! Every read/write here executes inside the adapter's authenticated transaction.
//! Return Err to roll back the whole command, including events and source links.
use crate::base::{Actor, Error, Result, check_project, emit, get_project, now};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
mod inbox;
mod leases;
mod reports;
mod tickets;
mod workflow;
mod workspace;

pub const SCHEMA: &str = include_str!("../../migrations/002_domain.sql");
pub use workflow::seed;
type Tx<'a> = Transaction<'a>;

pub fn run(tx: &Tx<'_>, a: &Actor, op: &str, args: &Value) -> Option<Result<Value>> {
    let scope = match op {
        "get_workspace_dashboard"
        | "get_workspace_states"
        | "list_workspace_tickets"
        | "list_workspace_inbox"
        | "list_workspace_documents"
        | "list_workspace_discussions"
        | "list_ideas"
        | "create_idea"
        | "update_idea" => return Some(workspace::run(tx, a, op, args)),
        "get_dashboard"
        | "get_project_context"
        | "list_tickets"
        | "find_available_work"
        | "list_inbox" => ("project", false),
        "get_ticket" | "get_handoff" | "list_ticket_history" | "list_ticket_reports" => {
            ("ticket", false)
        }
        "get_inbox_item" => ("inbox", false),
        "create_inbox_item" | "create_ticket" | "create_milestone" | "configure_workflow"
        | "configure_type" => ("project", true),
        "claim_ticket" | "release_ticket" | "renew_claim" | "update_ticket" | "archive_ticket"
        | "restore_ticket" | "transition_ticket" | "link_tickets" | "report_progress"
        | "report_blocker" | "save_handoff" | "submit_work" | "complete_ticket" => ("ticket", true),
        "claim_inbox_item" | "release_inbox_item" | "process_inbox_item" | "archive_inbox_item"
        | "restore_inbox_item" => ("inbox", true),
        _ => return None,
    };
    Some(dispatch(tx, a, op, args, scope))
}

struct Context<'a, 'db> {
    tx: &'a Tx<'db>,
    actor: &'a Actor,
    project: i64,
    admin: bool,
}

fn dispatch(
    tx: &Tx<'_>,
    a: &Actor,
    op: &str,
    v: &Value,
    (entity, write): (&str, bool),
) -> Result<Value> {
    reject_identity(v)?;
    let id = required_int(v, &format!("{entity}_id"))?;
    let project = match entity {
        "ticket" => tx
            .query_row("SELECT project_id FROM tickets WHERE id=?", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(missing)?,
        "inbox" => tx
            .query_row("SELECT project_id FROM inbox WHERE id=?", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(missing)?,
        _ => id,
    };
    if v.get("project_id").is_some() && required_int(v, "project_id")? != project {
        return Err(missing());
    }
    let role = check_project(tx, a, project, write)?;
    let c = Context {
        tx,
        actor: a,
        project,
        admin: matches!(role.as_str(), "admin" | "owner"),
    };
    match op {
        "get_dashboard" => workflow::dashboard(tx, &project.to_string(), v),
        "get_project_context" => c.project_context(v),
        "list_tickets" | "find_available_work" => c.list_tickets(v, op == "find_available_work"),
        "get_ticket" => {
            let mut result = c.ticket(id)?;
            if let Some(comments) = crate::collab::run(
                tx,
                a,
                "list_comments",
                &json!({"ticket_id":id,"project_id":project,"limit":20}),
            ) {
                result["comments"] = comments?;
            }
            Ok(result)
        }
        "create_ticket" => c.create_ticket(v),
        "list_ticket_history" => c.history(id, v),
        "list_ticket_reports" => c.list_reports(id, v),
        "claim_ticket" => c.claim_ticket(id, v),
        "renew_claim" | "release_ticket" => c.renew_or_release(id, v, op == "renew_claim"),
        "create_inbox_item" => c.create_inbox(v),
        "list_inbox" => c.list_inbox(v),
        "get_inbox_item" => c.inbox(id),
        "claim_inbox_item" | "release_inbox_item" | "process_inbox_item" | "archive_inbox_item"
        | "restore_inbox_item" => c.change_inbox(id, v, op),
        "save_handoff" | "report_progress" | "report_blocker" | "submit_work"
        | "complete_ticket" => c.report(id, v, op),
        "get_handoff" => c.get_handoff(id),
        "create_milestone" | "configure_workflow" | "configure_type" => c.configure(v, op),
        _ => c.edit_ticket(id, v, op),
    }
}

fn reject_identity(v: &Value) -> Result<()> {
    if !v.is_object()
        || [
            "actor",
            "token_id",
            "user_id",
            "username",
            "badge",
            "author",
            "actor_id",
            "token_label",
        ]
        .iter()
        .any(|k| v.get(k).is_some())
    {
        return Err(Error::bad("Expected an object without identity fields"));
    }
    Ok(())
}

fn who(a: &Actor) -> Value {
    json!({"user_id":a.user_id,"username":a.username,"token_id":a.token_id,"badge":a.badge})
}

fn missing() -> Error {
    Error::new("not_found", "Item not found")
}
fn conflict() -> Error {
    Error::new(
        "claim_conflict",
        "A matching active lease is required, or this item is not available",
    )
}
fn transition() -> Error {
    Error::new("invalid_transition", "Transition not permitted")
}
fn revision(v: &Value, current: i64) -> Result<()> {
    if required_int(v, "expected_revision")? != current {
        return Err(Error::new(
            "stale_revision",
            format!("Current revision is {current}"),
        ));
    }
    Ok(())
}
fn required_int(v: &Value, k: &str) -> Result<i64> {
    v.get(k)
        .and_then(Value::as_i64)
        .ok_or_else(|| Error::bad(format!("Expected integer {k}")))
}
fn int_or(v: &Value, k: &str, default: i64) -> Result<i64> {
    if v.get(k).is_none() {
        Ok(default)
    } else {
        required_int(v, k)
    }
}
fn flag(v: &Value, k: &str) -> Result<bool> {
    match v.get(k) {
        None => Ok(false),
        Some(x) => x
            .as_bool()
            .ok_or_else(|| Error::bad(format!("Expected boolean {k}"))),
    }
}
fn text<'a>(v: &'a Value, k: &str, limit: usize) -> Result<&'a str> {
    v.get(k)
        .and_then(Value::as_str)
        .filter(|s| s.len() <= limit && !s.contains('\0'))
        .ok_or_else(|| Error::bad(format!("Expected {k} up to {limit} bytes")))
}
fn nonempty<'a>(v: &'a Value, k: &str, limit: usize) -> Result<&'a str> {
    let s = text(v, k, limit)?;
    if s.trim().is_empty() {
        return Err(Error::bad(format!("Empty {k}")));
    }
    Ok(s)
}
fn opt_text<'a>(v: &'a Value, k: &str, limit: usize) -> Result<&'a str> {
    if v.get(k).is_none() {
        Ok("")
    } else {
        text(v, k, limit)
    }
}
fn array<'a>(v: &'a Value, k: &str, limit: usize) -> Result<&'a [Value]> {
    match v.get(k) {
        None => Ok(&[]),
        Some(Value::Array(xs)) if xs.len() <= limit => Ok(xs),
        _ => Err(Error::bad(format!("Expected up to {limit} {k}"))),
    }
}
fn strings<'a>(v: &'a Value, k: &str, max: usize, length: usize) -> Result<&'a [Value]> {
    let xs = array(v, k, max)?;
    for x in xs {
        let s = x
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= length && !s.contains('\0'))
            .ok_or_else(|| Error::bad(format!("Invalid {k}")))?;
        if k == "links"
            && (!(s.starts_with("https://") || s.starts_with("http://"))
                || s.chars().any(char::is_whitespace))
        {
            return Err(Error::bad("Links must use HTTP or HTTPS"));
        }
    }
    Ok(xs)
}
fn page(v: &Value) -> Result<(i64, i64)> {
    let limit = int_or(v, "limit", 30)?;
    let offset = int_or(v, "cursor", 0)?;
    if !(1..=100).contains(&limit) || !(0..=i32::MAX as i64).contains(&offset) {
        return Err(Error::bad("Invalid limit or cursor"));
    }
    Ok((limit, offset))
}
// Stop reading once the page is full. In particular, 100 historical snapshots
// must not turn one ordinary read into a multi-megabyte allocation. Always emit
// at least one item so large records cannot prevent cursor advancement.
fn paged(rows: impl Iterator<Item = Result<Value>>, limit: i64, offset: i64) -> Result<Value> {
    let mut items = Vec::new();
    let mut total = 0;
    let mut next = None;
    for row in rows {
        let row = row?;
        if items.len() == limit as usize || total >= 384 * 1024 {
            next = Some(offset + items.len() as i64);
            break;
        }
        total += row.to_string().len();
        items.push(row);
    }
    let mut out = json!({"next_cursor":next});
    out["items"] = Value::Array(items);
    Ok(out)
}
fn column(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Value> {
    let raw = row.get::<_, String>(index)?;
    serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}
fn ids(tx: &Tx<'_>, sql: &str, id: i64) -> Result<Vec<i64>> {
    Ok(tx
        .prepare_cached(sql)?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?)
}
impl Context<'_, '_> {
    fn event(&self, entity: &str, id: i64, op: &str, payload: &Value) -> Result<()> {
        emit(self.tx, self.actor, self.project, entity, id, op, payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
