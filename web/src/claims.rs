//! A lease belongs to this signed-in tab, not every browser or agent with
//! the same username. Only cache the opaque credential until its expiry.
use super::*;
use std::collections::HashMap;

pub type Claims = HashMap<String, (String, i64)>;
const KEY: &str = "10tickets.tab.claims";

fn now() -> i64 {
    (js_sys::Date::now() / 1000.) as i64
}

// Lease expiration itself does not emit an event. Watch the earliest deadline
// across restored and newly acquired leases, including when a renewal replaces it.
pub fn watch_expiry(c: Ctx) {
    Effect::new(move || {
        let Some(deadline) = c.claims.with(|m| m.values().map(|(_, end)| *end).min()) else {
            return;
        };
        let wait = std::time::Duration::from_secs((deadline - now()).clamp(0, 86400) as u64 + 1);
        if let Ok(timer) = set_timeout_with_handle(
            move || {
                save(c);
                c.updates();
            },
            wait,
        ) {
            on_cleanup(move || timer.clear());
        }
    });
}

pub fn restore(c: Ctx) {
    let session = c.me.with_untracked(|m| txt(m, "session_key"));
    let saved = window()
        .session_storage()
        .ok()
        .flatten()
        .and_then(|store| store.get_item(KEY).ok().flatten())
        .and_then(|s| serde_json::from_str::<(String, Claims)>(&s).ok())
        .filter(|(key, _)| !session.is_empty() && *key == session)
        .map(|(_, claims)| claims)
        .unwrap_or_default();
    c.claims.set(saved);
    save(c);
}
fn save(c: Ctx) {
    let now = now();
    c.claims
        .update(|claims| claims.retain(|_, (_, end)| *end > now));
    let session = c.me.with_untracked(|m| txt(m, "session_key"));
    let ok = window()
        .session_storage()
        .ok()
        .flatten()
        .is_some_and(|store| {
            c.claims.with_untracked(|claims| {
                if claims.is_empty() {
                    store.remove_item(KEY).is_ok()
                } else {
                    store
                        .set_item(KEY, &json!([session, claims]).to_string())
                        .is_ok()
                }
            })
        });
    if !ok && !c.claims.with_untracked(Claims::is_empty) {
        c.error.set(
            c.t(
                "Browser storage unavailable. This claim will be lost on refresh.",
                "Хранилище недоступно. При перезагрузке бронь будет потеряна.",
            )
            .into(),
        );
    }
}

pub fn lease(c: Ctx, kind: &str, id: i64) -> Option<String> {
    c.claims.with_untracked(|claims| {
        claims
            .get(&format!("{kind}/{id}"))
            .filter(|(_, end)| *end > now())
            .map(|(token, _)| token.clone())
    })
}

pub fn owns(c: Ctx, kind: &str, item: &V) -> bool {
    let claim = &item["claim"];
    num(&claim["actor"], "user_id") == c.uid()
        && claim["actor"]["token_id"].is_null()
        && !yes(claim, "stale")
        && lease(c, kind, num(item, "id")).is_some()
}

// Process the response even if the user navigated while the request ran.
pub fn observe(c: Ctx, op: &str, v: &V) {
    match op {
        "logout" => {
            c.claims.set(Default::default());
            save(c);
        }
        "claim_ticket" | "renew_claim" | "claim_inbox_item" => {
            let kind = if op == "claim_inbox_item" {
                "inbox"
            } else {
                "ticket"
            };
            let id = num(v, &format!("{kind}_id"));
            let end = num(v, "expires_at");
            c.claims.update(|m| {
                m.insert(format!("{kind}/{id}"), (txt(v, "claim_id"), end));
            });
            save(c);
        }
        "release_ticket" => forget(c, "ticket", num(v, "ticket_id")),
        "release_inbox_item" | "archive_inbox_item" | "process_inbox_item" => {
            forget(c, "inbox", num(v, "id"))
        }
        "complete_ticket" | "submit_work" | "archive_ticket" | "transition_ticket"
        | "update_ticket"
            if v["claim"].is_null() =>
        {
            forget(c, "ticket", num(v, "id"))
        }
        _ => (),
    }
}
pub fn forget(c: Ctx, kind: &str, id: i64) {
    let key = format!("{kind}/{id}");
    if c.claims.with_untracked(|m| m.contains_key(&key)) {
        c.claims.update(|m| {
            m.remove(&key);
        });
        save(c);
    }
}
