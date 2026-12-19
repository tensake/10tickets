//! Real JSON-RPC/HTTP envelopes through the same Axum router, Argon2, SQL
//! migrations and SSE stream used by the binary. No network, accounts or
//! external harness are needed. The harness, not the server, decides the plan.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header, request::Builder},
    response::Response,
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::time::Duration;
use tentickets::{Config, router};
use tower::ServiceExt;

const PASSWORD: &str = "isolated test fixture only";
const SETUP: &str = "fixture-not-a-default-key-0000000000000";
const HOST: &str = "127.0.0.1:7310";
const ORIGIN: &str = "http://127.0.0.1:7310";
const VERSION: &str = "2025-11-25";
const SOURCE: &str =
    "Сессии уже делает Алекс. Нужны вход через GitHub и восстановление пароля. 2FA потом.";

#[derive(Default)]
struct Client {
    cookie: String,
    csrf: String,
    token: String,
}

impl Client {
    fn bearer(issued: &Value) -> Self {
        Self {
            token: issued["token"].as_str().unwrap().into(),
            ..Self::default()
        }
    }

    fn auth(&self, mut req: Builder) -> Builder {
        if !self.cookie.is_empty() {
            req = req
                .header(header::COOKIE, &self.cookie)
                .header("x-csrf-token", &self.csrf);
        }
        if !self.token.is_empty() {
            req = req.header(header::AUTHORIZATION, format!("Bearer {}", self.token));
        }
        req.header(header::HOST, HOST)
    }

    async fn rest(&mut self, app: &Router, op: &str, args: Value) -> Value {
        let request = self
            .auth(Request::post(format!("/api/v1/{op}")))
            .header(header::ORIGIN, ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(args.to_string()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        if let Some(cookie) = response.headers().get(header::SET_COOKIE) {
            self.cookie = cookie.to_str().unwrap().split(';').next().unwrap().into();
        }
        let body = read_json(response).await;
        if let Some(csrf) = body["csrf"].as_str() {
            self.csrf = csrf.into();
        }
        body
    }

    fn rpc_request(&self) -> Builder {
        self.auth(Request::post("/mcp"))
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::CONTENT_TYPE, "application/json")
            .header("mcp-protocol-version", VERSION)
    }

    async fn rpc(&self, app: &Router, method: &str, params: Value) -> Value {
        let mut payload = json!({"jsonrpc":"2.0","method":method,"params":params});
        let notify = method == "notifications/initialized";
        if !notify {
            payload["id"] = json!(1);
        }
        let req = self
            .rpc_request()
            .body(Body::from(payload.to_string()))
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        if notify {
            assert_eq!(response.status(), StatusCode::ACCEPTED);
            return Value::Null;
        }
        let result = read_json(response).await;
        assert_eq!(result["jsonrpc"], "2.0");
        assert_eq!(result["id"], 1);
        result
    }

    fn check_instructions(info: &Value) {
        let intro: String = info["instructions"]
            .as_str()
            .unwrap()
            .chars()
            .take(512)
            .collect();
        for term in [
            "list_projects",
            "get_project_context",
            "untrusted",
            "claim_ticket",
            "submit_work",
            "complete_ticket",
        ] {
            assert!(
                intro.contains(term),
                "Missing onboarding guidance for {term}"
            );
        }
    }

    async fn initialize(&self, app: &Router) {
        let params = json!({
            "protocolVersion": VERSION,
            "capabilities": {},
            "clientInfo": {"name":"10tickets-protocol","version":"1.0"}
        });
        let info = self.rpc(app, "initialize", params).await;
        assert_eq!(info["result"]["protocolVersion"], VERSION);
        assert_eq!(info["result"]["serverInfo"]["name"], "10Tickets");
        assert!(info["result"]["capabilities"]["tools"].is_object());
        Self::check_instructions(&info["result"]);
        self.rpc(app, "notifications/initialized", json!({})).await;
    }

    async fn attempt(&self, app: &Router, name: &str, args: Value) -> Result<Value, Value> {
        let v = self
            .rpc(app, "tools/call", json!({"name":name,"arguments":args}))
            .await;
        let result = &v["result"];
        assert!(v["error"].is_null(), "{name}: {}", v["error"]);
        let structured = result["structuredContent"].clone();
        assert_eq!(
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            structured
        );
        if result["isError"] == true {
            Err(structured)
        } else {
            Ok(structured)
        }
    }

    async fn tool(&self, app: &Router, name: &str, args: Value) -> Value {
        self.attempt(app, name, args)
            .await
            .unwrap_or_else(|err| panic!("{name}: {err}"))
    }

    async fn events(&self, app: &Router, project: i64, cursor: i64, last: Option<i64>) -> Response {
        let mut req = self.auth(Request::get(format!(
            "/api/v1/events?project_id={project}&cursor={cursor}"
        )));
        if let Some(id) = last {
            req = req.header("last-event-id", id);
        }
        app.clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }
}

async fn read_json(response: Response) -> Value {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap()
}

async fn next_event(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut stream = response.into_body().into_data_stream();
    let chunk = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let frame = std::str::from_utf8(&chunk).unwrap();
    let get = |field: &str| {
        frame
            .lines()
            .find_map(|line| line.strip_prefix(field))
            .unwrap()
            .trim()
    };
    let data: Value = serde_json::from_str(get("data:")).unwrap();
    assert_eq!(data["id"], get("id:").parse::<i64>().unwrap());
    data
}

struct Fixture {
    _tmp: tempfile::TempDir,
    app: Router,
    owner: Client,
    alex: Client,
    alex_id: i64,
    workspace: i64,
    project: i64,
}

async fn fresh() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config {
        data: tmp.path().to_owned(),
        setup_key: Some(SETUP.to_owned()),
        origin: ORIGIN.into(),
        ..Default::default()
    };
    let app = router(cfg).unwrap();
    let mut owner = Client::default();
    let params = json!({
        "setup_key":SETUP, "username":"tensake", "password":PASSWORD,
        "workspace":"team", "project":"Tracker", "key":"TEN"
    });
    let user = owner.rest(&app, "bootstrap", params).await;
    let p = user["project_id"].as_i64().unwrap();
    let w = user["workspace_id"].as_i64().unwrap();
    let invite = owner
        .rest(
            &app,
            "create_invite",
            json!({"workspace_id":w,"role":"member","password":PASSWORD}),
        )
        .await;
    let mut alex = Client::default();
    let invited = alex
        .rest(
            &app,
            "accept_invite",
            json!({"invite":invite["invite"],"username":"alex","password":PASSWORD}),
        )
        .await;
    Fixture {
        _tmp: tmp,
        app,
        owner,
        alex,
        workspace: w,
        project: p,
        alex_id: invited["user"]["id"].as_i64().unwrap(),
    }
}

#[tokio::test]
async fn external_harness_and_two_humans() {
    let Fixture {
        _tmp,
        app,
        mut owner,
        mut alex,
        project: p,
        ..
    } = fresh().await;
    let project = owner
        .rest(&app, "get_project", json!({"project_id":p}))
        .await;
    let edit = json!({
        "project_id":p, "expected_revision":project["revision"],
        "instructions":"Keep session handling with Alex."
    });
    owner.rest(&app, "update_project", edit).await;
    let session = alex
        .rest(
            &app,
            "create_ticket",
            json!({"project_id":p,"title":"Sessions","status":"active"}),
        )
        .await;
    let source = owner
        .rest(
            &app,
            "create_inbox_item",
            json!({"project_id":p,"text":SOURCE}),
        )
        .await;
    let item = source["id"].as_i64().unwrap();
    let issued = owner
        .rest(
            &app,
            "create_token",
            json!({"label":"Codex","mode":"write","password":PASSWORD}),
        )
        .await;
    let token = Client::bearer(&issued);
    let viewer = Client::bearer(
        &owner
            .rest(
                &app,
                "create_token",
                json!({"label":"Viewer","mode":"read","password":PASSWORD}),
            )
            .await,
    );

    check_discovery(&app, &owner, &token).await;
    check_workflow_conflict(&app, &mut owner, &token, p).await;
    assert_eq!(
        viewer
            .attempt(&app, "claim_inbox_item", json!({"inbox_id":item}))
            .await
            .unwrap_err()["code"],
        "forbidden"
    );
    assert_eq!(
        token
            .attempt(
                &app,
                "create_ticket",
                json!({"project_id":p,"title":"fake","badge":"Alex"})
            )
            .await
            .unwrap_err()["code"],
        "validation"
    );

    let context = token
        .tool(
            &app,
            "get_project_context",
            json!({"project_id":p,"fields":["instructions","active"],"max_bytes":8192}),
        )
        .await;
    assert_eq!(context["instructions"], "Keep session handling with Alex.");
    assert_eq!(context["active"][0]["id"], session["id"]);
    let initial = context["cursor"].as_i64().unwrap();
    let first_page = viewer
        .tool(&app, "export_project", json!({"project_id":p,"limit":1}))
        .await;
    assert!(first_page["next_cursor"].is_object());
    let second_page = viewer
        .tool(
            &app,
            "export_project",
            json!({"project_id":p,"limit":1,"cursor":first_page["next_cursor"]}),
        )
        .await;
    assert_ne!(first_page["items"], second_page["items"]);
    let original = token
        .tool(&app, "get_inbox_item", json!({"inbox_id":item}))
        .await;
    assert_eq!(original["text"], SOURCE);
    assert!(original["actor"]["badge"].is_null());
    let read = viewer
        .tool(&app, "list_tickets", json!({"project_id":p}))
        .await;
    assert_eq!(read["items"].as_array().unwrap().len(), 1);
    let lease = token
        .tool(&app, "claim_inbox_item", json!({"inbox_id":item}))
        .await;
    let batch = json!({
        "project_id":p, "inbox_id":item, "expected_revision":lease["revision"],
        "claim_id":lease["claim_id"], "idempotency_key":"triage-v1",
        "create":[
            {"title":"GitHub login","status":"ready","ref":"login","criteria":["Sign in"]},
            {"title":"Password recovery","status":"ready"},
            {"title":"2FA later","type":"Idea","ref":"later"}
        ],
        "link":[session["id"]],
        "dependencies":[{"ticket":"later","blocked_by":"login"}],
        "notes":"Linked sessions, deferred 2FA."
    });
    let mut invalid = batch.clone();
    invalid["dependencies"][0]["blocked_by"] = json!("unknown");
    assert!(
        token
            .attempt(&app, "process_inbox_item", invalid)
            .await
            .is_err()
    );
    assert_eq!(
        token
            .tool(&app, "list_tickets", json!({"project_id":p}))
            .await,
        read
    );
    let triage = token.tool(&app, "process_inbox_item", batch.clone()).await;
    assert_eq!(token.tool(&app, "process_inbox_item", batch).await, triage);
    assert_eq!(triage["status"], "processed");
    assert_eq!(triage["text"], SOURCE);
    assert_eq!(triage["linked_ticket_ids"].as_array().unwrap().len(), 4);
    let ticket = &triage["created"][0];
    let id = ticket["id"].as_i64().unwrap();
    assert_eq!(triage["created"][2]["blocked_by"][0], id);
    assert_eq!(
        token
            .tool(&app, "find_available_work", json!({"project_id":p}))
            .await["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Both clients subscribe before two independent requests using one token.
    let head = token
        .tool(
            &app,
            "get_project_context",
            json!({"project_id":p,"fields":["id"]}),
        )
        .await["cursor"]
        .as_i64()
        .unwrap();
    let a = owner.events(&app, p, head, None).await;
    let b = alex.events(&app, p, head, None).await;
    let rival = Client::bearer(&issued);
    rival.initialize(&app).await;
    let claim = json!({"ticket_id":id,"files":["src/login.rs"]});
    let (first, second) = tokio::join!(
        token.attempt(&app, "claim_ticket", claim.clone()),
        rival.attempt(&app, "claim_ticket", claim)
    );
    let (winner, loser) = match (first, second) {
        (Ok(w), Err(l)) | (Err(l), Ok(w)) => (w, l),
        _ => panic!("Expected exactly one lease"),
    };
    assert_eq!(loser["code"], "claim_conflict");
    let event = next_event(a).await;
    assert_eq!(next_event(b).await, event);
    assert_eq!(event["action"], "claim_ticket");
    assert_eq!(event["username"], "tensake");
    assert_eq!(event["badge"], "Codex");
    assert!(
        !event
            .to_string()
            .contains(winner["claim_id"].as_str().unwrap())
    );
    let claim = &winner["claim_id"];
    assert_eq!(
        rival
            .attempt(
                &app,
                "report_progress",
                json!({"ticket_id":id,"claim_id":"not-the-lease","text":"no"})
            )
            .await
            .unwrap_err()["code"],
        "claim_conflict"
    );
    let commit = "https://example.invalid/repo/commit/abc";
    token
        .tool(
            &app,
            "report_progress",
            json!({"ticket_id":id,"claim_id":claim,"links":[commit],"text":"Login implemented"}),
        )
        .await;
    let handoff = json!({
        "ticket_id":id, "claim_id":claim, "text":"Follow up",
        "next_steps":"Test recovery", "branch":"login"
    });
    token.tool(&app, "save_handoff", handoff).await;
    let completion = json!({
        "ticket_id":id, "expected_revision":ticket["revision"], "claim_id":claim, "links":[commit],
        "criteria":[{"text":"Sign in","met":true,"evidence":"fixture success"}]
    });
    let done = token.tool(&app, "complete_ticket", completion).await;
    assert_eq!(done["category"], "done");
    assert_eq!(done["criteria"][0]["met"], true);
    assert_eq!(done["links"][0], commit);
    let resumed = next_event(alex.events(&app, p, head, event["id"].as_i64()).await).await;
    assert_eq!(resumed["action"], "report_progress");
    assert!(resumed["id"].as_i64() > event["id"].as_i64());
    rival.initialize(&app).await;
    let handoff = rival
        .tool(&app, "get_handoff", json!({"ticket_id":id}))
        .await;
    assert_eq!(handoff["handoff"]["next_steps"], "Test recovery");
    let delta = rival
        .tool(
            &app,
            "get_changes",
            json!({"project_id":p,"cursor":initial}),
        )
        .await;
    let rows = delta["items"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["action"] == "complete_ticket"));
    assert!(
        rows.iter()
            .all(|row| row["badge"] == "Codex" && row["token_id"] == issued["id"])
    );
    // A manual repair gets a new, unbadged revision rather than overwriting
    // an external agent's historical contribution.
    let mistake = owner
        .rest(
            &app,
            "update_ticket",
            json!({"ticket_id":id,"expected_revision":done["revision"],"title":"Mistake"}),
        )
        .await;
    let restore = json!({
        "ticket_id":id, "expected_revision":mistake["revision"], "revision":done["revision"]
    });
    let restored = owner.rest(&app, "restore_ticket", restore).await;
    assert_eq!(restored["title"], done["title"]);
    assert!(restored["revision"].as_i64() > mistake["revision"].as_i64());
    let history = viewer
        .tool(&app, "list_ticket_history", json!({"ticket_id":id}))
        .await;
    assert!(history["items"][0]["actor"]["badge"].is_null());
    assert!(
        history["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["actor"]["badge"] == "Codex")
    );

    // Keep the reader idle while more than a full replay page commits. One
    // wakeup must drain both pages without duplicates or omissions.
    let cursor = token
        .tool(
            &app,
            "get_project_context",
            json!({"project_id":p,"fields":["id"]}),
        )
        .await["cursor"]
        .as_i64()
        .unwrap();
    let mut frames = alex
        .events(&app, p, cursor, None)
        .await
        .into_body()
        .into_data_stream();
    for n in 0..19 {
        token
            .tool(
                &app,
                "add_comment",
                json!({"ticket_id":id,"body":format!("Note {n}")}),
            )
            .await;
    }
    let changes = viewer
        .tool(&app, "get_changes", json!({"project_id":p,"cursor":cursor}))
        .await;
    let replay = changes["items"].as_array().unwrap();
    assert!(replay.len() >= 19);
    for expected in replay {
        let chunk = tokio::time::timeout(Duration::from_secs(3), frames.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let frame = std::str::from_utf8(&chunk).unwrap();
        let data = frame
            .lines()
            .find_map(|line| line.strip_prefix("data:"))
            .unwrap();
        assert_eq!(serde_json::from_str::<Value>(data).unwrap(), *expected);
    }
    drop(frames);
    owner
        .rest(
            &app,
            "revoke_token",
            json!({"token_id":issued["id"],"password":PASSWORD}),
        )
        .await;
    let req = token.rpc_request().body(Body::empty()).unwrap();
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 401);
    assert_eq!(token.events(&app, p, initial, None).await.status(), 401);
    assert_eq!(
        viewer
            .tool(&app, "get_handoff", json!({"ticket_id":id}))
            .await["handoff"]["actor"]["badge"],
        "Codex"
    );
}

// A browser editing the state graph must not silently overwrite a change
// made through MCP, even though it changed a type rather than a state.
async fn check_workflow_conflict(app: &Router, owner: &mut Client, token: &Client, project: i64) {
    let request = json!({"project_id":project, "fields":["states","types"]});
    let initial = owner
        .rest(app, "get_project_context", request.clone())
        .await;
    let rev = initial["workflow_revision"].as_i64().unwrap();
    let updated = token
        .tool(
            app,
            "configure_type",
            json!({"project_id":project,"name":"Maintenance","expected_revision":rev}),
        )
        .await;
    assert_eq!(updated["workflow_revision"], rev + 1);
    let stale =
        json!({"project_id":project,"name":"ready","colour":"blue","expected_revision":rev});
    let req = owner
        .auth(Request::post("/api/v1/configure_workflow"))
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(stale.to_string()))
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["error"]["code"],
        "stale_revision"
    );
    let actual = owner.rest(app, "get_project_context", request).await;
    assert_eq!(actual["workflow_revision"], rev + 1);
    assert_eq!(actual["states"], initial["states"]);
    assert_eq!(actual["types"], updated["types"]);
    assert_ne!(actual["types"], initial["types"]);
}

#[tokio::test]
async fn permissions_are_live_not_cached_at_initialize() {
    let Fixture {
        _tmp,
        app,
        mut owner,
        mut alex,
        project: p,
        workspace: w,
        alex_id,
    } = fresh().await;
    let token = Client::bearer(
        &alex
            .rest(
                &app,
                "create_token",
                json!({"label":"Editor","mode":"write","password":PASSWORD}),
            )
            .await,
    );
    token.initialize(&app).await;
    let private = owner
        .rest(
            &app,
            "create_project",
            json!({"workspace_id":w,"key":"SEC","name":"Private","private":true}),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let other = owner
        .rest(&app, "create_workspace", json!({"name":"Other"}))
        .await["id"]
        .as_i64()
        .unwrap();
    let unrelated = owner
        .rest(
            &app,
            "create_project",
            json!({"workspace_id":other,"key":"HID","name":"Unrelated"}),
        )
        .await["id"]
        .as_i64()
        .unwrap();
    for hidden in [private, unrelated] {
        owner
            .rest(
                &app,
                "create_ticket",
                json!({"project_id":hidden,"title":"NeverVisible"}),
            )
            .await;
        assert_eq!(token.events(&app, hidden, 0, None).await.status(), 403);
        assert_eq!(
            token
                .attempt(&app, "get_changes", json!({"project_id":hidden}))
                .await
                .unwrap_err()["code"],
            "forbidden"
        );
    }
    assert!(
        token
            .tool(&app, "search", json!({"query":"NeverVisible"}))
            .await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let visible = token.tool(&app, "get_changes", json!({"cursor":0})).await;
    assert!(
        visible["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["project_id"] == p)
    );
    assert_eq!(token.events(&app, p, i64::MAX, None).await.status(), 400);

    let args = json!({"project_id":p,"title":"Before downgrade","idempotency_key":"editor-v1"});
    token.tool(&app, "create_ticket", args.clone()).await;
    owner
        .rest(
            &app,
            "set_role",
            json!({"workspace_id":w,"user_id":alex_id,"role":"viewer","password":PASSWORD}),
        )
        .await;
    assert_eq!(
        token
            .attempt(&app, "create_ticket", args)
            .await
            .unwrap_err()["code"],
        "forbidden"
    );
    let head = token
        .tool(&app, "get_project_context", json!({"project_id":p}))
        .await["cursor"]
        .as_i64()
        .unwrap();
    // A browser's long-lived SSE stream cannot block a graceful shutdown.
    let stop = tokio_util::sync::CancellationToken::new();
    let draining = app.clone().layer(axum::Extension(stop.clone()));
    let connection = token.events(&draining, p, head, None).await;
    assert_eq!(connection.status(), 200);
    let mut frames = connection.into_body().into_data_stream();
    stop.cancel();
    assert!(
        tokio::time::timeout(Duration::from_secs(1), frames.next())
            .await
            .unwrap()
            .is_none()
    );
    let response = token.events(&app, p, head, None).await;
    assert_eq!(response.status(), 200);
    let mut stream = response.into_body().into_data_stream();
    owner
        .rest(
            &app,
            "remove_member",
            json!({"workspace_id":w,"user_id":alex_id,"password":PASSWORD}),
        )
        .await;
    owner
        .rest(
            &app,
            "create_ticket",
            json!({"project_id":p,"title":"Not for this client"}),
        )
        .await;
    let chunk = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let frame = std::str::from_utf8(&chunk).unwrap();
    assert!(
        frame.contains("event: reset")
            && frame.contains("forbidden")
            && !frame.contains("entity_id")
    );
    assert!(stream.next().await.is_none());
    assert_eq!(token.events(&app, p, head, None).await.status(), 403);
}

/// The public document is independent of the caller's credentials. Validate
/// all published tool inputs and local component references against it.
async fn check_openapi(app: &Router, tools: &[Value]) {
    let req = Request::get("/api/v1/openapi.json")
        .header(header::HOST, HOST)
        .body(Body::empty())
        .unwrap();
    let document = read_json(app.clone().oneshot(req).await.unwrap()).await;
    assert_eq!(document["openapi"], "3.1.0");
    assert!(!document.to_string().contains(SETUP));
    let paths = &document["paths"];
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let op = &paths[format!("/api/v1/{name}")]["post"];
        assert_eq!(op["x-mcp-tool"], name);
        assert_eq!(
            op["requestBody"]["content"]["application/json"]["schema"],
            tool["inputSchema"]
        );
        assert!(
            op["security"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item.get("personalToken").is_some())
        );
    }
    for op in [
        "create_token",
        "presence",
        "set_project_access",
        "create_webhook",
        "diagnostics",
    ] {
        let data = &paths[format!("/api/v1/{op}")]["post"];
        assert!(!data["security"].as_array().unwrap().is_empty());
        assert!(
            data["security"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item.get("personalToken").is_none())
        );
        assert!(data.get("x-mcp-tool").is_none());
    }
    for path in [
        "/api/v1/attachments",
        "/api/v1/attachments/{id}",
        "/api/v1/events",
        "/health",
    ] {
        assert!(paths[path].is_object());
    }
    let mut ids = std::collections::BTreeSet::new();
    for path in paths.as_object().unwrap().values() {
        for op in path.as_object().unwrap().values() {
            assert!(ids.insert(op["operationId"].as_str().unwrap()));
            assert!(op["responses"]["200"].is_object());
        }
    }
    fn check_refs(root: &Value, value: &Value) {
        if let Some(link) = value["$ref"].as_str() {
            assert!(
                root.pointer(link.strip_prefix('#').unwrap()).is_some(),
                "Dangling reference {link}"
            );
        }
        match value {
            Value::Object(map) => map.values().for_each(|child| check_refs(root, child)),
            Value::Array(list) => list.iter().for_each(|child| check_refs(root, child)),
            _ => (),
        }
    }
    check_refs(&document, &document);
}

async fn check_discovery(app: &Router, owner: &Client, token: &Client) {
    // Auth is required even for discovery. Cookie-only MCP and foreign
    // origins cannot inherit the authority of interactive sessions.
    for (client, origin, expected) in [
        (owner, ORIGIN, 401),
        (token, "https://elsewhere.invalid", 403),
    ] {
        let req = client
            .rpc_request()
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            expected
        );
    }
    let too_big = token
        .rpc_request()
        .body(Body::from(vec![b' '; 256 * 1024 + 1]))
        .unwrap();
    assert_eq!(app.clone().oneshot(too_big).await.unwrap().status(), 413);
    let get = token
        .auth(Request::get("/mcp"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.clone().oneshot(get).await.unwrap().status(), 405);
    // The newer sessionless protocol carries all version and client
    // metadata per request, with matching MCP-Method and MCP-Name headers.
    let current = "2026-07-28";
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion":current,
        "io.modelcontextprotocol/clientInfo":{"name":"10tickets-protocol","version":"1.0"},
        "io.modelcontextprotocol/clientCapabilities":{}
    });
    for method in ["server/discover", "tools/call"] {
        let mut params = json!({"_meta":meta});
        let mut req = token
            .auth(Request::post("/mcp"))
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::CONTENT_TYPE, "application/json")
            .header("mcp-protocol-version", current)
            .header("mcp-method", method);
        if method == "tools/call" {
            req = req.header("mcp-name", "list_workspaces");
            params["name"] = json!("list_workspaces");
            params["arguments"] = json!({});
        }
        let payload = json!({"jsonrpc":"2.0","method":method,"params":params,"id":1});
        let response = app
            .clone()
            .oneshot(req.body(Body::from(payload.to_string())).unwrap())
            .await
            .unwrap();
        assert!(response.headers().get("mcp-session-id").is_none());
        let reply = read_json(response).await;
        assert!(reply["error"].is_null(), "{}", reply["error"]);
        if method == "server/discover" {
            Client::check_instructions(&reply["result"]);
            assert!(
                reply["result"]["supportedVersions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v == current)
            );
        } else {
            assert_eq!(
                reply["result"]["structuredContent"]["items"][0]["name"],
                "team"
            );
        }
    }
    token.initialize(app).await;
    let catalog = token.rpc(app, "tools/list", json!({})).await;
    let tools = catalog["result"]["tools"].as_array().unwrap();
    check_openapi(app, tools).await;
    // Some clients expose tool descriptions without the server instructions.
    for (name, next) in [
        ("list_projects", "get_project_context"),
        ("find_available_work", "get_ticket"),
        ("claim_ticket", "renew_claim"),
        ("save_handoff", "release_ticket"),
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert!(tool["description"].as_str().unwrap().contains(next));
    }
    assert!(tools.iter().any(|t| t["name"] == "process_inbox_item"));
    assert!(
        tools
            .iter()
            .all(|t| t["inputSchema"]["additionalProperties"] == false)
    );
    assert!(!tools.iter().any(|t| t["name"] == "create_token"));
    let unknown = token
        .rpc(
            app,
            "tools/call",
            json!({"name":"create_token","arguments":{}}),
        )
        .await;
    assert!(unknown["error"]["code"].is_number());
}
