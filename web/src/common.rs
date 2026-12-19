use super::*;
pub fn txt(v: &V, key: &str) -> String {
    match &v[key] {
        V::String(s) => s.clone(),
        V::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
pub fn num(v: &V, key: &str) -> i64 {
    v[key].as_i64().unwrap_or(0)
}
pub fn yes(v: &V, key: &str) -> bool {
    v[key].as_bool().unwrap_or(false)
}
pub fn rows(v: &V, key: &str) -> Vec<V> {
    v[key].as_array().cloned().unwrap_or_default()
}
pub fn items(v: &V) -> Vec<V> {
    rows(v, "items")
}
pub fn strings(v: &V, key: &str, sep: &str) -> String {
    rows(v, key)
        .iter()
        .filter_map(V::as_str)
        .collect::<Vec<_>>()
        .join(sep)
}
pub fn timestamp(v: &V) -> String {
    let Some(ts) = v.as_i64() else {
        return "—".into();
    };
    let d = js_sys::Date::new(&JsValue::from_f64(ts as f64 * 1000.));
    format!(
        "{:02}.{:02}.{} {:02}:{:02}",
        d.get_date(),
        d.get_month() + 1,
        d.get_full_year(),
        d.get_hours(),
        d.get_minutes()
    )
}
pub fn focus(id: &str) {
    if let Some(e) = document()
        .get_element_by_id(id)
        .and_then(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = e.focus();
    }
}
pub fn cancel_edit(c: Ctx, trigger: &str) {
    let trigger = trigger.to_owned();
    request_animation_frame(move || {
        focus(&trigger);
        // The cancelled form has unmounted. Keep protecting any other draft.
        if document()
            .query_selector(":is(.ticket-page,.idea-list) form[data-draft]")
            .ok()
            .flatten()
            .is_none()
        {
            c.dirty.set(false);
            if c.behind.get_untracked() {
                c.refresh();
            }
        }
    });
}
impl Ctx {
    pub fn reload_avatars(self) {
        spawn_local(async move {
            if let Ok(versions) = self.call("list_avatars", json!({})).await
                && self.avatars.with_untracked(|old| *old != versions)
            {
                self.avatars.set(versions);
            }
            if let Ok(colors) = self.call("list_profile_colors", json!({})).await
                && self.profile_colors.with_untracked(|old| *old != colors)
            {
                self.profile_colors.set(colors);
            }
        });
    }
}
pub fn contrast_ink(hex: &str) -> &'static str {
    let bytes = hex.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return "#ffffff";
    }
    let ch = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
    let lin = |c: f64| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * lin(ch(1)) + 0.7152 * lin(ch(3)) + 0.0722 * lin(ch(5));
    if lum > 0.36 { "#11111b" } else { "#ffffff" }
}
pub fn color_style(hex: &str) -> String {
    if hex.len() == 7 && hex.starts_with('#') {
        format!("--profile-color:{hex};--profile-ink:{};", contrast_ink(hex))
    } else {
        String::new()
    }
}
pub fn user_color(c: Ctx, uid: i64) -> String {
    if uid <= 0 {
        return String::new();
    }
    if uid == c.uid() {
        let own = c.me.with(|m| txt(&m["user"], "profile_color"));
        if !own.is_empty() {
            return own;
        }
    }
    c.profile_colors.with(|v| txt(v, &uid.to_string()))
}
pub fn photo(c: Ctx, uid: i64, fallback: String) -> AnyView {
    let version = Memo::new(move |_| c.avatars.with(|v| num(v, &uid.to_string())));
    let color = Memo::new(move |_| user_color(c, uid));
    (move ||{
        let rev=version.get();
        let style=color_style(&color.get());
        let has_color=!style.is_empty();
        if rev>0{
            view!{<img class="user-photo" class:has-profile-color=has_color style=style width="22" height="22" loading="lazy" alt="" src=format!("/api/v1/avatar/{uid}?v={rev}")/>}.into_any()
        }else if fallback.is_empty(){().into_any()}
        else{view!{<i class="monogram" class:has-profile-color=has_color style=style>{fallback.clone()}</i>}.into_any()}
    }).into_any()
}
pub fn initials(display: &str, username: &str) -> String {
    let name = if display.trim().is_empty() {
        username
    } else {
        display
    };
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|s| s.chars().next()).unwrap_or('?');
    let last = words.next_back().and_then(|s| s.chars().next());
    std::iter::once(first)
        .chain(last)
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}
pub fn profile_avatar(user: &V) -> AnyView {
    let fallback = initials(&txt(user, "display_name"), &txt(user, "username"));
    photo(expect_context::<Ctx>(), num(user, "id"), fallback)
}
pub fn actor(v: &V) -> AnyView {
    let a = if v["actor"].is_object() {
        &v["actor"]
    } else {
        v
    };
    let c = expect_context::<Ctx>();
    let uid = a["user_id"].as_i64().unwrap_or_else(|| num(a, "author_id"));
    let name = txt(a, "username");
    let badge = txt(a, "badge");
    let avatar = photo(c, uid, String::new());
    let color = Memo::new(move |_| user_color(c, uid));
    view!{<span class="actor" class:has-profile-color=move || !color.get().is_empty() style=move || color_style(&color.get())>{avatar}<span class="actor-name">{name}</span>{(!badge.is_empty()).then(||view!{<Badge tone=Tone::Info>{badge}</Badge>})}</span>}.into_any()
}
pub fn md(c: Ctx, source: String) -> AnyView {
    let options = MarkdownOptions {
        images: false,
        alerts: false,
        table_label: c.t("Table", "Таблица").into(),
        ..Default::default()
    };
    view! {<Markdown source=source options=options />}.into_any()
}
pub fn form(e: leptos::ev::SubmitEvent) -> FormData {
    e.prevent_default();
    let el = e.target().unwrap().unchecked_into::<HtmlFormElement>();
    FormData::new_with_form(&el).expect("submitted form")
}
pub fn val(f: &FormData, key: &str) -> String {
    f.get(key).as_string().unwrap_or_default()
}
pub fn int(f: &FormData, key: &str) -> Option<i64> {
    val(f, key).trim().parse().ok()
}
pub fn split(f: &FormData, key: &str, sep: char) -> Vec<String> {
    val(f, key)
        .split(sep)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
pub fn input(
    key: &'static str,
    label: &str,
    value: impl Into<String> + Send + 'static,
    required: bool,
) -> AnyView {
    view!{<Field label=label><input name=key class="ak-input" value=value.into() required=required /></Field>}.into_any()
}
pub fn area(
    key: &'static str,
    label: &str,
    value: impl Into<String> + Send + 'static,
    lines: u16,
    required: bool,
) -> AnyView {
    view!{<Field label=label><textarea name=key class="ak-input" rows=lines required=required prop:value=value.into()></textarea></Field>}.into_any()
}
pub fn options(values: Vec<(String, String)>, current: String) -> AnyView {
    values
        .into_iter()
        .map(|(key, label)| view! {<option selected=key==current value=key>{label}</option>})
        .collect_view()
        .into_any()
}
pub fn pick(
    key: &'static str,
    label: &str,
    choices: Vec<(String, String)>,
    selected: String,
) -> AnyView {
    view!{<Field label=label><select class="ak-input" name=key.to_string()>{options(choices,selected)}</select></Field>}.into_any()
}
pub fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
pub fn submit(c: Ctx, label: &'static str) -> AnyView {
    view! {<Button kind=ButtonType::Submit disabled=c.busy>{label}</Button>}.into_any()
}
pub fn icon_submit(c: Ctx, glyph: &'static str, label: &'static str) -> AnyView {
    view! {<Button kind=ButtonType::Submit disabled=c.busy>{icon(glyph)}{label}</Button>}.into_any()
}
pub fn icon_action(
    glyph: &'static str,
    label: &'static str,
    doit: impl Fn() + 'static + Send + Sync,
) -> AnyView {
    view!{<Button variant=ButtonVariant::Outline size=ButtonSize::Small on_press=Callback::new(move |_|doit())>{icon(glyph)}{label}</Button>}.into_any()
}
pub fn action(label: &str, doit: impl Fn() + 'static + Send + Sync) -> AnyView {
    let label = label.to_string();
    view!{<Button variant=ButtonVariant::Outline size=ButtonSize::Small on_press=Callback::new(move |_|doit())>{label}</Button>}.into_any()
}
pub fn empty(_: Ctx, text: &'static str) -> AnyView {
    view! {<div class="empty"><p>{text}</p></div>}.into_any()
}
pub fn icon(key: &str) -> AnyView {
    let d = match key {
        "home" => "M3 10 12 3l9 7v10h-6v-7H9v7H3z",
        "mine" => "M3 21c0-10 18-10 18 0M16 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
        "inbox" => "M3 13 6 4h12l3 9v7H3ZM3 13h5l2 3h4l2-3h5",
        "tickets" | "board" => "M3 4h18v16H3zM9 4v16M15 4v16",
        "claimed" => "M3 20v-2a5 5 0 0 1 5-5h4M14 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0M13 17l3 3 6-7",
        "available" => "M20 12a8 8 0 1 1-16 0 8 8 0 1 1 16 0M8 12l3 3 5-6",
        "list" => "M3 6h2m4 0h12M3 12h2m4 0h12M3 18h2m4 0h12",
        "ideas" => "M9 18c0-4-4-4-4-9a7 7 0 1 1 14 0c0 5-4 5-4 9zM10 21h4",
        "docs" => "M5 3h9l5 5v13H5ZM14 3v5h5M8 12h8m-8 4h5",
        "discussion" => "M4 4h16v13H9l-5 4zM8 9h8m-8 4h5",
        "notifications" => "M4 17h16l-2-4V9a6 6 0 1 0-12 0v4zM10 21h4",
        "settings" => "M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zM13 15h4v4h-4z",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 6 6",
        "project" => "M3 6h7l2 3h9v11H3z",
        "trash" => "M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
        "people" => {
            "M2 20c0-8 14-8 14 0M13 7a4 4 0 1 1-8 0 4 4 0 1 1 8 0M16 4a4 4 0 0 1 0 7m1 3q5 0 5 6"
        }
        "workspace" => "M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5",
        "project-select" => "M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5M12 12v10",
        "chevrons" => "M7 9l5-5 5 5M7 15l5 5 5-5",
        "menu" => "M3 4h18v16H3zM10 4v16",
        "plus" => "M12 4v16m-8-8h16",
        "agent" => {
            "M12 3v4M10 3h4M7 7h10q4 0 4 4v5q0 4-4 4H7q-4 0-4-4v-5q0-4 4-4ZM8.5 12v3m7-3v3M1 12v3m22-3v3"
        }
        "copy" => "M9 9h12v12H9zM15 6V3H3v12h3",
        "check" => "M4 12l5 5L20 6",
        "reply" => "M10 5 3 12l7 7M3 12h10q8 0 8 8",
        "edit" => "m4 16 12-12a2.8 2.8 0 0 1 4 4L8 20l-5 1zM14 6l4 4",
        "react" => "M21 12a9 9 0 1 1-9-9M8 14q4 5 8 0M9 9v1m6-1v1M18 2v6m-3-3h6",
        "archive" => "M3 4h18v5H3zM5 9v11h14V9m-10 4h6",
        "history" => "M4 5v5h5M4 10a8.5 8.5 0 1 1 1 7M12 7v5l3 2",
        "release" => "M4 10h15v11H4zM8 10V7a4 4 0 0 1 8 0m-4 8v2",
        "link" => "m9 15 6-6M9 8l3-3a5 5 0 1 1 7 7l-3 3M8 9l-3 3a5 5 0 1 0 7 7l3-3",
        "send" => "M3 3l18 9-18 9 3-9zM6 12h15",
        "upload" => "M4 15v5h16v-5M12 15V3m-5 5 5-5 5 5",
        "attachment" => "M15 7 7 15a2 2 0 0 0 3 3L20 8a4 4 0 0 0-6-6L4 12a6 6 0 0 0 9 9l8-8",
        "flag" => "M5 21V4l7-1 7 2v9l-7-2-7 1",
        "back" => "M20 12H4l7-7m-7 7 7 7",
        "close" => "m6 6 12 12M18 6 6 18",
        "more" => "M5 12h.2m6.8 0h.2m6.8 0h.2",
        "arrow" => "M4 12h16m-7-7 7 7-7 7",
        "git-pr" => {
            "M6 3v12M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM18 9a9 9 0 0 1-9 9"
        }
        "github" => {
            "M9 19c-4.3 1.4-4.3-2.5-6-3m12 5v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12.3 12.3 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21"
        }
        "discord" => {
            "M8.5 13.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2ZM15.5 13.5a1 1 0 1 0 0-2 1 1 0 0 0 0 2ZM4.5 17.5c2 1.5 4.5 2.2 7.5 2.2s5.5-.7 7.5-2.2c.8-3.8.5-7.6-.8-11-1.5-1.1-3.1-1.7-4.8-2l-.6 1.2c-1-.1-1.6-.1-2.6 0L10.1 4.5c-1.7.3-3.3.9-4.8 2-1.3 3.4-1.6 7.2-.8 11Z"
        }
        _ => "M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0",
    };
    view!{<svg class="icon" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d=d/></svg>}.into_any()
}
pub fn label(c: Ctx, key: &str) -> String {
    let text = match key {
        "home" => c.t("Home", "Главная"),
        "board" => c.t("Board", "Доска"),
        "tickets" => c.t("Tickets", "Задачи"),
        "mine" => c.t("My tickets", "Мои задачи"),
        "ideas" => c.t("Ideas", "Идеи"),
        "notifications" => c.t("Notifications", "Уведомления"),
        "inbox" => c.t("Inbox", "Входящие"),
        "entry" => c.t("Source message", "Исходное сообщение"),
        "docs" => c.t("Docs", "Документы"),
        "discussion" => c.t("Discussions", "Обсуждения"),
        "project" => c.t("Workspace", "Пространство"),
        "settings" => c.t("Settings", "Настройки"),
        "search" => c.t("Search", "Поиск"),
        "trash" => c.t("Trash", "Корзина"),
        "ticket" => c.t("Ticket", "Задача"),
        "new" => c.t("New ticket", "Новая задача"),
        "ready" => c.t("Ready", "Готово к работе"),
        "active" => c.t("In progress", "В работе"),
        "blocked" => c.t("Blocked", "Заблокировано"),
        "backlog" => c.t("Backlog", "Бэклог"),
        "done" => c.t("Done", "Завершено"),
        "cancelled" => c.t("Cancelled", "Отменено"),
        "review" => c.t("Review", "Проверка"),
        "processed" => c.t("Processed", "Обработано"),
        "unprocessed" => c.t("Unprocessed", "Не обработано"),
        "processing" => c.t("Processing", "Обрабатывается"),
        "archived" => c.t("Archived", "В архиве"),
        "Task" => c.t("Task", "Задача"),
        "Improvement" => c.t("Improvement", "Улучшение"),
        "Epic" => c.t("Epic", "Эпик"),
        "Bug" => c.t("Bug", "Ошибка"),
        "Idea" => c.t("Idea", "Идея"),
        "Research" => c.t("Research", "Исследование"),
        "Feature" => c.t("Feature", "Функциональность"),
        "Documentation" => c.t("Documentation", "Документация"),
        "owner" => c.t("Owner", "Владелец"),
        "admin" => c.t("Admin", "Администратор"),
        "member" => c.t("Member", "Участник"),
        "viewer" => c.t("Viewer", "Читатель"),
        "reply" => c.t("Reply", "Ответ"),
        "mention" => c.t("Mention", "Упоминание"),
        "reaction" => c.t("Reaction", "Реакция"),
        "comment" => c.t("Comment", "Комментарий"),
        "document" => c.t("Document", "Документ"),
        "queued" => c.t("Queued", "В очереди"),
        "running" => c.t("Sending", "Отправка"),
        "succeeded" => c.t("Delivered", "Доставлено"),
        "failed" => c.t("Failed", "Ошибка"),
        _ => key,
    };
    text.into()
}
