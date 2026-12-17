use super::*;
use account::{confirmed, reauth};
pub fn create(c: Ctx) -> AnyView {
    view!{<section class="panel stack">
        <h2>{c.t("New project","Новый проект")}</h2>
        <form id="create-project" class="stack" on:submit=move |e|{
            let f=form(e);
            c.submit("create_project",json!({"workspace_id":c.work.get_untracked(),"key":val(&f,"key"),"name":val(&f,"name"),"private":f.has("private")}),move |p|c.reload_projects(Some(num(&p,"id"))));
        }>
            <div class="duo">{input("name",c.t("Name","Название"),"",true)}{input("key",c.t("Key","Ключ"),"",true)}</div>
            <label><input type="checkbox" name="private"/>{c.t("Private project","Закрытый проект")}</label>
            {submit(c,c.t("Create project","Создать проект"))}
        </form>
        <details><summary>{c.t("Create or join workspace","Создать пространство или присоединиться")}</summary>
            <form class="stack" on:submit=move |e|{
                c.submit("create_workspace",json!({"name":val(&form(e),"name")}),move |v|{
                    let id=num(&v,"id");c.ws.update(|ws|ws.push(v));c.work.set(id);let _=window().location().set_hash("#/0/project");c.navigate();
                });
            }>
                {input("name",c.t("Workspace name","Пространство"),"",true)}
                {submit(c,c.t("Create workspace","Создать пространство"))}
            </form>
            <form class="stack" on:submit=move |e|{
                let code=val(&form(e),"invite");
                c.submit("join_workspace",json!({"invite":code.split("#invite=").last().unwrap_or_default()}),move |_|c.reload_projects(None));
            }>
                {input("invite",c.t("Invitation code or link","Код или ссылка приглашения"),"",true)}
                {submit(c,c.t("Join workspace","Присоединиться"))}
            </form>
        </details>
    </section>}.into_any()
}
pub fn overview(c: Ctx) -> AnyView {
    let pid = c.pid();
    if pid == 0 {
        return create(c);
    }
    load(
        c,
        "get_project_context",
        json!({"project_id":pid,"max_bytes":524288}),
        move |p| {
            let rev = num(&p, "revision");
            let wid = num(&p, "workspace_id");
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
                        <details open=txt(&p,"instructions").is_empty()><summary>{c.t("Edit overview & instructions","Изменить описание и инструкции")}</summary>
                            <form class="stack" on:submit=move |e|{
                                let f=form(e);let mut v=json!({"project_id":pid,"expected_revision":rev,"name":val(&f,"name"),"repository":val(&f,"repository"),"private":f.has("private")});
                                for (k,_) in fields{v[k]=val(&f,k).into();}
                                c.submit("update_project",v,move |_|c.reload_projects(None));
                            }>
                                {input("name",c.t("Project name","Название проекта"),txt(&p,"name"),true)}
                                {fields.iter().map(|(k,title)|area(k,title,txt(&p,k),3,false)).collect_view()}
                                {input("repository",c.t("Repository URL","Адрес репозитория"),txt(&p,"repository"),false)}
                                <label><input type="checkbox" name="private" checked=yes(&p,"private")/>{c.t("Private project","Закрытый проект")}</label>
                                {submit(c,c.t("Save project","Сохранить проект"))}
                            </form>
                        </details>
                    })}
                </section>
                <section class="panel stack"><h2>{c.t("Milestones","Этапы")}</h2>
                    {rows(&p,"milestones").iter().map(|m|view!{<div class="spread">{txt(m,"name")}<small>{timestamp(&m["due_at"])}</small></div>}).collect_view()}
                    <form class="stack" on:submit=move |e|{let f=form(e);c.change("create_milestone",json!({"project_id":pid,"name":val(&f,"name"),"due_at":ticket::due(&f)}));}>
                        {input("name",c.t("Name","Название"),"",true)}
                        <Field label=c.t("Due date","Срок")><input type="date" class="ak-input" name="due_at"/></Field>
                        {submit(c,c.t("Add milestone","Добавить этап"))}
                    </form>
                </section>
                {settings.then(||view!{<section class="panel">
                    <details><summary>{c.t("Project history","История проекта")}</summary>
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
                {admin.then(||hooks::hooks(c))}
                {portable::panel(c,admin)}
            </div>
            <div class="stack">
                <section class="panel stack"><h2>{c.t("Workspace members","Участники")}</h2>
                    {load(c,"list_members",json!({"workspace_id":wid}),move |v|items(&v).iter().map(|u|{
                        let id=num(u,"id");
                        view!{<details>
                            <summary>{txt(u,"username")}" · "{label(c,&txt(u,"role"))}{(owner==id).then(||view!{<small>" · "{c.t("Project owner","Владелец проекта")}</small>})}</summary>
                            {(settings&&owner!=id&&u["role"]!="viewer").then(||view!{
                                <details><summary>{c.t("Transfer project ownership","Передать проект")}</summary>
                                    <form class="stack" method="post" on:submit=move |e|{
                                        let f=form(e);
                                        if window().confirm_with_message(c.t("Transfer this project? Previous access grants will remain.","Передать проект? Существующие права доступа сохранятся.")).unwrap_or(false){
                                            c.submit("transfer_project",confirmed(&f,json!({"project_id":pid,"expected_revision":rev,"new_owner_id":id})),move |_|c.reload_projects(None));
                                        }
                                    }>
                                        <p>{c.t("New project owner","Новый владелец проекта")}": "{txt(u,"username")}</p>
                                        {reauth(c)}{submit(c,c.t("Transfer project","Передать проект"))}
                                    </form>
                                </details>
                            })}
                            {(admin&&c.uid()!=id).then(||view!{
                                <form class="stack" on:submit=move |e|{
                                    let f=form(e);
                                    let mut args=json!({"workspace_id":wid,"user_id":id});
                                    let op=match val(&f,"operation").as_str(){
                                        "grant"|"revoke"=>{args["project_id"]=pid.into();args["granted"]=(val(&f,"operation")=="grant").into();"set_project_access"},
                                        "remove"=>"remove_member",
                                        role=>{args["role"]=role.into();"set_role"}
                                    };
                                    c.change(op,confirmed(&f,args));
                                }>
                                    {pick("operation",c.t("Role or access change","Роль или доступ"),["member","viewer","admin","owner"].into_iter().map(|k|(k.to_string(),label(c,k))).chain(pairs(&[("grant",c.t("Grant project access","Открыть доступ")),("revoke",c.t("Revoke project access","Отозвать доступ")),("remove",c.t("Remove member","Исключить участника"))])).collect(),txt(u,"role"))}
                                    {reauth(c)}{submit(c,c.t("Apply change","Применить"))}
                                </form>
                            })}
                        </details>}
                    }).collect_view().into_any())}
                    {admin.then(||view!{
                        <form id="invite" class="stack" on:submit=move |e|{
                            let f=form(e);
                            c.submit("create_invite",confirmed(&f,json!({"workspace_id":wid,"role":val(&f,"role")})),move |v|{
                                let link=format!("{}/#invite={}",window().location().origin().unwrap_or_default(),txt(&v,"invite"));
                                c.show_secret(c.t("Invitation link","Приглашение"),&link);account::reset_form("invite");
                            });
                        }>
                            {pick("role",c.t("Invite as","Роль приглашённого"),["member","viewer","admin"].into_iter().map(|k|(k.to_string(),label(c,k))).collect(),"member".into())}
                            {reauth(c)}
                            {submit(c,c.t("Create invite","Создать приглашение"))}
                        </form>
                    })}
                </section>
                {create(c)}
            </div>
        </div>}.into_any()
        },
    )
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
                        <label><input type="checkbox" name="initial" checked=yes(&s,"initial")/>{c.t("Initial status","Начальный статус")}</label>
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
        <details><summary>{c.t("Workflow","Этапы процесса")}</summary>{render(false)}</details>
        <details><summary>{c.t("Ticket types","Типы задач")}</summary>{render(true)}</details>
    </section>}
    .into_any()
}
