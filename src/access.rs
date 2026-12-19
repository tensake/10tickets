//! Workspace authority and project visibility. Private project membership is
//! always subordinate to workspace membership, including explicit grants.
use crate::{
    auth::{id, string},
    base::{Actor, Error, Result, audit, check_project, emit, now},
    domain,
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};

pub(crate) fn role(tx: &Transaction, u: i64, w: i64) -> Result<String> {
    tx.query_row(
        "SELECT role FROM members WHERE workspace_id=? AND user_id=?",
        [w, u],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(Error::forbidden)
}
pub fn admin(tx: &Transaction, a: &Actor, w: i64) -> Result<String> {
    let role = role(tx, a.user_id, w)?;
    if !matches!(role.as_str(), "owner" | "admin") {
        return Err(Error::forbidden());
    }
    Ok(role)
}
pub fn create_workspace(tx: &Transaction, a: &Actor, name: &str) -> Result<i64> {
    if name.trim().is_empty() || name.len() > 160 {
        return Err(Error::bad("Invalid workspace name"));
    }
    tx.execute(
        "INSERT INTO workspaces(name,created_at) VALUES(?,?)",
        params![name, now()],
    )?;
    let w = tx.last_insert_rowid();
    tx.execute("INSERT INTO members VALUES(?,?,'owner')", [w, a.user_id])?;
    audit(tx, a, Some(w), "create_workspace", w)?;
    Ok(w)
}
pub fn create_project(tx: &Transaction, a: &Actor, w: i64, v: &Value) -> Result<Value> {
    if role(tx, a.user_id, w)? == "viewer" || !a.writable {
        return Err(Error::forbidden());
    }
    let key = string(v, "key", 16)?.to_ascii_uppercase();
    if !key.as_bytes()[0].is_ascii_uppercase()
        || !key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(Error::bad(
            "Key must start with a letter and use letters or digits",
        ));
    }
    let name = string(v, "name", 160)?;
    let private = match v.get("private") {
        Some(x) => x
            .as_bool()
            .ok_or_else(|| Error::bad("Expected boolean private"))?,
        None => false,
    };
    let t = now();
    tx.execute("INSERT INTO projects(workspace_id,name,key,owner_id,private,created_at,updated_at) VALUES(?,?,?,?,?,?,?)",
        params![w,name,key,a.user_id,private,t,t])?;
    let p = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO project_access VALUES(?,?,?)",
        [w, p, a.user_id],
    )?;
    domain::seed(tx, p)?;
    save(tx, a, p, "create_project")
}

pub fn get_project(tx: &Transaction, a: &Actor, p: i64) -> Result<Value> {
    let role = check_project(tx, a, p, false)?;
    Ok(tx.query_row("SELECT id,workspace_id,name,key,description,goals,instructions,constraints_text,priorities,repository,private,owner_id,revision,created_at,updated_at FROM projects WHERE id=?",[p],|r|Ok(json!({
        "id":r.get::<_,i64>(0)?,"workspace_id":r.get::<_,i64>(1)?,"name":r.get::<_,String>(2)?,"key":r.get::<_,String>(3)?,
        "description":r.get::<_,String>(4)?,"goals":r.get::<_,String>(5)?,"instructions":r.get::<_,String>(6)?,
        "constraints":r.get::<_,String>(7)?,"priorities":r.get::<_,String>(8)?,"repository":r.get::<_,String>(9)?,
        "private":r.get::<_,bool>(10)?,"owner_id":r.get::<_,i64>(11)?,"revision":r.get::<_,i64>(12)?,
        "created_at":r.get::<_,i64>(13)?,"updated_at":r.get::<_,i64>(14)?,"role":role
    })))?)
}
fn save(tx: &Transaction, a: &Actor, p: i64, op: &str) -> Result<Value> {
    let project = get_project(tx, a, p)?;
    let rev = id(&project, "revision")?;
    let e = emit(tx, a, p, "project", p, op, &json!({"revision":rev}))?;
    tx.execute(
        "INSERT INTO project_revisions VALUES(?,?,?,?)",
        params![p, rev, project.to_string(), e],
    )?;
    Ok(project)
}
fn edit(tx: &Transaction, a: &Actor, op: &str, v: &Value) -> Result<Value> {
    let p = id(v, "project_id")?;
    let role = check_project(tx, a, p, true)?;
    if v.get("owner_id").is_some() || v.get("new_owner_id").is_some() {
        return Err(Error::bad("Use transfer_project to change owner"));
    }
    let cur = get_project(tx, a, p)?;
    if !matches!(role.as_str(), "owner" | "admin") && cur["owner_id"] != a.user_id {
        return Err(Error::forbidden());
    }
    if cur["revision"] != id(v, "expected_revision")? {
        return Err(Error::new(
            "stale_revision",
            "Reload project before editing",
        ));
    }
    let src = if op == "restore_project" {
        let s: String = tx.query_row(
            "SELECT snapshot FROM project_revisions WHERE project_id=? AND revision=?",
            [p, id(v, "revision")?],
            |r| r.get(0),
        )?;
        serde_json::from_str(&s)?
    } else {
        v.clone()
    };
    for field in [
        "name",
        "description",
        "goals",
        "instructions",
        "constraints",
        "priorities",
        "repository",
    ] {
        if let Some(x) = src.get(field) {
            let text = x
                .as_str()
                .filter(|t| t.len() <= 32768)
                .ok_or_else(|| Error::bad("Invalid project field"))?;
            if field == "name" {
                string(&src, "name", 160)?;
            }
            if field == "repository"
                && !text.is_empty()
                && !text.starts_with("https://")
                && !text.starts_with("http://")
            {
                return Err(Error::bad("Invalid repository link"));
            }
            let column = if field == "constraints" {
                "constraints_text"
            } else {
                field
            };
            tx.execute(
                &format!("UPDATE projects SET {column}=? WHERE id=?"),
                params![text, p],
            )?;
        }
    }
    // Restoring content must not silently make a private project public.
    if op == "update_project"
        && let Some(private) = src.get("private")
    {
        let flag = private
            .as_bool()
            .ok_or_else(|| Error::bad("Invalid visibility"))?;
        tx.execute("UPDATE projects SET private=? WHERE id=?", params![flag, p])?;
    }
    tx.execute(
        "UPDATE projects SET revision=revision+1,updated_at=? WHERE id=?",
        [now(), p],
    )?;
    save(tx, a, p, op)
}
/// This ownership label grants project administration, not a workspace role.
/// Private grants for the prior owner are preserved, and audited separately
/// if revoked. If the new owner already has access, INSERT is a no-op.
pub(crate) fn transfer(tx: &Transaction, a: &Actor, v: &Value) -> Result<Value> {
    let p = id(v, "project_id")?;
    let target = id(v, "new_owner_id")?;
    let expected = id(v, "expected_revision")?;
    let r = check_project(tx, a, p, true)?;
    let cur = get_project(tx, a, p)?;
    let w = id(&cur, "workspace_id")?;
    if a.token_id.is_some()
        || (!matches!(r.as_str(), "owner" | "admin") && cur["owner_id"] != a.user_id)
    {
        return Err(Error::forbidden());
    }
    if cur["revision"] != expected {
        return Err(Error::new(
            "stale_revision",
            "Reload project before changing its owner",
        ));
    }
    let target_role = role(tx, target, w)?;
    if target_role == "viewer" {
        return Err(Error::bad(
            "The new owner must have a writable workspace role",
        ));
    }
    if cur["owner_id"] == target {
        return Ok(cur);
    }
    tx.execute(
        "INSERT OR IGNORE INTO project_access VALUES(?,?,?)",
        [w, p, target],
    )?;
    if tx.execute(
        "UPDATE projects SET owner_id=?,revision=revision+1,updated_at=? WHERE id=? AND revision=?",
        [target, now(), p, expected],
    )? != 1
    {
        return Err(Error::new(
            "stale_revision",
            "Reload project before changing its owner",
        ));
    }
    audit(tx, a, Some(w), "transfer_project", target)?;
    save(tx, a, p, "transfer_project")
}
fn history(tx: &Transaction, a: &Actor, v: &Value) -> Result<Value> {
    let p = id(v, "project_id")?;
    check_project(tx, a, p, false)?;
    let mut q=tx.prepare("SELECT r.revision,r.snapshot,e.username,e.badge,e.user_id,e.token_id,e.created_at FROM project_revisions r JOIN events e ON e.id=r.event_id WHERE r.project_id=? AND revision<? ORDER BY revision DESC LIMIT 5")?;
    let mut rows = q.query([p, v["cursor"].as_i64().unwrap_or(i64::MAX)])?;
    let mut items = vec![];
    while let Some(r) = rows.next()? {
        let snapshot: Value = serde_json::from_str(&r.get::<_, String>(1)?)?;
        items.push(json!({"revision":r.get::<_,i64>(0)?,"snapshot":snapshot,
            "actor":{"username":r.get::<_,String>(2)?,"badge":r.get::<_,Option<String>>(3)?,"user_id":r.get::<_,i64>(4)?,"token_id":r.get::<_,Option<i64>>(5)?},
            "created_at":r.get::<_,i64>(6)?}));
    }
    Ok(page(items, "revision", 5))
}
fn page(items: Vec<Value>, field: &str, n: usize) -> Value {
    let next = if items.len() == n {
        items.last().map(|x| &x[field])
    } else {
        None
    };
    json!({"items":items,"next_cursor":next})
}
fn list(tx: &Transaction, a: &Actor, op: &str, v: &Value) -> Result<Value> {
    let cursor = v["cursor"].as_i64().unwrap_or(0);
    let limit = v["limit"].as_i64().unwrap_or(100).clamp(1, 100);
    let items = match op {
        "list_workspaces" => {
            let mut s=tx.prepare_cached("SELECT w.id,w.name,m.role FROM workspaces w JOIN members m ON w.id=m.workspace_id WHERE m.user_id=? AND w.id>? ORDER BY w.id LIMIT ?")?;
            s.query_map([a.user_id,cursor,limit],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"role":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?
        }
        "list_members" => {
            let w = id(v, "workspace_id")?;
            role(tx, a.user_id, w)?;
            let project = if v.get("project_id").is_some() {
                admin(tx, a, w)?;
                let p = id(v, "project_id")?;
                if !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id=? AND id=?)",
                    [w, p],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(Error::forbidden());
                }
                Some(p)
            } else {
                None
            };
            let mut s=tx.prepare_cached("SELECT u.id,u.username,u.display_name,m.role,u.avatar,u.profile_color,
                EXISTS(SELECT 1 FROM project_visibility pv WHERE pv.user_id=u.id AND pv.project_id=?4)
                FROM users u JOIN members m ON m.user_id=u.id WHERE m.workspace_id=?1 AND u.id>?2 ORDER BY u.id LIMIT ?3")?;
            s.query_map(params![w,cursor,limit,project],|r|{
                let mut user=json!({"id":r.get::<_,i64>(0)?,"username":r.get::<_,String>(1)?,"display_name":r.get::<_,String>(2)?,"role":r.get::<_,String>(3)?,"avatar":r.get::<_,String>(4)?,"profile_color":r.get::<_,String>(5)?});
                if project.is_some(){user["project_access"]=r.get::<_,bool>(6)?.into();}
                Ok(user)
            })?.collect::<rusqlite::Result<Vec<_>>>()?
        }
        _ => {
            let w = v["workspace_id"].as_i64();
            if let Some(w) = w {
                role(tx, a.user_id, w)?;
            }
            let mut s=tx.prepare_cached("SELECT p.id,p.name,p.key,p.workspace_id,p.private,p.owner_id,p.revision,v.role,p.created_at,p.updated_at FROM projects p JOIN project_visibility v ON v.project_id=p.id WHERE v.user_id=? AND (? IS NULL OR p.workspace_id=?) AND p.id>? ORDER BY p.id LIMIT ?")?;
            s.query_map(params![a.user_id,w,w,cursor,limit],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"key":r.get::<_,String>(2)?,"workspace_id":r.get::<_,i64>(3)?,"private":r.get::<_,bool>(4)?,"owner_id":r.get::<_,i64>(5)?,"revision":r.get::<_,i64>(6)?,"role":r.get::<_,String>(7)?,"created_at":r.get::<_,i64>(8)?,"updated_at":r.get::<_,i64>(9)?})))?.collect::<rusqlite::Result<Vec<_>>>()?
        }
    };
    Ok(page(items, "id", limit as usize))
}
pub fn manage(tx: &Transaction, a: &Actor, op: &str, v: &Value) -> Result<Value> {
    let w = id(v, "workspace_id")?;
    let who = admin(tx, a, w)?;
    let target = id(v, "user_id")?;
    let old = role(tx, target, w)?;
    if op == "set_project_access" {
        let p = id(v, "project_id")?;
        let granted = v["granted"]
            .as_bool()
            .ok_or_else(|| Error::bad("granted must be boolean"))?;
        let owner: i64 = tx
            .query_row(
                "SELECT owner_id FROM projects WHERE id=? AND workspace_id=?",
                [p, w],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(Error::forbidden)?;
        if !granted && owner == target {
            return Err(Error::new(
                "conflict",
                "Transfer project ownership before revoking its owner's access",
            ));
        }
        if granted {
            tx.execute(
                "INSERT OR IGNORE INTO project_access VALUES(?,?,?)",
                [w, p, target],
            )?;
        } else {
            tx.execute(
                "DELETE FROM project_access WHERE workspace_id=? AND project_id=? AND user_id=?",
                [w, p, target],
            )?;
        }
        emit(
            tx,
            a,
            p,
            "membership",
            target,
            op,
            &json!({"granted":granted}),
        )?;
    } else {
        let new = if op == "remove_member" {
            ""
        } else {
            string(v, "role", 10)?
        };
        if who != "owner"
            && (matches!(old.as_str(), "admin" | "owner") || matches!(new, "owner" | "admin"))
        {
            return Err(Error::forbidden());
        }
        if old == "owner"
            && new != "owner"
            && tx.query_row(
                "SELECT count(*) FROM members WHERE workspace_id=? AND role='owner'",
                [w],
                |r| r.get::<_, i64>(0),
            )? <= 1
        {
            return Err(Error::new("conflict", "Cannot remove the last owner"));
        }
        if matches!(new, "" | "viewer")
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id=? AND owner_id=?)",
                [w, target],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(Error::new(
                "conflict",
                "Transfer ownership of this member's projects first",
            ));
        }
        if new.is_empty() {
            tx.execute(
                "DELETE FROM members WHERE workspace_id=? AND user_id=?",
                [w, target],
            )?;
        } else {
            if !matches!(new, "owner" | "admin" | "member" | "viewer") {
                return Err(Error::bad("Invalid role"));
            }
            tx.execute(
                "UPDATE members SET role=? WHERE workspace_id=? AND user_id=?",
                params![new, w, target],
            )?;
        }
        tx.execute(
            "DELETE FROM invites WHERE created_by=? AND workspace_id=?",
            [target, w],
        )?;
    }
    audit(tx, a, Some(w), op, target)?;
    Ok(json!({"ok":true}))
}

pub fn run(tx: &Transaction, a: &Actor, op: &str, v: &Value) -> Option<Result<Value>> {
    Some(match op {
        "list_workspaces" | "list_members" | "list_projects" => list(tx, a, op, v),
        "get_project" => id(v, "project_id").and_then(|p| get_project(tx, a, p)),
        "list_project_history" => history(tx, a, v),
        "create_workspace" => string(v, "name", 160).and_then(|name| {
            Ok(json!({"id":create_workspace(tx,a,name)?,"name":name,"role":"owner"}))
        }),
        "create_project" => id(v, "workspace_id").and_then(|w| create_project(tx, a, w, v)),
        "update_project" | "restore_project" => edit(tx, a, op, v),
        _ => return None,
    })
}
