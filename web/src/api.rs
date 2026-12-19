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
        if message.is_empty() || self.lang.get_untracked() != "en" {
            friendly.into()
        } else {
            format!("{friendly} {message}")
        }
    }
    pub async fn call(self, op: &str, mut data: V) -> Result<V, String> {
        // Filter before pagination, including unread totals and bulk read state.
        if matches!(
            op,
            "search" | "list_notifications" | "mark_all_notifications_read" | "get_dashboard"
        ) {
            data["exclude_inbox"] = (!SHOW_INBOX).into();
            data["exclude_docs_and_discussions"] = (!SHOW_DOCS_AND_DISCUSSIONS).into();
        }
        if op == "list_tickets" && yes(&data, "mine") {
            data["exclude_done"] = true.into();
        }
        let project = num(&data, "project_id");
        let op = if project < 0 {
            let fields = data.as_object_mut().unwrap();
            fields.remove("project_id");
            fields.insert("workspace_id".into(), project.saturating_abs().into());
            match op {
                "get_dashboard" => "get_workspace_dashboard",
                "list_tickets" => "list_workspace_tickets",
                "get_project_context" => "get_workspace_states",
                "list_inbox" => "list_workspace_inbox",
                "list_documents" => "list_workspace_documents",
                "list_discussions" => "list_workspace_discussions",
                _ => {
                    return Err(self
                        .t("Choose a project first.", "Сначала выберите проект.")
                        .into());
                }
            }
        } else {
            op
        };
        let csrf = self.me.with_untracked(|m| txt(m, "csrf"));
        let req = Request::post(&format!("/api/v1/{op}")).header("X-CSRF-Token", &csrf);
        let net = |_| self.explain("network", "");
        let res = req.json(&data).map_err(net)?.send().await.map_err(net)?;
        let v: V = res.json().await.map_err(net)?;
        if res.ok() {
            claims::observe(self, op, &v);
            // Settings and Connect Agent both issue normal personal tokens.
            if matches!(op, "create_token" | "revoke_token")
                && self.me.with_untracked(|m| m["csrf"] == csrf)
            {
                let active = op == "create_token" || yes(&v, "has_tokens");
                self.me.update(|m| m["user"]["has_tokens"] = active.into());
            }
            // Cursor-only changes happen on every project event. Neither
            // these nor unused previews should remount a page or its forms.
            let mut v = v;
            if let Some(fields) = v.as_object_mut() {
                if op == "get_ticket" {
                    fields.remove("comments");
                }
                if op == "get_project_context" {
                    fields.remove("cursor");
                    if !SHOW_DOCS_AND_DISCUSSIONS {
                        fields.remove("documents");
                    }
                }
            }
            return Ok(v);
        }
        let e = &v["error"];
        if op != "me"
            && self.uid() > 0
            && (e["code"] == "csrf" || (res.status() == 401 && data.get("password").is_none()))
        {
            // A revoked session or an account switch in another tab requires fresh credentials.
            self.recheck_session();
        }
        Err(self.explain(&txt(e, "code"), &txt(e, "message")))
    }
    fn recheck_session(self) {
        spawn_local(async move {
            if let Ok(me) = self.call("me", json!({})).await
                && self.me.with_untracked(|m| m["csrf"] != me["csrf"])
            {
                let _ = window().location().reload();
            }
        });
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
                    if op == "update_profile" {
                        self.profile(v.clone());
                        self.reload_avatars();
                    }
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
    load_query(c, op, move || q.clone()).view(c, render)
}

#[derive(Clone, Copy)]
pub struct Query {
    response: RwSignal<Option<Result<V, String>>>,
    reactions: Option<thread::Reactions>,
}

// Keep a successful response on screen while a newer query is in flight.
// Each request has a generation, so an older result can't overwrite a filter.
pub fn load_query(
    c: Ctx,
    op: &'static str,
    query: impl Fn() -> V + Send + Sync + 'static,
) -> Query {
    let response = RwSignal::new(None::<Result<V, String>>);
    let reactions = (op == "list_comments").then(thread::Reactions::default);
    let seq = RwSignal::new(0u64);
    // The event stream is project-scoped. Keep open workspace lists fresh
    // without emitting proposals into an arbitrary project's activity.
    let poll = RwSignal::new(());
    if op == "list_ideas"
        && let Ok(handle) = set_interval_with_handle(
            move || {
                if !document().hidden() {
                    poll.set(());
                }
            },
            Duration::from_secs(20),
        )
    {
        on_cleanup(move || handle.clear());
    }
    Effect::new(move || {
        poll.track();
        c.changed.track();
        let n = seq.get_untracked().wrapping_add(1);
        seq.set(n);
        let args = query();
        spawn_local(async move {
            let mut result = c.call(op, args).await;
            if seq.try_get_untracked() == Some(n) {
                if let (Some(votes), Ok(page)) = (reactions, &mut result) {
                    votes.update(page);
                }
                if result
                    .as_ref()
                    .is_err_and(|e| *e == c.explain("network", ""))
                    && response.with_untracked(|r| matches!(r, Some(Ok(_))))
                {
                    return;
                }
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
    Query {
        response,
        reactions,
    }
}

impl Query {
    pub fn with_data<T>(self, read: impl FnOnce(&V) -> T) -> Option<T> {
        self.response
            .with(|value| value.as_ref()?.as_ref().ok().map(read))
    }

    pub fn view(self, c: Ctx, render: impl Fn(V) -> AnyView + Send + 'static) -> AnyView {
        let Self {
            response,
            reactions,
        } = self;
        (move || match response.get() {
            None => view! {
                <div class="loading"><LoadingSpinner label=c.t("Loading","Загрузка")/></div>
            }.into_any(),
            Some(Err(e)) => view! {
                <div class="retry"><p>{e}</p>{action(c.t("Try again","Повторить"),move ||c.refresh())}</div>
            }.into_any(),
            Some(Ok(v)) => {
                if let Some(votes) = reactions {
                    provide_context(votes);
                }
                render(v)
            }
        }).into_any()
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=tenSubscribe)]
    fn subscribe(callback: &js_sys::Function) -> js_sys::Function;
}

// One subscription per login, with timers and handlers disposed on logout.
pub fn connect(c: Ctx) {
    let scheduled = RwSignal::new(false);
    let refresh_page = RwSignal::new(false);
    let session = c.session.get_untracked();
    let callback = Closure::<dyn Fn(String, String)>::new(move |kind: String, text: String| {
        match kind.as_str() {
            "open" => {
                c.online.set(true);
                if c.ready.get_untracked() {
                    alerts::reload(c, false);
                    c.updates();
                }
                return;
            }
            "offline" => {
                c.online.set(false);
                return;
            }
            "reset" => {
                c.recheck_session();
                return;
            }
            _ => (),
        }
        let Ok(item) = serde_json::from_str::<V>(&text) else {
            return;
        };
        if !visible_section(&txt(&item, "entity"))
            || (!SHOW_INBOX && item["payload"]["inbox_id"].is_number())
            || (!SHOW_DOCS_AND_DISCUSSIONS
                && (item["payload"]["document_id"].is_number()
                    || item["payload"]["discussion_id"].is_number()))
        {
            return;
        }
        let pid = num(&item, "project_id");
        if pid == 0 || pid == c.pid() || c.pid() < 0 {
            refresh_page.set(true);
        }
        if !scheduled.get_untracked() {
            scheduled.set(true);
            set_timeout(
                move || {
                    if c.session.get_untracked() == session && scheduled.try_set(false).is_none() {
                        alerts::reload(c, false);
                        if refresh_page.get_untracked() {
                            refresh_page.set(false);
                            c.updates();
                        }
                    }
                },
                Duration::from_millis(240),
            );
        }
    });
    let stop = subscribe(callback.as_ref().unchecked_ref());
    let handles = send_wrapper::SendWrapper::new((stop, callback));
    on_cleanup(move || {
        let _ = handles.0.call0(&JsValue::NULL);
    });
}
