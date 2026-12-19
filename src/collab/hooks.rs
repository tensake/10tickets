//! Project-scoped, opt-in infrastructure. The only data sent is the event
//! envelope below: never ticket text, credentials, uploaded bytes or responses.
use super::*;
use rand::{RngCore, rngs::OsRng};
use std::{sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};

fn admin(tx: &Transaction<'_>, actor: &Actor, project: i64, write: bool) -> Result<()> {
    if actor.token_id.is_some()
        || !matches!(
            check_project(tx, actor, project, write)?.as_str(),
            "owner" | "admin"
        )
    {
        return Err(Error::forbidden());
    }
    Ok(())
}

const VALID_EVENTS: [&str; 7] = [
    "ticket_created",
    "ticket_updated",
    "ticket_completed",
    "ticket_claimed",
    "ticket_commented",
    "ticket_reported",
    "project_updated",
];

fn parse_events(args: &Value) -> Result<String> {
    let Some(raw) = args.get("events") else {
        return Ok("[]".into());
    };
    let arr = raw
        .as_array()
        .filter(|a| a.len() <= VALID_EVENTS.len())
        .ok_or_else(|| Error::bad("Invalid events list"))?;
    let mut clean: Vec<&str> = Vec::new();
    for item in arr {
        let s = item
            .as_str()
            .filter(|s| VALID_EVENTS.contains(s))
            .ok_or_else(|| Error::bad("Unsupported webhook event type"))?;
        if !clean.contains(&s) {
            clean.push(s);
        }
    }
    Ok(serde_json::to_string(&clean)?)
}

fn parse_bot_name(args: &Value) -> Result<String> {
    let name = args
        .get("bot_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.len() > 80 || name.chars().any(char::is_control) {
        return Err(Error::bad("Invalid bot_name (max 80 characters)"));
    }
    Ok(name.to_owned())
}

fn parse_avatar_url(args: &Value) -> Result<String> {
    let raw = args
        .get("avatar_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    if raw.len() > 1024
        || !raw.starts_with("https://")
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Error::bad("Avatar image URL must be a valid HTTPS URL"));
    }
    Ok(raw.to_owned())
}

fn iso_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

// Called only after the account service has reauthenticated a human session.
pub(crate) fn manage_hook(
    tx: &Transaction<'_>,
    actor: &Actor,
    op: &str,
    args: &Value,
    allowed: &[String],
) -> Result<Value> {
    let project = id(args, "project_id")?;
    admin(tx, actor, project, true)?;
    let timestamp = now();
    if op == "create_webhook" {
        let url = string(args, "url", 1536, true)?;
        if sender::parse(url, allowed).is_none() {
            return Err(Error::bad(
                "Use public HTTPS or an exact operator-allowed local endpoint",
            ));
        }
        let format = match args.get("format").and_then(Value::as_str) {
            None | Some("standard") => "standard",
            Some("discord") => "discord",
            _ => return Err(Error::bad("Format must be standard or discord")),
        };
        let events = parse_events(args)?;
        let bot_name = parse_bot_name(args)?;
        let avatar_url = parse_avatar_url(args)?;
        if tx.query_row(
            "SELECT count(*) FROM webhooks WHERE project_id=? AND disabled_at IS NULL",
            [project],
            |r| r.get::<_, i64>(0),
        )? >= 8
        {
            return Err(Error::bad("Maximum eight active webhooks per project"));
        }
        let mut bytes = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|_| Error::internal())?;
        let secret = hex::encode(bytes);
        tx.execute(
            "INSERT INTO webhooks(project_id,created_by,url,secret,created_at,format,events,bot_name,avatar_url)
             VALUES(?,?,?,?,?,?,?,?,?)",
            params![
                project,
                actor.user_id,
                url,
                secret,
                timestamp,
                format,
                events,
                bot_name,
                avatar_url
            ],
        )?;
        let webhook = tx.last_insert_rowid();
        emit(tx, actor, project, "webhook", webhook, op, &json!({}))?;
        let mut out = json!({"id":webhook,"project_id":project,"format":format});
        if format == "standard" {
            out["secret"] = json!(secret);
        }
        return Ok(out);
    }
    let hook = id(args, "webhook_id")?;
    tx.query_row(
        "SELECT 1 FROM webhooks WHERE project_id=? AND id=? AND disabled_at IS NULL",
        [project, hook],
        |_| Ok(()),
    )?;
    if op == "update_webhook" {
        if args.get("events").is_some() {
            let events = parse_events(args)?;
            tx.execute(
                "UPDATE webhooks SET events=? WHERE id=?",
                params![events, hook],
            )?;
        }
        if args.get("bot_name").is_some() {
            let bot_name = parse_bot_name(args)?;
            tx.execute(
                "UPDATE webhooks SET bot_name=? WHERE id=?",
                params![bot_name, hook],
            )?;
        }
        if args.get("avatar_url").is_some() {
            let avatar_url = parse_avatar_url(args)?;
            tx.execute(
                "UPDATE webhooks SET avatar_url=? WHERE id=?",
                params![avatar_url, hook],
            )?;
        }
        emit(tx, actor, project, "webhook", hook, op, &json!({}))?;
        return Ok(json!({"id": hook, "updated": true}));
    }
    let event = emit(tx, actor, project, "webhook", hook, op, &json!({}))?;
    let (source, replay) = match op {
        "disable_webhook" => {
            tx.execute(
                "UPDATE webhooks SET disabled_at=?,secret='' WHERE id=?",
                [timestamp, hook],
            )?;
            tx.execute("UPDATE webhook_deliveries SET state='cancelled',updated_at=?,error='disabled' WHERE webhook_id=? AND state IN ('queued','running')",[timestamp,hook])?;
            return Ok(json!({"id":hook,"disabled":true}));
        }
        "test_webhook" => (event, None),
        "replay_webhook" => {
            let original = id(args, "delivery_id")?;
            let source=tx.query_row("SELECT event_id FROM webhook_deliveries WHERE id=? AND webhook_id=? AND state IN ('failed','succeeded')",
                [original,hook],|r|r.get(0))?;
            (source, Some(original))
        }
        _ => return Err(Error::forbidden()),
    };
    tx.execute("INSERT INTO webhook_deliveries(webhook_id,event_id,replay_of,next_at,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?4,?4)",params![hook,source,replay,timestamp])?;
    Ok(json!({"delivery_id":tx.last_insert_rowid(),"event_id":source}))
}

impl Request<'_, '_> {
    pub(super) fn hooks(&self, deliveries: bool) -> Result<Value> {
        let project = id(self.args, "project_id")?;
        admin(self.tx, self.actor, project, false)?;
        let (cursor, limit) = self.page()?;
        if !deliveries {
            let mut stmt = self.tx.prepare_cached(
                "SELECT id,url,created_by,created_at,disabled_at,format,events,bot_name,avatar_url FROM webhooks
                WHERE project_id=? AND id<? ORDER BY id DESC LIMIT ?",
            )?;
            let rows=stmt.query_map([project,cursor,limit+1],|r|{
                let events: Value = serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_else(|_| json!([]));
                Ok(json!({
                    "id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"created_by":r.get::<_,i64>(2)?,
                    "created_at":r.get::<_,i64>(3)?,"disabled_at":r.get::<_,Option<i64>>(4)?,
                    "format":r.get::<_,String>(5)?,"events":events,
                    "bot_name":r.get::<_,String>(7)?,"avatar_url":r.get::<_,String>(8)?
                }))
            })?.collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(page(rows, limit, "id"));
        }
        let hook = id(self.args, "webhook_id")?;
        self.tx.query_row(
            "SELECT 1 FROM webhooks WHERE project_id=? AND id=?",
            [project, hook],
            |_| Ok(()),
        )?;
        let mut stmt=self.tx.prepare_cached("SELECT id,event_id,state,attempts,next_at,http_status,error,created_at,updated_at,replay_of
            FROM webhook_deliveries WHERE webhook_id=? AND id<? ORDER BY id DESC LIMIT ?")?;
        let mut rows = stmt.query([hook, cursor, limit + 1])?;
        let mut history = self.tx.prepare_cached(
            "SELECT attempt,started_at,finished_at,http_status,error FROM webhook_attempts
            WHERE delivery_id=? ORDER BY attempt",
        )?;
        let mut items = vec![];
        while let Some(r) = rows.next()? {
            let delivery: i64 = r.get(0)?;
            let tries=history.query_map([delivery],|t|Ok(json!({
                "attempt":t.get::<_,i64>(0)?,"started_at":t.get::<_,i64>(1)?,"finished_at":t.get::<_,Option<i64>>(2)?,
                "http_status":t.get::<_,Option<u16>>(3)?,"error":t.get::<_,Option<String>>(4)?
            })))?.collect::<rusqlite::Result<Vec<_>>>()?;
            items.push(json!({"id":delivery,"event_id":r.get::<_,i64>(1)?,"state":r.get::<_,String>(2)?,
                "attempts":r.get::<_,i64>(3)?,"next_at":r.get::<_,i64>(4)?,"http_status":r.get::<_,Option<u16>>(5)?,
                "error":r.get::<_,Option<String>>(6)?,"created_at":r.get::<_,i64>(7)?,
                "updated_at":r.get::<_,i64>(8)?,"replay_of":r.get::<_,Option<i64>>(9)?,"history":tries}));
        }
        Ok(page(items, limit, "id"))
    }
}

pub(super) struct Job {
    id: i64,
    attempt: i64,
    pub(super) url: String,
    pub(super) secret: String,
    pub(super) discord: bool,
    pub(super) payload: Value,
}

enum Queue {
    Send(Job),
    Continue,
    Wait(u64),
}

const MAX_ATTEMPTS: i64 = 4;

fn priority_label(p: i64) -> &'static str {
    match p {
        4 => "Urgent",
        3 => "High",
        2 => "Normal",
        1 => "Low",
        _ => "None",
    }
}

fn action_summary(entity: &str, action: &str) -> (&'static str, u32) {
    match (entity, action) {
        (_, "test_webhook") => ("Test notification", 0x5865f2),
        ("ticket", "create_ticket") => ("New ticket created", 0x3584e4),
        ("ticket", "complete_ticket") => ("Ticket completed", 0x2f9e66),
        ("ticket", "submit_work") => ("Work submitted for review", 0xd9822b),
        ("ticket", "transition_ticket") => ("Ticket status updated", 0x6366f1),
        ("ticket", "update_ticket") => ("Ticket updated", 0x6366f1),
        ("ticket", "archive_ticket") => ("Ticket archived", 0xe05a6d),
        ("ticket", "restore_ticket") => ("Ticket restored", 0x1e9a9a),
        ("ticket", "link_tickets") => ("Ticket links updated", 0x6366f1),
        (_, "claim_ticket") => ("Ticket claimed", 0x8b5cf6),
        (_, "release_ticket") => ("Ticket claim released", 0x64748b),
        (_, "renew_claim") => ("Ticket claim renewed", 0x8b5cf6),
        (_, "report_blocker") => ("Blocker reported", 0xe05a6d),
        (_, "report_progress") => ("Progress reported", 0x1e9a9a),
        (_, "save_handoff") => ("Handoff saved", 0xd9822b),
        ("comment", "add_comment" | "created") => ("New comment", 0x3584e4),
        ("comment", "update_comment" | "edited") => ("Comment edited", 0x64748b),
        ("project", _) => ("Project updated", 0x5865f2),
        ("milestone", _) => ("Milestone created", 0x2f9e66),
        _ => ("Project activity", 0x5865f2),
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn format_date_utc(secs: i64) -> String {
    iso_utc(secs).split('T').next().unwrap_or("").to_owned()
}

fn user_display(tx: &Transaction<'_>, uid: i64) -> Option<(String, String, i64)> {
    let (username, display_name): (String, String) = tx
        .query_row(
            "SELECT username,display_name FROM users WHERE id=?",
            [uid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()?;
    let avatar_ver: i64 = tx
        .query_row("SELECT version FROM avatars WHERE user_id=?", [uid], |r| {
            r.get(0)
        })
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0);
    let label = if !display_name.trim().is_empty() && display_name != username {
        format!("{display_name} (@{username})")
    } else {
        username.clone()
    };
    Some((username, label, avatar_ver))
}

#[allow(clippy::too_many_arguments)]
fn build_discord_payload(
    tx: &Transaction<'_>,
    origin: &str,
    webhook_id: i64,
    webhook_secret: &str,
    event_id: i64,
    project_id: i64,
    entity: &str,
    entity_id: i64,
    action: &str,
    created_at: i64,
    actor_user_id: i64,
    username: &str,
    badge: Option<&str>,
    bot_name: &str,
    avatar_url: &str,
) -> Value {
    let (project_name, project_key): (String, String) = tx
        .query_row(
            "SELECT name,key FROM projects WHERE id=?",
            [project_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|_| (format!("Project #{project_id}"), format!("P{project_id}")));
    let (verb, color) = action_summary(entity, action);
    let actor_label = match badge {
        Some(b) if !b.is_empty() => format!("{username} ({b})"),
        _ => username.to_owned(),
    };
    let (ticket_id, comment_body) = match entity {
        "ticket" | "claim" | "progress" | "handoff" => (Some(entity_id), None),
        "comment" => tx
            .query_row(
                "SELECT ticket_id,body FROM comments WHERE id=?",
                [entity_id],
                |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, String>(1)?)),
            )
            .ok()
            .map(|(tid, body)| (tid, Some(body)))
            .unwrap_or((None, None)),
        _ => (None, None),
    };
    #[allow(clippy::type_complexity)]
    let ticket_info: Option<(
        String,
        String,
        String,
        String,
        String,
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        String,
        String,
        String,
    )> = ticket_id.and_then(|tid| {
        tx.query_row(
            "SELECT key,title,description,status,type,priority,assignee_id,milestone_id,due_at,estimate,labels,criteria,links
             FROM tickets WHERE id=? AND project_id=?",
            [tid, project_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                ))
            },
        )
        .ok()
    });
    // Resolve original ticket author (revision 1), falling back to the event actor.
    let author_uid = ticket_id
        .and_then(|tid| {
            tx.query_row(
                "SELECT json_extract(actor,'$.user_id') FROM ticket_revisions WHERE ticket_id=? AND revision=1",
                [tid],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
        })
        .unwrap_or(actor_user_id);
    let (_, author_display, author_avatar_ver) = user_display(tx, author_uid)
        .unwrap_or_else(|| (username.to_owned(), actor_label.clone(), 0));
    let author_avatar_url = crate::avatar::signed_public_url(
        origin,
        webhook_secret,
        webhook_id,
        author_uid,
        author_avatar_ver,
    );

    let mut fields = vec![json!({
        "name": "Project",
        "value": format!("{project_name} (`{project_key}`)"),
        "inline": true
    })];
    let (title, description, link_url) = if action == "test_webhook" {
        (
            format!("Test notification · {project_name}"),
            format!(
                "Discord webhook integration is active for **{project_name}** (`{project_key}`), triggered by **{actor_label}**."
            ),
            (!origin.is_empty()).then(|| format!("{origin}/#/{project_id}/home")),
        )
    } else if let Some((
        tkey,
        ttitle,
        tdesc,
        tstatus,
        ttype,
        tprio,
        assignee_id,
        milestone_id,
        due_at,
        estimate,
        labels_raw,
        criteria_raw,
        links_raw,
    )) = ticket_info
    {
        let short_title = truncate_chars(&ttitle, 200);
        fields.push(json!({"name": "Status", "value": tstatus, "inline": true}));
        fields.push(json!({"name": "Priority", "value": priority_label(tprio), "inline": true}));
        fields.push(json!({"name": "Type", "value": ttype, "inline": true}));
        fields.push(json!({"name": "Author", "value": author_display.clone(), "inline": true}));
        let assignee_text = assignee_id
            .and_then(|uid| user_display(tx, uid).map(|(_, d, _)| d))
            .unwrap_or_else(|| "Unassigned".into());
        fields.push(json!({"name": "Assignee", "value": assignee_text, "inline": true}));
        if let Some(mid) = milestone_id
            && let Ok(mname) = tx.query_row(
                "SELECT name FROM milestones WHERE id=? AND project_id=?",
                [mid, project_id],
                |r| r.get::<_, String>(0),
            )
            && !mname.trim().is_empty()
        {
            fields.push(
                json!({"name": "Milestone", "value": truncate_chars(&mname, 100), "inline": true}),
            );
        }
        if let Some(due) = due_at {
            fields.push(json!({"name": "Due date", "value": format_date_utc(due), "inline": true}));
        }
        if let Some(est) = estimate {
            fields.push(json!({"name": "Estimate", "value": format!("{est} min"), "inline": true}));
        }
        if let Ok(labels) = serde_json::from_str::<Vec<String>>(&labels_raw)
            && !labels.is_empty()
        {
            let formatted = labels
                .iter()
                .take(10)
                .map(|l| format!("`{l}`"))
                .collect::<Vec<_>>()
                .join(" ");
            fields.push(json!({"name": "Labels", "value": formatted, "inline": false}));
        }
        if let Ok(criteria) = serde_json::from_str::<Vec<Value>>(&criteria_raw)
            && !criteria.is_empty()
        {
            let met = criteria
                .iter()
                .filter(|c| c["met"].as_bool().unwrap_or(false))
                .count();
            fields.push(json!({
                "name": "Criteria",
                "value": format!("{met} / {} met", criteria.len()),
                "inline": true
            }));
        }
        if let Ok(links) = serde_json::from_str::<Vec<String>>(&links_raw)
            && !links.is_empty()
        {
            let joined = links.iter().take(5).cloned().collect::<Vec<_>>().join("\n");
            fields.push(
                json!({"name": "Links", "value": truncate_chars(&joined, 500), "inline": false}),
            );
        }
        let mut desc = format!("**{verb}** by **{actor_label}**");
        if let Some(body) = comment_body.as_deref().filter(|s| !s.trim().is_empty()) {
            desc.push_str("\n\n**Comment:**\n");
            desc.push_str(&truncate_chars(body, 900));
        }
        if !tdesc.trim().is_empty() {
            let max_desc = if comment_body.is_some() { 500 } else { 1400 };
            desc.push_str("\n\n");
            desc.push_str(&truncate_chars(&tdesc, max_desc));
        }
        let url = ticket_id
            .filter(|_| !origin.is_empty())
            .map(|tid| format!("{origin}/#/{project_id}/ticket/{tid}"));
        (format!("[{tkey}] {short_title}"), desc, url)
    } else {
        (
            format!("{verb} · {project_name}"),
            format!("**{verb}** by **{actor_label}**"),
            (!origin.is_empty()).then(|| format!("{origin}/#/{project_id}/home")),
        )
    };
    let embed_author_name = if ticket_id.is_some() {
        author_display
    } else {
        actor_label
    };
    let mut embed = json!({
        "title": title,
        "description": description,
        "color": color,
        "author": {"name": embed_author_name},
        "fields": fields,
        "footer": {"text": format!("10Tickets · {project_key} · Event #{event_id}")},
        "timestamp": iso_utc(created_at),
    });
    if let Some(url) = link_url
        && (url.starts_with("https://") || url.starts_with("http://"))
    {
        embed["url"] = json!(url);
    }
    // Automatically show the ticket author's avatar in the embed; fall back to configured webhook avatar URL.
    let embed_icon = author_avatar_url
        .as_deref()
        .or((!avatar_url.is_empty()).then_some(avatar_url));
    if let Some(icon_url) = embed_icon {
        embed["author"]["icon_url"] = json!(icon_url);
        embed["thumbnail"] = json!({"url": icon_url});
    }
    if !avatar_url.is_empty() {
        embed["footer"]["icon_url"] = json!(avatar_url);
    }
    let display_bot = if bot_name.is_empty() {
        "10Tickets"
    } else {
        bot_name
    };
    let mut body = json!({
        "username": display_bot,
        "embeds": [embed],
    });
    if !avatar_url.is_empty() {
        body["avatar_url"] = json!(avatar_url);
    } else if let Some(icon_url) = author_avatar_url {
        body["avatar_url"] = json!(icon_url);
    }
    body
}

// Claim exactly one delivery in a short write transaction. A crash before
// recording the outcome leaves a timed lease; a retry may deliver a duplicate.
fn claim(tx: &Transaction<'_>, origin: &str) -> Result<Queue> {
    let stamp = now();
    let next = tx
        .query_row(
            "SELECT id,next_at,state,attempts FROM webhook_deliveries
        WHERE state IN ('queued','running') ORDER BY next_at,id LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((id, due, state, attempts)) = next else {
        return Ok(Queue::Wait(15));
    };
    if due > stamp {
        return Ok(Queue::Wait((due - stamp).min(15) as u64));
    }
    if state == "running" {
        tx.execute("UPDATE webhook_attempts SET finished_at=?,error='interrupted' WHERE delivery_id=? AND attempt=? AND finished_at IS NULL",[stamp,id,attempts])?;
        if attempts >= MAX_ATTEMPTS {
            tx.execute("UPDATE webhook_deliveries SET state='failed',updated_at=?,error='interrupted' WHERE id=?",[stamp,id])?;
            return Ok(Queue::Continue);
        }
    }
    let attempt = attempts + 1;
    let raw = tx
        .query_row(
            "SELECT h.id,h.url,h.secret,h.format,h.bot_name,h.avatar_url,
                    e.id,e.project_id,e.entity,e.entity_id,e.action,e.created_at,e.user_id,e.username,e.badge
             FROM webhook_deliveries d JOIN webhooks h ON h.id=d.webhook_id
             JOIN events e ON e.id=d.event_id AND e.project_id=h.project_id
             JOIN project_visibility v ON v.user_id=h.created_by AND v.project_id=h.project_id
             WHERE d.id=? AND h.disabled_at IS NULL AND v.role IN ('owner','admin')",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                    r.get::<_, i64>(9)?,
                    r.get::<_, String>(10)?,
                    r.get::<_, i64>(11)?,
                    r.get::<_, i64>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, Option<String>>(14)?,
                ))
            },
        )
        .optional()?;
    let Some((
        webhook_id,
        url,
        secret,
        format,
        bot_name,
        avatar_url,
        event_id,
        project_id,
        entity,
        entity_id,
        action,
        created_at,
        user_id,
        username,
        badge,
    )) = raw
    else {
        tx.execute("UPDATE webhook_deliveries SET state='cancelled',updated_at=?,error='access_removed' WHERE id=?",[stamp,id])?;
        return Ok(Queue::Continue);
    };
    let discord = format == "discord";
    let payload = if discord {
        build_discord_payload(
            tx,
            origin,
            webhook_id,
            &secret,
            event_id,
            project_id,
            &entity,
            entity_id,
            &action,
            created_at,
            user_id,
            &username,
            badge.as_deref(),
            &bot_name,
            &avatar_url,
        )
    } else {
        json!({
            "schema_version":1,"event_id":event_id,"delivery_id":id,"attempt":attempt,
            "project_id":project_id,"entity":entity,"entity_id":entity_id,
            "action":action,"timestamp":created_at,"sent_at":stamp,
            "actor":{"user_id":user_id,"username":username,"badge":badge}
        })
    };
    let job = Job {
        id,
        attempt,
        url,
        secret,
        discord,
        payload,
    };
    tx.execute("UPDATE webhook_deliveries SET state='running',attempts=?,next_at=?,updated_at=?,http_status=NULL,error=NULL WHERE id=?",
        [attempt,stamp+30,stamp,id])?;
    tx.execute(
        "INSERT INTO webhook_attempts(delivery_id,attempt,started_at) VALUES(?,?,?)",
        [id, attempt, stamp],
    )?;
    Ok(Queue::Send(job))
}

fn finish(
    tx: &Transaction<'_>,
    job: &Job,
    result: std::result::Result<u16, &'static str>,
) -> Result<()> {
    let stamp = now();
    let code = result.ok();
    let ok = matches!(code, Some(200..=299));
    let retry = matches!(
        result,
        Ok(408 | 425 | 429 | 500..=599) | Err("dns" | "timeout" | "network")
    ) && job.attempt < MAX_ATTEMPTS;
    let error = if ok {
        None
    } else {
        Some(result.err().unwrap_or("http"))
    };
    let state = if ok {
        "succeeded"
    } else if retry {
        "queued"
    } else {
        "failed"
    };
    let delay = if retry {
        match job.attempt {
            1 => 5,
            2 => 30,
            _ => 120,
        }
    } else {
        0
    };
    tx.execute("UPDATE webhook_attempts SET finished_at=?,http_status=?,error=? WHERE delivery_id=? AND attempt=?",
        params![stamp,code,error,job.id,job.attempt])?;
    tx.execute(
        "UPDATE webhook_deliveries SET updated_at=?1,state=?2,next_at=?3,http_status=?4,error=?5
        WHERE id=?6 AND attempts=?7 AND state='running'",
        params![
            stamp,
            state,
            stamp + delay,
            code,
            error,
            job.id,
            job.attempt
        ],
    )?;
    Ok(())
}

pub fn start_deliveries(app: &App) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let config = Arc::downgrade(&app.config);
    let db = app.db.clone();
    let mut changes = app.subscribe();
    runtime.spawn(async move {
        while let Some(cfg) = config.upgrade() {
            // One sender for the entire instance. Never block SQLite or retain
            // a user session while waiting for a remote response.
            let origin = cfg.origin.clone();
            let wait = match db.call(move |tx| claim(tx, &origin)).await {
                Ok(Queue::Continue) => continue,
                Ok(Queue::Send(job)) => {
                    let result = timeout(
                        Duration::from_secs(10),
                        sender::post(&job, &cfg.trusted_webhooks),
                    )
                    .await
                    .unwrap_or(Err("timeout"));
                    if db.call(move |tx| finish(tx, &job, result)).await.is_ok() {
                        continue;
                    }
                    1
                }
                Ok(Queue::Wait(seconds)) => seconds,
                Err(_) => 1,
            };
            drop(cfg);
            tokio::select! {
                _=sleep(Duration::from_secs(wait))=>{},
                signal=changes.changed()=>if signal.is_err(){break},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::{actor, database};
    use super::*;
    use axum::{
        Router,
        body::Bytes,
        http::{HeaderMap, StatusCode, header},
        routing::post,
    };

    fn owner() -> Actor {
        Actor {
            token_id: None,
            badge: None,
            ..actor(1)
        }
    }

    #[tokio::test]
    async fn signed_delivery_and_redirect_blocked() {
        let (send, mut receive) = tokio::sync::mpsc::channel(4);
        let app = Router::new()
            .route(
                "/hook",
                post(move |headers: HeaderMap, bytes: Bytes| {
                    let send = send.clone();
                    async move {
                        send.send((headers, bytes)).await.unwrap();
                        (
                            StatusCode::TEMPORARY_REDIRECT,
                            [(header::LOCATION, "/forbidden")],
                        )
                    }
                }),
            )
            .route("/forbidden", post(|| async { StatusCode::OK }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let allow = [url.clone()];
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let db = database();
        db.execute_batch(HOOKS_SCHEMA).unwrap();
        db.execute_batch(DISCORD_HOOKS_SCHEMA).unwrap();
        let job = {
            let tx = db.unchecked_transaction().unwrap();
            let args = json!({"project_id":1,"url":url});
            for who in [actor(1), actor(2), actor(3)] {
                assert!(manage_hook(&tx, &who, "create_webhook", &args, &allow).is_err());
            }
            let created = manage_hook(&tx, &owner(), "create_webhook", &args, &allow).unwrap();
            assert_eq!(created["secret"].as_str().unwrap().len(), 64);
            let listed = run(&tx, &owner(), "list_webhooks", &json!({"project_id":1}))
                .unwrap()
                .unwrap();
            assert!(listed["items"][0].get("secret").is_none());
            assert!(
                run(&tx, &actor(1), "list_webhooks", &json!({"project_id":1}))
                    .unwrap()
                    .is_err()
            );
            emit(&tx, &actor(1), 2, "ticket", 5, "create_ticket", &json!({})).unwrap();
            assert!(matches!(claim(&tx, ""), Ok(Queue::Wait(_))));
            emit(
                &tx,
                &actor(1),
                1,
                "ticket",
                42,
                "complete_ticket",
                &json!({"private":"never sent"}),
            )
            .unwrap();
            let Queue::Send(job) = claim(&tx, "").unwrap() else {
                panic!("no job")
            };
            assert_eq!(created["secret"], job.secret);
            tx.commit().unwrap();
            job
        };
        assert_eq!(sender::post(&job, &[]).await, Err("blocked_address"));
        let response = sender::post(&job, &allow).await;
        assert_eq!(response, Ok(307));
        let (headers, body) = receive.recv().await.unwrap();
        assert_eq!(
            headers["x-10tickets-signature"],
            sender::signature(&job.secret, &body).unwrap()
        );
        assert!(
            headers.get(header::AUTHORIZATION).is_none() && headers.get(header::COOKIE).is_none()
        );
        let data: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(data["actor"]["badge"], "Codex");
        assert_eq!(data["action"], "complete_ticket");
        assert!(!data.to_string().contains("never sent"));
        assert!(!data.to_string().contains(&job.secret));
        let tx = db.unchecked_transaction().unwrap();
        finish(&tx, &job, response).unwrap();
        let args = json!({"project_id":1,"webhook_id":1});
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["history"][0]["http_status"], 307);
        assert_eq!(log["items"][0]["state"], "failed");
        assert!(matches!(claim(&tx, ""), Ok(Queue::Wait(_))));
        server.abort();
    }

    #[test]
    fn rollback_bounded_retries_replay_disable_and_downgrade() {
        let db = database();
        db.execute_batch(HOOKS_SCHEMA).unwrap();
        db.execute_batch(DISCORD_HOOKS_SCHEMA).unwrap();
        let args = json!({"project_id":1,"webhook_id":1});
        let tx = db.unchecked_transaction().unwrap();
        manage_hook(
            &tx,
            &owner(),
            "create_webhook",
            &json!({"project_id":1,"url":"https://hooks.example.org/new"}),
            &[],
        )
        .unwrap();
        tx.commit().unwrap();
        let tx = db.unchecked_transaction().unwrap();
        emit(&tx, &actor(1), 1, "comment", 1, "created", &json!({})).unwrap();
        tx.rollback().unwrap();
        let tx = db.unchecked_transaction().unwrap();
        assert!(matches!(claim(&tx, ""), Ok(Queue::Wait(_))));
        let initial = manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        for attempt in 1..=MAX_ATTEMPTS {
            let Queue::Send(job) = claim(&tx, "").unwrap() else {
                panic!("missing attempt")
            };
            assert_eq!(job.attempt, attempt);
            finish(&tx, &job, Ok(503)).unwrap();
            assert!(matches!(claim(&tx, ""), Ok(Queue::Wait(_))));
            tx.execute("UPDATE webhook_deliveries SET next_at=0", [])
                .unwrap();
        }
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "failed");
        assert_eq!(
            log["items"][0]["history"].as_array().unwrap().len(),
            MAX_ATTEMPTS as usize
        );
        let replay = manage_hook(
            &tx,
            &owner(),
            "replay_webhook",
            &json!({"project_id":1,"webhook_id":1,"delivery_id":initial["delivery_id"]}),
            &[],
        )
        .unwrap();
        assert_ne!(replay["delivery_id"], initial["delivery_id"]);
        assert_eq!(replay["event_id"], initial["event_id"]);
        let Queue::Send(job) = claim(&tx, "").unwrap() else {
            panic!("replay not queued")
        };
        finish(&tx, &job, Ok(204)).unwrap();
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "succeeded");
        manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        tx.execute(
            "UPDATE members SET role='member' WHERE user_id=1 AND workspace_id=1",
            [],
        )
        .unwrap();
        assert!(matches!(claim(&tx, ""), Ok(Queue::Continue)));
        tx.execute(
            "UPDATE members SET role='owner' WHERE user_id=1 AND workspace_id=1",
            [],
        )
        .unwrap();
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "cancelled");
        manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        manage_hook(&tx, &owner(), "disable_webhook", &args, &[]).unwrap();
        emit(&tx, &actor(1), 1, "ticket", 1, "update_ticket", &json!({})).unwrap();
        assert!(matches!(claim(&tx, ""), Ok(Queue::Wait(_))));
    }

    #[test]
    fn discord_embed_event_filtering_and_avatar_update() {
        let db = database();
        db.execute_batch(HOOKS_SCHEMA).unwrap();
        db.execute_batch(DISCORD_HOOKS_SCHEMA).unwrap();
        let tx = db.unchecked_transaction().unwrap();
        let created = manage_hook(
            &tx,
            &owner(),
            "create_webhook",
            &json!({
                "project_id": 1,
                "url": "https://discord.com/api/webhooks/123456/tokenabc",
                "format": "discord",
                "events": ["ticket_created", "ticket_completed"],
                "bot_name": "10Tickets Bot",
                "avatar_url": "https://cdn.example.org/bot.png"
            }),
            &[],
        )
        .unwrap();
        assert_eq!(created["format"], "discord");
        assert!(created.get("secret").is_none());
        let hid = created["id"].as_i64().unwrap();

        // Unsubscribed event (ticket_updated) is NOT enqueued.
        emit(&tx, &actor(1), 1, "ticket", 42, "update_ticket", &json!({})).unwrap();
        assert!(matches!(
            claim(&tx, "https://tickets.example.org"),
            Ok(Queue::Wait(_))
        ));

        // Subscribed event (ticket_completed) IS enqueued with rich Discord embed + avatar.
        emit(
            &tx,
            &actor(1),
            1,
            "ticket",
            42,
            "complete_ticket",
            &json!({}),
        )
        .unwrap();
        let Queue::Send(job) = claim(&tx, "https://tickets.example.org").unwrap() else {
            panic!("discord job not queued")
        };
        assert!(job.discord);
        assert_eq!(job.payload["username"], "10Tickets Bot");
        assert_eq!(job.payload["avatar_url"], "https://cdn.example.org/bot.png");
        let embed = &job.payload["embeds"][0];
        assert!(embed["title"].as_str().unwrap().contains("TEN-42"));
        assert_eq!(embed["url"], "https://tickets.example.org/#/1/ticket/42");
        assert!(
            embed["description"]
                .as_str()
                .unwrap()
                .contains("Сессии уже делает Алекс.")
        );
        let author_icon = embed["author"]["icon_url"].as_str().unwrap();
        assert!(author_icon.starts_with("https://tickets.example.org/api/v1/avatar/1/public?"));
        assert_eq!(embed["thumbnail"]["url"], author_icon);
        assert_eq!(
            embed["footer"]["icon_url"],
            "https://cdn.example.org/bot.png"
        );
        assert_eq!(embed["color"], 0x2f9e66);
        finish(&tx, &job, Ok(204)).unwrap();

        // Update events to include ticket_updated and change avatar.
        manage_hook(
            &tx,
            &owner(),
            "update_webhook",
            &json!({
                "project_id": 1,
                "webhook_id": hid,
                "events": ["ticket_updated"],
                "avatar_url": "https://cdn.example.org/v2.png"
            }),
            &[],
        )
        .unwrap();
        emit(&tx, &actor(1), 1, "ticket", 42, "update_ticket", &json!({})).unwrap();
        let Queue::Send(job2) = claim(&tx, "https://tickets.example.org").unwrap() else {
            panic!("updated event not queued")
        };
        assert_eq!(job2.payload["avatar_url"], "https://cdn.example.org/v2.png");
    }
}
