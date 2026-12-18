use super::*;
use rusqlite::Connection;

struct Fixture {
    conn: Connection,
    actor: Actor,
}

impl Fixture {
    fn setup() -> Self {
        let f = Self::legacy();
        f.conn
            .execute_batch(include_str!("../../migrations/009_workspace.sql"))
            .unwrap();
        f
    }
    fn legacy() -> Self {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")
            .unwrap();
        conn.execute_batch(include_str!("../../migrations/001_core.sql"))
            .unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.execute_batch(include_str!("../../migrations/003_collab.sql"))
            .unwrap();
        conn.execute_batch(include_str!("../../migrations/006_workflow_revision.sql"))
            .unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch("INSERT INTO users(id,username,password_hash,display_name,created_at) VALUES(1,'tensake','dummy','Owner',0),(2,'alex','dummy','Alex',0);
            INSERT INTO tokens(id,user_id,digest,label,mode,created_at) VALUES(1,1,X'1234','Codex','write',0);
            INSERT INTO workspaces(id,name,created_at) VALUES(1,'Team',0),(2,'Other',0);
            INSERT INTO members VALUES(1,1,'owner'),(1,2,'member'),(2,1,'owner');
            INSERT INTO projects(id,workspace_id,name,key,owner_id,created_at,updated_at) VALUES(1,1,'Example','TEN',1,0,0),(2,2,'Private','HIDE',1,0,0);").unwrap();
        seed(&tx, 1).unwrap();
        seed(&tx, 2).unwrap();
        tx.commit().unwrap();
        Self {
            conn,
            actor: Actor {
                user_id: 1,
                username: "tensake".into(),
                token_id: Some(1),
                badge: Some("Codex".into()),
                writable: true,
            },
        }
    }

    fn request(&mut self, op: &str, v: Value) -> Result<Value> {
        let tx = self.conn.transaction()?;
        let result = run(&tx, &self.actor, op, &v).unwrap()?;
        tx.commit()?;
        Ok(result)
    }
    fn ok(&mut self, op: &str, v: Value) -> Value {
        self.request(op, v).unwrap()
    }
    fn err(&mut self, op: &str, v: Value, code: &str) {
        assert_eq!(self.request(op, v).unwrap_err().code, code);
    }
    fn ready(&mut self, title: &str) -> i64 {
        self.ok(
            "create_ticket",
            json!({"project_id":1,"title":title,"status":"ready"}),
        )["id"]
            .as_i64()
            .unwrap()
    }
}

#[test]
fn atomic_inbox_rollback_source_links_and_attribution() {
    let mut f = Fixture::setup();
    let source =
        "Сессии уже делает Алекс. Нужны вход через GitHub и восстановление пароля. 2FA потом.";
    let alex = f.ok(
        "create_ticket",
        json!({"project_id":1,"title":"Sessions","status":"active","assignee_id":2}),
    );
    assert_eq!(alex["key"], "TEN-1");
    f.actor.token_id = None;
    f.actor.badge = None;
    f.ok("create_inbox_item", json!({"project_id":1,"text":source}));
    f.actor.token_id = Some(1);
    f.actor.badge = Some("Codex".into());
    let lease = f.ok("claim_inbox_item", json!({"inbox_id":1}));
    let mut args = json!({"project_id":1,"inbox_id":1,"idempotency_key":"batch-a","expected_revision":lease["revision"],"claim_id":lease["claim_id"],
        "create":[{"title":"GitHub login","ref":"oauth","status":"ready"},{"title":"Reset password","ref":"reset","status":"ready"},{"title":"2FA","type":"Idea"}],
        "link":[1],"notes":"Existing session work linked","dependencies":[{"ticket":"reset","blocked_by":"missing"}]});
    f.err("process_inbox_item", args.clone(), "validation");
    let inbox = f.ok("get_inbox_item", json!({"inbox_id":1}));
    assert_eq!(inbox["status"], "processing");
    assert_eq!(inbox["text"], source);
    assert_eq!(
        f.ok("list_tickets", json!({"project_id":1}))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    args["dependencies"][0]["blocked_by"] = json!("oauth");
    let done = f.ok("process_inbox_item", args);
    assert_eq!(done["text"], source);
    assert_eq!(done["actor"]["badge"], Value::Null);
    assert_eq!(done["linked_ticket_ids"], json!([1, 2, 3, 4]));
    assert_eq!(done["created"][0]["key"], "TEN-2");
    assert_eq!(done["created"][1]["blocked_by"], json!([2]));
    assert_eq!(done["created"][1]["available"], false);
    let available = f.ok("find_available_work", json!({"project_id":1}));
    assert_eq!(available["items"].as_array().unwrap().len(), 1);
    assert_eq!(available["items"][0]["key"], "TEN-2");
    assert_eq!(
        f.ok("get_ticket", json!({"ticket_id":1}))["source_ids"],
        json!([1])
    );
    assert_eq!(
        f.ok("list_ticket_history", json!({"ticket_id":2}))["items"][0]["actor"]["badge"],
        "Codex"
    );
    assert_eq!(
        f.ok("get_project_context", json!({"project_id":1}))["active"][0]["key"],
        "TEN-1"
    );
}

#[test]
fn expired_reassigned_claim_cannot_write_or_submit_and_progress_survives() {
    let mut f = Fixture::setup();
    let id = f.ready("Implement");
    let lock = f.ok("claim_ticket", json!({"ticket_id":id,"files":["src/a.rs"]}));
    let stale = json!({"ticket_id":id,"claim_id":lock["claim_id"],"text":"Added test","expected_revision":1});
    f.err("claim_ticket", json!({"ticket_id":id}), "claim_conflict");
    f.err(
        "update_ticket",
        json!({"ticket_id":id,"expected_revision":1,"title":"stale"}),
        "claim_conflict",
    );
    f.ok("report_progress", stale.clone());
    f.ok("save_handoff", stale.clone());
    f.ok("renew_claim", stale.clone());
    assert!(
        !f.ok("get_ticket", json!({"ticket_id":id}))
            .to_string()
            .contains(lock["claim_id"].as_str().unwrap())
    );
    f.conn
        .execute("UPDATE claims SET expires_at=0", [])
        .unwrap();
    f.err("renew_claim", stale.clone(), "claim_conflict");
    f.err("submit_work", stale.clone(), "claim_conflict");
    let t = f.ok("get_ticket", json!({"ticket_id":id}));
    assert_eq!(t["claim"]["stale"], true);
    assert_eq!(t["available"], true);
    assert_eq!(t["status"], "ready");
    let new = f.ok("claim_ticket", json!({"ticket_id":id}));
    f.err("complete_ticket", stale, "claim_conflict");
    let t=f.ok("complete_ticket",json!({"ticket_id":id,"expected_revision":1,"claim_id":new["claim_id"],"evidence":"Tested locally","links":["https://example.org/commit"],"criteria":[{"text":"Works","met":true,"evidence":"tests"}]}));
    assert_eq!(t["status"], "done");
    assert_eq!(t["reports"][0]["actor"]["badge"], "Codex");
    assert_eq!(t["criteria"][0]["met"], true);
    assert_eq!(t["claim"], Value::Null);
    assert_eq!(
        f.ok("get_handoff", json!({"ticket_id":id}))["handoff"]["text"],
        "Added test"
    );
}

#[test]
fn hierarchy_revision_restore_and_transitions() {
    let mut f = Fixture::setup();
    let a = f.ready("Parent");
    let b = f.ready("Child");
    f.ok(
        "update_ticket",
        json!({"ticket_id":b,"expected_revision":1,"parent_id":a}),
    );
    f.err(
        "update_ticket",
        json!({"ticket_id":a,"expected_revision":1,"parent_id":b}),
        "validation",
    );
    f.ok(
        "link_tickets",
        json!({"ticket_id":a,"expected_revision":1,"other_id":b,"kind":"blocked_by"}),
    );
    f.err(
        "link_tickets",
        json!({"ticket_id":b,"expected_revision":2,"other_id":a,"kind":"blocked_by"}),
        "validation",
    );
    f.err("claim_ticket", json!({"ticket_id":a}), "claim_conflict");
    f.ok(
        "update_ticket",
        json!({"ticket_id":b,"expected_revision":2,"title":"accident"}),
    );
    f.err(
        "restore_ticket",
        json!({"ticket_id":b,"revision":2,"expected_revision":2}),
        "stale_revision",
    );
    let restored = f.ok(
        "restore_ticket",
        json!({"ticket_id":b,"revision":2,"expected_revision":3}),
    );
    assert_eq!(restored["title"], "Child");
    assert_eq!(restored["revision"], 4);
    f.ok("configure_workflow",json!({"project_id":1,"expected_revision":1,"name":"ready","colour":"blue","icon":"flag","category":"ready","transitions":["done"]}));
    f.err(
        "transition_ticket",
        json!({"ticket_id":b,"expected_revision":4,"status":"active"}),
        "invalid_transition",
    );
    f.ok(
        "transition_ticket",
        json!({"ticket_id":b,"expected_revision":4,"status":"done"}),
    );
    assert_eq!(
        f.ok("get_ticket", json!({"ticket_id":a}))["available"],
        true
    );
}

#[test]
fn access_scope_badges_and_role_changes() {
    let mut f = Fixture::setup();
    let id = f.ready("Shared");
    let private = f.ok("create_ticket", json!({"project_id":2,"title":"Secret"}));
    f.err(
        "link_tickets",
        json!({"ticket_id":id,"other_id":private["id"],"kind":"related","expected_revision":1}),
        "not_found",
    );
    f.err(
        "update_ticket",
        json!({"ticket_id":id,"project_id":2,"expected_revision":1,"title":"Leak"}),
        "not_found",
    );
    f.err(
        "create_ticket",
        json!({"project_id":1,"title":"Fake","badge":"Codex"}),
        "validation",
    );
    f.actor = Actor {
        user_id: 2,
        username: "alex".into(),
        token_id: None,
        badge: None,
        writable: false,
    };
    f.err(
        "get_ticket",
        json!({"ticket_id":private["id"]}),
        "forbidden",
    );
    f.err("claim_ticket", json!({"ticket_id":id}), "forbidden");
    f.actor.writable = true;
    f.conn
        .execute("UPDATE members SET role='viewer' WHERE user_id=2", [])
        .unwrap();
    f.err("claim_ticket", json!({"ticket_id":id}), "forbidden");
    f.err(
        "create_inbox_item",
        json!({"project_id":1,"text":"Not permitted"}),
        "forbidden",
    );
}

#[test]
fn workflow_races_reject_stale_edits_without_affecting_other_projects() {
    let mut f = Fixture::setup();
    let context = json!({"project_id":1, "fields":["states"]});
    let before = f.ok("get_project_context", context.clone());
    assert_eq!(before["workflow_revision"], 1);
    let mut type_edit = json!({"project_id":1, "name":"Spike"});
    f.err("configure_type", type_edit.clone(), "validation");
    type_edit["expected_revision"] = before["workflow_revision"].clone();
    let changed = f.ok("configure_type", type_edit.clone());
    assert_eq!(changed["workflow_revision"], 2);
    f.err("configure_type", type_edit, "stale_revision");
    f.err(
        "configure_workflow",
        json!({"project_id":1, "expected_revision":1, "name":"ready","transitions":[]}),
        "stale_revision",
    );
    let after = f.ok("get_project_context", context);
    assert_eq!(after["states"], before["states"]);
    assert_eq!(after["workflow_revision"], 2);
    let other = f.ok(
        "get_project_context",
        json!({"project_id":2,"fields":["workflow_revision"]}),
    );
    assert_eq!(other["workflow_revision"], 1);
    assert_eq!(
        f.ok("get_project_context", json!({"project_id":1}))["revision"],
        1
    );
}

#[test]
fn workflow_remap_rejects_live_leases_and_preserves_history() {
    let mut f = Fixture::setup();
    f.ok(
        "configure_type",
        json!({"project_id":1,"expected_revision":1,"name":"Spike","icon":"flask","colour":"violet"}),
    );
    f.ok("configure_workflow",json!({"project_id":1,"expected_revision":2,"name":"Custom","category":"ready","initial":true,"position":1,"transitions":["done"]}));
    let first = f.ok(
        "create_ticket",
        json!({"project_id":1,"title":"Spike","type":"Spike"}),
    );
    assert_eq!(first["status"], "Custom");
    assert_eq!(first["allowed_transitions"], json!(["done"]));
    let mut change = json!({"project_id":1,"expected_revision":3,"name":"Custom","remove":true,"replacement":"ready"});
    f.err("configure_workflow", change.clone(), "validation");
    f.ok(
        "configure_workflow",
        json!({"project_id":1,"expected_revision":3,"name":"backlog","initial":true}),
    );
    f.err("configure_workflow", change.clone(), "stale_revision");
    change["expected_revision"] = json!(4);
    let lease = f.ok("claim_ticket", json!({"ticket_id":first["id"]}));
    f.err("configure_workflow", change.clone(), "claim_conflict");
    f.ok(
        "release_ticket",
        json!({"ticket_id":first["id"],"claim_id":lease["claim_id"]}),
    );
    f.ok("configure_workflow", change);
    f.ok(
        "configure_type",
        json!({"project_id":1,"expected_revision":5,"name":"Spike","remove":true,"replacement":"Research"}),
    );
    let updated = f.ok("get_ticket", json!({"ticket_id":first["id"]}));
    assert_eq!(updated["status"], "ready");
    assert_eq!(updated["type"], "Research");
    assert_eq!(updated["revision"], 3);
    let history = f.ok("list_ticket_history", json!({"ticket_id":first["id"]}));
    assert_eq!(history["items"][2]["snapshot"]["type"], "Spike");
    assert_eq!(history["items"][1]["action"], "remap_ticket");
}

#[test]
fn explicit_takeover_is_privileged_and_supersedes_an_unexpired_lease() {
    let mut f = Fixture::setup();
    let id = f.ready("Tracked");
    let owner = f.actor.clone();
    f.actor = Actor {
        user_id: 2,
        username: "alex".into(),
        token_id: None,
        badge: None,
        writable: true,
    };
    let lock = f.ok("claim_ticket", json!({"ticket_id":id}));
    f.err(
        "claim_ticket",
        json!({"ticket_id":id,"takeover":true}),
        "forbidden",
    );
    f.actor = owner;
    f.err(
        "release_ticket",
        json!({"ticket_id":id,"claim_id":lock["claim_id"]}),
        "claim_conflict",
    );
    let new = f.ok("claim_ticket", json!({"ticket_id":id,"takeover":true}));
    assert_ne!(new["claim_id"], lock["claim_id"]);
    let log: String = f
        .conn
        .query_row(
            "SELECT payload FROM events WHERE action='claim_ticket' ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&log).unwrap()["takeover"],
        true
    );
    f.actor = Actor {
        user_id: 2,
        username: "alex".into(),
        token_id: None,
        badge: None,
        writable: true,
    };
    f.err(
        "report_progress",
        json!({"ticket_id":id,"claim_id":lock["claim_id"],"text":"stale"}),
        "claim_conflict",
    );
}

#[test]
fn restoring_links_revalidates_cycles_and_does_not_destroy_newer_state() {
    let mut f = Fixture::setup();
    let a = f.ready("A");
    let b = f.ready("B");
    f.ok(
        "link_tickets",
        json!({"ticket_id":a,"expected_revision":1,"other_id":b,"kind":"blocked_by"}),
    );
    assert_eq!(
        f.ok("get_ticket", json!({"ticket_id":b}))["blocks"],
        json!([a])
    );
    f.ok(
        "restore_ticket",
        json!({"ticket_id":a,"expected_revision":2,"revision":1}),
    );
    f.ok(
        "link_tickets",
        json!({"ticket_id":b,"expected_revision":1,"other_id":a,"kind":"blocked_by"}),
    );
    f.err(
        "restore_ticket",
        json!({"ticket_id":a,"expected_revision":3,"revision":2}),
        "validation",
    );
    let item = f.ok("get_ticket", json!({"ticket_id":a}));
    assert_eq!(item["revision"], 3);
    assert_eq!(item["blocks"], json!([b]));
    assert_eq!(item["blocked_by"], json!([]));
}

#[test]
fn filtered_ready_work_and_paged_reports() {
    let mut f = Fixture::setup();
    let a = f.ready("Long job");
    let b = f.ready("Short job");
    f.ok(
        "update_ticket",
        json!({"ticket_id":a,"expected_revision":1,"estimate":60,"labels":["rust"]}),
    );
    f.ok(
        "update_ticket",
        json!({"ticket_id":b,"expected_revision":1,"estimate":10,"labels":["rust"]}),
    );
    let filter = json!({"project_id":1,"skill":"rust","max_minutes":15,"files":["src/lib.rs"]});
    let ready = f.ok("find_available_work", filter.clone());
    assert_eq!(ready["items"].as_array().unwrap().len(), 1);
    assert_eq!(ready["items"][0]["id"], b);
    let lock = f.ok(
        "claim_ticket",
        json!({"ticket_id":a,"files":["src/lib.rs"]}),
    );
    assert_eq!(f.ok("find_available_work", filter)["items"], json!([]));
    for text in ["one", "two", "three"] {
        f.ok(
            "report_progress",
            json!({"ticket_id":a,"claim_id":lock["claim_id"],"text":text}),
        );
    }
    let reports = f.ok("list_ticket_reports", json!({"ticket_id":a,"limit":2}));
    assert_eq!(reports["items"][0]["text"], "three");
    let more = f.ok(
        "list_ticket_reports",
        json!({"ticket_id":a,"cursor":reports["next_cursor"]}),
    );
    assert_eq!(more["items"][0]["text"], "one");
    assert_eq!(more["next_cursor"], Value::Null);
}

#[test]
fn personal_work_and_dashboard_are_project_scoped() {
    let mut f = Fixture::setup();
    f.ready("Created");
    f.actor = Actor {
        user_id: 2,
        username: "alex".into(),
        token_id: None,
        badge: None,
        writable: true,
    };
    let other = f.ready("Claimable");
    f.ready("Unrelated");
    f.ok(
        "create_ticket",
        json!({"project_id":1,"title":"Assigned","assignee_id":1}),
    );
    f.ok(
        "create_ticket",
        json!({"project_id":1,"title":"Idea","type":"Idea"}),
    );
    f.err("get_dashboard", json!({"project_id":2}), "forbidden");
    f.actor.user_id = 1;
    f.actor.username = "tensake".into();
    let lease = f.ok("claim_ticket", json!({"ticket_id":other}));
    let mine = json!({"project_id":1,"mine":true});
    let work = f.ok("list_tickets", mine.clone());
    assert_eq!(work["items"].as_array().unwrap().len(), 3);
    assert_eq!(work["items"][1]["id"], other);
    assert_eq!(
        f.ok(
            "list_tickets",
            json!({"project_id":1,"mine":true,"claimed":true})
        )["items"][0]["id"],
        other
    );
    assert_eq!(
        f.ok("list_tickets", json!({"project_id":1,"current":true}))["items"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    f.ok(
        "release_ticket",
        json!({"ticket_id":other,"claim_id":lease["claim_id"]}),
    );
    assert_eq!(
        f.ok("list_tickets", mine)["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let dashboard = f.ok("get_dashboard", json!({"project_id":1}));
    assert_eq!(dashboard["days"][13], 5);
    assert_eq!(dashboard["items"][0]["title"], "TEN-2");
    assert!(
        !dashboard
            .to_string()
            .contains(lease["claim_id"].as_str().unwrap())
    );
}

#[test]
fn workspace_ideas_do_not_require_a_project_or_expose_private_tickets() {
    let mut f = Fixture::setup();
    f.conn
        .execute_batch(
            "INSERT INTO workspaces(id,name,created_at) VALUES(3,'Empty',0);
        INSERT INTO members VALUES(3,1,'owner'),(3,2,'member');",
        )
        .unwrap();
    let idea = f.ok(
        "create_idea",
        json!({"workspace_id":3,"title":"Workspace proposal","description":"For everyone here"}),
    );
    f.actor.user_id = 2;
    f.actor.username = "alex".into();
    f.actor.token_id = None;
    f.actor.badge = None;
    assert_eq!(
        f.ok("list_ideas", json!({"workspace_id":3}))["items"][0]["id"],
        idea["id"]
    );
    f.err("list_ideas", json!({"workspace_id":2}), "forbidden");
    f.err(
        "update_idea",
        json!({"workspace_id":3,"idea_id":idea["id"],"expected_revision":1,"archived":true}),
        "forbidden",
    );
    f.conn
        .execute(
            "UPDATE members SET role='viewer' WHERE user_id=2 AND workspace_id=3",
            [],
        )
        .unwrap();
    f.err(
        "create_idea",
        json!({"workspace_id":3,"title":"Read only"}),
        "forbidden",
    );
    assert_eq!(
        f.ok("list_ideas", json!({"workspace_id":3}))["items"][0]["description"],
        "For everyone here"
    );
    assert_eq!(
        f.ok("list_workspace_tickets", json!({"workspace_id":3}))["items"],
        json!([])
    );
    let t = f.ready("Private after change");
    assert_eq!(
        f.ok("list_workspace_tickets", json!({"workspace_id":1}))["items"][0]["id"],
        t
    );
    f.conn
        .execute("UPDATE projects SET private=1 WHERE id=1", [])
        .unwrap();
    for op in [
        "list_workspace_tickets",
        "get_workspace_dashboard",
        "list_workspace_inbox",
        "list_workspace_documents",
        "list_workspace_discussions",
    ] {
        assert_eq!(f.ok(op, json!({"workspace_id":1}))["items"], json!([]));
    }
    assert_eq!(
        f.ok("get_workspace_states", json!({"workspace_id":1}))["states"],
        json!([])
    );
}

#[test]
fn idea_only_inbox_processing_is_atomic_and_creates_no_tickets() {
    let mut f = Fixture::setup();
    f.ok(
        "create_inbox_item",
        json!({"project_id":1,"text":"Private background"}),
    );
    let claim = f.ok("claim_inbox_item", json!({"inbox_id":1}));
    let mut args = json!({"project_id":1,"inbox_id":1,"idempotency_key":"ideas","claim_id":claim["claim_id"],"expected_revision":claim["revision"],"ideas":["Visible title"],"notes":"x".repeat(8200)});
    f.err("process_inbox_item", args.clone(), "validation");
    assert_eq!(
        f.ok("list_ideas", json!({"workspace_id":1}))["items"],
        json!([])
    );
    args["notes"] = json!("Handled");
    let result = f.ok("process_inbox_item", args);
    assert_eq!(result["status"], "processed");
    assert_eq!(result["linked_ticket_ids"], json!([]));
    assert_eq!(
        f.ok("list_workspace_tickets", json!({"workspace_id":1}))["items"],
        json!([])
    );
    let rows = f.ok("list_ideas", json!({"workspace_id":1}));
    assert_eq!(rows["items"][0]["title"], "Visible title");
    assert_eq!(rows["items"][0]["description"], "");
}

#[test]
fn workspace_upgrade_keeps_private_content_private_and_existing_read_state() {
    let mut f = Fixture::legacy();
    f.conn.execute_batch("UPDATE projects SET private=1 WHERE id=2;
        INSERT INTO notifications(id,project_id,recipient_id,user_id,username,entity,entity_id,kind,created_at,read_at)
        VALUES(12,1,2,1,'tensake','ticket',1,'mention',5,10);
        INSERT INTO inbox(project_id,text,actor,created_at,updated_at)
        VALUES(1,'Hello',json_object('username','tensake','user_id',1),12,12);").unwrap();
    for pid in [1, 2] {
        f.ok(
            "create_ticket",
            json!({"project_id":pid,"title":"Legacy proposal","type":"Idea"}),
        );
    }
    f.conn
        .execute_batch(include_str!("../../migrations/009_workspace.sql"))
        .unwrap();
    assert_eq!(
        f.ok("list_ideas", json!({"workspace_id":1}))["items"][0]["title"],
        "Legacy proposal"
    );
    assert_eq!(
        f.ok("list_ideas", json!({"workspace_id":2}))["items"],
        json!([])
    );
    assert_eq!(
        f.ok("get_ticket", json!({"ticket_id":2}))["title"],
        "Legacy proposal"
    );
    let mut q = f
        .conn
        .prepare("SELECT id,kind,recipient_id,read_at FROM notifications ORDER BY id")
        .unwrap();
    let notes = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        notes,
        vec![
            (12, "mention".into(), 2, Some(10)),
            (13, "inbox".into(), 2, None)
        ]
    );
}
