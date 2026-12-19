use super::*;

pub fn destination(m: &V, notify: bool) -> String {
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
                    {(!cursors.get_untracked().is_empty()).then(||icon_action("back",c.t("Back","Назад"),move ||cursors.update(|v|{v.pop();})))}
                    {(next>0).then(||icon_action("arrow",c.t("More","Ещё"),move ||cursors.update(|v|v.push(next))))}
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
                let claimed = claims::owns(c, "inbox", &m) && m["status"] == "processing";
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
        <div class="home inbox-layout">
            <div class="stack">
            <section class="panel stack">
                <form id="new-inbox" class="stack" on:submit=move |e|{
                    let f=form(e);c.submit("create_inbox_item",json!({"project_id":if pid<0{int(&f,"project_id").unwrap_or_default()}else{pid},"title":val(&f,"title"),"text":val(&f,"text")}),move |_|{account::reset_form("new-inbox");status.set(String::new());c.refresh();});
                }>
                    <h2>{c.t("Capture a conversation","Сохранить обсуждение")}</h2>
                    {(pid<0).then(||pick("project_id",c.t("Project","Проект"),c.projects.with_untracked(|ps|ps.iter().filter(|p|num(p,"workspace_id")==-pid).map(|p|(txt(p,"id"),txt(p,"name"))).collect()),String::new()))}
                    {input("title",c.t("Title (optional)","Название (необязательно)"),"",false)}
                    {area("text",c.t("Paste the original text","Вставьте исходный текст"),"",8,true)}
                    <div>{submit(c,c.t("Add to inbox","Добавить во входящие"))}</div>
                </form>
            </section>
            <Section class="stack">{alerts::feed(c)}</Section>
            </div>
            <section class="panel stack">
                <select class="ak-input" aria-label=c.t("Inbox status","Статус входящих") on:input=move |e|e.stop_propagation() on:change=move |e|status.set(event_target_value(&e))>
                    <option value="">{c.t("All messages","Все сообщения")}</option>
                    {["unprocessed","processing","processed","archived"].map(|s|view!{<option value=s selected=s==initial>{label(c,s)}</option>}).collect_view()}
                </select>
                {move ||paged(c,"list_inbox",json!({"project_id":pid,"status":status.get(),"limit":15}),move |v|{
                    if items(v).is_empty(){return empty(c,c.t("No messages yet.","Пока нет сообщений."));}
                    items(v).iter().map(|m|view!{<a href=format!("#/{}/entry/{}",m["project_id"],m["id"]) class="event">
                        <div class="spread">{actor(m)}{(pid<0).then(||view!{<code>{c.project_name(num(m,"project_id"))}</code>})}<small>{label(c,&txt(m,"status"))}</small></div>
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
        let create=split(&f,"tasks",'\n').iter().map(|t|json!({"title":t,"status":"ready"})).collect::<Vec<_>>();
        let ideas=split(&f,"ideas",'\n');
        let link=split(&f,"link",',').iter().filter_map(|s|s.parse::<i64>().ok()).collect::<Vec<_>>();
        c.change("process_inbox_item",json!({"project_id":c.pid(),"inbox_id":id,"expected_revision":rev,"claim_id":ticket::lease(c,"inbox",id),"idempotency_key":format!("inbox-{id}-{rev}-{}",c.uid()),"link":link,"create":create,"ideas":ideas,"notes":val(&f,"notes")}));
    }>
        {area("tasks",c.t("Ready tickets, one title per line","Готовые задачи по одной на строку"),"",3,false)}
        {area("ideas",c.t("Workspace ideas · visible to everyone, one per line","Идеи пространства · видны всем, по одной на строку"),"",2,false)}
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
                <span on:input=move |e|e.stop_propagation()><Checkbox checked=archived on_change=Callback::new(move |checked|archived.set(checked)) label=c.t("Show archived","Показать архив")/></span>
                {move ||{
                    let trash=archived.get();
                    paged(c,if doc{"list_documents"}else{"list_discussions"},json!({"project_id":pid,"archived":trash}),move |v|{
                        if items(v).is_empty(){return empty(c,c.t("Nothing here yet.","Здесь пока пусто."));}
                        items(v).iter().map(|m|{
                            let id=num(m,"id");let rev=num(m,"revision");let project=num(m,"project_id");
                            view!{<div class="spread">
                                <a class="event" href=format!("#/{project}/{page}/{id}")>{(pid<0).then(||view!{<code>{c.project_name(project)}</code>})}<b>{txt(m,"title")}</b><small>"#"{id}" · "{actor(m)}" · "{timestamp(&m["updated_at"])}</small></a>
                                {trash.then(||action(c.t("Restore","Восстановить"),move ||c.change(edit,json!({"project_id":project,(key):id,"expected_revision":rev,"archived":false}))))}
                            </div>}
                        }).collect_view().into_any()
                    })
                }}
            </section>
            {if pid<0{project::directory(c,page)}else{view!{<section class="panel stack">{composer(c,V::Null,doc)}</section>}.into_any()}}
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
            {icon_action("search",c.t("Inspect","Посмотреть"),move ||preview.update(|v|*v = !*v))}
            {move ||preview.get().then(||load(c,"get_revision",json!({"project_id":pid,(key):id,"revision":version}),move |v|{
                view!{<article>
                    {md(c,txt(&v["snapshot"],"body"))}
                    {(rev!=version).then(||icon_action("history",c.t("Restore version","Восстановить версию"),move ||c.change("restore_revision",json!({"project_id":pid,(key):id,"revision":version,"expected_revision":rev}))))}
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

/// Archived content remains in its original section, so the same permissions,
/// pagination and restore mechanics apply regardless of entry point.
pub fn trash_links(c: Ctx) -> AnyView {
    view!{
        <section class="stack archive-links">
            {(SHOW_DOCS_AND_DISCUSSIONS || SHOW_INBOX).then(||view!{<div class="line">
                <b>{c.t("Also in Trash","Также в корзине")}</b>
                {["docs","discussion","inbox"].into_iter().filter(|k|visible_section(k)).map(|k|view!{<a class="go" href=c.href(&format!("{k}/archived"))>{icon(k)}{label(c,k)}</a>}).collect_view()}
            </div>})}
            <small>{c.t("Find archived comments and attachments on the original item.","Ищите архивные комментарии и вложения в исходной записи.")}</small>
        </section>
    }.into_any()
}
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=tenPreviewBlob)]
    pub async fn preview_blob(blob: web_sys::Blob) -> JsValue;
    #[wasm_bindgen(js_namespace=window,js_name=tenPreviewAttachment)]
    async fn preview_attachment(url: String) -> JsValue;
}

pub fn extract_transfer_files(dt: &web_sys::DataTransfer) -> Vec<web_sys::File> {
    let mut out = Vec::new();
    let items = dt.items();
    for i in 0..items.length() {
        if let Some(item) = items.get(i)
            && item.kind() == "file"
            && let Ok(Some(file)) = item.get_as_file()
        {
            out.push(file);
        }
    }
    if out.is_empty()
        && let Some(list) = dt.files()
    {
        for i in 0..list.length() {
            if let Some(file) = list.get(i) {
                out.push(file);
            }
        }
    }
    out
}

pub fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn normalized_filename(file: &web_sys::File, seq: usize) -> String {
    let raw = file.name();
    let mime = file.type_();
    let ext = match mime.as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "bin",
    };
    let generic = raw.trim().is_empty() || raw.eq_ignore_ascii_case("image.png");
    let candidate = if generic && mime.starts_with("image/") {
        let stamp = (js_sys::Date::now() / 1000.0) as i64;
        format!("screenshot-{stamp}-{seq}.{ext}")
    } else if raw.trim().is_empty() {
        let stamp = (js_sys::Date::now() / 1000.0) as i64;
        format!("attachment-{stamp}-{seq}.{ext}")
    } else {
        raw
    };
    let clean: String = candidate
        .trim()
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '/' | '\\' | ':' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
        .take(200)
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        format!("attachment-{seq}.{ext}")
    } else {
        clean
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub async fn upload_files(
    c: Ctx,
    pid: i64,
    key: &'static str,
    id: i64,
    files: Vec<web_sys::File>,
) -> (usize, usize) {
    let csrf = c.me.with_untracked(|m| txt(m, "csrf"));
    let mut ok_count = 0usize;
    let mut err_count = 0usize;
    for (idx, file) in files.into_iter().enumerate() {
        let safe_name = normalized_filename(&file, idx + 1);
        let name = js_sys::encode_uri_component(&safe_name)
            .as_string()
            .unwrap_or_default();
        let path = format!("/api/v1/attachments?project_id={pid}&{key}={id}&filename={name}");
        let req = gloo_net::http::Request::post(&path)
            .header("X-CSRF-Token", &csrf)
            .body(file);
        let ok = match req {
            Ok(r) => r.send().await.is_ok_and(|r| r.ok()),
            Err(_) => false,
        };
        if ok {
            ok_count += 1;
        } else {
            err_count += 1;
        }
    }
    (ok_count, err_count)
}

fn attachment_thumb(file_id: i64, filename: String) -> AnyView {
    if !is_image_name(&filename) {
        return ().into_any();
    }
    let src = RwSignal::new(String::new());
    let url = format!("/api/v1/attachments/{file_id}");
    spawn_local(async move {
        if let Some(data) = preview_attachment(url).await.as_string()
            && !data.is_empty()
            && !src.is_disposed()
        {
            src.set(data);
        }
    });
    (move || {
        let data = src.get();
        (!data.is_empty()).then(|| {
            view! {<a class="attachment-thumb-link" download href=format!("/api/v1/attachments/{file_id}")>
                <img class="attachment-thumb" src=data alt=filename.clone()/>
            </a>}
        })
    })
    .into_any()
}

pub fn attachments(c: Ctx, key: &'static str, id: i64) -> AnyView {
    let pid = c.pid();
    let archived = RwSignal::new(false);
    let drag_over = RwSignal::new(false);
    let open = RwSignal::new(false);
    let auto_opened = RwSignal::new(false);
    let count = RwSignal::new(0usize);
    let do_upload = move |files: Vec<web_sys::File>| {
        if files.is_empty() || c.busy.get_untracked() {
            return;
        }
        c.busy.set(true);
        spawn_local(async move {
            let (ok, failed) = upload_files(c, pid, key, id, files).await;
            c.busy.set(false);
            if failed > 0 {
                c.error.set(
                    c.t(
                        "Upload failed. Check size and access.",
                        "Не удалось загрузить. Проверьте размер и права доступа.",
                    )
                    .into(),
                );
            }
            if ok > 0 {
                c.refresh();
            }
        });
    };
    view!{<details class="panel files" open=move || open.get() on:toggle=move |e: web_sys::Event| {
        if let Some(el) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            open.set(el.has_attribute("open"));
        }
    }><summary>{icon("attachment")}{c.t("Attachments","Вложения")}{move || {
        let n = count.get();
        (n > 0).then(|| view!{<Badge>{n}</Badge>})
    }}</summary><div class="stack">
        {icon_action("archive",c.t("Show/hide archived","Показать/скрыть архив"),move ||archived.update(|v|*v = !*v))}
        {move ||{
            let trash=archived.get();
            paged(c,"list_attachments",json!({"project_id":pid,(key):id,"archived":trash}),move |v|{
                let list = items(v);
                if !trash {
                    count.set(list.len());
                    if !list.is_empty() && !auto_opened.get_untracked() {
                        auto_opened.set(true);
                        open.set(true);
                    }
                }
                list.iter().map(|a|{
            let file=num(a,"id");let rev=num(a,"revision");
            let filename = txt(a, "filename");
            let size = format_size(num(a, "size").max(0) as u64);
            view!{<div class="attachment-item stack tight">
                {(!trash).then(||attachment_thumb(file, filename.clone()))}
                <div class="spread">
                    {if trash{view!{<span>{filename}</span>}.into_any()}else{view!{<a download href=format!("/api/v1/attachments/{file}")>{filename}</a>}.into_any()}}
                    <small>{size}</small>
                    {icon_action(if trash{"history"}else{"archive"},if trash{c.t("Restore","Восстановить")}else{c.t("Archive","В архив")},move ||c.change(if trash{"restore_attachment"}else{"archive_attachment"},json!({"project_id":pid,"attachment_id":file,"expected_revision":rev})))}
                </div>
            </div>}
        }).collect_view().into_any()})}}
        <form class="stack dropzone" class:over=move || drag_over.get()
            on:dragover=move |e: web_sys::DragEvent| {
                if e.data_transfer().is_some() {
                    e.prevent_default();
                    drag_over.set(true);
                }
            }
            on:dragleave=move |_| drag_over.set(false)
            on:drop=move |e: web_sys::DragEvent| {
                e.prevent_default();
                drag_over.set(false);
                if let Some(dt) = e.data_transfer() {
                    let files = extract_transfer_files(&dt);
                    if !files.is_empty() {
                        e.stop_propagation();
                        do_upload(files);
                    }
                }
            }
            on:paste=move |e: web_sys::ClipboardEvent| {
                if let Some(dt) = e.clipboard_data() {
                    let files = extract_transfer_files(&dt);
                    if !files.is_empty() {
                        e.prevent_default();
                        e.stop_propagation();
                        do_upload(files);
                    }
                }
            }
            on:submit=move |e|{
                e.prevent_default();
                let form_el = e.target().unwrap().unchecked_into::<HtmlFormElement>();
                if let Ok(Some(input)) = form_el.query_selector("input[type=file]")
                    && let Ok(input) = input.dyn_into::<web_sys::HtmlInputElement>()
                    && let Some(list) = input.files()
                {
                    let files: Vec<web_sys::File> = (0..list.length()).filter_map(|i| list.get(i)).collect();
                    input.set_value("");
                    do_upload(files);
                }
            }>
            <small class="dropzone-hint">{c.t("Drop screenshots or files here, paste with Ctrl+V, or choose files","Перетащите скриншоты или файлы, вставьте через Ctrl+V или выберите файлы")}</small>
            <input class="ak-input" name="file" aria-label=c.t("Choose file","Выбрать файл") type="file" multiple required/>
            {icon_submit(c,"upload",c.t("Upload file","Загрузить файл"))}
        </form>
    </div></details>}.into_any()
}
