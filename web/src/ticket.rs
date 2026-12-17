use super::*;
pub fn lease(c: Ctx, kind: &str, id: i64) -> Option<String> {
    c.claims
        .with_untracked(|m| m.get(&format!("{kind}/{id}")).cloned())
}
pub fn request(c: Ctx, id: i64, rev: i64, mut body: V) -> V {
    body["project_id"] = c.pid().into();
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
    if !active
        || num(&t["claim"]["actor"], "user_id") != c.uid()
        || t["claim"]["actor"]["badge"].is_string()
    {
        c.claims.update(|claims| {
            claims.remove(&format!("{kind}/{id}"));
        });
    }
    let ours = active && lease(c, kind, id).is_some();
    let cmd = move |op: &'static str, takeover: bool| {
        let mut body = json!({"project_id":c.pid(),"takeover":takeover});
        body[format!("{kind}_id")] = id.into();
        if ours {
            body["claim_id"] = json!(lease(c, kind, id));
        }
        c.submit(op, body, move |v| {
            c.claims.update(|m| {
                let key = format!("{kind}/{id}");
                if let Some(token) = v["claim_id"].as_str() {
                    m.insert(key, token.into());
                } else {
                    m.remove(&key);
                }
            });
            c.refresh();
        });
    };
    view!{<div class="line">
        {board::claim(c,t)}
        {active.then(||view!{<small>{c.t("Expires ","До ")}{timestamp(&t["claim"]["expires_at"])}</small>})}
        {if ours{
            view!{
                {(!inbox).then(||action(c.t("Renew","Продлить"),move ||cmd("renew_claim",false)))}
                {action(c.t("Release","Освободить"),move ||cmd(if inbox{"release_inbox_item"}else{"release_ticket"},false))}
            }.into_any()
        }else if active && c.admin(){
            action(c.t("Take over","Перехватить"),move ||if window().confirm_with_message(c.t("Replace the existing claim?","Заменить действующую бронь?")).unwrap_or(false){cmd(if inbox{"claim_inbox_item"}else{"claim_ticket"},true)})
        }else if !active && (inbox || (t["availability_reason"]!="blocked" && matches!(t["category"].as_str(),Some("ready"|"active"|"review")))){
            action(c.t("Claim","Взять в работу"),move ||cmd(if inbox{"claim_inbox_item"}else{"claim_ticket"},false))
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
pub fn editor(c: Ctx, t: V) -> AnyView {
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
                move |members| edit_form(c, &data, &ctx, &members),
            )
        },
    )
}
fn edit_form(c: Ctx, t: &V, ctx: &V, members: &V) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let new = id == 0;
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
    let original = t.clone();
    let description = RwSignal::new(txt(t, "description"));
    let criteria = rows(t, "criteria");
    view!{
        <form class="stack ticket-form" id=if new{"new-ticket"}else{"edit-ticket"} on:submit=move |e|{
            let f=form(e);
            let mut values=rows(&original,"criteria");
            for (i,v) in values.iter_mut().enumerate(){
                if f.has(&format!("remove-{i}")){*v=V::Null;continue;}
                v["met"]=f.has(&format!("met-{i}")).into();
                v["evidence"]=val(&f,&format!("proof-{i}")).into();
            }
            values.retain(|v|!v.is_null());
            values.extend(split(&f,"criteria",'\n').into_iter().map(V::String));
            let mut v=json!({"project_id":c.pid(),"title":val(&f,"title"),"description":val(&f,"description"),"type":val(&f,"type"),"status":val(&f,"status"),
                "priority":int(&f,"priority"),"assignee_id":int(&f,"assignee_id"),"estimate":int(&f,"estimate"),"parent_id":int(&f,"parent_id"),
                "labels":split(&f,"labels",','),"links":split(&f,"links",'\n'),"milestone_id":int(&f,"milestone_id"),"due_at":due(&f),"criteria":values});
            if val(&f,"due_at")==due_date(&original){v["due_at"]=original["due_at"].clone();}
            if new{
                c.submit("create_ticket",v,move |ticket|{
                    c.filter.update(|f|f["new"]=V::Null);
                    c.go(&format!("ticket/{}",ticket["id"]));
                });
            }else{change(c,"update_ticket",id,rev,v);}
        }>
            {input("title",c.t("Title","Название"),txt(t,"title"),true)}
            <Field label=c.t("Description · Markdown","Описание · Markdown")>
                <textarea name="description" class="ak-input" rows="6" prop:value=move ||description.get() on:input=move |e|description.set(event_target_value(&e))></textarea>
            </Field>
            <div class="line">
                <details><summary>{c.t("Preview","Предпросмотр")}</summary>{move ||md(c,description.get())}</details>
                {new.then(||library::saved(c,Some(description)))}
            </div>
            <div class="duo">
                {pick("type",c.t("Type","Тип"),board::choices(c,ctx,"types"),if new{"Task".into()}else{txt(t,"type")})}
                {pick("status",c.t("Status","Статус"),statuses,status)}
                {pick("priority",c.t("Priority","Приоритет"),board::priorities(c),if new{"2".into()}else{txt(t,"priority")})}
                {pick("assignee_id",c.t("Assignee","Исполнитель"),users,txt(t,"assignee_id"))}
            </div>
            <details open=!criteria.is_empty()>
                <summary>{c.t("Acceptance criteria","Критерии приёмки")}</summary>
                {criteria.iter().enumerate().map(|(i,crit)|view!{
                    <div class="criterion">
                        <label><input type="checkbox" name=format!("met-{i}") checked=yes(crit,"met")/>{txt(crit,"text")}</label>
                        <input class="ak-input" name=format!("proof-{i}") placeholder=c.t("Evidence","Подтверждение") aria-label=c.t("Evidence","Подтверждение") value=txt(crit,"evidence")/>
                        <label><input type="checkbox" name=format!("remove-{i}")/>{c.t("Remove","Удалить")}</label>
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
            <div class="line">{submit(c,if new{c.t("Create ticket","Создать задачу")}else{c.t("Save ticket","Сохранить задачу")})}
                <a href=c.href("board")>{c.t("Back to board","К доске")}</a>
            </div>
        </form>
    }.into_any()
}
fn back(c: Ctx) -> AnyView {
    let page = c
        .list_return
        .with_untracked(|r| r.as_ref().map(|(route, _, _)| route.page.clone()));
    let text = if page.is_some() {
        c.t("Back to list", "К списку")
    } else {
        c.t("Back to board", "К доске")
    };
    view! {<a href=c.href(page.as_deref().unwrap_or("board"))>{text}</a>}.into_any()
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
            let claim = !yes(&t["claim"], "stale")
                && t["claim"].is_object()
                && lease(c, "ticket", id).is_some();
            let links = relations(c, &t);
            let category = label(c, &txt(&t, "type"));
            let controls = if archived {
                action(
                    c.t("Restore ticket", "Восстановить задачу"),
                    move || change(c, "restore_ticket", id, rev, json!({})),
                )
            } else {
                view!{
                {lease_buttons(c,&t,"ticket")}
                <details><summary>{c.t("Edit ticket","Изменить задачу")}</summary>{editor(c,t.clone())}</details>
                <div class="line ticket-actions">{back(c)}
                    {action(c.t("Archive","В архив"),move ||change(c,"archive_ticket",id,rev,json!({})))}
                </div>
            }.into_any()
            };
            view!{
            <div class="home">
                <div class="stack">
                    <article class="panel stack">
                        <div class="spread"><code>{txt(&t,"key")}</code>{board::status(c,&t)}</div>
                        <h2 class="ticket-title">{txt(&t,"title")}</h2>
                        <div class="line"><Badge>{category}</Badge>
                            {rows(&t,"labels").iter().map(|s|{let name=s.as_str().unwrap_or_default().to_string();view!{<Badge tone=Tone::Info>{name}</Badge>}}).collect_view()}
                            {(!t["due_at"].is_null()).then(||view!{<small>{c.t("Due ","Срок ")}{timestamp(&t["due_at"])}</small>})}
                        </div>
                        {md(c,txt(&t,"description"))}
                        {rows(&t,"criteria").iter().map(|v|view!{<div class="stack tight"><b>{if yes(v,"met"){"☑ "}else{"☐ "}}{txt(v,"text")}</b><small>{txt(v,"evidence")}</small></div>}).collect_view()}
                        {rows(&t,"links").iter().filter_map(V::as_str).map(|s|if s.starts_with("https://")||s.starts_with("http://"){view!{<a href=s.to_string() rel="noreferrer" target="_blank">{s.to_string()}</a>}.into_any()}else{view!{<span>{s.to_string()}</span>}.into_any()}).collect_view()}
                        {controls}
                    </article>
                    {records::comments(c,"ticket_id",id)}
                </div>
                <div class="stack">
                    {links}
                    {records::attachments(c,"ticket_id",id)}
                    <section class="panel stack">
                        <h2>{c.t("Reports & handoffs","Отчёты и передача")}</h2>
                        {(!rows(&t,"reports").is_empty() || t["claim"].is_object()).then(||view!{
                            <small>{c.t("Claims reserve work. Reports are self-reported; live agent status is unknown.","Бронь резервирует работу. Отчёты предоставлены исполнителем. Активность агента неизвестна.")}</small>
                        })}
                        {rows(&t,"reports").iter().map(|r|view!{<article>{actor(r)}<small>{event_time(r)}</small>{md(c,txt(r,"text"))}<p>{txt(r,"evidence")}</p><p>{txt(r,"next_steps")}</p></article>}).collect_view()}
                        {if claim{report(c,id,rev)}else{view!{<small>{c.t("Claim a ready ticket to record progress.","Возьмите доступную задачу для отчёта.")}</small>}.into_any()}}
                    </section>
                    <section class="panel stack">
                        <h2>{c.t("History","История")}</h2>
                        {load(c,"list_ticket_history",json!({"project_id":pid,"ticket_id":id}),move |h|items(&h).iter().map(|r|{
                            let version=num(r,"revision");
                            view!{<details><summary>"v"{version}" · "{actor(r)}" · "{board::event_name(c,&txt(r,"action"))}</summary>
                                <small>{event_time(r)}</small><p>{txt(&r["snapshot"],"title")}</p>{md(c,txt(&r["snapshot"],"description"))}
                                {(rev!=version).then(||action(c.t("Restore this version","Восстановить версию"),move ||change(c,"restore_ticket",id,rev,json!({"revision":version}))))}
                            </details>}
                        }).collect_view().into_any())}
                    </section>
                </div>
            </div>
        }.into_any()
        },
    )
}
fn event_time(v: &V) -> String {
    format!(" · {}", timestamp(&v["created_at"]))
}
fn relations(c: Ctx, t: &V) -> AnyView {
    let id = num(t, "id");
    let rev = num(t, "revision");
    let relations = [
        ("blocked_by", c.t("Blocked by", "Зависит от")),
        ("related", c.t("Related", "Связано")),
        ("duplicate", c.t("Duplicate", "Дубликат")),
    ];
    view!{<section class="stack panel">
        <h2>{c.t("Links","Связи")}</h2>
        {t["parent_id"].as_i64().map(|id|view!{<a href=c.href(&format!("ticket/{id}"))>{c.t("Parent","Родитель")}" #"{id}</a>})}
        {relations.into_iter().chain([("blocks",c.t("Blocks","Блокирует")),("children",c.t("Child","Подзадача")),("source_ids",c.t("Source","Источник"))]).flat_map(|(kind,name)|rows(t,kind).into_iter().map(move |other|{
            let dst=if kind=="source_ids"{"entry"}else{"ticket"};
            view!{<div class="spread"><a href=c.href(&format!("{dst}/{other}"))>{name}" #"{other.to_string()}</a>
                {relations.iter().any(|(k,_)|*k==kind).then(||action(c.t("Unlink","Разорвать связь"),move ||change(c,"link_tickets",id,rev,json!({"other_id":other,"kind":kind,"remove":true}))))}
            </div>}
        })).collect_view()}
        <form class="stack" on:submit=move |e|{let f=form(e);change(c,"link_tickets",id,rev,json!({"other_id":int(&f,"other_id"),"kind":val(&f,"kind")}));}>
            <div class="duo">
                {pick("kind",c.t("Relation","Связь"),pairs(&relations),String::new())}
                {chooser::reference(c,"other_id",c.t("Ticket","Задача"),0,id,false)}
            </div>
            {submit(c,c.t("Add link","Связать"))}
        </form>
    </section>}.into_any()
}
fn report(c: Ctx, id: i64, rev: i64) -> AnyView {
    view!{<form class="stack" on:submit=move |e|{
        let f=form(e);let op=match val(&f,"op").as_str(){"block"=>"report_blocker","handoff"=>"save_handoff","done"=>"complete_ticket",_=>"report_progress"};
        let mut data=json!({"text":val(&f,"text"),"evidence":val(&f,"evidence")});
        if op=="save_handoff"{data["next_steps"]=val(&f,"next_steps").into();}
        c.submit(op,request(c,id,rev,data),move |_|{if op=="complete_ticket"{c.claims.update(|m|{m.remove(&format!("ticket/{id}"));});}c.refresh();});
    }>
        {pick("op",c.t("Action","Действие"),pairs(&[("progress",c.t("Progress","Прогресс")),("block",c.t("Report blocker","Сообщить о препятствии")),("handoff",c.t("Hand off","Передать")),("done",c.t("Complete","Завершить"))]),"progress".into())}
        {area("text",c.t("Report","Отчёт"),"",3,true)}
        {input("evidence",c.t("Evidence","Подтверждение"),"",false)}
        {input("next_steps",c.t("Next steps for handoff","Следующие шаги при передаче"),"",false)}
        {submit(c,c.t("Submit","Отправить"))}
    </form>}.into_any()
}
