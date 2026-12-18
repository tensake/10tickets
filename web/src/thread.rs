//! Keep replies with the parent on the current page. A missing or archived
//! parent is an entry point, not a reason to drop its replies. Do not recurse:
//! old, cyclic imports and arbitrarily deep chains have a finite visit count.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub fn comments(c: Ctx, key: &'static str, id: i64) -> AnyView {
    let pid = c.pid();
    let reply = RwSignal::new(None::<i64>);
    let archived = RwSignal::new(false);
    view!{<section class="stack panel comments">
        <div class="spread">
            <h2>{icon("discussion")}{c.t("Comments","Комментарии")}</h2>
            <span on:input=move |e|e.stop_propagation()><Checkbox name="archived-comments".to_string() checked=archived on_change=Callback::new(move |checked|{archived.set(checked);reply.set(None);}) label=c.t("Show archived","Показать архив")/></span>
        </div>
        <form id="comment" class="stack" hidden=move ||archived.get() on:submit=move |e|{
            let f=form(e);c.submit("add_comment",json!({"project_id":pid,(key):id,"body":val(&f,"body"),"parent_id":reply.get_untracked()}),move |_|{
                account::reset_form("comment");reply.set(None);c.refresh();
            });
        }>
            {move ||reply.get().map(|i|view!{<div class="line">{c.t("Reply to #","Ответ на #")}{i}{icon_action("close",c.t("Cancel","Отмена"),move ||reply.set(None))}</div>})}
            <div class="compose">
                <textarea id="comment-message" class="ak-input" required name="body" rows="2" aria-label=c.t("Comment","Комментарий") placeholder=c.t("Message · @mention","Сообщение · @имя")></textarea>
                {icon_submit(c,"send",c.t("Comment","Отправить"))}
            </div>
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

const EMOJI: [&str; 8] = ["👍", "❤️", "🎉", "👀", "👎", "😄", "🚀", "✅"];

// A vote changes the counts on a comment, not the thread structure. Keep
// them scoped to one loaded page so an open picker survives incoming votes.
#[derive(Clone, Copy, Default)]
pub struct Reactions(RwSignal<BTreeMap<i64, Vec<V>>>);
impl Reactions {
    pub fn update(self, page: &mut V) {
        let mut next = BTreeMap::new();
        if let Some(comments) = page["items"].as_array_mut() {
            for item in comments {
                let values = item["reactions"].take();
                next.insert(
                    num(item, "id"),
                    values.as_array().cloned().unwrap_or_default(),
                );
            }
        }
        if self.0.with_untracked(|old| old != &next) {
            self.0.set(next);
        }
    }
}

fn reactions(c: Ctx, r: &V) -> AnyView {
    let pid = c.pid();
    let cid = num(r, "id");
    let votes = expect_context::<Reactions>().0;
    let current = Memo::new(move |_| votes.with(|v| v.get(&cid).cloned().unwrap_or_default()));
    let pending = RwSignal::new(false);
    let toggle = move |emoji: &'static str| {
        if pending.get_untracked() {
            return;
        }
        let mine = current
            .with_untracked(|rows| rows.iter().any(|v| v["emoji"] == emoji && yes(v, "mine")));
        pending.set(true);
        // Changing a vote is independent of any open editor or unsent reply.
        spawn_local(async move {
            let response = c
                .call(
                    "react_to_comment",
                    json!({"project_id":pid,"comment_id":cid,"emoji":emoji,"active":!mine}),
                )
                .await;
            if pending.try_set(false).is_some() {
                return;
            }
            match response {
                Ok(v) => votes.update(|map| {
                    map.insert(cid, rows(&v, "reactions"));
                }),
                Err(e) => c.error.set(e),
            }
        });
    };
    let target = format!("picker-{cid}");
    let add = c.t("Add reaction", "Добавить реакцию");
    view!{
        <div class="reactions">
            {move ||current.with(|list|EMOJI.into_iter().filter_map(|emoji|{
                let existing=list.iter().find(|v|v["emoji"]==emoji)?;
                let count=num(existing,"count");
                Some(view!{
                    <button class="reaction" type="button" aria-pressed=yes(existing,"mine").to_string() on:click=move |_|toggle(emoji)>
                        <span>{emoji}</span>{count}
                    </button>
                })
            }).collect_view())}
            <button type="button" class="add-reaction" aria-label=add title=add popovertarget=target.clone()>{icon("react")}</button>
            <div class="reaction-picker" popover="auto" id=target.clone() role="group" aria-label=c.t("Choose a reaction","Выберите реакцию")>
                {EMOJI.map(|emoji|view!{
                    <button type="button" popovertarget=target.clone() popovertargetaction="hide"
                        aria-pressed=move ||current.with(|list|list.iter().any(|v|v["emoji"]==emoji && yes(v,"mine"))).to_string()
                        on:click=move |_|toggle(emoji)>{emoji}</button>
                }).collect_view()}
            </div>
        </div>
    }.into_any()
}

fn comment(c: Ctx, r: &V, depth: u8, reply: RwSignal<Option<i64>>, trash: bool) -> AnyView {
    let pid = c.pid();
    let cid = num(r, "id");
    let rev = num(r, "revision");
    let inspect = RwSignal::new(false);
    let editing = RwSignal::new(false);
    let edit = num(r, "author_id") == c.uid() || c.admin();
    let body = txt(r, "body");
    let more = if trash {
        c.t("History & restore", "История и восстановление")
    } else {
        c.t("More", "Ещё")
    };
    view!{
        <article class="comment" id=format!("comment-{cid}") data-depth=depth>
            <div class="comment-head">
                {actor(r)}
                <time title=format!("#{cid}")>{timestamp(&r["created_at"])}</time>
                {(!trash).then(||view!{
                    <button type="button" class="reply" on:click=move |_|{reply.set(Some(cid));focus("comment-message");}>{icon("reply")}{c.t("Reply","Ответить")}</button>
                    {edit.then(||view!{
                        <button type="button" class="edit-comment" id=format!("edit-button-{cid}") hidden=move ||editing.get() on:click=move |_|{
                            editing.set(true);
                            request_animation_frame(move || focus(&format!("message-{cid}")));
                        }>{icon("edit")}{c.t("Edit","Изменить")}</button>
                    })}
                })}
                <button type="button" class="more-comment" aria-label=more title=more aria-expanded=move ||inspect.get().to_string()
                    on:click=move |_|inspect.update(|v|*v = !*v)>{icon("more")}</button>
            </div>
            {r["parent_id"].as_i64().map(|p|view!{<small class="reply-ref">{c.t("Reply to #","Ответ на #")}{p}</small>})}
            {move ||if editing.get(){
                view!{
                    <form class="comment-edit stack tight" id=format!("edit-comment-{cid}") on:submit=move |e|{
                        c.submit("update_comment",json!({"project_id":pid,"comment_id":cid,"expected_revision":rev,"body":val(&form(e),"body")}),move |_|{
                            editing.try_set(false);
                            c.refresh();
                        });
                    }>
                        <textarea class="ak-input" id=format!("message-{cid}") name="body" required rows="3" aria-label=c.t("Comment","Комментарий") prop:value=body.clone()></textarea>
                        <div class="line">
                            {icon_submit(c,"check",c.t("Confirm","Подтвердить"))}
                            {icon_action("close",c.t("Cancel","Отмена"),move ||{
                                editing.set(false);cancel_edit(c,&format!("edit-button-{cid}"));
                            })}
                        </div>
                    </form>
                }.into_any()
            }else{md(c,body.clone())}}
            {(!trash).then(||reactions(c,r))}
            {move ||inspect.get().then(||view!{
                <div class="comment-options stack tight">
                    {edit.then(||icon_action(if trash{"history"}else{"archive"},if trash{c.t("Restore comment","Восстановить комментарий")}else{c.t("Archive comment","В архив")},move ||{
                        c.change("update_comment",json!({"project_id":pid,"comment_id":cid,"expected_revision":rev,"archived":!trash}));
                    }))}
                    {records::history(c,"comment_id",cid,rev)}
                </div>
            })}
        </article>
    }.into_any()
}
