//! Ephemeral, explicit browser heartbeats. No token, claim, or background
//! event stream counts as a person looking at a project. Store only IDs, never
//! cookie values, and resolve visible names from current grants on every read.
use crate::{
    auth::Credential,
    base::{App, Error, Result, check_project, now},
};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::{HeaderMap, header},
    routing::post,
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_SESSIONS: usize = 128;
const TTL: Duration = Duration::from_secs(45);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    project_id: i64,
    ticket_id: Option<i64>,
}

struct Visit {
    session: i64,
    view: View,
    at: Instant,
}

#[derive(Default)]
struct Presence(VecDeque<Visit>);

impl Presence {
    fn touch(&mut self, session: i64, view: View, at: Instant) -> Vec<(i64, Option<i64>)> {
        let project = view.project_id;
        self.0
            .retain(|v| v.session != session && at.duration_since(v.at) < TTL);
        if self.0.len() >= MAX_SESSIONS {
            self.0.pop_front();
        }
        self.0.push_back(Visit { session, view, at });
        self.0
            .iter()
            .filter(|v| v.view.project_id == project)
            .map(|v| (v.session, v.view.ticket_id))
            .collect()
    }
}

pub(super) fn router() -> Router<App> {
    Router::new()
        .route("/api/v1/presence", post(heartbeat))
        .layer(DefaultBodyLimit::max(1024))
        .layer(Extension(Arc::new(Mutex::new(Presence::default()))))
}

async fn heartbeat(
    State(app): State<App>,
    Extension(presence): Extension<Arc<Mutex<Presence>>>,
    headers: HeaderMap,
    body: std::result::Result<Json<View>, JsonRejection>,
) -> Result<Json<Value>> {
    if headers.contains_key(header::AUTHORIZATION) {
        return Err(Error::forbidden());
    }
    let cred = Credential::extract(&headers)?;
    let Json(view) = body.map_err(|_| Error::bad("Expected project_id and optional ticket_id"))?;
    app.db
        .call(move |tx| {
            // CSRF is mandatory for heartbeats; project viewers are welcome too.
            let actor = cred.resolve(tx, true)?;
            let project = view.project_id;
            check_project(tx, &actor, project, false)?;
            let ticket = view.ticket_id;
            if let Some(id) = ticket {
                tx.query_row(
                    "SELECT 1 FROM tickets WHERE project_id=? AND id=?",
                    [project, id],
                    |_| Ok(()),
                )?;
            }
            let session = cred.session_id(tx)?;
            let visits = presence.lock().map_err(|_| Error::internal())?.touch(
                session,
                view,
                Instant::now(),
            );
            // Recheck both session and project visibility, even inside the TTL.
            // Only reveal whether the ticket matches, not other ticket IDs.
            let mut stmt = tx.prepare_cached(
                "SELECT u.id,u.username,u.display_name,u.profile_color,
                    max(CASE WHEN json_extract(j.value,'$[1]')=?3 THEN 1 ELSE 0 END)
             FROM json_each(?1) j JOIN sessions s ON s.id=json_extract(j.value,'$[0]')
             JOIN project_visibility v ON v.user_id=s.user_id AND v.project_id=?2
             JOIN users u ON u.id=s.user_id
             WHERE s.expires_at>?4 GROUP BY u.id ORDER BY u.username",
            )?;
            let items = stmt
                .query_map(
                    params![serde_json::to_string(&visits)?, project, ticket, now()],
                    |r| {
                        Ok(
                            json!({"user_id":r.get::<_,i64>(0)?, "username":r.get::<_,String>(1)?,
                "display_name":r.get::<_,String>(2)?, "profile_color":r.get::<_,String>(3)?, "viewing_ticket":r.get::<_,bool>(4)?}),
                        )
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Json(json!({"items":items, "expires_in":TTL.as_secs()})))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_is_per_session_bounded_and_expires() {
        let mut state = Presence::default();
        let view = |project_id| View {
            project_id,
            ticket_id: None,
        };
        let at = Instant::now();
        for i in 0..=MAX_SESSIONS {
            let _ = state.touch(i as i64, view(1), at);
        }
        assert_eq!(state.0.len(), MAX_SESSIONS);
        assert_eq!(state.0[0].session, 1);
        assert_eq!(state.touch(1, view(2), at), vec![(1, None)]);
        assert_eq!(state.touch(2, view(1), at).len(), MAX_SESSIONS - 1);
        assert_eq!(state.touch(3, view(1), at + TTL), vec![(3, None)]);
        assert_eq!(state.0.len(), 1);
    }
}
