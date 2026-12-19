#![cfg(target_arch = "wasm32")]

use aikyatchi::{
    Badge, Button, ButtonSize, ButtonType, ButtonVariant, Checkbox, Field, LoadingSpinner,
    Markdown, MarkdownOptions, NavItem, NavList, Section, ThemeId, ThemePreview, ThemeScope,
    ThemeSelector, Tone,
};
use leptos::{prelude::*, task::spawn_local};
use serde_json::{Value as V, json};
use wasm_bindgen::{JsCast, prelude::*};
use web_sys::{FormData, HtmlFormElement};

mod account;
mod agent;
mod alerts;
mod api;
mod board;
mod chooser;
mod claims;
mod common;
mod home;
mod hooks;
mod ideas;
mod ja;
mod library;
mod portable;
mod project;
mod records;
mod shell;
mod thread;
mod ticket;
use api::*;
use common::*;

// Browser visibility is separate from stored data and integration access.
const SHOW_INBOX: bool = false;
const SHOW_DOCS_AND_DISCUSSIONS: bool = false;

fn visible_section(key: &str) -> bool {
    match key {
        "trash" => false,
        "inbox" | "entry" => SHOW_INBOX,
        "docs" | "document" | "documents" | "discussion" | "discussions" => {
            SHOW_DOCS_AND_DISCUSSIONS
        }
        _ => true,
    }
}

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
    tab: String,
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
        let page = if page == "notifications" {
            "inbox".into()
        } else {
            page
        };
        Self {
            project,
            page,
            id,
            tab: target.into(),
            archive: target == "archived",
        }
    }
}

#[derive(Copy, Clone)]
struct Ctx {
    lang: RwSignal<&'static str>,
    board: RwSignal<bool>,
    view_explicit: RwSignal<bool>,
    theme: RwSignal<ThemeId>,
    compact: RwSignal<bool>,
    me: RwSignal<V>,
    snow: Memo<bool>,
    ws: RwSignal<Vec<V>>,
    projects: RwSignal<Vec<V>>,
    route: RwSignal<Route>,
    work: RwSignal<i64>,
    changed: RwSignal<u32>,
    alerts: RwSignal<V>,
    alert_seq: RwSignal<u32>,
    error: RwSignal<String>,
    secret: RwSignal<(String, String)>,
    busy: RwSignal<bool>,
    online: RwSignal<bool>,
    dirty: RwSignal<bool>,
    behind: RwSignal<bool>,
    collapsed: RwSignal<bool>,
    mobile: RwSignal<bool>,
    session: RwSignal<i64>,
    ready: RwSignal<bool>,
    avatars: RwSignal<V>,
    profile_colors: RwSignal<V>,
    pending_preferences: RwSignal<V>,
    saving: RwSignal<bool>,
    save_failed: RwSignal<bool>,
    claims: RwSignal<claims::Claims>,
    filter: RwSignal<V>,
    selected: RwSignal<Vec<i64>>,
    board_scroll: RwSignal<(i32, i32)>,
    list_return: RwSignal<Option<(Route, i64, f64)>>,
}
// Local calendar days, inclusive at both ends of the year boundary.
fn snow_season() -> bool {
    let date = js_sys::Date::new_0();
    matches!(
        (date.get_month() + 1, date.get_date()),
        (12, 14..) | (1, 1..=14)
    )
}

impl Ctx {
    fn new() -> Self {
        let me = RwSignal::new(V::Null);
        let winter = RwSignal::new(snow_season());
        let refresh_season = move || {
            let now = snow_season();
            if now != winter.get_untracked() {
                winter.set(now);
            }
        };
        if let Ok(timer) =
            set_interval_with_handle(refresh_season, std::time::Duration::from_secs(60))
        {
            on_cleanup(move || timer.clear());
        }
        let wake = window_event_listener(leptos::ev::pageshow, move |_| refresh_season());
        on_cleanup(move || wake.remove());
        let snow = Memo::new(move |_| {
            me.with(|m| {
                let user = &m["user"];
                match user["snow"].as_str() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => !user.is_null() && winter.get(),
                }
            })
        });
        Self {
            lang: RwSignal::new("en"),
            board: RwSignal::new(!shell::narrow()),
            view_explicit: RwSignal::new(false),
            theme: RwSignal::new(ThemeId::CatppuccinMocha),
            compact: RwSignal::new(false),
            me,
            snow,
            ws: RwSignal::new(vec![]),
            projects: RwSignal::new(vec![]),
            route: RwSignal::new(Route::read()),
            work: RwSignal::new(0),
            changed: RwSignal::new(0),
            alerts: RwSignal::new(V::Null),
            alert_seq: RwSignal::new(0),
            error: RwSignal::new(String::new()),
            secret: RwSignal::new(Default::default()),
            busy: RwSignal::new(false),
            online: RwSignal::new(false),
            dirty: RwSignal::new(false),
            behind: RwSignal::new(false),
            collapsed: RwSignal::new(false),
            mobile: RwSignal::new(false),
            session: RwSignal::new(0),
            ready: RwSignal::new(false),
            avatars: RwSignal::new(json!({})),
            profile_colors: RwSignal::new(json!({})),
            pending_preferences: RwSignal::new(V::Null),
            saving: RwSignal::new(false),
            save_failed: RwSignal::new(false),
            claims: RwSignal::new(Default::default()),
            filter: RwSignal::new(json!({})),
            selected: RwSignal::new(vec![]),
            board_scroll: RwSignal::new((0, 0)),
            list_return: RwSignal::new(None),
        }
    }
    fn t(self, en: &'static str, ru: &'static str) -> &'static str {
        match self.lang.get_untracked() {
            "ru" => ru,
            "ja" => ja::translate(en),
            _ => en,
        }
    }
    fn pid(self) -> i64 {
        self.route.with_untracked(|r| r.project)
    }
    fn project_name(self, pid: i64) -> String {
        if pid < 0 {
            return self.t("All projects", "Все проекты").into();
        }
        self.projects.with_untracked(|ps| {
            ps.iter()
                .find(|p| num(p, "id") == pid)
                .map(|p| txt(p, "key"))
                .unwrap_or_default()
        })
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
            // Check for an actual data conflict before displaying a banner.
            self.changed.update(|n| *n = n.wrapping_add(1));
        } else {
            self.refresh();
        }
    }
    fn normalize_route(self, mut route: Route) -> Route {
        // Upgrade old bookmarks without adding a second history entry.
        if !visible_section(&route.page) {
            route = Route {
                project: route.project,
                page: "home".into(),
                ..Default::default()
            };
            let url = format!("#/{}/home", route.project);
            let _ = window()
                .history()
                .and_then(|h| h.replace_state_with_url(&JsValue::NULL, "", Some(&url)));
        } else if matches!(route.page.as_str(), "board" | "list") {
            self.set_board(route.page == "board");
            route.page = "tickets".into();
            let mut url = format!("#/{}/tickets", route.project);
            if !route.tab.is_empty() {
                url.push('/');
                url.push_str(&route.tab);
            }
            let _ = window()
                .history()
                .and_then(|h| h.replace_state_with_url(&JsValue::NULL, "", Some(&url)));
        }
        route
    }
    fn set_board(self, board: bool) {
        self.view_explicit.set(true);
        self.board.set(board);
        if let Ok(Some(store)) = window().local_storage() {
            let _ = store.set_item(
                &format!("10tickets.{}.view", self.uid()),
                if board { "board" } else { "list" },
            );
        }
    }
    fn navigate(self) {
        let route = self.normalize_route(Route::read());
        let old = self.route.get_untracked();
        let returning = self
            .list_return
            .with_untracked(|s| s.as_ref().is_some_and(|(r, _, _)| *r == route));
        if route.page != "ticket" && !returning {
            self.list_return.set(None);
        }
        // The board and list share a filter. Personal work, Ideas and Trash
        // must never inherit another view's filters or pagination offset.
        let listing = matches!(route.page.as_str(), "tickets" | "mine" | "ideas" | "trash");
        let same_view = old.tab == route.tab && old.page == route.page;
        if (!returning && route.page != "ticket" && old.project != route.project)
            || (listing && !returning && !same_view)
        {
            self.filter.set(json!({}));
            self.selected.set(vec![]);
        }
        if route.project < 0 {
            self.work.set(route.project.saturating_abs());
        } else if let Some(w) = self.projects.with_untracked(|ps| {
            ps.iter()
                .find(|p| num(p, "id") == route.project)
                .map(|p| num(p, "workspace_id"))
        }) {
            self.work.set(w);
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
            let lang = match u["locale"].as_str() {
                Some("ru") => "ru",
                Some("ja") => "ja",
                _ => "en",
            };
            if self.lang.get_untracked() != lang {
                self.lang.set(lang);
            }
            self.theme
                .set(txt(u, "theme").parse().unwrap_or(ThemeId::CatppuccinMocha));
            self.compact.set(u["density"] == "compact");
        }
        if let Some(s) = me["recovery_code"].as_str() {
            self.show_secret(self.t("Recovery code", "Код восстановления"), s);
        }
        self.me
            .set(json!({"user":u,"csrf":me["csrf"],"session_key":me["session_key"],"bootstrap":me["bootstrap"],"registration_open":me["registration_open"]}));
    }
    fn show_secret(self, label: &str, value: &str) {
        self.secret.set((label.into(), value.into()));
        request_animation_frame(|| focus("copy-secret-dismiss"));
    }
    fn enter(self, me: V) {
        self.list_return.set(None);
        self.ready.set(false);
        self.profile(me);
        claims::restore(self);
        self.session.update(|n| *n += 1);
        if self.uid() > 0 {
            let collapsed = window().local_storage().ok().flatten().and_then(|s| {
                s.get_item(&format!("10tickets.{}.collapsed", self.uid()))
                    .ok()
                    .flatten()
            });
            self.collapsed.set(collapsed.as_deref() == Some("true"));
            let layout = window().local_storage().ok().flatten().and_then(|store| {
                store
                    .get_item(&format!("10tickets.{}.view", self.uid()))
                    .ok()
                    .flatten()
            });
            let explicit = matches!(layout.as_deref(), Some("board" | "list"));
            self.view_explicit.set(explicit);
            self.board.set(match layout.as_deref() {
                Some("board") => true,
                Some("list") => false,
                _ => !shell::narrow(),
            });
            self.route.set(self.normalize_route(Route::read()));
            self.reload_projects(None);
        }
    }
    async fn all_pages(self, op: &str) -> Result<Vec<V>, String> {
        let mut result = vec![];
        let mut cursor = 0;
        loop {
            let page = self.call(op, json!({"limit":100,"cursor":cursor})).await?;
            result.extend(items(&page));
            let next = num(&page, "next_cursor");
            if next <= cursor {
                return Ok(result);
            }
            cursor = next;
        }
    }
    fn reload_projects(self, select: Option<i64>) {
        self.load_projects(select, None);
    }
    fn load_projects(self, select: Option<i64>, joined: Option<i64>) {
        let session = self.session.get_untracked();
        spawn_local(async move {
            let workspaces = match self.all_pages("list_workspaces").await {
                Ok(v) => v,
                Err(e) => {
                    self.error.set(e);
                    return;
                }
            };
            let projects = match self.all_pages("list_projects").await {
                Ok(v) => v,
                Err(e) => {
                    self.error.set(e);
                    return;
                }
            };
            if session != self.session.get_untracked() {
                return;
            }
            let pid = select.unwrap_or_else(|| self.pid());
            // Negative route IDs encode "All projects" for one workspace.
            // They are never sent to a project API as a project ID.
            let all = pid < 0
                && joined.is_none()
                && workspaces
                    .iter()
                    .any(|w| num(w, "id") == pid.saturating_abs());
            let p = if all {
                None
            } else if let Some(wid) = joined {
                projects.iter().find(|p| num(p, "workspace_id") == wid)
            } else {
                projects
                    .iter()
                    .find(|p| num(p, "id") == pid)
                    .or_else(|| projects.first())
            };
            let actual = if all {
                pid
            } else {
                p.map(|p| num(p, "id")).unwrap_or_default()
            };
            let ws = p
                .map(|p| num(p, "workspace_id"))
                .or(all.then_some(pid.saturating_abs()))
                .or(joined)
                .or_else(|| workspaces.first().map(|w| num(w, "id")))
                .unwrap_or_default();
            self.work.set(ws);
            self.ws.set(workspaces);
            self.projects.set(projects);
            if actual != self.pid() || select.is_some() || joined.is_some() {
                let _ = window().location().set_hash(&format!("#/{actual}/home"));
                self.navigate();
            } else {
                self.refresh();
            }
            if !self.ready.get_untracked() {
                self.ready.set(true);
            }
        });
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=tenShowPage)]
    fn show_page(change: JsValue);
    #[wasm_bindgen(js_namespace=window,js_name=tenRememberBackground)]
    fn remember_background();
    #[wasm_bindgen(js_namespace=window,js_name=tenSnow)]
    fn show_snow(enabled: bool);
}
#[component]
fn App() -> impl IntoView {
    let c = Ctx::new();
    provide_context(c);
    claims::watch_expiry(c);
    Effect::new(move || show_snow(c.snow.get()));
    let _route = window_event_listener(leptos::ev::hashchange, move |_| {
        if c.route.get_untracked() != Route::read() {
            c.mobile.set(false);
            show_page(Closure::once_into_js(move || {
                if c.route.get_untracked() != Route::read() {
                    c.navigate();
                }
            }));
        }
    });
    Effect::new(move || {
        c.theme.track();
        if c.ready.get() {
            remember_background();
        }
    });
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
            let _ = html.set_attribute("lang", c.lang.get());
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
                c.lang.track(); c.session.track();
                if c.me.with_untracked(|v|v.is_null()) || (c.uid()>0 && !c.ready.get()) {
                    if !c.error.get().is_empty(){return view!{<main class="loading">{action(c.t("Try again","Повторить"),move ||{let _=window().location().reload();})}</main>}.into_any();}
                    return view!{<main class="loading boot"><LoadingSpinner label=c.t("Connecting", "Подключение")/></main>}.into_any();}
                if c.uid()==0{return account::sign_in(c);}
                shell::layout(c)
            }}
        </div>
        {move ||{
            let (title,token)=c.secret.get();
            let invite=(title==c.t("Invitation code","Код приглашения")).then(||format!("{}/#invite={token}",window().location().origin().unwrap_or_default()));
            (!token.is_empty()).then(||view!{
                <dialog id="secret-dialog" aria-labelledby="secret-title" on:cancel=move |_:web_sys::Event|c.secret.set(Default::default())>
                    <h2 id="secret-title">{title}</h2><p>{c.t("Copy this now. It won’t be shown again.","Скопируйте сейчас. Повторный просмотр невозможен.")}</p>
                    <code class="secret">{token}</code>
                    {invite.map(|link|view!{<p>{c.t("Invitation link","Ссылка-приглашение")}</p><code class="secret">{link}</code>})}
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
