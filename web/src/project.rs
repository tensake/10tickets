use super::*;
use account::{confirmed, reauth};
pub fn create(c: Ctx) -> AnyView {
    let wid = c.work.get_untracked();
    let can_create = wid > 0
        && c.ws.with_untracked(|ws| {
            ws.iter()
                .any(|w| num(w, "id") == wid && w["role"] != "viewer")
        });
    view!{<section class="workspace-create panel stack">
        {can_create.then(||view!{
        <details class="add-project" open=c.projects.with_untracked(|ps|!ps.iter().any(|p|num(p,"workspace_id")==wid))><summary class="inline-action">{icon("plus")}{c.t("New project","Новый проект")}</summary>
        <form id="create-project" class="stack" on:submit=move |e|{
            let f=form(e);
            c.submit("create_project",json!({"workspace_id":c.work.get_untracked(),"key":val(&f,"key"),"name":val(&f,"name"),"private":f.has("private")}),move |p|c.reload_projects(Some(num(&p,"id"))));
        }>
            <div class="duo">{input("name",c.t("Name","Название"),"",true)}{input("key",c.t("Key","Ключ"),"",true)}</div>
            <Checkbox name="private".to_string() label=c.t("Private project","Закрытый проект")/>
            {icon_submit(c,"plus",c.t("Create project","Создать проект"))}
        </form></details>
        })}
        {(!can_create && wid>0).then(||view!{<p>{c.t("Viewers can read shared projects. Ask a workspace admin for access to more projects.","Наблюдатели могут читать доступные проекты. Запросите доступ к другим проектам у администратора пространства.")}</p>})}
        <details open=wid==0><summary>{icon("workspace")}{c.t("Create or join workspace","Создать пространство или присоединиться")}</summary>
            <p>{c.t("A workspace groups projects and their members. Create your own or use an invitation to join a team.","Пространство объединяет проекты и их участников. Создайте своё или присоединитесь к команде по приглашению.")}</p>
            <form id="create-workspace" class="stack" on:submit=move |e|{
                c.submit("create_workspace",json!({"name":val(&form(e),"name")}),move |v|{
                    let id=num(&v,"id");c.ws.update(|ws|ws.push(v));c.work.set(id);let _=window().location().set_hash(&format!("#/-{id}/project"));
                });
            }>
                {input("name",c.t("Workspace name","Пространство"),"",true)}
                {icon_submit(c,"plus",c.t("Create workspace","Создать пространство"))}
            </form>
            <form id="join-workspace" class="stack" on:submit=move |e|{
                let code=val(&form(e),"invite");
                c.submit("join_workspace",json!({"invite":code.split("#invite=").last().unwrap_or_default().trim()}),move |v|c.load_projects(None,Some(num(&v,"workspace_id"))));
            }>
                {input("invite",c.t("Invitation code or link","Код или ссылка приглашения"),"",true)}
                {icon_submit(c,"arrow",c.t("Join workspace","Присоединиться"))}
            </form>
        </details>
    </section>}.into_any()
}
pub fn directory(c: Ctx, dest: &'static str) -> AnyView {
    let wid = c.work.get_untracked();
    let projects = c.projects.get_untracked();
    view!{<Section class="stack">
        <h2>{if dest=="project"{c.t("All projects","Все проекты")}else{c.t("Choose a project","Выберите проект")}}</h2>
        {projects.iter().filter(|p|num(p,"workspace_id")==wid).map(|p|view!{
            <a class="row" href=format!("#/{}/{dest}",p["id"])><code>{txt(p,"key")}</code><b>{txt(p,"name")}</b>
                {yes(p,"private").then(||view!{<Badge>{c.t("Private project","Закрытый проект")}</Badge>})}
                {icon("arrow")}
            </a>
        }).collect_view()}
    </Section>}.into_any()
}

pub fn overview(c: Ctx) -> AnyView {
    let wid = c.work.get_untracked();
    let pid = c.pid();
    if wid == 0 {
        return create(c);
    }
    if pid > 0 && c.route.with_untracked(|r| r.tab == "settings") {
        return view!{<div class="workspace-hub stack">
            <a class="inline-action" href=c.href("project")>{icon("back")}{c.t("Back to workspace","К пространству")}</a>
            {project_settings(c,pid)}
        </div>}.into_any();
    }
    let workspace = c.ws.with_untracked(|rows| {
        rows.iter()
            .find(|w| num(w, "id") == wid)
            .cloned()
            .unwrap_or_default()
    });
    let role = txt(&workspace, "role");
    let role_label = label(c, &role);
    let admin = matches!(role.as_str(), "admin" | "owner");
    let owner = role == "owner";
    let project = Memo::new(move |_| {
        c.projects.with(|ps| {
            ps.iter()
                .find(|p| num(p, "id") == pid)
                .cloned()
                .unwrap_or_default()
        })
    });
    view!{
        <div class="workspace-hub stack">
            <div class="line workspace-name">{icon("workspace")}<h2>{txt(&workspace,"name")}</h2><Badge tone=Tone::Info>{role_label}</Badge></div>
            <div class="home">
                <div class="stack">
                    <section class="panel stack">
                        <h2>{icon("project")}{c.t("Projects","Проекты")}</h2>
                        {records::paged(c,"list_projects",json!({"workspace_id":wid,"limit":100}),move |v|{
                            if items(v).is_empty(){return empty(c,c.t("No projects yet.","Проектов пока нет."));}
                            project_rows(c,v)
                        })}
                        {create(c)}
                    </section>
                </div>
                <section class="panel stack roster">
                    <h2>{icon("people")}{c.t("Workspace members","Участники")}</h2>
                    {admin.then(||view!{
                        <details class="invite-people">
                            <summary class="inline-action">{icon("plus")}{c.t("Invite member","Пригласить участника")}</summary>
                            <div class="stack">{account::invites(c,workspace)}</div>
                        </details>
                    })}
                    {move ||{
                        let active=project.get();
                        let mut q=json!({"workspace_id":wid});
                        if admin && yes(&active,"private"){q["project_id"]=pid.into();}
                        records::paged(c,"list_members",q,move |v|items(v).iter().map(|u|member(c,u,&active,admin,owner)).collect_view().into_any())
                    }}
                </section>
            </div>
        </div>
    }.into_any()
}

fn project_rows(c: Ctx, v: &V) -> AnyView {
    view!{<div class="workspace-projects">
        {items(v).iter().map(|p|{
            let id=num(p,"id");
            let private=yes(p,"private");
            let title=c.t("Project settings","Настройки проекта");
            view!{<div class="workspace-project" class:selected=id==c.pid()>
                <a href=format!("#/{id}/tickets")>
                    <code>{txt(p,"key")}</code>
                    <b>{txt(p,"name")}</b>
                    <small>{if private{c.t("Private project","Закрытый проект")}else{c.t("Shared","Общий")}}</small>
                </a>
                <a class="inline-action" href=format!("#/{id}/project/settings") aria-label=format!("{} · {}",title,txt(p,"name")) title=title>{icon("settings")}{c.t("Settings","Настройки")}</a>
            </div>}
        }).collect_view()}
    </div>}.into_any()
}

fn reset_member(id: i64) {
    if let Some(person) = document().get_element_by_id(&format!("member-{id}")) {
        for selector in [".member-access", ".project-access", ".transfer"] {
            if let Ok(Some(el)) = person.query_selector(selector) {
                let form = el.unchecked_into::<HtmlFormElement>();
                form.reset();
                if let Ok(Some(section)) = form.closest("details") {
                    let _ = section.remove_attribute("open");
                }
            }
        }
        let _ = person.remove_attribute("open");
    }
}
fn member(c: Ctx, u: &V, project: &V, admin: bool, owner: bool) -> AnyView {
    let id = num(u, "id");
    let wid = c.work.get_untracked();
    let pid = num(project, "id");
    let project_owner = num(project, "owner_id");
    let rev = num(project, "revision");
    let role = txt(u, "role");
    let can_manage =
        admin && id != c.uid() && (owner || matches!(role.as_str(), "member" | "viewer"));
    let transfer =
        pid > 0 && (admin || project_owner == c.uid()) && project_owner != id && role != "viewer";
    let private = admin
        && yes(project, "private")
        && !matches!(role.as_str(), "owner" | "admin")
        && project_owner != id;
    let mut roles = vec!["member", "viewer"];
    if owner {
        roles.extend(["admin", "owner"]);
    }
    let granted = yes(u, "project_access");
    let name = txt(u, "username");
    let role_name = label(c, &role);
    let member_color = txt(u, "profile_color");
    let member_style = color_style(&member_color);
    let has_member_color = !member_style.is_empty();
    let heading = view! {
        <span class="member-info" class:has-profile-color=has_member_color style=member_style>
            {profile_avatar(u)}<b>{name.clone()}</b><Badge>{role_name}</Badge>
            {(project_owner==id).then(||view!{<small>{c.t("Project owner","Владелец проекта")}</small>})}
        </span>
    };
    if !can_manage && !transfer && !private {
        return heading.into_any();
    }
    let finish = move |_| {
        reset_member(id);
        c.refresh();
    };
    view!{<details class="member" data-user=id id=format!("member-{id}")>
        <summary>{heading}</summary>
        {can_manage.then(||view!{
            <form class="stack tight member-access" method="post" on:submit=move |e|{
                let f=form(e);
                let role=val(&f,"role");
                let mut args=json!({"workspace_id":wid,"user_id":id});
                let op=if role=="remove"{
                    if !window().confirm_with_message(c.t("Remove this member from the workspace?","Исключить участника из пространства?")).unwrap_or(false){return;}
                    "remove_member"
                }else{args["role"]=role.into();"set_role"};
                c.submit(op,confirmed(&f,args),finish);
            }>
                {pick("role",c.t("Workspace role","Роль в пространстве"),roles.into_iter().map(|k|(k.into(),label(c,k))).chain(pairs(&[("remove",c.t("Remove member","Исключить участника"))])).collect(),role)}
                {reauth(c)}{icon_submit(c,"check",c.t("Apply change","Применить"))}
            </form>
        })}
        {private.then(||view!{
            <details><summary>{icon("project")}{txt(project,"name")}" · "{if granted{c.t("Revoke project access","Отозвать доступ")}else{c.t("Grant project access","Открыть доступ")}}</summary>
                <form class="stack tight project-access" method="post" on:submit=move |e|{
                    let f=form(e);
                    c.submit("set_project_access",confirmed(&f,json!({"workspace_id":wid,"project_id":pid,"user_id":id,"granted":!granted})),finish);
                }>
                    {reauth(c)}{icon_submit(c,"check",c.t("Apply change","Применить"))}
                </form>
            </details>
        })}
        {transfer.then(||view!{
            <details><summary>{icon("arrow")}{c.t("Transfer project ownership","Передать проект")}</summary>
                <form class="stack transfer" method="post" on:submit=move |e|{
                    let f=form(e);
                    if window().confirm_with_message(c.t("Transfer this project? Previous access grants will remain.","Передать проект? Существующие права доступа сохранятся.")).unwrap_or(false){
                        c.submit("transfer_project",confirmed(&f,json!({"project_id":pid,"expected_revision":rev,"new_owner_id":id})),move |_|{reset_member(id);c.reload_projects(None)});
                    }
                }>
                    <p>{txt(project,"name")}" → "{name}</p>
                    {reauth(c)}{icon_submit(c,"arrow",c.t("Transfer project","Передать проект"))}
                </form>
            </details>
        })}
    </details>}.into_any()
}

fn project_settings(c: Ctx, pid: i64) -> AnyView {
    load(
        c,
        "get_project_context",
        json!({"project_id":pid,"max_bytes":524288}),
        move |p| {
            let rev = num(&p, "revision");

            let admin = matches!(p["role"].as_str(), Some("admin" | "owner"));
            let owner = num(&p, "owner_id");
            let settings = admin || (owner == c.uid() && p["role"] != "viewer");
            let fields = [
                ("description", c.t("Description", "Описание")),
                ("goals", c.t("Goals", "Цели")),
                (
                    "instructions",
                    c.t(
                        "Agent instructions & conventions",
                        "Инструкции для агентов и правила",
                    ),
                ),
                ("constraints", c.t("Constraints", "Ограничения")),
                ("priorities", c.t("Priorities", "Приоритеты")),
            ];
            view!{<div class="home">
            <div class="stack">
                <section class="panel stack">
                    <div class="spread"><h2>{txt(&p,"name")}</h2><code>{txt(&p,"key")}</code></div>
                    {(!txt(&p,"repository").is_empty()).then(||view!{<small>{c.t("Repository","Репозиторий")}": "{txt(&p,"repository")}</small>})}
                    {fields.iter().filter(|(k,_)|!txt(&p,k).is_empty()).map(|(k,title)|view!{<h3>{*title}</h3>{md(c,txt(&p,k))}}).collect_view()}
                    {settings.then(||view!{
                        <details open=txt(&p,"instructions").is_empty()><summary>{icon("edit")}{c.t("Edit overview & instructions","Изменить описание и инструкции")}</summary>
                            <form class="stack" on:submit=move |e|{
                                let f=form(e);let mut v=json!({"project_id":pid,"expected_revision":rev,"name":val(&f,"name"),"repository":val(&f,"repository"),"private":f.has("private")});
                                for (k,_) in fields{v[k]=val(&f,k).into();}
                                c.submit("update_project",v,move |_|c.reload_projects(None));
                            }>
                                {input("name",c.t("Project name","Название проекта"),txt(&p,"name"),true)}
                                {fields.iter().map(|(k,title)|area(k,title,txt(&p,k),3,false)).collect_view()}
                                {input("repository",c.t("Repository URL","Адрес репозитория"),txt(&p,"repository"),false)}
                                <Checkbox name="private".to_string() checked=yes(&p,"private") label=c.t("Private project","Закрытый проект")/>
                                {icon_submit(c,"check",c.t("Save project","Сохранить проект"))}
                            </form>
                        </details>
                    })}
                </section>
            </div>
            <div class="stack">
                <section class="panel stack"><h2>{icon("flag")}{c.t("Milestones","Этапы")}</h2>
                    {rows(&p,"milestones").iter().map(|m|view!{<div class="spread">{txt(m,"name")}<small>{timestamp(&m["due_at"])}</small></div>}).collect_view()}
                    <form class="stack" on:submit=move |e|{let f=form(e);c.change("create_milestone",json!({"project_id":pid,"name":val(&f,"name"),"due_at":ticket::due(&f)}));}>
                        {input("name",c.t("Name","Название"),"",true)}
                        <Field label=c.t("Due date","Срок")><input type="date" class="ak-input" name="due_at"/></Field>
                        {icon_submit(c,"plus",c.t("Add milestone","Добавить этап"))}
                    </form>
                </section>
                {settings.then(||view!{<section class="panel">
                    <details><summary>{icon("history")}{c.t("Project history","История проекта")}</summary>
                    {records::paged(c,"list_project_history",json!({"project_id":pid}),move |v|items(v).iter().map(|m|{
                        let prior=num(m,"revision");
                        view!{<details>
                            <summary>"v"{prior}" · "{actor(m)}" · "{timestamp(&m["created_at"])}</summary>
                            <h3>{txt(&m["snapshot"],"name")}</h3>
                            {fields.iter().filter(|(k,_)|!txt(&m["snapshot"],k).is_empty()).map(|(k,name)|view!{<b>{*name}</b>{md(c,txt(&m["snapshot"],k))}}).collect_view()}
                            {(prior!=rev).then(||action(c.t("Restore version","Восстановить версию"),move ||c.submit("restore_project",json!({"project_id":pid,"expected_revision":rev,"revision":prior}),move |_|c.reload_projects(None))))}
                        </details>}
                    }).collect_view().into_any())}
                    </details>
                </section>})}
                {["active","blockers"].iter().filter(|key|!rows(&p,key).is_empty()).map(|key|view!{
                    <section class="panel"><h2>{if *key=="active"{c.t("In progress","В работе")}else{c.t("Blocked","Заблокировано")}}</h2>
                        {rows(&p,key).iter().map(|t|view!{<a class="row" href=c.href(&format!("ticket/{}",t["id"]))><code>{txt(t,"key")}</code><b>{txt(t,"title")}</b>{board::claim(c,t)}</a>}).collect_view()}
                    </section>}).collect_view()}
                {admin.then(||workflow(c,&p))}
                {admin.then(||github_settings(c,pid))}
                {admin.then(||hooks::discord(c))}
                {admin.then(||hooks::hooks(c))}
                {portable::panel(c,admin)}
            </div>
        </div>}.into_any()
        },
    )
}
fn github_settings(c: Ctx, pid: i64) -> AnyView {
    let open = RwSignal::new(false);
    let webhook_url = format!(
        "{}/api/v1/github/webhook/{pid}",
        window().location().origin().unwrap_or_default()
    );
    view! {<section class="panel">
        <button type="button" class="disclosure" aria-expanded=move ||open.get().to_string() on:click=move |_|open.update(|v|*v = !*v)>{icon("github")}{c.t("GitHub integration","Интеграция с GitHub")}</button>
        {move ||open.get().then(|| {
            let webhook_url = webhook_url.clone();
            load(c, "get_github_integration", json!({"project_id": pid}), move |cfg| {
                let enabled = yes(&cfg, "enabled");
                let has_secret = yes(&cfg, "has_secret");
                let auto_link = yes(&cfg, "auto_link_pr");
                let auto_trans = yes(&cfg, "auto_transition");
                let repo = txt(&cfg, "repo");
                let endpoint = webhook_url.clone();
                view! {<div class="stack">
                    <div class="spread">
                        <small>{c.t("Link PRs, commits and issues mentioning ticket keys, and move tickets automatically on PR open/merge.","Привязывайте PR, коммиты и задачи по ключам задач и обновляйте статус при открытии и слиянии PR.")}</small>
                        <Badge tone=if enabled {Tone::Success} else {Tone::Neutral}>{if enabled {c.t("Enabled","Включено")} else {c.t("Disabled","Отключено")}}</Badge>
                    </div>
                    <div class="stack tight github-endpoint">
                        <small>{c.t("GitHub webhook Payload URL (Content type: application/json · Events: Pull requests, Pushes, Issues)","URL вебхука GitHub (Content type: application/json · События: Pull requests, Pushes, Issues)")}</small>
                        <code class="secret">{endpoint}</code>
                    </div>
                    <form class="stack" id="github-config" method="post" on:submit=move |e|{
                        let f = form(e);
                        let body = confirmed(&f, json!({
                            "project_id": pid,
                            "repo": val(&f, "repo"),
                            "enabled": f.has("enabled"),
                            "auto_link_pr": f.has("auto_link_pr"),
                            "auto_transition": f.has("auto_transition"),
                            "rotate_secret": f.has("rotate_secret"),
                        }));
                        c.submit("configure_github_integration", body, move |res| {
                            if let Some(secret) = res["webhook_secret"].as_str() && !secret.is_empty() {
                                c.show_secret(c.t("GitHub webhook secret","Секрет вебхука GitHub"), secret);
                            }
                            account::reset_form("github-config");
                            c.refresh();
                        });
                    }>
                        {input("repo", c.t("GitHub repository (owner/repo or URL)","Репозиторий GitHub (owner/repo или URL)"), repo, false)}
                        <Checkbox name="enabled".to_string() checked=enabled label=c.t("Enable GitHub webhook","Включить вебхук GitHub")/>
                        <Checkbox name="auto_link_pr".to_string() checked=auto_link label=c.t("Auto-link PRs, commits and issues","Автоматически привязывать PR, коммиты и задачи")/>
                        <Checkbox name="auto_transition".to_string() checked=auto_trans label=c.t("Auto-move tickets to Review on PR open and Done on merge","Переводить в проверку при открытии PR и завершать при слиянии")/>
                        {has_secret.then(||view!{<Checkbox name="rotate_secret".to_string() checked=false label=c.t("Rotate webhook signing secret","Обновить ключ подписи вебхука")/>})}
                        {reauth(c)}
                        {icon_submit(c, "check", c.t("Save GitHub settings","Сохранить настройки GitHub"))}
                    </form>
                </div>}.into_any()
            })
        })}
    </section>}.into_any()
}

fn workflow(c: Ctx, p: &V) -> AnyView {
    let pid = c.pid();
    let wr = num(p, "workflow_revision");
    let render = |is_type: bool| {
        let key = if is_type { "types" } else { "states" };
        let op = if is_type {
            "configure_type"
        } else {
            "configure_workflow"
        };
        rows(p,key).into_iter().chain([V::Null]).map(|s|{
            let name=txt(&s,"name");
            let replacements=board::choices(c,p,key).into_iter().filter(|(key,_)|*key!=name).collect::<Vec<_>>();
            let title=if name.is_empty(){c.t("Add","Добавить").into()}else{label(c,&name)};
            view!{<details>
                <summary>{title}</summary>
                <form class="stack" on:submit=move |e|{
                    let f=form(e);
                    let mut v=json!({"project_id":pid,"expected_revision":wr,"name":val(&f,"name"),"colour":val(&f,"colour"),"icon":val(&f,"icon")});
                    if !is_type{
                        v["position"]=json!(int(&f,"position").unwrap_or(100));v["initial"]=f.has("initial").into();
                        v["transitions"]=json!(split(&f,"transitions",','));v["category"]=val(&f,"category").into();
                    }
                    c.change(op,v);
                }>
                    {input("name",c.t("Name","Название"),name.clone(),true)}
                    <div class="duo">{input("colour",c.t("Colour","Цвет"),txt(&s,"colour"),true)}{input("icon",c.t("Icon","Значок"),txt(&s,"icon"),true)}</div>
                    {(!is_type).then(||view!{
                        {pick("category",c.t("Category","Категория"),["backlog","ready","active","blocked","review","done","cancelled"].into_iter().map(|k|(k.into(),label(c,k))).collect(),txt(&s,"category"))}
                        {input("position",c.t("Order","Позиция"),txt(&s,"position"),false)}
                        {input("transitions",c.t("Allowed destinations, comma separated","Допустимые переходы через запятую"),strings(&s,"transitions",", "),false)}
                        <Checkbox name="initial".to_string() checked=yes(&s,"initial") label=c.t("Initial status","Начальный статус")/>
                    })}
                    {submit(c,c.t("Save","Сохранить"))}
                </form>
                {(!name.is_empty()&&!yes(&s,"initial")&&name!="Task").then(||view!{
                    <form class="stack" on:submit=move |e|{let f=form(e); if window().confirm_with_message(c.t("Move existing tickets and remove?","Переназначить задачи и удалить?")).unwrap_or(false){c.change(op,json!({"project_id":pid,"expected_revision":wr,"name":name,"remove":true,"replacement":val(&f,"replacement")}));}}>
                        {pick("replacement",c.t("Move tickets to","Перенести задачи в"),replacements,String::new())}
                        {submit(c,c.t("Remap & delete","Перенести и удалить"))}
                    </form>
                })}
            </details>}
        }).collect_view()
    };
    view! {<section class="panel stack">
        <details><summary>{icon("list")}{c.t("Workflow","Этапы процесса")}</summary>{render(false)}</details>
        <details><summary>{icon("tickets")}{c.t("Ticket types","Типы задач")}</summary>{render(true)}</details>
    </section>}
    .into_any()
}
