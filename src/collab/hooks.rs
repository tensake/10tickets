//! Project-scoped, opt-in infrastructure. The only data sent is the event
//! envelope below: never ticket text, credentials, uploaded bytes or responses.
use super::*;
use rand::{RngCore, rngs::OsRng};
use std::{sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};

fn admin(tx: &Transaction<'_>, actor: &Actor, project: i64, write: bool) -> Result<()> {
    if actor.token_id.is_some()
        || !matches!(
            check_project(tx, actor, project, write)?.as_str(),
            "owner" | "admin"
        )
    {
        return Err(Error::forbidden());
    }
    Ok(())
}

// Called only after the account service has reauthenticated a human session.
pub(crate) fn manage_hook(
    tx: &Transaction<'_>,
    actor: &Actor,
    op: &str,
    args: &Value,
    allowed: &[String],
) -> Result<Value> {
    let project = id(args, "project_id")?;
    admin(tx, actor, project, true)?;
    let timestamp = now();
    if op == "create_webhook" {
        let url = string(args, "url", 1536, true)?;
        if sender::parse(url, allowed).is_none() {
            return Err(Error::bad(
                "Use public HTTPS or an exact operator-allowed local endpoint",
            ));
        }
        if tx.query_row(
            "SELECT count(*) FROM webhooks WHERE project_id=? AND disabled_at IS NULL",
            [project],
            |r| r.get::<_, i64>(0),
        )? >= 8
        {
            return Err(Error::bad("Maximum eight active webhooks per project"));
        }
        let mut bytes = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|_| Error::internal())?;
        let secret = hex::encode(bytes);
        tx.execute(
            "INSERT INTO webhooks(project_id,created_by,url,secret,created_at) VALUES(?,?,?,?,?)",
            params![project, actor.user_id, url, secret, timestamp],
        )?;
        let webhook = tx.last_insert_rowid();
        emit(tx, actor, project, "webhook", webhook, op, &json!({}))?;
        return Ok(json!({"id":webhook,"project_id":project,"secret":secret}));
    }
    let hook = id(args, "webhook_id")?;
    tx.query_row(
        "SELECT 1 FROM webhooks WHERE project_id=? AND id=? AND disabled_at IS NULL",
        [project, hook],
        |_| Ok(()),
    )?;
    let event = emit(tx, actor, project, "webhook", hook, op, &json!({}))?;
    let (source, replay) = match op {
        "disable_webhook" => {
            tx.execute(
                "UPDATE webhooks SET disabled_at=?,secret='' WHERE id=?",
                [timestamp, hook],
            )?;
            tx.execute("UPDATE webhook_deliveries SET state='cancelled',updated_at=?,error='disabled' WHERE webhook_id=? AND state IN ('queued','running')",[timestamp,hook])?;
            return Ok(json!({"id":hook,"disabled":true}));
        }
        "test_webhook" => (event, None),
        "replay_webhook" => {
            let original = id(args, "delivery_id")?;
            let source=tx.query_row("SELECT event_id FROM webhook_deliveries WHERE id=? AND webhook_id=? AND state IN ('failed','succeeded')",
                [original,hook],|r|r.get(0))?;
            (source, Some(original))
        }
        _ => return Err(Error::forbidden()),
    };
    tx.execute("INSERT INTO webhook_deliveries(webhook_id,event_id,replay_of,next_at,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?4,?4)",params![hook,source,replay,timestamp])?;
    Ok(json!({"delivery_id":tx.last_insert_rowid(),"event_id":source}))
}

impl Request<'_, '_> {
    pub(super) fn hooks(&self, deliveries: bool) -> Result<Value> {
        let project = id(self.args, "project_id")?;
        admin(self.tx, self.actor, project, false)?;
        let (cursor, limit) = self.page()?;
        if !deliveries {
            let mut stmt = self.tx.prepare_cached(
                "SELECT id,url,created_by,created_at,disabled_at FROM webhooks
                WHERE project_id=? AND id<? ORDER BY id DESC LIMIT ?",
            )?;
            let rows=stmt.query_map([project,cursor,limit+1],|r|Ok(json!({
                "id":r.get::<_,i64>(0)?,"url":r.get::<_,String>(1)?,"created_by":r.get::<_,i64>(2)?,
                "created_at":r.get::<_,i64>(3)?,"disabled_at":r.get::<_,Option<i64>>(4)?
            })))?.collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(page(rows, limit, "id"));
        }
        let hook = id(self.args, "webhook_id")?;
        self.tx.query_row(
            "SELECT 1 FROM webhooks WHERE project_id=? AND id=?",
            [project, hook],
            |_| Ok(()),
        )?;
        let mut stmt=self.tx.prepare_cached("SELECT id,event_id,state,attempts,next_at,http_status,error,created_at,updated_at,replay_of
            FROM webhook_deliveries WHERE webhook_id=? AND id<? ORDER BY id DESC LIMIT ?")?;
        let mut rows = stmt.query([hook, cursor, limit + 1])?;
        let mut history = self.tx.prepare_cached(
            "SELECT attempt,started_at,finished_at,http_status,error FROM webhook_attempts
            WHERE delivery_id=? ORDER BY attempt",
        )?;
        let mut items = vec![];
        while let Some(r) = rows.next()? {
            let delivery: i64 = r.get(0)?;
            let tries=history.query_map([delivery],|t|Ok(json!({
                "attempt":t.get::<_,i64>(0)?,"started_at":t.get::<_,i64>(1)?,"finished_at":t.get::<_,Option<i64>>(2)?,
                "http_status":t.get::<_,Option<u16>>(3)?,"error":t.get::<_,Option<String>>(4)?
            })))?.collect::<rusqlite::Result<Vec<_>>>()?;
            items.push(json!({"id":delivery,"event_id":r.get::<_,i64>(1)?,"state":r.get::<_,String>(2)?,
                "attempts":r.get::<_,i64>(3)?,"next_at":r.get::<_,i64>(4)?,"http_status":r.get::<_,Option<u16>>(5)?,
                "error":r.get::<_,Option<String>>(6)?,"created_at":r.get::<_,i64>(7)?,
                "updated_at":r.get::<_,i64>(8)?,"replay_of":r.get::<_,Option<i64>>(9)?,"history":tries}));
        }
        Ok(page(items, limit, "id"))
    }
}

pub(super) struct Job {
    id: i64,
    attempt: i64,
    pub(super) url: String,
    pub(super) secret: String,
    pub(super) payload: Value,
}

enum Queue {
    Send(Job),
    Continue,
    Wait(u64),
}

const MAX_ATTEMPTS: i64 = 4;

// Claim exactly one delivery in a short write transaction. A crash before
// recording the outcome leaves a timed lease; a retry may deliver a duplicate.
fn claim(tx: &Transaction<'_>) -> Result<Queue> {
    let stamp = now();
    let next = tx
        .query_row(
            "SELECT id,next_at,state,attempts FROM webhook_deliveries
        WHERE state IN ('queued','running') ORDER BY next_at,id LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((id, due, state, attempts)) = next else {
        return Ok(Queue::Wait(15));
    };
    if due > stamp {
        return Ok(Queue::Wait((due - stamp).min(15) as u64));
    }
    if state == "running" {
        tx.execute("UPDATE webhook_attempts SET finished_at=?,error='interrupted' WHERE delivery_id=? AND attempt=? AND finished_at IS NULL",[stamp,id,attempts])?;
        if attempts >= MAX_ATTEMPTS {
            tx.execute("UPDATE webhook_deliveries SET state='failed',updated_at=?,error='interrupted' WHERE id=?",[stamp,id])?;
            return Ok(Queue::Continue);
        }
    }
    let attempt = attempts + 1;
    let job=tx.query_row(
        "SELECT h.url,h.secret,e.id,e.project_id,e.entity,e.entity_id,e.action,e.created_at,e.user_id,e.username,e.badge
         FROM webhook_deliveries d JOIN webhooks h ON h.id=d.webhook_id
         JOIN events e ON e.id=d.event_id AND e.project_id=h.project_id
         JOIN project_visibility v ON v.user_id=h.created_by AND v.project_id=h.project_id
         WHERE d.id=? AND h.disabled_at IS NULL AND v.role IN ('owner','admin')",
        [id],|r|Ok(Job{id,attempt,url:r.get(0)?,secret:r.get(1)?,payload:json!({
            "schema_version":1,"event_id":r.get::<_,i64>(2)?,"delivery_id":id,"attempt":attempt,
            "project_id":r.get::<_,i64>(3)?,"entity":r.get::<_,String>(4)?,"entity_id":r.get::<_,i64>(5)?,
            "action":r.get::<_,String>(6)?,"timestamp":r.get::<_,i64>(7)?,"sent_at":stamp,
            "actor":{"user_id":r.get::<_,i64>(8)?,"username":r.get::<_,String>(9)?,"badge":r.get::<_,Option<String>>(10)?}
        })})).optional()?;
    let Some(job) = job else {
        tx.execute("UPDATE webhook_deliveries SET state='cancelled',updated_at=?,error='access_removed' WHERE id=?",[stamp,id])?;
        return Ok(Queue::Continue);
    };
    tx.execute("UPDATE webhook_deliveries SET state='running',attempts=?,next_at=?,updated_at=?,http_status=NULL,error=NULL WHERE id=?",
        [attempt,stamp+30,stamp,id])?;
    tx.execute(
        "INSERT INTO webhook_attempts(delivery_id,attempt,started_at) VALUES(?,?,?)",
        [id, attempt, stamp],
    )?;
    Ok(Queue::Send(job))
}

fn finish(
    tx: &Transaction<'_>,
    job: &Job,
    result: std::result::Result<u16, &'static str>,
) -> Result<()> {
    let stamp = now();
    let code = result.ok();
    let ok = matches!(code, Some(200..=299));
    let retry = matches!(
        result,
        Ok(408 | 425 | 429 | 500..=599) | Err("dns" | "timeout" | "network")
    ) && job.attempt < MAX_ATTEMPTS;
    let error = if ok {
        None
    } else {
        Some(result.err().unwrap_or("http"))
    };
    let state = if ok {
        "succeeded"
    } else if retry {
        "queued"
    } else {
        "failed"
    };
    let delay = if retry {
        match job.attempt {
            1 => 5,
            2 => 30,
            _ => 120,
        }
    } else {
        0
    };
    tx.execute("UPDATE webhook_attempts SET finished_at=?,http_status=?,error=? WHERE delivery_id=? AND attempt=?",
        params![stamp,code,error,job.id,job.attempt])?;
    tx.execute(
        "UPDATE webhook_deliveries SET updated_at=?1,state=?2,next_at=?3,http_status=?4,error=?5
        WHERE id=?6 AND attempts=?7 AND state='running'",
        params![
            stamp,
            state,
            stamp + delay,
            code,
            error,
            job.id,
            job.attempt
        ],
    )?;
    Ok(())
}

pub fn start_deliveries(app: &App) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let config = Arc::downgrade(&app.config);
    let db = app.db.clone();
    let mut changes = app.subscribe();
    runtime.spawn(async move {
        while let Some(cfg) = config.upgrade() {
            // One sender for the entire instance. Never block SQLite or retain
            // a user session while waiting for a remote response.
            let wait = match db.call(claim).await {
                Ok(Queue::Continue) => continue,
                Ok(Queue::Send(job)) => {
                    let result = timeout(
                        Duration::from_secs(10),
                        sender::post(&job, &cfg.trusted_webhooks),
                    )
                    .await
                    .unwrap_or(Err("timeout"));
                    if db.call(move |tx| finish(tx, &job, result)).await.is_ok() {
                        continue;
                    }
                    1
                }
                Ok(Queue::Wait(seconds)) => seconds,
                Err(_) => 1,
            };
            drop(cfg);
            tokio::select! {
                _=sleep(Duration::from_secs(wait))=>{},
                signal=changes.changed()=>if signal.is_err(){break},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::{actor, database};
    use super::*;
    use axum::{
        Router,
        body::Bytes,
        http::{HeaderMap, StatusCode, header},
        routing::post,
    };

    fn owner() -> Actor {
        Actor {
            token_id: None,
            badge: None,
            ..actor(1)
        }
    }

    #[tokio::test]
    async fn signed_delivery_and_redirect_blocked() {
        let (send, mut receive) = tokio::sync::mpsc::channel(4);
        let app = Router::new()
            .route(
                "/hook",
                post(move |headers: HeaderMap, bytes: Bytes| {
                    let send = send.clone();
                    async move {
                        send.send((headers, bytes)).await.unwrap();
                        (
                            StatusCode::TEMPORARY_REDIRECT,
                            [(header::LOCATION, "/forbidden")],
                        )
                    }
                }),
            )
            .route("/forbidden", post(|| async { StatusCode::OK }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        let allow = [url.clone()];
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let db = database();
        db.execute_batch(HOOKS_SCHEMA).unwrap();
        let job = {
            let tx = db.unchecked_transaction().unwrap();
            let args = json!({"project_id":1,"url":url});
            for who in [actor(1), actor(2), actor(3)] {
                assert!(manage_hook(&tx, &who, "create_webhook", &args, &allow).is_err());
            }
            let created = manage_hook(&tx, &owner(), "create_webhook", &args, &allow).unwrap();
            assert_eq!(created["secret"].as_str().unwrap().len(), 64);
            let listed = run(&tx, &owner(), "list_webhooks", &json!({"project_id":1}))
                .unwrap()
                .unwrap();
            assert!(listed["items"][0].get("secret").is_none());
            assert!(
                run(&tx, &actor(1), "list_webhooks", &json!({"project_id":1}))
                    .unwrap()
                    .is_err()
            );
            emit(&tx, &actor(1), 2, "ticket", 5, "create_ticket", &json!({})).unwrap();
            assert!(matches!(claim(&tx), Ok(Queue::Wait(_))));
            emit(
                &tx,
                &actor(1),
                1,
                "ticket",
                42,
                "complete_ticket",
                &json!({"private":"never sent"}),
            )
            .unwrap();
            let Queue::Send(job) = claim(&tx).unwrap() else {
                panic!("no job")
            };
            assert_eq!(created["secret"], job.secret);
            tx.commit().unwrap();
            job
        };
        assert_eq!(sender::post(&job, &[]).await, Err("blocked_address"));
        let response = sender::post(&job, &allow).await;
        assert_eq!(response, Ok(307));
        let (headers, body) = receive.recv().await.unwrap();
        assert_eq!(
            headers["x-10tickets-signature"],
            sender::signature(&job.secret, &body).unwrap()
        );
        assert!(
            headers.get(header::AUTHORIZATION).is_none() && headers.get(header::COOKIE).is_none()
        );
        let data: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(data["actor"]["badge"], "Codex");
        assert_eq!(data["action"], "complete_ticket");
        assert!(!data.to_string().contains("never sent"));
        assert!(!data.to_string().contains(&job.secret));
        let tx = db.unchecked_transaction().unwrap();
        finish(&tx, &job, response).unwrap();
        let args = json!({"project_id":1,"webhook_id":1});
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["history"][0]["http_status"], 307);
        assert_eq!(log["items"][0]["state"], "failed");
        assert!(matches!(claim(&tx), Ok(Queue::Wait(_))));
        server.abort();
    }

    #[test]
    fn rollback_bounded_retries_replay_disable_and_downgrade() {
        let db = database();
        db.execute_batch(HOOKS_SCHEMA).unwrap();
        let args = json!({"project_id":1,"webhook_id":1});
        let tx = db.unchecked_transaction().unwrap();
        manage_hook(
            &tx,
            &owner(),
            "create_webhook",
            &json!({"project_id":1,"url":"https://hooks.example.org/new"}),
            &[],
        )
        .unwrap();
        tx.commit().unwrap();
        let tx = db.unchecked_transaction().unwrap();
        emit(&tx, &actor(1), 1, "comment", 1, "created", &json!({})).unwrap();
        tx.rollback().unwrap();
        let tx = db.unchecked_transaction().unwrap();
        assert!(matches!(claim(&tx), Ok(Queue::Wait(_))));
        let initial = manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        for attempt in 1..=MAX_ATTEMPTS {
            let Queue::Send(job) = claim(&tx).unwrap() else {
                panic!("missing attempt")
            };
            assert_eq!(job.attempt, attempt);
            finish(&tx, &job, Ok(503)).unwrap();
            assert!(matches!(claim(&tx), Ok(Queue::Wait(_))));
            tx.execute("UPDATE webhook_deliveries SET next_at=0", [])
                .unwrap();
        }
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "failed");
        assert_eq!(
            log["items"][0]["history"].as_array().unwrap().len(),
            MAX_ATTEMPTS as usize
        );
        let replay = manage_hook(
            &tx,
            &owner(),
            "replay_webhook",
            &json!({"project_id":1,"webhook_id":1,"delivery_id":initial["delivery_id"]}),
            &[],
        )
        .unwrap();
        assert_ne!(replay["delivery_id"], initial["delivery_id"]);
        assert_eq!(replay["event_id"], initial["event_id"]);
        let Queue::Send(job) = claim(&tx).unwrap() else {
            panic!("replay not queued")
        };
        finish(&tx, &job, Ok(204)).unwrap();
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "succeeded");
        manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        tx.execute(
            "UPDATE members SET role='member' WHERE user_id=1 AND workspace_id=1",
            [],
        )
        .unwrap();
        assert!(matches!(claim(&tx), Ok(Queue::Continue)));
        tx.execute(
            "UPDATE members SET role='owner' WHERE user_id=1 AND workspace_id=1",
            [],
        )
        .unwrap();
        let log = run(&tx, &owner(), "list_deliveries", &args)
            .unwrap()
            .unwrap();
        assert_eq!(log["items"][0]["state"], "cancelled");
        manage_hook(&tx, &owner(), "test_webhook", &args, &[]).unwrap();
        manage_hook(&tx, &owner(), "disable_webhook", &args, &[]).unwrap();
        emit(&tx, &actor(1), 1, "ticket", 1, "update_ticket", &json!({})).unwrap();
        assert!(matches!(claim(&tx), Ok(Queue::Wait(_))));
    }
}
