//! A paged, portable content export, not a SQLite backup. Keep projections
//! explicit: future columns must never silently become available for export.
use crate::{
    auth::id,
    base::{Actor, Error, Result, check_project},
};
use rusqlite::{Transaction, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fmt::Write;

const TABLES: &[(&str, &str, &str, &str)] = &[
    (
        "project",
        "projects x",
        "x.id",
        "x.id,name,key,description,goals,instructions,constraints_text AS constraints,priorities,repository,private,owner_id,revision,created_at,updated_at",
    ),
    (
        "status",
        "ticket_states x",
        "project_id",
        "name,category,colour,icon,position,initial",
    ),
    (
        "transition",
        "ticket_transitions x",
        "project_id",
        "src,dst",
    ),
    ("type", "ticket_types x", "project_id", "name,colour,icon"),
    ("milestone", "milestones x", "project_id", "id,name,due_at"),
    (
        "ticket",
        "tickets x",
        "project_id",
        "id,key,title,description,status,type,priority,assignee_id,parent_id,milestone_id,estimate,due_at,labels,criteria,links,revision,archived,created_at,updated_at",
    ),
    (
        "ticket_link",
        "ticket_links x",
        "project_id",
        "ticket_id,other_id,kind",
    ),
    (
        "report",
        "ticket_reports x JOIN tickets t ON x.ticket_id=t.id",
        "t.project_id",
        "x.id,ticket_id,kind,actor,fields,x.created_at",
    ),
    (
        "inbox",
        "inbox x",
        "project_id",
        "id,title,text,actor,revision,status,notes,created_at,updated_at",
    ),
    (
        "source",
        "inbox_tickets x",
        "project_id",
        "inbox_id,ticket_id",
    ),
    (
        "document",
        "documents x",
        "project_id",
        "id,author_id,token_id,badge,title,body,kind,parent_id,revision,archived,created_at,updated_at",
    ),
    (
        "document_link",
        "document_links x",
        "project_id",
        "source_id,target_id",
    ),
    (
        "discussion",
        "discussions x",
        "project_id",
        "id,author_id,token_id,badge,title,body,revision,archived,created_at,updated_at",
    ),
    (
        "comment",
        "comments x",
        "project_id",
        "id,ticket_id,discussion_id,parent_id,author_id,token_id,badge,body,revision,archived,created_at,updated_at",
    ),
    (
        "reaction",
        "reactions x JOIN comments c ON c.id=x.comment_id",
        "c.project_id",
        "x.comment_id,x.user_id,x.emoji,x.token_id,x.badge,x.created_at",
    ),
    (
        "attachment",
        "attachments x",
        "project_id",
        "id,ticket_id,inbox_id,document_id,author_id,token_id,badge,filename,size,sha256,revision,archived,created_at",
    ),
    (
        "activity",
        "events x",
        "project_id",
        "id,user_id,username,token_id,badge,entity,entity_id,action,created_at",
    ),
];

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    project_id: i64,
    head: i64,
    part: usize,
    after: i64,
}

pub fn export(tx: &Transaction, a: &Actor, args: &Value) -> Result<Value> {
    let p = id(args, "project_id")?;
    check_project(tx, a, p, false)?;
    let head: i64 = tx.query_row(
        "SELECT COALESCE(max(id),0) FROM events WHERE project_id=?",
        [p],
        |r| r.get(0),
    )?;
    let mut cursor = if args["cursor"].is_null() {
        Cursor {
            project_id: p,
            head,
            ..Default::default()
        }
    } else {
        serde_json::from_value(args["cursor"].clone())?
    };
    if cursor.project_id != p || cursor.part >= TABLES.len() || cursor.after < 0 {
        return Err(Error::bad("Invalid export cursor"));
    }
    if cursor.head != head {
        return Err(Error::new(
            "stale_revision",
            "Project changed. Restart this export.",
        ));
    }
    let format = args["format"].as_str().unwrap_or("json");
    if !matches!(format, "json" | "markdown") {
        return Err(Error::bad("Choose json or markdown"));
    }
    let n = args["limit"].as_i64().unwrap_or(50).clamp(1, 100) as usize;
    let mut items = Vec::new();
    let mut budget: usize = 256 * 1024;
    'sections: while cursor.part < TABLES.len() {
        let (kind, source, project, projection) = TABLES[cursor.part];
        // All four fragments are constants, never supplied by a client.
        let sql = format!(
            "SELECT x.rowid AS _cursor,{projection} FROM {source} WHERE {project}=? AND x.rowid>? ORDER BY x.rowid LIMIT ?"
        );
        let mut stmt = tx.prepare(&sql)?;
        let mut rows = stmt.query([p, cursor.after, (n - items.len() + 1) as i64])?;
        while let Some(row) = rows.next()? {
            if items.len() == n {
                break 'sections;
            }
            let mut fields = Map::new();
            for i in 1..row.as_ref().column_count() {
                let k = row.as_ref().column_name(i)?;
                let v = match row.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(num) => json!(num),
                    ValueRef::Text(bytes)
                        if matches!(k, "fields" | "actor" | "criteria" | "links" | "labels") =>
                    {
                        serde_json::from_slice(bytes)?
                    }
                    ValueRef::Text(bytes) => Value::String(
                        String::from_utf8(bytes.into()).map_err(|_| Error::internal())?,
                    ),
                    _ => return Err(Error::internal()),
                };
                fields.insert(k.into(), v);
            }
            let item = json!({"kind":kind,"data":fields});
            let size = serde_json::to_vec(&item)?.len();
            if size > budget && !items.is_empty() {
                break 'sections;
            }
            budget = budget.saturating_sub(size);
            cursor.after = row.get(0)?;
            items.push(item);
        }
        cursor.after = 0;
        cursor.part += 1;
    }
    let next = (cursor.part < TABLES.len()).then_some(cursor);
    let mut out = json!({"schema_version":1,"project_id":p,"format":format,"next_cursor":next});
    if format == "markdown" {
        let mut md = String::new();
        for item in items {
            // Render untrusted multiline content only as indented code.
            // Headings and labels come exclusively from the allowlist above.
            let _ = writeln!(md, "## {}\n", item["kind"].as_str().unwrap_or_default());
            if let Some(fields) = item["data"].as_object() {
                for (name, v) in fields {
                    if v.is_null() {
                        continue;
                    }
                    let text = if let Some(s) = v.as_str() {
                        s.to_owned()
                    } else {
                        v.to_string()
                    };
                    let _ = writeln!(md, "**{name}**\n");
                    for line in text.replace('\r', "\n").split('\n') {
                        let _ = writeln!(md, "    {line}");
                    }
                    md.push('\n');
                }
            }
        }
        out["markdown"] = Value::String(md);
    } else {
        out["items"] = Value::Array(items);
    }
    Ok(out)
}

pub fn diagnostics(tx: &Transaction, a: &Actor, args: &Value) -> Result<Value> {
    let p = id(args, "project_id")?;
    if a.token_id.is_some()
        || !matches!(check_project(tx, a, p, false)?.as_str(), "owner" | "admin")
    {
        return Err(Error::forbidden());
    }
    let schema: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let wal: String = tx.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
    let fk: bool = tx.pragma_query_value(None, "foreign_keys", |r| r.get(0))?;
    let fts: bool = tx.query_row("SELECT sqlite_compileoption_used('ENABLE_FTS5')", [], |r| {
        r.get(0)
    })?;
    let mut counts = json!({});
    for table in [
        "tickets",
        "inbox",
        "documents",
        "comments",
        "attachments",
        "events",
    ] {
        let count: i64 = tx.query_row(
            &format!("SELECT count(*) FROM {table} WHERE project_id=?"),
            [p],
            |r| r.get(0),
        )?;
        counts[table] = json!(count);
    }
    Ok(
        json!({"project_id":p,"version":env!("CARGO_PKG_VERSION"),"schema":schema,"sqlite":rusqlite::version(),
        "foreign_keys":fk,"fts5":fts,"journal_mode":wal,"records":counts}),
    )
}
