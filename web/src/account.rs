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
pub fn token_request(f: &FormData, mode: &str) -> V {
    confirmed(f, json!({"label":val(f,"label"),"mode":mode}))
}

pub fn confirmed(f: &FormData, mut v: V) -> V {
    v["password"] = val(f, "password").into();
    if !val(f, "otp").is_empty() {
        v["otp"] = val(f, "otp").into();
    }
    v
}

fn languages() -> Vec<(String, String)> {
    pairs(&[("en", "English"), ("ru", "Русский"), ("ja", "日本語")])
}

pub fn sign_in(c: Ctx) -> AnyView {
    let open = c.me.with_untracked(|m| yes(m, "registration_open"));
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
          <select class="ak-input" aria-label=c.t("Language","Язык") on:change=move |e|c.lang.set(match event_target_value(&e).as_str(){"ru"=>"ru","ja"=>"ja",_=>"en"})>
              {options(languages(),c.lang.get_untracked().into())}
          </select></div>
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
                    "join"=>c.t("Create account","Создать аккаунт"),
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
                    let op=if join {
                        let raw=val(&f,"invite");
                        let code=raw.split("#invite=").last().unwrap_or_default().trim();
                        if !code.is_empty(){data["invite"]=code.into();}
                        if code.is_empty()||code.starts_with("reg_"){"register"}else{"accept_invite"}
                    }else{mode};
                    c.submit(op,data,move |v|{
                        if join{let _=window().history().and_then(|h|h.replace_state_with_url(&JsValue::NULL,"",Some("/")));}
                        c.enter(v);
                    });
                }>
                    <h1>{title}</h1>
                    {start.then(||view!{
                        <p>{c.t("Enter the key from your server’s setup.key file or TEN_SETUP_KEY.","Введите ключ из файла setup.key на сервере или из TEN_SETUP_KEY.")}</p>
                        <Field label=c.t("Setup key","Ключ настройки")><input class="ak-input" name="setup_key" autocomplete="off" type="password" required/></Field>
                    })}
                    {join.then(||view!{
                        {(!open).then(||view!{<p>{c.t("Registration is by invitation. Ask the instance admin for a code.","Регистрация по приглашению. Запросите код у администратора сервера.")}</p>})}
                        {input("invite",if open{c.t("Invitation code (optional)","Код приглашения (необязательно)")}else{c.t("Invitation code","Код приглашения")},invite,!open)}
                    })}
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
                                {action(if open{c.t("Create account","Создать аккаунт")}else{c.t("Use invitation code","Ввести код приглашения")},move ||page.set("join"))}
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

fn authentication(c: Ctx) -> AnyView {
    let totp = c.me.with_untracked(|m| yes(&m["user"], "totp"));
    view!{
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
                    c.submit("create_token",token_request(&f,&val(&f,"mode")),move |v|{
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
    }.into_any()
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

pub fn settings(c: Ctx) -> AnyView {
    let wid = c.work.get_untracked();
    let workspace = c.ws.with_untracked(|ws| {
        ws.iter()
            .find(|w| num(w, "id") == wid)
            .cloned()
            .unwrap_or_default()
    });
    let admin = matches!(workspace["role"].as_str(), Some("admin" | "owner"));
    let mut pages = vec![
        ("profile", c.t("Profile", "Профиль")),
        ("appearance", c.t("Appearance", "Внешний вид")),
        ("authentication", c.t("Authentication", "Аутентификация")),
    ];
    if c.me.with_untracked(|m| yes(&m["user"], "instance_admin")) {
        pages.push(("users", c.t("Users", "Пользователи")));
    }
    if admin {
        pages.push(("invites", c.t("Invites", "Приглашения")));
    }
    let tab = c.route.with_untracked(|r| r.tab.clone());
    let current = pages
        .iter()
        .find(|(key, _)| *key == tab)
        .map(|p| p.0)
        .unwrap_or("profile");
    let items = pages
        .into_iter()
        .map(|(key, name)| NavItem::new(key, name, c.href(&format!("settings/{key}"))))
        .collect::<Vec<_>>();
    view! {
        <div class="settings-layout">
            <NavList items=items current=current.to_owned() label=label(c,"settings")/>
            <div class="stack">
                {match current{
                    "profile"=>profile(c),
                    "authentication"=>authentication(c),
                    "users"=>users(c),
                    "invites"=>invites(c,workspace),
                    _=>appearance(c)
                }}
            </div>
        </div>
    }
    .into_any()
}

fn users(c: Ctx) -> AnyView {
    records::paged(c, "list_users", json!({}), move |v| {
        let open = yes(v, "registration_open");
        let codes = rows(v, "invites");
        let accounts = items(v);
        view!{
            <Section class="stack">
                <div class="spread">
                    <h2>{c.t("Instance registration","Регистрация на сервере")}</h2>
                    <Badge tone=if open{Tone::Warning}else{Tone::Info}>{if open {c.t("Public","Открыта")}else{c.t("Invite only","По приглашению")}}</Badge>
                </div>
                <p>{c.t("Public registration lets anyone create an account. New accounts start without workspace access.","При открытой регистрации любой может создать аккаунт. Новые аккаунты не получают доступ к пространствам.")}</p>
                <form id="registration" method="post" class="stack" on:submit=move |e|{
                    let f=form(e);
                    c.submit("set_registration",confirmed(&f,json!({"registration_open":f.has("registration_open")})),move |_|{reset_form("registration");c.refresh();});
                }>
                    <Checkbox name="registration_open".to_string() checked=open label=c.t("Allow public registration","Разрешить открытую регистрацию")/>
                    {reauth(c)}
                    {submit(c,c.t("Save registration settings","Сохранить настройки регистрации"))}
                </form>
            </Section>
            <Section class="stack">
                <h2>{c.t("Registration codes","Коды регистрации")}</h2>
                <p>{c.t("Each code creates one account and expires in 48 hours. Use Invites to grant access to a workspace.","Каждый код создаёт один аккаунт и действует 48 часов. Доступ к пространству выдаётся в разделе «Приглашения».")}</p>
                <form id="registration-invite" class="stack" method="post" on:submit=move |e|{
                    c.submit("create_registration_invite",confirmed(&form(e),json!({})),move |v|{
                        c.show_secret(c.t("Invitation code","Код приглашения"),&txt(&v,"invite"));
                        reset_form("registration-invite");c.refresh();
                    });
                }>
                    {reauth(c)}
                    {submit(c,c.t("Generate registration code","Создать код регистрации"))}
                </form>
                {codes.iter().map(|code|view!{
                    <details><summary>{format!("#{} · {} {}",code["id"],c.t("Expires","До"),timestamp(&code["expires_at"]))}</summary>
                        {revoke(c,"revoke_registration_invite",json!({"invite_id":code["id"]}))}
                    </details>
                }).collect_view()}
            </Section>
            <Section class="stack" title=c.t("Users","Пользователи")>
                {accounts.iter().map(|user|view!{
                    <div class="spread">
                        <div><b>{txt(user,"display_name")}</b>" @"{txt(user,"username")}</div>
                        {(num(user,"id")==c.uid()).then(||view!{<Badge tone=Tone::Info>{c.t("Instance admin","Администратор сервера")}</Badge>})}
                        <small>{timestamp(&user["created_at"])}</small>
                    </div>
                }).collect_view()}
            </Section>
        }.into_any()
    })
}

pub fn invites(c: Ctx, workspace: V) -> AnyView {
    let wid = num(&workspace, "id");
    let mut roles = vec!["member", "viewer"];
    if workspace["role"] == "owner" {
        roles.push("admin");
    }
    let name = txt(&workspace, "name");
    view!{
        <Section class="stack">
            <h2>{c.t("Invite to ","Пригласить в ")}{name}</h2>
            <p>{c.t("Each code works once and expires in 48 hours. Confirm with your password to generate one.","Код действует один раз в течение 48 часов. Подтвердите действие паролем.")}</p>
            <p>{c.t("Existing users can join from Workspace. When registration is closed, only invites from the instance admin can also create accounts.","Пользователи с аккаунтом могут присоединиться в разделе «Пространство». При закрытой регистрации создать аккаунт можно только по приглашению администратора сервера.")}</p>
            <form id="invite" class="stack" method="post" on:submit=move |e|{
                let f=form(e);
                c.submit("create_invite",confirmed(&f,json!({"workspace_id":wid,"role":val(&f,"role")})),move |v|{
                    c.show_secret(c.t("Invitation code","Код приглашения"),&txt(&v,"invite"));
                    reset_form("invite");c.refresh();
                });
            }>
                {pick("role",c.t("Invite as","Роль приглашённого"),roles.into_iter().map(|k|(k.into(),label(c,k))).collect(),"member".into())}
                {reauth(c)}
                {icon_submit(c,"plus",c.t("Generate invite code","Создать код приглашения"))}
            </form>
        </Section>
        <Section title=c.t("Active invites","Активные приглашения")>
            {load(c,"list_invites",json!({"workspace_id":wid}),move |v|{
                if items(&v).is_empty(){return empty(c,c.t("No unused codes.","Нет неиспользованных кодов."));}
                items(&v).iter().map(|inv|view!{
                    <details><summary>{format!("#{} · {} · {} {}",inv["id"],label(c,&txt(inv,"role")),c.t("Expires","До"),timestamp(&inv["expires_at"]))}</summary>
                        {revoke(c,"revoke_invite",json!({"workspace_id":wid,"invite_id":inv["id"]}))}
                    </details>
                }).collect_view().into_any()
            })}
        </Section>
    }.into_any()
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_namespace=window,js_name=tenThumbnail)]
    async fn thumbnail(file: web_sys::File) -> Result<JsValue, JsValue>;
}

const PROFILE_COLORS: [&str; 10] = [
    "#e05a6d", "#d9822b", "#c79a1e", "#2f9e66", "#1e9a9a", "#3584e4", "#6366f1", "#8b5cf6",
    "#d64f9a", "#64748b",
];

fn profile(c: Ctx) -> AnyView {
    let user = c.me.with_untracked(|m| m["user"].clone());
    let preview = RwSignal::new(None::<V>);
    let loading = RwSignal::new(false);
    let saved = RwSignal::new(false);
    let display = RwSignal::new(txt(&user, "display_name"));
    let color = RwSignal::new(txt(&user, "profile_color"));
    let username = txt(&user, "username");
    let name = txt(&user, "username");
    view!{
        <Section class="stack">
            <h2>{c.t("Profile","Профиль")}</h2>
            <form id="profile" method="post" class="stack" on:input=move |_|saved.set(false) on:submit=move |e|{
                let f=form(e);
                if loading.get_untracked(){return;}
                let chosen_color=color.get_untracked();
                let mut fields=json!({"display_name":val(&f,"display_name"),"profile_color":chosen_color});
                if let Some(photo)=preview.get_untracked(){fields["photo"]=photo;}
                c.submit("update_profile",fields,move |_|{
                    saved.set(true);
                    preview.set(None);
                    c.reload_avatars();
                    if let Some(input)=document().get_element_by_id("photo").and_then(|el|el.dyn_into::<web_sys::HtmlInputElement>().ok()){input.set_value("");}
                });
            }>
                <div class="profile-head" class:has-profile-color=move || !color.get().is_empty() style=move || color_style(&color.get())>
                    {move ||{
                        let style=color_style(&color.get());
                        let has_color=!style.is_empty();
                        match preview.get(){
                            Some(V::String(data))=>view!{<img class="user-photo" class:has-profile-color=has_color style=style width="72" height="72" alt="" src=format!("data:image/jpeg;base64,{data}")/>}.into_any(),
                            Some(_)=>view!{<i class="monogram" class:has-profile-color=has_color style=style>{initials(&display.get(),&username)}</i>}.into_any(),
                            None=>{
                                let rev=c.avatars.with(|v|num(v,&c.uid().to_string()));
                                if rev>0{
                                    view!{<img class="user-photo" class:has-profile-color=has_color style=style width="72" height="72" loading="lazy" alt="" src=format!("/api/v1/avatar/{}?v={rev}",c.uid())/>}.into_any()
                                }else{
                                    view!{<i class="monogram" class:has-profile-color=has_color style=style>{initials(&display.get(),&username)}</i>}.into_any()
                                }
                            }
                        }
                    }}
                    <div><b class="profile-handle">"@"{name}</b>
                        <Field label=c.t("Choose photo · PNG, JPEG or WebP up to 8 MB","Фотография · PNG, JPEG или WebP до 8 МБ")>
                            <input class="ak-input" id="photo" name="photo" type="file" accept="image/png,image/jpeg,image/webp" disabled=loading
                                on:change=move |e|{
                                    let el=event_target::<web_sys::HtmlInputElement>(&e);
                                    let Some(file)=el.files().and_then(|f|f.get(0)) else{return;};
                                    loading.set(true);
                                    spawn_local(async move{
                                        let result=thumbnail(file).await;
                                        if loading.try_set(false).is_some(){return;}
                                        match result.ok().and_then(|v|v.as_string()){
                                            Some(data)=>preview.set(Some(data.into())),
                                            None=>{el.set_value("");preview.set(None);c.error.set(c.t("Choose a valid PNG, JPEG or WebP up to 8 MB.","Выберите PNG, JPEG или WebP до 8 МБ.").into());}
                                        }
                                    });
                                }/>
                        </Field>
                    </div>
                </div>
                {move ||(preview.with(|p|p.as_ref().is_some_and(V::is_string)) || c.me.with(|m|yes(&m["user"],"has_photo"))).then(||action(c.t("Remove photo","Удалить фото"),move ||{
                    preview.set(Some(V::Null));saved.set(false);c.dirty.set(true);
                    if let Some(el)=document().get_element_by_id("photo").and_then(|el|el.dyn_into::<web_sys::HtmlInputElement>().ok()){el.set_value("");}
                }))}
                <Field label=c.t("Display name","Отображаемое имя")><input class="ak-input" name="display_name" required value=display.get_untracked() on:input=move |e|display.set(event_target_value(&e))/></Field>
                <div class="stack tight profile-color-field">
                    <span class="ak-label">{c.t("Profile color","Цвет профиля")}</span>
                    <div class="color-swatches" role="group" aria-label=c.t("Profile color","Цвет профиля")>
                        <button type="button" class="color-swatch default-swatch" aria-pressed=move || color.get().is_empty().to_string()
                            title=c.t("Theme default","По умолчанию") aria-label=c.t("Theme default","По умолчанию")
                            on:click=move |_|{color.set(String::new());saved.set(false);c.dirty.set(true);}>
                            <span aria-hidden="true">"↺"</span>
                        </button>
                        {PROFILE_COLORS.into_iter().map(|hex|view!{
                            <button type="button" class="color-swatch" style=format!("--swatch:{hex}")
                                aria-pressed=move || (color.get()==hex).to_string()
                                aria-label=hex title=hex
                                on:click=move |_|{color.set(hex.into());saved.set(false);c.dirty.set(true);}>
                            </button>
                        }).collect_view()}
                        <label class="color-custom" title=c.t("Custom color","Свой цвет")>
                            <input type="color" name="profile_color_picker" aria-label=c.t("Custom color","Свой цвет")
                                prop:value=move || {let cur=color.get(); if cur.is_empty(){"#6366f1".into()}else{cur}}
                                on:input=move |e|{color.set(event_target_value(&e).to_ascii_lowercase());saved.set(false);c.dirty.set(true);}/>
                            <span>{move || {let cur=color.get(); if cur.is_empty(){c.t("Custom","Свой").into()}else{cur}}}</span>
                        </label>
                    </div>
                </div>
                <div class="line">
                    <Button kind=ButtonType::Submit disabled=Signal::derive(move ||c.busy.get()||loading.get()||c.saving.get())>{c.t("Save profile","Сохранить профиль")}</Button>
                    <span role="status">{move ||saved.get().then_some(c.t("Profile saved","Профиль сохранён"))}</span>
                </div>
            </form>
        </Section>
    }.into_any()
}

// Coalesce rapid changes and keep writes in order even when the settings page unmounts.
fn preference(c: Ctx, key: &str, value: V) {
    c.pending_preferences
        .update(|pending| pending[key] = value.clone());
    c.me.update(|m| m["user"][key] = value);
    if c.saving.get_untracked() {
        return;
    }
    c.saving.set(true);
    c.save_failed.set(false);
    spawn_local(async move {
        loop {
            let pending = c.pending_preferences.get_untracked();
            c.pending_preferences.set(V::Null);
            match c.call("update_profile", pending.clone()).await {
                Ok(v) => {
                    if c.pending_preferences.with_untracked(V::is_null) {
                        c.profile(v);
                        break;
                    }
                }
                Err(e) => {
                    c.save_failed.set(true);
                    c.error.set(e);
                    c.pending_preferences.update(|next| {
                        for (k, v) in pending.as_object().unwrap() {
                            if next.get(k).is_none() {
                                next[k] = v.clone();
                            }
                        }
                    });
                    break;
                }
            }
        }
        c.saving.set(false);
    });
}

fn appearance(c: Ctx) -> AnyView {
    let user = c.me.with_untracked(|m| m["user"].clone());
    let selected = RwSignal::new(c.theme.get_untracked());
    let tabs = RwSignal::new(shell::tabs(&user));
    let locale = txt(&user, "locale");
    let density = txt(&user, "density");
    view!{
        <div id="preferences" class="stack" on:input=move |e|e.stop_propagation()>
            <Section class="stack">
                <div class="spread"><h2>{c.t("Appearance","Внешний вид")}</h2>
                    <small role="status">{move ||if c.saving.get(){c.t("Saving…","Сохранение…")}else if c.save_failed.get(){c.t("Changes not saved","Изменения не сохранены")}else{c.t("Changes save automatically","Настройки сохраняются автоматически")}}</small>
                </div>
                <div class="duo" on:change=move |e|{
                    let el=event_target::<web_sys::HtmlSelectElement>(&e);
                    if el.name()=="density"{c.compact.set(el.value()=="compact");}
                    preference(c,&el.name(),el.value().into());
                }>
                    {pick("locale",c.t("Language","Язык"),languages(),locale)}
                    {pick("density",c.t("Density","Плотность"),pairs(&[("compact",c.t("Compact","Компактная")),("comfortable",c.t("Comfortable","Обычная"))]),density)}
                </div>
                <div class="spread snow-option">
                    <Checkbox name="snow".to_string() label=c.t("Snow","Снег") checked=Signal::derive(move || c.snow.get())
                        on_change=Callback::new(move |enabled:bool|preference(c,"snow",if enabled {"on"}else{"off"}.into()))/>
                    {move || if c.me.with(|m| matches!(m["user"]["snow"].as_str(),Some("on"|"off"))) {
                        action(c.t("Use seasonal dates","Включать по сезону"),move ||preference(c,"snow","auto".into()))
                    }else{
                        view!{<small>{c.t("Automatic · Dec 14 – Jan 14","Автоматически · 14 декабря – 14 января")}</small>}.into_any()
                    }}
                </div>
            </Section>
            <div class="appearance-grid">
            {tab_order(c,tabs)}
            <Section>
                <ThemeSelector name="theme" label=c.t("Theme","Тема") selected=selected preview=ThemePreview::Swatches on_change=Callback::new(move |theme:ThemeId|{
                    selected.set(theme);c.theme.set(theme);preference(c,"theme",theme.key().into());
                })/>
            </Section>
            </div>
        </div>
    }.into_any()
}

fn tab_order(c: Ctx, tabs: RwSignal<shell::Tabs>) -> AnyView {
    let drag = RwSignal::new(None::<&'static str>);
    let over = RwSignal::new(None::<&'static str>);
    let persist = move || {
        let names = tabs.with_untracked(|rows| {
            rows.iter()
                .map(|(key, show)| {
                    if *show {
                        key.to_string()
                    } else {
                        format!("-{key}")
                    }
                })
                .collect::<Vec<_>>()
        });
        preference(c, "navigation", json!(names));
    };
    let reorder = move |key: &str, to: usize| {
        tabs.update(|rows| {
            if let Some(from) = rows.iter().position(|(k, _)| *k == key)
                && to < rows.len()
            {
                let entry = rows.remove(from);
                rows.insert(to, entry);
            }
        });
        persist();
    };
    view!{
        <Section class="stack">
            <div class="spread"><h2>{c.t("Sidebar","Боковая панель")}</h2>
                {action(c.t("Restore defaults","Сбросить"),move ||{tabs.set(shell::tabs(&V::Null));persist();})}
            </div>
            <p>{c.t("Drag tabs or use the arrows to reorder them. Uncheck a tab to hide it.","Перетаскивайте разделы или используйте стрелки. Снимите отметку, чтобы скрыть раздел.")}</p>
            <div class="tab-order">
                <For each=move ||{tabs.get().into_iter().map(|(k,_)|k).collect::<Vec<_>>()} key=|k|*k children=move |key|{
                    let index=move ||tabs.with_untracked(|rows|rows.iter().position(|(k,_)|*k==key).unwrap_or_default());
                    let name=label(c,key);
                    let up=format!("{} · {}",name,c.t("Move up","Выше"));
                    let down=format!("{} · {}",name,c.t("Move down","Ниже"));
                    view!{
                        <div class="tab-option" data-tab=key draggable="true" class:over=move ||over.get()==Some(key)
                            on:dragstart=move |e|{
                                if let Some(data)=e.data_transfer(){let _=data.set_data("text/plain",key);}
                                drag.set(Some(key));
                            }
                            on:dragover=move |e|if drag.get_untracked().is_some(){e.prevent_default();over.set(Some(key));}
                            on:drop=move |e|{
                                e.prevent_default();
                                if let Some(src)=drag.get_untracked(){reorder(src,index());}
                                drag.set(None);over.set(None);
                            }
                            on:dragend=move |_|{drag.set(None);over.set(None);}
                        >
                            <span class="grip" aria-hidden="true">"⠿"</span>
                            <Checkbox label=name checked=Signal::derive(move ||tabs.with(|rows|rows.iter().any(|(k,v)|*k==key && *v)))
                                on_change=Callback::new(move |show|{let i=index();tabs.update(|rows|rows[i].1=show);persist();})/>
                            <button type="button" title=up.clone() aria-label=up disabled=move ||{tabs.track();index()==0} on:click=move |_|reorder(key,index().saturating_sub(1))>"↑"</button>
                            <button type="button" title=down.clone() aria-label=down disabled=move ||{index()+1==tabs.with(Vec::len)} on:click=move |_|reorder(key,index()+1)>"↓"</button>
                        </div>
                    }
                }/>
            </div>
        </Section>
    }.into_any()
}
