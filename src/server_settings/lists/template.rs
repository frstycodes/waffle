// The Server Template page: making one, then its link, words, syncing, preview and deletion.
use gpui_kit::{AnyElement, App, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window, component::input::{Input, InputState}};
use serde_json::Value;

use super::{Page, api};
use crate::{
    Waffle,
    channel_settings::Load,
    icons::Glyph,
    server_settings::view::{failed, loading_rows},
    ui::{self, Icon, Notice},
};

const NAME_MAX: usize = 100;
const DESCRIPTION_MAX: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub code: String,
    pub name: String,
    pub description: String,
    pub synced_at: Option<i64>,
    pub dirty: bool,
}

pub fn parse_template(v: &Value) -> Option<Template> {
    Some(Template {
        code: v["code"].as_str()?.to_owned(),
        name: v["name"].as_str().unwrap_or_default().to_owned(),
        description: v["description"].as_str().unwrap_or_default().to_owned(),
        synced_at: v["updated_at"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.timestamp()),
        dirty: v["is_dirty"].as_bool().unwrap_or(false),
    })
}

// The template's words as typed, where they differ from what it has.
pub struct TemplateEdit {
    code: String,
    name: String,
    description: String,
}

impl TemplateEdit {
    pub fn problem(&self) -> Option<&'static str> {
        problem(&self.name, &self.description)
    }

    pub fn call(&self, guild_id: &str) -> api::Call {
        api::edit_template(guild_id, &self.code, &self.name, &self.description)
    }
}

fn edited(t: &Template, name: &str, description: &str) -> Option<TemplateEdit> {
    let (name, description) = (name.trim(), description.trim());
    (name != t.name || description != t.description).then(|| TemplateEdit { code: t.code.clone(), name: name.to_owned(), description: description.to_owned() })
}

// What stops these words from being sent.
fn problem(name: &str, description: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("Give the template a title first.");
    }
    if name.trim().chars().count() > NAME_MAX {
        return Some("The title must be 100 characters or fewer.");
    }
    (description.chars().count() > DESCRIPTION_MAX).then_some("The description must be 120 characters or fewer.")
}

impl Waffle {
    pub(super) fn ss_template_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.fill_template_boxes(window, cx);
        let Some(view) = self.server_settings.as_ref() else { return Vec::new() };
        let guild_id = view.guild_id.clone();
        let template = match &view.lists.templates {
            Load::Loading => return vec![loading_rows()],
            Load::Failed(e) => return vec![failed("Couldn't load the template", e, cx)],
            Load::Ready(t) => t.first().cloned(),
        };
        let boxes = (view.lists.template_name.clone(), view.lists.template_description.clone());
        let copies = ui::Card::new(cx)
            .child(ui::Item::setting("ss-template-copies", false, cx).child(Icon::new(Glyph::CheckCircle).size(ui::ICON_LG)).child(ui::settings_text("Templates will copy", Some("Channels and channel topics, roles and permissions, default server settings"), cx)))
            .child(ui::Item::setting("ss-template-skips", true, cx).child(Icon::new(Glyph::XCircle).size(ui::ICON_LG)).child(ui::settings_text("Templates will not copy", Some("Messages or any content, members, and your bots, icon and boosts"), cx)));
        let mut out = Vec::new();
        if let Some(t) = template.as_ref().filter(|t| t.dirty) {
            let sync = self.sync_button("ss-template-sync-now", &guild_id, &t.code, cx);
            out.push(ui::Alert::with_actions(Notice::Warning, Glyph::Warning, "Your server is out of sync with your server template.", "Sync template?", ui::row().justify_end().child(sync), cx).into_any_element());
        }
        let mut words = ui::Card::new(cx).id("ss-template").p_4().gap_4().child(field("ss-template-name", "Template title", &boxes.0, cx)).child(field("ss-template-description", "Template description", &boxes.1, cx));
        if template.is_none() {
            let gid = guild_id.clone();
            words = words.child(ui::row().justify_end().child(ui::Button::new("ss-template-save").child("Generate Template").on_click(cx.listener(move |this, _, _, cx| this.generate_template(&gid, cx)))));
        }
        out.push(ui::settings_group("Template", cx).child(words).into_any_element());
        if let Some(t) = &template {
            out.push(self.template_link(&guild_id, t, cx));
        }
        out.push(ui::settings_group("What it copies", cx).child(copies).into_any_element());
        out
    }

    fn template_link(&self, guild_id: &str, t: &Template, cx: &mut Context<Self>) -> AnyElement {
        let link = format!("https://discord.new/{}", t.code);
        let shown = link.clone();
        let synced = t.synced_at.map(|at| format!("Last sync: {}", ui::ago((chrono::Utc::now().timestamp() - at).max(0) * 1000)));
        let copy = ui::Button::new("ss-template-copy").child("Copy").on_click(cx.listener(move |this, _, _, cx| this.copy_text(link.clone(), cx)));
        let code = t.code.clone();
        let preview = ui::Button::new("ss-template-preview").variant(ui::ButtonVariant::Secondary).child("Preview Template").on_click(cx.listener(move |this, _, window, cx| this.preview_template(code.clone(), window, cx)));
        let sync = self.sync_button("ss-template-sync", guild_id, &t.code, cx);
        let (gid, code) = (guild_id.to_owned(), t.code.clone());
        let delete = ui::Button::new("ss-template-delete").variant(ui::ButtonVariant::Destructive).child("Delete Template").on_click(cx.listener(move |this, _, _, cx| {
            let (gid, code) = (gid.clone(), code.clone());
            this.confirm_delete("Delete Template", "This will prevent anyone with the link from using it.", "Delete Template", move |this, _, cx| this.act_and_reload(api::delete_template(&gid, &code), Page::Template, cx), cx);
        }));
        let row = ui::Item::setting("ss-template-link", false, cx).child(ui::settings_text(shown, synced, cx)).child(copy);
        let more = ui::Item::setting("ss-template-actions", true, cx).child(ui::row().flex_1().flex_wrap().gap_2().child(sync).child(preview).child(delete));
        ui::settings_group("Template link", cx).child(ui::Card::new(cx).child(row).child(more)).into_any_element()
    }

    fn sync_button(&self, id: &'static str, guild_id: &str, code: &str, cx: &mut Context<Self>) -> ui::Button {
        let (gid, code) = (guild_id.to_owned(), code.to_owned());
        ui::Button::new(id).variant(ui::ButtonVariant::Secondary).child("Sync Template").on_click(cx.listener(move |this, _, _, cx| this.act_and_reload(api::sync_template(&gid, &code), Page::Template, cx)))
    }

    // The words typed over a template that exists, which the window's save bar holds. None until its boxes are filled.
    pub(crate) fn template_edited(&self, cx: &App) -> Option<TemplateEdit> {
        let lists = &self.server_settings.as_ref()?.lists;
        let shown = lists.template_shown.as_ref()?;
        edited(shown, &lists.template_name.read(cx).value(), &lists.template_description.read(cx).value())
    }

    // Discord's answer is what the boxes are compared with from now on; what was typed since stays an edit.
    pub(crate) fn template_saved(&mut self, body: &Value) {
        let (Some(l), Some(fresh)) = (self.lists(), parse_template(body)) else { return };
        l.template_shown = Some(fresh.clone());
        l.templates = Load::Ready(vec![fresh]);
    }

    fn generate_template(&mut self, guild_id: &str, cx: &mut Context<Self>) {
        let Some(view) = &self.server_settings else { return };
        let words = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_owned();
        let (name, description) = (words(&view.lists.template_name, cx), words(&view.lists.template_description, cx));
        if let Some(problem) = problem(&name, &description) {
            return self.show_toast(problem, cx);
        }
        self.act_and_reload(api::create_template(guild_id, &name, &description), Page::Template, cx);
    }

    // The boxes take the template's own words when it loads or changes, not on every draw.
    fn fill_template_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.lists() else { return };
        let Load::Ready(list) = &l.templates else { return };
        let now = list.first().cloned();
        if now == l.template_shown {
            return;
        }
        let was = std::mem::replace(&mut l.template_shown, now.clone()).filter(|_| now.is_some());
        let (name, description) = (l.template_name.clone(), l.template_description.clone());
        let (n, d) = now.map(|t| (t.name, t.description)).unwrap_or_default();
        // A box typed in since keeps what was typed.
        if was.as_ref().is_none_or(|t| name.read(cx).value() == t.name.as_str()) {
            name.update(cx, |s, cx| s.set_value(n, window, cx));
        }
        if was.as_ref().is_none_or(|t| description.read(cx).value() == t.description.as_str()) {
            description.update(cx, |s, cx| s.set_value(d, window, cx));
        }
    }
}

fn field(id: &'static str, label: &'static str, input: &Entity<InputState>, cx: &App) -> AnyElement {
    let focus = input.read(cx).focus_handle(cx);
    ui::Field::new(label, cx).child(ui::Input::new(id, Input::new(input).appearance(false), &focus)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_template_reads_its_words_and_last_sync() {
        let t = parse_template(&json!({ "code": "abc", "name": "Art club", "description": null, "updated_at": "2026-01-01T00:00:00+00:00", "is_dirty": null })).unwrap();
        assert_eq!((t.name.as_str(), t.description.as_str(), t.synced_at, t.dirty), ("Art club", "", Some(1_767_225_600), false));
    }

    #[test]
    fn only_new_words_are_an_edit() {
        let t = Template { code: "abc".into(), name: "Art".into(), description: "Paint".into(), synced_at: None, dirty: false };
        assert!(edited(&t, "Art ", "Paint").is_none());
        assert_eq!(edited(&t, "Art club", "Paint").unwrap().call("1").body, Some(json!({ "name": "Art club", "description": "Paint" })));
        assert!(edited(&t, " ", "Paint").unwrap().problem().is_some());
    }

    #[test]
    fn words_are_checked_before_they_go() {
        assert!(problem(" ", "").is_some());
        assert!(problem("Art", &"a".repeat(121)).is_some());
        assert_eq!(problem("Art", &"é".repeat(120)), None);
    }
}
