//! Keep replies with the parent on the current page. A missing or archived
//! parent is an entry point, not a reason to drop its replies. Do not recurse:
//! old, cyclic imports and arbitrarily deep chains have a finite visit count.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub fn comments(c: Ctx, key: &'static str, id: i64) -> AnyView {
    let pid = c.pid();
    let reply = RwSignal::new(None::<i64>);
    let archived = RwSignal::new(false);
    view!{<section class="stack panel">
        <div class="spread">
            <h2>{c.t("Comments","Комментарии")}</h2>
            <label><input type="checkbox" name="archived-comments" on:input=move |e|e.stop_propagation() on:change=move |e|{archived.set(event_target_checked(&e));reply.set(None);}/>{c.t("Show archived","Показать архив")}</label>
        </div>
        <form id="comment" class="stack" hidden=move ||archived.get() on:submit=move |e|{
            let f=form(e);c.submit("add_comment",json!({"project_id":pid,(key):id,"body":val(&f,"body"),"parent_id":reply.get_untracked()}),move |_|{
                account::reset_form("comment");reply.set(None);c.refresh();
            });
        }>
            {move ||reply.get().map(|i|view!{<div class="line">{c.t("Reply to #","Ответ на #")}{i}{action(c.t("Cancel","Отмена"),move ||reply.set(None))}</div>})}
            {area("body",c.t("Message · @mention","Сообщение · @имя"),"",2,true)}
            <div>{submit(c,c.t("Comment","Отправить"))}</div>
        </form>
        {move ||{
            let trash=archived.get();
            records::paged(c,"list_comments",json!({"project_id":pid,(key):id,"archived":trash}),move |v|{
                let rows=items(v);
                if trash && rows.is_empty(){return empty(c,c.t("No archived comments.","Нет архивных комментариев."));}
                ordered(&rows).into_iter().map(|(r,depth)|comment(c,r,depth,reply,trash)).collect_view().into_any()
            })
        }}
    </section>}.into_any()
}

fn ordered(rows: &[V]) -> Vec<(&V, u8)> {
    let indexed = rows
        .iter()
        .map(|r| (num(r, "id"), r))
        .collect::<BTreeMap<_, _>>();
    let mut children = BTreeMap::<i64, Vec<i64>>::new();
    let mut roots = Vec::new();
    for r in rows {
        let id = num(r, "id");
        let parent = num(r, "parent_id");
        if indexed.contains_key(&parent) {
            children.entry(parent).or_default().push(id);
        } else {
            roots.push((id, u8::from(parent != 0)));
        }
    }
    let mut rendered = BTreeSet::new();
    let mut result = Vec::with_capacity(rows.len());
    for root in roots.into_iter().chain(indexed.keys().map(|&id| (id, 0))) {
        let mut stack = vec![root];
        while let Some((id, depth)) = stack.pop() {
            if !rendered.insert(id) {
                continue;
            }
            result.push((indexed[&id], depth));
            if let Some(replies) = children.get(&id) {
                stack.extend(replies.iter().map(|&child| (child, (depth + 1).min(3))));
            }
        }
    }
    result
}

fn comment(c: Ctx, r: &V, depth: u8, reply: RwSignal<Option<i64>>, trash: bool) -> AnyView {
    let pid = c.pid();
    let cid = num(r, "id");
    let rev = num(r, "revision");
    let reactions = rows(r, "reactions");
    let inspect = RwSignal::new(false);
    let edit = num(r, "author_id") == c.uid() || c.admin();
    view!{
        <article class="comment" id=format!("comment-{cid}") data-depth=depth>
            {actor(r)}<small>" · #"{cid}" · "{timestamp(&r["created_at"])}</small>
            {r["parent_id"].as_i64().map(|p|view!{<small>" · "{c.t("Reply to #","Ответ на #")}{p}</small>})}
            {md(c,txt(r,"body"))}
            {(!trash).then(||view!{
            <div class="line">
                {action(c.t("Reply","Ответить"),move ||{reply.set(Some(cid));if let Ok(Some(el))=document().query_selector("#comment textarea"){let _=el.unchecked_into::<web_sys::HtmlElement>().focus();}})}
                {["👍","❤️","🎉","👀","👎","😄","🚀","✅"].map(|emoji|{
                    let existing=reactions.iter().find(|v|v["emoji"]==emoji);
                    let mine=existing.is_some_and(|v|yes(v,"mine"));
                    let count=existing.map(|v|txt(v,"count")).unwrap_or_default();
                    view!{<button aria-pressed=mine.to_string() on:click=move |_|c.change("react_to_comment",json!({"project_id":pid,"comment_id":cid,"emoji":emoji,"active":!mine}))>{emoji}{count}</button>}
                }).collect_view()}
            </div>})}
            <details on:toggle=move |e|inspect.set(event_target::<web_sys::Element>(&e).has_attribute("open"))>
                <summary>{if trash{c.t("History & restore","История и восстановление")}else{c.t("More","Ещё")}}</summary>
                {(edit && !trash).then(||view!{
                    <form class="stack" on:submit=move |e|c.change("update_comment",json!({"project_id":pid,"comment_id":cid,"expected_revision":rev,"body":val(&form(e),"body")}))>
                        {area("body",c.t("Comment","Комментарий"),txt(r,"body"),3,true)}{submit(c,c.t("Save","Сохранить"))}
                    </form>
                })}
                {edit.then(||action(if trash{c.t("Restore comment","Восстановить комментарий")}else{c.t("Archive comment","В архив")},move ||{
                    c.change("update_comment",json!({"project_id":pid,"comment_id":cid,"expected_revision":rev,"archived":!trash}));
                }))}
                {move ||inspect.get().then(||records::history(c,"comment_id",cid,rev))}
            </details>
        </article>
    }.into_any()
}
