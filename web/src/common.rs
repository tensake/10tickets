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
pub fn actor(v: &V) -> AnyView {
    let a = if v["actor"].is_object() {
        &v["actor"]
    } else {
        v
    };
    let name = txt(a, "username");
    let badge = txt(a, "badge");
    view!{<span class="actor">{name}{(!badge.is_empty()).then(||view!{<Badge tone=Tone::Info>{badge}</Badge>})}</span>}.into_any()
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
        "board" => "M3 4h18v16H3zM9 4v16M15 4v16",
        "list" => "M3 6h2m4 0h12M3 12h2m4 0h12M3 18h2m4 0h12",
        "ideas" => "M9 18c0-4-4-4-4-9a7 7 0 1 1 14 0c0 5-4 5-4 9zM10 21h4",
        "docs" => "M5 3h9l5 5v13H5ZM14 3v5h5M8 12h8m-8 4h5",
        "discussion" => "M4 4h16v13H9l-5 4zM8 9h8m-8 4h5",
        "notifications" => "M4 17h16l-2-4V9a6 6 0 1 0-12 0v4zM10 21h4",
        "settings" => "M3 7h4m4 0h10M3 17h10m4 0h4M7 5h4v4H7zM13 15h4v4h-4z",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0m-2 5 6 6",
        "project" => "M3 6h7l2 3h9v11H3z",
        "trash" => "M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
        "menu" => "M3 4h18v16H3zM10 4v16",
        "plus" => "M12 4v16m-8-8h16",
        "arrow" => "M4 12h16m-7-7 7 7-7 7",
        _ => "M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0",
    };
    view!{<svg class="icon" aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d=d/></svg>}.into_any()
}
pub fn label(c: Ctx, key: &str) -> String {
    let text = match key {
        "home" => c.t("Home", "Главная"),
        "board" => c.t("Board", "Доска"),
        "list" => c.t("All tickets", "Все задачи"),
        "mine" => c.t("My tickets", "Мои задачи"),
        "ideas" => c.t("Ideas", "Идеи"),
        "notifications" => c.t("Notifications", "Уведомления"),
        "inbox" => c.t("Inbox", "Входящие"),
        "entry" => c.t("Source message", "Исходное сообщение"),
        "docs" => c.t("Docs", "Документы"),
        "discussion" => c.t("Discussions", "Обсуждения"),
        "project" => c.t("Project", "Проект"),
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
