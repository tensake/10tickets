use super::*;

// Aikyatchi shows the hint on hover or keyboard focus. Leave the attribute
// mounted so toggling the rail doesn't replace any keyboard targets.
fn hint(compact: Signal<bool>, text: String) -> impl Fn() -> String {
    move || {
        if compact.get() {
            text.clone()
        } else {
            String::new()
        }
    }
}

const TABS: [&str; 8] = [
    "home",
    "inbox",
    "tickets",
    "ideas",
    "docs",
    "discussion",
    "project",
    "trash",
];

pub type Tabs = Vec<(&'static str, bool)>;
pub fn tabs(user: &V) -> Tabs {
    let mut result = Tabs::new();
    let saved = rows(user, "navigation");
    let legacy = saved.iter().any(|v| {
        v.as_str()
            .is_some_and(|s| s.trim_start_matches('-') == "mine")
    });
    for entry in &saved {
        let value = entry.as_str().unwrap_or_default();
        let key = value.trim_start_matches('-');
        if legacy && key == "inbox" {
            continue;
        }
        let shown = if key == "mine" {
            !saved.iter().any(|v| v == "-inbox")
        } else {
            !value.starts_with('-')
        };
        let key = if key == "mine" {
            "inbox"
        } else if matches!(key, "board" | "list") {
            "tickets"
        } else {
            key
        };
        if let Some((_, visible)) = result.iter_mut().find(|(name, _)| *name == key) {
            *visible |= shown;
            continue;
        }
        if let Some(&name) = TABS.iter().find(|&&k| k == key) {
            result.push((name, shown));
        }
    }
    for key in TABS {
        if !result.iter().any(|(k, _)| *k == key) {
            result.push((key, true));
        }
    }
    result.retain(|(key, _)| visible_section(key));
    result
}
fn glyph(key: &str) -> fn() -> AnyView {
    match key {
        "home" => || icon("home"),
        "tickets" => || icon("board"),
        "inbox" => || icon("inbox"),
        "ideas" => || icon("ideas"),
        "docs" => || icon("docs"),
        "discussion" => || icon("discussion"),
        "project" => || icon("workspace"),
        "trash" => || icon("trash"),
        _ => || icon("settings"),
    }
}
fn navigation(c: Ctx, compact: Signal<bool>) -> AnyView {
    let project = Memo::new(move |_| c.route.with(|r| r.project));
    let visible = Memo::new(move |_| c.me.with(|m| tabs(&m["user"])));
    let current = Signal::derive(move || {
        c.route.with(|r| match r.page.as_str() {
            "mine" => "home".to_string(),
            "entry" => "inbox".to_string(),
            "new" | "ticket" => "tickets".to_string(),
            _ => r.page.clone(),
        })
    });
    (move ||{
        let pid=project.get();
        let items=visible.get().into_iter().filter(|(key,show)|*show && (pid!=0 || matches!(*key,"home"|"project") || (*key=="ideas" && c.work.get()>0))).map(|(key,_)|
            NavItem::new(key,label(c,key),format!("#/{pid}/{key}")).with_icon(glyph(key))
        ).collect::<Vec<_>>();
        view!{<NavList items=items current=current label=c.t("Sections","Разделы") icons_only=compact.get() persistent_highlight=false/>}
    }).into_any()
}

fn switcher(
    name: &'static str,
    caption: &'static str,
    selected: i64,
    choices: Vec<(String, String)>,
    compact: Signal<bool>,
    change: impl Fn(i64) + 'static,
) -> AnyView {
    let value = selected.to_string();
    let tip = choices
        .iter()
        .find(|(id, _)| *id == value)
        .map(|(_, text)| format!("{caption}: {text}"))
        .unwrap_or_else(|| caption.to_owned());
    let glyph = if name == "workspace" {
        "workspace"
    } else {
        "project-select"
    };
    view! {
        <label class="select-label" data-ak-tip-text=hint(compact,tip) data-placement="right">
            <select class="ak-input" id=format!("{name}-select") name=name aria-label=caption
                on:change=move |e|{
                    if let Ok(id)=event_target_value(&e).parse::<i64>(){change(id);}
                }>
                {options(choices,value)}
            </select>
            <span class="scope-icon" aria-hidden="true">{icon(glyph)}</span>
            <span class="rail-text">{caption}</span>
            <span class="scope-arrow" aria-hidden="true">{icon("chevrons")}</span>
        </label>
    }
    .into_any()
}

fn workspace(c: Ctx, pid: i64, compact: Signal<bool>) -> AnyView {
    let projects = c.projects.get();
    let workspaces = c.ws.get();
    let wid = projects
        .iter()
        .find(|p| num(p, "id") == pid)
        .map(|p| num(p, "workspace_id"))
        .unwrap_or(c.work.get_untracked());

    if workspaces.is_empty() {
        return ().into_any();
    }
    let ws_choices = workspaces
        .iter()
        .map(|w| (txt(w, "id"), txt(w, "name")))
        .collect();
    let mut choices: Vec<_> = projects
        .iter()
        .filter(|p| num(p, "workspace_id") == wid)
        .map(|p| (txt(p, "id"), txt(p, "name")))
        .collect();
    if !choices.is_empty() {
        choices.insert(
            0,
            (
                (-wid).to_string(),
                c.t("All projects", "Все проекты").to_string(),
            ),
        );
    }
    let choose_workspace = move |ws| {
        c.work.set(ws);
        let p = if pid < 0 && projects.iter().any(|p| num(p, "workspace_id") == ws) {
            -ws
        } else {
            projects
                .iter()
                .find(|p| num(p, "workspace_id") == ws)
                .map(|p| num(p, "id"))
                .unwrap_or(0)
        };
        let _ = window().location().set_hash(&format!(
            "#/{p}/{}",
            if p == 0 { "project" } else { "home" }
        ));
        if p == 0 && c.pid() == 0 {
            c.navigate();
        }
    };
    view! {
        {switcher("workspace", c.t("Workspace","Пространство"), wid, ws_choices, compact, choose_workspace)}
        {(!choices.is_empty()).then(||switcher("project", c.t("Project","Проект"), pid, choices, compact, move |id| {
            let page=c.route.with_untracked(|r|match r.page.as_str(){
                "ideas"=>"ideas","inbox"|"entry"=>"inbox","docs"=>"docs","discussion"=>"discussion","mine"=>"mine","trash"=>"trash",
                "tickets"|"ticket" if id<0||pid<0=>"tickets", "project"=>"project", _=>"home"
            });
            let _=window().location().set_hash(&format!("#/{id}/{page}"));
        }))}
    }.into_any()
}
pub fn narrow() -> bool {
    window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .is_some_and(|v| v <= 800.)
}
pub fn layout(c: Ctx) -> AnyView {
    alerts::reload(c, false);
    let small = RwSignal::new(narrow());
    let scope = Memo::new(move |_| (c.route.with(|r| r.project), c.work.get()));
    Effect::new(move || {
        c.route.track();
        c.reload_avatars();
    });
    if let Ok(timer) = set_interval_with_handle(
        move || {
            if !document().hidden() {
                c.reload_avatars();
            }
        },
        std::time::Duration::from_secs(30),
    ) {
        on_cleanup(move || timer.clear());
    }
    let compact = Signal::derive(move || !small.get() && c.collapsed.get());
    let resize = window_event_listener(leptos::ev::resize, move |_| {
        let value = narrow();
        if small.get_untracked() != value {
            small.set(value);
            c.mobile.set(false);
            if !c.view_explicit.get_untracked() {
                c.board.set(!value);
            }
        }
    });
    on_cleanup(move || resize.remove());

    view!{
        <div class="frame" class:collapsed=move ||compact.get() class:mobile=move ||c.mobile.get()>
            <a class="skip" href="#main" on:click=move |e|{e.prevent_default();focus("heading");}>{c.t("Skip to content","К содержанию")}</a>
            <button class="scrim" tabindex="-1" aria-label=c.t("Close navigation","Закрыть меню") on:click=move |_|{c.mobile.set(false);focus("menu");}></button>
            <aside id="rail" tabindex="-1" aria-label=c.t("Workspace navigation","Навигация по пространству")>
                <a class="brand" draggable="false" href=move ||format!("#/{}/home",c.route.get().project) on:click=move |_|c.mobile.set(false)>
                    <img src="/mark.svg" draggable="false" width="30" height="26" alt="10Tickets"/><span aria-hidden="true" class="rail-text">"10Tickets"</span>
                </a>
                <div class="selectors">{move ||workspace(c,scope.get().0,compact)}</div>
                <div class="rail-nav" on:click=move |_|c.mobile.set(false)>{navigation(c,compact)}</div>
                <a class="profile" href=move ||format!("#/{}/settings",c.route.get().project) data-ak-tip-text=hint(compact,label(c,"settings")) data-placement="right" aria-current=move ||c.route.with(|r|(r.page=="settings").then_some("page")) on:click=move |_|c.mobile.set(false)>
                    {move ||c.me.with(|m|{
                        let user=&m["user"];
                        let name=txt(user,"display_name");
                        let color=txt(user,"profile_color");
                        let style=color_style(&color);
                        let has_color=!style.is_empty();
                        view!{{profile_avatar(user)}<b class="rail-text" class:has-profile-color=has_color style=style>{name}</b>}
                    })}
                    {icon("settings")}<span class="ak-visually-hidden">{label(c,"settings")}</span>
                </a>
            </aside>
            <div class="desk">
                <header>
                    <button id="menu" aria-label=c.t("Toggle sidebar","Боковая панель") aria-controls="rail" aria-expanded=move ||{let mobile=c.mobile.get();let collapsed=c.collapsed.get();if small.get(){mobile.to_string()}else{(!collapsed).to_string()}} on:click=move |_|{
                        if narrow() {c.mobile.update(|v|*v = !*v);if c.mobile.get_untracked(){request_animation_frame(||focus("rail"));}}
                        else{c.collapsed.update(|v|*v = !*v);
                            if let Ok(Some(store))=window().local_storage(){
                                let _=store.set_item(&format!("10tickets.{}.collapsed",c.uid()),&c.collapsed.get_untracked().to_string());
                            }
                        }
                    }>{icon("menu")}</button>
                    <span class="crumb">{move ||{let r=c.route.get();let name=c.project_name(r.project);format!("{name}   /   {}",label(c,&r.page))}}</span>
                    {agent::connect(c)}
                    <form class="search" role="search" on:submit=move |e|{
                        let query=val(&form(e),"query");
                        c.filter.update(|v|v["global"]=query.into());
                        if c.route.with_untracked(|r|r.page=="search"){c.navigate();}else{c.go("search");}
                    }>
                        {icon("search")}
                        <input aria-label=c.t("Search all projects","Поиск по всем проектам") id="search" type="search" name="query" placeholder=c.t("Search","Поиск") autocomplete="off" required/>
                        <kbd>"Ctrl K"</kbd>
                    </form>
                    <span class="wire" class:live=move ||c.online.get() role="status">{move ||if c.online.get(){c.t("Live","Онлайн")}else{c.t("Reconnecting","Подключение")}}</span>
                    {move ||(c.route.get().project!=0).then(||view!{<a class="primary" id="quick-create" aria-label=c.t("Create","Создать") on:click=move |_|c.filter.update(|v|v["new"]=V::Null) href=c.href("new")>{icon("plus")}<span class="create-label">{c.t("Create","Создать")}</span></a>})}
                    {alerts::bell(c)}
                </header>
                <main id="main" on:input=move |e|{
                    c.dirty.set(true);
                    if let Ok(Some(form))=event_target::<web_sys::Element>(&e).closest(":is(.ticket-page,.idea-list) form"){
                        let _=form.set_attribute("data-draft","");
                    }
                }>
                  {viewers(c)}
                  {move ||c.behind.get().then(||view!{<div class="sync">{c.t("New changes. Save your edits before reloading.","Есть изменения. Сохраните правки перед обновлением.")}{action(c.t("Reload","Обновить"),move ||c.refresh())}</div>})}
                  {move ||{
                    let r=c.route.get();
                    let title=label(c,&r.page);
                    document().set_title(&format!("{title} · 10Tickets"));
                    view!{
                        <h1 id="heading" tabindex="-1">{title}</h1>
                        {match r.page.as_str(){
                            "settings"=>account::settings(c),
                            "project"=>project::overview(c),
                            "search"=>records::search(c),
                            "ideas" if c.work.get_untracked()>0=>ideas::page(c),
                            "new" if r.project<0=>project::directory(c,"new"),
                            _ if r.project==0=>project::create(c),
                            "ticket"=>ticket::detail(c,r.id),
                            "new"=>ticket::new_ticket(c),
                            "inbox"|"entry" if SHOW_INBOX=>records::inbox(c,r.id),
                            "docs" if SHOW_DOCS_AND_DISCUSSIONS=>records::docs(c,r.id),
                            "discussion" if SHOW_DOCS_AND_DISCUSSIONS=>records::discussion(c,r.id),
                            "home"=>home::home(c),
                            _=>board::tickets(c,r.page),
                        }}
                    }
                  }}
                </main>
            </div>
        </div>
    }.into_any()
}

/// Only report a human's foreground view. A claim or an agent badge does not
/// establish presence. Hidden tabs expire server-side after the final pulse.
fn viewers(c: Ctx) -> AnyView {
    let people = RwSignal::new(Vec::<V>::new());
    let last_pid = RwSignal::new(0i64);
    let seq = RwSignal::new(0u64);
    Effect::new(move || {
        let route = c.route.get();
        let pid = route.project;
        let ticket = (route.page == "ticket" && route.id > 0).then_some(route.id);
        let generation = seq.get_untracked().wrapping_add(1);
        seq.set(generation);
        if pid <= 0 {
            last_pid.set(0);
            if people.with_untracked(|cur| !cur.is_empty()) {
                people.set(vec![]);
            }
            return;
        }
        if last_pid.get_untracked() != pid {
            last_pid.set(pid);
            if people.with_untracked(|cur| !cur.is_empty()) {
                people.set(vec![]);
            }
        } else if ticket.is_none()
            && people.with_untracked(|cur| cur.iter().any(|p| yes(p, "viewing_ticket")))
        {
            people.update(|cur| {
                for p in cur.iter_mut() {
                    p["viewing_ticket"] = false.into();
                }
            });
        }
        let pulse = move || {
            if document().hidden() {
                return;
            }
            spawn_local(async move {
                let result = c
                    .call("presence", json!({"project_id":pid,"ticket_id":ticket}))
                    .await;
                if people.is_disposed()
                    || seq.get_untracked() != generation
                    || c.pid() != pid
                {
                    return;
                }
                if let Ok(v) = result {
                    let next: Vec<V> = items(&v)
                        .into_iter()
                        .filter(|v| num(v, "user_id") != c.uid())
                        .collect();
                    if people.with_untracked(|cur| *cur != next) {
                        people.set(next);
                    }
                }
            });
        };
        pulse();
        if let Ok(handle) = set_interval_with_handle(pulse, std::time::Duration::from_secs(15)) {
            on_cleanup(move || handle.clear());
        }
    });
    view! {
        <div class="presence-slot" aria-live="polite">
            {move ||{
                let viewers=people.get();
                (!viewers.is_empty()).then(||view!{<div class="line presence">
                    {viewers.iter().take(8).map(|person|{
                        let status=if yes(person,"viewing_ticket"){c.t("viewing this ticket","смотрит эту задачу")}else{c.t("online in project","в проекте")};
                        let name=txt(person,"username");
                        let uid=num(person,"user_id");
                        let raw_color=txt(person,"profile_color");
                        let resolved=if raw_color.is_empty(){user_color(c,uid)}else{raw_color};
                        let style=color_style(&resolved);
                        let has_color=!style.is_empty();
                        view!{<span class="presence-chip" class:has-profile-color=has_color style=style>{photo(c,uid,String::new())}<b>{name}</b>" · "{status}</span>}
                    }).collect_view()}
                </div>})
            }}
        </div>
    }.into_any()
}
