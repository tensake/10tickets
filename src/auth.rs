//! Session and personal credentials never share an authority path: token
//! requests cannot use the cookie-only management operations below.
use crate::{
    access,
    base::{Actor, App, Error, Result, audit, now},
};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::http::{HeaderMap, header};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, KeyInit, Mac};
use rand::{RngCore, rngs::OsRng};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut data = [0; N];
    OsRng.fill_bytes(&mut data);
    data
}
pub(crate) fn secret() -> String {
    hex::encode(random::<32>())
}
pub(crate) fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
fn csrf(secret: &str) -> String {
    hex::encode(digest(&format!("v1:csrf:{secret}")))
}
fn same(a: &str, b: &str) -> bool {
    bool::from(digest(a).ct_eq(&digest(b)))
}
const EXPIRES: i64 = 14 * 24 * 60 * 60;
pub(crate) const COOKIE: &str = "tt_session";
#[derive(Clone)]
pub struct Credential {
    token: bool,
    secret: String,
    trusted: bool,
}
impl Credential {
    pub(crate) fn session_id(&self, tx: &Transaction<'_>) -> Result<i64> {
        if self.token {
            return Err(Error::forbidden());
        }
        tx.query_row(
            "SELECT id FROM sessions WHERE digest=? AND expires_at>?",
            params![digest(&self.secret), now()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(Error::auth)
    }

    pub fn extract(h: &HeaderMap) -> Result<Self> {
        if let Some(b) = h.get(header::AUTHORIZATION) {
            let secret = b
                .to_str()
                .ok()
                .and_then(|s| s.strip_prefix("Bearer "))
                .ok_or_else(Error::auth)?;
            if !secret.starts_with("tt_") || secret.len() != 67 {
                return Err(Error::auth());
            }
            return Ok(Self {
                token: true,
                secret: secret.into(),
                trusted: true,
            });
        }
        let value = h
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|s| s.to_str().ok())
            .flat_map(|line| line.split(';'))
            .filter_map(|kv| kv.trim().split_once('='))
            .find(|(k, _)| *k == COOKIE)
            .map(|(_, v)| v)
            .filter(|s| s.len() == 64)
            .ok_or_else(Error::auth)?;
        let trusted = h
            .get("x-csrf-token")
            .and_then(|s| s.to_str().ok())
            .is_some_and(|t| same(t, &csrf(value)));
        Ok(Self {
            token: false,
            secret: value.into(),
            trusted,
        })
    }
    pub fn resolve(&self, tx: &Transaction, write: bool) -> Result<Actor> {
        if write && !self.trusted {
            return Err(Error::new("csrf", "Missing or invalid CSRF token"));
        }
        if self.token {
            let a=tx.query_row("SELECT u.id,u.username,t.id,t.label,t.mode FROM tokens t JOIN users u ON u.id=t.user_id
              WHERE t.digest=? AND t.revoked_at IS NULL",[digest(&self.secret)],|r|Ok(Actor{user_id:r.get(0)?,username:r.get(1)?,token_id:r.get(2)?,badge:r.get(3)?,writable:r.get::<_,String>(4)?=="write"})).optional()?.ok_or_else(Error::auth)?;
            if write && !a.writable {
                return Err(Error::forbidden());
            }
            tx.execute("UPDATE tokens SET last_used=?1 WHERE id=?2 AND (last_used IS NULL OR last_used<?1-30)",params![now(),a.token_id])?;
            Ok(a)
        } else {
            tx.query_row("SELECT u.id,u.username FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.digest=? AND s.expires_at>?",
                params![digest(&self.secret),now()],|r|Ok(human(r.get(0)?,r.get(1)?))).optional()?.ok_or_else(Error::auth)
        }
    }
}
fn human(user_id: i64, username: String) -> Actor {
    Actor {
        user_id,
        username,
        token_id: None,
        badge: None,
        writable: true,
    }
}
pub(crate) struct Guards {
    outstanding: Semaphore,
    passwords: Arc<Semaphore>,
    failures: Mutex<VecDeque<(i64, Vec<u8>)>>,
}
impl Default for Guards {
    fn default() -> Self {
        Self {
            outstanding: Semaphore::new(10),
            passwords: Arc::new(Semaphore::new(1)),
            failures: Mutex::default(),
        }
    }
}
impl Guards {
    fn check(&self, key: &[u8]) -> Result<()> {
        let mut g = self.failures.lock().map_err(|_| Error::internal())?;
        while g.front().is_some_and(|(at, _)| *at <= now() - 60) {
            g.pop_front();
        }
        if g.len() >= 40 || g.iter().filter(|(_, k)| k == key).count() >= 12 {
            return Err(Error::new(
                "rate_limited",
                "Too many attempts. Wait one minute",
            ));
        }
        Ok(())
    }
    fn failed(&self, key: Vec<u8>) {
        if let Ok(mut g) = self.failures.lock() {
            g.push_back((now(), key));
        }
    }
    /// Argon2id's 19 MiB buffer is never allocated twice concurrently.
    /// The permit lives in the blocking job even if the client disconnects.
    async fn password(&self, plain: String, expected: Option<String>) -> Result<String> {
        let permit = self
            .passwords
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Error::busy())?;
        tokio::task::spawn_blocking(move || {
            let _exclusive = permit;
            let a = Argon2::default();
            if let Some(hash) = expected {
                let parsed = PasswordHash::new(&hash).map_err(|_| Error::internal())?;
                a.verify_password(plain.as_bytes(), &parsed)
                    .map_err(|_| Error::auth())?;
                Ok(hash)
            } else {
                let salt = SaltString::generate(&mut OsRng);
                a.hash_password(plain.as_bytes(), &salt)
                    .map(|h| h.to_string())
                    .map_err(|_| Error::internal())
            }
        })
        .await
        .map_err(|_| Error::internal())?
    }
}

pub(crate) fn string<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max)
        .ok_or_else(|| Error::bad(format!("Invalid {k}")))
}
pub(crate) fn id(v: &Value, k: &str) -> Result<i64> {
    v[k].as_i64()
        .filter(|i| *i > 0)
        .ok_or_else(|| Error::bad(format!("Invalid {k}")))
}
fn username(v: &Value) -> Result<String> {
    let name = string(v, "username", 48)?;
    if name.len() < 2
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(Error::bad("Username requires 2-48 letters, digits or ._-"));
    }
    Ok(name.into())
}
fn new_pass(v: &Value, k: &str) -> Result<String> {
    let password = string(v, k, 1024)?;
    if !(12..=256).contains(&password.chars().count()) {
        return Err(Error::bad("Password requires 12-256 characters"));
    }
    Ok(password.into())
}
fn code_at(secret: &[u8], counter: i64) -> Result<String> {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).map_err(|_| Error::internal())?;
    mac.update(&counter.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let ix = (hash[19] & 15) as usize;
    let n = u32::from_be_bytes(hash[ix..ix + 4].try_into().map_err(|_| Error::internal())?)
        & 0x7fffffff;
    Ok(format!("{:06}", n % 1_000_000))
}
fn verify_otp(secret: &[u8], last: Option<i64>, v: &Value) -> Result<i64> {
    let code = v["otp"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::new("otp_required", "One-time code required"))?;
    let t = now() / 30;
    for counter in t - 1..=t + 1 {
        if same(&code_at(secret, counter)?, code) && last.is_none_or(|old| counter > old) {
            return Ok(counter);
        }
    }
    Err(Error::auth())
}
fn confirm(tx: &Transaction, user: i64, hash: &str, v: &Value) -> Result<()> {
    let (secret, last) = tx
        .query_row(
            "SELECT totp,last_totp FROM users WHERE id=? AND password_hash=?",
            params![user, hash],
            |r| Ok((r.get::<_, Option<Vec<u8>>>(0)?, r.get::<_, Option<i64>>(1)?)),
        )
        .optional()?
        .ok_or_else(Error::auth)?;
    if let Some(key) = secret {
        let counter = verify_otp(&key, last, v)?;
        tx.execute("UPDATE users SET last_totp=? WHERE id=?", [counter, user])?;
    }
    Ok(())
}
fn recovery(tx: &Transaction, user: i64) -> Result<String> {
    let code = hex::encode(random::<16>());
    tx.execute(
        "INSERT INTO recovery_codes(user_id,digest) VALUES(?,?)",
        params![user, digest(&code)],
    )?;
    Ok(code)
}

fn has_tokens(tx: &Transaction, user: i64) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM tokens WHERE user_id=? AND revoked_at IS NULL)",
        [user],
        |r| r.get(0),
    )?)
}

fn me(tx: &Transaction, a: &Actor, secret: &str) -> Result<Value> {
    // The browser can recognize the same sign-in after reload without putting
    // a cookie, CSRF token or database credential into web storage.
    let session_key = hex::encode(digest(&format!("v1:storage:{secret}")));
    let has_tokens = has_tokens(tx, a.user_id)?;
    let user = tx.query_row(
        "SELECT display_name,theme,locale,density,avatar,totp IS NOT NULL,navigation,
                EXISTS(SELECT 1 FROM avatars WHERE user_id=users.id),
                EXISTS(SELECT 1 FROM instance WHERE admin_id=users.id),snow,profile_color
         FROM users WHERE id=?",
        [a.user_id],
        |r| {
            let navigation: Value =
                serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default();
            Ok(json!({
                "id":a.user_id,"username":a.username,"display_name":r.get::<_,String>(0)?,
                "theme":r.get::<_,String>(1)?,"locale":r.get::<_,String>(2)?,
                "density":r.get::<_,String>(3)?,"avatar":r.get::<_,String>(4)?,
                "totp":r.get::<_,bool>(5)?,"navigation":navigation,"has_photo":r.get::<_,bool>(7)?,"instance_admin":r.get::<_,bool>(8)?,
                "snow":r.get::<_,String>(9)?,"profile_color":r.get::<_,String>(10)?, "has_tokens":has_tokens
            }))
        },
    )?;
    Ok(json!({"bootstrap":false,"session_key":session_key,"csrf":csrf(secret),"user":user}))
}
type Reply = (Value, Option<String>);
fn session(tx: &Transaction, a: &Actor) -> Result<Reply> {
    let cookie = secret();
    tx.execute("DELETE FROM sessions WHERE expires_at<=?", [now()])?;
    tx.execute(
        "INSERT INTO sessions(user_id,digest,created_at,expires_at) VALUES(?,?,?,?)",
        params![a.user_id, digest(&cookie), now(), now() + EXPIRES],
    )?;
    audit(tx, a, None, "login", tx.last_insert_rowid())?;
    Ok((me(tx, a, &cookie)?, Some(cookie)))
}
fn join(tx: &Transaction, invite: &str, a: &Actor) -> Result<i64> {
    let (w, role): (i64, String) = tx
        .query_row(
            "DELETE FROM invites WHERE digest=? AND expires_at>? RETURNING workspace_id,role",
            params![digest(invite), now()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(Error::auth)?;
    tx.execute(
        "INSERT INTO members(workspace_id,user_id,role) VALUES(?,?,?)",
        params![w, a.user_id, role],
    )?;
    audit(tx, a, Some(w), "join_workspace", a.user_id)?;
    Ok(w)
}

pub async fn handle(app: &App, h: &HeaderMap, op: String, v: Value) -> Result<Reply> {
    if !v.is_object() {
        return Err(Error::bad("Expected an object"));
    }
    if !matches!(
        op.as_str(),
        "me" | "bootstrap"
            | "login"
            | "accept_invite"
            | "register"
            | "set_registration"
            | "create_registration_invite"
            | "revoke_registration_invite"
            | "recover_account"
            | "logout"
            | "update_profile"
            | "create_invite"
            | "join_workspace"
            | "list_tokens"
            | "list_avatars"
            | "list_profile_colors"
            | "list_sessions"
            | "create_token"
            | "revoke_token"
            | "revoke_session"
            | "change_password"
            | "begin_totp"
            | "enable_totp"
            | "disable_totp"
            | "set_role"
            | "remove_member"
            | "set_project_access"
            | "transfer_project"
            | "revoke_invite"
            | "create_webhook"
            | "update_webhook"
            | "disable_webhook"
            | "test_webhook"
            | "replay_webhook"
            | "get_github_integration"
            | "configure_github_integration"
            | "list_users"
            | "list_invites"
    ) {
        return Ok((app.call(h, &op, v).await?, None));
    }
    if h.contains_key(header::AUTHORIZATION) {
        return Err(Error::forbidden());
    }
    let cred = Credential::extract(h).ok();
    if op == "me" {
        return app
            .db
            .call(move |tx| {
                if let Some(c) = cred {
                    match c.resolve(tx, false) {
                        Ok(a) => return Ok((me(tx, &a, &c.secret)?, None)),
                        Err(e) if e.code == "unauthorized" => (),
                        Err(e) => return Err(e),
                    }
                }
                let fresh: bool =
                    tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM users)", [], |r| r.get(0))?;
                Ok((json!({"bootstrap":fresh,"registration_open":registration_open(tx)?,"user":null,"csrf":""}), None))
            })
            .await;
    }
    if matches!(
        op.as_str(),
        "logout"
            | "update_profile"
            | "list_tokens"
            | "list_avatars"
            | "list_profile_colors"
            | "list_sessions"
            | "list_users"
            | "list_invites"
            | "get_github_integration"
            | "join_workspace"
    ) {
        let c = cred.ok_or_else(Error::auth)?;
        return app
            .db
            .call(move |tx| {
                let a = c.resolve(tx, !op.starts_with("list_") && !op.starts_with("get_"))?;
                profile(tx, &a, &op, &v, &c)
            })
            .await;
    }
    let _pending = app
        .guards
        .outstanding
        .try_acquire()
        .map_err(|_| Error::busy())?;
    let key = digest(&v["username"].as_str().unwrap_or(&op).to_ascii_lowercase());
    app.guards.check(&key)?;
    let result = protected(app, cred, &op, v).await;
    if let Err(e) = &result
        && matches!(
            e.code.as_str(),
            "unauthorized" | "otp_required" | "forbidden"
        )
    {
        app.guards.failed(key);
    }
    if op == "bootstrap" && result.is_ok() && app.config.generated_key {
        let _ = tokio::fs::remove_file(app.config.data.join("setup.key")).await;
    }
    result
}

fn registration_open(tx: &Transaction) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM instance WHERE registration_open=1)",
        [],
        |r| r.get(0),
    )?)
}

fn instance_admin(tx: &Transaction, user: i64) -> Result<()> {
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM instance WHERE admin_id=?)",
        [user],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::forbidden());
    }
    Ok(())
}

// Check before hashing and again in the write transaction, since a code can
// expire, be used or revoked, or registration can close during password hashing.
fn signup_allowed(tx: &Transaction, workspace: bool, code: Option<&[u8]>) -> Result<()> {
    let Some(digest) = code else {
        return if !workspace && registration_open(tx)? {
            Ok(())
        } else {
            Err(Error::forbidden())
        };
    };
    let sql = if workspace {
        "SELECT 1 FROM invites i JOIN instance s ON s.id=1
         WHERE i.digest=? AND i.expires_at>? AND (s.registration_open OR i.created_by=s.admin_id)"
    } else {
        "SELECT 1 FROM registration_invites WHERE digest=? AND expires_at>?"
    };
    tx.query_row(sql, params![digest, now()], |_| Ok(()))
        .optional()?
        .ok_or_else(Error::auth)
}

async fn protected(app: &App, cred: Option<Credential>, op: &str, v: Value) -> Result<Reply> {
    match op {
        "bootstrap" | "accept_invite" | "register" => {
            let workspace = op == "accept_invite";
            let first = op == "bootstrap";
            if first
                && !app
                    .config
                    .setup_key
                    .as_deref()
                    .is_some_and(|expected| same(expected, v["setup_key"].as_str().unwrap_or("")))
            {
                return Err(Error::auth());
            }
            let name = username(&v)?;
            let pass = new_pass(&v, "password")?;
            let code = if !first && (workspace || v.get("invite").is_some()) {
                Some(digest(string(&v, "invite", 128)?))
            } else {
                None
            };
            if !first {
                let check = code.clone();
                app.db
                    .call(move |tx| signup_allowed(tx, workspace, check.as_deref()))
                    .await?;
            }
            let hash = app.guards.password(pass, None).await?;
            app.db.call(move|tx|{
                if first {
                    if tx.query_row("SELECT EXISTS(SELECT 1 FROM users)",[],|r|r.get::<_,bool>(0))?{return Err(Error::forbidden());}
                } else {
                    signup_allowed(tx,workspace,code.as_deref())?;
                }
                tx.execute("INSERT INTO users(username,password_hash,display_name,created_at) VALUES(?,?,?,?)",params![name,hash,name,now()])?;
                let a=human(tx.last_insert_rowid(),name);
                let mut project=None;
                let w=if first{
                    tx.execute("INSERT INTO instance(id,admin_id) VALUES(1,?)",[a.user_id])?;
                    let ws=access::create_workspace(tx,&a,v["workspace"].as_str().unwrap_or("Workspace"))?;
                    let p=access::create_project(tx,&a,ws,&json!({"name":v["project"].as_str().unwrap_or("First project"),"key":v["key"].as_str().unwrap_or("TEN")}))?;
                    project=Some(p["id"].clone());
                    Some(ws)
                }else if workspace{
                    Some(join(tx,string(&v,"invite",128)?,&a)?)
                }else{
                    if let Some(d)=code {
                        tx.execute("DELETE FROM registration_invites WHERE digest=?",[d])?;
                    }
                    audit(tx,&a,None,"register",a.user_id)?;
                    None
                };
                let (mut body,session)=session(tx,&a)?;
                body["workspace_id"]=json!(w); body["project_id"]=json!(project);
                body["recovery_code"]=json!(recovery(tx,a.user_id)?);
                Ok((body,session))
            }).await
        }
        "login" => {
            let name = username(&v)?;
            let row = app
                .db
                .call(move |tx| {
                    Ok(tx
                        .query_row(
                            "SELECT id,username,password_hash FROM users WHERE username=?",
                            [name],
                            |r| Ok((human(r.get(0)?, r.get(1)?), r.get::<_, String>(2)?)),
                        )
                        .optional()?)
                })
                .await?;
            let pass = string(&v, "password", 1024)?.to_owned();
            let expected = row.as_ref().map(|r| r.1.clone());
            let hash = app.guards.password(pass, expected).await?;
            let (a, _) = row.ok_or_else(Error::auth)?;
            app.db
                .call(move |tx| {
                    confirm(tx, a.user_id, &hash, &v)?;
                    session(tx, &a)
                })
                .await
        }
        "recover_account" => {
            let name = username(&v)?;
            let d = digest(string(&v, "recovery_code", 128)?);
            let pass = new_pass(&v, "new_password")?;
            let hash = app.guards.password(pass, None).await?;
            app.db
                .call(move |tx| {
                    let a = tx
                        .query_row(
                            "SELECT id,username FROM users WHERE username=?",
                            [name],
                            |r| Ok(human(r.get(0)?, r.get(1)?)),
                        )
                        .optional()?
                        .ok_or_else(Error::auth)?;
                    if tx.execute(
                        "DELETE FROM recovery_codes WHERE user_id=? AND digest=?",
                        params![a.user_id, d],
                    )? != 1
                    {
                        return Err(Error::auth());
                    }
                    invalidate(tx, a.user_id, &hash)?;
                    tx.execute(
                        "UPDATE users SET totp=NULL,pending_totp=NULL,last_totp=NULL WHERE id=?",
                        [a.user_id],
                    )?;
                    audit(tx, &a, None, "recover_account", a.user_id)?;
                    Ok((
                        json!({"recovery_code":recovery(tx,a.user_id)?}),
                        Some(String::new()),
                    ))
                })
                .await
        }
        _ => {
            let c = cred.ok_or_else(Error::auth)?;
            let c2 = c.clone();
            let hash = app
                .db
                .call(move |tx| {
                    let a = c2.resolve(tx, true)?;
                    Ok(tx.query_row(
                        "SELECT password_hash FROM users WHERE id=?",
                        [a.user_id],
                        |r| r.get::<_, String>(0),
                    )?)
                })
                .await?;
            let proof = app
                .guards
                .password(string(&v, "password", 1024)?.into(), Some(hash))
                .await?;
            let new = if op == "change_password" {
                Some(
                    app.guards
                        .password(new_pass(&v, "new_password")?, None)
                        .await?,
                )
            } else {
                None
            };
            let op = op.to_owned();
            let config = app.config.clone();
            app.db
                .call(move |tx| {
                    let a = c.resolve(tx, true)?;
                    confirm(tx, a.user_id, &proof, &v)?;
                    if let Some(hash) = new {
                        invalidate(tx, a.user_id, &hash)?;
                        audit(tx, &a, None, "change_password", a.user_id)?;
                        return Ok((
                            json!({"recovery_code":recovery(tx,a.user_id)?}),
                            Some(String::new()),
                        ));
                    }
                    Ok((manage(tx, &a, &op, &v, &config.trusted_webhooks)?, None))
                })
                .await
        }
    }
}

fn invalidate(tx: &Transaction, u: i64, hash: &str) -> Result<()> {
    tx.execute(
        "UPDATE users SET password_hash=?,pending_totp=NULL WHERE id=?",
        params![hash, u],
    )?;
    tx.execute("DELETE FROM sessions WHERE user_id=?", [u])?;
    tx.execute("DELETE FROM recovery_codes WHERE user_id=?", [u])?;
    tx.execute(
        "UPDATE tokens SET revoked_at=?,digest=NULL WHERE user_id=? AND revoked_at IS NULL",
        [now(), u],
    )?;
    tx.execute("DELETE FROM invites WHERE created_by=?", [u])?;
    tx.execute("DELETE FROM registration_invites WHERE created_by=?", [u])?;
    Ok(())
}
fn profile(tx: &Transaction, a: &Actor, op: &str, v: &Value, c: &Credential) -> Result<Reply> {
    let u = a.user_id;
    let out = match op {
        "logout" => {
            tx.execute("DELETE FROM sessions WHERE digest=?", [digest(&c.secret)])?;
            return Ok((json!({"ok":true}), Some(String::new())));
        }
        "list_avatars" => crate::avatar::directory(tx, u)?,
        "list_profile_colors" => crate::avatar::colors(tx, u)?,
        "get_github_integration" => crate::github::get_config(tx, a, v)?,
        "update_profile" => {
            if let Some(nav) = v.get("navigation") {
                // Ordered tab names, prefixed with a minus when hidden.
                let entries = nav
                    .as_array()
                    .filter(|a| a.len() <= 64)
                    .ok_or_else(|| Error::bad("Invalid navigation"))?;
                let mut seen = std::collections::HashSet::new();
                for entry in entries {
                    let key = entry.as_str().unwrap_or_default();
                    let key = key.strip_prefix('-').unwrap_or(key);
                    if key.is_empty()
                        || key.len() > 40
                        || !key.bytes().all(|b| b.is_ascii_lowercase())
                        || !seen.insert(key)
                    {
                        return Err(Error::bad("Invalid navigation tab"));
                    }
                }
                tx.execute(
                    "UPDATE users SET navigation=? WHERE id=?",
                    params![nav.to_string(), u],
                )?;
            }
            if let Some(photo) = v.get("photo") {
                crate::avatar::update(tx, u, photo)?;
            }
            if let Some(color) = v.get("profile_color") {
                let raw = color
                    .as_str()
                    .ok_or_else(|| Error::bad("Invalid profile_color"))?
                    .trim();
                let normalized = if raw.is_empty() {
                    String::new()
                } else if raw.len() == 7
                    && raw.starts_with('#')
                    && raw.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
                {
                    raw.to_ascii_lowercase()
                } else {
                    return Err(Error::bad("Expected empty string or #rrggbb hex color"));
                };
                tx.execute(
                    "UPDATE users SET profile_color=? WHERE id=?",
                    params![normalized, u],
                )?;
            }
            for (field, max) in [
                ("display_name", 80),
                ("theme", 60),
                ("locale", 2),
                ("density", 20),
                ("snow", 4),
                ("avatar", 128),
            ] {
                if let Some(x) = v.get(field) {
                    let s = x
                        .as_str()
                        .filter(|s| {
                            s.len() <= max
                                && (!s.trim().is_empty() || field == "avatar")
                                && !s.chars().any(char::is_control)
                        })
                        .ok_or_else(|| Error::bad("Invalid profile field"))?;
                    if (field == "locale" && !matches!(s, "en" | "ru" | "ja"))
                        || (field == "snow" && !matches!(s, "auto" | "on" | "off"))
                        || (field == "density" && !matches!(s, "compact" | "comfortable"))
                    {
                        return Err(Error::bad("Invalid preference"));
                    }
                    tx.execute(
                        &format!("UPDATE users SET {field}=? WHERE id=?"),
                        params![s, u],
                    )?;
                }
            }
            audit(tx, a, None, "update_profile", u)?;
            me(tx, a, &c.secret)?
        }
        "join_workspace" => json!({"workspace_id":join(tx,string(v,"invite",128)?,a)?}),
        "list_sessions" => {
            let mut s=tx.prepare("SELECT id,digest=?,created_at,expires_at FROM sessions WHERE user_id=? AND expires_at>? ORDER BY id DESC LIMIT 100")?;
            let items=s.query_map(params![digest(&c.secret),u,now()],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"current":r.get::<_,bool>(1)?,"created_at":r.get::<_,i64>(2)?,"expires_at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"items":items})
        }
        "list_tokens" => {
            let mut s=tx.prepare("SELECT id,label,mode,created_at,last_used FROM tokens WHERE user_id=? AND revoked_at IS NULL ORDER BY id DESC LIMIT 100")?;
            let items=s.query_map([u],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"label":r.get::<_,String>(1)?,"mode":r.get::<_,String>(2)?,"created_at":r.get::<_,i64>(3)?,"last_used":r.get::<_,Option<i64>>(4)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"items":items})
        }
        "list_users" => {
            instance_admin(tx, u)?;
            let cursor = v.get("cursor").and_then(Value::as_i64).unwrap_or_default();
            let mut users=tx.prepare("SELECT id,username,display_name,created_at FROM users WHERE id>? ORDER BY id LIMIT 51")?;
            let mut items=users.query_map([cursor],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"username":r.get::<_,String>(1)?,"display_name":r.get::<_,String>(2)?,"created_at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            let next = if items.len() > 50 {
                items.pop();
                items[49]["id"].clone()
            } else {
                Value::Null
            };
            let mut codes=tx.prepare("SELECT id,expires_at FROM registration_invites WHERE expires_at>? ORDER BY id DESC LIMIT 100")?;
            let invites = codes
                .query_map([now()], |r| {
                    Ok(json!({"id":r.get::<_,i64>(0)?,"expires_at":r.get::<_,i64>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"items":items,"next_cursor":next,"invites":invites,"registration_open":registration_open(tx)?})
        }
        "list_invites" => {
            let w = id(v, "workspace_id")?;
            access::admin(tx, a, w)?;
            let mut s=tx.prepare("SELECT id,role,expires_at FROM invites WHERE workspace_id=? AND expires_at>? ORDER BY id DESC LIMIT 100")?;
            let items=s.query_map([w,now()],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"role":r.get::<_,String>(1)?,"expires_at":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            json!({"items":items})
        }
        _ => return Err(Error::bad("Unknown profile operation")),
    };
    Ok((out, None))
}
fn manage(
    tx: &Transaction,
    a: &Actor,
    op: &str,
    v: &Value,
    trusted_webhooks: &[String],
) -> Result<Value> {
    let u = a.user_id;
    let mut target = u;
    let mut workspace = None;
    let response = match op {
        "set_registration" => {
            instance_admin(tx, u)?;
            let open = v["registration_open"]
                .as_bool()
                .ok_or_else(|| Error::bad("Expected registration_open"))?;
            tx.execute("UPDATE instance SET registration_open=?", [open])?;
            json!({"registration_open":open})
        }
        "create_registration_invite" => {
            instance_admin(tx, u)?;
            let invite = format!("reg_{}", secret());
            let until = now() + 48 * 3600;
            tx.execute(
                "DELETE FROM registration_invites WHERE expires_at<=?",
                [now()],
            )?;
            tx.execute(
                "INSERT INTO registration_invites(created_by,digest,expires_at) VALUES(?,?,?)",
                params![u, digest(&invite), until],
            )?;
            target = tx.last_insert_rowid();
            json!({"invite":invite,"id":target,"expires_at":until})
        }
        "revoke_registration_invite" => {
            instance_admin(tx, u)?;
            target = id(v, "invite_id")?;
            if tx.execute("DELETE FROM registration_invites WHERE id=?", [target])? != 1 {
                return Err(Error::forbidden());
            }
            json!({"ok":true})
        }
        "create_invite" | "revoke_invite" => {
            let w = id(v, "workspace_id")?;
            workspace = Some(w);
            let actor_role = access::admin(tx, a, w)?;
            if op == "create_invite" {
                let role = v["role"].as_str().unwrap_or("member");
                if !matches!(role, "member" | "viewer")
                    && !(role == "admin" && actor_role == "owner")
                {
                    return Err(Error::forbidden());
                }
                let invite = secret();
                let until = now() + 48 * 3600;
                tx.execute("INSERT INTO invites(workspace_id,created_by,role,digest,expires_at) VALUES(?,?,?,?,?)",params![w,u,role,digest(&invite),until])?;
                target = tx.last_insert_rowid();
                json!({"invite":invite,"id":target,"expires_at":until})
            } else {
                target = id(v, "invite_id")?;
                if tx.execute(
                    "DELETE FROM invites WHERE workspace_id=? AND id=?",
                    [w, target],
                )? != 1
                {
                    return Err(Error::forbidden());
                }
                json!({"ok":true})
            }
        }
        "create_token" => {
            let label = string(v, "label", 64)?.trim();
            let mode = string(v, "mode", 5)?;
            if !matches!(mode, "read" | "write") || label.chars().any(char::is_control) {
                return Err(Error::bad("Invalid label or mode"));
            }
            let token = format!("tt_{}", secret());
            tx.execute(
                "INSERT INTO tokens(user_id,digest,label,mode,created_at) VALUES(?,?,?,?,?)",
                params![u, digest(&token), label, mode, now()],
            )?;
            target = tx.last_insert_rowid();
            json!({"id":target,"token":token})
        }
        "revoke_token" => {
            target = id(v, "token_id")?;
            if tx.execute("UPDATE tokens SET digest=NULL,revoked_at=? WHERE user_id=? AND id=? AND revoked_at IS NULL",[now(),u,target])?!=1{return Err(Error::forbidden());}
            json!({"ok":true,"has_tokens":has_tokens(tx, u)?})
        }
        "revoke_session" => {
            target = id(v, "session_id")?;
            if tx.execute("DELETE FROM sessions WHERE user_id=? AND id=?", [u, target])? != 1 {
                return Err(Error::forbidden());
            }
            json!({"ok":true})
        }
        "begin_totp" => {
            let bytes = random::<20>();
            if tx.execute(
                "UPDATE users SET pending_totp=?,pending_until=? WHERE id=? AND totp IS NULL",
                params![bytes.as_slice(), now() + 600, u],
            )? != 1
            {
                return Err(Error::bad("TOTP already enabled"));
            }
            let key = BASE32_NOPAD.encode(&bytes);
            json!({"secret":key,"uri":format!("otpauth://totp/10Tickets:{}?secret={key}&issuer=10Tickets",a.username)})
        }
        "enable_totp" => {
            let bytes=tx.query_row("SELECT pending_totp FROM users WHERE id=? AND pending_until>? AND pending_totp IS NOT NULL AND totp IS NULL",[u,now()],|r|r.get::<_,Vec<u8>>(0)).optional()?.ok_or_else(Error::auth)?;
            let step = verify_otp(&bytes, None, v)?;
            tx.execute(
                "UPDATE users SET totp=pending_totp,pending_totp=NULL,last_totp=? WHERE id=?",
                [step, u],
            )?;
            tx.execute("DELETE FROM recovery_codes WHERE user_id=?", [u])?;
            let codes = (0..8)
                .map(|_| recovery(tx, u))
                .collect::<Result<Vec<_>>>()?;
            json!({"recovery_codes":codes})
        }
        "disable_totp" => {
            tx.execute(
                "UPDATE users SET totp=NULL,pending_totp=NULL,last_totp=NULL WHERE id=?",
                [u],
            )?;
            tx.execute("DELETE FROM recovery_codes WHERE user_id=?", [u])?;
            json!({"recovery_code":recovery(tx,u)?})
        }
        "create_webhook" | "update_webhook" | "disable_webhook" | "test_webhook"
        | "replay_webhook" => {
            return crate::collab::manage_hook(tx, a, op, v, trusted_webhooks);
        }
        "configure_github_integration" => {
            return crate::github::configure(tx, a, v);
        }
        "transfer_project" => return access::transfer(tx, a, v),
        "set_role" | "remove_member" | "set_project_access" => return access::manage(tx, a, op, v),
        _ => return Err(Error::forbidden()),
    };
    audit(tx, a, workspace, op, target)?;
    Ok(response)
}
