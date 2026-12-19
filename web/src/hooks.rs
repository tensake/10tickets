use super::*;
use account::{confirmed, reauth};
use records::paged;

fn event_choices(c: Ctx) -> Vec<(&'static str, &'static str)> {
    vec![
        ("ticket_created", c.t("Ticket created", "Создание задачи")),
        (
            "ticket_updated",
            c.t(
                "Ticket updated & status changed",
                "Обновление задачи и статуса",
            ),
        ),
        (
            "ticket_completed",
            c.t("Ticket completed & submitted", "Завершение и сдача задачи"),
        ),
        (
            "ticket_claimed",
            c.t("Ticket claimed & released", "Бронирование и снятие брони"),
        ),
        ("ticket_commented", c.t("Comments", "Комментарии")),
        (
            "ticket_reported",
            c.t(
                "Progress, blockers & handoffs",
                "Отчёты, препятствия и передача",
            ),
        ),
        (
            "project_updated",
            c.t("Project & milestones", "Проект и этапы"),
        ),
    ]
}

fn event_label(c: Ctx, key: &str) -> &'static str {
    event_choices(c)
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| label)
        .unwrap_or("All events")
}

fn selected_events(f: &FormData) -> Vec<String> {
    [
        "ticket_created",
        "ticket_updated",
        "ticket_completed",
        "ticket_claimed",
        "ticket_commented",
        "ticket_reported",
        "project_updated",
    ]
    .into_iter()
    .filter(|k| f.has(&format!("ev-{k}")))
    .map(String::from)
    .collect()
}

fn event_checkboxes(c: Ctx, active: &[String], defaults: &[&str]) -> AnyView {
    let list = event_choices(c);
    view! {
        <fieldset class="webhook-events stack tight">
            <legend>{c.t("Events to send","Отправляемые события")}</legend>
            {list.into_iter().map(|(key, label_text)| {
                let checked = if active.is_empty() {
                    defaults.contains(&key)
                } else {
                    active.iter().any(|s| s == key)
                };
                view! {<Checkbox name=format!("ev-{key}") checked=checked label=label_text/>}
            }).collect_view()}
        </fieldset>
    }
    .into_any()
}

fn mask_discord_url(url: &str) -> String {
    if let Some(idx) = url.find("/api/webhooks/") {
        let rest = &url[idx + 14..];
        if let Some((id_part, _token)) = rest.split_once('/') {
            return format!("{}/api/webhooks/{id_part}/••••", &url[..idx]);
        }
    }
    url.to_owned()
}

/// Discord embed integration with configurable project events, custom bot name, and avatar URL.
pub fn discord(c: Ctx) -> AnyView {
    let pid = c.pid();
    let open = RwSignal::new(false);
    let defaults = [
        "ticket_created",
        "ticket_updated",
        "ticket_completed",
        "ticket_commented",
    ];
    view! {<section class="panel">
        <button type="button" class="disclosure" aria-expanded=move ||open.get().to_string() on:click=move |_|open.update(|v|*v = !*v)>{icon("discord")}{c.t("Discord integration","Интеграция с Discord")}</button>
        {move ||open.get().then(|| {
            let preview_avatar = RwSignal::new(String::new());
            view! {<div class="stack">
                <small>{c.t("Send rich Discord embeds when tickets are created, updated, completed or commented on.","Отправляйте Discord-уведомления с карточками при создании, обновлении, завершении и комментировании задач.")}</small>
                <form class="stack" id="new-discord-hook" method="post" on:submit=move |e|{
                    let f = form(e);
                    let events = selected_events(&f);
                    c.submit("create_webhook", confirmed(&f, json!({
                        "project_id": pid,
                        "url": val(&f, "url"),
                        "format": "discord",
                        "events": events,
                        "bot_name": val(&f, "bot_name"),
                        "avatar_url": val(&f, "avatar_url"),
                    })), move |_|{
                        preview_avatar.set(String::new());
                        account::reset_form("new-discord-hook");
                        c.refresh();
                    });
                }>
                    <Field label=c.t("Discord webhook URL","URL вебхука Discord")>
                        <input type="url" name="url" class="ak-input" placeholder="https://discord.com/api/webhooks/…" required/>
                    </Field>
                    <div class="duo">
                        {input("bot_name", c.t("Bot display name","Имя бота"), "10Tickets", false)}
                        <Field label=c.t("Avatar image URL · HTTPS","URL аватара · HTTPS")>
                            <input type="url" name="avatar_url" class="ak-input" placeholder="https://…/avatar.png"
                                on:input=move |e| preview_avatar.set(event_target_value(&e))/>
                        </Field>
                    </div>
                    {move || {
                        let url = preview_avatar.get();
                        url.starts_with("https://").then(|| view!{
                            <div class="line discord-avatar-preview">
                                <Badge tone=Tone::Success>{c.t("Avatar image URL ready","URL аватара указан")}</Badge>
                                <small>{c.t("Shown as Discord webhook avatar & embed thumbnail","Отображается как аватар бота и миниатюра в Discord")}</small>
                            </div>
                        })
                    }}
                    {event_checkboxes(c, &[], &defaults)}
                    {reauth(c)}
                    {icon_submit(c, "discord", c.t("Add Discord webhook","Добавить вебхук Discord"))}
                </form>
                {paged(c, "list_webhooks", json!({"project_id": pid}), move |v| {
                    let discord_hooks: Vec<V> = items(v)
                        .into_iter()
                        .filter(|h| txt(h, "format") == "discord")
                        .collect();
                    if discord_hooks.is_empty() {
                        return empty(c, c.t("No Discord webhooks configured yet.", "Вебхуки Discord ещё не настроены."));
                    }
                    discord_hooks.into_iter().map(|h| webhook_card(c, pid, h, true)).collect_view().into_any()
                })}
            </div>}
        })}
    </section>}.into_any()
}

/// Hook URLs and secrets never go into query strings, local storage or logs.
pub fn hooks(c: Ctx) -> AnyView {
    let pid = c.pid();
    let open = RwSignal::new(false);
    view!{<section class="panel">
        <button type="button" class="disclosure" aria-expanded=move ||open.get().to_string() on:click=move |_|open.update(|v|*v = !*v)>{c.t("Outgoing webhooks","Исходящие вебхуки")}</button>
        {move ||open.get().then(||view!{<div class="stack">
            <small>{c.t("Sends signed project events to this HTTPS endpoint. Never put credentials in the URL.","Отправляет подписанные события проекта по HTTPS. Не указывайте секреты в URL.")}</small>
            <form class="stack" id="new-hook" method="post" on:submit=move |e|{
                let f=form(e);
                let events = selected_events(&f);
                c.submit("create_webhook",confirmed(&f,json!({"project_id":pid,"url":val(&f,"url"),"events":events})),move |v|{
                    if let Some(secret) = v["secret"].as_str() && !secret.is_empty() {
                        c.show_secret(c.t("Signing secret","Ключ подписи"), secret);
                    }
                    account::reset_form("new-hook"); c.refresh();
                });
            }>
                <Field label="HTTPS URL"><input type="url" name="url" class="ak-input" placeholder="https://…" required/></Field>
                <details>
                    <summary>{c.t("Filter events (optional — leave unchecked for all)","Фильтр событий (необязательно — пусто = все)")}</summary>
                    {event_checkboxes(c, &[], &[])}
                </details>
                {reauth(c)}
                {submit(c,c.t("Create webhook","Создать вебхук"))}
            </form>
            {paged(c,"list_webhooks",json!({"project_id":pid}),move |v|{
                let standard: Vec<V> = items(v)
                    .into_iter()
                    .filter(|h| txt(h, "format") != "discord")
                    .collect();
                standard.into_iter().map(|h| webhook_card(c, pid, h, false)).collect_view().into_any()
            })}
        </div>})}
    </section>}.into_any()
}

fn webhook_card(c: Ctx, pid: i64, h: V, is_discord: bool) -> AnyView {
    let hid = num(&h, "id");
    let enabled = h["disabled_at"].is_null();
    let show = RwSignal::new(false);
    let url = txt(&h, "url");
    let display_url = if is_discord {
        mask_discord_url(&url)
    } else {
        url
    };
    let bot_name = txt(&h, "bot_name");
    let avatar_url = txt(&h, "avatar_url");
    let evs: Vec<String> = rows(&h, "events")
        .into_iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let evs_edit = evs.clone();
    let bot_edit = bot_name.clone();
    let avatar_edit = avatar_url.clone();
    view! {<article class="stack webhook-card">
        <div class="spread">
            <span class="webhook-url">
                {(is_discord && !avatar_url.is_empty()).then(||view!{<Badge tone=Tone::Info>{c.t("Avatar set","С аватаром")}</Badge>})}
                {if is_discord && !bot_name.is_empty() {
                    view!{<b>{bot_name}</b>" · "<code>{display_url}</code>}.into_any()
                } else {
                    view!{<code>{display_url}</code>}.into_any()
                }}
            </span>
            <Badge tone=if enabled {Tone::Success} else {Tone::Neutral}>{if enabled {c.t("Enabled","Включено")} else {c.t("Disabled","Отключено")}}</Badge>
        </div>
        <div class="line">
            {if evs.is_empty() {
                view!{<Badge tone=Tone::Info>{c.t("All events","Все события")}</Badge>}.into_any()
            } else {
                evs.into_iter().map(|ev| view!{<Badge>{event_label(c, &ev)}</Badge>}).collect_view().into_any()
            }}
        </div>
        {if enabled {
            view!{
                <details>
                    <summary>{icon("edit")}{if is_discord {c.t("Edit events & avatar","Изменить события и аватар")} else {c.t("Edit events","Изменить события")}}</summary>
                    <form class="stack" method="post" on:submit=move |e|{
                        let f = form(e);
                        let mut body = json!({
                            "project_id": pid,
                            "webhook_id": hid,
                            "events": selected_events(&f),
                        });
                        if is_discord {
                            body["bot_name"] = val(&f, "bot_name").into();
                            body["avatar_url"] = val(&f, "avatar_url").into();
                        }
                        c.change("update_webhook", confirmed(&f, body));
                    }>
                        {is_discord.then(||view!{
                            <div class="duo">
                                {input("bot_name", c.t("Bot display name","Имя бота"), bot_edit.clone(), false)}
                                {input("avatar_url", c.t("Avatar image URL · HTTPS","URL аватара · HTTPS"), avatar_edit.clone(), false)}
                            </div>
                        })}
                        {event_checkboxes(c, &evs_edit, &[])}
                        {reauth(c)}
                        {submit(c, c.t("Save changes","Сохранить изменения"))}
                    </form>
                </details>
                <form class="stack" method="post" on:submit=move |e|{
                    let f=form(e);let disable=val(&f,"operation")=="disable";
                    if disable&&!window().confirm_with_message(c.t("Disable this endpoint and cancel pending deliveries?","Отключить этот адрес и отменить отправку?")).unwrap_or(false){return;}
                    c.change(if disable{"disable_webhook"}else{"test_webhook"},confirmed(&f,json!({"project_id":pid,"webhook_id":hid})));
                }>
                    {pick("operation",c.t("Action","Действие"),pairs(&[("test",c.t("Send a test","Тестовая отправка")),("disable",c.t("Disable","Отключить"))]),"test".into())}
                    {reauth(c)}{submit(c,c.t("Apply","Применить"))}
                </form>
            }.into_any()
        } else {
            view!{<small>{c.t("Disabled","Отключено")}</small>}.into_any()
        }}
        {action(c.t("Delivery history","История доставки"),move ||show.update(|v|*v = !*v))}
        {move ||show.get().then(||deliveries(c,hid,enabled))}
    </article>}
    .into_any()
}

fn deliveries(c: Ctx, hid: i64, enabled: bool) -> AnyView {
    let pid = c.pid();
    paged(
        c,
        "list_deliveries",
        json!({"project_id":pid,"webhook_id":hid}),
        move |v| {
            if items(v).is_empty() {
                return empty(c, c.t("No deliveries yet.", "Отправок пока нет."));
            }
            items(v).iter().map(|d|{
            let did=num(d,"id");
            let state=txt(d,"state");
            view!{<details>
                <summary>{label(c,&state)}" · "{timestamp(&d["created_at"])}</summary>
                {rows(d,"history").iter().map(|attempt|view!{
                    <small>{timestamp(&attempt["started_at"])}" · "{txt(attempt,"http_status")}" "{txt(attempt,"error")}</small>
                }).collect_view()}
                {(enabled&&matches!(state.as_str(),"failed"|"succeeded")).then(||view!{
                    <form class="stack" method="post" on:submit=move |e|{
                        c.change("replay_webhook",confirmed(&form(e),json!({"project_id":pid,"webhook_id":hid,"delivery_id":did})));
                    }>
                        {reauth(c)}
                        {submit(c,c.t("Replay delivery","Повторить отправку"))}
                    </form>
                })}
            </details>}
        }).collect_view().into_any()
        },
    )
}
