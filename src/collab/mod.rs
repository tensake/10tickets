//! Project collaboration. The REST and MCP adapters dispatch through this module;
//! all edits, snapshots, references, notifications, search and events share a transaction.
use crate::base::{Actor, App, Error, Result, check_project, emit, now};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};

mod content;
mod social;
pub use social::ticket_mentions;
mod search;

pub const SCHEMA: &str = include_str!("../../migrations/003_collab.sql");
pub const FILES_SCHEMA: &str = include_str!("../../migrations/004_attachments.sql");

mod files;
mod hooks;
mod sender;
pub(crate) use hooks::{manage_hook, start_deliveries};
pub const HOOKS_SCHEMA: &str = include_str!("../../migrations/005_webhooks.sql");
pub const DISCORD_HOOKS_SCHEMA: &str = include_str!("../../migrations/013_discord_webhooks.sql");
pub use files::router;

struct Request<'a, 'db> {
    tx: &'a Transaction<'db>,
    actor: &'a Actor,
    args: &'a Value,
}

pub fn run(tx: &Transaction<'_>, actor: &Actor, op: &str, args: &Value) -> Option<Result<Value>> {
    use content::Entity::*;
    let req = Request { tx, actor, args };
    Some(match op {
        "search" => req.search(),
        "list_webhooks" => req.hooks(false),
        "list_deliveries" => req.hooks(true),
        "list_attachments" => req.list_attachments(),
        "get_attachment" => req.get_attachment(),
        "archive_attachment" => req.change_attachment(true),
        "restore_attachment" => req.change_attachment(false),
        "list_documents" => req.list(Document),
        "get_document" => req.get(Document),
        "create_document" | "record_decision" => req.create(Document, op == "record_decision"),
        "update_document" => req.edit(Document, false),
        "list_discussions" => req.list(Discussion),
        "get_discussion" => req.get(Discussion),
        "create_discussion" => req.create(Discussion, false),
        "update_discussion" => req.edit(Discussion, false),
        "list_comments" => req.list(Comment),
        "get_comment" => req.get(Comment),
        "add_comment" => req.create(Comment, false),
        "update_comment" => req.edit(Comment, false),
        "react_to_comment" => req.react(),
        "list_revisions" => req.revisions(true),
        "get_revision" => req.revisions(false),
        "restore_revision" => {
            content::Entity::from_args(args).and_then(|entity| req.edit(entity, true))
        }
        "list_notifications" => req.notifications(),
        "mark_notification_read" => req.mark_read(),
        "mark_all_notifications_read" => req.mark_all_read(),
        _ => return None,
    })
}

fn missing() -> Error {
    Error::new("not_found", "Content not found")
}

fn boolean(args: &Value, name: &str, default: bool) -> Result<bool> {
    match args.get(name) {
        None => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| Error::bad(format!("Invalid {name}"))),
    }
}

fn optional_id(args: &Value, name: &str) -> Result<Option<i64>> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .filter(|id| *id > 0)
            .map(Some)
            .ok_or_else(|| Error::bad(format!("Invalid {name}"))),
    }
}

fn id(args: &Value, name: &str) -> Result<i64> {
    optional_id(args, name)?.ok_or_else(|| Error::bad(format!("Expected {name}")))
}

fn string<'v>(args: &'v Value, name: &str, max: usize, required: bool) -> Result<&'v str> {
    let val = match args.get(name) {
        None if !required => "",
        Some(Value::String(s)) => s,
        _ => return Err(Error::bad(format!("Expected {name}"))),
    };
    if (required && val.trim().is_empty()) || val.len() > max || val.contains('\0') {
        return Err(Error::bad(format!("Invalid {name}: maximum {max} bytes")));
    }
    Ok(val)
}

impl Request<'_, '_> {
    // All project IDs for existing content are determined from the stored row,
    // never trusted from the client. Reject a mismatching idempotency scope too.
    fn access(&self, project: i64, write: bool) -> Result<String> {
        if optional_id(self.args, "project_id")?.is_some_and(|p| p != project) {
            return Err(missing());
        }
        check_project(self.tx, self.actor, project, write)
    }

    fn page(&self) -> Result<(i64, i64)> {
        Ok((
            optional_id(self.args, "cursor")?.unwrap_or(i64::MAX),
            optional_id(self.args, "limit")?.unwrap_or(30).min(100),
        ))
    }
}

// Cursor belongs to the final visible row, not the extra lookahead row.
fn page(mut rows: Vec<Value>, limit: i64, key: &str) -> Value {
    let next = if rows.len() > limit as usize {
        rows.pop();
        rows.last().and_then(|v| v[key].as_i64())
    } else {
        None
    };
    if key == "_cursor" {
        for item in &mut rows {
            if let Some(obj) = item.as_object_mut() {
                obj.remove(key);
            }
        }
    }
    json!({"items":rows,"next_cursor":next})
}

#[cfg(test)]
mod tests;
