#![cfg(target_arch = "wasm32")]

use aikyatchi::{
    Badge, Button, ButtonSize, ButtonType, ButtonVariant, Field, LoadingSpinner, Markdown,
    MarkdownOptions, ThemeId, ThemePreview, ThemeScope, ThemeSelector, Tone,
};
use leptos::{prelude::*, task::spawn_local};
use serde_json::{Value as V, json};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{FormData, HtmlFormElement};

mod account;
mod api;
mod board;
mod chooser;
mod common;
mod hooks;
mod library;
mod portable;
mod project;
mod records;
mod shell;
mod thread;
mod ticket;
use api::*;
use common::*;

#[wasm_bindgen(start)]
pub fn run() {
    leptos::mount::mount_to_body(App);
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Route {
    project: i64,
    page: String,
    id: i64,
    archive: bool,
}
impl Route {
    fn read() -> Self {
        let hash = window().location().hash().unwrap_or_default();
        let mut parts = hash
            .trim_start_matches('#')
            .trim_start_matches('/')
            .split('/');
        let project = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let page = parts.next().unwrap_or("home").to_string();
        let target = parts.next().unwrap_or_default();
        let id = target.parse().unwrap_or(0);
        Self {
            project,
            page,
            id,
            archive: target == "archived",
        }
    }
}

#[derive(Copy, Clone)]
struct Ctx {
    ru: RwSignal<bool>,
    theme: RwSignal<ThemeId>,
    compact: RwSignal<bool>,
    me: RwSignal<V>,
    ws: RwSignal<Vec<V>>,
    projects: RwSignal<Vec<V>>,
    route: RwSignal<Route>,
    work: RwSignal<i64>,
    changed: RwSignal<u32>,
    error: RwSignal<String>,
    secret: RwSignal<(String, String)>,
    busy: RwSignal<bool>,
    online: RwSignal<bool>,
    dirty: RwSignal<bool>,
    behind: RwSignal<bool>,
    collapsed: RwSignal<bool>,
    mobile: RwSignal<bool>,
    session: RwSignal<i64>,
    claims: RwSignal<std::collections::HashMap<String, String>>,
    filter: RwSignal<V>,
    selected: RwSignal<Vec<i64>>,
    board_scroll: RwSignal<(i32, i32)>,
    list_return: RwSignal<Option<(Route, i64, f64)>>,
}
impl Ctx {
    fn new() -> Self {
        Self {
            ru: RwSignal::new(false),
            theme: RwSignal::new(ThemeId::CatppuccinMocha),
            compact: RwSignal::new(false),
            me: RwSignal::new(V::Null),
            ws: RwSignal::new(vec![]),
            projects: RwSignal::new(vec![]),
            route: RwSignal::new(Route::read()),
            work: RwSignal::new(0),
            changed: RwSignal::new(0),
            error: RwSignal::new(String::new()),
            secret: RwSignal::new(Default::default()),
            busy: RwSignal::new(false),
            online: RwSignal::new(false),
            dirty: RwSignal::new(false),
            behind: RwSignal::new(false),
            collapsed: RwSignal::new(false),
            mobile: RwSignal::new(false),
            session: RwSignal::new(0),
            claims: RwSignal::new(Default::default()),
            filter: RwSignal::new(json!({})),
            selected: RwSignal::new(vec![]),
            board_scroll: RwSignal::new((0, 0)),
            list_return: RwSignal::new(None),
        }
    }
    fn t(self, en: &'static str, ru: &'static str) -> &'static str {
        if self.ru.get_untracked() { ru } else { en }
    }
    fn pid(self) -> i64 {
        self.route.with_untracked(|r| r.project)
    }
    fn uid(self) -> i64 {
        self.me.with_untracked(|m| num(&m["user"], "id"))
    }
    fn admin(self) -> bool {
        let project = self.pid();
        self.projects.with_untracked(|ps| {
            ps.iter().any(|p| {
                num(p, "id") == project && matches!(p["role"].as_str(), Some("owner" | "admin"))
            })
        })
    }
    fn href(self, p: &str) -> String {
        format!("#/{}/{p}", self.pid())
    }
    fn go(self, p: &str) {
        let _ = window().location().set_hash(&self.href(p));
    }
    fn refresh(self) {
        self.dirty.set(false);
        self.behind.set(false);
        self.changed.update(|n| *n = n.wrapping_add(1));
    }
    fn updates(self) {
        if self.dirty.get_untracked() || self.busy.get_untracked() {
            self.behind.set(true);
        } else {
            self.refresh();
        }
    }
    fn navigate(self) {
        let route = Route::read();
        if self.pid() != route.project
            || (route.page != "ticket"
                && !self
                    .list_return
                    .with_untracked(|r| r.as_ref().is_some_and(|(saved, _, _)| *saved == route)))
        {
            self.list_return.set(None);
        }
        if self.pid() != route.project {
            self.filter.set(json!({}));
            self.selected.set(vec![]);
        }
        self.mobile.set(false);
        self.error.set(String::new());
        self.dirty.set(false);
        self.behind.set(false);
        self.route.set(route);
        window().scroll_to_with_x_and_y(0., 0.);
        request_animation_frame(|| focus("heading"));
    }
    fn profile(self, me: V) {
        let u = &me["user"];
        if !u.is_null() {
            self.ru.set(u["locale"] == "ru");
            self.theme
                .set(txt(u, "theme").parse().unwrap_or(ThemeId::CatppuccinMocha));
            self.compact.set(u["density"] == "compact");
        }
        if let Some(s) = me["recovery_code"].as_str() {
            self.show_secret(self.t("Recovery code", "Код восстановления"), s);
        }
        self.me
            .set(json!({"user":u,"csrf":me["csrf"],"bootstrap":me["bootstrap"]}));
    }
    fn show_secret(self, label: &str, value: &str) {
        self.secret.set((label.into(), value.into()));
        request_animation_frame(|| focus("copy-secret-dismiss"));
    }
    fn enter(self, me: V) {
        self.list_return.set(None);
        self.profile(me);
        self.session.update(|n| *n += 1);
        if self.uid() > 0 {
            self.reload_projects(None);
        }
    }
    fn reload_projects(self, select: Option<i64>) {
        spawn_local(async move {
            let workspaces = match self.call("list_workspaces", json!({})).await {
                Ok(v) => items(&v),
                Err(e) => {
                    self.error.set(e);
                    return;
                }
            };
            let projects = match self.call("list_projects", json!({})).await {
                Ok(v) => items(&v),
                Err(e) => {
                    self.error.set(e);
                    return;
                }
            };
            let pid = select.unwrap_or_else(|| self.pid());
            let p = projects
                .iter()
                .find(|p| num(p, "id") == pid)
                .or_else(|| projects.first());
            let actual = p.map(|p| num(p, "id")).unwrap_or_default();
            let ws = p
                .map(|p| num(p, "workspace_id"))
                .or_else(|| workspaces.first().map(|w| num(w, "id")))
                .unwrap_or_default();
            self.work.set(ws);
            self.ws.set(workspaces);
            self.projects.set(projects);
            if actual != self.pid() || select.is_some() {
                let _ = window().location().set_hash(&format!("#/{actual}/home"));
            } else {
                self.refresh();
            }
        });
    }
}

#[component]
fn App() -> impl IntoView {
    let c = Ctx::new();
    let _route = window_event_listener(leptos::ev::hashchange, move |_| c.navigate());
    let _keys = window_event_listener(leptos::ev::keydown, move |e| {
        if e.is_composing() {
            return;
        }
        if (e.ctrl_key() || e.meta_key()) && e.key().eq_ignore_ascii_case("k") && c.uid() > 0 {
            e.prevent_default();
            c.mobile.set(false);
            focus("search");
        } else if e.key() == "Escape" {
            if !c.secret.with_untracked(|s| s.1.is_empty()) {
                c.secret.set(Default::default());
            } else if c.mobile.get_untracked() {
                c.mobile.set(false);
                focus("menu");
            }
        }
    });
    Effect::new(move || {
        if let Some(html) = document().document_element() {
            let _ = html.set_attribute("lang", if c.ru.get() { "ru" } else { "en" });
        }
    });
    Effect::new(move || {
        c.session.track();
        if c.uid() > 0 {
            connect(c);
        }
    });
    spawn_local(async move {
        match c.call("me", json!({})).await {
            Ok(me) => c.enter(me),
            Err(e) => c.error.set(e),
        }
    });
    view! {
        <ThemeScope theme=c.theme class="tickets">
        <div class:compact=move ||c.compact.get()>
            {move ||{
                c.ru.track(); c.session.track();
                if c.me.with_untracked(|v|v.is_null()) {return view!{<main class="loading"><LoadingSpinner label=c.t("Connecting", "Подключение")/></main>}.into_any();}
                if c.uid()==0{return account::sign_in(c);}
                shell::layout(c)
            }}
        </div>
        {move ||{
            let (title,token)=c.secret.get();
            (!token.is_empty()).then(||view!{
                <dialog id="secret-dialog" aria-labelledby="secret-title" on:cancel=move |_:web_sys::Event|c.secret.set(Default::default())>
                    <h2 id="secret-title">{title}</h2><p>{c.t("Copy this now. It won’t be shown again.","Скопируйте сейчас. Повторный просмотр невозможен.")}</p>
                    <code class="secret">{token}</code>
                    <button class="primary" id="copy-secret-dismiss" on:click=move |_|c.secret.set(Default::default())>{c.t("I’ve saved it","Сохранено")}</button>
                    {request_animation_frame(||if let Some(d)=document().get_element_by_id("secret-dialog").and_then(|el|el.dyn_into::<web_sys::HtmlDialogElement>().ok()){let _=d.show_modal();focus("copy-secret-dismiss");})}
                </dialog>})
        }}
        <div class="toast" aria-live="assertive">{move ||{
            let msg=c.error.get();
            (!msg.is_empty()).then(||view!{<div class="error"><span>{msg}</span><button aria-label=c.t("Dismiss","Закрыть") on:click=move |_|c.error.set(String::new())>"×"</button></div>})
        }}</div>
        </ThemeScope>
    }
}
