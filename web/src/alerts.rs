use super::*;

// Personal read state must never refresh an unrelated form or discard a draft.
pub fn reload(c: Ctx, more: bool) {
    let cursor = if more {
        c.alerts.with_untracked(|v| num(v, "next_cursor"))
    } else {
        0
    };
    let mut query = json!({"unread_only":true,"limit":30});
    if cursor > 0 {
        query["cursor"] = cursor.into();
    }
    let seq = c.alert_seq.get_untracked().wrapping_add(1);
    c.alert_seq.set(seq);
    let uid = c.uid();
    spawn_local(async move {
        let response = c.call("list_notifications", query).await;
        if c.alert_seq.try_get_untracked() != Some(seq) || c.uid() != uid {
            return;
        }
        match response {
            Ok(mut v) => {
                if cursor > 0 {
                    let mut list = c.alerts.with_untracked(items);
                    list.extend(items(&v));
                    v["items"] = list.into();
                }
                if c.alerts.with_untracked(|old| *old != v) {
                    c.alerts.set(v);
                }
            }
            Err(e) => c.error.set(e),
        }
    });
}

fn mark(c: Ctx, id: Option<i64>) {
    let (op, data) = if let Some(id) = id {
        ("mark_notification_read", json!({"notification_id":id}))
    } else {
        ("mark_all_notifications_read", json!({}))
    };
    spawn_local(async move {
        match c.call(op, data).await {
            Ok(_) => reload(c, false),
            Err(e) => c.error.set(e),
        }
    });
}

pub fn feed(c: Ctx) -> AnyView {
    view!{
        <div class="spread alert-head">
            <h2>{label(c,"notifications")}</h2>
            {move ||c.alerts.with(|v|v["items"].as_array().is_some_and(|a|!a.is_empty())).then(||view!{
                <button type="button" class="mark-all" on:click=move |_|mark(c,None)>{c.t("Mark all as read","Прочитать все")}</button>
            })}
        </div>
        <div class="alerts">
            {move ||{
                let v=c.alerts.get();
                let list=items(&v);
                if v.is_null(){return view!{<LoadingSpinner label=c.t("Loading","Загрузка")/>}.into_any();}
                if list.is_empty(){return empty(c,c.t("No unread notifications.","Нет непрочитанных уведомлений."));}
                view!{
                    {list.iter().map(|m|{
                        let id=num(m,"id");
                        let title=txt(m,"title");let kind=label(c,&txt(m,"kind"));
                        view!{<div class="alert-item">
                            <a class="event" href=records::destination(m,true) on:click=move |_|mark(c,Some(id))>
                                <div class="line">{actor(m)}<Badge tone=Tone::Info>{kind}</Badge></div>
                                <b class="clip">{if title.is_empty(){label(c,&txt(m,"entity"))}else{title}}</b>
                                <small>{txt(m,"project_key")}" · "{timestamp(&m["created_at"])}</small>
                            </a>
                            <button type="button" class="mark-one" title=c.t("Mark read","Прочитано") aria-label=c.t("Mark read","Прочитано") on:click=move |_|mark(c,Some(id))>{icon("check")}</button>
                        </div>}
                    }).collect_view()}
                    {(num(&v,"next_cursor")>0).then(||action(c.t("More","Ещё"),move ||reload(c,true)))}
                }.into_any()
            }}
        </div>
    }.into_any()
}
pub fn bell(c: Ctx) -> AnyView {
    view!{
        <button type="button" id="bell" aria-label=move ||c.alerts.with(|v|{
            let n=v["items"].as_array().map_or(0,Vec::len);
            let label=label(c,"notifications");
            if n>0{format!("{label} ({n}{})",if num(v,"next_cursor")>0{"+"}else{""})}else{label}
        }) aria-controls="alert-panel"
            commandfor="alert-panel" command="toggle-popover" on:click=move |_|reload(c,false)>
            {icon("notifications")}
            {move ||c.alerts.with(|v|{
                let n=v["items"].as_array().map_or(0,Vec::len);
                (n>0).then(||view!{<span class="unread">{if num(v,"next_cursor")>0{format!("{n}+")}else{n.to_string()}}</span>})
            })}
        </button>
        <section id="alert-panel" popover="auto" aria-label=label(c,"notifications")>
            {feed(c)}
            {SHOW_INBOX.then(||view!{<a class="alert-footer" href=move ||format!("#/{}/inbox",c.route.get().project)>{icon("inbox")}{label(c,"inbox")}{icon("arrow")}</a>})}
        </section>
    }.into_any()
}
