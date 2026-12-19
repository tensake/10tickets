use super::*;
use aikyatchi::{ChartOptions, ChartPoint, ColumnChart};

fn widget(
    c: Ctx,
    key: &'static str,
    title: &'static str,
    filter: V,
    blank: &'static str,
) -> AnyView {
    let dest = match key {
        "mine" => "mine",
        "claimed" => "tickets/claimed",
        "available" => "tickets/available",
        _ => "tickets/current",
    };
    let mut query = json!({"project_id":c.pid(),"limit":4,"sort":"updated"});
    query
        .as_object_mut()
        .unwrap()
        .extend(filter.as_object().unwrap().clone());
    view!{
        <Section class="work-widget">
            <h2><a href=c.href(dest)>{icon(key)}{title}{icon("arrow")}</a></h2>
            {load(c,"list_tickets",query,move |v|{
                if items(&v).is_empty(){return empty(c,blank);}
                items(&v).iter().map(|t|{
                    let tone=match t["category"].as_str(){
                        Some("blocked")=>Tone::Danger,Some("ready")=>Tone::Success,
                        Some("active")=>Tone::Info,Some("review")=>Tone::Warning,_=>Tone::Neutral
                    };
                    let status=label(c,&txt(t,"status"));
                    view!{<a class="work-row" href=format!("#/{}/ticket/{}",t["project_id"],t["id"]) title=txt(t,"title")>
                        <code>{txt(t,"key")}</code>
                        <strong>{txt(t,"title")}</strong>
                        {if yes(&filter,"claimed"){actor(&t["claim"])}else{view!{<Badge tone=tone>{status}</Badge>}.into_any()}}
                    </a>}
                }).collect_view().into_any()
            })}
        </Section>
    }.into_any()
}

fn chart(c: Ctx, data: &V) -> AnyView {
    let start = num(data, "start");
    let counts = rows(data, "days");
    let total = counts.iter().filter_map(V::as_i64).sum::<i64>();
    let peak = counts
        .iter()
        .filter_map(V::as_i64)
        .max()
        .unwrap_or_default();
    let points = counts
        .into_iter()
        .enumerate()
        .map(|(i, n)| {
            let day = start + i as i64 * 86400;
            let date = js_sys::Date::new(&JsValue::from_f64(day as f64 * 1000.));
            let label = format!("{:02}.{:02}", date.get_utc_date(), date.get_utc_month() + 1);
            ChartPoint::new(day.to_string(), label, n.as_f64())
        })
        .collect::<Vec<_>>();
    let options = ChartOptions {
        height: 132,
        minimum: Some(0.),
        maximum: Some((((peak + 3) / 4).max(1) * 4) as f64),
        precision: 0,
        show_column_values: true,
        show_data_table: true,
        ..Default::default()
    };
    let title = c.t("Items created", "Создано объектов");
    view! {<Section class="activity-chart">
        <div class="spread"><h2>{title}" "<Badge tone=Tone::Info>{total}</Badge></h2>
            <small>{c.t("Last 14 days · UTC","Последние 14 дней · UTC")}</small></div>
        <ColumnChart points=points label=title options=options/>
    </Section>}
    .into_any()
}

fn event_verb(c: Ctx, action: &str) -> String {
    let description = board::event_name(c, action);
    if c.lang.get_untracked() != "en" {
        description
    } else {
        match action {
            "claim_ticket" | "claim_inbox_item" => "Claimed",
            "release_ticket" | "release_inbox_item" => "Released",
            "transition_ticket" => "Moved",
            "complete_ticket" => "Completed",
            "submit_work" => "Submitted",
            s if s.starts_with("create_") || s == "created" => "Created",
            s if s.starts_with("update_") || s == "edited" => "Updated",
            s if s.starts_with("archive") => "Archived",
            _ => description.as_str(),
        }
        .into()
    }
}

fn superscript(n: usize) -> String {
    n.to_string()
        .chars()
        .map(|d| match d {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            other => other,
        })
        .collect()
}

fn group_events(c: Ctx, list: Vec<V>) -> Vec<(V, usize)> {
    let mut grouped: Vec<(V, usize)> = Vec::new();
    let key_of = |ev: &V| {
        let entity = txt(ev, "entity");
        let target = if entity == "comment" && ev["ticket_id"].is_number() {
            num(ev, "ticket_id")
        } else if entity == "comment" && ev["discussion_id"].is_number() {
            num(ev, "discussion_id")
        } else {
            num(ev, "entity_id")
        };
        let verb = event_verb(c, &txt(ev, "action"));
        let actor_ref = if ev["actor"].is_object() {
            &ev["actor"]
        } else {
            ev
        };
        (
            num(ev, "project_id"),
            entity,
            target,
            verb,
            num(actor_ref, "user_id"),
            txt(actor_ref, "badge"),
        )
    };
    for ev in list {
        if let Some((last, count)) = grouped.last_mut()
            && key_of(last) == key_of(&ev)
        {
            *count += 1;
        } else {
            grouped.push((ev, 1));
        }
    }
    grouped
}

fn event(c: Ctx, ev: &V, count: usize) -> AnyView {
    let kind = txt(ev, "entity");
    let action = txt(ev, "action");
    let id = num(ev, "entity_id");
    let dest = match kind.as_str() {
        "ticket" => format!("ticket/{id}"),
        "inbox" => format!("entry/{id}"),
        "document" => format!("docs/{id}"),
        "discussion" => format!("discussion/{id}"),
        "comment" if ev["ticket_id"].is_number() => format!("ticket/{}", ev["ticket_id"]),
        "comment" if ev["discussion_id"].is_number() => {
            format!("discussion/{}", ev["discussion_id"])
        }
        _ => "project".into(),
    };
    let tone = match action.as_str() {
        "created" | "complete_ticket" => Tone::Success,
        "claim_ticket" | "claim_inbox_item" | "renew_claim" => Tone::Info,
        "archived" | "archive_ticket" | "report_blocker" => Tone::Warning,
        s if s.starts_with("create_") => Tone::Success,
        _ => Tone::Neutral,
    };
    let verb = event_verb(c, &action);
    let badge_text = if count > 1 {
        format!("{verb}{}", superscript(count))
    } else {
        verb
    };
    let kind = label(c, &kind);
    let title = txt(ev, "title");
    let text = if title.is_empty() {
        format!("{kind} #{}", ev["entity_id"])
    } else if ev["entity"] == "comment" {
        format!("{kind} · {title}")
    } else {
        title
    };
    view! {
        <a class="event" href=format!("#/{}/{dest}",ev["project_id"])>
            <span class="line"><Badge tone=tone>{badge_text}</Badge><b>{text}</b></span>
            <span class="spread">{actor(ev)}<time>{timestamp(&ev["created_at"])}</time></span>
        </a>
    }
    .into_any()
}

pub fn home(c: Ctx) -> AnyView {
    let pid = c.pid();
    let title = c.t("Recent changes", "Последние изменения");
    view!{
        <div class="dashboard">
            <div class="work-grid">
                {widget(c,"mine",c.t("My tickets","Мои задачи"),json!({"mine":true}),c.t("No tickets in this view.","Нет задач для этого фильтра."))}
                {widget(c,"list",c.t("Current tickets","Текущие задачи"),json!({"current":true}),c.t("No open tickets.","Нет открытых задач."))}
                {widget(c,"claimed",c.t("Claimed tickets","Взятые задачи"),json!({"claimed":true}),c.t("No active claims.","Нет активной брони."))}
                {widget(c,"available",c.t("Ready to claim","Можно взять в работу"),json!({"available":true,"sort":"priority"}),c.t("No tickets ready to claim.","Нет готовых задач."))}
            </div>
            <div class="work-grid more-work">
                {SHOW_INBOX.then(||view!{<Section class="work-widget">
                    <h2><a href=c.href("inbox")>{icon("inbox")}{label(c,"inbox")}{icon("arrow")}</a></h2>
                    {load(c,"list_inbox",json!({"project_id":pid,"status":"unprocessed","limit":3}),move |v|{
                        if items(&v).is_empty(){return empty(c,c.t("No messages to triage.","Нет сообщений для разбора."));}
                        items(&v).iter().map(|m|view!{<a class="row clip" href=format!("#/{}/entry/{}",m["project_id"],m["id"])>{txt(m,"text")}</a>}).collect_view().into_any()
                    })}
                </Section>})}
                {ideas::widget(c)}
            </div>
            {load(c,"get_dashboard",json!({"project_id":pid}),move |v|{
                let entries = group_events(c, items(&v));
                view!{
                    {chart(c,&v)}
                    <aside class="activity-feed" aria-label=title>
                        <h2>{title}</h2>
                        {entries.is_empty().then(||empty(c,c.t("No changes yet.","Нет изменений.")))}
                        {entries.iter().map(|(ev, count)|event(c,ev,*count)).collect_view()}
                    </aside>
                }.into_any()
            })}
        </div>
    }.into_any()
}
