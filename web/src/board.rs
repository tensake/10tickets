use super::*;

pub fn event_name(c: Ctx, k: &str) -> String {
    if c.lang.get_untracked() == "en" {
        return k.replace('_', " ");
    }
    let (ru, ja) = match k {
        "create_ticket" => ("Создание задачи", "チケットを作成"),
        "update_ticket" => ("Изменение задачи", "チケットを更新"),
        "claim_ticket" => ("Задача взята в работу", "担当開始"),
        "transition_ticket" => ("Изменение статуса", "ステータスを変更"),
        "report_progress" => ("Отчёт о прогрессе", "進捗を報告"),
        "complete_ticket" => ("Задача выполнена", "チケットを完了"),
        "create_inbox_item" => ("Новое сообщение", "メッセージを追加"),
        "add_comment" => ("Новый комментарий", "コメントを追加"),
        "process_inbox_item" => ("Сообщение обработано", "メッセージを処理"),
        "create_project" => ("Создание проекта", "プロジェクトを作成"),
        "update_project" => ("Изменение проекта", "プロジェクトを更新"),
        "archive_ticket" => ("Задача в архиве", "チケットをアーカイブ"),
        "release_ticket" => ("Снятие брони", "担当を解除"),
        "restore_ticket" => ("Задача восстановлена", "チケットを復元"),
        "create_document" => ("Новый документ", "ドキュメントを作成"),
        "update_document" => ("Изменение документа", "ドキュメントを更新"),
        "restore_project" => ("Восстановление проекта", "プロジェクトを復元"),
        "transfer_project" => ("Передача проекта", "プロジェクトを移管"),
        "set_project_access" => ("Изменение доступа", "アクセス権を変更"),
        "create_milestone" => ("Новый этап", "マイルストーンを作成"),
        "archive_document" => ("Документ в архиве", "ドキュメントをアーカイブ"),
        "restore_document" => ("Документ восстановлен", "ドキュメントを復元"),
        "create_discussion" => ("Новое обсуждение", "ディスカッションを作成"),
        "update_discussion" => ("Изменение обсуждения", "ディスカッションを更新"),
        "link_tickets" | "link_ticket" => ("Изменение связей", "リンクを変更"),
        "react_to_comment" => ("Реакция на комментарий", "リアクションを追加"),
        "update_comment" | "edit_comment" => ("Изменение комментария", "コメントを編集"),
        "upload_attachment" | "add_attachment" => ("Файл загружен", "添付ファイルを追加"),
        "archive_attachment" => ("Файл в архиве", "添付ファイルをアーカイブ"),
        "restore_attachment" => ("Файл восстановлен", "添付ファイルを復元"),
        "restore_revision" => ("Восстановление версии", "バージョンを復元"),
        "configure_type" => ("Изменение типа", "種類を変更"),
        "configure_workflow" => ("Изменение рабочего процесса", "ワークフローを変更"),
        "rename_ticket" => ("Переименование задачи", "チケット名を変更"),
        "renew_claim" => ("Продление брони", "担当期限を延長"),
        "claim_inbox_item" => ("Сообщение взято в работу", "メッセージを担当"),
        "renew_inbox_claim" => ("Продление брони сообщения", "メッセージの担当期限を延長"),
        "release_inbox_item" => ("Снятие брони сообщения", "メッセージの担当を解除"),
        "archive_inbox_item" => ("Сообщение в архиве", "メッセージをアーカイブ"),
        "restore_inbox_item" => ("Сообщение восстановлено", "メッセージを復元"),
        "report_blocker" => ("Сообщение о блокировке", "障害を報告"),
        "submit_handoff" | "handoff_ticket" => ("Передача работы", "引き継ぎ"),
        "created" => ("Создание", "作成"),
        "archived" => ("В архиве", "アーカイブ"),
        "restored" | "unarchived" => ("Восстановление", "復元"),
        "edited" => ("Изменение", "編集"),
        "reaction" => ("Реакция", "リアクション"),
        "save_handoff" => ("Передача работы", "引き継ぎ"),
        "submit_work" => ("Работа сдана", "作業を提出"),
        _ => ("Обновление", "更新"),
    };
    if c.lang.get_untracked() == "ja" {
        ja.into()
    } else {
        ru.into()
    }
}
pub fn status(c: Ctx, t: &V) -> AnyView {
    view! {<span class="state" data-category=txt(t,"category")>{label(c,&txt(t,"status"))}</span>}
        .into_any()
}
pub fn choices(c: Ctx, ctx: &V, k: &str) -> Vec<(String, String)> {
    rows(ctx, k)
        .iter()
        .map(|s| {
            let key = txt(s, "name");
            let title = label(c, &key);
            (key, title)
        })
        .collect()
}
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=tenSwitchTickets)]
    fn animate_switch(change: JsValue);
}
fn switch_view(c: Ctx, board: bool) {
    if c.board.get_untracked() != board {
        animate_switch(Closure::once_into_js(move || c.set_board(board)));
    }
}

fn filters(c: Ctx, ctx: &V, page: &str) -> AnyView {
    let mut statuses = pairs(&[("", c.t("All statuses", "Все статусы"))]);
    statuses.extend(
        rows(ctx, "states")
            .iter()
            .filter(|s| page != "mine" || s["category"] != "done")
            .map(|s| {
                let name = txt(s, "name");
                let display = label(c, &name);
                (name, display)
            }),
    );
    let f = c.filter.get_untracked();
    let all = page == "tickets";
    let generation = RwSignal::new(0u64);
    let composing = RwSignal::new(false);
    let apply = move |delay: u64| {
        let token = generation.get_untracked().wrapping_add(1);
        generation.set(token);
        let run = move || {
            if generation.try_get_untracked() != Some(token) {
                return;
            }
            let Some(f) = document()
                .get_element_by_id("filters")
                .and_then(|el| el.dyn_into::<HtmlFormElement>().ok())
                .and_then(|el| FormData::new_with_form(&el).ok())
            else {
                return;
            };
            let next = json!({"q":val(&f,"q"),"sort":val(&f,"sort"),"status":val(&f,"status"),"label":val(&f,"label")});
            if c.filter.with_untracked(|v| v != &next) {
                c.selected.set(vec![]);
                c.filter.set(next);
            }
        };
        if delay == 0 {
            run();
        } else {
            set_timeout(run, std::time::Duration::from_millis(delay));
        }
    };
    let expanded = RwSignal::new(
        ["q", "status", "label"]
            .iter()
            .any(|k| !txt(&f, k).is_empty()),
    );
    view!{<div class="toolbar" class:show-filter=move ||expanded.get()>
        {all.then(||view!{<div class="switch" role="group" aria-label=c.t("Ticket view","Вид задач")>
            <button type="button" data-view="board" aria-pressed=move ||c.board.get().to_string() on:click=move |_|switch_view(c,true)>{icon("board")}{label(c,"board")}</button>
            <button type="button" data-view="list" aria-pressed=move ||(!c.board.get()).to_string() on:click=move |_|switch_view(c,false)>{icon("list")}{c.t("List","Список")}</button>
        </div>})}
        <button type="button" class="mobile-filters" class:has-active=move || c.filter.with(|f| ["q", "status", "label"].iter().any(|k| !txt(f, k).is_empty())) aria-expanded=move ||expanded.get().to_string() on:click=move |_|expanded.update(|v|*v = !*v)>{icon("settings")}{c.t("Filters","Фильтры")}</button>
        <form id="filters" class="filters" on:input=move |e|{
            e.stop_propagation();
            if event_target::<web_sys::Element>(&e).tag_name()=="SELECT"{apply(0);}
            else if !composing.get_untracked(){apply(145);}
        } on:change=move |_|apply(0) on:compositionstart=move |_|{composing.set(true);generation.update(|n|*n=n.wrapping_add(1));} on:compositionend=move |_|{composing.set(false);apply(145);} on:submit=move |e|{e.prevent_default();apply(0);}>
            <input class="ak-input" name="q" type="search" aria-label=c.t("Filter tickets","Фильтр задач") placeholder=c.t("Filter tickets…","Фильтр задач…") value=txt(&f,"q")/>
            <select class="ak-input" name="status" aria-label=c.t("Status","Статус")>{options(statuses,txt(&f,"status"))}</select>
            <select class="ak-input" name="sort" aria-label=c.t("Sort order","Сортировка")>{options(pairs(&[("newest",c.t("Newest","Сначала новые")),("oldest",c.t("Oldest","Сначала старые")),("priority",c.t("Priority","Приоритет")),("title",c.t("Title","Название")),("updated",c.t("Updated","Обновление"))]),txt(&f,"sort"))}</select>
            <input class="ak-input" name="label" aria-label=c.t("Label","Метка") placeholder=c.t("Label","Метка") value=txt(&f,"label")/>
        </form>
        {library::saved(c,None)}
    </div>}.into_any()
}
pub fn tickets(c: Ctx, page: String) -> AnyView {
    let pid = c.pid();
    let subset = c.route.with_untracked(|r| r.tab.clone());
    let scope = match subset.as_str() {
        "current" => Some(c.t("Current tickets", "Текущие задачи")),
        "claimed" => Some(c.t("Claimed tickets", "Взятые задачи")),
        "available" => Some(c.t("Ready to claim", "Можно взять в работу")),
        _ => None,
    }
    .filter(|_| page == "tickets");
    let kind = page.clone();
    let query = move || {
        let f = c.filter.get();
        let mut q =
            json!({"project_id":pid,"limit":60,"sort":txt(&f,"sort"),"cursor":num(&f,"cursor")});
        for k in ["q", "label", "status"] {
            if !txt(&f, k).is_empty() {
                q[k] = f[k].clone();
            }
        }
        if scope.is_some() {
            q[&subset] = true.into();
        }
        match kind.as_str() {
            "mine" => q["mine"] = true.into(),
            "trash" => q["archived"] = true.into(),
            _ => (),
        }
        q
    };
    load(
        c,
        "get_project_context",
        json!({"project_id":pid,"fields":["states","types"]}),
        move |ctx| {
            let tickets = page == "tickets";
            let results = load_query(c, "list_tickets", query.clone());
            // Mount the Aikyatchi resize observer once the first list has loaded.
            // Further filter changes replace only its measured contents.
            let loaded = Memo::new(move |_| results.with_data(|_| ()).is_some());
            view!{
            {scope.map(|name|view!{<div class="line project-actions"><Badge tone=Tone::Info>{name}</Badge><a href=c.href(&page)>{c.t("Clear filter","Сбросить фильтр")}</a></div>})}
            {(page=="trash").then(||records::trash_links(c))}
            {filters(c,&ctx,&page)}
            {move || {
                if !loaded.get() {
                    results.view(c, |_| ().into_any())
                } else if tickets && c.board.get() {
                    let ctx=ctx.clone();
                    results.view(c,move |v|kanban(c,&ctx,&items(&v)))
                } else {
                    view!{
                        <div class="ticket-results">
                            <div class="ak-log" data-ak-log="220">
                                <div data-ak-log-content="">
                                    {results.view(c,move |v|{
                                        let entries=items(&v);
                                        if entries.is_empty(){
                                            empty(c,c.t("No tickets in this view.","Нет задач для этого фильтра."))
                                        }else{
                                            table(c,entries)
                                        }
                                    })}
                                </div>
                            </div>
                        </div>
                    }.into_any()
                }
            }}
            {move || results.with_data(|v|{
                let offset=c.filter.with_untracked(|f|num(f,"cursor"));
                let next=num(v,"next_cursor");
                let change=move |n|{c.filter.update(|f|f["cursor"]=json!(n));c.selected.set(vec![]);window().scroll_to_with_x_and_y(0.,0.);};
                view!{
                    <div class="line pager">
                        {(offset>0).then(||action(c.t("Previous","Назад"),move ||change((offset-60).max(0))))}
                        {(next>0).then(||action(c.t("Next 60","Следующие 60"),move ||change(next)))}
                    </div>
                }.into_any()
            })}
        }.into_any()
        },
    )
}

// Workflow icons are names from the project, never user-supplied SVG.
fn lane_mark(state: &V) -> AnyView {
    let path = match state["icon"].as_str() {
        Some("archive") => "M3 4h18v4H3z M5 8v11h14V8 M10 12h4",
        Some("play") => "M5 12a7 7 0 1 0 14 0a7 7 0 1 0-14 0M11 9l4 3-4 3z",
        Some("lock") => "M5 10h14v10H5z M8 10V7a4 4 0 0 1 8 0v3 M12 14v2",
        Some("search") => "M3 10a7 7 0 1 0 14 0a7 7 0 1 0-14 0 M15 15l6 6",
        Some("check") => "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0 M8 12l3 3 5-6",
        Some("x") => "M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0 M9 9l6 6m0-6-6 6",
        Some("flag") => "M5 21V4l7-1 7 2v9l-7-2-7 1",
        _ => "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0",
    };
    view! {
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24"
            fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d=path/>
        </svg>
    }.into_any()
}

type Drag = RwSignal<Option<(i64, i64)>>;

fn board_card(c: Ctx, t: &V, drag: Drag, over: RwSignal<String>) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let tags = t["labels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let more = tags.len().saturating_sub(3);
    view! {
        <a class="card" data-ticket=id href=format!("#/{}/ticket/{id}",t["project_id"]) draggable="true"
            on:dragstart=move |_|drag.set(Some((id,rev)))
            on:dragend=move |_|{drag.set(None);over.set(String::new());}>
            <article>
                <div class="card-meta">
                    <code>{txt(t,"key")}</code>
                    {priority(c,t)}
                </div>
                <h3>{txt(t,"title")}</h3>
                <div class="card-info">
                    <small>{label(c,&txt(t,"type"))}</small>
                    {tags.iter().take(3).filter_map(V::as_str).map(|tag|{
                        let tag=tag.to_owned();
                        view!{<Badge>{tag}</Badge>}
                    }).collect_view()}
                    {(more>0).then(||view!{<small>{format!("+{more}")}</small>})}
                </div>
                {claim(c,t)}
            </article>
        </a>
    }
    .into_any()
}

fn kanban(c: Ctx, ctx: &V, tickets: &[V]) -> AnyView {
    let drag = Drag::new(None);
    let over = RwSignal::new(String::new());
    let cols = rows(ctx, "states")
        .into_iter()
        .map(|s| {
            let name = txt(&s, "name");
            let state = name.clone();
            let target = name.clone();
            let new = name.clone();
            let title = label(c, &name);
            let add = c.t("Add ticket", "Добавить");
            let cards = tickets
                .iter()
                .filter(|t| t["status"] == name)
                .collect::<Vec<_>>();
            let count = cards.len();
            view! {
                <section class="lane" class:over=move ||over.get()==state
                    on:dragover=move |e|{
                        if drag.get_untracked().is_some(){
                            e.prevent_default();
                            if over.with_untracked(|current| current != &target) {
                                over.set(target.clone());
                            }
                        }
                    }
                    on:drop=move |e|{
                        e.prevent_default();
                        over.set(String::new());
                        if let Some((id,rev))=drag.get_untracked(){
                            drag.set(None);
                            ticket::change(c,"transition_ticket",id,rev,json!({"status":name}));
                        }
                    }>
                    <h2 data-category=txt(&s,"category")>
                        {lane_mark(&s)}
                        <span>{title.clone()}</span>
                        <small>{count}</small>
                    </h2>
                    {cards.into_iter().map(|t|board_card(c,t,drag,over)).collect_view()}
                    {(c.pid()>0).then(||view!{<a href=c.href("new") class="add" aria-label=format!("{add} · {title}")
                        on:click=move |_|c.filter.update(|v|v["new"]=new.clone().into())>
                        {icon("plus")}{add}
                    </a>})}
                </section>
            }
        })
        .collect_view();
    let (x, y) = c.board_scroll.get_untracked();
    spawn_local(async move {
        if let Some(el) = document().get_element_by_id("board") {
            el.set_scroll_left(x);
            el.set_scroll_top(y);
        }
    });
    view! {
        <div id="board" role="region" tabindex="0" aria-label=c.t("Board columns","Колонки доски")
            on:scroll=move |_|if let Some(el)=document().get_element_by_id("board"){
                c.board_scroll.set((el.scroll_left(),el.scroll_top()));
            }>{cols}</div>
    }
    .into_any()
}
pub fn claim(c: Ctx, t: &V) -> AnyView {
    let l = &t["claim"];
    if l.is_null() {
        return ().into_any();
    }
    view!{<span class="lease" class:stale=yes(l,"stale")>{if yes(l,"stale"){c.t("Claim expired · ","Бронь истекла · ")}else{c.t("Active claim · ","Активная бронь · ")}}{actor(l)}</span>}.into_any()
}
pub fn priorities(c: Ctx) -> Vec<(String, String)> {
    pairs(&[
        ("0", c.t("None", "Нет")),
        ("1", c.t("Low", "Низкий")),
        ("2", c.t("Normal", "Обычный")),
        ("3", c.t("High", "Высокий")),
        ("4", c.t("Urgent", "Срочный")),
    ])
}
pub fn priority(c: Ctx, t: &V) -> AnyView {
    let n = num(t, "priority").clamp(0, 4) as usize;
    view! {<small class="priority" data-level=n>{priorities(c)[n].1.clone()}</small>}.into_any()
}
fn table(c: Ctx, entries: Vec<V>) -> AnyView {
    // Restore after the async rows exist, not when the loading shell mounts.
    // Also restore keyboard focus; reading the board uses its own scroll pane.
    if let Some((route, ticket, y)) = c.list_return.get_untracked()
        && c.route.get_untracked() == route
    {
        c.list_return.set(None);
        request_animation_frame(move || {
            if c.route.try_get_untracked() == Some(route) {
                focus(&format!("list-ticket-{ticket}"));
                window().scroll_to_with_x_and_y(0., y);
            }
        });
    }
    let t = entries.clone();
    view!{
        <div class="panel listing">
            <form class="line" hidden=move ||c.selected.with(|ids|ids.is_empty()) on:input=move |e|e.stop_propagation() on:submit=move |e|{
                let ids=c.selected.get_untracked();
                let priority=int(&form(e),"priority");let all=t.clone();
                if c.busy.get_untracked(){return;}
                c.busy.set(true);
                spawn_local(async move{
                    for v in all.iter().filter(|v|ids.contains(&num(v,"id"))){
                        let payload=ticket::request(c,num(v,"id"),num(v,"revision"),json!({"priority":priority}));
                        if let Err(err)=c.call("update_ticket",payload).await{c.error.set(err);break;}
                    }
                    c.busy.set(false);c.selected.set(vec![]);c.refresh();
                });
            }>
                {pick("priority",c.t("Priority for selection","Приоритет выбранных"),priorities(c),"2".into())}
                {submit(c,c.t("Apply","Применить"))}
            </form>
            {entries.iter().map(|t|{
                let id=num(t,"id");
                view!{<div class="ticket-row" data-ticket=id>
                    <span on:input=move |e|e.stop_propagation()><Checkbox class="select-ticket" label=format!("{} {}",c.t("Select","Выбрать"),txt(t,"key")) checked=Signal::derive(move ||c.selected.with(|s|s.contains(&id))) on_change=Callback::new(move |checked|c.selected.update(|ids|{ids.retain(|i|*i!=id);if checked{ids.push(id);}}))/></span>
                    <a class="row" id=format!("list-ticket-{id}") href=format!("#/{}/ticket/{id}",t["project_id"]) on:click=move |e|{
                        if !e.ctrl_key()&&!e.meta_key()&&!e.shift_key(){
                            c.list_return.set(Some((c.route.get_untracked(),id,window().scroll_y().unwrap_or_default())));
                        }
                    }><code>{txt(t,"key")}</code><b>{txt(t,"title")}</b>{claim(c,t)}{priority(c,t)}{status(c,t)}</a>
                </div>}
            }).collect_view()}
        </div>
    }.into_any()
}
