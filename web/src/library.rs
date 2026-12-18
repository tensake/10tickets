//! Local, explicitly saved named filters and Markdown templates. Never cache
//! sessions, credentials, queries, or ordinary form values automatically.
use super::*;
use std::collections::BTreeMap;
type Saved = BTreeMap<String, V>;

#[derive(Clone, Copy)]
struct Store {
    c: Ctx,
    template: bool,
    entries: RwSignal<Saved>,
}
impl Store {
    fn key(self) -> String {
        format!(
            "10tickets.v1.{}.{}.{}",
            self.c.uid(),
            self.c.pid(),
            if self.template { "templates" } else { "views" }
        )
    }
    fn read(self) -> Saved {
        window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|s| s.get_item(&self.key()).ok().flatten())
            .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
            .unwrap_or_default()
    }
    fn write(self, name: String, value: Option<V>) {
        let mut entries = self.read();
        if let Some(v) = value {
            entries.insert(name, v);
        } else {
            entries.remove(&name);
        }
        if let Ok(Some(s)) = window().local_storage()
            && let Ok(data) = serde_json::to_string(&entries)
            && s.set_item(&self.key(), &data).is_ok()
        {
            self.entries.set(entries);
        } else {
            self.c.error.set(
                self.c
                    .t(
                        "Unable to save in this browser.",
                        "Не удалось сохранить в этом браузере.",
                    )
                    .into(),
            );
        }
    }
}
// Submit through the same live filter handler so saved views and resets also
// cancel pending typing, clear selection and keep the list observer mounted.
fn apply_view(view: &V) {
    let Some(form) = document()
        .get_element_by_id("filters")
        .and_then(|el| el.dyn_into::<HtmlFormElement>().ok())
    else {
        return;
    };
    for key in ["q", "label", "status", "sort"] {
        let Ok(Some(field)) = form.query_selector(&format!("[name={key}]")) else {
            continue;
        };
        let value = txt(view, key);
        if let Some(input) = field.dyn_ref::<web_sys::HtmlInputElement>() {
            input.set_value(&value);
        } else if let Some(select) = field.dyn_ref::<web_sys::HtmlSelectElement>() {
            select.set_value(&value);
            if select.selected_index() < 0 {
                select.set_selected_index(0);
            }
        }
    }
    if let Ok(Some(menu)) = document().query_selector(".toolbar details.saved") {
        let _ = menu.remove_attribute("open");
        focus("saved-views");
    }
    let _ = form.request_submit();
}

pub fn saved(c: Ctx, template: Option<RwSignal<String>>) -> AnyView {
    let store = Store {
        c,
        template: template.is_some(),
        entries: RwSignal::new(Saved::new()),
    };
    store.entries.set(store.read());
    let save_label = if template.is_some() {
        c.t("Save description", "Сохранить описание")
    } else {
        c.t("Save current filters", "Сохранить фильтры")
    };
    view!{
        <details class="saved">
            <summary id=template.is_none().then_some("saved-views")>{if template.is_some(){c.t("Templates","Шаблоны")}else{c.t("Views","Виды")}}</summary>
            <div class="stack saved-options">
                <small>{c.t("Saved in this browser only","Только в этом браузере")}</small>
                {move ||store.entries.get().into_iter().map(|(name,v)|{
                    let remove=name.clone();
                    view!{<div class="spread">
                        {action(&name,move ||if let Some(text)=template{
                            if let Some(body)=v.as_str(){text.set(body.to_string());c.dirty.set(true);}
                        }else if v.is_object(){apply_view(&v);})}
                        {action(c.t("Remove","Удалить"),move ||store.write(remove.clone(),None))}
                    </div>}
                }).collect_view()}
                {action(save_label,move ||{
                    let Ok(Some(name))=window().prompt_with_message(c.t("Save as","Сохранить как"))else{return;};
                    let name=name.trim().to_string();
                    if name.is_empty(){return;}
                    if store.read().contains_key(&name)&& !window().confirm_with_message(c.t("Replace existing entry?","Заменить существующую запись?")).unwrap_or(false){return;}
                    let value=if let Some(text)=template{V::String(text.get_untracked())}else{
                        let Some(form)=document().get_element_by_id("filters").and_then(|f|f.dyn_into::<HtmlFormElement>().ok()).and_then(|f|FormData::new_with_form(&f).ok())else{return;};
                        json!({"q":val(&form,"q"),"label":val(&form,"label"),"sort":val(&form,"sort"),"status":val(&form,"status")})
                    };
                    store.write(name,Some(value));
                })}
                {template.is_none().then(||action(c.t("Reset filters","Сбросить фильтры"),move ||apply_view(&V::Null)))}
            </div>
        </details>
    }.into_any()
}
