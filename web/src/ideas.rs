//! Proposals belong to the workspace, including when it has no projects.
use super::*;

fn editor(c: Ctx, wid: i64, idea: &V, editing: RwSignal<bool>) -> AnyView {
    let id = num(idea, "id");
    let rev = num(idea, "revision");
    let new = id == 0;
    request_animation_frame(move || focus(&format!("idea-title-{id}")));
    let title = txt(idea, "title");
    view!{
        <form id=if new{"new-idea".into()}else{format!("edit-idea-{id}")} class="stack idea-form" on:submit=move |e|{
            let f=form(e);
            let mut data=json!({"workspace_id":wid,"title":val(&f,"title"),"description":val(&f,"description")});
            if !new{data["idea_id"]=id.into();data["expected_revision"]=rev.into();}
            c.submit(if new{"create_idea"}else{"update_idea"},data,move |_|{
                editing.try_set(false);
                c.refresh();
            });
        }>
            <Field label=c.t("Idea title","Название идеи")><input class="ak-input" id=format!("idea-title-{id}") name="title" required value=title/></Field>
            {area("description",c.t("Details (optional)","Подробности (необязательно)"),txt(idea,"description"),4,false)}
            <div class="line">
                {icon_submit(c,if new{"plus"}else{"check"},if new{c.t("Add idea","Добавить идею")}else{c.t("Confirm","Подтвердить")})}
                {icon_action("close",c.t("Cancel","Отмена"),move ||{
                    editing.set(false);
                    cancel_edit(c,&format!("idea-edit-{id}"));
                })}
            </div>
        </form>
    }.into_any()
}

fn proposal(c: Ctx, wid: i64, idea: V, manage: bool, archived: bool) -> AnyView {
    let id = num(&idea, "id");
    let rev = num(&idea, "revision");
    let editing = RwSignal::new(false);
    view!{
        <article class="panel proposal" id=format!("idea-{id}")>
            <div class="idea-meta">
                <span class="idea-symbol">{icon(if archived{"archive"}else{"ideas"})}</span>
                {actor(&idea)}<time>{timestamp(&idea["created_at"])}</time>
                {manage.then(||view!{<div class="idea-actions" hidden=move ||editing.get()>
                    {(!archived).then(||view!{
                        <button type="button" class="idea-edit" id=format!("idea-edit-{id}") on:click=move |_|editing.set(true)>{icon("edit")}{c.t("Edit","Изменить")}</button>
                    })}
                    <button type="button" class="idea-archive" on:click=move |_|c.change("update_idea",json!({"workspace_id":wid,"idea_id":id,"expected_revision":rev,"archived":!archived}))>
                        {icon(if archived{"history"}else{"archive"})}
                        {if archived{c.t("Restore","Восстановить")}else{c.t("Archive","В архив")}}
                    </button>
                </div>})}
            </div>
            {move ||if editing.get(){editor(c,wid,&idea,editing)}else{
                let body=txt(&idea,"description");
                view!{<div class="idea-copy">
                    <h2>{txt(&idea,"title")}</h2>
                    {(!body.is_empty()).then(||view!{<p class="raw">{body}</p>})}
                </div>}.into_any()
            }}
        </article>
    }.into_any()
}

pub fn page(c: Ctx) -> AnyView {
    let wid = c.work.get_untracked();
    let workspace = c.ws.with_untracked(|ws| {
        ws.iter()
            .find(|w| num(w, "id") == wid)
            .cloned()
            .unwrap_or_default()
    });
    let can_write = matches!(
        workspace["role"].as_str(),
        Some("owner" | "admin" | "member")
    );
    let admin = matches!(workspace["role"].as_str(), Some("owner" | "admin"));
    let archived = c.route.with_untracked(|r| r.archive);
    let creating = RwSignal::new(false);
    view!{<div class="stack idea-list">
        <div class="ideas-intro">
            <div><h2>{icon("workspace")}{txt(&workspace,"name")}</h2>
                <p>{c.t("Ideas are visible to everyone in this workspace.","Идеи видны всем участникам пространства.")}</p>
            </div>
            <div class="line idea-tools">
                <a class="inline-action archive-toggle" href=c.href(if archived{"ideas"}else{"ideas/archived"})>
                    {icon(if archived{"back"}else{"archive"})}
                    {if archived{c.t("Back to list","К списку")}else{c.t("Show archived","Показать архив")}}
                </a>
                {(can_write && !archived).then(||view!{
                    <button type="button" class="primary" id="idea-edit-0" aria-expanded=move ||creating.get().to_string()
                        on:click=move |_|{if creating.get_untracked(){focus("idea-title-0");}else{creating.set(true);}}>
                        {icon("plus")}{c.t("New idea","Новая идея")}
                    </button>
                })}
            </div>
        </div>
        {move ||creating.get().then(||view!{<div class="panel">{editor(c,wid,&V::Null,creating)}</div>})}
        {records::paged(c,"list_ideas",json!({"workspace_id":wid,"archived":archived,"limit":25}),move |v|{
            let proposals=items(v);
            if proposals.is_empty(){
                return empty(c,if archived{c.t("No archived ideas.","Нет архивных идей.")}else{c.t("No ideas yet.","Идей пока нет.")});
            }
            proposals.into_iter().map(|idea|{
                let manage=can_write && (admin || num(&idea,"user_id")==c.uid());
                proposal(c,wid,idea,manage,archived)
            }).collect_view().into_any()
        })}
    </div>}.into_any()
}

pub fn widget(c: Ctx) -> AnyView {
    let wid = c.work.get_untracked();
    view!{<Section class="work-widget">
        <h2><a href=c.href("ideas")>{icon("ideas")}{label(c,"ideas")}{icon("arrow")}</a></h2>
        {load(c,"list_ideas",json!({"workspace_id":wid,"limit":4}),move |v|{
            if items(&v).is_empty(){return empty(c,c.t("Save a suggestion in Ideas.","Добавьте предложение в Идеи."));}
            items(&v).iter().map(|idea|view!{
                <a class="spread idea-preview" href=c.href("ideas")><b class="clip">{txt(idea,"title")}</b>{actor(idea)}</a>
            }).collect_view().into_any()
        })}
    </Section>}.into_any()
}
