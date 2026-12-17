use super::*;
use rusqlite::Connection;

pub(super) fn database() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")
        .unwrap();
    conn.execute_batch(include_str!("../../migrations/001_core.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../../migrations/002_domain.sql"))
        .unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    conn.execute_batch(FILES_SCHEMA).unwrap();
    conn.execute_batch("
        INSERT INTO users(id,username,password_hash,display_name,created_at)
            VALUES(1,'alex','test','Alex',1),(2,'sergio','test','Sergio',1),(3,'guest','test','Guest',1);
        INSERT INTO tokens(id,user_id,label,mode,created_at) VALUES(1,1,'Codex','write',1);
        INSERT INTO workspaces VALUES(1,'Team',1),(2,'Elsewhere',1);
        INSERT INTO members VALUES(1,1,'owner'),(1,2,'member'),(1,3,'viewer'),(2,1,'owner');
        INSERT INTO projects(id,workspace_id,name,key,owner_id,private,created_at,updated_at)
            VALUES(1,1,'Common','TEN',1,0,1,1),(2,1,'Private','HID',1,1,1,1),(3,2,'Secret','SEC',1,0,1,1);
        INSERT INTO ticket_types VALUES(1,'Task','blue','ticket');
        INSERT INTO ticket_states VALUES(1,'backlog','backlog','blue','circle',0,1);
        INSERT INTO tickets(id,project_id,seq,key,title,description,created_at,updated_at)
            VALUES(42,1,42,'TEN-42','Sign in','Сессии уже делает Алекс.',1,1),(43,1,43,'TEN-43','Another','',1,1);
        INSERT INTO inbox(project_id,title,text,actor,created_at,updated_at)
            VALUES(1,'','おはようございます','{}',1,1);
    ").unwrap();
    conn
}

pub(super) fn actor(user: i64) -> Actor {
    Actor {
        user_id: user,
        username: ["", "alex", "sergio", "guest"][user as usize].into(),
        token_id: (user == 1).then_some(1),
        badge: (user == 1).then(|| "Codex".into()),
        writable: true,
    }
}

// Exercise rollback semantics too: no successful partial writes after rejected edits.
fn call(conn: &Connection, actor: &Actor, op: &str, args: Value) -> Result<Value> {
    let tx = conn.unchecked_transaction()?;
    let output = run(&tx, actor, op, &args).expect("operation must be implemented")?;
    tx.commit()?;
    Ok(output)
}

#[test]
fn multilingual_search_and_current_visibility() {
    let conn = database();
    let a = actor(1);
    let b = actor(2);
    let find =
        |query: &str| call(&conn, &b, "search", json!({"query":query})).unwrap()["items"].clone();
    for project in [1, 2, 3] {
        call(
            &conn,
            &a,
            "create_document",
            json!({"project_id":project,"title":"Morning","body":"日曜日に СЕССИЯ"}),
        )
        .unwrap();
    }
    for (query, kind) in [
        ("sign", "ticket"),
        ("ig", "ticket"),
        ("го", ""),
        ("СЕССИИ", "ticket"),
        ("よう", "inbox"),
        ("ございます", "inbox"),
        ("曜日", "document"),
        ("morning", "document"),
        ("TEN-42", "ticket"),
    ] {
        let rows = find(query);
        if kind.is_empty() {
            assert_eq!(rows, json!([]));
            continue;
        }
        assert_eq!(rows.as_array().unwrap().len(), 1, "{query}");
        assert_eq!(rows[0]["kind"], kind, "{query}");
        assert_eq!(rows[0]["project_id"], 1);
    }
    assert_eq!(find("\" OR (\"*"), json!([]));
    conn.execute_batch("UPDATE tickets SET description='Changed' WHERE id=42;")
        .unwrap();
    assert_eq!(find("сессии"), json!([]));
    conn.execute_batch("UPDATE tickets SET archived=1 WHERE id=42;")
        .unwrap();
    assert_eq!(find("Changed"), json!([]));
    conn.execute_batch("UPDATE tickets SET archived=0 WHERE id=42;")
        .unwrap();
    assert_eq!(find("Changed")[0]["id"], 42);
    let scoped = call(
        &conn,
        &b,
        "search",
        json!({"query":"morning","project_id":1}),
    )
    .unwrap();
    assert_eq!(scoped["items"].as_array().unwrap().len(), 1);
    let literal = call(
        &conn,
        &b,
        "search",
        json!({"query":"ございます","project_id":1}),
    )
    .unwrap();
    assert_eq!(literal["items"][0]["kind"], "inbox");
    assert!(
        call(
            &conn,
            &b,
            "search",
            json!({"project_id":2,"query":"morning"})
        )
        .is_err()
    );
    let first = call(&conn, &a, "search", json!({"query":"morning","limit":2})).unwrap();
    let second = call(
        &conn,
        &a,
        "search",
        json!({"query":"morning","limit":2,"cursor":first["next_cursor"]}),
    )
    .unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 2);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["project_id"], 1);
    assert!(second["next_cursor"].is_null());
}

#[test]
fn document_revisions_restore_and_safe_links() {
    let db = database();
    let a = actor(1);
    let b = actor(2);
    let text = "  **Привет**\n<script>alert(1)</script>\n";
    let doc = call(
        &db,
        &a,
        "create_document",
        json!({"project_id":1,"title":"Root","body":text,"kind":"instructions"}),
    )
    .unwrap();
    assert_eq!(doc["body"], text);
    call(
        &db,
        &a,
        "create_document",
        json!({"project_id":2,"title":"Hidden"}),
    )
    .unwrap();
    let decision = call(
        &db,
        &b,
        "record_decision",
        json!({"project_id":1,"parent_id":1,"title":"Choice","body":"[[doc:1]] [[doc:2]]"}),
    )
    .unwrap();
    assert_eq!(decision["kind"], "decision");
    assert_eq!(decision["links"], json!([{"id":1,"title":"Root"}]));
    assert_eq!(
        call(&db, &a, "get_document", json!({"document_id":1})).unwrap()["backlinks"][0]["id"],
        3
    );
    for parent in [1, 2, 3] {
        assert!(
            call(
                &db,
                &a,
                "update_document",
                json!({"document_id":1,"expected_revision":1,"parent_id":parent})
            )
            .is_err()
        );
    }
    call(
        &db,
        &b,
        "update_document",
        json!({"document_id":1,"expected_revision":1,"body":"oops","kind":"decision","archived":true}),
    )
    .unwrap();
    let restore = json!({"document_id":1,"revision":1,"expected_revision":2});
    assert_eq!(
        call(
            &db,
            &a,
            "restore_revision",
            json!({"document_id":1,"revision":1,"expected_revision":1})
        )
        .unwrap_err()
        .code,
        "stale_revision"
    );
    assert_eq!(
        call(&db, &actor(3), "restore_revision", restore.clone())
            .unwrap_err()
            .code,
        "forbidden"
    );
    let output = call(&db, &a, "restore_revision", restore).unwrap();
    assert_eq!(output["revision"], 3);
    assert_eq!(output["archived"], false);
    assert_eq!(output["kind"], "instructions");
    assert_eq!(output["body"], text);
    let list = call(&db, &a, "list_revisions", json!({"document_id":1})).unwrap();
    assert_eq!(list["items"][0]["badge"], "Codex");
    assert_eq!(list["items"][1]["username"], "sergio");
    assert_eq!(list["items"][2]["action"], "created");
    assert_eq!(
        call(
            &db,
            &a,
            "get_revision",
            json!({"document_id":1,"revision":2})
        )
        .unwrap()["snapshot"]["body"],
        "oops"
    );
    assert!(
        call(
            &db,
            &b,
            "get_revision",
            json!({"document_id":2,"revision":1})
        )
        .is_err()
    );
}

#[test]
fn replies_mentions_reactions_and_read_state() {
    let db = database();
    let a = actor(1);
    let b = actor(2);
    let list = || {
        call(&db, &b, "list_notifications", json!({"unread_only":true})).unwrap()["items"].clone()
    };
    let thread = call(
        &db,
        &b,
        "create_discussion",
        json!({"project_id":1,"title":"Question","body":"What's next?"}),
    )
    .unwrap();
    let note = call(
        &db,
        &a,
        "add_comment",
        json!({"discussion_id":thread["id"],"body":"@Sergio, @sergio. ご確認ください"}),
    )
    .unwrap();
    assert_eq!(note["badge"], "Codex");
    assert_eq!(list().as_array().unwrap().len(), 1);
    assert_eq!(list()[0]["kind"], "mention");
    assert_eq!(list()[0]["badge"], "Codex");
    assert!(
        call(
            &db,
            &a,
            "mark_notification_read",
            json!({"notification_id":1})
        )
        .is_err()
    );
    let mut ro = b.clone();
    ro.writable = false;
    assert!(
        call(
            &db,
            &ro,
            "mark_notification_read",
            json!({"notification_id":1})
        )
        .is_err()
    );
    assert!(
        call(
            &db,
            &ro,
            "add_comment",
            json!({"ticket_id":42,"body":"read only"})
        )
        .is_err()
    );
    call(
        &db,
        &b,
        "mark_notification_read",
        json!({"notification_id":1}),
    )
    .unwrap();
    assert_eq!(list(), json!([]));
    let reply = call(
        &db,
        &b,
        "add_comment",
        json!({"discussion_id":thread["id"],"parent_id":note["id"],"body":"Replied"}),
    )
    .unwrap();
    let react = json!({"comment_id":reply["id"],"emoji":"👍","active":true});
    for _ in 0..2 {
        assert_eq!(
            call(&db, &a, "react_to_comment", react.clone()).unwrap()["reactions"][0]["count"],
            1
        );
    }
    assert_eq!(list().as_array().unwrap().len(), 1);
    assert_eq!(list()[0]["kind"], "reaction");
    let comments = call(
        &db,
        &b,
        "list_comments",
        json!({"discussion_id":thread["id"]}),
    )
    .unwrap();
    assert_eq!(comments["items"][0]["parent_id"], 1);
    assert_eq!(comments["items"][0]["reactions"][0]["mine"], false);
    assert!(
        call(
            &db,
            &b,
            "update_comment",
            json!({"comment_id":1,"body":"other author","expected_revision":1})
        )
        .is_err()
    );
    assert!(
        call(
            &db,
            &b,
            "add_comment",
            json!({"ticket_id":42,"parent_id":1,"body":"wrong thread"})
        )
        .is_err()
    );
    let ticket = call(
        &db,
        &b,
        "add_comment",
        json!({"ticket_id":42,"body":"Initial response"}),
    )
    .unwrap();
    assert!(
        call(
            &db,
            &b,
            "add_comment",
            json!({"ticket_id":43,"parent_id":ticket["id"],"body":"wrong ticket"})
        )
        .is_err()
    );
    assert!(
        call(
            &db,
            &a,
            "add_comment",
            json!({"project_id":2,"ticket_id":42,"body":"wrong scope"})
        )
        .is_err()
    );
    call(
        &db,
        &a,
        "add_comment",
        json!({"ticket_id":42,"parent_id":ticket["id"],"body":"You have mail@sergio"}),
    )
    .unwrap();
    assert_eq!(list()[0]["kind"], "reply");
    db.execute_batch("UPDATE projects SET private=1 WHERE id=1")
        .unwrap();
    assert_eq!(list(), json!([]));
    assert!(call(&db, &b, "get_comment", json!({"comment_id":1})).is_err());
    assert!(call(&db, &b, "list_comments", json!({"ticket_id":42})).is_err());
}

#[tokio::test]
async fn streamed_upload_and_authorized_download() {
    use axum::{
        body::{Body, to_bytes},
        http::{Request as Http, StatusCode, header},
    };
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let app = App::open(crate::Config {
        data: dir.path().into(),
        setup_key: Some("isolated-attachment-test".into()),
        ..Default::default()
    })
    .unwrap();
    let token = format!("tt_{}", "a".repeat(64));
    let digest = crate::auth::digest(&token);
    app.db.call(move|tx|{
        tx.execute_batch("
            INSERT INTO users(id,username,password_hash,display_name,created_at) VALUES (1,'alex','unused','Alex',1);
            INSERT INTO workspaces VALUES(1,'Team',1);
            INSERT INTO members VALUES(1,1,'owner');
            INSERT INTO projects(id,workspace_id,name,key,owner_id,created_at,updated_at) VALUES(1,1,'Team','TEN',1,1,1);
            INSERT INTO inbox(project_id,text,actor,created_at,updated_at) VALUES(1,'hello','{}',1,1);
        ")?;
        tx.execute("INSERT INTO tokens(id,user_id,digest,label,mode,created_at) VALUES(1,1,?,'Codex','write',1)",[digest])?;
        Ok(())
    }).await.unwrap();
    let router = super::router().with_state(app.clone());
    let upload = |filename: &str, body: Body| {
        let request = Http::post(format!(
            "/api/v1/attachments?project_id=1&inbox_id=1&filename={filename}"
        ))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("Idempotency-Key", "attachment-1")
        .body(body)
        .unwrap();
        router.clone().oneshot(request)
    };
    let download = || {
        router.clone().oneshot(
            Http::get("/api/v1/attachments/1")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    for name in ["..%2Fname", "..%5Cname", "name%0D%0Aab", "a&actor=spoof"] {
        assert!(
            upload(name, Body::empty())
                .await
                .unwrap()
                .status()
                .is_client_error()
        );
    }
    // No Content-Length: the streaming limit must still hold.
    let chunk = axum::body::Bytes::from(vec![42; 65536]);
    let oversized =
        futures_util::stream::iter((0..257).map(move |_| Ok::<_, std::io::Error>(chunk.clone())));
    assert!(
        upload("too-large.bin", Body::from_stream(oversized))
            .await
            .unwrap()
            .status()
            .is_client_error()
    );
    let data = "<script>not inline</script>".repeat(12000);
    let filename = "%E6%97%A5%E6%9C%AC.html";
    for _ in 0..2 {
        let response = upload(filename, Body::from(data.clone())).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let metadata: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(metadata["id"], 1);
        assert_eq!(metadata["badge"], "Codex");
        assert_eq!(metadata["filename"], "日本.html");
        assert_eq!(metadata["size"], data.len());
    }
    assert_eq!(
        upload(filename, Body::from("changed"))
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let response = download().await.unwrap();
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert!(
        response.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(
        to_bytes(response.into_body(), data.len())
            .await
            .unwrap()
            .as_ref(),
        data.as_bytes()
    );
    app.db
        .call(|tx| {
            let a = actor(1);
            let files = run(tx, &a, "list_attachments", &json!({"inbox_id":1})).unwrap()?;
            assert_eq!(files["items"].as_array().unwrap().len(), 1);
            run(
                tx,
                &a,
                "archive_attachment",
                &json!({"attachment_id":1,"expected_revision":1}),
            )
            .unwrap()?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(download().await.unwrap().status(), StatusCode::NOT_FOUND);
    app.db
        .call(|tx| {
            run(
                tx,
                &actor(1),
                "restore_attachment",
                &json!({"attachment_id":1,"expected_revision":2}),
            )
            .unwrap()?;
            tx.execute("UPDATE tokens SET mode='read'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(download().await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        upload(filename, Body::from("x")).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    app.db
        .call(|tx| {
            tx.execute("UPDATE tokens SET mode='write'", [])?;
            Ok(())
        })
        .await
        .unwrap();
    let db = app.db.clone();
    let stream = async_stream::stream! {
        yield Ok::<_,std::io::Error>("first");
        db.call(|tx|{tx.execute("UPDATE tokens SET revoked_at=1",[])?;Ok(())}).await.unwrap();
        yield Ok::<_,std::io::Error>("last");
    };
    assert_eq!(
        upload(filename, Body::from_stream(stream))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(download().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    app.db
        .call(|tx| {
            assert_eq!(
                tx.query_row("SELECT COUNT(*) FROM attachments", [], |r| r
                    .get::<_, i64>(0))?,
                1
            );
            assert_eq!(
                tx.query_row("SELECT COUNT(*) FROM attachment_revisions", [], |r| r
                    .get::<_, i64>(0))?,
                3
            );
            Ok(())
        })
        .await
        .unwrap();
}
