use super::*;
use wasm_bindgen_futures::JsFuture;

fn prompt(origin: &str) -> String {
    format!(
        "Add 10Tickets as a persistent MCP server named tentickets in this client's user settings. Preserve existing settings.

Streamable HTTP: {origin}/mcp
Authorization: Bearer [TOKEN]

Use bearer auth only. Disable OAuth for this server. Save the token in a private secret store or TEN_TICKETS_TOKEN environment variable and reference it in config. Never print it, commit it or send it to another origin.

Reload MCP, wait for discovery and verify with list_projects. Follow the server instructions. Report any required restart or manual step. Leave tracker data unchanged."
    )
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=tenAgentBurst)]
    fn burst(dialog: &web_sys::HtmlDialogElement);
}

pub fn connect(c: Ctx) -> AnyView {
    let open = RwSignal::new(false);
    let title = c.t("Connect Agent", "Подключить агента");
    let connected = Memo::new(move |_| c.me.with(|m| yes(&m["user"], "has_tokens")));
    view! {
        {move ||(!connected.get()).then(||view!{
            <Button variant=ButtonVariant::Secondary accessible_label=title
                on_press=Callback::new(move |_|open.set(true))
                attr:id="connect-agent" attr:aria-haspopup="dialog">
                {icon("agent")}<span class="agent-label">{title}</span>
                <span class="agent-shine" aria-hidden="true"></span>
                <span class="agent-horror" aria-hidden="true"></span>
                <span class="agent-pop" aria-hidden="true">"☢️"</span>
            </Button>
        })}
        // Keep the dialog alive for clipboard retries after the trigger disappears.
        {move ||open.get().then(||dialog(c,open,title))}
    }
    .into_any()
}

fn dialog(c: Ctx, open: RwSignal<bool>, title: &'static str) -> AnyView {
    let origin = window().location().origin().unwrap_or_default();
    let preview = prompt(&origin);
    let template = preview.clone();
    let available = !origin.is_empty()
        && window().is_secure_context()
        && !window().navigator().clipboard().is_undefined();
    // This owner is disposed on close. Never render or persist the expanded prompt.
    let token = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let copied = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let issued = move || token.with(|s| !s.is_empty());
    let submit = move |e| {
        let f = form(e);
        if !available || busy.get_untracked() {
            return;
        }
        busy.set(true);
        copied.set(false);
        error.set(String::new());
        let request = token
            .with_untracked(|s| s.is_empty())
            .then(|| account::token_request(&f, "write"));
        let preview = template.clone();
        spawn_local(async move {
            if let Some(data) = request {
                match c.call("create_token", data).await {
                    Ok(v) => {
                        if token.is_disposed() {
                            return;
                        }
                        token.set(txt(&v, "token"));
                        account::reset_form("agent-form");
                        if c.route
                            .with_untracked(|r| r.page == "settings" && r.tab == "authentication")
                        {
                            c.updates();
                        }
                    }
                    Err(message) => {
                        error.set(message);
                        busy.set(false);
                        return;
                    }
                }
            }
            let message = token.with_untracked(|secret| preview.replace("[TOKEN]", secret));
            let write = window().navigator().clipboard().write_text(&message);
            // Browsers requiring a fresh gesture can retry with the same token.
            if JsFuture::from(write).await.is_ok() {
                copied.set(true);
            } else {
                error.set(c.t("Token created. Allow clipboard access and retry, or revoke it in Settings.",
                    "Токен создан. Разрешите доступ к буферу обмена и повторите попытку или отзовите токен в настройках.").into());
            }
            busy.set(false);
        });
    };
    let dialog = NodeRef::<leptos::html::Dialog>::new();
    request_animation_frame(move || {
        if let Some(el) = dialog.get_untracked()
            && el.show_modal().is_ok()
        {
            burst(&el);
        }
    });
    view! {
        <dialog id="agent-dialog" node_ref=dialog aria-labelledby="agent-title"
            on:cancel=move |e:web_sys::Event|if busy.get_untracked(){e.prevent_default();}
            on:close=move |_|{
                if !token.with_untracked(String::is_empty) {
                    token.set(String::new());
                    focus("search");
                }
                open.set(false);
            }>
            <div class="spread">
                <h1 id="agent-title">{icon("agent")}{title}</h1>
                <form method="dialog"><button aria-label=c.t("Close","Закрыть") disabled=move ||busy.get()>{icon("close")}</button></form>
            </div>
            <p>{c.t("Paste this prompt into a trusted agent with MCP support.","Вставьте запрос в доверенный агент с поддержкой MCP.")}</p>
            <pre lang="en" tabindex="0" role="region" aria-label=c.t("Setup prompt","Запрос для настройки")><code>{preview}</code></pre>
            <p class="agent-note">{c.t("Copying replaces [TOKEN] with a personal read/write token. The agent can act as you across your projects. Clipboard and chat history may keep a copy.",
                "При копировании [TOKEN] заменяется личным токеном для чтения и записи. Агент сможет действовать от вашего имени во всех проектах. Токен может остаться в истории чата и буфера обмена.")}</p>
            <form id="agent-form" method="post" class="stack" on:submit=submit>
                {move ||(!issued() && available).then(||view!{
                    <fieldset disabled=move ||busy.get()>
                        <Field label=c.t("Agent label","Метка агента")>
                            <input class="ak-input" name="label" value="Agent" required maxlength="64" autofocus/>
                        </Field>
                        {account::reauth(c)}
                    </fieldset>
                })}
                <div role="alert">{move ||if available{error.get()}else{c.t("Copy requires HTTPS or localhost and clipboard access.","Для копирования нужны HTTPS или localhost и доступ к буферу обмена.").into()}}</div>
                <div role="status">{move ||copied.get().then(||c.t("Prompt copied. Paste it into your agent.","Запрос скопирован. Вставьте его в агент."))}</div>
                <div class="spread">
                    <small>{c.t("Revoke in Settings → Authentication","Отозвать в Настройках → Аутентификация")}</small>
                    <button class="primary" type="submit" disabled=!available aria-disabled=move ||(!available ||busy.get()).to_string()>
                        {move ||icon(if copied.get(){"check"}else{"copy"})}
                        {move ||if busy.get(){c.t("Copying…","Копирование…")}else if issued(){c.t("Copy again","Скопировать ещё раз")}else{c.t("Create token & copy prompt","Создать токен и скопировать запрос")}}
                    </button>
                </div>
            </form>
        </dialog>
    }.into_any()
}
