//! The request body is streamed, never parsed as JSON or held in SQLite. Content
//! is published only after a second authorization check. Blobs are immutable:
//! metadata in the same transaction as the event determines visibility.
use super::*;
use crate::auth::Credential;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::ErrorKind,
    path::{Path as FsPath, PathBuf},
    time::Duration,
};
use tokio::{fs, io::AsyncWriteExt, sync::Semaphore, time::timeout};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

const MAX_BYTES: u64 = 16 * 1024 * 1024;
static UPLOADS: Semaphore = Semaphore::const_new(2);
static DOWNLOADS: Semaphore = Semaphore::const_new(12);

pub fn router() -> Router<App> {
    Router::new()
        .route("/api/v1/attachments", post(upload))
        .route("/api/v1/attachments/{id}", get(download))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    project_id: i64,
    ticket_id: Option<i64>,
    document_id: Option<i64>,
    inbox_id: Option<i64>,
    filename: String,
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 240
        || name.trim() != name
        || name == "."
        || name == ".."
        || name.chars().any(|c| {
            c.is_control()
                || matches!(c,'/'|'\\'|':'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return Err(Error::bad("Invalid filename"));
    }
    Ok(())
}

fn disposition(name: &str) -> String {
    let mut result = String::from("attachment; filename=\"download\"; filename*=UTF-8''");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"._-".contains(&byte) {
            result.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(result, "%{byte:02X}");
        }
    }
    result
}

struct Target {
    project: i64,
    column: &'static str,
    id: i64,
    role: String,
}

impl Request<'_, '_> {
    fn target(&self, write: bool) -> Result<Target> {
        let (column, table, archived, target) = match (
            optional_id(self.args, "ticket_id")?,
            optional_id(self.args, "document_id")?,
            optional_id(self.args, "inbox_id")?,
        ) {
            (Some(t), None, None) => ("ticket_id", "tickets", "archived", t),
            (None, Some(d), None) => ("document_id", "documents", "archived", d),
            (None, None, Some(i)) => ("inbox_id", "inbox", "status='archived'", i),
            _ => {
                return Err(Error::bad(
                    "Expected exactly one ticket, document or Inbox item",
                ));
            }
        };
        let (project, in_trash) = self.tx.query_row(
            &format!("SELECT project_id,{archived} FROM {table} WHERE id=?"),
            [target],
            |r| Ok((r.get(0)?, r.get::<_, bool>(1)?)),
        )?;
        let role = self.access(project, write)?;
        if write && in_trash {
            return Err(Error::bad("Restore the item before uploading"));
        }
        Ok(Target {
            project,
            column,
            id: target,
            role,
        })
    }

    pub(super) fn list_attachments(&self) -> Result<Value> {
        let scope = self.target(false)?;
        let (cursor, limit) = self.page()?;
        let archived = boolean(self.args, "archived", false)?;
        let sql = format!(
            "{SELECT} WHERE a.project_id=? AND a.{}=? AND a.archived=? AND a.id<? ORDER BY a.id DESC LIMIT ?",
            scope.column
        );
        let mut stmt = self.tx.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(
                params![scope.project, scope.id, archived, cursor, limit + 1],
                metadata,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(page(rows, limit, "id"))
    }

    fn attachment(&self, target: i64, write: bool) -> Result<Value> {
        let data = self
            .tx
            .query_row(&format!("{SELECT} WHERE a.id=?"), [target], metadata)?;
        let role = self.access(id(&data, "project_id")?, write)?;
        if write
            && self.actor.user_id != id(&data, "author_id")?
            && !matches!(role.as_str(), "owner" | "admin")
        {
            return Err(Error::forbidden());
        }
        Ok(data)
    }

    pub(super) fn get_attachment(&self) -> Result<Value> {
        self.attachment(id(self.args, "attachment_id")?, false)
    }

    pub(super) fn change_attachment(&self, archived: bool) -> Result<Value> {
        let target = id(self.args, "attachment_id")?;
        let prior = self.attachment(target, true)?;
        let revision = id(self.args, "expected_revision")?;
        if revision != id(&prior, "revision")? {
            return Err(Error::new("stale_revision", "Attachment has changed"));
        }
        if prior["archived"] == archived {
            return Ok(prior);
        }
        self.tx.execute(
            "UPDATE attachments SET archived=?,revision=revision+1 WHERE id=? AND revision=?",
            params![archived, target, revision],
        )?;
        self.record_file(target, if archived { "archived" } else { "restored" })
    }

    fn record_file(&self, target: i64, action: &str) -> Result<Value> {
        let item = self.attachment(target, false)?;
        let cursor = emit(
            self.tx,
            self.actor,
            id(&item, "project_id")?,
            "attachment",
            target,
            action,
            &json!({
                "revision":item["revision"],"ticket_id":item["ticket_id"],"document_id":item["document_id"],
                "inbox_id":item["inbox_id"],"archived":item["archived"]
            }),
        )?;
        self.tx.execute(
            "INSERT INTO attachment_revisions(attachment_id,revision,archived,event_id)
            SELECT id,revision,archived,? FROM attachments WHERE id=?",
            [cursor, target],
        )?;
        Ok(item)
    }

    fn publish(
        &self,
        dir: &FsPath,
        file: Temp,
        size: u64,
        hash: &str,
        key: Option<&str>,
    ) -> Result<Value> {
        let scope = self.target(true)?;
        let s = self.actor;
        let token = s.token_id.unwrap_or(0);
        let request_hash =
            crate::auth::digest(&json!({"meta":self.args,"sha256":hash}).to_string());
        if let Some(key) = key {
            let old=self.tx.query_row(
                "SELECT digest,result,role FROM idempotency WHERE project_id=? AND user_id=? AND token=? AND op='upload_attachment' AND request_key=?",
                params![scope.project,s.user_id,token,key],|r|Ok((r.get::<_,Vec<u8>>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()?;
            if let Some((digest, saved, role)) = old {
                if role != scope.role {
                    return Err(Error::forbidden());
                }
                if digest != request_hash {
                    return Err(Error::new(
                        "conflict",
                        "Idempotency-Key used with different file",
                    ));
                }
                return Ok(serde_json::from_str(&saved)?);
            }
        }
        let display = string(self.args, "filename", 240, true)?;
        self.tx.execute(&format!("INSERT INTO attachments(project_id,{},author_id,token_id,badge,filename,size,sha256,created_at)
            VALUES(?,?,?,?,?,?,?,?,?)",scope.column),params![scope.project,scope.id,s.user_id,s.token_id,s.badge,display,size as i64,hash,now()])?;
        let item = self.record_file(self.tx.last_insert_rowid(), "uploaded")?;
        if let Some(key) = key {
            self.tx.execute("INSERT INTO idempotency(project_id,user_id,token,op,request_key,digest,role,result,created_at)
                VALUES(?,?,?,'upload_attachment',?,?,?,?,?)",
                params![scope.project,s.user_id,token,key,request_hash,scope.role,item.to_string(),now()])?;
        }

        // Link without replacement before commit: a power loss can leave an
        // unreferenced blob, never a published row pointing to a partial file.
        let destination = dir.join(hash);
        match std::fs::hard_link(&file.0, &destination) {
            Ok(()) => std::fs::File::open(dir)?.sync_all()?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let existing = std::fs::symlink_metadata(destination)?;
                if !existing.is_file() || existing.len() != size {
                    return Err(Error::internal());
                }
            }
            Err(e) => return Err(e.into()),
        }
        Ok(item)
    }
}

const SELECT: &str =
    "SELECT a.id,a.project_id,a.ticket_id,a.inbox_id,a.document_id,a.author_id,u.username,
    a.token_id,a.badge,a.filename,a.size,a.sha256,a.revision,a.archived,a.created_at
    FROM attachments a JOIN users u ON u.id=a.author_id";

fn metadata(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let file: i64 = r.get(0)?;
    Ok(
        json!({"id":file,"project_id":r.get::<_,i64>(1)?,"ticket_id":r.get::<_,Option<i64>>(2)?,
            "inbox_id":r.get::<_,Option<i64>>(3)?,"document_id":r.get::<_,Option<i64>>(4)?,
            "author_id":r.get::<_,i64>(5)?,"username":r.get::<_,String>(6)?,
            "token_id":r.get::<_,Option<i64>>(7)?,"badge":r.get::<_,Option<String>>(8)?,"filename":r.get::<_,String>(9)?,
            "size":r.get::<_,i64>(10)?,"sha256":r.get::<_,String>(11)?,"revision":r.get::<_,i64>(12)?,
            "archived":r.get::<_,bool>(13)?,"created_at":r.get::<_,i64>(14)?,"download_path":format!("/api/v1/attachments/{file}")
        }),
    )
}

// Private random staging names are never used for downloads. Unlink on abort,
// timeout, dispatch error and successful publication alike.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let path = std::mem::take(&mut self.0);
        let clean = move || {
            let _ = std::fs::remove_file(path);
        };
        if let Ok(h) = tokio::runtime::Handle::try_current() {
            h.spawn_blocking(clean);
        } else {
            clean();
        }
    }
}

async fn stream_body(dir: &FsPath, body: Body) -> Result<(Temp, u64, String)> {
    let path = dir.join(format!(".part-{}", Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&path).await?;
    let temp = Temp(path);
    let mut stream = body.into_data_stream();
    let mut hasher = Sha256::new();
    let mut size = 0;
    while let Some(part) = stream.next().await {
        let chunk = part.map_err(|_| Error::bad("Upload interrupted"))?;
        size += chunk.len() as u64;
        if size > MAX_BYTES {
            return Err(Error::bad("Maximum upload size: 16 MiB"));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    file.sync_all().await?;
    Ok((temp, size, hex::encode(hasher.finalize())))
}

async fn upload(
    State(app): State<App>,
    headers: HeaderMap,
    Query(meta): Query<Upload>,
    body: Body,
) -> Result<Json<Value>> {
    let cred = Credential::extract(&headers)?;
    validate_name(&meta.filename)?;
    let args = serde_json::to_value(meta)?;
    let key = headers
        .get("idempotency-key")
        .map(|k| {
            k.to_str()
                .ok()
                .filter(|s| !s.trim().is_empty() && s.len() <= 128)
                .map(str::to_owned)
                .ok_or_else(|| Error::bad("Invalid Idempotency-Key"))
        })
        .transpose()?;
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|size| size > MAX_BYTES)
    {
        return Err(Error::bad("Maximum upload size: 16 MiB"));
    }
    let initial = cred.clone();
    let first = args.clone();
    app.db
        .call(move |tx| {
            let actor = initial.resolve(tx, true)?;
            Request {
                tx,
                actor: &actor,
                args: &first,
            }
            .target(true)?;
            Ok(())
        })
        .await?;
    let _permit = UPLOADS.try_acquire().map_err(|_| Error::busy())?;
    let dir = app.config.data.join("attachments");
    fs::create_dir_all(&dir).await?;
    if !fs::symlink_metadata(&dir).await?.is_dir() {
        return Err(Error::internal());
    }
    let (file, size, hash) = timeout(Duration::from_secs(120), stream_body(&dir, body))
        .await
        .map_err(|_| Error::bad("Upload timed out"))??;
    // Recheck the exact session, token, project and parent after streaming.
    let response = app
        .db
        .call(move |tx| {
            let actor = cred.resolve(tx, true)?;
            Request {
                tx,
                actor: &actor,
                args: &args,
            }
            .publish(&dir, file, size, &hash, key.as_deref())
        })
        .await?;
    Ok(Json(response))
}

async fn download(
    State(app): State<App>,
    headers: HeaderMap,
    Path(file_id): Path<i64>,
) -> Result<Response> {
    let cred = Credential::extract(&headers)?;
    let meta = app
        .db
        .call(move |tx| {
            let actor = cred.resolve(tx, false)?;
            Request {
                tx,
                actor: &actor,
                args: &Value::Null,
            }
            .attachment(file_id, false)
        })
        .await?;
    if meta["archived"] == true {
        return Err(missing());
    }
    let digest = string(&meta, "sha256", 64, true)?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::internal());
    }
    let permit = DOWNLOADS.try_acquire().map_err(|_| Error::busy())?;
    let dir = app.config.data.join("attachments");
    if !fs::symlink_metadata(&dir).await?.is_dir() {
        return Err(Error::internal());
    }
    let path = dir.join(digest);
    let actual = fs::symlink_metadata(&path).await?;
    if !actual.is_file() || meta["size"] != actual.len() {
        return Err(Error::internal());
    }
    let file = fs::File::open(path).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata().await?;
        if (opened.dev(), opened.ino()) != (actual.dev(), actual.ino()) {
            return Err(Error::internal());
        }
    }
    let stream = async_stream::stream! {
        let _permit=permit;
        let mut chunks=ReaderStream::with_capacity(file,32768);
        while let Some(bytes)=chunks.next().await{yield bytes;}
    };
    let disposition = disposition(string(&meta, "filename", 240, true)?);
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CONTENT_LENGTH, actual.len().to_string()),
            (header::CACHE_CONTROL, "private, no-store".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}
