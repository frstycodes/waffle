// Create a server from a template link: the link typed into Join a server (discord.new/code or
// discord.com/template/code) loads the template's preview, then names and creates the server from it.
use gpui_kit::{Context, Div, Focusable as _, ParentElement, StatefulInteractiveElement as _, Styled, Window, component::{input::Input}, div, prelude::*, px};
use serde_json::{Value, json};

use super::{CreateServer, Step, back_button, head, required_label, upload_tile};
use crate::ui::Icon;
use crate::{Waffle, discord::Method, icons::Glyph, palette, ui};

const GUIDELINES_URL: &str = "https://discord.com/guidelines";
// The channel and role lists scroll past this height.
const LIST_HEIGHT: f32 = 120.;
const CATEGORY: u64 = 4;

pub(super) struct Preview {
    code: String,
    name: String,
    description: Option<String>,
    usage_count: u64,
    creator: Option<String>,
    channels: Vec<PreviewChannel>,
    roles: Vec<String>,
}

#[derive(Debug, PartialEq)]
struct PreviewChannel {
    name: String,
    kind: u64,
    child: bool,
}

// The code in a template link, or None for anything else (an invite).
pub(super) fn template_code(input: &str) -> Option<&str> {
    let input = input.trim();
    let input = input.strip_prefix("https://").or_else(|| input.strip_prefix("http://")).unwrap_or(input);
    let input = input.strip_prefix("www.").unwrap_or(input);
    let path = input.strip_prefix("discord.new/").or_else(|| input.strip_prefix("discord.com/template/")).or_else(|| input.strip_prefix("discordapp.com/template/"))?;
    let code = path.split(['/', '?', '#']).next()?;
    (!code.is_empty()).then_some(code)
}

// Categories and loose channels in id order, each category's channels under it in id order (Discord's sort).
fn parse(code: &str, template: &Value) -> Option<Preview> {
    let source = &template["serialized_source_guild"];
    let id_of = |c: &Value| c["id"].as_u64().or_else(|| c["id"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
    let parent_of = |c: &Value| c["parent_id"].as_u64().or_else(|| c["parent_id"].as_str().and_then(|s| s.parse().ok()));
    let mut channels: Vec<&Value> = source["channels"].as_array()?.iter().collect();
    channels.sort_by_key(|c| match parent_of(c) {
        None => id_of(c) * 10_000,
        Some(parent) => parent * 10_000 + id_of(c),
    });
    let channels = channels
        .into_iter()
        .map(|c| PreviewChannel { name: c["name"].as_str().unwrap_or_default().to_owned(), kind: c["type"].as_u64().unwrap_or(0), child: parent_of(c).is_some() })
        .collect();
    let everyone = source["id"].as_u64().or(Some(0));
    let mut roles: Vec<&Value> = source["roles"].as_array().map(|r| r.iter().filter(|r| r["id"].as_u64() != everyone && r["name"] != "@everyone").collect()).unwrap_or_default();
    roles.reverse();
    Some(Preview {
        code: code.to_owned(),
        name: template["name"].as_str()?.to_owned(),
        description: template["description"].as_str().filter(|d| !d.is_empty()).map(str::to_owned),
        usage_count: template["usage_count"].as_u64().unwrap_or(0),
        creator: template["creator"]["username"].as_str().map(str::to_owned),
        channels,
        roles: roles.iter().filter_map(|r| r["name"].as_str().map(str::to_owned)).collect(),
    })
}

// Discord's "N people have used this template" line.
fn usage_line(count: u64) -> String {
    match count {
        1 => "1 person has used this template".to_owned(),
        n => format!("{n} people have used this template"),
    }
}

impl Waffle {
    // Add a Server on what a template makes: a discord.new link's "Use This Template", or the owner's preview.
    pub(crate) fn preview_template(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create_server(window, cx);
        self.create_server_step(Step::Join, window, cx);
        self.open_template(code, cx);
    }

    // Looks the template up; the dialog moves to its preview when it resolves.
    pub(crate) fn open_template(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(form) = self.create_server.as_mut() else { return };
        form.busy = true;
        form.error = None;
        let session = form.session;
        cx.spawn(async move |this, cx| {
            let found = client.call(Method::GET, format!("/guilds/templates/{code}"), None).await;
            this.update(cx, |this, cx| this.finish_open_template(session, &code, found, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }

    fn finish_open_template(&mut self, session: u64, code: &str, found: Result<Value, String>, cx: &mut Context<Self>) {
        let Some(form) = self.create_server.as_mut().filter(|f| f.session == session) else { return };
        form.busy = false;
        match found.ok().and_then(|t| parse(code, &t)) {
            Some(preview) => {
                form.preview = Some(preview);
                form.step = Step::Template;
                form.error = None;
            }
            None => form.error = Some("This template link is invalid or has expired.".to_owned()),
        }
        self.redraw_overlays(cx);
    }

    pub(super) fn submit_template(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(form) = self.create_server.as_mut() else { return };
        let name = form.name.read(cx).value().trim().to_owned();
        let Some(preview) = form.preview.as_ref().filter(|_| !name.is_empty() && !form.busy) else { return };
        let (code, body) = (preview.code.clone(), json!({ "name": name, "icon": form.icon.as_ref().map(|i| i.data.as_str()) }));
        form.busy = true;
        form.error = None;
        let session = form.session;
        let captcha = self.captcha_opener(cx);
        cx.spawn(async move |this, cx| {
            let created = client.call_with_captcha(Method::POST, format!("/guilds/templates/{code}"), Some(body), captcha).await;
            let created = created.map_err(String::from).and_then(|guild| guild["id"].as_str().map(str::to_owned).ok_or_else(|| "Discord didn't send the new server back".to_owned()));
            this.update(cx, |this, cx| this.finish_create_server(session, created, cx)).ok();
        })
        .detach(); // lint-allow(detached-task): ends itself once its request resolves, and holds only a weak handle
        self.redraw_overlays(cx);
    }
}

pub(super) fn step(form: &CreateServer, _window: &mut Window, cx: &mut Context<Waffle>) -> Div {
    let Some(preview) = form.preview.as_ref() else { return ui::DialogContent::new().child(head("Create from a template", "", cx)) };
    let name = form.name.read(cx).value();
    let focus = form.name.read(cx).focus_handle(cx);
    let field = ui::Input::new("create-server-name", Input::new(&form.name).appearance(false), &focus).error(form.error.is_some());
    let guidelines = ui::Button::new("create-server-guidelines").variant(ui::ButtonVariant::Link).text_size(ui::TEXT_XS).child("Community Guidelines").on_click(|_, _, cx| cx.open_url(GUIDELINES_URL));
    let legal = ui::row().flex_wrap().text_size(ui::TEXT_XS).text_color(palette::muted(cx)).child("By creating a server, you agree to Discord's ").child(ui::row().child(guidelines).child("."));
    let name_group = ui::col().gap_2().child(required_label("Server name", cx)).child(field).children(form.error.clone().map(|e| ui::FieldError::new(e, cx))).child(legal);
    let create = ui::Button::new("create-server-create")
        .flex_1()
        .disabled(name.trim().is_empty())
        .loading(form.busy.then_some("Creating"))
        .child("Create")
        .on_click(cx.listener(|this, _, _, cx| this.submit_template(cx)));
    let back = back_button(cx).flex_1().on_click(cx.listener(|this, _, window, cx| this.create_server_step(Step::Join, window, cx)));
    let actions = ui::row().items_stretch().gap_2().child(back).child(create);
    let credit = preview.creator.as_ref().map(|c| format!("{} · by {c}", usage_line(preview.usage_count))).unwrap_or_else(|| usage_line(preview.usage_count));
    let title = ui::col()
        .gap_0p5()
        .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::strong(cx)).child(preview.name.clone()))
        .children(preview.description.clone().map(|d| div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child(d)))
        .child(div().text_size(ui::TEXT_XS).text_color(palette::faint(cx)).child(credit));
    ui::DialogContent::new()
        .child(head("Create from a template", "You can always edit the channels, roles, and permissions after creation.", cx))
        .child(title)
        .child(ui::row().items_stretch().justify_center().child(upload_tile(form.icon.as_ref().map(|i| i.shown.clone()), cx)))
        .child(name_group)
        .child(channel_list(preview, cx))
        .children(roles_list(preview, cx))
        .child(actions)
}

fn channel_list(preview: &Preview, cx: &mut Context<Waffle>) -> Div {
    let muted = palette::muted(cx);
    let rows = preview.channels.iter().enumerate().map(|(i, c)| {
        let glyph = match c.kind {
            CATEGORY => Glyph::Folder,
            2 => Glyph::VolumeHigh,
            13 => Glyph::Stage,
            5 => Glyph::Megaphone,
            15 => Glyph::Forum,
            _ => Glyph::Hashtag,
        };
        let weight = if c.kind == CATEGORY { gpui_kit::FontWeight::SEMIBOLD } else { gpui_kit::FontWeight::NORMAL };
        ui::row().id(("template-channel", i)).gap_1p5().when(c.child, |r| r.pl_4()).font_weight(weight).child(div().flex_none().text_color(muted).child(Icon::new(glyph).size(ui::ICON_XS))).child(ui::line(c.name.clone()))
    });
    labelled("Template channels", ui::col().id("template-channels").max_h(px(LIST_HEIGHT)).overflow_y_scroll().scroll_fade(ui::SCROLL_FADE).gap_0p5().children(rows), cx)
}

fn roles_list(preview: &Preview, cx: &mut Context<Waffle>) -> Option<Div> {
    if preview.roles.is_empty() {
        return None;
    }
    let rows = preview.roles.iter().enumerate().map(|(i, r)| ui::row().id(("template-role", i)).gap_1p5().child(div().flex_none().text_color(palette::muted(cx)).child(Icon::new(Glyph::Users).size(ui::ICON_XS))).child(ui::line(r.clone())));
    Some(labelled("Template roles and permissions", ui::col().id("template-roles").max_h(px(LIST_HEIGHT)).overflow_y_scroll().scroll_fade(ui::SCROLL_FADE).gap_0p5().children(rows), cx))
}

fn labelled(label: &'static str, list: impl gpui_kit::IntoElement, cx: &mut Context<Waffle>) -> Div {
    ui::col().gap_1p5().child(div().text_size(ui::TEXT_XS).font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(palette::muted(cx)).child(label)).child(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_in_each_template_link() {
        for link in ["discord.new/a1B2c3", "https://discord.new/a1B2c3", "https://discord.com/template/a1B2c3?x=1", " http://www.discord.com/template/a1B2c3/ "] {
            assert_eq!(template_code(link), Some("a1B2c3"), "{link}");
        }
        for other in ["https://discord.gg/hTKzmak", "hTKzmak", "discord.new/"] {
            assert_eq!(template_code(other), None, "{other}");
        }
    }

    #[test]
    fn lists_channels_under_their_category_and_skips_everyone() {
        let template = json!({
            "name": "Gaming", "usage_count": 3,
            "serialized_source_guild": {
                "id": 0,
                "channels": [
                    { "id": 3, "name": "general", "type": 0, "parent_id": 1 },
                    { "id": 1, "name": "Text", "type": 4 },
                    { "id": 2, "name": "Voice", "type": 4 },
                    { "id": 4, "name": "Lobby", "type": 2, "parent_id": 2 },
                ],
                "roles": [{ "id": 0, "name": "@everyone" }, { "id": 5, "name": "Admin" }, { "id": 6, "name": "Mod" }],
            },
        });
        let preview = parse("abc", &template).expect("a template with a name and channels");
        let names: Vec<&str> = preview.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Text", "general", "Voice", "Lobby"]);
        assert_eq!(preview.roles, ["Mod", "Admin"]);
    }
}
