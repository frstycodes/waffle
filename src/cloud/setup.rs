//! The dialog that links a storage: which one, its keys if it takes any, then fetching rclone and signing in.
//! What happens behind it is in linking.rs.
use std::path::PathBuf;

use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, Focusable, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement as _, Styled, Task, WeakEntity, Window,
    prelude::FluentBuilder as _,
    component::input::{Input, InputEvent, InputState},
    div, px,
};

use super::{
    Bucket, Kept, Linked, Provider,
    logo::logo,
    rclone,
};
use crate::{Waffle, admin_dialog, chat::format_size, palette, ui::prelude::*};

const DOWNLOAD_NOTE: &str = "Waffle first downloads rclone, the free tool it uploads with (35 MB).";
const R2: &str = "https://developers.cloudflare.com/r2/get-started/";
const B2: &str = "https://www.backblaze.com/cloud-storage";
// The bar's place, so the dialog holds still from one wait to the next.
const WORKING_HEIGHT: f32 = 24.;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Step {
    Choose,
    // The S3 form.
    Keys,
    Downloading { done: u64, total: u64 },
    // The browser has the sign-in page.
    Browser,
    // A bucket's keys are being tried.
    Checking,
}

impl Step {
    pub(super) fn working(&self) -> bool {
        matches!(self, Step::Downloading { .. } | Step::Browser | Step::Checking)
    }
}

// The S3 form's fields, in order.
struct Keys {
    endpoint: Entity<InputState>,
    bucket: Entity<InputState>,
    region: Entity<InputState>,
    access_key: Entity<InputState>,
    secret: Entity<InputState>,
    public: Entity<InputState>,
}

pub(crate) struct CloudSetup {
    pub(super) waffle: WeakEntity<Waffle>,
    pub(super) provider: Provider,
    pub(crate) step: Step,
    keys: Keys,
    // The storage being signed in to again, or whose keys are edited.
    pub(super) again: Option<String>,
    // Files that were too big, attached again once a storage is linked.
    pub(super) waiting: Vec<PathBuf>,
    pub(super) needs_rclone: bool,
    pub(super) error: Option<SharedString>,
    // Dropped with the dialog, which stops whatever is under way.
    pub(super) task: Option<Task<()>>,
}

/// How much space a new account comes with. What each service offered in December 2026.
pub(crate) fn gift(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::GoogleDrive => Some("15 GB free"),
        Provider::OneDrive => Some("5 GB free"),
        Provider::PCloud => Some("Up to 10 GB free"),
        Provider::S3 => None,
    }
}

pub(crate) fn detail(provider: Provider) -> &'static str {
    match provider {
        Provider::GoogleDrive => "Waffle only sees the files it puts there.",
        Provider::OneDrive => "Microsoft asks for access to all your files.",
        Provider::PCloud => "New accounts start at 2 GB and grow as you set them up.",
        Provider::S3 => "Amazon S3, Cloudflare R2, Backblaze B2, MinIO and others.",
    }
}

/// A service's name with what it gives beside it, and its line under that.
pub(crate) fn service_text(provider: Provider, cx: &App) -> Div {
    let gift = gift(provider).map(|gift| div().flex_none().text_size(ui::TEXT_DETAIL).text_color(palette::muted(cx)).child(gift));
    ui::col()
        .flex_1()
        .gap_0p5()
        .child(ui::row().items_baseline().gap_2().child(ui::line(provider.label()).text_color(palette::strong(cx))).children(gift))
        .child(div().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).child(detail(provider)))
}

impl CloudSetup {
    fn new(waffle: WeakEntity<Waffle>, waiting: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |placeholder: &'static str, secret: bool| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(secret));
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.go(window, cx),
                InputEvent::Change => this.clear_error(cx),
                _ => {}
            })
            .detach(); // lint-allow(detached-task): the subscription ends when the field drops with its dialog
            input
        };
        let keys = Keys {
            endpoint: field("https://s3.example.com", false),
            bucket: field("my-files", false),
            region: field("us-east-1", false),
            access_key: field("", false),
            secret: field("", true),
            public: field("https://files.example.com", false),
        };
        Self { waffle, provider: Provider::GoogleDrive, step: Step::Choose, keys, again: None, waiting, needs_rclone: rclone::program().is_none(), error: None, task: None }
    }

    // Opens on a storage that's linked already: its sign-in page, or its keys with only the secret to type.
    fn start_again(&mut self, kept: &Kept, window: &mut Window, cx: &mut Context<Self>) {
        (self.provider, self.again) = (kept.provider(), Some(kept.id.clone()));
        let Linked::S3(bucket) = &kept.linked else { return self.link(None, window, cx) };
        let public = bucket.public.clone().unwrap_or_default();
        for (input, value) in [(&self.keys.endpoint, &bucket.endpoint), (&self.keys.bucket, &bucket.name), (&self.keys.region, &bucket.region), (&self.keys.access_key, &bucket.access_key), (&self.keys.public, &public)] {
            input.update(cx, |state, cx| state.set_value(value.clone(), window, cx));
        }
        self.keys.secret.update(cx, |state, cx| state.focus(window, cx));
        self.show(Step::Keys, cx);
    }

    fn bucket(&self, cx: &App) -> Result<(Bucket, String), &'static str> {
        let typed = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let k = &self.keys;
        let bucket = Bucket::from_typed(&typed(&k.endpoint), &typed(&k.bucket), &typed(&k.region), &typed(&k.access_key), &typed(&k.public))?;
        match typed(&k.secret).trim() {
            "" => Err("Fill in the secret access key."),
            secret => Ok((bucket, secret.to_owned())),
        }
    }

    fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.error.take().is_some() {
            cx.notify();
        }
    }

    // The primary button, and Enter in the form.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.step.working() {
            return;
        }
        self.error = None;
        let typed = match (self.provider, &self.step) {
            (Provider::S3, Step::Choose) => {
                self.keys.endpoint.update(cx, |state, cx| state.focus(window, cx));
                return self.show(Step::Keys, cx);
            }
            (Provider::S3, _) => match self.bucket(cx) {
                Ok(typed) => Some(typed),
                Err(missing) => {
                    self.error = Some(missing.into());
                    return cx.notify();
                }
            },
            _ => None,
        };
        self.link(typed, window, cx);
    }

    pub(crate) fn show(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        cx.notify();
    }

    // Back to the list, stopping whatever was under way.
    fn restart(&mut self, cx: &mut Context<Self>) {
        (self.task, self.error, self.again) = (None, None, None);
        self.show(Step::Choose, cx);
    }

    fn choices(&self, cx: &mut Context<Self>) -> Div {
        ui::col().gap_0p5().children(Provider::ALL.map(|provider| {
            let id = SharedString::from(format!("cloud-{provider:?}"));
            ui::DropdownMenuItem::new(id, cx).toggled(self.provider == provider, cx).h_auto().gap_3p5().px_3().py_2p5().child(logo(provider, px(ui::AVATAR_XL))).child(service_text(provider, cx)).on_click(cx.listener(move |this, _, _, cx| {
                if this.provider != provider {
                    (this.provider, this.error) = (provider, None);
                    cx.notify();
                }
            }))
        }))
    }

    fn form(&self, cx: &App) -> Div {
        let input = |id: &'static str, state: &Entity<InputState>| {
            let focus = state.focus_handle(cx);
            ui::Input::new(id, Input::new(state).appearance(false), &focus)
        };
        let k = &self.keys;
        let pair = |a: Div, b: Div| ui::row().items_start().gap_3().child(a.flex_1().min_w_0()).child(b.flex_1().min_w_0());
        let site = |id: &'static str, name: &'static str, url: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Link).size(ui::ButtonSize::Sm).child(name).on_click(move |_, _, cx| cx.open_url(url));
        let none_yet = ui::row()
            .flex_wrap()
            .gap_x_1()
            .text_size(ui::TEXT_DETAIL)
            .text_color(palette::muted(cx))
            .child("No bucket yet?")
            .child(site("cloud-r2", "Cloudflare R2", R2))
            .child("and")
            .child(site("cloud-b2", "Backblaze B2", B2))
            .child("each give you 10 GB free.");
        ui::col()
            .gap_4()
            .when(self.again.is_none(), |form| form.child(none_yet))
            .child(ui::Field::new("Endpoint", cx).child(input("cloud-endpoint", &k.endpoint)).child(ui::FieldDescription::new("Your storage's S3 address. Leave it empty for Amazon S3.", None, cx)))
            .child(pair(ui::Field::marked("Bucket", true, cx).child(input("cloud-bucket", &k.bucket)), ui::Field::new("Region", cx).child(input("cloud-region", &k.region))))
            .child(pair(ui::Field::marked("Access key ID", true, cx).child(input("cloud-access-key", &k.access_key)), ui::Field::marked("Secret access key", true, cx).child(input("cloud-secret", &k.secret))))
            .child(ui::Field::new("Public address", cx).child(input("cloud-public", &k.public)).child(ui::FieldDescription::new("Where the bucket's files open for anyone. Without one, links stop working after 7 days.", None, cx)))
    }

    fn progress(&self) -> Div {
        let bar = match self.step {
            Step::Downloading { done, total } if total > 0 => ui::Progress::new(done as f32 / total as f32),
            _ => ui::Progress::indeterminate("cloud-working"),
        };
        ui::col().min_h(px(WORKING_HEIGHT)).justify_center().child(bar)
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let quiet = |id: &'static str, label: &'static str| ui::Button::new(id).variant(ui::ButtonVariant::Secondary).child(label);
        let close = |id, label| {
            let waffle = self.waffle.clone();
            quiet(id, label).on_click(move |_, _, cx| admin_dialog::close(&waffle, cx))
        };
        let footer = ui::DialogFooter::new();
        match &self.step {
            Step::Choose => {
                let label = if self.provider == Provider::S3 { "Continue".to_owned() } else { format!("Sign in with {}", self.provider.company()) };
                footer.child(close("cloud-cancel", "Cancel")).child(ui::Button::new("cloud-go").child(label).on_click(cx.listener(|this, _, window, cx| this.go(window, cx))))
            }
            Step::Keys => {
                let back = match self.again {
                    Some(_) => close("cloud-back", "Cancel"),
                    None => quiet("cloud-back", "Back").on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
                };
                let label = if self.again.is_some() { "Save changes" } else { "Connect bucket" };
                footer.child(back).child(ui::Button::new("cloud-link").child(label).on_click(cx.listener(|this, _, window, cx| this.go(window, cx))))
            }
            Step::Downloading { .. } | Step::Browser | Step::Checking if self.again.is_some() => footer.child(close("cloud-stop", "Cancel")),
            Step::Downloading { .. } | Step::Browser | Step::Checking => footer.child(quiet("cloud-stop", "Cancel").on_click(cx.listener(|this, _, _, cx| this.restart(cx)))),
        }
    }

    fn words(&self) -> (String, String) {
        let name = self.provider.label();
        let said = |title: &str, line: &str| (title.to_owned(), line.to_owned());
        match &self.step {
            Step::Choose => said("Where should your big files go?", "Files over your upload limit go to your own storage, and Waffle sends a link to them."),
            Step::Keys if self.again.is_some() => said("Edit keys and address", "Type the secret access key again to save. It stays on this computer."),
            Step::Keys => said("Connect your bucket", "Any storage that works with S3. Your keys stay on this computer."),
            Step::Downloading { done, total } if *total > 0 => ("Downloading rclone".into(), format!("The free tool Waffle uploads with. {} of {}.", format_size(*done), format_size(*total))),
            Step::Downloading { .. } => said("Getting ready", "One moment."),
            Step::Browser => (format!("Finish signing in to {name}"), "Your browser has the sign-in page. It says rclone, the tool Waffle uploads with.".into()),
            Step::Checking => said("Checking your keys", "One moment."),
        }
    }
}

impl Render for CloudSetup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CloudSetup");
        let (title, line) = self.words();
        let body = match &self.step {
            Step::Choose => self.choices(cx).into_any_element(),
            Step::Keys => self.form(cx).into_any_element(),
            Step::Downloading { .. } | Step::Browser | Step::Checking => self.progress().into_any_element(),
        };
        let note = (self.needs_rclone && self.step == Step::Choose).then(|| ui::FieldDescription::new(DOWNLOAD_NOTE, None, cx));
        ui::col()
            .gap_4()
            .child(admin_dialog::head(title, line, cx))
            .child(body)
            .children(note)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(self.footer(cx))
    }
}

impl Waffle {
    /// Opens the dialog that links a storage; `waiting` are the files to attach once it's done.
    pub(crate) fn open_cloud_setup(&mut self, waiting: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let waffle = cx.weak_entity();
        let form = cx.new(|cx| CloudSetup::new(waffle, waiting, window, cx));
        self.open_admin_dialog(form, ui::DIALOG_MD, cx);
    }

    /// The same for one service, straight to its sign-in or its form.
    pub(crate) fn link_cloud(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        self.with_cloud_setup(window, cx, move |form, window, cx| {
            form.provider = provider;
            form.go(window, cx);
        });
    }

    /// Signs in again to a storage that's linked, or edits a bucket's keys and address.
    pub(crate) fn relink_cloud(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kept) = self.cloud().and_then(|cloud| cloud.get(id)).cloned() else { return };
        self.with_cloud_setup(window, cx, move |form, window, cx| form.start_again(&kept, window, cx));
    }

    // Deferred, as the form reads Waffle, which is still being changed here.
    fn with_cloud_setup(&mut self, window: &mut Window, cx: &mut Context<Self>, start: impl FnOnce(&mut CloudSetup, &mut Window, &mut Context<CloudSetup>) + 'static) {
        self.open_cloud_setup(Vec::new(), window, cx);
        if let Some(form) = self.admin_form::<CloudSetup>() {
            window.defer(cx, move |window, cx| form.update(cx, |form, cx| start(form, window, cx)));
        }
    }
}

#[cfg(debug_assertions)]
impl CloudSetup {
    /// Holds the dialog at one step for a demo scene.
    pub(crate) fn pose(&mut self, provider: Provider, step: Step, error: Option<&'static str>, cx: &mut Context<Self>) {
        (self.provider, self.error) = (provider, error.map(Into::into));
        self.show(step, cx);
    }
}
