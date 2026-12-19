//! The sole SQLite worker owns the connection. Every domain call authenticates,
//! authorizes, writes and records its events in one serial transaction.
use crate::{Config, access, auth, collab, domain};
use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{oneshot, watch};

#[derive(Clone, Debug, Serialize)]
pub struct Error {
    pub code: String,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new("validation", message)
    }
    pub fn forbidden() -> Self {
        Self::new("forbidden", "Permission denied")
    }
    pub fn auth() -> Self {
        Self::new("unauthorized", "Authentication required or invalid")
    }
    pub fn internal() -> Self {
        Self::new("internal", "Internal error")
    }
    pub fn busy() -> Self {
        Self::new("busy", "Server busy. Retry shortly")
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Error {}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::QueryReturnedNoRows => Self::new("not_found", "Not found"),
            rusqlite::Error::SqliteFailure(c, _)
                if c.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Self::new("duplicate", "Duplicate or invalid reference")
            }
            rusqlite::Error::SqliteFailure(c, _) if c.code == rusqlite::ErrorCode::DatabaseBusy => {
                Self::busy()
            }
            _ => Self::new("internal", "Database error"),
        }
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::bad("Invalid JSON")
    }
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::new("internal", "Storage unavailable")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self.code.as_str() {
            "unauthorized" | "otp_required" => StatusCode::UNAUTHORIZED,
            "forbidden" | "csrf" => StatusCode::FORBIDDEN,
            "not_found" | "unknown_operation" => StatusCode::NOT_FOUND,
            "stale_revision" | "claim_conflict" | "invalid_transition" | "conflict"
            | "duplicate" => StatusCode::CONFLICT,
            "rate_limited" => StatusCode::TOO_MANY_REQUESTS,
            "busy" => StatusCode::SERVICE_UNAVAILABLE,
            "internal" => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        };
        (status, Json(json!({"error":self}))).into_response()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Actor {
    pub user_id: i64,
    pub username: String,
    pub token_id: Option<i64>,
    pub badge: Option<String>,
    #[serde(skip)]
    pub writable: bool,
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn check_project(tx: &Transaction, a: &Actor, p: i64, write: bool) -> Result<String> {
    let role: String = tx
        .query_row(
            "SELECT role FROM project_visibility WHERE user_id=?1 AND project_id=?2",
            [a.user_id, p],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(Error::forbidden)?;
    if write && (!a.writable || role == "viewer") {
        return Err(Error::forbidden());
    }
    Ok(role)
}
pub fn emit(
    tx: &Transaction,
    a: &Actor,
    p: i64,
    entity: &str,
    id: i64,
    action: &str,
    payload: &Value,
) -> Result<i64> {
    tx.execute("INSERT INTO events(project_id,user_id,username,token_id,badge,entity,entity_id,action,payload,created_at)
                VALUES(?,?,?,?,?,?,?,?,?,?)",params![p,a.user_id,a.username,a.token_id,a.badge,entity,id,action,payload.to_string(),now()])?;
    Ok(tx.last_insert_rowid())
}
pub fn audit(tx: &Transaction, a: &Actor, w: Option<i64>, action: &str, target: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO audit(workspace_id,user_id,username,token_id,badge,action,target,created_at)
                VALUES(?,?,?,?,?,?,?,?)",
        params![
            w,
            a.user_id,
            a.username,
            a.token_id,
            a.badge,
            action,
            target,
            now()
        ],
    )?;
    Ok(())
}
pub use access::get_project;
fn head(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT coalesce(max(id),0) FROM events", [], |r| r.get(0))?)
}
fn changes(tx: &Transaction, a: &Actor, args: &Value) -> Result<Value> {
    let project = args["project_id"].as_i64();
    if let Some(p) = project {
        check_project(tx, a, p, false)?;
    }
    let mut cursor = args["cursor"].as_i64().unwrap_or(0).max(0);
    let limit = args["limit"].as_i64().unwrap_or(50).clamp(1, 100);
    let mut stmt=tx.prepare_cached("SELECT e.id,e.project_id,e.user_id,e.username,e.token_id,e.badge,e.entity,e.entity_id,e.action,e.payload,e.created_at
        FROM events e WHERE e.id>? AND (? IS NULL OR e.project_id=?) AND EXISTS(
            SELECT 1 FROM project_visibility v WHERE v.project_id=e.project_id AND v.user_id=?
        ) ORDER BY e.id LIMIT ?")?;
    let mut rows = stmt.query(params![cursor, project, project, a.user_id, limit])?;
    let mut items = vec![];
    let mut bytes = 0;
    while let Some(r) = rows.next()? {
        let payload = r.get::<_, String>(9)?;
        if bytes + payload.len() > 512 * 1024 && !items.is_empty() {
            break;
        }
        bytes += payload.len();
        cursor = r.get(0)?;
        items.push(json!({"id":cursor,"project_id":r.get::<_,i64>(1)?,"user_id":r.get::<_,i64>(2)?,"username":r.get::<_,String>(3)?,"token_id":r.get::<_,Option<i64>>(4)?,"badge":r.get::<_,Option<String>>(5)?,"entity":r.get::<_,String>(6)?,"entity_id":r.get::<_,i64>(7)?,"action":r.get::<_,String>(8)?,"payload":serde_json::from_str::<Value>(&payload)?,"created_at":r.get::<_,i64>(10)?}));
    }
    if items.is_empty() {
        cursor = cursor.max(head(tx)?);
    }
    Ok(json!({"items":items,"next_cursor":cursor}))
}

type Job = Box<dyn FnOnce(&mut Connection, &watch::Sender<i64>) + Send>;
#[derive(Clone)]
pub struct Database {
    queue: mpsc::SyncSender<Job>,
    changes: watch::Receiver<i64>,
}
impl Database {
    fn open(cfg: &Config) -> Result<(Self, bool)> {
        let mut conn = Connection::open(cfg.data.join("10tickets.db"))?;
        conn.busy_timeout(Duration::from_secs(3))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            PRAGMA cache_size=-1024; PRAGMA mmap_size=0; PRAGMA wal_autocheckpoint=256;
            PRAGMA temp_store=FILE; PRAGMA trusted_schema=OFF;",
        )?;
        let migrations = [
            include_str!("../migrations/001_core.sql"),
            domain::SCHEMA,
            collab::SCHEMA,
            collab::FILES_SCHEMA,
            collab::HOOKS_SCHEMA,
            include_str!("../migrations/006_workflow_revision.sql"),
            include_str!("../migrations/007_preferences.sql"),
            include_str!("../migrations/008_instance.sql"),
            include_str!("../migrations/009_workspace.sql"),
            include_str!("../migrations/010_snow.sql"),
            include_str!("../migrations/011_profile_color.sql"),
            crate::github::SCHEMA,
            collab::DISCORD_HOOKS_SCHEMA,
        ];
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
        if version > migrations.len() {
            return Err(Error::bad("Database requires a newer server"));
        }
        for (i, sql) in migrations.iter().enumerate().skip(version) {
            tx.execute_batch(sql).map_err(|e| {
                eprintln!("migration {} failed: {e}", i + 1);
                Error::from(e)
            })?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
        }
        tx.commit()?;
        let fresh = conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM users)", [], |r| {
            r.get::<_, bool>(0)
        })?;
        let (events, changes) = watch::channel(head(&conn)?);
        let (queue, rx) = mpsc::sync_channel::<Job>(48);
        std::thread::Builder::new()
            .name("sqlite".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job(&mut conn, &events)
                }
            })?;
        Ok((Self { queue, changes }, fresh))
    }
    pub async fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.queue
            .try_send(Box::new(move |conn, events| {
                if tx.is_closed() {
                    return;
                }
                let result = (|| {
                    let t = conn.transaction()?;
                    let out = f(&t)?;
                    let id = head(&t)?;
                    t.commit()?;
                    events.send_if_modified(|cur| {
                        if *cur == id {
                            false
                        } else {
                            *cur = id;
                            true
                        }
                    });
                    Ok(out)
                })();
                let _ = tx.send(result);
            }))
            .map_err(|_| Error::busy())?;
        rx.await.map_err(|_| Error::internal())?
    }
}
#[derive(Clone)]
pub struct App {
    pub db: Database,
    pub config: Arc<Config>,
    pub(crate) guards: Arc<auth::Guards>,
}
impl App {
    pub fn open(mut cfg: Config) -> Result<Self> {
        cfg.prepare()?;
        let (db, fresh) = Database::open(&cfg)?;
        if fresh {
            cfg.prepare_setup()?;
        } else {
            cfg.setup_key = None;
        }
        Ok(Self {
            db,
            config: Arc::new(cfg),
            guards: Arc::default(),
        })
    }
    pub fn subscribe(&self) -> watch::Receiver<i64> {
        self.db.changes.clone()
    }
    pub async fn authenticate(&self, headers: &HeaderMap) -> Result<Actor> {
        let cred = auth::Credential::extract(headers)?;
        self.db.call(move |tx| cred.resolve(tx, false)).await
    }
    pub async fn call(&self, headers: &HeaderMap, op: &str, args: Value) -> Result<Value> {
        if !args.is_object() {
            return Err(Error::bad("Expected JSON object"));
        }
        let cred = auth::Credential::extract(headers)?;
        let op = op.to_owned();
        self.db
            .call(move |tx| {
                let write = !is_read(&op);
                let actor = cred.resolve(tx, write)?;
                if write && !actor.writable {
                    return Err(Error::forbidden());
                }
                dispatch(tx, &actor, &op, &args)
            })
            .await
    }
}
fn is_read(op: &str) -> bool {
    op.starts_with("list_")
        || op.starts_with("get_")
        || matches!(
            op,
            "find_available_work" | "search" | "export_project" | "export_markdown" | "diagnostics"
        )
}
fn dispatch(tx: &Transaction, a: &Actor, op: &str, args: &Value) -> Result<Value> {
    if [
        "actor",
        "badge",
        "username",
        "token_id",
        "user_id",
        "actor_id",
        "token_label",
    ]
    .iter()
    .any(|k| args.get(*k).is_some())
    {
        return Err(Error::bad("Identity is derived from authentication"));
    }
    // These create new scopes. Never bind their receipt to an unrelated
    // already-visible project or permit replay there.
    if matches!(
        op,
        "create_workspace"
            | "create_project"
            | "create_idea"
            | "update_idea"
            | "mark_all_notifications_read"
    ) && (args.get("project_id").is_some() || args.get("idempotency_key").is_some())
    {
        return Err(Error::bad(
            "This operation takes no project_id or idempotency_key",
        ));
    }
    if op == "get_changes" {
        return changes(tx, a, args);
    }
    if op == "export_project" {
        return crate::portable::export(tx, a, args);
    }
    if op == "diagnostics" {
        return crate::portable::diagnostics(tx, a, args);
    }
    let execute = || {
        access::run(tx, a, op, args)
            .or_else(|| domain::run(tx, a, op, args))
            .or_else(|| collab::run(tx, a, op, args))
            .unwrap_or_else(|| Err(Error::new("unknown_operation", "Unknown operation")))
    };
    if op == "process_inbox_item" && args["idempotency_key"].as_str().is_none() {
        return Err(Error::bad("idempotency_key required"));
    }
    let Some(key) = args["idempotency_key"].as_str().filter(|_| !is_read(op)) else {
        return execute();
    };
    if key.trim().is_empty() || key.len() > 128 {
        return Err(Error::bad("Invalid idempotency_key"));
    }
    let p = args["project_id"]
        .as_i64()
        .ok_or_else(|| Error::bad("Idempotent writes require project_id"))?;
    let role = check_project(tx, a, p, true)?;
    let digest = auth::digest(&args.to_string());
    let token = a.token_id.unwrap_or(0);
    let old=tx.query_row("SELECT digest,result,role FROM idempotency WHERE project_id=? AND user_id=? AND token=? AND op=? AND request_key=?",
        params![p,a.user_id,token,op,key],|r|Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
    if let Some((hash, saved, initial_role)) = old {
        if role != initial_role {
            return Err(Error::forbidden());
        }
        if digest != hash {
            return Err(Error::new(
                "conflict",
                "This idempotency key was used with different arguments",
            ));
        }
        return Ok(serde_json::from_str(&saved)?);
    }
    let out = execute()?;
    tx.execute(
        "INSERT INTO idempotency VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            p,
            a.user_id,
            token,
            op,
            key,
            digest,
            role,
            out.to_string(),
            now()
        ],
    )?;
    Ok(out)
}
