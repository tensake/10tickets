use super::*;
use gloo_net::http::Request;
use std::time::Duration;

impl Ctx {
    pub fn explain(self, code: &str, message: &str) -> String {
        let friendly = match code {
            "stale_revision" | "revision_conflict" => self.t(
                "Someone edited this item. Copy your changes before reloading.",
                "Запись изменилась. Перед обновлением скопируйте свои правки.",
            ),
            "claim_conflict" | "claim_expired" => self.t(
                "This claim has expired or another session holds it. Check the latest activity.",
                "Задача занята другим сеансом или срок брони истёк. Проверьте историю.",
            ),
            "invalid_transition" => self.t(
                "This change isn’t allowed by the workflow.",
                "Переход не разрешён процессом проекта.",
            ),
            "forbidden" | "permission_denied" => self.t(
                "You don’t have permission for that action.",
                "У вас нет прав для этого действия.",
            ),
            "invalid_credentials" => self.t(
                "Check your username, password and one-time code.",
                "Проверьте имя, пароль и одноразовый код.",
            ),
            "unauthorized" | "unauthenticated" => self.t(
                "Sign in again or check your credentials.",
                "Войдите снова или проверьте данные для входа.",
            ),
            "not_found" => self.t(
                "Not found, or you no longer have access.",
                "Не найдено или больше нет доступа.",
            ),
            "rate_limited" => self.t(
                "Too many requests. Please try again shortly.",
                "Слишком много запросов. Попробуйте чуть позже.",
            ),
            "network" => self.t(
                "Cannot reach the server. Check the connection and try again.",
                "Нет связи с сервером. Проверьте подключение и повторите попытку.",
            ),
            "validation" | "invalid_request" => {
                self.t("Check the form fields.", "Проверьте поля формы.")
            }
            _ => self.t(
                "The request could not be completed.",
                "Не удалось выполнить запрос.",
            ),
        };
        if message.is_empty() || self.ru.get_untracked() {
            friendly.into()
        } else {
            format!("{friendly} {message}")
        }
    }
    pub async fn call(self, op: &str, data: V) -> Result<V, String> {
        let csrf = self.me.with_untracked(|m| txt(m, "csrf"));
        let req = Request::post(&format!("/api/v1/{op}")).header("X-CSRF-Token", &csrf);
        let net = |_| self.explain("network", "");
        let res = req.json(&data).map_err(net)?.send().await.map_err(net)?;
        let v: V = res.json().await.map_err(net)?;
        if res.ok() {
            return Ok(v);
        }
        let e = &v["error"];
        Err(self.explain(&txt(e, "code"), &txt(e, "message")))
    }
    pub fn submit(self, op: &'static str, data: V, done: impl FnOnce(V) + 'static) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        self.error.set(String::new());
        let route = self.route.get_untracked();
        spawn_local(async move {
            let r = self.call(op, data).await;
            self.busy.set(false);
            match r {
                Ok(v) => {
                    if route == self.route.get_untracked() {
                        self.dirty.set(false);
                        self.behind.set(false);
                        done(v);
                    } else {
                        self.updates();
                    }
                }
                Err(e) => self.error.set(e),
            }
        });
    }
    pub fn change(self, op: &'static str, v: V) {
        self.submit(op, v, move |_| self.refresh())
    }
}

// Remount only this request on refresh; stale results cannot render into a new route.
pub fn load(
    c: Ctx,
    op: &'static str,
    q: V,
    render: impl Fn(V) -> AnyView + Send + 'static,
) -> AnyView {
    let response = RwSignal::new(None::<Result<V, String>>);
    let seq = RwSignal::new(0u64);
    Effect::new(move || {
        c.changed.track();
        let n = seq.get_untracked().wrapping_add(1);
        seq.set(n);
        let args = q.clone();
        spawn_local(async move {
            let result = c.call(op, args).await;
            if seq.try_get_untracked() == Some(n) {
                // Unrelated SSE events (including a late event from a prior route)
                // must not collapse an open reply, inspector or detail panel.
                if response.with_untracked(|r| r.as_ref() == Some(&result)) {
                    return;
                }
                if c.dirty.get_untracked() && response.with_untracked(|r| r.is_some()) {
                    c.behind.set(true);
                } else {
                    response.set(Some(result));
                }
            }
        });
    });
    (move ||match response.get(){
        None=>view!{<div class="loading"><LoadingSpinner label=c.t("Loading","Загрузка")/></div>}.into_any(),
        Some(Err(e))=>view!{<div class="retry"><p>{e}</p>{action(c.t("Try again","Повторить"),move ||c.refresh())}</div>}.into_any(),
        Some(Ok(v))=>render(v),
    }).into_any()
}

// Closures are owned by the session. Native EventSource supplies Last-Event-ID on reconnect.
pub fn connect(c: Ctx) {
    let Ok(stream) = web_sys::EventSource::new("/api/v1/events") else {
        return;
    };
    let scheduled = RwSignal::new(false);
    let message =
        Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| {
            let Some(text) = ev.data().as_string() else {
                return;
            };
            let Ok(item) = serde_json::from_str::<V>(&text) else {
                return;
            };
            let pid = num(&item, "project_id");
            if pid != 0 && pid != c.pid() {
                return;
            }
            if !scheduled.get_untracked() {
                scheduled.set(true);
                set_timeout(
                    move || {
                        if scheduled.try_set(false).is_none() {
                            c.updates();
                        }
                    },
                    Duration::from_millis(240),
                );
            }
        });
    let opened = Closure::<dyn Fn()>::new(move || {
        c.online.set(true);
        c.updates();
    });
    let failed = Closure::<dyn Fn()>::new(move || c.online.set(false));
    stream.set_onmessage(Some(message.as_ref().unchecked_ref()));
    stream.set_onopen(Some(opened.as_ref().unchecked_ref()));
    stream.set_onerror(Some(failed.as_ref().unchecked_ref()));
    let handles = send_wrapper::SendWrapper::new((stream, message, opened, failed));
    on_cleanup(move || {
        handles.0.set_onmessage(None);
        handles.0.set_onopen(None);
        handles.0.set_onerror(None);
        handles.0.close();
    });
}
