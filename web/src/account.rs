use super::*;

fn password(c: Ctx, new_pass: bool) -> AnyView {
    view!{<Field label=if new_pass{c.t("Password · 12+ characters","Пароль · минимум 12 символов")}else{c.t("Password","Пароль")}>
        <input name="password" type="password" autocomplete=if new_pass{"new-password"}else{"current-password"} class="ak-input" required minlength=if new_pass{12}else{1} maxlength="256"/>
    </Field>}.into_any()
}

fn otp(c: Ctx, required: bool) -> AnyView {
    view!{<Field label=c.t("One-time code","Одноразовый код")>
        <input class="ak-input" type="text" name="otp" autocomplete="one-time-code" required=required/>
    </Field>}.into_any()
}
pub fn reauth(c: Ctx) -> AnyView {
    let enabled = c.me.with_untracked(|v| yes(&v["user"], "totp"));
    view! { {password(c,false)} {enabled.then(||otp(c,true))} }.into_any()
}
pub fn confirmed(f: &FormData, mut v: V) -> V {
    v["password"] = val(f, "password").into();
    if !val(f, "otp").is_empty() {
        v["otp"] = val(f, "otp").into();
    }
    v
}

pub fn sign_in(c: Ctx) -> AnyView {
    let fresh = c.me.with_untracked(|m| yes(m, "bootstrap"));
    let hash = window().location().hash().unwrap_or_default();
    let invite = hash
        .strip_prefix("#invite=")
        .unwrap_or_default()
        .to_string();
    let page = RwSignal::new(if fresh {
        "bootstrap"
    } else if invite.is_empty() {
        "login"
    } else {
        "join"
    });
    view!{
        <main class="auth">
        <div class="auth-bar"><div class="brand"><img width="34" height="30" src="/mark.svg" alt=""/>"10Tickets"</div>
          {action(c.t("Русский","English"),move ||c.ru.update(|v|*v = !*v))}</div>
        <section class="access">
            <div class="print" aria-hidden="true">
                <div class="stock"><span>"10 / T"</span><span>"№ 0001"</span></div>
                <svg viewBox="0 0 360 270" fill="none">
                    <defs><pattern id="lines" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(30)"><path d="M0 0v5" stroke="currentColor" stroke-width="2"/></pattern></defs>
                    <path fill="url(#lines)" d="M12 75 93 21h42v228H62V111l-50 30z"/>
                    <path fill="currentColor" fill-rule="evenodd" d="M247 16C119 16 119 254 247 254S375 16 247 16ZM247 71C288 71 288 199 247 199S206 71 247 71Z"/>
                </svg>
                <div class="stock stub"><b>"10T"</b><i></i></div>
            </div>
            {move ||{
                let mode=page.get();
                let start=mode=="bootstrap";
                let join=mode=="join";
                let recover=mode=="recover";
                let login=mode=="login";
                let title=match mode{
                    "bootstrap"=>c.t("Create your workspace","Создайте пространство"),
                    "join"=>c.t("Join a workspace","Войти по приглашению"),
                    "recover"=>c.t("Recover your account","Восстановить доступ"),
                    _=>c.t("Sign in","Войти")
                };
                let invite=invite.clone();
                view!{
                <form id=mode class="stack" method="post" on:submit=move |e|{
                    let f=form(e);
                    let user=val(&f,"username");
                    if recover{
                        c.submit("recover_account",json!({"username":user,"recovery_code":val(&f,"recovery_code"),"new_password":val(&f,"password")}),move |v|{
                            page.set("login");
                            c.show_secret(c.t("New recovery code","Новый код восстановления"),&txt(&v,"recovery_code"));
                        });return;
                    }
                    let mut data=confirmed(&f,json!({"username":user}));
                    if start{for k in ["workspace","project","key","setup_key"]{data[k]=val(&f,k).into();}}
                    if join{data["invite"]=val(&f,"invite").into();}
                    c.submit(if join{"accept_invite"}else{mode},data,move |v|{
                        if join{let _=window().history().and_then(|h|h.replace_state_with_url(&JsValue::NULL,"",Some("/")));}
                        c.enter(v);
                    });
                }>
                    <h1>{title}</h1>
                    {start.then(||view!{
                        <p>{c.t("Enter the key from your server’s setup.key file or TEN_SETUP_KEY.","Введите ключ из файла setup.key на сервере или из TEN_SETUP_KEY.")}</p>
                        <Field label=c.t("Setup key","Ключ настройки")><input class="ak-input" name="setup_key" autocomplete="off" type="password" required/></Field>
                    })}
                    {join.then(||input("invite",c.t("Invitation code","Код приглашения"),invite,true))}
                    <Field label=c.t("Username","Имя пользователя")>
                        <input name="username" class="ak-input" autocomplete="username" required minlength="2" maxlength="48" autocapitalize="none" spellcheck="false"/>
                    </Field>
                    {recover.then(||input("recovery_code",c.t("Recovery code","Код восстановления"),"",true))}
                    {password(c,!login)}
                    {login.then(||view!{<details><summary>{c.t("Use a one-time code","Ввести одноразовый код")}</summary>{otp(c,false)}</details>})}
                    {start.then(||view!{
                        {input("workspace",c.t("Workspace name","Пространство"),"",true)}
                        <div class="duo">
                            {input("project",c.t("First project","Первый проект"),"",true)}
                            {input("key",c.t("Project key","Ключ проекта"),"TEN",true)}
                        </div>
                    })}
                    {submit(c,if start{c.t("Create workspace","Создать пространство")}else{title})}
                    {(!start).then(||view!{<div class="line">
                        {if login{
                            view!{
                                {action(c.t("Join workspace","Присоединиться"),move ||page.set("join"))}
                                {action(c.t("Forgot password?","Забыли пароль?"),move ||page.set("recover"))}
                            }.into_any()
                        }else{action(c.t("Back to sign in","Назад ко входу"),move ||page.set("login"))}}
                    </div>})}
                </form>}
            }}
        </section>
        </main>
    }.into_any()
}

pub fn settings(c: Ctx) -> AnyView {
    let user = c.me.with_untracked(|m| m["user"].clone());
    let proposed = RwSignal::new(c.theme.get_untracked());
    let totp = yes(&user, "totp");
    view!{<div class="columns">
        <form id="preferences" class="stack panel" on:submit=move |e|{
            let f=form(e);
            c.submit("update_profile",json!({"display_name":val(&f,"display_name"),"avatar":val(&f,"avatar"),"theme":val(&f,"theme"),"locale":val(&f,"locale"),"density":val(&f,"density")}),move |v|{
                c.profile(v);c.refresh();
            });
        }>
            <h2>{c.t("Your profile","Ваш профиль")}</h2>
            {input("display_name",c.t("Display name","Отображаемое имя"),txt(&user,"display_name"),true)}
            {input("avatar",c.t("Avatar · initials or emoji","Аватар · инициалы или эмодзи"),txt(&user,"avatar"),false)}
            <div class="duo">
                {pick("locale",c.t("Language","Язык"),pairs(&[("en","English"),("ru","Русский")]),txt(&user,"locale"))}
                {pick("density",c.t("Density","Плотность"),pairs(&[("compact",c.t("Compact","Компактная")),("comfortable",c.t("Comfortable","Обычная"))]),txt(&user,"density"))}
            </div>
            {submit(c,c.t("Save preferences","Сохранить настройки"))}
            <ThemeSelector name="theme" label=c.t("Theme","Тема") selected=proposed preview=ThemePreview::Swatches on_change=Callback::new(move |v:ThemeId|{proposed.set(v);c.theme.set(v);})/>
        </form>
        <div class="stack">
            <section class="stack panel">
                <h2>{c.t("Personal tokens","Личные токены")}</h2>
                <p>{c.t("Harnesses act as you. Their actions show your name and token label.","Действия от вашего имени помечаются названием токена.")}</p>
                {load(c,"list_tokens",json!({}),move |v|items(&v).into_iter().map(|token|{
                    let id=num(&token,"id");
                    view!{
                        <details><summary>{txt(&token,"label")}" · "{if token["mode"]=="write"{c.t("Read/write","Чтение и запись")}else{c.t("Read only","Только чтение")}}</summary>
                            <small>{c.t("Last used: ","Последний доступ: ")}{timestamp(&token["last_used"])}</small>
                            {revoke(c,"revoke_token",json!({"token_id":id}))}
                        </details>
                    }
                }).collect_view().into_any())}
                <form class="stack" id="create-token" on:submit=move |e|{
                    let f=form(e);
                    c.submit("create_token",confirmed(&f,json!({"label":val(&f,"label"),"mode":val(&f,"mode")})),move |v|{
                        c.show_secret(c.t("Personal token","Личный токен"),&txt(&v,"token"));reset_form("create-token");c.refresh();
                    });
                }>
                    <div class="duo">
                    {input("label",c.t("Agent label","Метка агента"),"Codex",true)}
                    {pick("mode",c.t("Access","Доступ"),pairs(&[("read",c.t("Read only","Чтение")),("write",c.t("Read/write","Чтение и запись"))]),"read".into())}
                    </div>
                    {reauth(c)}
                    {submit(c,c.t("Create token","Создать токен"))}
                </form>
            </section>
            <section class="panel stack">
                <h2>{c.t("Sessions","Сеансы")}</h2>
                {load(c,"list_sessions",json!({}),move |v|items(&v).into_iter().map(|s|{
                    let id=s["id"].clone();
                    view!{<details><summary>{timestamp(&s["created_at"])}{yes(&s,"current").then_some(c.t(" · This session"," · Текущий сеанс"))}</summary>
                        {revoke(c,"revoke_session",json!({"session_id":id}))}
                    </details>}
                }).collect_view().into_any())}
                {action(c.t("Sign out","Выйти"),move ||c.submit("logout",json!({}),move |_|{let _=window().location().replace("/");}))}
            </section>
            <section class="panel stack">
                <h2>{c.t("Two-factor sign-in","Двухфакторная аутентификация")}</h2>
                {(!totp).then(||view!{<form class="stack" on:submit=move |e|{
                    let f=form(e);c.submit("begin_totp",confirmed(&f,json!({})),move |v|{reset_form("start-totp");c.show_secret(c.t("Authenticator key","Ключ приложения"),&txt(&v,"secret"));});
                } id="start-totp">
                    {password(c,false)}
                    {submit(c,c.t("Get authenticator key","Получить ключ"))}
                </form>})}
                <form class="stack" on:submit=move |e|{
                    let f=form(e);
                    c.submit(if totp{"disable_totp"}else{"enable_totp"},confirmed(&f,json!({})),move |v|{
                        if totp{c.show_secret(c.t("New recovery code","Новый код восстановления"),&txt(&v,"recovery_code"));}else{c.show_secret(c.t("Recovery codes","Коды восстановления"),&strings(&v,"recovery_codes","\n"));}
                        c.me.update(|m|m["user"]["totp"]=(!totp).into());c.session.update(|n|*n+=1);
                    });
                }>
                    {password(c,false)}{otp(c,true)}
                    {submit(c,if totp{c.t("Disable 2FA","Отключить 2FA")}else{c.t("Enable 2FA","Включить 2FA")})}
                </form>
            </section>
        </div>
    </div>}.into_any()
}
fn revoke(c: Ctx, op: &'static str, data: V) -> AnyView {
    view! {<form class="stack" on:submit=move |e|c.change(op,confirmed(&form(e),data.clone()))>
        {reauth(c)}
        {submit(c,c.t("Revoke","Отозвать"))}
    </form>}
    .into_any()
}
pub fn reset_form(id: &str) {
    if let Some(f) = document()
        .get_element_by_id(id)
        .and_then(|f| f.dyn_into::<HtmlFormElement>().ok())
    {
        f.reset();
    }
}
