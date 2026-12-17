use super::*;

fn destination(m: &V, notify: bool) -> String {
    let kind = txt(m, if notify { "entity" } else { "kind" });
    let mut id = num(m, if notify { "entity_id" } else { "id" });
    let page = match kind.as_str() {
        "ticket" => "ticket",
        "inbox" => "entry",
        "document" => "docs",
        "discussion" => "discussion",
        "comment" if m["ticket_id"].is_number() => {
            id = num(m, "ticket_id");
            "ticket"
        }
        "comment" => {
            id = num(m, "discussion_id");
            "discussion"
        }
        _ => "home",
    };
    format!("#/{}/{page}/{id}", m["project_id"])
}
pub fn paged(
    c: Ctx,
    op: &'static str,
    q: V,
    display: impl Fn(&V) -> AnyView + Clone + Send + 'static,
) -> AnyView {
    let cursors = RwSignal::new(Vec::<i64>::new());
    (move ||{
        let mut request=q.clone();
        let f=display.clone();
        if let Some(cursor)=cursors.get().last(){request["cursor"]=(*cursor).into();}
        load(c,op,request,move |v|{
            let next=num(&v,"next_cursor");
            view!{
                {f(&v)}
                <div class="line pager">
                    {(!cursors.get_untracked().is_empty()).then(||action(c.t("Back","Назад"),move ||cursors.update(|v|{v.pop();})))}
                    {(next>0).then(||action(c.t("More","Ещё"),move ||cursors.update(|v|v.push(next))))}
                </div>
            }.into_any()
        })
    }).into_any()
}
pub fn search(c: Ctx) -> AnyView {
    let query = c.filter.with_untracked(|v| txt(v, "global"));
    if query.is_empty() {
        return empty(
            c,
            c.t(
                "Enter a search term above.",
                "Введите запрос в поле поиска.",
            ),
        );
    }
    paged(c, "search", json!({"query":query}), move |v| {
        if items(v).is_empty() {
            return empty(c, c.t("No results.", "Ничего не найдено."));
        }
        view!{<div class="panel">{items(v).iter().map(|m|view!{
            <a href=destination(m,false) class="event"><code>{label(c,&txt(m,"kind"))}" #"{num(m,"id")}</code><b>{txt(m,"title")}</b><span>{txt(m,"snippet")}</span></a>
        }).collect_view()}</div>}.into_any()
    })
}
pub fn notifications(c: Ctx) -> AnyView {
    paged(c, "list_notifications", json!({}), move |v| {
        if items(v).is_empty() {
            return empty(c, c.t("No notifications.", "Нет уведомлений."));
        }
        view!{<div class="panel">{items(v).iter().map(|m|{
            let id=num(m,"id");let pid=num(m,"project_id");
            view!{<div class="spread"><a class="event" href=destination(m,true)>{actor(m)}" · "{label(c,&txt(m,"kind"))}<small>{timestamp(&m["created_at"])}</small></a>
                {(!yes(m,"read")).then(||action(c.t("Mark read","Прочитано"),move ||c.change("mark_notification_read",json!({"project_id":pid,"notification_id":id}))))}
            </div>}
        }).collect_view()}</div>}.into_any()
    })
}

pub fn inbox(c: Ctx, id: i64) -> AnyView {
    let pid = c.pid();
    if id != 0 {
        return load(
            c,
            "get_inbox_item",
            json!({"project_id":pid,"inbox_id":id}),
            move |m| {
                let rev = num(&m, "revision");
                let archived = m["status"] == "archived";
                let claimed =
                    ticket::lease(c, "inbox", id).is_some() && m["status"] == "processing";
                view!{<div class="home">
                <article class="stack panel">
                    <div class="spread"><a href=c.href("inbox")>{c.t("Back to inbox","К входящим")}</a>{label(c,&txt(&m,"status"))}</div>
                    <h2>{txt(&m,"title")}</h2><div class="line">{actor(&m)}<time>{timestamp(&m["created_at"])}</time></div>
                    <p class="raw">{txt(&m,"text")}</p>
                    {(!archived&&m["status"]!="processed").then(||ticket::lease_buttons(c,&m,"inbox"))}
                    {claimed.then(||process(c,id,rev))}
                    <p>{txt(&m,"notes")}</p>
                    {rows(&m,"linked_ticket_ids").iter().map(|tid|view!{<a href=c.href(&format!("ticket/{tid}"))>{c.t("Ticket","Задача")}" #"{tid.to_string()}</a>}).collect_view()}
                    {action(if archived{c.t("Restore","Восстановить")}else{c.t("Archive","В архив")},move ||{
                        let mut v=json!({"project_id":pid,"inbox_id":id,"expected_revision":rev});
                        if claimed{v["claim_id"]=json!(ticket::lease(c,"inbox",id));}
                        c.change(if archived{"restore_inbox_item"}else{"archive_inbox_item"},v);
                    })}
                </article>
                {attachments(c,"inbox_id",id)}
            </div>}.into_any()
            },
        );
    }
    let initial = if c.route.with_untracked(|r| r.archive) {
        "archived"
    } else {
        ""
    };
    let status = RwSignal::new(String::from(initial));
    view!{
        <div class="home">
            <section class="panel stack">
                <form id="new-inbox" class="stack" on:submit=move |e|{
                    let f=form(e);c.submit("create_inbox_item",json!({"project_id":pid,"title":val(&f,"title"),"text":val(&f,"text")}),move |_|{account::reset_form("new-inbox");status.set(String::new());c.refresh();});
                }>
                    <h2>{c.t("Capture a conversation","Сохранить обсуждение")}</h2>
                    {input("title",c.t("Title (optional)","Название (необязательно)"),"",false)}
                    {area("text",c.t("Paste the original text","Вставьте исходный текст"),"",8,true)}
                    <div>{submit(c,c.t("Add to inbox","Добавить во входящие"))}</div>
                </form>
            </section>
            <section class="panel stack">
                <select class="ak-input" aria-label=c.t("Inbox status","Статус входящих") on:input=move |e|e.stop_propagation() on:change=move |e|status.set(event_target_value(&e))>
                    <option value="">{c.t("All messages","Все сообщения")}</option>
                    {["unprocessed","processing","processed","archived"].map(|s|view!{<option value=s selected=s==initial>{label(c,s)}</option>}).collect_view()}
                </select>
                {move ||paged(c,"list_inbox",json!({"project_id":pid,"status":status.get(),"limit":15}),move |v|{
                    if items(v).is_empty(){return empty(c,c.t("No messages yet.","Пока нет сообщений."));}
                    items(v).iter().map(|m|view!{<a href=c.href(&format!("entry/{}",m["id"])) class="event">
                        <div class="spread">{actor(m)}<small>{label(c,&txt(m,"status"))}</small></div>
                        <b>{txt(m,"title")}</b><span class="clip">{txt(m,"text")}</span>
                    </a>}).collect_view().into_any()
                })}
            </section>
        </div>
    }.into_any()
}
fn process(c: Ctx, id: i64, rev: i64) -> AnyView {
    view!{<form class="stack" on:submit=move |e|{
        let f=form(e);
        let mut create=split(&f,"tasks",'\n').iter().map(|t|json!({"title":t,"status":"ready"})).collect::<Vec<_>>();
        create.extend(split(&f,"ideas",'\n').iter().map(|t|json!({"title":t,"type":"Idea"})));
        let link=split(&f,"link",',').iter().filter_map(|s|s.parse::<i64>().ok()).collect::<Vec<_>>();
        c.change("process_inbox_item",json!({"project_id":c.pid(),"inbox_id":id,"expected_revision":rev,"claim_id":ticket::lease(c,"inbox",id),"idempotency_key":format!("inbox-{id}-{rev}-{}",c.uid()),"link":link,"create":create,"notes":val(&f,"notes")}));
    }>
        {area("tasks",c.t("Ready tickets, one title per line","Готовые задачи по одной на строку"),"",3,false)}
        {area("ideas",c.t("Ideas, one title per line","Идеи по одной на строку"),"",2,false)}
        {chooser::reference(c,"link",c.t("Link existing tickets","Связать с задачами"),0,0,false)}
        {area("notes",c.t("Notes","Заметки"),"",2,false)}
        {submit(c,c.t("Process & link","Обработать и связать"))}
    </form>}.into_any()
}
pub fn docs(c: Ctx, id: i64) -> AnyView {
    content(c, id, true)
}
pub fn discussion(c: Ctx, id: i64) -> AnyView {
    content(c, id, false)
}
fn content(c: Ctx, id: i64, doc: bool) -> AnyView {
    let pid = c.pid();
    let page = if doc { "docs" } else { "discussion" };
    let key = if doc { "document_id" } else { "discussion_id" };
    let edit = if doc {
        "update_document"
    } else {
        "update_discussion"
    };
    if id == 0 {
        let archived = RwSignal::new(c.route.with_untracked(|r| r.archive));
        return view!{<div class="home">
            <section class="panel stack">
                <label><input type="checkbox" prop:checked=move ||archived.get() on:input=move |e|e.stop_propagation() on:change=move |e|archived.set(event_target_checked(&e))/>{c.t("Show archived","Показать архив")}</label>
                {move ||{
                    let trash=archived.get();
                    paged(c,if doc{"list_documents"}else{"list_discussions"},json!({"project_id":pid,"archived":trash}),move |v|{
                        if items(v).is_empty(){return empty(c,c.t("Nothing here yet.","Здесь пока пусто."));}
                        items(v).iter().map(|m|{
                            let id=num(m,"id");let rev=num(m,"revision");
                            view!{<div class="spread">
                                <a class="event" href=c.href(&format!("{page}/{id}"))><b>{txt(m,"title")}</b><small>"#"{id}" · "{actor(m)}" · "{timestamp(&m["updated_at"])}</small></a>
                                {trash.then(||action(c.t("Restore","Восстановить"),move ||c.change(edit,json!({"project_id":pid,(key):id,"expected_revision":rev,"archived":false}))))}
                            </div>}
                        }).collect_view().into_any()
                    })
                }}
            </section>
            <section class="panel stack">{composer(c,V::Null,doc)}</section>
        </div>}.into_any();
    }
    load(
        c,
        if doc {
            "get_document"
        } else {
            "get_discussion"
        },
        json!({"project_id":pid,(key):id}),
        move |m| {
            let rev = num(&m, "revision");
            view!{<div class="home">
            <article class="stack panel">
                <h2>{txt(&m,"title")}</h2>
                <small>{actor(&m)}" · "{timestamp(&m["updated_at"])}" · ID "{id}</small>
                {m["parent_id"].as_i64().map(|p|view!{<a href=c.href(&format!("docs/{p}"))>{c.t("Parent","Родитель")}" #"{p}</a>})}
                {md(c,txt(&m,"body"))}
                <details><summary>{c.t("Edit","Изменить")}</summary>{composer(c,m.clone(),doc)}</details>
                {action(c.t("Archive","В архив"),move ||c.submit(edit,json!({"project_id":pid,(key):id,"expected_revision":rev,"archived":true}),move |_|c.go(page)))}
                {history(c,key,id,rev)}
            </article>
            {if doc{
                view!{<div class="stack">
                    <section class="stack panel">
                        <h2>{c.t("Links & backlinks","Прямые и обратные ссылки")}</h2>
                        {rows(&m,"backlinks").iter().chain(rows(&m,"links").iter()).map(|d|view!{<a href=c.href(&format!("docs/{}",d["id"]))>{txt(d,"title")}</a>}).collect_view()}
                    </section>{attachments(c,key,id)}
                </div>}.into_any()
            }else{comments(c,key,id)}}
        </div>}.into_any()
        },
    )
}
pub fn history(c: Ctx, key: &'static str, id: i64, rev: i64) -> AnyView {
    let pid = c.pid();
    view!{<details><summary>{c.t("History","История")}</summary>
    {paged(c,"list_revisions",json!({"project_id":pid,(key):id}),move |v|items(v).iter().map(|m|{
        let version=num(m,"revision");
        let preview=RwSignal::new(false);
        view!{<div class="line"><b>"v"{version}</b>{actor(m)}<small>{timestamp(&m["created_at"])}</small>
            {action(c.t("Inspect","Посмотреть"),move ||preview.update(|v|*v = !*v))}
            {move ||preview.get().then(||load(c,"get_revision",json!({"project_id":pid,(key):id,"revision":version}),move |v|{
                view!{<article>
                    {md(c,txt(&v["snapshot"],"body"))}
                    {(rev!=version).then(||action(c.t("Restore version","Восстановить версию"),move ||c.change("restore_revision",json!({"project_id":pid,(key):id,"revision":version,"expected_revision":rev}))))}
                </article>}.into_any()
            }))}
        </div>}
    }).collect_view().into_any())}
    </details>}.into_any()
}
fn composer(c: Ctx, m: V, doc: bool) -> AnyView {
    let id = num(&m, "id");
    let rev = num(&m, "revision");
    let preview = RwSignal::new(txt(&m, "body"));
    view!{<form class="stack" on:submit=move |e|{
        let f=form(e);
        let mut v=json!({"project_id":c.pid(),"body":val(&f,"body"),"title":val(&f,"title")});
        if doc{v["parent_id"]=json!(int(&f,"parent_id"));v["kind"]=val(&f,"kind").into();}
        if id>0{v[if doc{"document_id"}else{"discussion_id"}]=id.into();v["expected_revision"]=rev.into();}
        let op=match(doc,id>0){(true,true)=>"update_document",(true,false)=>"create_document",(false,true)=>"update_discussion",(false,false)=>"create_discussion"};
        c.submit(op,v,move |r|if id==0{c.go(&format!("{}/{}",if doc{"docs"}else{"discussion"},r["id"]));}else{c.refresh();});
    }>
        {input("title",c.t("Title","Название"),txt(&m,"title"),true)}
        {doc.then(||view!{<div class="duo">
            {pick("kind",c.t("Type","Тип"),pairs(&[("page",c.t("Page","Страница")),("instructions",c.t("Instructions","Инструкции")),("decision",c.t("Decision","Решение"))]),txt(&m,"kind"))}
            {chooser::reference(c,"parent_id",c.t("Parent page","Родительская страница"),num(&m,"parent_id"),id,true)}
        </div>})}
        <Field label="Markdown"><textarea class="ak-input" name="body" rows="8" prop:value=move ||preview.get() on:input=move |e|preview.set(event_target_value(&e)) required></textarea></Field>
        {doc.then_some(c.t("Link a page with [[doc:12]].","Ссылка на страницу: [[doc:12]]."))}
        <details><summary>{c.t("Preview","Предпросмотр")}</summary>{move ||md(c,preview.get())}</details>
        {submit(c,if id==0{c.t("Create","Создать")}else{c.t("Save","Сохранить")})}
    </form>}.into_any()
}
pub use crate::thread::comments;

pub fn mentions(c: Ctx) -> AnyView {
    let pid = c.pid();
    view!{
        <section class="panel" id="personal-updates">
            <div class="spread"><h2>{c.t("Mentions & replies","Упоминания и ответы")}</h2><a class="go" href=c.href("notifications")>{c.t("All notifications","Все уведомления")}</a></div>
            {load(c,"list_notifications",json!({"project_id":pid,"unread_only":true,"limit":6}),move |v|{
                if items(&v).is_empty(){return empty(c,c.t("No unread notifications.","Нет непрочитанных уведомлений."));}
                items(&v).iter().map(|m|view!{
                    <a class="event" href=destination(m,true)><span>{actor(m)}" · "{label(c,&txt(m,"kind"))}" · "{label(c,&txt(m,"entity"))}</span><time>{timestamp(&m["created_at"])}</time></a>
                }).collect_view().into_any()
            })}
        </section>
    }.into_any()
}

/// Archived content remains in its original section, so the same permissions,
/// pagination and restore mechanics apply regardless of entry point.
pub fn trash_links(c: Ctx) -> AnyView {
    view!{
        <section class="stack archive-links">
            <div class="line">
                <b>{c.t("Also in Trash","Также в корзине")}</b>
                {["docs","discussion","inbox"].map(|k|view!{<a class="go" href=c.href(&format!("{k}/archived"))>{icon(k)}{label(c,k)}</a>})}
            </div>
            <small>{c.t("Find archived comments and attachments on the original item.","Ищите архивные комментарии и вложения в исходной записи.")}</small>
        </section>
    }.into_any()
}
pub fn attachments(c: Ctx, key: &'static str, id: i64) -> AnyView {
    let pid = c.pid();
    let archived = RwSignal::new(false);
    view!{<section class="panel stack">
        <h2>{c.t("Attachments","Вложения")}</h2>
        {action(c.t("Show/hide archived","Показать/скрыть архив"),move ||archived.update(|v|*v = !*v))}
        {move ||{
            let trash=archived.get();
            paged(c,"list_attachments",json!({"project_id":pid,(key):id,"archived":trash}),move |v|items(v).iter().map(|a|{
            let file=num(a,"id");let rev=num(a,"revision");
            view!{<div class="spread">
                {if trash{view!{<span>{txt(a,"filename")}</span>}.into_any()}else{view!{<a download href=format!("/api/v1/attachments/{file}")>{txt(a,"filename")}</a>}.into_any()}}
                {action(if trash{c.t("Restore","Восстановить")}else{c.t("Archive","В архив")},move ||c.change(if trash{"restore_attachment"}else{"archive_attachment"},json!({"project_id":pid,"attachment_id":file,"expected_revision":rev})))}
            </div>}
        }).collect_view().into_any())}}
        <form class="stack" on:submit=move |e|{
            let f=form(e);
            let Ok(file)=f.get("file").dyn_into::<web_sys::File>()else{return;};
            let name=js_sys::encode_uri_component(&file.name()).as_string().unwrap_or_default();
            let path=format!("/api/v1/attachments?project_id={pid}&{key}={id}&filename={name}");
            let csrf=c.me.with_untracked(|m|txt(m,"csrf"));
            if c.busy.get_untracked(){return;}
            c.busy.set(true);
            spawn_local(async move{
                let req=gloo_net::http::Request::post(&path).header("X-CSRF-Token",&csrf).body(file);
                let ok=match req {Ok(r)=>r.send().await.is_ok_and(|r|r.ok()),Err(_)=>false};
                c.busy.set(false);
                if ok{c.refresh();}else{c.error.set(c.t("Upload failed. Check size and access.","Не удалось загрузить. Проверьте размер и права доступа.").into());}
            });
        }>
            <input name="file" aria-label=c.t("Choose file","Выбрать файл") type="file" required/>
            {submit(c,c.t("Upload file","Загрузить файл"))}
        </form>
    </section>}.into_any()
}
