// The last step for one picked emoji: how it looks on both themes, and the name it goes by.
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable, Hsla, ImageSource, IntoElement, ParentElement, Render, SharedString, Styled, WeakEntity, Window,
    component::input::{Input, InputEvent, InputState},
    img, px,
};

use super::{MIN_NAME, upload::{NAME_MAX, emoji_name, refusal}};
use crate::{
    Waffle, admin_dialog,
    crop_dialog::Cropped,
    palette,
    server_settings::{access::Page, api},
    ui::{self, Squircle as _},
};

// The dark and light surfaces people see a picture on, whichever theme this is.
const SURFACES: [(&str, u32); 2] = [("Dark", 0x1D1F24), ("Light", 0xFFFFFF)];
const PREVIEW: f32 = 64.;

/// `picture` drawn at `side` on a dark surface and a light one, side by side.
pub(super) fn on_both_surfaces(picture: impl Into<ImageSource>, side: f32) -> AnyElement {
    let picture = picture.into();
    let tile = |(_, color): (&str, u32)| {
        let fill: Hsla = palette::data_color(color);
        ui::row().flex_1().justify_center().py_4().squircle(ui::RADIUS_LG).bg(fill).child(img(picture.clone()).size(px(side)))
    };
    ui::row().gap_2().children(SURFACES.map(tile)).into_any_element()
}

struct EmojiForm {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    session: u64,
    cut: Cropped,
    name: Entity<InputState>,
    busy: bool,
    error: Option<SharedString>,
}

impl EmojiForm {
    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if self.busy || name.len() < MIN_NAME {
            return;
        }
        let Some(client) = self.waffle.read_with(cx, |w, _| w.client.clone()).ok().flatten() else { return };
        (self.busy, self.error) = (true, None);
        let (guild_id, session, data, waffle) = (self.guild_id.clone(), self.session, self.cut.data.clone(), self.waffle.clone());
        cx.spawn(async move |form, cx| {
            let result = api::create_emoji(&guild_id, &name, data).send_coded(&client).await;
            waffle
                .update(cx, |this, cx| match result {
                    Ok(_) => {
                        if this.settings_session() == Some(session) {
                            this.reload_server_page(Page::Emoji, cx);
                        }
                        if form.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                    }
                    Err(error) => admin_dialog::refused(&form, refusal(&error).0, |form, said| (form.busy, form.error) = (false, Some(said)), this, cx),
                })
                .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when its reply lands, holding only weak handles
        cx.notify();
    }
}

impl Render for EmojiForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("EmojiForm");
        let focus = self.name.focus_handle(cx);
        let picture: ImageSource = self.cut.picked().into();
        let name = ui::Field::marked("Emoji Name", true, cx)
            .child(ui::Input::new("emoji-name", Input::new(&self.name).appearance(false), &focus))
            .child(ui::FieldDescription::new("Emoji names must be at least 2 characters long and can only contain alphanumeric characters and underscores.", None, cx));
        let ready = self.typed(cx).len() >= MIN_NAME;
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Upload Emoji", "", cx))
            .child(on_both_surfaces(picture, PREVIEW))
            .child(name)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Upload", ui::ButtonVariant::Default, ready, self.busy.then_some("Uploading"), |this: &mut Self, _, cx| this.submit(cx), cx))
    }
}

impl Waffle {
    pub(super) fn name_emoji(&mut self, guild_id: String, session: u64, cut: Cropped, window: &mut Window, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let start = emoji_name(&cut.path);
        let form = cx.new(|cx| {
            let allowed = |text: &str| text.len() <= NAME_MAX && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            let name = cx.new(|cx| InputState::new(window, cx).default_value(start).validate(move |text, _| allowed(text)));
            name.update(cx, |state, cx| state.focus(window, cx));
            cx.subscribe(&name, |form: &mut EmojiForm, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => form.submit(cx),
                InputEvent::Change => cx.notify(), // lint-allow(global-notify): this is the dialog's own view, not the app
                _ => {}
            })
            .detach(); // lint-allow(detached-task): the subscription ends when the field drops with its dialog
            EmojiForm { waffle, guild_id, session, cut, name, busy: false, error: None }
        });
        self.open_admin_dialog(form, ui::DIALOG_SM, cx);
    }
}
