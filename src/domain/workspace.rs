//! Workspace reads always resolve visibility inside the authenticated transaction.
//! No client-supplied project list or cached membership can grant access.
use super::*;
use crate::{access::role, base::audit};

pub(super) fn run(tx: &Tx<'_>, a: &Actor, op: &str, v: &Value) -> Result<Value> {
    reject_identity(v)?;
    let w = required_int(v, "workspace_id")?;
    let member = role(tx, a.user_id, w)?;
    if op == "list_ideas" {
        let (limit, offset) = page(v)?;
        let mut stmt=tx.prepare_cached("SELECT i.id,i.title,i.description,i.created_at,i.author_id,u.username,i.revision
           FROM ideas i JOIN users u ON u.id=i.author_id WHERE i.workspace_id=? AND i.archived=? ORDER BY i.id DESC LIMIT ? OFFSET ?")?;
        let rows=stmt.query_map(params![w,flag(v,"archived")?,limit+1,offset], |r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?,"description":r.get::<_,String>(2)?,
            "created_at":r.get::<_,i64>(3)?,"user_id":r.get::<_,i64>(4)?,"username":r.get::<_,String>(5)?,"revision":r.get::<_,i64>(6)?
        })))?;
        return paged(rows.map(|r| r.map_err(Error::from)), limit, offset);
    }
    if matches!(op, "create_idea" | "update_idea") {
        if !a.writable || member == "viewer" {
            return Err(Error::forbidden());
        }
        if op == "create_idea" {
            let id = insert(
                tx,
                a,
                w,
                nonempty(v, "title", 512)?,
                opt_text(v, "description", 65536)?,
            )?;
            return Ok(json!({"id":id,"revision":1}));
        }
        let id = required_int(v, "idea_id")?;
        let (author, rev) = tx.query_row(
            "SELECT author_id,revision FROM ideas WHERE id=? AND workspace_id=?",
            [id, w],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
        if author != a.user_id && !matches!(member.as_str(), "owner" | "admin") {
            return Err(Error::forbidden());
        }
        revision(v, rev)?;
        if v.get("archived").is_some() {
            tx.execute(
                "UPDATE ideas SET archived=?,revision=revision+1 WHERE id=?",
                params![flag(v, "archived")?, id],
            )?;
        } else {
            tx.execute(
                "UPDATE ideas SET title=?,description=?,revision=revision+1 WHERE id=?",
                params![
                    nonempty(v, "title", 512)?.trim(),
                    opt_text(v, "description", 65536)?,
                    id
                ],
            )?;
        }
        audit(tx, a, Some(w), op, id)?;
        return Ok(json!({"id":id,"revision":rev+1}));
    }

    let projects:String=tx.query_row("SELECT json_group_array(p.id) FROM projects p JOIN project_visibility v ON v.project_id=p.id WHERE p.workspace_id=? AND v.user_id=?", [w,a.user_id],|r|r.get(0))?;
    match op {
        "list_workspace_tickets" => tickets::list(tx, a, &projects, v, false),
        "get_workspace_dashboard" => workflow::dashboard(tx, &projects, v),
        "get_workspace_states" => {
            let mut stmt=tx.prepare_cached("SELECT name,category,icon,min(position) FROM ticket_states WHERE project_id IN (SELECT value FROM json_each(?)) GROUP BY name ORDER BY min(position),name")?;
            let states=stmt.query_map([projects],|r|Ok(json!({"name":r.get::<_,String>(0)?,"category":r.get::<_,String>(1)?,"icon":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!({"states":states}))
        }
        _ => {
            let (limit, offset) = page(v)?;
            let (table, fields, filter, condition) = match op {
                "list_workspace_inbox" => (
                    "inbox",
                    "json_extract(i.actor,'$.user_id'),json_extract(i.actor,'$.username'),i.status,substr(i.text,1,240)",
                    "((?2='' AND i.status!='archived') OR i.status=?2)",
                    opt_text(v, "status", 20)?.to_owned(),
                ),
                "list_workspace_documents" | "list_workspace_discussions" => (
                    if op == "list_workspace_documents" {
                        "documents"
                    } else {
                        "discussions"
                    },
                    "i.author_id,(SELECT username FROM users WHERE id=i.author_id),'',''",
                    "i.archived=?2",
                    i64::from(flag(v, "archived")?).to_string(),
                ),
                _ => return Err(Error::bad("Unknown workspace read")),
            };
            let mut stmt = tx.prepare_cached(&format!(
                "SELECT i.id,i.project_id,i.title,i.updated_at,i.revision,{fields}
                FROM {table} i WHERE i.project_id IN (SELECT value FROM json_each(?1)) AND {filter}
                ORDER BY i.id DESC LIMIT ?3 OFFSET ?4"
            ))?;
            let rows=stmt.query_map(params![projects,condition,limit+1,offset],|r|Ok(json!({
                "id":r.get::<_,i64>(0)?,"project_id":r.get::<_,i64>(1)?,"title":r.get::<_,String>(2)?,
                "updated_at":r.get::<_,i64>(3)?,"revision":r.get::<_,i64>(4)?,
                "user_id":r.get::<_,i64>(5)?,"username":r.get::<_,String>(6)?,
                "status":r.get::<_,String>(7)?,"text":r.get::<_,String>(8)?
            })))?;
            paged(rows.map(|r| r.map_err(Error::from)), limit, offset)
        }
    }
}

pub(super) fn insert(
    tx: &Tx<'_>,
    a: &Actor,
    w: i64,
    title: &str,
    description: &str,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO ideas(workspace_id,author_id,title,description,created_at) VALUES(?,?,?,?,?)",
        params![w, a.user_id, title.trim(), description, now()],
    )?;
    let id = tx.last_insert_rowid();
    audit(tx, a, Some(w), "create_idea", id)?;
    Ok(id)
}
