//! Exercise account management with real route extracts, cookies, hashes and
//! SQLite transactions. Test profiles always live in disposable directories.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tentickets::{Config, router};
use tower::ServiceExt;

const PASSWORD: &str = "a disposable test secret";
const KEY: &str = "isolated setup fixture";
#[derive(Default, Clone)]
struct User {
    cookie: String,
    csrf: String,
    bearer: String,
}
impl User {
    async fn call(&mut self, app: &Router, op: &str, v: Value, status: u16) -> Value {
        let mut req =
            Request::post(format!("/api/v1/{op}")).header(header::CONTENT_TYPE, "application/json");
        if !self.cookie.is_empty() {
            req = req
                .header(header::COOKIE, &self.cookie)
                .header("X-CSRF-Token", &self.csrf);
        }
        if !self.bearer.is_empty() {
            req = req.header(header::AUTHORIZATION, format!("Bearer {}", self.bearer));
        }
        let response = app
            .clone()
            .oneshot(req.body(Body::from(v.to_string())).unwrap())
            .await
            .unwrap();
        let received = response.status();
        if let Some(cookie) = response.headers().get(header::SET_COOKIE) {
            let text = cookie.to_str().unwrap();
            assert!(
                text.contains("HttpOnly")
                    && text.contains("SameSite=Strict")
                    && text.contains("Secure")
            );
            self.cookie = text.split(';').next().unwrap().to_string();
        }
        let data: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 256 * 1024).await.unwrap())
                .unwrap();
        assert_eq!(
            received,
            StatusCode::from_u16(status).unwrap(),
            "{op}: {}",
            data["error"]["code"]
        );
        if let Some(csrf) = data["csrf"].as_str() {
            self.csrf = csrf.to_owned();
        }
        data
    }
    async fn bootstrap(&mut self, app: &Router, key: &str) -> Value {
        self.call(
            app,
            "bootstrap",
            json!({"setup_key":key,"username":"owner","password":PASSWORD}),
            200,
        )
        .await
    }
}
fn make(tmp: &tempfile::TempDir, key: Option<&str>) -> Router {
    router(Config {
        data: tmp.path().to_owned(),
        setup_key: key.map(str::to_owned),
        origin: "https://tracker.example.test".into(),
        ..Default::default()
    })
    .unwrap()
}
#[tokio::test]
async fn bootstrap_csrf_profile_and_recovery() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, None);
    let mut owner = User::default();
    let path = tmp.path().join("setup.key");
    let setup = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        owner.call(&app, "me", json!({}), 200).await["bootstrap"],
        true
    );
    owner
        .call(
            &app,
            "bootstrap",
            json!({"setup_key":"wrong","username":"owner","password":PASSWORD}),
            401,
        )
        .await;
    let boot = owner.bootstrap(&app, setup.trim()).await;
    assert!(!path.exists());
    owner
        .call(
            &app,
            "bootstrap",
            json!({"setup_key":setup.trim(),"username":"late","password":PASSWORD}),
            403,
        )
        .await;
    let mut stale = owner.clone();
    stale.csrf.clear();
    stale
        .call(&app, "update_profile", json!({"locale":"ru"}), 403)
        .await;
    let profile = owner
        .call(
            &app,
            "update_profile",
            json!({"locale":"ru","density":"comfortable"}),
            200,
        )
        .await;
    assert_eq!(profile["user"]["locale"], "ru");
    let mut other = User::default();
    other
        .call(
            &app,
            "login",
            json!({"username":"Owner","password":PASSWORD}),
            200,
        )
        .await;
    let sessions = owner.call(&app, "list_sessions", json!({}), 200).await;
    assert_eq!(sessions["items"].as_array().unwrap().len(), 2);
    owner
        .call(
            &app,
            "revoke_session",
            json!({"session_id":sessions["items"][0]["id"],"password":PASSWORD}),
            200,
        )
        .await;
    other.call(&app, "list_projects", json!({}), 401).await;
    let payload = json!({"username":"owner","new_password":"another disposable password","recovery_code":boot["recovery_code"]});
    other
        .call(&app, "recover_account", payload.clone(), 200)
        .await;
    other.call(&app, "recover_account", payload, 401).await;
    owner.call(&app, "list_projects", json!({}), 401).await;
    drop(app);
    let app = make(&tmp, None);
    assert!(!path.exists());
    let profile = other
        .call(
            &app,
            "login",
            json!({"username":"owner","password":"another disposable password"}),
            200,
        )
        .await;
    assert_eq!(profile["user"]["locale"], "ru");
}

#[tokio::test]
async fn access_rechecked_for_bearers_and_last_owner_guard() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    owner
        .call(
            &app,
            "remove_member",
            json!({"workspace_id":1,"user_id":1,"password":PASSWORD}),
            409,
        )
        .await;
    owner
        .call(
            &app,
            "set_role",
            json!({"workspace_id":1,"user_id":1,"role":"admin","password":PASSWORD}),
            409,
        )
        .await;
    let invite = owner
        .call(
            &app,
            "create_invite",
            json!({"workspace_id":1,"role":"member","password":PASSWORD}),
            200,
        )
        .await;
    let mut member = User::default();
    member
        .call(
            &app,
            "accept_invite",
            json!({"username":"alex","password":PASSWORD,"invite":invite["invite"]}),
            200,
        )
        .await;
    User::default()
        .call(
            &app,
            "accept_invite",
            json!({"username":"eve","password":PASSWORD,"invite":invite["invite"]}),
            401,
        )
        .await;
    let token = member
        .call(
            &app,
            "create_token",
            json!({"label":"Codex","mode":"write","password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(
        member.call(&app, "me", json!({}), 200).await["user"]["has_tokens"],
        true
    );
    assert_eq!(
        owner.call(&app, "me", json!({}), 200).await["user"]["has_tokens"],
        false
    );
    let mut bot = User {
        bearer: token["token"].as_str().unwrap().into(),
        ..Default::default()
    };
    bot.call(
        &app,
        "create_token",
        json!({"label":"sub","mode":"write","password":PASSWORD}),
        403,
    )
    .await;
    owner
        .call(
            &app,
            "create_project",
            json!({"workspace_id":1,"name":"Hidden","key":"HID","private":true}),
            200,
        )
        .await;
    owner
        .call(&app, "create_workspace", json!({"name":"Other"}), 200)
        .await;
    owner
        .call(
            &app,
            "create_project",
            json!({"workspace_id":2,"name":"Secret","key":"SEC"}),
            200,
        )
        .await;
    assert_eq!(
        bot.call(&app, "list_projects", json!({}), 200).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    bot.call(&app, "get_changes", json!({"project_id":2}), 403)
        .await;
    bot.call(&app, "get_project", json!({"project_id":3}), 403)
        .await;
    let access = json!({"workspace_id":1,"project_id":2});
    bot.call(&app, "list_members", access.clone(), 403).await;
    owner
        .call(
            &app,
            "list_members",
            json!({"workspace_id":1,"project_id":3}),
            403,
        )
        .await;
    assert_eq!(
        owner.call(&app, "list_members", access.clone(), 200).await["items"][1]["project_access"],
        false
    );
    owner
        .call(
            &app,
            "set_project_access",
            json!({"workspace_id":1,"project_id":2,"user_id":2,"granted":true,"password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(
        owner.call(&app, "list_members", access, 200).await["items"][1]["project_access"],
        true
    );
    let args = json!({"project_id":2,"title":"Measured","idempotency_key":"create-a"});
    let write = bot.call(&app, "create_ticket", args.clone(), 200).await;
    assert_eq!(
        write,
        bot.call(&app, "create_ticket", args.clone(), 200).await
    );
    let downgrade = json!({"workspace_id":1,"user_id":2,"role":"viewer","password":PASSWORD});
    owner.call(&app, "set_role", downgrade, 200).await;
    bot.call(&app, "create_ticket", args, 403).await;
    bot.call(&app, "get_ticket", json!({"ticket_id":write["id"]}), 200)
        .await;
    owner
        .call(
            &app,
            "remove_member",
            json!({"workspace_id":1,"user_id":2,"password":PASSWORD}),
            200,
        )
        .await;
    bot.call(&app, "get_ticket", json!({"ticket_id":write["id"]}), 403)
        .await;
    assert_eq!(
        bot.call(&app, "get_changes", json!({}), 200).await["items"],
        json!([])
    );
    member
        .call(
            &app,
            "revoke_token",
            json!({"token_id":token["id"],"password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(
        member.call(&app, "me", json!({}), 200).await["user"]["has_tokens"],
        false
    );
    bot.call(&app, "list_projects", json!({}), 401).await;
    let log = owner
        .call(&app, "get_changes", json!({"project_id":2}), 200)
        .await;
    assert!(
        log["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["badge"] == "Codex" && e["username"] == "alex")
    );
}

#[tokio::test]
async fn portable_export_is_paged_scoped_and_inert() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    let bootstrap = owner.bootstrap(&app, KEY).await;
    let secret = owner
        .call(
            &app,
            "create_token",
            json!({"label":"readonly","mode":"read","password":PASSWORD}),
            200,
        )
        .await;
    let mut bot = User {
        bearer: secret["token"].as_str().unwrap().into(),
        ..Default::default()
    };
    let diagnostic = owner
        .call(&app, "diagnostics", json!({"project_id":1}), 200)
        .await;
    assert_eq!(diagnostic["fts5"], true);
    assert_eq!(diagnostic["foreign_keys"], true);
    assert_eq!(diagnostic["journal_mode"], "wal");
    bot.call(&app, "diagnostics", json!({"project_id":1}), 403)
        .await;
    owner
        .call(
            &app,
            "create_project",
            json!({"workspace_id":1,"name":"Other project","key":"TWO"}),
            200,
        )
        .await;
    owner
        .call(
            &app,
            "create_ticket",
            json!({"project_id":2,"title":"never-export-this-title"}),
            200,
        )
        .await;
    let old = bot
        .call(
            &app,
            "export_project",
            json!({"project_id":1,"limit":1}),
            200,
        )
        .await;
    let t=owner.call(&app,"create_ticket",json!({"project_id":1,"title":"Мой проект","description":"雑談\n<script>alert()</script>\r# break"}),200).await;
    bot.call(
        &app,
        "export_project",
        json!({"project_id":1,"cursor":old["next_cursor"]}),
        409,
    )
    .await;
    owner
        .call(
            &app,
            "add_comment",
            json!({"project_id":1,"ticket_id":t["id"],"body":"釣り"}),
            200,
        )
        .await;
    for format in ["json", "markdown"] {
        let mut data = String::new();
        let mut cursor = Value::Null;
        for _ in 0..100 {
            let page = bot
                .call(
                    &app,
                    "export_project",
                    json!({"project_id":1,"format":format,"cursor":cursor,"limit":4}),
                    200,
                )
                .await;
            if format == "json" {
                let items = page["items"].as_array().unwrap();
                assert!(!items.is_empty() && items.len() <= 4);
                data.push_str(&page["items"].to_string());
            } else {
                data.push_str(page["markdown"].as_str().unwrap());
            }
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        assert!(cursor.is_null());
        for s in ["Мой проект", "雑談", "釣り"] {
            assert!(data.contains(s));
        }
        for s in [
            PASSWORD,
            KEY,
            secret["token"].as_str().unwrap(),
            bootstrap["recovery_code"].as_str().unwrap(),
            "never-export-this-title",
            "\n<script>",
            "\n# break",
        ] {
            assert!(!data.contains(s));
        }
    }
}

#[tokio::test]
async fn totp_challenge_replay_and_recovery() {
    use data_encoding::BASE32_NOPAD;
    use hmac::{Hmac, KeyInit, Mac};
    use sha1::Sha1;
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    let secret = owner
        .call(&app, "begin_totp", json!({"password":PASSWORD}), 200)
        .await;
    let raw = BASE32_NOPAD
        .decode(secret["secret"].as_str().unwrap().as_bytes())
        .unwrap();
    let mut challenge = Hmac::<Sha1>::new_from_slice(&raw).unwrap();
    challenge.update(&(tentickets::base::now() / 30).to_be_bytes());
    let bytes = challenge.finalize().into_bytes();
    let i = (bytes[19] & 15) as usize;
    let otp = format!(
        "{:06}",
        (u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) & 0x7fffffff) % 1_000_000
    );
    let codes = owner
        .call(
            &app,
            "enable_totp",
            json!({"password":PASSWORD,"otp":otp}),
            200,
        )
        .await;
    assert_eq!(codes["recovery_codes"].as_array().unwrap().len(), 8);
    let login = json!({"username":"owner","password":PASSWORD});
    let mut visitor = User::default();
    assert_eq!(
        visitor.call(&app, "login", login.clone(), 401).await["error"]["code"],
        "otp_required"
    );
    visitor
        .call(
            &app,
            "login",
            json!({"username":"owner","password":PASSWORD,"otp":otp}),
            401,
        )
        .await;
    visitor.call(&app,"recover_account",json!({"username":"owner","new_password":"updated private value","recovery_code":codes["recovery_codes"][0]}),200).await;
    let profile = visitor
        .call(
            &app,
            "login",
            json!({"username":"owner","password":"updated private value"}),
            200,
        )
        .await;
    assert_eq!(profile["user"]["totp"], false);
}

#[tokio::test]
async fn disabling_totp_replaces_recovery_codes() {
    use data_encoding::BASE32_NOPAD;
    use hmac::{Hmac, KeyInit, Mac};
    use sha1::Sha1;
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    let secret = owner
        .call(&app, "begin_totp", json!({"password":PASSWORD}), 200)
        .await;
    let raw = BASE32_NOPAD
        .decode(secret["secret"].as_str().unwrap().as_bytes())
        .unwrap();
    let challenge = |step: i64| {
        let mut mac = Hmac::<Sha1>::new_from_slice(&raw).unwrap();
        mac.update(&step.to_be_bytes());
        let bytes = mac.finalize().into_bytes();
        let i = (bytes[19] & 15) as usize;
        format!(
            "{:06}",
            (u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) & 0x7fffffff) % 1_000_000
        )
    };
    let step = tentickets::base::now() / 30;
    let old = owner
        .call(
            &app,
            "enable_totp",
            json!({"password":PASSWORD,"otp":challenge(step)}),
            200,
        )
        .await;
    let new = owner
        .call(
            &app,
            "disable_totp",
            json!({"password":PASSWORD,"otp":challenge(step+1)}),
            200,
        )
        .await;
    assert_eq!(new["recovery_code"].as_str().unwrap().len(), 32);
    for (code, status) in [
        (&old["recovery_codes"][0], 401),
        (&new["recovery_code"], 200),
    ] {
        User::default().call(&app,"recover_account",json!({"username":"owner","recovery_code":code,"new_password":"private replacement password"}),status).await;
    }
}

#[tokio::test]
async fn presence_requires_current_human_session_and_project_visibility() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    let invite = owner
        .call(
            &app,
            "create_invite",
            json!({"workspace_id":1,"password":PASSWORD}),
            200,
        )
        .await;
    let mut alex = User::default();
    alex.call(
        &app,
        "accept_invite",
        json!({"invite":invite["invite"],"username":"alex","password":PASSWORD}),
        200,
    )
    .await;
    let ticket = owner
        .call(
            &app,
            "create_ticket",
            json!({"project_id":1,"title":"Assigned","assignee_id":2}),
            200,
        )
        .await;
    let view = json!({"project_id":1,"ticket_id":ticket["id"]});
    let alone = owner.call(&app, "presence", view.clone(), 200).await;
    assert_eq!(alone["items"].as_array().unwrap().len(), 1);
    let mut no_csrf = alex.clone();
    no_csrf.csrf.clear();
    no_csrf.call(&app, "presence", view.clone(), 403).await;
    let mut agent = alex.clone();
    agent.bearer = format!("tt_{}", "0".repeat(64));
    agent.call(&app, "presence", view.clone(), 403).await;
    alex.call(&app, "presence", json!({"project_id":1,"user_id":1}), 400)
        .await;
    let hidden = owner
        .call(
            &app,
            "create_project",
            json!({"workspace_id":1,"key":"HIDE","private":true,"name":"Hidden"}),
            200,
        )
        .await;
    alex.call(&app, "presence", json!({"project_id":hidden["id"]}), 403)
        .await;
    owner
        .call(
            &app,
            "presence",
            json!({"project_id":hidden["id"], "ticket_id":ticket["id"]}),
            404,
        )
        .await;
    let both = alex.call(&app, "presence", view.clone(), 200).await;
    let items = both["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|u| u["viewing_ticket"] == true && u.get("session").is_none())
    );
    alex.call(&app, "presence", json!({"project_id":1}), 200)
        .await;
    let off_ticket = owner.call(&app, "presence", view.clone(), 200).await;
    assert_eq!(off_ticket["items"][0]["username"], "alex");
    assert_eq!(off_ticket["items"][0]["viewing_ticket"], false);
    alex.call(&app, "logout", json!({}), 200).await;
    assert_eq!(owner.call(&app, "presence", view.clone(), 200).await, alone);
    alex.call(
        &app,
        "login",
        json!({"username":"alex","password":PASSWORD}),
        200,
    )
    .await;
    alex.call(&app, "presence", view.clone(), 200).await;
    owner
        .call(
            &app,
            "remove_member",
            json!({"workspace_id":1,"user_id":2,"password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(owner.call(&app, "presence", view.clone(), 200).await, alone);
    alex.call(&app, "presence", view, 403).await;

    // Membership removal should neither lock unrelated edits nor allow a
    // fresh assignment, even if the prior assignee still exists as a user.
    let edit = owner
        .call(
            &app,
            "update_ticket",
            json!({"ticket_id":ticket["id"],"title":"Edited","expected_revision":1}),
            200,
        )
        .await;
    assert_eq!(edit["assignee_id"], 2);
    owner
        .call(
            &app,
            "update_ticket",
            json!({"ticket_id":ticket["id"],"assignee_id":null,"expected_revision":2}),
            200,
        )
        .await;
    owner
        .call(
            &app,
            "update_ticket",
            json!({"ticket_id":ticket["id"],"assignee_id":2,"expected_revision":3}),
            400,
        )
        .await;
}

#[tokio::test]
async fn transient_auth_throttle_and_project_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    for attempt in 0..13 {
        let request =
            json!({"username":"attacker","password":PASSWORD,"setup_key":"not the setup key"});
        owner
            .call(
                &app,
                "bootstrap",
                request,
                if attempt < 12 { 401 } else { 429 },
            )
            .await;
    }
    owner.bootstrap(&app, KEY).await;
    let v = json!({"project_id":1,"expected_revision":1,"private":true,"instructions":"instructions","idempotency_key":"edit1"});
    let changed = owner.call(&app, "update_project", v.clone(), 200).await;
    assert_eq!(changed["revision"], 2);
    assert_eq!(changed, owner.call(&app, "update_project", v, 200).await);
    owner
        .call(
            &app,
            "update_project",
            json!({"project_id":1,"expected_revision":1,"instructions":"second change"}),
            409,
        )
        .await;
    let restored = owner
        .call(
            &app,
            "restore_project",
            json!({"project_id":1,"expected_revision":2,"revision":1}),
            200,
        )
        .await;
    assert_eq!(restored["revision"], 3);
    assert_eq!(restored["private"], true);
    assert_eq!(restored["instructions"], "");
    let history = owner
        .call(&app, "list_project_history", json!({"project_id":1}), 200)
        .await;
    assert_eq!(history["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        history["items"][1]["snapshot"]["instructions"],
        "instructions"
    );
    assert_eq!(history["items"][0]["actor"]["username"], "owner");
}

#[tokio::test]
async fn project_transfer_preserves_visibility_and_requires_current_authority() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    for (op, cmd) in [
        (
            "create_workspace",
            json!({"name":"Bad","project_id":1,"idempotency_key":"foreign-receipt"}),
        ),
        (
            "create_project",
            json!({"name":"Bad","key":"BAD","workspace_id":1,"project_id":1}),
        ),
        (
            "create_project",
            json!({"name":"Bad","key":"BAD","workspace_id":1,"idempotency_key":"foreign-receipt"}),
        ),
    ] {
        owner.call(&app, op, cmd, 400).await;
    }
    for (name, role) in [
        ("first", "member"),
        ("second", "member"),
        ("observer", "viewer"),
    ] {
        let invitation = owner
            .call(
                &app,
                "create_invite",
                json!({"workspace_id":1,"role":role,"password":PASSWORD}),
                200,
            )
            .await;
        // These are separate user accounts and independent sessions.
        let mut member = User::default();
        member
            .call(
                &app,
                "accept_invite",
                json!({"username":name,"password":PASSWORD,"invite":invitation["invite"]}),
                200,
            )
            .await;
    }
    let mut first = User::default();
    first
        .call(
            &app,
            "login",
            json!({"username":"first","password":PASSWORD}),
            200,
        )
        .await;
    let second_id = 3;
    let mut second = User::default();
    second
        .call(
            &app,
            "login",
            json!({"username":"second","password":PASSWORD}),
            200,
        )
        .await;
    let project = first
        .call(
            &app,
            "create_project",
            json!({"workspace_id":1,"name":"Private","key":"HAT","private":true}),
            200,
        )
        .await;
    let p = project["id"].as_i64().unwrap();
    second
        .call(&app, "get_project", json!({"project_id":p}), 403)
        .await;
    let try_change =
        json!({"project_id":p,"expected_revision":1,"new_owner_id":second_id,"password":PASSWORD});
    let issued = first
        .call(
            &app,
            "create_token",
            json!({"label":"Tool","mode":"write","password":PASSWORD}),
            200,
        )
        .await;
    let mut tool = User {
        bearer: issued["token"].as_str().unwrap().into(),
        ..Default::default()
    };
    tool.call(&app, "transfer_project", try_change.clone(), 403)
        .await;
    second
        .call(&app, "transfer_project", try_change.clone(), 403)
        .await;
    first
        .call(
            &app,
            "transfer_project",
            json!({"project_id":p,"expected_revision":1,"new_owner_id":4,"password":PASSWORD}),
            400,
        )
        .await;
    first
        .call(
            &app,
            "transfer_project",
            json!({"project_id":p,"expected_revision":1,"new_owner_id":999,"password":PASSWORD}),
            403,
        )
        .await;
    first.call(&app,"transfer_project",json!({"project_id":p,"expected_revision":2,"new_owner_id":second_id,"password":PASSWORD}),409).await;
    first
        .call(
            &app,
            "update_project",
            json!({"project_id":p,"expected_revision":1,"owner_id":second_id}),
            400,
        )
        .await;
    let updated = first.call(&app, "transfer_project", try_change, 200).await;
    assert_eq!(updated["revision"], 2);
    assert_eq!(updated["owner_id"], second_id);
    assert_eq!(updated["private"], true);
    assert_eq!(
        second
            .call(&app, "get_project", json!({"project_id":p}), 200)
            .await["role"],
        "member"
    );
    let edit = json!({"project_id":p,"expected_revision":2,"instructions":"New owner's note"});
    first.call(&app, "update_project", edit.clone(), 403).await;
    second.call(&app, "update_project", edit, 200).await;
    first
        .call(&app, "get_project", json!({"project_id":p}), 200)
        .await;
    owner
        .call(
            &app,
            "remove_member",
            json!({"workspace_id":1,"user_id":second_id,"password":PASSWORD}),
            409,
        )
        .await;
    owner
        .call(
            &app,
            "set_role",
            json!({"workspace_id":1,"user_id":second_id,"role":"viewer","password":PASSWORD}),
            409,
        )
        .await;
    owner.call(&app,"set_project_access",json!({"workspace_id":1,"project_id":p,"user_id":second_id,"granted":false,"password":PASSWORD}),409).await;
    owner.call(&app,"set_project_access",json!({"workspace_id":1,"project_id":p,"user_id":2,"granted":false,"password":PASSWORD}),200).await;
    first
        .call(&app, "get_project", json!({"project_id":p}), 403)
        .await;
    let history = second
        .call(&app, "list_project_history", json!({"project_id":p}), 200)
        .await;
    assert_eq!(history["items"][1]["actor"]["username"], "first");
    assert_eq!(history["items"][1]["snapshot"]["owner_id"], second_id);
}

#[tokio::test]
async fn avatar_and_navigation_are_scoped_to_their_owner() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    owner.bootstrap(&app, KEY).await;
    let invite = owner
        .call(
            &app,
            "create_invite",
            json!({"workspace_id":1,"role":"member","password":PASSWORD}),
            200,
        )
        .await;
    let mut member = User::default();
    member
        .call(
            &app,
            "accept_invite",
            json!({"username":"alex","password":PASSWORD,"invite":invite["invite"]}),
            200,
        )
        .await;
    let mut picture = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut picture)
        .encode_image(&image::RgbImage::new(8, 8))
        .unwrap();
    picture.extend_from_slice(b"metadata removed");
    let nav = json!(["board", "home", "-discussion"]);
    owner
        .call(
            &app,
            "update_profile",
            json!({"photo":STANDARD.encode(&picture),"navigation":nav,"snow":"off"}),
            200,
        )
        .await;
    owner
        .call(
            &app,
            "update_profile",
            json!({"navigation":["home","-home"]}),
            400,
        )
        .await;
    owner
        .call(
            &app,
            "update_profile",
            json!({"navigation":[],"photo":STANDARD.encode("<svg/>")}),
            400,
        )
        .await;
    let profile = owner.call(&app, "me", json!({}), 200).await;
    assert_eq!(profile["user"]["navigation"], nav);
    assert_eq!(profile["user"]["snow"], "off");
    assert_eq!(
        member.call(&app, "me", json!({}), 200).await["user"]["snow"],
        "auto"
    );
    owner
        .call(&app, "update_profile", json!({"snow":"yes"}), 400)
        .await;
    owner
        .call(&app, "update_profile", json!({"profile_color":"red"}), 400)
        .await;
    let colored = owner
        .call(
            &app,
            "update_profile",
            json!({"profile_color":"#3584E4"}),
            200,
        )
        .await;
    assert_eq!(colored["user"]["profile_color"], "#3584e4");
    assert_eq!(
        member
            .call(&app, "list_profile_colors", json!({}), 200)
            .await["1"],
        "#3584e4"
    );
    assert_eq!(profile["user"]["has_photo"], true);
    assert_eq!(
        member.call(&app, "me", json!({}), 200).await["user"]["navigation"],
        json!([])
    );
    assert_eq!(
        member.call(&app, "list_avatars", json!({}), 200).await["1"],
        1
    );
    let photo = |cookie: &str| {
        app.clone().oneshot(
            Request::get("/api/v1/avatar/1")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
    };
    assert_eq!(photo("").await.unwrap().status(), StatusCode::UNAUTHORIZED);
    let response = photo(&member.cookie).await.unwrap();
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    assert!(!body.ends_with(b"metadata removed"));
    assert_eq!(image::load_from_memory(&body).unwrap().width(), 8);
    owner
        .call(
            &app,
            "remove_member",
            json!({"workspace_id":1,"user_id":2,"password":PASSWORD}),
            200,
        )
        .await;
    assert_eq!(
        photo(&member.cookie).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        member.call(&app, "list_avatars", json!({}), 200).await,
        json!({})
    );
    owner
        .call(&app, "update_profile", json!({"photo":null}), 200)
        .await;
    assert_eq!(
        photo(&owner.cookie).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    // Signed public avatar endpoint for Discord embeds: requires valid webhook HMAC,
    // serves fallback JPEG when no photo is uploaded, and stops working once disabled.
    let hook = owner
        .call(
            &app,
            "create_webhook",
            json!({
                "project_id": 1,
                "url": "https://hooks.example.org/discord-avatar",
                "password": PASSWORD
            }),
            200,
        )
        .await;
    let wid = hook["id"].as_i64().unwrap();
    let secret = hook["secret"].as_str().unwrap();
    let signed_url =
        tentickets::avatar::signed_public_url("http://127.0.0.1:7310", secret, wid, 1, 0).unwrap();
    let path = signed_url.strip_prefix("http://127.0.0.1:7310").unwrap();
    let ok_resp = app
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);
    assert_eq!(ok_resp.headers()[header::CONTENT_TYPE], "image/jpeg");
    let jpeg = to_bytes(ok_resp.into_body(), 64 * 1024).await.unwrap();
    assert!(jpeg.starts_with(b"\xff\xd8"));
    let bad_resp = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/avatar/1/public?v=0&w={wid}&sig=00"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);
    owner
        .call(
            &app,
            "disable_webhook",
            json!({"project_id": 1, "webhook_id": wid, "password": PASSWORD}),
            200,
        )
        .await;
    let disabled_resp = app
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(disabled_resp.status(), StatusCode::NOT_FOUND);
    // Static web assets must return Cache-Control: no-cache so proxies/CDNs
    // never mix cached JS glue with a newly deployed WASM binary.
    let asset_resp = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(asset_resp.headers()[header::CACHE_CONTROL], "no-cache");
}

#[tokio::test]
async fn instance_registration_is_separate_from_workspace_access() {
    let tmp = tempfile::tempdir().unwrap();
    let app = make(&tmp, Some(KEY));
    let mut owner = User::default();
    let mut guest = User::default();
    let account = json!({"username":"guest","password":PASSWORD});
    guest.call(&app, "register", account.clone(), 403).await;
    assert_eq!(
        owner.bootstrap(&app, KEY).await["user"]["instance_admin"],
        true
    );
    assert_eq!(
        guest.call(&app, "me", json!({}), 200).await["registration_open"],
        false
    );
    guest.call(&app, "register", account.clone(), 403).await;
    let auth = json!({"password":PASSWORD});
    let revoked = owner
        .call(&app, "create_registration_invite", auth.clone(), 200)
        .await;
    owner
        .call(
            &app,
            "revoke_registration_invite",
            json!({"password":PASSWORD,"invite_id":revoked["id"]}),
            200,
        )
        .await;
    let mut signup = account.clone();
    signup["invite"] = revoked["invite"].clone();
    guest.call(&app, "register", signup.clone(), 401).await;
    let code = owner
        .call(&app, "create_registration_invite", auth.clone(), 200)
        .await;
    signup["invite"] = code["invite"].clone();
    let reply = guest.call(&app, "register", signup.clone(), 200).await;
    assert_eq!(reply["user"]["instance_admin"], false);
    assert!(reply["workspace_id"].is_null());
    assert_eq!(
        guest.call(&app, "list_workspaces", json!({}), 200).await["items"],
        json!([])
    );
    assert_eq!(
        guest
            .call(&app, "update_profile", json!({"locale":"ja"}), 200)
            .await["user"]["locale"],
        "ja"
    );
    let mut next = User::default();
    signup["username"] = json!("another");
    next.call(&app, "register", signup.clone(), 401).await;
    let ws = guest
        .call(&app, "create_workspace", json!({"name":"Other"}), 200)
        .await;
    guest
        .call(
            &app,
            "create_project",
            json!({"workspace_id":ws["id"],"key":"EX","name":"Example"}),
            200,
        )
        .await;
    guest.call(&app, "list_users", json!({}), 403).await;
    guest
        .call(&app, "create_registration_invite", auth.clone(), 403)
        .await;
    let open = json!({"password":PASSWORD,"registration_open":true});
    guest
        .call(&app, "set_registration", open.clone(), 403)
        .await;
    let invite = guest
        .call(
            &app,
            "create_invite",
            json!({"workspace_id":ws["id"],"password":PASSWORD}),
            200,
        )
        .await;
    signup["invite"] = invite["invite"].clone();
    next.call(&app, "accept_invite", signup, 401).await;
    owner.call(&app, "set_registration", open, 200).await;
    assert_eq!(
        next.call(&app, "me", json!({}), 200).await["registration_open"],
        true
    );
    next.call(
        &app,
        "register",
        json!({"username":"another","password":PASSWORD}),
        200,
    )
    .await;
    owner
        .call(
            &app,
            "set_registration",
            json!({"password":PASSWORD,"registration_open":false}),
            200,
        )
        .await;
    next.call(
        &app,
        "join_workspace",
        json!({"invite":invite["invite"]}),
        200,
    )
    .await;
    let users = owner.call(&app, "list_users", json!({}), 200).await;
    assert_eq!(users["items"].as_array().unwrap().len(), 3);
    assert_eq!(users["invites"], json!([]));
    User::default()
        .call(
            &app,
            "register",
            json!({"username":"closed","password":PASSWORD}),
            403,
        )
        .await;
}
