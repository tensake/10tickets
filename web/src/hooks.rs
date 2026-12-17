use super::*;
use account::{confirmed, reauth};
use records::paged;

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
                c.submit("create_webhook",confirmed(&f,json!({"project_id":pid,"url":val(&f,"url")})),move |v|{
                    c.show_secret(c.t("Signing secret","Ключ подписи"),&txt(&v,"secret"));
                    account::reset_form("new-hook"); c.refresh();
                });
            }>
                <Field label="HTTPS URL"><input type="url" name="url" class="ak-input" placeholder="https://…" required/></Field>
                {reauth(c)}
                {submit(c,c.t("Create webhook","Создать вебхук"))}
            </form>
            {paged(c,"list_webhooks",json!({"project_id":pid}),move |v|items(v).iter().map(|h|{
                let hid=num(h,"id");
                let enabled=h["disabled_at"].is_null();
                let show=RwSignal::new(false);
                view!{<article class="stack">
                    <span>{txt(h,"url")}</span>
                    {if enabled{
                        view!{<form class="stack" method="post" on:submit=move |e|{
                            let f=form(e);let disable=val(&f,"operation")=="disable";
                            if disable&&!window().confirm_with_message(c.t("Disable this endpoint and cancel pending deliveries?","Отключить этот адрес и отменить отправку?")).unwrap_or(false){return;}
                            c.change(if disable{"disable_webhook"}else{"test_webhook"},confirmed(&f,json!({"project_id":pid,"webhook_id":hid})));
                        }>
                            {pick("operation",c.t("Action","Действие"),pairs(&[("test",c.t("Send a test","Тестовая отправка")),("disable",c.t("Disable","Отключить"))]),"test".into())}
                            {reauth(c)}{submit(c,c.t("Apply","Применить"))}
                        </form>}.into_any()
                    }else{view!{<small>{c.t("Disabled","Отключено")}</small>}.into_any()}}
                    {action(c.t("Delivery history","История доставки"),move ||show.update(|v|*v = !*v))}
                    {move ||show.get().then(||deliveries(c,hid,enabled))}
                </article>}
            }).collect_view().into_any())}
        </div>})}
    </section>}.into_any()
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
