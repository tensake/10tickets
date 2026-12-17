use super::*;

pub fn home(c: Ctx) -> AnyView {
    let pid = c.pid();
    let section = move |name: &str, q: V, blank: &'static str| {
        let name = name.to_string();
        view!{<section class="panel"><h2>{name}</h2>{load(c,"list_tickets",q,move |v|compact(c,&v,blank))}</section>}.into_any()
    };
    view!{
        <div class="line project-actions">
            <a class="go" href=c.href("board")>{icon("board")}{c.t("Open board","Открыть доску")}</a>
            <a class="go" href=c.href("project")>{icon("project")}{c.t("Instructions & invites","Инструкции и приглашения")}</a>
        </div>
        <div class="home">
            <div class="stack">
                {section(c.t("Assigned to me","Назначены мне"),json!({"project_id":pid,"assignee_id":c.uid(),"limit":8,"sort":"updated"}),c.t("No assignments.","Нет назначенных задач."))}
                {section(c.t("Ready to claim","Можно взять в работу"),json!({"project_id":pid,"available":true,"sort":"priority","limit":8}),c.t("No available tickets.","Нет доступных задач."))}
                {section(c.t("Blocked","Заблокировано"),json!({"project_id":pid,"blocked":true,"limit":8}),c.t("Nothing blocked.","Блокировок нет."))}
            </div>
            <div class="stack">
                <section class="panel">
                    <h2>{c.t("Incoming","Входящие")}</h2>
                    {load(c,"list_inbox",json!({"project_id":pid,"status":"unprocessed","limit":4}),move |v|{
                        let messages=items(&v);
                        view!{
                            {messages.is_empty().then(||view!{<p>{c.t("Paste a conversation to start planning.","Вставьте обсуждение, чтобы начать планирование.")}</p>})}
                            {messages.into_iter().map(|m|view!{<a class="row clip" href=c.href(&format!("entry/{}",m["id"]))>{txt(&m,"text")}</a>}).collect_view()}
                            <a class="go" href=c.href("inbox")>{c.t("Open inbox","Открыть входящие")}{icon("arrow")}</a>
                        }.into_any()
                    })}
                </section>
                {records::mentions(c)}
                <section class="panel"><h2>{c.t("Recent changes","Последние изменения")}</h2>
                    {load(c,"get_project_context",json!({"project_id":pid,"fields":["id"]}),move |ctx|{
                        load(c,"get_changes",json!({"project_id":pid,"cursor":(num(&ctx,"cursor")-80).max(0),"limit":80}),move |v|{
                            if items(&v).is_empty(){return empty(c,c.t("No changes yet.","Нет изменений."));}
                            items(&v).iter().rev().take(12).map(|ev|{
                                let dest=match txt(ev,"entity").as_str(){"ticket"=>"ticket","inbox"=>"entry","document"=>"docs","discussion"=>"discussion",_=>"project"};
                                view!{<a class="event" href=c.href(&format!("{dest}/{}",ev["entity_id"]))>
                                    <span>{actor(ev)}" · "{event_name(c,&txt(ev,"action"))}</span>
                                    <time>{timestamp(&ev["created_at"])}</time>
                                </a>}
                            }).collect_view().into_any()
                        })
                    })}
                </section>
            </div>
        </div>
    }.into_any()
}
pub fn event_name(c: Ctx, k: &str) -> String {
    if !c.ru.get_untracked() {
        return k.replace('_', " ");
    }
    match k {
        "create_ticket" => "Создание задачи",
        "update_ticket" => "Изменение задачи",
        "claim_ticket" => "Задача взята в работу",
        "transition_ticket" => "Изменение статуса",
        "report_progress" => "Отчёт о прогрессе",
        "complete_ticket" => "Задача выполнена",
        "create_inbox_item" => "Новое сообщение",
        "add_comment" => "Новый комментарий",
        "process_inbox_item" => "Сообщение обработано",
        "create_project" => "Создание проекта",
        "update_project" => "Изменение проекта",
        "archive_ticket" => "Задача в архиве",
        "release_ticket" => "Снятие брони",
        "restore_ticket" => "Задача восстановлена",
        "create_document" => "Новый документ",
        "update_document" => "Изменение документа",
        "restore_project" => "Восстановление проекта",
        "transfer_project" => "Передача проекта",
        "set_project_access" => "Изменение доступа",
        "create_milestone" => "Новый этап",
        "archive_document" => "Документ в архиве",
        "restore_document" => "Документ восстановлен",
        "create_discussion" => "Новое обсуждение",
        "update_discussion" => "Изменение обсуждения",
        "link_tickets" | "link_ticket" => "Изменение связей",
        "react_to_comment" => "Реакция на комментарий",
        "update_comment" | "edit_comment" => "Изменение комментария",
        "upload_attachment" | "add_attachment" => "Файл загружен",
        "archive_attachment" => "Файл в архиве",
        "restore_attachment" => "Файл восстановлен",
        "restore_revision" => "Восстановление версии",
        "configure_type" => "Изменение типа",
        "configure_workflow" => "Изменение рабочего процесса",
        "rename_ticket" => "Переименование задачи",
        "renew_claim" => "Продление брони",
        "claim_inbox_item" => "Сообщение взято в работу",
        "renew_inbox_claim" => "Продление брони сообщения",
        "release_inbox_item" => "Снятие брони сообщения",
        "archive_inbox_item" => "Сообщение в архиве",
        "restore_inbox_item" => "Сообщение восстановлено",
        "report_blocker" => "Сообщение о блокировке",
        "submit_handoff" | "handoff_ticket" => "Передача работы",
        "created" => "Создание",
        "archived" => "В архиве",
        "restored" | "unarchived" => "Восстановление",
        "edited" => "Изменение",
        "reaction" => "Реакция",
        "save_handoff" => "Передача работы",
        "submit_work" => "Работа сдана",
        _ => "Обновление",
    }
    .into()
}
fn compact(c: Ctx, v: &V, blank: &'static str) -> AnyView {
    if items(v).is_empty() {
        return empty(c, blank);
    }
    items(v).iter().map(|t|view!{<a class="row" href=c.href(&format!("ticket/{}",t["id"]))><code>{txt(t,"key")}</code><span>{txt(t,"title")}</span>{status(c,t)}</a>}).collect_view().into_any()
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
fn filters(c: Ctx, ctx: &V, page: &str) -> AnyView {
    let mut statuses = pairs(&[("", c.t("All statuses", "Все статусы"))]);
    statuses.extend(choices(c, ctx, "states"));
    let f = c.filter.get_untracked();
    let all = matches!(page, "list" | "board");
    let expanded = RwSignal::new(
        ["q", "status", "label"]
            .iter()
            .any(|k| !txt(&f, k).is_empty()),
    );
    view!{<div class="toolbar" class:show-filter=move ||expanded.get()>
        {all.then(||view!{<div class="switch">
            <a href=c.href("board") aria-current=(page=="board").then_some("page")>{icon("board")}{label(c,"board")}</a>
            <a href=c.href("list") aria-current=(page=="list").then_some("page")>{icon("list")}{c.t("List","Список")}</a>
        </div>})}
        <button class="mobile-filters" aria-expanded=move ||expanded.get().to_string() on:click=move |_|expanded.update(|v|*v = !*v)>{icon("settings")}{c.t("Filters","Фильтры")}</button>
        <form id="filters" class="filters" on:input=move |e|e.stop_propagation() on:submit=move |e|{
            let f=form(e);
            c.filter.set(json!({"q":val(&f,"q"),"sort":val(&f,"sort"),"status":val(&f,"status"),"label":val(&f,"label")}));
            c.selected.set(vec![]);c.navigate();
        }>
            <input class="ak-input" name="q" type="search" aria-label=c.t("Filter tickets","Фильтр задач") placeholder=c.t("Filter tickets…","Фильтр задач…") value=txt(&f,"q")/>
            <select class="ak-input" name="status" aria-label=c.t("Status","Статус")>{options(statuses,txt(&f,"status"))}</select>
            <select class="ak-input" name="sort" aria-label=c.t("Sort order","Сортировка")>{options(pairs(&[("newest",c.t("Newest","Сначала новые")),("oldest",c.t("Oldest","Сначала старые")),("priority",c.t("Priority","Приоритет")),("title",c.t("Title","Название")),("updated",c.t("Updated","Обновление"))]),txt(&f,"sort"))}</select>
            <input class="ak-input" name="label" aria-label=c.t("Label","Метка") placeholder=c.t("Label","Метка") value=txt(&f,"label")/>
            <Button variant=ButtonVariant::Outline kind=ButtonType::Submit>{c.t("Filter","Применить")}</Button>
        </form>
        {library::saved(c,None)}
    </div>}.into_any()
}
pub fn tickets(c: Ctx, page: String) -> AnyView {
    let pid = c.pid();
    let f = c.filter.get_untracked();
    let mut q =
        json!({"project_id":pid,"limit":60,"sort":txt(&f,"sort"),"cursor":num(&f,"cursor")});
    for k in ["q", "label", "status"] {
        if !txt(&f, k).is_empty() {
            q[k] = f[k].clone();
        }
    }
    match page.as_str() {
        "mine" => q["assignee_id"] = c.uid().into(),
        "ideas" => q["type"] = "Idea".into(),
        "trash" => q["archived"] = true.into(),
        _ => (),
    }
    load(
        c,
        "get_project_context",
        json!({"project_id":pid,"fields":["states","types"]}),
        move |ctx| {
            let is_board = page == "board";
            view!{
            {(page=="trash").then(||records::trash_links(c))}
            {filters(c,&ctx,&page)}
            {load(c,"list_tickets",q.clone(),move |v|{
                let entries=items(&v);
                let offset=c.filter.with_untracked(|f|num(f,"cursor"));
                let next=num(&v,"next_cursor");
                let change=move |n|{c.filter.update(|f|f["cursor"]=json!(n));c.selected.set(vec![]);c.navigate();};
                view!{
                    {if is_board{kanban(c,&ctx,&entries)}else if entries.is_empty(){empty(c,c.t("No tickets in this view.","Нет задач для этого фильтра."))}else{table(c,entries)}}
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

fn kanban(c: Ctx, ctx: &V, tickets: &[V]) -> AnyView {
    let drag = RwSignal::new(None::<(i64, i64)>);
    let over = RwSignal::new(String::new());
    let cols=rows(ctx,"states").into_iter().map(|s|{
        let name=txt(&s,"name");
        let state=name.clone();
        let target=name.clone();
        let cards=tickets.iter().filter(|t|t["status"]==name).collect::<Vec<_>>();
        let count=cards.len();
        view!{
            <section class="lane" class:over=move ||over.get()==state on:dragover=move |e|{if drag.get_untracked().is_some(){e.prevent_default();over.set(target.clone());}}
             on:drop=move |e|{e.prevent_default();over.set(String::new());
                if let Some((id,rev))=drag.get_untracked(){
                    drag.set(None);
                    ticket::change(c,"transition_ticket",id,rev,json!({"status":name}));
                }}>
                <h2>{status(c,&json!({"status":s["name"],"category":s["category"]}))}<small>{count}</small></h2>
                {cards.into_iter().map(|t|{
                    let id=num(t,"id");let rev=num(t,"revision");
                    view!{
                        <a class="card" href=c.href(&format!("ticket/{id}")) draggable="true" on:dragstart=move |_|drag.set(Some((id,rev))) on:dragend=move |_|{drag.set(None);over.set(String::new());}>
                            <div class="spread"><code>{txt(t,"key")}</code>{priority(c,t)}</div>
                            <b>{txt(t,"title")}</b>
                            <small>{label(c,&txt(t,"type"))} {claim(c,t)}</small>
                            {(!rows(t,"labels").is_empty()).then(||view!{
                                <span class="labels">{rows(t,"labels").iter().take(3).map(|l|{let name=l.as_str().unwrap_or_default().to_string();view!{<Badge>{name}</Badge>}}).collect_view()}</span>
                            })}
                        </a>
                    }
                }).collect_view()}
                {let new=txt(&s,"name");view!{<a href=c.href("new") class="add" on:click=move |_|c.filter.update(|v|v["new"]=new.clone().into())>{icon("plus")}{c.t("Add ticket","Добавить")}</a>}}
            </section>
        }
    }).collect_view();
    let (x, y) = c.board_scroll.get_untracked();
    request_animation_frame(move || {
        if let Some(el) = document().get_element_by_id("board") {
            el.set_scroll_left(x);
            el.set_scroll_top(y);
        }
    });
    view!{<div id="board" tabindex="0" aria-label=c.t("Board columns","Колонки доски") on:scroll=move |_|if let Some(el)=document().get_element_by_id("board"){c.board_scroll.set((el.scroll_left(),el.scroll_top()));}>{cols}</div>}.into_any()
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
fn priority(c: Ctx, t: &V) -> AnyView {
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
                view!{<div class="ticket-row">
                    <input type="checkbox" aria-label=format!("{} {}",c.t("Select","Выбрать"),txt(t,"key")) prop:checked=move ||c.selected.with(|s|s.contains(&id)) on:input=move |e|e.stop_propagation() on:change=move |e|c.selected.update(|ids|{ids.retain(|i|*i!=id);if event_target_checked(&e){ids.push(id);}})/>
                    <a class="row" id=format!("list-ticket-{id}") href=c.href(&format!("ticket/{id}")) on:click=move |e|{
                        if !e.ctrl_key()&&!e.meta_key()&&!e.shift_key(){
                            c.list_return.set(Some((c.route.get_untracked(),id,window().scroll_y().unwrap_or_default())));
                        }
                    }><code>{txt(t,"key")}</code><b>{txt(t,"title")}</b>{claim(c,t)}{priority(c,t)}{status(c,t)}</a>
                </div>}
            }).collect_view()}
        </div>
    }.into_any()
}
