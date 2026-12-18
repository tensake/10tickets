use super::*;

const STATES: [(&str, &str, &str); 7] = [
    ("backlog", "slate", "archive"),
    ("ready", "sky", "circle"),
    ("active", "blue", "play"),
    ("blocked", "red", "lock"),
    ("review", "yellow", "search"),
    ("done", "green", "check"),
    ("cancelled", "grey", "x"),
];
pub fn seed(tx: &Tx<'_>, project: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO ticket_sequence(project_id) VALUES(?)",
        [project],
    )?;
    for (position, (state, colour, icon)) in STATES.iter().enumerate() {
        tx.execute("INSERT INTO ticket_states(project_id,name,category,colour,icon,position,initial) VALUES(?1,?2,?2,?3,?4,?5,?6)",params![project,state,colour,icon,position as i64,position==0])?;
    }
    tx.execute("INSERT INTO ticket_transitions(project_id,src,dst) SELECT a.project_id,a.name,b.name FROM ticket_states a JOIN ticket_states b ON b.project_id=a.project_id WHERE a.project_id=? AND a.name!=b.name",[project])?;
    for (kind, icon) in [
        ("Epic", "layers"),
        ("Feature", "star"),
        ("Task", "square"),
        ("Bug", "bug"),
        ("Improvement", "arrow-up"),
        ("Research", "search"),
        ("Documentation", "file"),
        ("Idea", "bulb"),
    ] {
        tx.execute(
            "INSERT INTO ticket_types(project_id,name,colour,icon) VALUES(?,?,'mauve',?)",
            params![project, kind, icon],
        )?;
    }
    Ok(())
}

impl Context<'_, '_> {
    fn collection(&self, sql: &str) -> Result<Value> {
        let mut stmt = self.tx.prepare_cached(sql)?;
        let result = stmt
            .query_map([self.project], |r| column(r, 0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(result))
    }
    pub(super) fn project_context(&self, v: &Value) -> Result<Value> {
        let mut project = get_project(self.tx, self.actor, self.project)?;
        let selected = strings(v, "fields", 32, 80)?;
        let wanted = |k: &str| selected.is_empty() || selected.iter().any(|val| val == k);
        if let Some(obj) = project.as_object_mut() {
            obj.retain(|key, _| key == "id" || wanted(key));
        }
        if wanted("workflow_revision") || wanted("states") || wanted("types") {
            project["workflow_revision"] = json!(self.tx.query_row(
                "SELECT workflow_revision FROM projects WHERE id=?",
                [self.project],
                |r| r.get::<_, i64>(0)
            )?);
        }
        project["cursor"] = json!(self.tx.query_row(
            "SELECT coalesce(max(id),0) FROM events WHERE project_id=?",
            [self.project],
            |r| r.get::<_, i64>(0)
        )?);
        let max = int_or(v, "max_bytes", 131072)?;
        if !(512..=524288).contains(&max) {
            return Err(Error::bad("max_bytes must be 512–524288"));
        }
        let mut omitted = vec![];
        for (key, query) in [
            (
                "states",
                "SELECT json_object('name',name,'category',category,'position',position,'colour',colour,'icon',icon,'initial',json(CASE initial WHEN 1 THEN 'true' ELSE 'false' END), 'transitions',json((SELECT json_group_array(dst) FROM ticket_transitions WHERE project_id=s.project_id AND src=s.name))) FROM ticket_states s WHERE project_id=? ORDER BY position,name",
            ),
            (
                "types",
                "SELECT json_object('name',name,'icon',icon,'colour',colour) FROM ticket_types WHERE project_id=? ORDER BY rowid",
            ),
            (
                "milestones",
                "SELECT json_object('id',id,'name',name,'due_at',due_at) FROM milestones WHERE project_id=? ORDER BY due_at IS NULL,due_at,id LIMIT 100",
            ),
            (
                "documents",
                "SELECT json_object('id',id,'title',title,'revision',revision,'kind',kind) FROM documents WHERE project_id=? AND archived=0 ORDER BY kind='instructions' DESC,updated_at DESC,id DESC LIMIT 20",
            ),
            ("active", ""),
            ("blockers", ""),
        ] {
            if !wanted(key) {
                continue;
            }
            let val = if query.is_empty() {
                self.list_tickets(
                    &if key == "active" {
                        json!({"category":"active","limit":10})
                    } else {
                        json!({"blocked":true,"limit":10})
                    },
                    false,
                )?["items"]
                    .take()
            } else {
                self.collection(query)?
            };
            if project.to_string().len() + val.to_string().len() + 150 > max as usize {
                omitted.push(key);
            } else {
                project[key] = val;
            }
        }
        if !omitted.is_empty() {
            project["omitted"] = json!(omitted);
        }
        if project.to_string().len() > max as usize {
            return Err(Error::bad("Choose fewer fields or increase max_bytes"));
        }
        Ok(project)
    }
    pub(super) fn configure(&self, v: &Value, op: &str) -> Result<Value> {
        let name = nonempty(v, "name", 100)?;
        if op == "create_milestone" {
            let due = if v["due_at"].is_null() {
                None
            } else {
                Some(required_int(v, "due_at")?)
            };
            let id: i64 = self.tx.query_row(
                "INSERT INTO milestones(project_id,name,due_at) VALUES(?,?,?) RETURNING id",
                params![self.project, name, due],
                |r| r.get(0),
            )?;
            self.event("milestone", id, op, &json!({"name":name,"due_at":due}))?;
            return Ok(json!({"id":id,"name":name,"due_at":due}));
        }
        if !self.admin {
            return Err(Error::forbidden());
        }
        // Reject two editors racing on the same configuration, including a
        // name collision on create. Validation failures roll back the bump,
        // all remapped tickets and all their events in this transaction.
        let expected = required_int(v, "expected_revision")?;
        let revision = self
            .tx
            .query_row(
                "UPDATE projects SET workflow_revision=workflow_revision+1
             WHERE id=? AND workflow_revision=? RETURNING workflow_revision",
                [self.project, expected],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| Error::new("stale_revision", "Reload the workflow before editing"))?;
        if flag(v, "remove")? {
            self.remove_state(v, name, op == "configure_type")?;
        } else {
            let is_type = op == "configure_type";
            let sql = if is_type {
                "SELECT icon,colour,'',0 FROM ticket_types WHERE project_id=? AND name=?"
            } else {
                "SELECT icon,colour,category,position FROM ticket_states WHERE project_id=? AND name=?"
            };
            let previous = self
                .tx
                .query_row(sql, params![self.project, name], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })
                .optional()?;
            let new = previous.is_none();
            let (old_icon, old_colour, old_category, old_position) = previous
                .unwrap_or_else(|| ("circle".into(), "slate".into(), "backlog".into(), 100));
            let icon = if v.get("icon").is_none() {
                old_icon.as_str()
            } else {
                nonempty(v, "icon", 40)?
            };
            let colour = if v.get("colour").is_none() {
                old_colour.as_str()
            } else {
                nonempty(v, "colour", 32)?
            };
            if is_type {
                self.tx.execute("INSERT INTO ticket_types(project_id,name,colour,icon) VALUES(?,?,?,?) ON CONFLICT(project_id,name) DO UPDATE SET colour=excluded.colour,icon=excluded.icon",params![self.project,name,colour,icon])?;
            } else {
                let category = if v.get("category").is_none() {
                    old_category.as_str()
                } else {
                    nonempty(v, "category", 40)?
                };
                if !STATES.iter().any(|x| x.0 == category) {
                    return Err(Error::bad("Invalid category"));
                }
                if !new && category!=old_category && self.tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM tickets t JOIN claims c ON c.entity='ticket' AND c.entity_id=t.id
                    WHERE t.project_id=? AND t.status=? AND c.expires_at>?)",
                    params![self.project,name,now()],|r|r.get::<_,bool>(0))?{
                    return Err(conflict());
                }
                let position = int_or(v, "position", old_position)?;
                if flag(v, "initial")? {
                    self.tx.execute(
                        "UPDATE ticket_states SET initial=0 WHERE project_id=?",
                        [self.project],
                    )?;
                }
                self.tx.execute("INSERT INTO ticket_states(project_id,name,category,colour,icon,position,initial) VALUES(?,?,?,?,?,?,?)
                    ON CONFLICT(project_id,name) DO UPDATE SET colour=excluded.colour,icon=excluded.icon,category=excluded.category,position=excluded.position,initial=max(initial,excluded.initial)",params![self.project,name,category,colour,icon,position,flag(v,"initial")?])?;
                if v.get("transitions").is_some() {
                    self.tx.execute(
                        "DELETE FROM ticket_transitions WHERE project_id=? AND src=?",
                        params![self.project, name],
                    )?;
                    for to in strings(v, "transitions", 64, 100)? {
                        let changed = self.tx.execute(
                            "INSERT OR IGNORE INTO ticket_transitions(project_id,src,dst)
                             SELECT project_id,?1,name FROM ticket_states
                             WHERE project_id=?2 AND name=?3 AND name!=?1",
                            params![name, self.project, to.as_str()],
                        )?;
                        if changed == 0 {
                            return Err(Error::bad("Duplicate, self or unknown transition"));
                        }
                    }
                } else if new {
                    // Leave incoming transitions explicitly under admin control.
                    self.tx.execute("INSERT INTO ticket_transitions(project_id,src,dst)
                        SELECT project_id,?1,name FROM ticket_states WHERE project_id=?2 AND name!=?1",params![name,self.project])?;
                }
            }
        }
        let count:i64=self.tx.query_row("SELECT max((SELECT count(*) FROM ticket_states WHERE project_id=?1),(SELECT count(*) FROM ticket_types WHERE project_id=?1))",[self.project],|r|r.get(0))?;
        if count > 64 {
            return Err(Error::bad("Maximum 64 states and 64 types per project"));
        }
        self.event(
            "project",
            self.project,
            op,
            &json!({"name":name,"remove":flag(v,"remove")?,"workflow_revision":revision}),
        )?;
        self.project_context(&json!({"fields":["states","types"]}))
    }
    fn remove_state(&self, v: &Value, name: &str, kind: bool) -> Result<()> {
        let (table, field) = if kind {
            ("ticket_types", "type")
        } else {
            ("ticket_states", "status")
        };
        let target = nonempty(v, "replacement", 100)?;
        if name == target || (kind && name == "Task") {
            return Err(Error::bad(
                "Choose a valid replacement; Task is the default type",
            ));
        }
        let both: bool = self.tx.query_row(
            &format!("SELECT count(*)=2 FROM {table} WHERE project_id=? AND name IN (?,?)"),
            params![self.project, name, target],
            |r| r.get(0),
        )?;
        if !both {
            return Err(missing());
        }
        if !kind {
            let initial: bool = self.tx.query_row(
                "SELECT initial FROM ticket_states WHERE project_id=? AND name=?",
                params![self.project, name],
                |r| r.get(0),
            )?;
            if initial {
                return Err(Error::bad("Choose a new initial state first"));
            }
        }
        let mut stmt = self.tx.prepare(&format!(
            "SELECT id,revision FROM tickets WHERE project_id=? AND {field}=? LIMIT 201"
        ))?;
        let rows = stmt
            .query_map(params![self.project, name], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if rows.len() > 200 {
            return Err(Error::bad(
                "Move tickets first (max 200 remapped per operation)",
            ));
        }
        for (id, rev) in rows {
            self.ensure_lease("ticket", id, &Value::Null, false)?;
            self.tx.execute(
                &format!(
                    "UPDATE tickets SET {field}=?,revision=revision+1,updated_at=? WHERE id=?"
                ),
                params![target, now(), id],
            )?;
            self.record(
                id,
                rev + 1,
                "remap_ticket",
                &json!({"field":field,"from":name,"to":target}),
            )?;
        }
        self.tx.execute(
            &format!("DELETE FROM {table} WHERE project_id=? AND name=?"),
            params![self.project, name],
        )?;
        Ok(())
    }
}

impl Context<'_, '_> {}

pub(super) fn dashboard(tx: &Tx<'_>, projects: &str, v: &Value) -> Result<Value> {
    let exclude_inbox = flag(v, "exclude_inbox")?;
    let exclude_docs = flag(v, "exclude_docs_and_discussions")?;
    // Group UTC days on the server. The feed is independently limited so
    // activity on unrelated projects cannot push this project's rows out.
    let start = (now() / 86400 - 13) * 86400;
    let mut days = [0i64; 14];
    let mut counts = tx.prepare_cached(
            "SELECT (created_at-?2)/86400, count(*) FROM events
             WHERE project_id IN (SELECT value FROM json_each(?1)) AND created_at>=?2 AND created_at<?2+14*86400
             AND (NOT ?3 OR entity!='inbox')
             AND (NOT ?4 OR (entity NOT IN ('document','discussion') AND
                (entity!='comment' OR NOT EXISTS(SELECT 1 FROM comments c WHERE c.id=events.entity_id AND c.discussion_id IS NOT NULL))))
             AND (action IN ('create_ticket','create_inbox_item','create_milestone')
                OR (action='created' AND entity IN ('document','discussion','comment')))
             GROUP BY 1",
        )?;
    for row in counts.query_map(params![projects, start, exclude_inbox, exclude_docs], |r| {
        Ok((r.get::<_, u8>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (index, count) = row?;
        days[usize::from(index)] = count;
    }
    let mut stmt=tx.prepare_cached(
            "SELECT e.entity,e.entity_id,e.action,e.created_at,e.user_id,e.username,e.badge,
                    COALESCE(t.key,d.title,b.title,i.title),c.ticket_id,c.discussion_id,e.project_id
             FROM events e
             LEFT JOIN comments c ON e.entity='comment' AND e.entity_id=c.id AND e.project_id=c.project_id
             LEFT JOIN tickets t ON t.project_id=e.project_id AND t.id=CASE WHEN e.entity='ticket' THEN e.entity_id ELSE c.ticket_id END
             LEFT JOIN documents d ON e.entity='document' AND e.entity_id=d.id AND e.project_id=d.project_id
             LEFT JOIN discussions b ON b.project_id=e.project_id AND b.id=CASE WHEN e.entity='discussion' THEN e.entity_id ELSE c.discussion_id END
             LEFT JOIN inbox i ON e.entity='inbox' AND e.entity_id=i.id AND e.project_id=i.project_id
             WHERE e.project_id IN (SELECT value FROM json_each(?1))
               AND (NOT ?2 OR (e.entity!='inbox' AND json_extract(e.payload,'$.inbox_id') IS NULL)
               AND (NOT ?3 OR (e.entity NOT IN ('document','discussion') AND c.discussion_id IS NULL
                    AND json_extract(e.payload,'$.document_id') IS NULL)))
             ORDER BY e.id DESC LIMIT 12")?;
    let events = stmt.query_map(params![projects,exclude_inbox,exclude_docs], |r| Ok(json!({
            "project_id":r.get::<_,i64>(10)?,"entity":r.get::<_,String>(0)?, "entity_id":r.get::<_,i64>(1)?,
            "action":r.get::<_,String>(2)?, "created_at":r.get::<_,i64>(3)?,
            "user_id":r.get::<_,i64>(4)?, "username":r.get::<_,String>(5)?,
            "badge":r.get::<_,Option<String>>(6)?, "title":r.get::<_,Option<String>>(7)?,
            "ticket_id":r.get::<_,Option<i64>>(8)?, "discussion_id":r.get::<_,Option<i64>>(9)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"start":start,"days":days,"items":events}))
}
