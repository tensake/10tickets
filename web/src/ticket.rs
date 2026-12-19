use super::*;
pub use claims::lease;
pub fn request(c: Ctx, id: i64, rev: i64, mut body: V) -> V {
    if c.pid() > 0 {
        body["project_id"] = c.pid().into();
    }
    body["ticket_id"] = id.into();
    body["expected_revision"] = rev.into();
    if let Some(token) = lease(c, "ticket", id) {
        body["claim_id"] = token.into();
    }
    body
}
pub fn change(c: Ctx, op: &'static str, id: i64, rev: i64, body: V) {
    c.change(op, request(c, id, rev, body));
}

pub fn lease_buttons(c: Ctx, t: &V, kind: &'static str) -> AnyView {
    let id = num(t, "id");
    let inbox = kind == "inbox";
    let active = t["claim"].is_object() && !yes(&t["claim"], "stale");
    let ours = claims::owns(c, kind, t);
    if !ours {
        claims::forget(c, kind, id);
    }
    let cmd = move |op: &'static str, takeover: bool| {
        let mut body = json!({"project_id":c.pid(),"takeover":takeover});
        body[format!("{kind}_id")] = id.into();
        if ours {
            body["claim_id"] = json!(lease(c, kind, id));
        }
        c.change(op, body);
    };
    view!{<div class="line">
        {board::claim(c,t)}
        {active.then(||view!{<small>{c.t("Expires ","До ")}{timestamp(&t["claim"]["expires_at"])}</small>})}
        {if ours{
            view!{
                {(!inbox).then(||icon_action("history",c.t("Renew","Продлить"),move ||cmd("renew_claim",false)))}
                {icon_action("release",c.t("Release","Освободить"),move ||cmd(if inbox{"release_inbox_item"}else{"release_ticket"},false))}
            }.into_any()
        }else if active && c.admin(){
            icon_action("claimed",c.t("Take over","Перехватить"),move ||if window().confirm_with_message(c.t("Replace the existing claim?","Заменить действующую бронь?")).unwrap_or(false){cmd(if inbox{"claim_inbox_item"}else{"claim_ticket"},true)})
        }else if !active && (inbox || (t["availability_reason"]!="blocked" && matches!(t["category"].as_str(),Some("ready"|"active"|"review")))){
            icon_action("claimed",c.t("Claim","Взять в работу"),move ||cmd(if inbox{"claim_inbox_item"}else{"claim_ticket"},false))
        }else{().into_any()}}
    </div>}.into_any()
}

fn due_date(t: &V) -> String {
    let Some(ts) = t["due_at"].as_i64() else {
        return String::new();
    };
    let d = js_sys::Date::new(&JsValue::from_f64(ts as f64 * 1000.));
    format!(
        "{:04}-{:02}-{:02}",
        d.get_utc_full_year(),
        d.get_utc_month() + 1,
        d.get_utc_date()
    )
}
pub fn due(f: &FormData) -> Option<i64> {
    let ts = js_sys::Date::parse(&val(f, "due_at"));
    if ts.is_finite() {
        Some((ts / 1000.) as i64)
    } else {
        None
    }
}
// The perforation and printed stub echo the sign-in ticket. The real
// project key or ticket number stays selectable on every screen size.
fn stub(key: String) -> AnyView {
    view! {<div class="ticket-stub">
        <span class="stock-mark" aria-hidden="true">"10"<i>"/ T"</i></span>
        <code>{key}</code>
        <span class="barcode" aria-hidden="true"></span>
    </div>}
    .into_any()
}

pub fn new_ticket(c: Ctx) -> AnyView {
    view! {<div class="ticket-page create-ticket">
        <div class="ticket-actions">{back(c)}</div>
        <article class="panel ticket-summary">
            {stub(c.project_name(c.pid()))}
            <h2 class="ticket-title">{c.t("New ticket","Новая задача")}</h2>
            {editor(c,V::Null,RwSignal::new(true))}
        </article>
    </div>}
    .into_any()
}

fn editor(c: Ctx, t: V, editing: RwSignal<bool>) -> AnyView {
    let pid = c.pid();
    load(
        c,
        "get_project_context",
        json!({"project_id":pid,"fields":["types","states","milestones"]}),
        move |ctx| {
            let data = t.clone();
            load(
                c,
                "list_members",
                json!({"workspace_id":c.work.get_untracked()}),
                move |members| edit_form(c, &data, &ctx, &members, editing),
            )
        },
    )
}
#[derive(Clone)]
struct PendingFile {
    id: u64,
    name: String,
    size: u64,
    preview: RwSignal<String>,
    file: send_wrapper::SendWrapper<web_sys::File>,
}

fn queue_files(
    pending: RwSignal<Vec<PendingFile>>,
    next_id: RwSignal<u64>,
    files: Vec<web_sys::File>,
) {
    for file in files {
        let fid = next_id.get_untracked().wrapping_add(1);
        next_id.set(fid);
        let name = records::normalized_filename(&file, fid as usize);
        let size = file.size().max(0.0) as u64;
        let preview = RwSignal::new(String::new());
        if file.type_().starts_with("image/") || records::is_image_name(&name) {
            let blob: web_sys::Blob = file.clone().into();
            spawn_local(async move {
                if let Some(data) = records::preview_blob(blob).await.as_string()
                    && !data.is_empty()
                    && !preview.is_disposed()
                {
                    preview.set(data);
                }
            });
        }
        pending.update(|list| {
            if list.len() < 16 {
                list.push(PendingFile {
                    id: fid,
                    name,
                    size,
                    preview,
                    file: send_wrapper::SendWrapper::new(file),
                });
            }
        });
    }
}

fn edit_form(c: Ctx, t: &V, ctx: &V, members: &V, editing: RwSignal<bool>) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let new = id == 0;
    // Keep old Idea tickets editable without offering a second place to
    // create proposals with different visibility.
    let mut types = board::choices(c, ctx, "types");
    if t["type"] != "Idea" {
        types.retain(|(key, _)| key != "Idea");
    }
    let mut statuses = board::choices(c, ctx, "states");
    let mut status = txt(t, "status");
    if new {
        status = c.filter.with_untracked(|f| txt(f, "new"));
        if status.is_empty() {
            status = rows(ctx, "states")
                .iter()
                .find(|s| yes(s, "initial"))
                .map(|s| txt(s, "name"))
                .unwrap_or_default();
        }
    } else {
        statuses
            .retain(|(k, _)| *k == status || rows(t, "allowed_transitions").iter().any(|v| v == k));
    }
    let mut users = pairs(&[("", c.t("Unassigned", "Не назначено"))]);
    users.extend(
        items(members)
            .iter()
            .map(|m| (txt(m, "id"), txt(m, "username"))),
    );
    let mut milestones = pairs(&[("", c.t("No milestone", "Без этапа"))]);
    milestones.extend(
        rows(ctx, "milestones")
            .iter()
            .map(|m| (txt(m, "id"), txt(m, "name"))),
    );
    if !new {
        request_animation_frame(|| {
            if let Some(input) = document()
                .get_element_by_id("ticket-title-input")
                .and_then(|el| el.dyn_into::<web_sys::HtmlInputElement>().ok())
            {
                let _ = input.focus();
                let end = input.value().encode_utf16().count() as u32;
                let _ = input.set_selection_range(end, end);
            }
        });
        // Preserve existing selections even if they are beyond the first page.
        for (choices, key) in [
            (&mut users, "assignee_id"),
            (&mut milestones, "milestone_id"),
        ] {
            let value = txt(t, key);
            if !choices.iter().any(|(id, _)| id == &value) {
                choices.push((value.clone(), format!("#{value}")));
            }
        }
    }
    let title = txt(t, "title");
    let original = t.clone();
    let description = RwSignal::new(txt(t, "description"));
    let criteria = rows(t, "criteria");
    let pending_files = RwSignal::new(Vec::<PendingFile>::new());
    let next_file_id = RwSignal::new(0u64);
    let drop_over = RwSignal::new(false);
    let pid = c.pid();
    view!{
        <form class="stack ticket-form" class:drop-active=move || new && drop_over.get() id=if new{"new-ticket"}else{"edit-ticket"}
            on:dragover=move |e: web_sys::DragEvent| {
                if new && e.data_transfer().is_some() {
                    e.prevent_default();
                    drop_over.set(true);
                }
            }
            on:dragleave=move |_| {
                if new {
                    drop_over.set(false);
                }
            }
            on:drop=move |e: web_sys::DragEvent| {
                if new {
                    e.prevent_default();
                    drop_over.set(false);
                    if let Some(dt) = e.data_transfer() {
                        let files = records::extract_transfer_files(&dt);
                        if !files.is_empty() {
                            queue_files(pending_files, next_file_id, files);
                        }
                    }
                }
            }
            on:paste=move |e: web_sys::ClipboardEvent| {
                if new && let Some(dt) = e.clipboard_data() {
                    let files = records::extract_transfer_files(&dt);
                    if !files.is_empty() {
                        e.prevent_default();
                        queue_files(pending_files, next_file_id, files);
                    }
                }
            }
            on:submit=move |e|{
            let f=form(e);
            let mut values=rows(&original,"criteria");
            for (i,v) in values.iter_mut().enumerate(){
                if f.has(&format!("remove-{i}")){*v=V::Null;continue;}
                v["met"]=f.has(&format!("met-{i}")).into();
                v["evidence"]=val(&f,&format!("proof-{i}")).into();
            }
            values.retain(|v|!v.is_null());
            values.extend(split(&f,"criteria",'\n').into_iter().map(V::String));
            let mut v=json!({"project_id":pid,"title":val(&f,"title"),"description":val(&f,"description"),"type":val(&f,"type"),"status":val(&f,"status"),
                "priority":int(&f,"priority"),"assignee_id":int(&f,"assignee_id"),"estimate":int(&f,"estimate"),"parent_id":int(&f,"parent_id"),
                "labels":split(&f,"labels",','),"links":split(&f,"links",'\n'),"milestone_id":int(&f,"milestone_id"),"due_at":due(&f),"criteria":values});
            if val(&f,"due_at")==due_date(&original){v["due_at"]=original["due_at"].clone();}
            if new{
                let queued: Vec<web_sys::File> = pending_files
                    .with_untracked(|list| list.iter().map(|item| (*item.file).clone()).collect());
                c.submit("create_ticket",v,move |ticket|{
                    let tid = num(&ticket, "id");
                    c.filter.update(|f|f["new"]=V::Null);
                    if queued.is_empty() {
                        c.go(&format!("ticket/{tid}"));
                    } else {
                        c.busy.set(true);
                        spawn_local(async move {
                            let (_, failed) = records::upload_files(c, pid, "ticket_id", tid, queued).await;
                            c.busy.set(false);
                            if failed > 0 {
                                c.error.set(c.t("Ticket created, but some attachments failed to upload.", "Задача создана, но часть вложений не удалось загрузить.").into());
                            }
                            c.go(&format!("ticket/{tid}"));
                        });
                    }
                });
            }else{
                c.submit("update_ticket",request(c,id,rev,v),move |_|{
                    editing.try_set(false);
                    c.refresh();
                });
            }
        }>
            <Field label=c.t("Title","Название")><input id="ticket-title-input" name="title" class="ak-input" required value=title/></Field>
            <Field label=c.t("Description · Markdown","Описание · Markdown")>
                <textarea name="description" class="ak-input" rows="6" prop:value=move ||description.get() on:input=move |e|description.set(event_target_value(&e))></textarea>
            </Field>
            <div class="line">
                <details><summary>{c.t("Preview","Предпросмотр")}</summary>{move ||md(c,description.get())}</details>
                {new.then(||library::saved(c,Some(description)))}
            </div>
            {new.then(||view!{
                <div class="stack tight dropzone create-dropzone" class:over=move || drop_over.get()>
                    <div class="spread">
                        <span class="dropzone-label">{icon("attachment")}{c.t("Screenshots & attachments","Скриншоты и вложения")}</span>
                        <label class="inline-action pick-files">
                            <input type="file" multiple accept="image/*,*/*" aria-label=c.t("Add screenshots or files","Добавить скриншоты или файлы")
                                on:change=move |e| {
                                    let el = event_target::<web_sys::HtmlInputElement>(&e);
                                    if let Some(list) = el.files() {
                                        let files: Vec<web_sys::File> = (0..list.length()).filter_map(|i| list.get(i)).collect();
                                        queue_files(pending_files, next_file_id, files);
                                    }
                                    el.set_value("");
                                }/>
                            {icon("upload")}{c.t("Choose files","Выбрать файлы")}
                        </label>
                    </div>
                    <small class="dropzone-hint">{c.t("Drag and drop screenshots or files here, or paste from clipboard (Ctrl+V).","Перетащите скриншоты или файлы сюда либо вставьте из буфера обмена (Ctrl+V).")}</small>
                    {move || {
                        let items = pending_files.get();
                        (!items.is_empty()).then(|| view!{
                            <div class="pending-files">
                                {items.into_iter().map(|item| {
                                    let fid = item.id;
                                    let preview = item.preview;
                                    let fname = item.name.clone();
                                    let fsize = records::format_size(item.size);
                                    view! {
                                        <div class="pending-file">
                                            {move || {
                                                let src = preview.get();
                                                (!src.is_empty()).then(|| view!{<img class="attachment-thumb" src=src alt=fname.clone()/>})
                                            }}
                                            <div class="pending-file-meta">
                                                <span class="pending-file-name">{item.name}</span>
                                                <small>{fsize}</small>
                                            </div>
                                            <button type="button" class="remove-pending" aria-label=c.t("Remove","Удалить") on:click=move |_| {
                                                pending_files.update(|list| list.retain(|f| f.id != fid));
                                            }>{icon("close")}</button>
                                        </div>
                                    }
                                }).collect_view()}
                            </div>
                        })
                    }}
                </div>
            })}
            <div class="duo">
                {pick("type",c.t("Type","Тип"),types,if new{"Task".into()}else{txt(t,"type")})}
                {pick("status",c.t("Status","Статус"),statuses,status)}
                {pick("priority",c.t("Priority","Приоритет"),board::priorities(c),if new{"2".into()}else{txt(t,"priority")})}
                {pick("assignee_id",c.t("Assignee","Исполнитель"),users,txt(t,"assignee_id"))}
            </div>
            <details open=!criteria.is_empty()>
                <summary>{c.t("Acceptance criteria","Критерии приёмки")}</summary>
                {criteria.iter().enumerate().map(|(i,crit)|view!{
                    <div class="criterion">
                        <Checkbox name=format!("met-{i}").to_string() checked=yes(crit,"met") label=txt(crit,"text")/>
                        <input class="ak-input" name=format!("proof-{i}") placeholder=c.t("Evidence","Подтверждение") aria-label=c.t("Evidence","Подтверждение") value=txt(crit,"evidence")/>
                        <Checkbox name=format!("remove-{i}").to_string() label=c.t("Remove","Удалить")/>
                    </div>
                }).collect_view()}
                {area("criteria",c.t("New criteria, one per line","Новые критерии по одному на строку"),"",3,false)}
            </details>
            <details><summary>{c.t("Labels, dates, parent and links","Метки, сроки, родитель и ссылки")}</summary>
                <div class="stack">
                    {input("labels",c.t("Labels, comma separated","Метки через запятую"),strings(t,"labels",", "),false)}
                    <div class="duo">
                        {pick("milestone_id",c.t("Milestone","Этап"),milestones,txt(t,"milestone_id"))}
                        {let value=due_date(t);view!{<Field label=c.t("Due date · UTC","Срок · UTC")><input name="due_at" class="ak-input" type="date" value=value/></Field>}}
                        {chooser::reference(c,"parent_id",c.t("Parent ticket","Родительская задача"),num(t,"parent_id"),id,false)}
                        {let value=txt(t,"estimate");view!{<Field label=c.t("Estimate · min","Оценка · мин")><input name="estimate" class="ak-input" type="number" min="0" value=value/></Field>}}
                    </div>
                    {area("links",c.t("Links, one per line","Ссылки по одной на строку"),strings(t,"links","\n"),3,false)}
                </div>
            </details>
            <div class="line">{icon_submit(c,if new{"plus"}else{"check"},if new{c.t("Create ticket","Создать задачу")}else{c.t("Confirm","Подтвердить")})}
                {if new{back(c)}else{icon_action("close",c.t("Cancel","Отмена"),move ||{
                    editing.set(false);
                    cancel_edit(c,"edit-ticket-button");
                })}}
            </div>
        </form>
    }.into_any()
}
fn back(c: Ctx) -> AnyView {
    let page = c.list_return.with_untracked(|r| {
        r.as_ref().map(|(route, _, _)| {
            let suffix = if route.tab.is_empty() {
                String::new()
            } else {
                format!("/{}", route.tab)
            };
            format!("#/{}/{}{suffix}", route.project, route.page)
        })
    });
    let text = if page.is_some() {
        c.t("Back to list", "К списку")
    } else {
        c.t("Back to tickets", "К задачам")
    };
    view! {<a href=page.unwrap_or_else(||c.href("tickets"))>{icon("back")}{text}</a>}.into_any()
}
fn overview(c: Ctx, t: &V) -> AnyView {
    let criteria = rows(t, "criteria");
    let met = criteria.iter().filter(|r| yes(r, "met")).count();
    let description = txt(t, "description");
    let links = rows(t, "links");
    view!{
        <div class="stack ticket-copy">
            <div>
                <h2 class="ticket-title">{txt(t,"title")}</h2>
                <div class="line byline">{actor(t)}<time>{timestamp(&t["created_at"])}</time></div>
            </div>
            {if description.trim().is_empty() {
                view!{<small>{c.t("No description yet.","Описание пока не добавлено.")}</small>}.into_any()
            }else{md(c,description)}}
            {(!criteria.is_empty()).then(||view!{
                <div class="stack criteria">
                    <div class="spread"><h3>{c.t("Acceptance criteria","Критерии приёмки")}</h3>
                        <Badge tone=if met==criteria.len(){Tone::Success}else{Tone::Neutral}>{format!("{met} / {}",criteria.len())}</Badge>
                    </div>
                    {criteria.iter().map(|v|view!{<div>
                        <Checkbox disabled=true checked=yes(v,"met") label=txt(v,"text")/>
                        <small>{txt(v,"evidence")}</small>
                    </div>}).collect_view()}
                </div>
            })}
            {(!links.is_empty()).then(||view!{<div class="stack tight">
                {links.iter().filter_map(V::as_str).map(|s|if s.starts_with("https://")||s.starts_with("http://"){
                    view!{<a href=s.to_string() rel="noreferrer" target="_blank">{icon("link")}{s.to_string()}</a>}.into_any()
                }else{view!{<span>{s.to_string()}</span>}.into_any()}).collect_view()}
            </div>})}
        </div>
    }.into_any()
}

fn properties(c: Ctx, t: &V) -> AnyView {
    let assignee = if let Some(uid) = t["assignee_id"].as_i64() {
        load(
            c,
            "list_members",
            json!({"workspace_id":c.work.get_untracked(),"cursor":uid-1,"limit":1}),
            move |v| {
                let person = &v["items"][0];
                if num(person, "id") == uid {
                    view!{<span class="actor">{profile_avatar(person)}{txt(person,"username")}</span>}.into_any()
                } else {
                    format!("#{uid}").into_any()
                }
            },
        )
    } else {
        c.t("Unassigned", "Не назначено").into_any()
    };
    let labels = rows(t, "labels");
    view!{
        <section class="panel stack properties">
            <h2>{icon("list")}{c.t("Details","Сведения")}</h2>
            <dl>
                <div><dt>{c.t("Priority","Приоритет")}</dt><dd>{board::priority(c,t)}</dd></div>
                <div><dt>{c.t("Assignee","Исполнитель")}</dt><dd>{assignee}</dd></div>
                {t["due_at"].as_i64().map(|_|view!{<div><dt>{c.t("Due date","Срок")}</dt><dd>{due_date(t)}</dd></div>})}
                {t["estimate"].as_i64().map(|n|view!{<div><dt>{c.t("Estimate · min","Оценка · мин")}</dt><dd>{n}</dd></div>})}
                {t["milestone_id"].as_i64().map(|mid|view!{<div><dt>{c.t("Milestone","Этап")}</dt><dd>
                    {load(c,"get_project_context",json!({"project_id":c.pid(),"fields":["milestones"]}),move |v|{
                        rows(&v,"milestones").iter().find(|m|num(m,"id")==mid).map(|m|txt(m,"name")).unwrap_or_else(||format!("#{mid}")).into_any()
                    })}
                </dd></div>})}
                <div><dt>{c.t("Updated","Обновление")}</dt><dd>{timestamp(&t["updated_at"])}</dd></div>
            </dl>
            {(!labels.is_empty()).then(||view!{<div class="line">{labels.iter().filter_map(V::as_str).map(|s|{
                let name=s.to_string();view!{<Badge tone=Tone::Info>{name}</Badge>}
            }).collect_view()}</div>})}
        </section>
    }.into_any()
}

pub fn detail(c: Ctx, id: i64) -> AnyView {
    let pid = c.pid();
    load(
        c,
        "get_ticket",
        json!({"project_id":pid,"ticket_id":id}),
        move |t| {
            let rev = num(&t, "revision");
            let archived = yes(&t, "archived");
            let claim = claims::owns(c, "ticket", &t);
            let editing = RwSignal::new(false);
            let data = t.clone();
            let reports = rows(&t, "reports");
            let ticket_type = label(c, &txt(&t, "type"));
            let page_drop = RwSignal::new(false);
            let upload_status = RwSignal::new(String::new());
            let attach_now = move |files: Vec<web_sys::File>| {
                if archived || files.is_empty() || c.busy.get_untracked() {
                    return;
                }
                c.busy.set(true);
                upload_status.set(c.t("Uploading attachments…", "Загрузка вложений…").into());
                spawn_local(async move {
                    let (ok, failed) = records::upload_files(c, pid, "ticket_id", id, files).await;
                    c.busy.set(false);
                    if !upload_status.is_disposed() {
                        upload_status.set(String::new());
                    }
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
            view!{
            <div class="ticket-page" class:drop-active=move || !archived && page_drop.get()
                on:dragover=move |e: web_sys::DragEvent| {
                    if !archived && e.data_transfer().is_some() {
                        e.prevent_default();
                        page_drop.set(true);
                    }
                }
                on:dragleave=move |e: web_sys::DragEvent| {
                    if e.related_target().is_none() {
                        page_drop.set(false);
                    }
                }
                on:drop=move |e: web_sys::DragEvent| {
                    if !archived {
                        e.prevent_default();
                        page_drop.set(false);
                        if let Some(dt) = e.data_transfer() {
                            let files = records::extract_transfer_files(&dt);
                            if !files.is_empty() {
                                attach_now(files);
                            }
                        }
                    }
                }
                on:paste=move |e: web_sys::ClipboardEvent| {
                    if !archived && let Some(dt) = e.clipboard_data() {
                        let files = records::extract_transfer_files(&dt);
                        if !files.is_empty() {
                            e.prevent_default();
                            attach_now(files);
                        }
                    }
                }>
                {move || (!archived && page_drop.get()).then(||view!{
                    <div class="ticket-drop-banner">{icon("upload")}{c.t("Drop screenshots or files to attach to this ticket","Перетащите скриншоты или файлы, чтобы прикрепить к задаче")}</div>
                })}
                {move || {
                    let status = upload_status.get();
                    (!status.is_empty()).then(||view!{<div class="sync" role="status">{status}</div>})
                }}
                <div class="spread ticket-actions">
                    {back(c)}
                    {if archived{
                        icon_action("history",c.t("Restore ticket","Восстановить задачу"),move ||change(c,"restore_ticket",id,rev,json!({})))
                    }else{
                        view!{<div class="line" hidden=move ||editing.get()>
                            <button type="button" class="archive-ticket" on:click=move |_|change(c,"archive_ticket",id,rev,json!({}))>{icon("archive")}{c.t("Archive","В архив")}</button>
                            <button type="button" id="edit-ticket-button" class="primary" on:click=move |_| editing.set(true)>{icon("edit")}{c.t("Edit ticket","Изменить задачу")}</button>
                        </div>}.into_any()
                    }}
                </div>
                <div class="ticket-layout">
                    <div class="stack ticket-main">
                        <article class="panel stack ticket-summary">
                            {stub(txt(&t,"key"))}
                            <div class="spread">
                                <div class="line ticket-meta">
                                    {board::status(c,&t)}<Badge>{ticket_type}</Badge>
                                    {archived.then(||view!{<Badge tone=Tone::Warning>{label(c,"archived")}</Badge>})}
                                </div>
                                {move ||editing.get().then(||view!{
                                    <div class="line">
                                        <button type="submit" form="edit-ticket" class="primary" disabled=move ||c.busy.get()>{icon("check")}{c.t("Confirm","Подтвердить")}</button>
                                        {icon_action("close",c.t("Cancel","Отмена"),move ||{
                                            editing.set(false);cancel_edit(c,"edit-ticket-button");
                                        })}
                                    </div>
                                })}
                            </div>
                            {move ||if editing.get(){editor(c,data.clone(),editing)}else{overview(c,&data)}}
                            {(!archived).then(||view!{<div class="ticket-lease" hidden=move ||editing.get()>{lease_buttons(c,&t,"ticket")}</div>})}
                        </article>
                        {records::comments(c,"ticket_id",id)}
                    </div>
                    <div class="stack ticket-side">
                        {properties(c,&t)}
                        {github_panel(c,&t)}
                        {relations(c,&t)}
                        {records::attachments(c,"ticket_id",id)}
                        <details class="panel" open=claim || !reports.is_empty()>
                            <summary>{icon("flag")}{c.t("Reports & handoffs","Отчёты и передача")}</summary>
                            <div class="stack">
                                {reports.iter().map(|r|view!{<article>
                                    {actor(r)}<small>{event_time(r)}</small>{md(c,txt(r,"text"))}<p>{txt(r,"evidence")}</p><p>{txt(r,"next_steps")}</p>
                                </article>}).collect_view()}
                                {if claim{report(c,id,rev)}else if reports.is_empty(){view!{<small>{c.t("Claim a ready ticket to record progress.","Возьмите доступную задачу для отчёта.")}</small>}.into_any()}else{().into_any()}}
                            </div>
                        </details>
                        {history_panel(c, pid, id, rev)}
                    </div>
                </div>
            </div>
        }.into_any()
        },
    )
}
fn priority_name(c: Ctx, v: &V) -> String {
    let n = num(v, "priority").clamp(0, 4) as usize;
    board::priorities(c)[n].1.clone()
}

fn history_diffs(c: Ctx, snap: &V, prev: Option<&V>) -> Vec<(String, String)> {
    let Some(old) = prev else {
        return vec![];
    };
    let mut diffs = Vec::new();
    if txt(old, "status") != txt(snap, "status") {
        diffs.push((
            c.t("Status", "Статус").into(),
            format!(
                "{} → {}",
                label(c, &txt(old, "status")),
                label(c, &txt(snap, "status"))
            ),
        ));
    }
    if num(old, "priority") != num(snap, "priority") {
        diffs.push((
            c.t("Priority", "Приоритет").into(),
            format!("{} → {}", priority_name(c, old), priority_name(c, snap)),
        ));
    }
    if txt(old, "type") != txt(snap, "type") {
        diffs.push((
            c.t("Type", "Тип").into(),
            format!(
                "{} → {}",
                label(c, &txt(old, "type")),
                label(c, &txt(snap, "type"))
            ),
        ));
    }
    if txt(old, "title") != txt(snap, "title") {
        diffs.push((
            c.t("Title", "Название").into(),
            c.t("Updated", "Обновлено").into(),
        ));
    }
    if txt(old, "description") != txt(snap, "description") {
        diffs.push((
            c.t("Description", "Описание").into(),
            c.t("Updated", "Обновлено").into(),
        ));
    }
    if old["assignee_id"] != snap["assignee_id"] {
        let fmt = |v: &V| {
            v["assignee_id"]
                .as_i64()
                .map(|uid| format!("#{uid}"))
                .unwrap_or_else(|| c.t("Unassigned", "Не назначено").into())
        };
        diffs.push((
            c.t("Assignee", "Исполнитель").into(),
            format!("{} → {}", fmt(old), fmt(snap)),
        ));
    }
    if old["labels"] != snap["labels"] {
        let now_labels = strings(snap, "labels", ", ");
        diffs.push((
            c.t("Label", "Метки").into(),
            if now_labels.is_empty() {
                c.t("Cleared", "Очищено").into()
            } else {
                now_labels
            },
        ));
    }
    if old["due_at"] != snap["due_at"] {
        let before = due_date(old);
        let after = due_date(snap);
        diffs.push((
            c.t("Due date", "Срок").into(),
            format!(
                "{} → {}",
                if before.is_empty() { "—" } else { &before },
                if after.is_empty() { "—" } else { &after }
            ),
        ));
    }
    if old["estimate"] != snap["estimate"] {
        let fmt = |v: &V| {
            v["estimate"]
                .as_i64()
                .map(|m| format!("{m}m"))
                .unwrap_or_else(|| "—".into())
        };
        diffs.push((
            c.t("Estimate · min", "Оценка · мин").into(),
            format!("{} → {}", fmt(old), fmt(snap)),
        ));
    }
    if old["milestone_id"] != snap["milestone_id"] {
        diffs.push((
            c.t("Milestone", "Этап").into(),
            c.t("Updated", "Обновлено").into(),
        ));
    }
    if old["criteria"] != snap["criteria"] {
        diffs.push((
            c.t("Acceptance criteria", "Критерии приёмки").into(),
            c.t("Updated", "Обновлено").into(),
        ));
    }
    if old["links"] != snap["links"] || old["relations"] != snap["relations"] {
        diffs.push((
            c.t("Links", "Связи").into(),
            c.t("Updated", "Обновлено").into(),
        ));
    }
    diffs
}

fn history_panel(c: Ctx, pid: i64, id: i64, rev: i64) -> AnyView {
    view! {
        <details class="panel history-panel">
            <summary>{icon("history")}{c.t("History","История")}</summary>
            {load(c,"list_ticket_history",json!({"project_id":pid,"ticket_id":id,"limit":50}),move |h|{
                let entries = items(&h);
                if entries.is_empty() {
                    return empty(c, c.t("No changes yet.", "Изменений пока нет."));
                }
                view! {
                    <ol class="history-timeline">
                        {entries.iter().enumerate().map(|(i, r)|{
                            let version = num(r, "revision");
                            let is_current = version == rev;
                            let snap = &r["snapshot"];
                            let prev = entries.get(i + 1).map(|p| &p["snapshot"]);
                            let diffs = history_diffs(c, snap, prev);
                            let action_name = board::event_name(c, &txt(r, "action"));
                            let snap_title = txt(snap, "title");
                            let snap_desc = txt(snap, "description");
                            let snap_status = label(c, &txt(snap, "status"));
                            let snap_type = label(c, &txt(snap, "type"));
                            let snap_priority = priority_name(c, snap);
                            let when = timestamp(&r["created_at"]);
                            view! {
                                <li class="history-item" class:current=is_current>
                                    <details class="history-entry">
                                        <summary class="history-summary">
                                            <span class="history-head">
                                                <span class="history-rev">"v"{version}</span>
                                                <span class="history-action">{action_name}</span>
                                                {is_current.then(||view!{<Badge tone=Tone::Info>{c.t("Current","Текущая")}</Badge>})}
                                            </span>
                                            <span class="history-meta">
                                                {actor(r)}
                                                <time>{when}</time>
                                            </span>
                                        </summary>
                                        <div class="history-body stack tight">
                                            {(!diffs.is_empty()).then(||view!{
                                                <ul class="history-diffs">
                                                    {diffs.into_iter().map(|(field, change)|view!{
                                                        <li><span class="diff-field">{field}</span><span class="diff-val">{change}</span></li>
                                                    }).collect_view()}
                                                </ul>
                                            })}
                                            <div class="history-snapshot stack tight">
                                                <div class="line history-badges">
                                                    <Badge>{snap_status}</Badge>
                                                    <Badge>{snap_type}</Badge>
                                                    <Badge>{snap_priority}</Badge>
                                                </div>
                                                <strong class="history-title">{snap_title}</strong>
                                                {(!snap_desc.trim().is_empty()).then(||view!{
                                                    <div class="history-desc">{md(c, snap_desc)}</div>
                                                })}
                                            </div>
                                            {(!is_current).then(||view!{
                                                <div class="history-footer">
                                                    {icon_action("history",c.t("Restore this version","Восстановить версию"),move ||change(c,"restore_ticket",id,rev,json!({"revision":version})))}
                                                </div>
                                            })}
                                        </div>
                                    </details>
                                </li>
                            }
                        }).collect_view()}
                    </ol>
                }.into_any()
            })}
        </details>
    }.into_any()
}

fn event_time(v: &V) -> String {
    format!(" · {}", timestamp(&v["created_at"]))
}
fn parse_github_url(url: &str) -> Option<(&'static str, String, String)> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))?;
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 4 {
        return None;
    }
    let repo = format!("{}/{}", parts[0], parts[1]);
    let ref_part = parts[3].split(['?', '#']).next().unwrap_or("");
    if ref_part.is_empty() {
        return None;
    }
    match parts[2] {
        "pull" => Some(("pr", repo, format!("PR #{ref_part}"))),
        "issues" => Some(("issue", repo, format!("Issue #{ref_part}"))),
        "commit" => Some((
            "commit",
            repo,
            format!("Commit {}", &ref_part[..ref_part.len().min(7)]),
        )),
        _ => None,
    }
}

fn branch_slug(key: &str, title: &str) -> String {
    let mut slug = key.to_ascii_lowercase();
    let mut last_dash = false;
    let mut added = 0usize;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            if added == 0 {
                slug.push('-');
            }
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
            added += 1;
            if added >= 36 {
                break;
            }
        } else if !last_dash && added > 0 {
            slug.push('-');
            last_dash = true;
        }
    }
    slug.trim_end_matches('-').to_string()
}

fn github_panel(c: Ctx, t: &V) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let archived = yes(t, "archived");
    let key = txt(t, "key");
    let title = txt(t, "title");
    let branch = branch_slug(&key, &title);
    let existing_links: Vec<String> = rows(t, "links")
        .iter()
        .filter_map(V::as_str)
        .map(String::from)
        .collect();
    let gh_rows = rows(t, "github_links");
    // Merge structured webhook links with any manually added GitHub URLs in `links`.
    let mut entries: Vec<(String, String, String, String, String, String)> = gh_rows
        .iter()
        .map(|g| {
            let kind = txt(g, "kind");
            let ref_id = txt(g, "ref_id");
            let label_text = match kind.as_str() {
                "pr" => format!("PR #{ref_id}"),
                "issue" => format!("Issue #{ref_id}"),
                _ => format!("Commit {ref_id}"),
            };
            (
                label_text,
                txt(g, "repo"),
                txt(g, "title"),
                txt(g, "url"),
                txt(g, "state"),
                txt(g, "branch"),
            )
        })
        .collect();
    for url in &existing_links {
        if entries.iter().any(|(_, _, _, u, _, _)| u == url) {
            continue;
        }
        if let Some((_, repo, label_text)) = parse_github_url(url) {
            entries.push((
                label_text,
                repo,
                String::new(),
                url.clone(),
                String::new(),
                String::new(),
            ));
        }
    }
    let copied = RwSignal::new(false);
    let copy_branch = branch.clone();
    let pid = c.pid();
    let links_for_submit = existing_links.clone();
    view! {
        <section class="panel stack github-panel">
            <h2>{icon("github")}{c.t("GitHub","GitHub")}</h2>
            {if entries.is_empty() {
                view!{<small>{c.t("No pull requests or commits linked yet.","PR и коммиты пока не привязаны.")}</small>}.into_any()
            } else {
                view!{<div class="stack tight github-list">
                    {entries.into_iter().map(|(label_text, repo, item_title, url, state, br)| {
                        let tone = match state.as_str() {
                            "merged" => Tone::Success,
                            "open" => Tone::Info,
                            "closed" => Tone::Danger,
                            _ => Tone::Neutral,
                        };
                        let state_label = match state.as_str() {
                            "merged" => c.t("Merged", "Слит"),
                            "open" => c.t("Open", "Открыт"),
                            "draft" => c.t("Draft", "Черновик"),
                            "closed" => c.t("Closed", "Закрыт"),
                            "pushed" => c.t("Commit", "Коммит"),
                            _ => "",
                        };
                        view! {
                            <a class="github-item" href=url rel="noreferrer" target="_blank">
                                <span class="github-item-head">
                                    {icon("git-pr")}
                                    <strong>{label_text}</strong>
                                    {(!state_label.is_empty()).then(||view!{<Badge tone=tone>{state_label}</Badge>})}
                                </span>
                                {(!item_title.is_empty()).then(||view!{<span class="github-item-title">{item_title}</span>})}
                                <small>{repo}{(!br.is_empty()).then(||format!(" · {br}"))}</small>
                            </a>
                        }
                    }).collect_view()}
                </div>}.into_any()
            }}
            <div class="github-branch">
                <code title=c.t("Suggested branch name","Рекомендуемое имя ветки")>{branch}</code>
                <button type="button" class="copy-branch" aria-label=c.t("Copy branch name","Скопировать имя ветки") on:click=move |_| {
                    let clip = window().navigator().clipboard();
                    let _ = clip.write_text(&copy_branch);
                    copied.set(true);
                    set_timeout(move || { let _ = copied.try_set(false); }, std::time::Duration::from_secs(2));
                }>{move || if copied.get() { icon("check") } else { icon("copy") }}</button>
            </div>
            {(!archived).then(||view!{
                <details>
                    <summary>{icon("plus")}{c.t("Link PR or commit","Привязать PR или коммит")}</summary>
                    <form class="stack tight" on:submit=move |e|{
                        let f = form(e);
                        let raw = val(&f, "gh_url").trim().to_string();
                        if raw.is_empty() { return; }
                        let mut next_links = links_for_submit.clone();
                        let pid_now = pid;
                        spawn_local(async move {
                            let resolved = if let Some(num_str) = raw.strip_prefix('#').filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
                                match c.call("get_project_context", json!({"project_id": pid_now, "fields": ["repository"]})).await {
                                    Ok(ctx) => {
                                        let repo = txt(&ctx, "repository").trim_end_matches('/').trim_end_matches(".git").to_string();
                                        if repo.starts_with("https://github.com/") || repo.starts_with("http://github.com/") {
                                            format!("{repo}/pull/{num_str}")
                                        } else {
                                            c.error.set(c.t("Set a GitHub repository URL in Project Settings or paste the full PR URL.", "Укажите GitHub-репозиторий в настройках проекта или вставьте полный URL PR.").into());
                                            return;
                                        }
                                    }
                                    Err(err) => { c.error.set(err); return; }
                                }
                            } else {
                                raw
                            };
                            if !next_links.contains(&resolved) {
                                next_links.push(resolved);
                            }
                            change(c, "update_ticket", id, rev, json!({"links": next_links}));
                        });
                    }>
                        <input class="ak-input" name="gh_url" placeholder=c.t("https://github.com/…/pull/12 or #12","https://github.com/…/pull/12 или #12") aria-label=c.t("GitHub PR or commit URL","URL PR или коммита GitHub") required/>
                        {icon_submit(c, "link", c.t("Link to ticket","Привязать к задаче"))}
                    </form>
                </details>
            })}
        </section>
    }.into_any()
}

fn relations(c: Ctx, t: &V) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let relations = [
        ("blocked_by", c.t("Blocked by", "Зависит от")),
        ("related", c.t("Related", "Связано")),
        ("duplicate", c.t("Duplicate", "Дубликат")),
    ];
    view!{<section class="stack panel ticket-links">
        <h2>{icon("link")}{c.t("Links","Связи")}</h2>
        {t["parent_id"].as_i64().map(|id|view!{<a href=c.href(&format!("ticket/{id}"))>{c.t("Parent","Родитель")}" #"{id}</a>})}
        {relations.into_iter().chain([("blocks",c.t("Blocks","Блокирует")),("children",c.t("Child","Подзадача")),("source_ids",c.t("Source","Источник"))]).filter(|(kind,_)|SHOW_INBOX || *kind!="source_ids").flat_map(|(kind,name)|rows(t,kind).into_iter().map(move |other|{
            let dst=if kind=="source_ids"{"entry"}else{"ticket"};
            view!{<div class="spread"><a href=c.href(&format!("{dst}/{other}"))>{name}" #"{other.to_string()}</a>
                {relations.iter().any(|(k,_)|*k==kind).then(||icon_action("close",c.t("Unlink","Разорвать связь"),move ||change(c,"link_tickets",id,rev,json!({"other_id":other,"kind":kind,"remove":true}))))}
            </div>}
        })).collect_view()}
        <details><summary>{icon("plus")}{c.t("Add link","Связать")}</summary>
        <form class="stack" on:submit=move |e|{let f=form(e);change(c,"link_tickets",id,rev,json!({"other_id":int(&f,"other_id"),"kind":val(&f,"kind")}));}>
            <div class="duo">
                {pick("kind",c.t("Relation","Связь"),pairs(&relations),String::new())}
                {chooser::reference(c,"other_id",c.t("Ticket","Задача"),0,id,false)}
            </div>
            {icon_submit(c,"link",c.t("Add link","Связать"))}
        </form></details>
    </section>}.into_any()
}
fn report(c: Ctx, id: i64, rev: i64) -> AnyView {
    view!{<form class="stack" on:submit=move |e|{
        let f=form(e);let op=match val(&f,"op").as_str(){"block"=>"report_blocker","handoff"=>"save_handoff","done"=>"complete_ticket",_=>"report_progress"};
        let mut data=json!({"text":val(&f,"text"),"evidence":val(&f,"evidence")});
        if op=="save_handoff"{data["next_steps"]=val(&f,"next_steps").into();}
        c.change(op,request(c,id,rev,data));
    }>
        {pick("op",c.t("Action","Действие"),pairs(&[("progress",c.t("Progress","Прогресс")),("block",c.t("Report blocker","Сообщить о препятствии")),("handoff",c.t("Hand off","Передать")),("done",c.t("Complete","Завершить"))]),"progress".into())}
        {area("text",c.t("Report","Отчёт"),"",3,true)}
        {input("evidence",c.t("Evidence","Подтверждение"),"",false)}
        {input("next_steps",c.t("Next steps for handoff","Следующие шаги при передаче"),"",false)}
        {icon_submit(c,"send",c.t("Submit","Отправить"))}
    </form>}.into_any()
}
