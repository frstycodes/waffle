// Discord's privacy codes: the call's in the connection popover, a stream's and a person's in dialogs, each in
// groups of five digits to read aloud, with Copy.
use gpui_kit::{Render, WeakEntity};

use super::*;

// What `Waffle::copied` holds after a code is copied.
const COPIED: &str = "privacy-code";
const DIGITS: usize = 5;
const COLUMNS: usize = 3;

#[derive(Clone, PartialEq, Eq)]
enum Subject {
    // Whose stream.
    Stream(String),
    Person(String),
}

// The code in a dialog, read again as people come and go.
struct CodeCard {
    subject: Subject,
    waffle: WeakEntity<Waffle>,
    _changes: gpui_kit::Subscription,
}

impl Render for CodeCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("CodeCard");
        let Some(waffle) = self.waffle.upgrade() else { return div() };
        let app = waffle.read(cx);
        let (heading, code) = match &self.subject {
            Subject::Stream(id) => ("Privacy Code", app.privacy_code(Some(id))),
            Subject::Person(id) => ("Verification Code", app.verification_code(id)),
        };
        let copied = app.code_copied();
        let Some(code) = code else {
            return div().text_color(palette::muted(cx)).child("Unable to display verification code");
        };
        let body = ui::col().gap_4().child(code_block(heading, &code, copied, self.waffle.clone(), cx));
        let Subject::Person(id) = &self.subject else { return body };
        let verified = app.verified(id);
        let (id, waffle) = (id.clone(), self.waffle.clone());
        let toggle = ui::Item::setting("code-verified", false, cx).px_0().child(ui::settings_text("Mark as Verified", None::<&str>, cx)).child(ui::Switch::new("code-verified-switch").checked(verified).on_click(move |_, _, cx| {
            _ = waffle.update(cx, |this, cx| this.set_verified(&id, !verified, cx));
        }));
        body.child(toggle)
    }
}

impl Waffle {
    // The call's code, or a watched stream's.
    pub(super) fn privacy_code(&self, streamer: Option<&str>) -> Option<String> {
        let call = self.call.as_ref()?;
        self.stage_ui.demo_codes.as_ref().map(|[code, _]| code.clone()).or_else(|| call.session.privacy_code(streamer))
    }

    fn verification_code(&self, user_id: &str) -> Option<String> {
        let call = self.call.as_ref()?;
        self.stage_ui.demo_codes.as_ref().map(|[_, code]| code.clone()).or_else(|| call.session.verification_code(user_id))
    }

    // The dialogs with made-up codes: someone's, else their stream's.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_code(&mut self, user_id: &str, stream: bool, cx: &mut Context<Self>) {
        self.stage_ui.demo_codes = Some(["102938475610293847561029384756".into(), "123450678912345067891234506789123450678912345".into()]);
        match stream {
            true => self.open_stream_code(user_id.to_owned(), cx),
            false => self.open_person_code(user_id.to_owned(), cx),
        }
    }

    fn open_stream_code(&mut self, id: String, cx: &mut Context<Self>) {
        let body = "Compare the numbers below with your friends. If they match, this stream is end-to-end encrypted. A new code is generated when people join or leave this stream.";
        self.open_code("Stream Privacy Code", body.into(), Subject::Stream(id), cx);
    }

    fn open_person_code(&mut self, id: String, cx: &mut Context<Self>) {
        let name = self.user_name(&id, cx);
        if self.call.as_ref().is_some_and(|c| c.session.keys_disagree(&id)) {
            let body = format!("Found multiple verification codes for {name}. Someone could be attempting to intercept or listen in on your conversation. You should disconnect from the call and try again.");
            return self.notice("Unable to display verification code", body, "Okay", cx);
        }
        let body = format!("Compare the numbers below with {name}. If they match, mark them as verified. A new code is generated when either of you join a call or change devices.");
        self.open_code("Verification Code", body, Subject::Person(id), cx);
    }

    fn open_code(&mut self, title: &'static str, body: String, subject: Subject, cx: &mut Context<Self>) {
        self.notice(title, body, "Done", cx);
        let waffle = cx.entity();
        let view = cx.new(|cx| CodeCard { subject, waffle: waffle.downgrade(), _changes: super::popout::redraw_with(&waffle, cx) });
        self.set_dialog_view(view.into());
    }

    // A watched stream's "View Stream Privacy Code", while it's end-to-end encrypted.
    pub(super) fn stream_code_entry(&self, streamer_id: &str) -> Option<Entry> {
        self.privacy_code(Some(streamer_id))?;
        let id = streamer_id.to_owned();
        Some(
            item("View Stream Privacy Code", move |this, _, cx| this.open_stream_code(id.clone(), cx))
            .icon(Glyph::Shield)
            .entry(),
        )
    }

    // "View Verification Code" on someone in our end-to-end encrypted call.
    pub(crate) fn verification_entry(&self, user_id: &str) -> Option<Entry> {
        if user_id == self.my_id() {
            return None;
        }
        self.verification_code(user_id)?;
        let id = user_id.to_owned();
        Some(
            item("View Verification Code", move |this, _, cx| this.open_person_code(id.clone(), cx))
            .icon(Glyph::Shield)
            .entry(),
        )
    }

    // A code was just copied: its button says so for a moment.
    pub(super) fn code_copied(&self) -> bool {
        self.copied.as_deref() == Some(COPIED)
    }

    // Verified holds for the keys whose code was read: a new device or call brings new ones, unverified again.
    fn verified(&self, user_id: &str) -> bool {
        let Some(marked) = self.stage_ui.verified.get(user_id) else { return false };
        self.person_keys(user_id).as_ref() == Some(marked)
    }

    fn person_keys(&self, user_id: &str) -> Option<Vec<u8>> {
        let call = self.call.as_ref()?;
        self.stage_ui.demo_codes.as_ref().map(|[_, code]| code.clone().into_bytes()).or_else(|| Some(call.session.person_keys(user_id)?.concat()))
    }

    // The call header's shield once you've checked everyone here with you.
    pub(super) fn verified_mark(&self) -> Option<AnyElement> {
        let me = self.my_id();
        let others: Vec<String> = self.participants().into_iter().map(|v| v.user_id).filter(|id| id != me).collect();
        (!others.is_empty() && others.iter().all(|id| self.verified(id))).then(|| {
            div().id("call-verified").flex_none().text_color(palette::status(discord::Status::Online)).child(crate::ui::Icon::new(Glyph::Shield).size(ui::ICON_XL)).tooltip(ui::Tooltip::text("All Participants Verified")).into_any_element()
        })
    }

    // The call's header with everyone in it verified.
    #[cfg(debug_assertions)]
    pub(crate) fn demo_verified(&mut self) {
        self.stage_ui.demo_codes = Some(["102938475610293847561029384756".into(), "1".into()]);
        self.call_pointer_on_chrome = true;
        for person in self.participants() {
            self.stage_ui.verified.insert(person.user_id, b"1".to_vec());
        }
    }

    fn set_verified(&mut self, user_id: &str, on: bool, cx: &mut Context<Self>) {
        let keys = self.person_keys(user_id).filter(|_| on);
        match keys {
            Some(keys) => {
                self.stage_ui.verified.insert(user_id.to_owned(), keys);
                let name = self.user_name(user_id, cx);
                self.show_toast(format!("{name} verified!"), cx);
            }
            None => _ = self.stage_ui.verified.remove(user_id),
        }
        cx.notify(); // lint-allow(global-notify): the dialog's own view follows the app
    }
}

// A code's heading with Copy, its digits in three columns under it.
pub(super) fn code_block(heading: &'static str, code: &str, copied: bool, waffle: WeakEntity<Waffle>, cx: &App) -> Div {
    let spoken = grouped(code);
    let text = spoken.join(" ");
    let copy = ui::Button::new("copy-code").variant(ui::ButtonVariant::Ghost).size(ui::ButtonSize::Sm).child(if copied { "Copied" } else { "Copy" }).on_click(move |_, _, cx| {
        _ = waffle.update(cx, |this, cx| this.copy_code(text.clone(), COPIED.into(), cx));
    });
    let group = |digits: Option<&String>| div().flex_1().text_center().children(digits.cloned());
    let rows = spoken.chunks(COLUMNS).map(|line| ui::row().flex_none().children((0..COLUMNS).map(|i| group(line.get(i)))));
    // lint-allow(unvirtualized-list): a code's three rows at most
    let digits = ui::col().flex_none().gap_2().p_3().squircle(RADIUS_SM).bg(palette::surface(palette::Level::Page, cx)).text_color(palette::strong(cx)).font_weight(FontWeight::MEDIUM).font_features(tabular()).children(rows);
    ui::col()
        .gap_2()
        .child(ui::row().justify_between().gap_2().child(ui::line(heading).font_weight(FontWeight::MEDIUM).text_color(palette::strong(cx))).child(copy))
        .child(digits)
}

// "12345 67890": five digits at a time, as they're read out.
fn grouped(code: &str) -> Vec<String> {
    code.chars().filter(char::is_ascii_digit).collect::<Vec<_>>().chunks(DIGITS).map(|group| group.iter().collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_reads_in_fives() {
        assert_eq!(grouped("123456789012345"), ["12345", "67890", "12345"]);
        assert_eq!(grouped("12345 67890"), ["12345", "67890"]);
    }
}
