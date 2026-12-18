//! Selection uses names for people, titles for documents and keys for tickets.
//! Queries are deliberately bounded; no form needs to fetch the entire board.
use super::*;
use std::collections::BTreeMap;

fn title(m: &V) -> String {
    let key = txt(m, "key");
    if key.is_empty() {
        txt(m, "title")
    } else {
        format!("{key} · {}", txt(m, "title"))
    }
}

/// The current selection is independent of search results; narrowing a search
/// must never quietly remove a parent or forget an existing link.
pub fn reference(
    c: Ctx,
    key: &'static str,
    label: &'static str,
    current: i64,
    exclude: i64,
    docs: bool,
) -> AnyView {
    let pid = c.pid();
    let multiple = key == "link";
    let selected = RwSignal::new(BTreeMap::<i64, String>::new());
    if current > 0 {
        selected.update(|s| {
            s.insert(current, c.t("Current parent", "Текущий родитель").into());
        });
        spawn_local(async move {
            let (op, k) = if docs {
                ("get_document", "document_id")
            } else {
                ("get_ticket", "ticket_id")
            };
            if let Ok(v) = c.call(op, json!({"project_id":pid,(k):current})).await {
                selected.try_update(|s| {
                    if let Some(item) = s.get_mut(&current) {
                        *item = title(&v);
                    }
                });
            }
        });
    }
    let term = RwSignal::new(String::new());
    let update = RwSignal::new(0_u32);
    let open = RwSignal::new(false);
    view!{
        <div class="chooser stack tight">
            <span>{label}</span>
            <input type="hidden" name=key prop:value=move ||selected.with(|s|s.keys().map(ToString::to_string).collect::<Vec<_>>().join(","))/>
            {move ||selected.get().into_iter().map(|(id,name)|view!{
                <div class="spread"><span>{name}</span>{icon_action("close",c.t("Remove","Убрать"),move ||selected.update(|s|{s.remove(&id);} ))}</div>
            }).collect_view()}
            <button type="button" class="choose" aria-expanded=move ||open.get().to_string() on:click=move |_|open.update(|v|*v = !*v)>
                {icon("search")}{move ||if open.get(){c.t("Close choices","Закрыть")}else if docs{c.t("Choose document","Выбрать документ")}else{c.t("Choose ticket","Выбрать задачу")}}
            </button>
            {move ||open.get().then(||view!{
                <input class="ak-input" aria-label=label placeholder=c.t("Search by name…","Поиск по названию…") value=term.get_untracked()
                    on:keydown=move |e|if e.key()=="Enter"&&!e.is_composing(){e.prevent_default();}
                    on:input=move |e|{
                        e.stop_propagation();
                        let next=event_target_value(&e);
                        let n=update.get_untracked().wrapping_add(1);
                        update.set(n);
                        set_timeout(move ||if update.try_get_untracked()==Some(n){term.set(next);},std::time::Duration::from_millis(180));
                    }/>
                {move ||{
                    let query=term.get();
                    let (op,q)=if !docs{
                        ("list_tickets",json!({"project_id":pid,"q":query,"limit":24}))
                    }else if query.is_empty(){
                        ("list_documents",json!({"project_id":pid,"limit":24}))
                    }else{
                        ("search",json!({"project_id":pid,"kind":"document","query":query,"limit":24}))
                    };
                    load(c,op,q,move |v|{
                        let entries=items(&v).into_iter().filter(|v|num(v,"id")!=exclude).collect::<Vec<_>>();
                        view!{<div class="choices">
                            {entries.is_empty().then_some(c.t("No matches.","Ничего не найдено."))}
                            {entries.iter().map(|item|{
                                let id=num(item,"id");let name=title(item);let text=name.clone();
                                view!{<button type="button" disabled=move ||selected.with(|s|s.contains_key(&id)) on:click=move |_|{
                                    selected.update(|s|{if !multiple{s.clear();}s.insert(id,name.clone());});
                                    c.dirty.set(true);
                                    if !multiple{open.set(false);}
                                }>{icon("plus")}{text}</button>}
                            }).collect_view()}
                        </div>}.into_any()
                    })
                }}
            })}
        </div>
    }.into_any()
}
