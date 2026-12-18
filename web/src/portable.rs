use super::*;

pub fn panel(c: Ctx, admin: bool) -> AnyView {
    let pid = c.pid();
    let pending = RwSignal::new(false);
    let stats = RwSignal::new(false);
    let start = move |format: &'static str| {
        if pending.get_untracked() {
            return;
        }
        pending.set(true);
        c.error.set(String::new());
        spawn_local(async move {
            let result = collect(c, pid, format, pending).await;
            if pending.try_set(false).is_none()
                && let Err(message) = result
            {
                c.error.set(message);
            }
        });
    };
    view! {<section class="panel stack">
        <details><summary>{c.t("Export project","Экспорт проекта")}</summary>
            <div class="stack">
                <small>{c.t("Includes attachment metadata, not file contents. Stay here until the download starts.","Экспортируются сведения о файлах, но не их содержимое. Дождитесь начала загрузки.")}</small>
                <div class="line">
                    <Button variant=ButtonVariant::Outline disabled=pending on_press=Callback::new(move |_|start("json"))>"JSON"</Button>
                    <Button variant=ButtonVariant::Outline disabled=pending on_press=Callback::new(move |_|start("markdown"))>"Markdown"</Button>
                    {move ||pending.get().then(||view!{<LoadingSpinner label=c.t("Preparing export","Подготовка экспорта")/>})}
                </div>
            </div>
        </details>
        {admin.then(||view!{
            <button type="button" class="disclosure" aria-expanded=move ||stats.get().to_string() on:click=move |_|stats.update(|v|*v = !*v)>{c.t("Diagnostics","Диагностика")}</button>
            {move ||stats.get().then(||load(c,"diagnostics",json!({"project_id":pid}),move |v|view!{
                <div class="stack">
                    <small>"10Tickets v"{txt(&v,"version")}" · SQLite "{txt(&v,"sqlite")}" · "{txt(&v,"journal_mode")}</small>
                    {[
                        ("tickets",c.t("Tickets","Задачи")),("inbox",c.t("Inbox","Входящие")),
                        ("documents",c.t("Documents","Документы")),("comments",c.t("Comments","Комментарии")),
                        ("attachments",c.t("Attachments","Файлы")),("events",c.t("Events","События"))
                    ].iter().filter(|(key,_)|visible_section(key)).map(|(key,title)|view!{<div class="spread"><span>{*title}</span><code>{num(&v["records"],key)}</code></div>}).collect_view()}
                </div>
            }.into_any()))}
        })}
    </section>}.into_any()
}

/// Page on the server's snapshot cursor. Never download a partial export.
/// Keep only the current page in Rust and impose a browser-side size ceiling.
async fn collect(c: Ctx, pid: i64, format: &str, pending: RwSignal<bool>) -> Result<(), String> {
    let json = format == "json";
    let parts = js_sys::Array::new();
    let mut total = 0;
    let mut cursor = V::Null;
    let mut separator = "";
    if json {
        parts.push(&format!(r#"{{"schema_version":1,"project_id":{pid},"items":["#).into());
    }
    loop {
        let v = c
            .call(
                "export_project",
                json!({"project_id":pid,"format":format,"cursor":cursor,"limit":100}),
            )
            .await?;
        if pending.is_disposed() {
            return Ok(());
        }
        let mut page = String::new();
        if json {
            for item in items(&v) {
                page.push_str(separator);
                page.push_str(&item.to_string());
                separator = ",";
            }
        } else {
            page = txt(&v, "markdown");
        }
        total += page.len();
        if total > 64 * 1024 * 1024 {
            return Err(c
                .t(
                    "Export exceeds 64 MiB. Use the paginated API.",
                    "Экспорт превышает 64 МиБ. Используйте постраничный API.",
                )
                .into());
        }
        parts.push(&page.into());
        cursor = v["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    if json {
        parts.push(&"]}".into());
    }
    download(
        parts,
        format!("10tickets-{pid}.{}", if json { "json" } else { "md" }),
    )
    .map_err(|_| {
        c.t("Download failed.", "Не удалось скачать файл.")
            .to_string()
    })
}
fn download(parts: js_sys::Array, name: String) -> Result<(), JsValue> {
    let link = document()
        .create_element("a")?
        .unchecked_into::<web_sys::HtmlAnchorElement>();
    let file = web_sys::Blob::new_with_str_sequence(&parts)?;
    let url = web_sys::Url::create_object_url_with_blob(&file)?;
    link.set_download(&name);
    link.set_href(&url);
    link.click();
    set_timeout(
        move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        },
        std::time::Duration::from_secs(30),
    );
    Ok(())
}
