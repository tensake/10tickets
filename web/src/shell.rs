use super::*;
fn links(c: Ctx, keys: &[&'static str], selected: &str) -> AnyView {
    keys.iter().map(|&key|view!{
        <a href=c.href(key) aria-current=(selected==key).then_some("page") on:click=move |_|{c.mobile.set(false);focus("heading");}>{icon(key)}{label(c,key)}</a>
    }).collect_view().into_any()
}
fn workspace(c: Ctx, pid: i64) -> AnyView {
    let projects = c.projects.get();
    let workspaces = c.ws.get();
    let wid = projects
        .iter()
        .find(|p| num(p, "id") == pid)
        .map(|p| num(p, "workspace_id"))
        .unwrap_or(c.work.get_untracked());
    c.work.set(wid);
    let ws_choices = workspaces
        .iter()
        .map(|w| (txt(w, "id"), txt(w, "name")))
        .collect();
    let choices = projects
        .iter()
        .filter(|p| num(p, "workspace_id") == wid)
        .map(|p| (txt(p, "id"), txt(p, "name")))
        .collect();
    view!{
        <label class="select-label">{c.t("Workspace","Пространство")}
            <select class="ak-input" on:change=move |e|{
                let ws=event_target_value(&e).parse().unwrap_or(0);
                c.work.set(ws);
                let p=projects.iter().find(|p|num(p,"workspace_id")==ws).map(|p|num(p,"id")).unwrap_or(0);
                let _=window().location().set_hash(&format!("#/{p}/{}",if p==0{"project"}else{"home"}));
                if p==0&&c.pid()==0 {c.navigate();}
            }>{options(ws_choices,wid.to_string())}</select>
        </label>
        <label class="select-label">{c.t("Project","Проект")}
            <select class="ak-input" on:change=move |e|{
                if let Ok(id)=event_target_value(&e).parse::<i64>(){let _=window().location().set_hash(&format!("#/{id}/home"));}
            }>{options(choices,pid.to_string())}</select>
        </label>
    }.into_any()
}
fn narrow() -> bool {
    window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .is_some_and(|v| v <= 800.)
}
pub fn layout(c: Ctx) -> AnyView {
    let small = RwSignal::new(narrow());
    let resize = window_event_listener(leptos::ev::resize, move |_| {
        let value = narrow();
        if small.get_untracked() != value {
            small.set(value);
            c.mobile.set(false);
        }
    });
    on_cleanup(move || resize.remove());

    view!{
        <div class="frame" class:collapsed=move ||c.collapsed.get() class:mobile=move ||c.mobile.get()>
            <a class="skip" href="#main" on:click=move |e|{e.prevent_default();focus("heading");}>{c.t("Skip to content","К содержанию")}</a>
            <button class="scrim" tabindex="-1" aria-label=c.t("Close navigation","Закрыть меню") on:click=move |_|{c.mobile.set(false);focus("menu");}></button>
            <aside id="rail" tabindex="-1" aria-label=c.t("Workspace navigation","Навигация по пространству")>
                <div class="brand"><img src="/mark.svg" width="30" height="26" alt=""/>"10Tickets"</div>
                {move ||{
                    let r=c.route.get();
                    view!{
                        <div class="selectors">{workspace(c,r.project)}</div>
                        <nav aria-label=c.t("Sections","Разделы")>
                            {links(c,&["home","mine","notifications"],&r.page)}
                            <hr/>
                            {links(c,&["board","list","inbox","ideas","docs","discussion"],&r.page)}
                            <hr/>
                            {links(c,&["project","trash"],&r.page)}
                        </nav>
                        <a class="profile" href=c.href("settings") aria-current=(r.page=="settings").then_some("page")>
                            {c.me.with_untracked(|m|{let name=txt(&m["user"],"display_name");let avatar=txt(&m["user"],"avatar");view!{<i class="monogram">{if avatar.is_empty(){name.chars().next().unwrap_or('?').to_uppercase().to_string()}else{avatar.chars().take(2).collect()}}</i><b>{name}</b>}})}
                            {icon("settings")}<span class="ak-visually-hidden">{label(c,"settings")}</span>
                        </a>
                    }
                }}
            </aside>
            <div class="desk">
                <header>
                    <button id="menu" aria-label=c.t("Toggle sidebar","Боковая панель") aria-controls="rail" aria-expanded=move ||{let mobile=c.mobile.get();let collapsed=c.collapsed.get();if small.get(){mobile.to_string()}else{(!collapsed).to_string()}} on:click=move |_|{
                        if narrow() {c.mobile.update(|v|*v = !*v);if c.mobile.get_untracked(){request_animation_frame(||focus("rail"));}}
                        else{c.collapsed.update(|v|*v = !*v);}
                    }>{icon("menu")}</button>
                    <span class="crumb">{move ||{let r=c.route.get();let name=c.projects.with(|p|p.iter().find(|p|num(p,"id")==r.project).map(|p|txt(p,"key")).unwrap_or_default());format!("{name}   /   {}",label(c,&r.page))}}</span>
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
                    {move ||(c.route.get().project>0).then(||view!{<a class="primary" id="quick-create" on:click=move |_|c.filter.update(|v|v["new"]=V::Null) href=c.href("new")>{icon("plus")}{c.t("Create","Создать")}</a>})}
                </header>
                <main id="main" on:input=move |_|c.dirty.set(true)>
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
                            "notifications"=>records::notifications(c),
                            _ if r.project==0=>project::create(c),
                            "ticket"=>ticket::detail(c,r.id),
                            "new"=>ticket::editor(c,V::Null),
                            "inbox"|"entry"=>records::inbox(c,r.id),
                            "docs"=>records::docs(c,r.id),
                            "discussion"=>records::discussion(c,r.id),
                            "home"=>board::home(c),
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
    Effect::new(move || {
        let route = c.route.get();
        let pid = route.project;
        if pid <= 0 {
            return;
        }
        let ticket = (route.page == "ticket" && route.id > 0).then_some(route.id);
        people.set(vec![]);
        let pulse = move || {
            if document().hidden() {
                return;
            }
            spawn_local(async move {
                let result = c
                    .call("presence", json!({"project_id":pid,"ticket_id":ticket}))
                    .await;
                if c.pid() != pid || people.is_disposed() {
                    return;
                }
                people.set(
                    result
                        .ok()
                        .map(|v| items(&v))
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|v| num(v, "user_id") != c.uid())
                        .collect(),
                );
            });
        };
        pulse();
        if let Ok(handle) = set_interval_with_handle(pulse, std::time::Duration::from_secs(15)) {
            on_cleanup(move || handle.clear());
        }
    });
    (move ||{
        let viewers=people.get();
        (!viewers.is_empty()).then(||view!{<div class="line presence">
            {viewers.iter().take(8).map(|person|{
                let status=if yes(person,"viewing_ticket"){c.t("viewing this ticket","смотрит эту задачу")}else{c.t("online in project","в проекте")};
                let name=txt(person,"username");
                view!{<span><b>{name}</b>" · "{status}</span>}
            }).collect_view()}
        </div>})
    }).into_any()
}
