//! GitHub project integration: signed inbound webhooks (X-Hub-Signature-256),
//! automatic PR/commit/issue linking, and optional status transitions on PR open/merge.
use crate::base::{Actor, App, Error, Result, check_project, emit, now};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::HeaderMap,
    routing::post,
};
use hmac::{Hmac, KeyInit, Mac};
use rand::{RngCore, rngs::OsRng};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use sha2::Sha256;
use std::collections::BTreeSet;
use subtle::ConstantTimeEq;

pub const SCHEMA: &str = include_str!("../migrations/012_github_integration.sql");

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

/// Normalize either `owner/repo` or `https://github.com/owner/repo(.git)` into `owner/repo`.
pub fn normalize_repo(input: &str) -> Result<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let stripped = raw
        .strip_prefix("https://github.com/")
        .or_else(|| raw.strip_prefix("http://github.com/"))
        .or_else(|| raw.strip_prefix("github.com/"))
        .unwrap_or(raw)
        .trim_matches('/')
        .strip_suffix(".git")
        .unwrap_or_else(|| {
            raw.strip_prefix("https://github.com/")
                .or_else(|| raw.strip_prefix("http://github.com/"))
                .or_else(|| raw.strip_prefix("github.com/"))
                .unwrap_or(raw)
                .trim_matches('/')
        });
    let mut parts = stripped.split('/');
    let (Some(owner), Some(repo), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(Error::bad(
            "Expected GitHub repository as owner/repo or https://github.com/owner/repo",
        ));
    };
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            && s != "."
            && s != ".."
    };
    if !valid(owner) || !valid(repo) {
        return Err(Error::bad("Invalid GitHub repository name"));
    }
    Ok(format!("{owner}/{repo}"))
}

fn generate_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Error::internal())?;
    Ok(hex::encode(bytes))
}

pub fn get_config(tx: &Transaction<'_>, actor: &Actor, args: &Value) -> Result<Value> {
    let project = args["project_id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::bad("Invalid project_id"))?;
    admin(tx, actor, project, false)?;
    let existing = tx
        .query_row(
            "SELECT repo,auto_link_pr,auto_transition,enabled,webhook_secret!='',updated_at
             FROM github_integrations WHERE project_id=?",
            [project],
            |r| {
                Ok(json!({
                    "project_id": project,
                    "repo": r.get::<_, String>(0)?,
                    "auto_link_pr": r.get::<_, i64>(1)? != 0,
                    "auto_transition": r.get::<_, i64>(2)? != 0,
                    "enabled": r.get::<_, i64>(3)? != 0,
                    "has_secret": r.get::<_, bool>(4)?,
                    "updated_at": r.get::<_, i64>(5)?,
                }))
            },
        )
        .optional()?;
    if let Some(cfg) = existing {
        return Ok(cfg);
    }
    let repo_url: String = tx
        .query_row(
            "SELECT repository FROM projects WHERE id=?",
            [project],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    let suggested = normalize_repo(&repo_url).unwrap_or_default();
    Ok(json!({
        "project_id": project,
        "repo": suggested,
        "auto_link_pr": true,
        "auto_transition": true,
        "enabled": false,
        "has_secret": false,
        "updated_at": null,
    }))
}

/// Called only after human session password/OTP confirmation in `auth::manage`.
pub(crate) fn configure(tx: &Transaction<'_>, actor: &Actor, args: &Value) -> Result<Value> {
    let project = args["project_id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::bad("Invalid project_id"))?;
    admin(tx, actor, project, true)?;
    let repo = normalize_repo(args["repo"].as_str().unwrap_or(""))?;
    let enabled = args["enabled"].as_bool().unwrap_or(false);
    let auto_link_pr = args["auto_link_pr"].as_bool().unwrap_or(true);
    let auto_transition = args["auto_transition"].as_bool().unwrap_or(true);
    let rotate = args["rotate_secret"].as_bool().unwrap_or(false);
    let existing_secret: Option<String> = tx
        .query_row(
            "SELECT webhook_secret FROM github_integrations WHERE project_id=?",
            [project],
            |r| r.get(0),
        )
        .optional()?;
    let need_secret = rotate
        || (enabled
            && existing_secret
                .as_deref()
                .is_none_or(|s| s.trim().is_empty()));
    let (secret_to_store, returned_secret) = if need_secret {
        let s = generate_secret()?;
        (s.clone(), Some(s))
    } else {
        (existing_secret.unwrap_or_default(), None)
    };
    let stamp = now();
    tx.execute(
        "INSERT INTO github_integrations(project_id,repo,webhook_secret,auto_link_pr,auto_transition,enabled,created_by,updated_at)
         VALUES(?,?,?,?,?,?,?,?)
         ON CONFLICT(project_id) DO UPDATE SET
           repo=excluded.repo,
           webhook_secret=excluded.webhook_secret,
           auto_link_pr=excluded.auto_link_pr,
           auto_transition=excluded.auto_transition,
           enabled=excluded.enabled,
           updated_at=excluded.updated_at",
        params![
            project,
            repo,
            secret_to_store,
            auto_link_pr as i64,
            auto_transition as i64,
            enabled as i64,
            actor.user_id,
            stamp
        ],
    )?;
    // Sync project.repository if currently empty and a GitHub repo was configured.
    if !repo.is_empty() {
        let full_url = format!("https://github.com/{repo}");
        tx.execute(
            "UPDATE projects SET repository=? WHERE id=? AND repository=''",
            params![full_url, project],
        )?;
    }
    emit(
        tx,
        actor,
        project,
        "project",
        project,
        "configure_github_integration",
        &json!({"enabled": enabled, "repo": repo}),
    )?;
    let mut out = get_config(tx, actor, &json!({"project_id": project}))?;
    if let Some(secret) = returned_secret {
        out["webhook_secret"] = json!(secret);
    }
    Ok(out)
}

pub fn ticket_links(tx: &Transaction<'_>, ticket_id: i64) -> Result<Vec<Value>> {
    let mut stmt = match tx.prepare_cached(
        "SELECT id,kind,repo,number,ref_id,title,url,state,branch,author,updated_at
         FROM github_links WHERE ticket_id=? ORDER BY updated_at DESC, id DESC LIMIT 32",
    ) {
        Ok(s) => s,
        Err(rusqlite::Error::SqliteFailure(_, Some(ref msg)))
            if msg.contains("no such table") =>
        {
            return Ok(vec![]);
        }
        Err(e) => return Err(e.into()),
    };
    let rows = stmt
        .query_map([ticket_id], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "kind": r.get::<_, String>(1)?,
                "repo": r.get::<_, String>(2)?,
                "number": r.get::<_, Option<i64>>(3)?,
                "ref_id": r.get::<_, String>(4)?,
                "title": r.get::<_, String>(5)?,
                "url": r.get::<_, String>(6)?,
                "state": r.get::<_, String>(7)?,
                "branch": r.get::<_, String>(8)?,
                "author": r.get::<_, String>(9)?,
                "updated_at": r.get::<_, i64>(10)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Find all unique ticket sequence numbers referenced as `<KEY>-<NUM>` in `text`.
pub fn extract_ticket_seqs(project_key: &str, text: &str) -> Vec<i64> {
    if project_key.is_empty() || text.is_empty() {
        return vec![];
    }
    let key = project_key.to_ascii_uppercase();
    let bytes = text.as_bytes();
    let kbytes = key.as_bytes();
    let mut seqs = BTreeSet::new();
    let mut i = 0;
    while i + kbytes.len() + 2 <= bytes.len() {
        let boundary_before = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if boundary_before
            && bytes[i..i + kbytes.len()]
                .iter()
                .zip(kbytes.iter())
                .all(|(a, b)| a.to_ascii_uppercase() == *b)
            && bytes[i + kbytes.len()] == b'-'
        {
            let start = i + kbytes.len() + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            let boundary_after = end > start
                && (end == bytes.len()
                    || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_'));
            if boundary_after
                && let Ok(seq) = text[start..end].parse::<i64>()
                && seq > 0
            {
                seqs.insert(seq);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    seqs.into_iter().collect()
}

pub fn verify_signature(secret: &str, header_val: &str, body: &[u8]) -> bool {
    let Some(hex_sig) = header_val.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(provided) = hex::decode(hex_sig) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    bool::from(expected.as_slice().ct_eq(provided.as_slice()))
}

fn sanitize_github_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.len() <= 1024
        && (trimmed.starts_with("https://github.com/") || trimmed.starts_with("http://github.com/"))
        && !trimmed.chars().any(char::is_whitespace)
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn upsert_link(
    tx: &Transaction<'_>,
    project_id: i64,
    ticket_id: i64,
    kind: &str,
    repo: &str,
    number: Option<i64>,
    ref_id: &str,
    title: &str,
    url: &str,
    state: &str,
    branch: &str,
    author: &str,
    append_to_ticket_links: bool,
) -> Result<()> {
    let stamp = now();
    let title: String = title.chars().take(240).collect();
    let branch: String = branch.chars().take(160).collect();
    let author: String = author.chars().take(80).collect();
    tx.execute(
        "INSERT INTO github_links(project_id,ticket_id,kind,repo,number,ref_id,title,url,state,branch,author,updated_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(ticket_id, kind, url) DO UPDATE SET
           title=excluded.title,
           state=excluded.state,
           branch=excluded.branch,
           author=excluded.author,
           updated_at=excluded.updated_at",
        params![
            project_id,
            ticket_id,
            kind,
            repo,
            number,
            ref_id,
            title,
            url,
            state,
            branch,
            author,
            stamp
        ],
    )?;
    if append_to_ticket_links {
        let raw_links: String =
            tx.query_row("SELECT links FROM tickets WHERE id=?", [ticket_id], |r| {
                r.get(0)
            })?;
        let mut links: Vec<String> = serde_json::from_str(&raw_links).unwrap_or_default();
        if links.len() < 16 && !links.iter().any(|l| l == url) {
            links.push(url.to_owned());
            tx.execute(
                "UPDATE tickets SET links=?,updated_at=? WHERE id=?",
                params![serde_json::to_string(&links)?, stamp, ticket_id],
            )?;
        }
    }
    Ok(())
}

fn auto_transition_ticket(
    tx: &Transaction<'_>,
    actor: &Actor,
    project_id: i64,
    ticket_id: i64,
    target_category: &str,
    allowed_source_categories: &[&str],
    detail: Value,
) -> Result<bool> {
    let (status, category, archived, rev): (String, String, i64, i64) = tx.query_row(
        "SELECT t.status,s.category,t.archived,t.revision
         FROM tickets t JOIN ticket_states s ON s.project_id=t.project_id AND s.name=t.status
         WHERE t.id=? AND t.project_id=?",
        [ticket_id, project_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if archived != 0 || !allowed_source_categories.contains(&category.as_str()) {
        return Ok(false);
    }
    let Some(target_status) = tx
        .query_row(
            "SELECT s.name FROM ticket_states s
             JOIN ticket_transitions tr ON s.project_id=tr.project_id AND s.name=tr.dst
             WHERE tr.project_id=? AND tr.src=? AND s.category=?
             ORDER BY s.position,s.name LIMIT 1",
            params![project_id, status, target_category],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(false);
    };
    let stamp = now();
    let new_rev = rev + 1;
    tx.execute(
        "UPDATE tickets SET status=?,revision=?,updated_at=? WHERE id=? AND revision=?",
        params![target_status, new_rev, stamp, ticket_id, rev],
    )?;
    if matches!(target_category, "done" | "cancelled") {
        tx.execute(
            "DELETE FROM claims WHERE entity='ticket' AND entity_id=?",
            [ticket_id],
        )?;
    }
    let mut snap: Value = tx.query_row(
        "SELECT json_object('title',title,'description',description,'status',status,'type',type,
            'priority',priority,'assignee_id',assignee_id,'parent_id',parent_id,'milestone_id',milestone_id,
            'estimate',estimate,'due_at',due_at,'labels',json(labels),'criteria',json(criteria),'links',json(links))
         FROM tickets WHERE id=?",
        [ticket_id],
        |r| {
            let s: String = r.get(0)?;
            Ok(serde_json::from_str(&s).unwrap_or_else(|_| json!({})))
        },
    )?;
    snap["relations"] = tx.query_row(
        "SELECT json_group_array(json_object('kind',kind,'other_id',other_id))
         FROM ticket_links WHERE ticket_id=?",
        [ticket_id],
        |r| {
            let s: String = r.get(0)?;
            Ok(serde_json::from_str(&s).unwrap_or_else(|_| json!([])))
        },
    )?;
    let who = json!({"user_id":actor.user_id,"username":actor.username,"token_id":null,"badge":"GitHub"});
    tx.execute(
        "INSERT INTO ticket_revisions(ticket_id,revision,actor,action,snapshot,created_at) VALUES(?,?,?,?,?,?)",
        params![ticket_id, new_rev, who.to_string(), "transition_ticket", snap.to_string(), stamp],
    )?;
    emit(
        tx,
        actor,
        project_id,
        "ticket",
        ticket_id,
        "transition_ticket",
        &json!({"revision": new_rev, "status": target_status, "detail": detail}),
    )?;
    Ok(true)
}

pub fn process_webhook(
    tx: &Transaction<'_>,
    project_id: i64,
    event_type: &str,
    signature_header: &str,
    body: &[u8],
) -> Result<Value> {
    let Some((repo_cfg, secret, auto_link, auto_trans, enabled, created_by, project_key, owner_name)) = tx
        .query_row(
            "SELECT g.repo,g.webhook_secret,g.auto_link_pr,g.auto_transition,g.enabled,g.created_by,p.key,u.username
             FROM github_integrations g
             JOIN projects p ON p.id=g.project_id
             JOIN users u ON u.id=g.created_by
             WHERE g.project_id=?",
            [project_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                    r.get::<_, i64>(3)? != 0,
                    r.get::<_, i64>(4)? != 0,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            },
        )
        .optional()?
    else {
        return Err(Error::new("not_found", "GitHub integration not configured"));
    };
    if !enabled || secret.is_empty() {
        return Err(Error::forbidden());
    }
    if !verify_signature(&secret, signature_header, body) {
        return Err(Error::auth());
    }
    let payload: Value = serde_json::from_slice(body)?;
    if event_type == "ping" {
        return Ok(json!({"ok": true, "event": "ping"}));
    }
    let payload_repo = payload["repository"]["full_name"]
        .as_str()
        .unwrap_or_default();
    if !repo_cfg.is_empty()
        && !payload_repo.is_empty()
        && !repo_cfg.eq_ignore_ascii_case(payload_repo)
    {
        return Err(Error::forbidden());
    }
    let repo_label = if !payload_repo.is_empty() {
        payload_repo
    } else {
        repo_cfg.as_str()
    };
    let actor = Actor {
        user_id: created_by,
        username: owner_name,
        token_id: None,
        badge: Some("GitHub".into()),
        writable: true,
    };
    let mut linked = 0usize;
    let mut transitioned = 0usize;

    match event_type {
        "pull_request" => {
            let pr = &payload["pull_request"];
            let action = payload["action"].as_str().unwrap_or("");
            let Some(url) = pr["html_url"].as_str().and_then(sanitize_github_url) else {
                return Ok(json!({"ok": true, "linked": 0, "transitioned": 0}));
            };
            let number = pr["number"].as_i64();
            let title = pr["title"].as_str().unwrap_or("");
            let body_text = pr["body"].as_str().unwrap_or("");
            let branch = pr["head"]["ref"].as_str().unwrap_or("");
            let author = pr["user"]["login"].as_str().unwrap_or("");
            let merged = pr["merged"].as_bool().unwrap_or(false);
            let draft = pr["draft"].as_bool().unwrap_or(false);
            let state = if merged {
                "merged"
            } else if pr["state"].as_str() == Some("closed") {
                "closed"
            } else if draft {
                "draft"
            } else {
                "open"
            };
            let search_text = format!("{title}\n{body_text}\n{branch}");
            let seqs = extract_ticket_seqs(&project_key, &search_text);
            let ref_id = number.map(|n| n.to_string()).unwrap_or_default();
            for seq in seqs {
                let Some(ticket_id) = tx
                    .query_row(
                        "SELECT id FROM tickets WHERE project_id=? AND seq=?",
                        [project_id, seq],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                else {
                    continue;
                };
                if auto_link {
                    upsert_link(
                        tx,
                        project_id,
                        ticket_id,
                        "pr",
                        repo_label,
                        number,
                        &ref_id,
                        title,
                        &url,
                        state,
                        branch,
                        author,
                        true,
                    )?;
                    linked += 1;
                }
                if auto_trans {
                    if action == "closed" && merged {
                        if auto_transition_ticket(
                            tx,
                            &actor,
                            project_id,
                            ticket_id,
                            "done",
                            &["backlog", "ready", "active", "review"],
                            json!({"github_pr": number, "state": "merged", "url": url}),
                        )? {
                            transitioned += 1;
                        }
                    } else if !draft
                        && matches!(action, "opened" | "reopened" | "ready_for_review")
                        && auto_transition_ticket(
                            tx,
                            &actor,
                            project_id,
                            ticket_id,
                            "review",
                            &["ready", "active"],
                            json!({"github_pr": number, "state": "open", "url": url}),
                        )?
                    {
                        transitioned += 1;
                    }
                }
            }
        }
        "push" => {
            if auto_link {
                let branch = payload["ref"]
                    .as_str()
                    .unwrap_or("")
                    .strip_prefix("refs/heads/")
                    .unwrap_or("");
                if let Some(commits) = payload["commits"].as_array() {
                    for commit in commits.iter().take(20) {
                        let msg = commit["message"].as_str().unwrap_or("");
                        let Some(url) = commit["url"].as_str().and_then(sanitize_github_url) else {
                            continue;
                        };
                        let sha = commit["id"].as_str().unwrap_or("");
                        let short: String = sha.chars().take(7).collect();
                        let title = msg.lines().next().unwrap_or("");
                        let author = commit["author"]["username"]
                            .as_str()
                            .or_else(|| commit["author"]["name"].as_str())
                            .unwrap_or("");
                        for seq in extract_ticket_seqs(&project_key, msg) {
                            let Some(ticket_id) = tx
                                .query_row(
                                    "SELECT id FROM tickets WHERE project_id=? AND seq=?",
                                    [project_id, seq],
                                    |r| r.get::<_, i64>(0),
                                )
                                .optional()?
                            else {
                                continue;
                            };
                            upsert_link(
                                tx,
                                project_id,
                                ticket_id,
                                "commit",
                                repo_label,
                                None,
                                &short,
                                title,
                                &url,
                                "pushed",
                                branch,
                                author,
                                false,
                            )?;
                            linked += 1;
                        }
                    }
                }
            }
        }
        "issues" => {
            if auto_link {
                let issue = &payload["issue"];
                if let Some(url) = issue["html_url"].as_str().and_then(sanitize_github_url) {
                    let number = issue["number"].as_i64();
                    let title = issue["title"].as_str().unwrap_or("");
                    let body_text = issue["body"].as_str().unwrap_or("");
                    let state = issue["state"].as_str().unwrap_or("open");
                    let author = issue["user"]["login"].as_str().unwrap_or("");
                    let ref_id = number.map(|n| n.to_string()).unwrap_or_default();
                    for seq in extract_ticket_seqs(&project_key, &format!("{title}\n{body_text}")) {
                        let Some(ticket_id) = tx
                            .query_row(
                                "SELECT id FROM tickets WHERE project_id=? AND seq=?",
                                [project_id, seq],
                                |r| r.get::<_, i64>(0),
                            )
                            .optional()?
                        else {
                            continue;
                        };
                        upsert_link(
                            tx,
                            project_id,
                            ticket_id,
                            "issue",
                            repo_label,
                            number,
                            &ref_id,
                            title,
                            &url,
                            state,
                            "",
                            author,
                            true,
                        )?;
                        linked += 1;
                    }
                }
            }
        }
        _ => {}
    }
    Ok(json!({"ok": true, "linked": linked, "transitioned": transitioned}))
}

pub fn router() -> Router<App> {
    Router::new()
        .route("/api/v1/github/webhook/{project}", post(webhook))
        .layer(DefaultBodyLimit::max(256 * 1024))
}

async fn webhook(
    State(app): State<App>,
    Path(project): Path<i64>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let result = app
        .db
        .call(move |tx| process_webhook(tx, project, &event, &signature, &body))
        .await?;
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{access, base, domain};
    use rusqlite::Connection;

    fn sign(secret: &str, body: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(body);
        format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
    }

    fn setup() -> (Connection, Actor, i64, i64) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        for sql in [
            include_str!("../migrations/001_core.sql"),
            domain::SCHEMA,
            crate::collab::SCHEMA,
            crate::collab::FILES_SCHEMA,
            crate::collab::HOOKS_SCHEMA,
            include_str!("../migrations/006_workflow_revision.sql"),
            include_str!("../migrations/007_preferences.sql"),
            include_str!("../migrations/008_instance.sql"),
            include_str!("../migrations/009_workspace.sql"),
            include_str!("../migrations/010_snow.sql"),
            include_str!("../migrations/011_profile_color.sql"),
            SCHEMA,
        ] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute(
            "INSERT INTO users(username,password_hash,display_name,created_at) VALUES('ten','hash','Ten',1)",
            [],
        )
        .unwrap();
        let owner = Actor {
            user_id: 1,
            username: "ten".into(),
            token_id: None,
            badge: None,
            writable: true,
        };
        let tx = conn.unchecked_transaction().unwrap();
        let ws = access::create_workspace(&tx, &owner, "Main").unwrap();
        let p = access::create_project(&tx, &owner, ws, &json!({"name":"10Tickets","key":"TENT"}))
            .unwrap();
        let pid = p["id"].as_i64().unwrap();
        let t = domain::run(
            &tx,
            &owner,
            "create_ticket",
            &json!({"project_id": pid, "title": "GitHub test", "status": "ready"}),
        )
        .unwrap()
        .unwrap();
        let tid = t["id"].as_i64().unwrap();
        tx.commit().unwrap();
        (conn, owner, pid, tid)
    }

    #[test]
    fn extract_keys_is_exact_and_case_insensitive() {
        assert_eq!(
            extract_ticket_seqs("TENT", "Fixes tent-10 and TENT-2, ignores XTENT-3 and TENT-10a"),
            vec![2, 10]
        );
        assert_eq!(extract_ticket_seqs("TENT", "feat/tent-42-github-pr"), vec![42]);
    }

    #[test]
    fn repo_normalization_accepts_slug_and_urls() {
        assert_eq!(
            normalize_repo("https://github.com/tensake/10tickets.git").unwrap(),
            "tensake/10tickets"
        );
        assert_eq!(
            normalize_repo("tensake/10tickets").unwrap(),
            "tensake/10tickets"
        );
        assert!(normalize_repo("https://evil.example/a/b").is_err());
        assert!(normalize_repo("onlyone").is_err());
    }

    #[test]
    fn github_webhook_links_pr_and_transitions_on_open_and_merge() {
        let (conn, owner, pid, tid) = setup();
        let secret = {
            let tx = conn.unchecked_transaction().unwrap();
            let cfg = configure(
                &tx,
                &owner,
                &json!({
                    "project_id": pid,
                    "repo": "https://github.com/tensake/10tickets",
                    "enabled": true,
                    "auto_link_pr": true,
                    "auto_transition": true
                }),
            )
            .unwrap();
            let secret = cfg["webhook_secret"].as_str().unwrap().to_owned();
            assert_eq!(secret.len(), 64);
            let read = get_config(&tx, &owner, &json!({"project_id": pid})).unwrap();
            assert!(read.get("webhook_secret").is_none());
            assert_eq!(read["has_secret"], true);
            assert_eq!(read["repo"], "tensake/10tickets");
            tx.commit().unwrap();
            secret
        };

        // Bad signature is rejected.
        {
            let tx = conn.unchecked_transaction().unwrap();
            let err = process_webhook(&tx, pid, "ping", "sha256=00", b"{}").unwrap_err();
            assert_eq!(err.code, "unauthorized");
        }

        // PR opened -> links PR & moves ready ticket to review.
        let opened = serde_json::to_vec(&json!({
            "action": "opened",
            "repository": {"full_name": "tensake/10tickets"},
            "pull_request": {
                "number": 7,
                "title": "Implement GitHub integration (TENT-1)",
                "body": "Links PR to ticket",
                "html_url": "https://github.com/tensake/10tickets/pull/7",
                "state": "open",
                "draft": false,
                "merged": false,
                "head": {"ref": "feat/tent-1-github"},
                "user": {"login": "tensake"}
            }
        }))
        .unwrap();
        {
            let tx = conn.unchecked_transaction().unwrap();
            let res =
                process_webhook(&tx, pid, "pull_request", &sign(&secret, &opened), &opened)
                    .unwrap();
            assert_eq!(res["linked"], 1);
            assert_eq!(res["transitioned"], 1);
            let ticket = domain::run(&tx, &owner, "get_ticket", &json!({"ticket_id": tid}))
                .unwrap()
                .unwrap();
            assert_eq!(ticket["status"], "review");
            assert_eq!(
                ticket["links"],
                json!(["https://github.com/tensake/10tickets/pull/7"])
            );
            assert_eq!(ticket["github_links"][0]["state"], "open");
            assert_eq!(ticket["github_links"][0]["number"], 7);
            tx.commit().unwrap();
        }

        // PR merged -> updates state to merged & moves ticket to done.
        let merged = serde_json::to_vec(&json!({
            "action": "closed",
            "repository": {"full_name": "tensake/10tickets"},
            "pull_request": {
                "number": 7,
                "title": "Implement GitHub integration (TENT-1)",
                "body": "Closes TENT-1",
                "html_url": "https://github.com/tensake/10tickets/pull/7",
                "state": "closed",
                "draft": false,
                "merged": true,
                "head": {"ref": "feat/tent-1-github"},
                "user": {"login": "tensake"}
            }
        }))
        .unwrap();
        {
            let tx = conn.unchecked_transaction().unwrap();
            let res =
                process_webhook(&tx, pid, "pull_request", &sign(&secret, &merged), &merged)
                    .unwrap();
            assert_eq!(res["linked"], 1);
            assert_eq!(res["transitioned"], 1);
            let ticket = domain::run(&tx, &owner, "get_ticket", &json!({"ticket_id": tid}))
                .unwrap()
                .unwrap();
            assert_eq!(ticket["status"], "done");
            assert_eq!(ticket["github_links"][0]["state"], "merged");
            tx.commit().unwrap();
        }

        // Push event -> links commits to ticket.
        let push = serde_json::to_vec(&json!({
            "ref": "refs/heads/main",
            "repository": {"full_name": "tensake/10tickets"},
            "commits": [{
                "id": "abcdef1234567890",
                "message": "TENT-1: add webhook verification",
                "url": "https://github.com/tensake/10tickets/commit/abcdef1234567890",
                "author": {"username": "tensake"}
            }]
        }))
        .unwrap();
        {
            let tx = conn.unchecked_transaction().unwrap();
            let res =
                process_webhook(&tx, pid, "push", &sign(&secret, &push), &push).unwrap();
            assert_eq!(res["linked"], 1);
            let links = ticket_links(&tx, tid).unwrap();
            assert_eq!(links.len(), 2);
            assert!(links.iter().any(|l| l["kind"] == "commit" && l["ref_id"] == "abcdef1"));
            let _ = base::now();
            tx.commit().unwrap();
        }
    }
}
