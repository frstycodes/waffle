//! What a message says of your storages, to you alone: where its files are, or why none took them.
use std::{collections::HashMap, rc::Rc};

use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, WeakEntity, div, px};

use super::{
    Cloud, Kept, Provider,
    choice::Pick,
    kept::{Sent, hidden},
    logo::logo,
    pick::For,
    rclone::{Failed, Why},
};
use crate::{
    Waffle, chat::ACCESSORY_GAP, discord::{Message, SendState}, icons::Glyph, palette, sending::refusals::Refusal, ui,
};

/// The line under each message that has files in your storage, by message.
pub(crate) type Notes = Rc<HashMap<String, Vec<(Provider, String)>>>;

/// What helps a message no storage took.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Way {
    // Another storage is linked.
    Another,
    // None left to try.
    Link,
    // The only one has to be signed in to again.
    SignIn(String),
    // The file itself is the trouble.
    Again,
}

/// Why a message's files got nowhere.
#[derive(Debug, PartialEq)]
pub struct Stuck {
    text: String,
    way: Way,
}

impl Stuck {
    pub(super) fn gone(name: &str) -> Self {
        Self { text: format!("Not sent. {name} isn't where it was on this computer."), way: Way::Again }
    }

    // `last` is the storage that failed last, and how; None when none was worth trying.
    pub(super) fn new(cloud: &Cloud, pick: &Pick, name: &str, last: Option<(Kept, Failed)>) -> Self {
        let several = cloud.storages.len() > 1;
        let chosen = cloud.chosen(pick).is_some();
        let Some((kept, failed)) = last else {
            let out = cloud.storages.iter().find(|s| s.trouble.as_ref().is_some_and(|t| t.why == Why::SignedOut));
            return match (cloud.storages.is_empty(), out) {
                (true, _) => Self { text: "Not sent. You have no storage linked any more.".into(), way: Way::Link },
                (_, Some(out)) if !cloud.storages.iter().any(|s| s.trouble.is_none()) => Self { text: format!("Not sent. {} signed you out.", cloud.called(out)), way: Way::SignIn(out.id.clone()) },
                _ if several => Self { text: format!("Not sent. None of your storages has room for {name}."), way: Way::Link },
                _ => Self { text: format!("Not sent. Your storage has no room for {name}."), way: Way::Link },
            };
        };
        if several && !chosen {
            return Self { text: "Not sent. None of your storages could take this file.".into(), way: Way::Link };
        }
        let called = cloud.called(&kept);
        let only = if several { ", and you chose only that one." } else { "." };
        let text = match failed.why {
            Why::Full => format!("Not sent. {called} is full{only}"),
            Why::Busy => format!("Not sent. {called} is too busy right now{only}"),
            Why::SignedOut => format!("Not sent. {called} signed you out{only}"),
            Why::Unreachable => format!("Not sent. {called} can't be reached{only}"),
            Why::Refused | Why::Missing | Why::Other => format!("Not sent. {}", failed.said),
        };
        let way = match (several, failed.why) {
            (true, _) => Way::Another,
            (false, Why::SignedOut) => Way::SignIn(kept.id),
            (false, _) => Way::Link,
        };
        Self { text, way }
    }
}

fn was(why: Why) -> &'static str {
    match why {
        Why::Full => "was full",
        Why::Busy => "was too busy",
        Why::SignedOut => "had signed you out",
        Why::Unreachable => "couldn't be reached",
        Why::Refused | Why::Missing | Why::Other => "didn't take it",
    }
}

fn said(cloud: &Cloud, sent: &Sent) -> Option<(Provider, String)> {
    let kept = cloud.get(&sent.storage)?;
    let called = cloud.called(kept);
    let text = match &sent.instead_of {
        Some(_) if hidden() => format!("Went to {called} instead"),
        Some((other, why)) => format!("Went to {called} instead, {other} {}", was(*why)),
        None => format!("In {called}"),
    };
    Some((kept.provider(), text))
}

pub(crate) fn notes(cloud: Option<&Cloud>, messages: &[Message]) -> Notes {
    let mut notes: HashMap<String, Vec<(Provider, String)>> = HashMap::new();
    if let Some(cloud) = cloud.filter(|cloud| cloud.listed().next().is_some()) {
        let shown: std::collections::HashSet<&str> = messages.iter().map(|m| m.id.as_str()).collect();
        for sent in cloud.listed() {
            let Some(id) = sent.message_id.as_deref().filter(|id| shown.contains(id)) else { continue };
            let Some(note) = said(cloud, sent) else { continue };
            let under = notes.entry(id.to_owned()).or_default();
            if !under.contains(&note) {
                under.push(note);
            }
        }
    }
    Rc::new(notes)
}

/// The lines under a message whose files went to your storage, or are moving on to another.
pub(crate) fn went(message: &Message, job: Option<&crate::UploadJob>, notes: &Notes, cx: &App) -> Vec<AnyElement> {
    let lines = match message.state {
        SendState::Sent => notes.get(&message.id).cloned().unwrap_or_default(),
        SendState::Sending => {
            let moving = |file: &super::share::CloudFile| {
                let ((provider, to), (from, why)) = (file.now.clone()?, file.instead_of.clone().filter(|_| file.placed.is_none())?);
                Some((provider, format!("{from} {}, sending to {to}", was(why))))
            };
            job.into_iter().flat_map(|job| &job.cloud).filter_map(moving).collect()
        }
        SendState::Failed => Vec::new(),
    };
    let line = |(i, (provider, text)): (usize, (Provider, String))| {
        let line = ui::row().gap_1p5().max_w_full().text_size(ui::TEXT_XS).line_height(ui::LINE_XS).text_color(palette::muted(cx)).child(logo(provider, ui::ICON_SM)).child(ui::truncating(SharedString::from(format!("went-{}-{i}", message.id)), text));
        div().pt(px(ACCESSORY_GAP)).child(line).into_any_element()
    };
    lines.into_iter().enumerate().map(line).collect()
}

/// Under a message no storage took: why, and the ways out.
pub(crate) fn failure(message: &Message, text: &str, way: &Way, this: &WeakEntity<Waffle>, cx: &App) -> AnyElement {
    let button = |id: &str, label: &'static str, variant: ui::ButtonVariant| ui::Button::new(SharedString::from(format!("{id}-{}", message.id))).variant(variant).child(label);
    let act = |run: fn(&mut Waffle, &Message, &gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::Context<Waffle>)| {
        let (this, message) = (this.clone(), message.clone());
        move |e: &gpui_kit::ClickEvent, window: &mut gpui_kit::Window, cx: &mut App| {
            cx.stop_propagation();
            this.update(cx, |this, cx| run(this, &message, e, window, cx)).ok();
        }
    };
    let main = match way {
        Way::Another => Some(button("cloud-another", "Send to another", ui::ButtonVariant::Default).on_click(act(|this, message, e, _, cx| this.open_cloud_choice(e.position(), For::Resend(Box::new(message.clone())), cx)))),
        Way::Link => Some(button("cloud-link", "Link another", ui::ButtonVariant::Default).on_click(act(|this, _, _, window, cx| this.open_cloud_setup(Vec::new(), window, cx)))),
        Way::SignIn(id) => {
            let (this, id) = (this.clone(), id.clone());
            Some(button("cloud-sign-in", "Sign in again", ui::ButtonVariant::Default).on_click(move |_, window, cx| {
                cx.stop_propagation();
                this.update(cx, |this, cx| this.relink_cloud(&id, window, cx)).ok();
            }))
        }
        Way::Again => None,
    };
    let again = button("cloud-again", "Try again", ui::ButtonVariant::Secondary).on_click(act(|this, message, _, _, cx| this.retry(message.clone(), cx)));
    let delete = button("cloud-discard", "Delete message", ui::ButtonVariant::Ghost).on_click(act(|this, message, _, _, cx| this.delete(message.clone(), cx)));
    let why = ui::row().items_start().gap_1p5().text_size(ui::TEXT_SM).line_height(ui::LINE_SM).text_color(palette::danger_ink(cx)).child(ui::row().h(ui::LINE_SM).flex_none().child(ui::Icon::new(Glyph::WarningCircle).size(ui::ICON_MD))).child(div().min_w_0().child(text.to_owned()));
    ui::col().pt(px(ACCESSORY_GAP)).gap_2().child(why).child(ui::row().flex_wrap().gap_2().children(main).child(again).child(delete)).into_any_element()
}

impl Waffle {
    /// No storage took the message's files: it stays in the feed with what to do about it.
    pub(crate) fn cloud_stuck(&mut self, channel_id: &str, nonce: &str, stuck: Stuck, cx: &mut gpui_kit::Context<Self>) {
        if let Some(task) = self.upload_tasks.remove(nonce) {
            // lint-allow(detached-task): this runs inside that task, so it ends itself
            task.detach();
        }
        self.next_in_line(channel_id, nonce, false, cx);
        if let Some(job) = self.uploads.get_mut(nonce) {
            job.error = Some(stuck.text.clone());
        }
        let failed = self.feeds.get_mut(channel_id).and_then(|f| std::sync::Arc::make_mut(&mut f.messages).iter_mut().find(|m| m.nonce.as_deref() == Some(nonce) && m.state != SendState::Sent));
        match failed {
            Some(message) => message.state = SendState::Failed,
            None => return self.forget_upload(nonce),
        }
        self.desk.refusals.insert(nonce.to_owned(), Refusal { text: stuck.text, reasons: false, cloud: Some(stuck.way) });
        self.redraw_main(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::kept::tests::{drive, sent};

    fn failed(why: Why) -> Failed {
        Failed { why, said: "Said".into() }
    }

    #[test]
    fn a_stuck_message_says_what_would_help() {
        let two = Cloud { storages: vec![drive("1", "a@x", 8), drive("2", "b@x", 1)], ..Default::default() };
        let one = Cloud { storages: vec![drive("1", "a@x", 8)], ..Default::default() };
        let only = Pick::Only("1".into());
        let stuck = |cloud: &Cloud, pick: &Pick, last: Option<Why>| {
            let stuck = Stuck::new(cloud, pick, "ep4.mov", last.map(|why| (cloud.storages[0].clone(), failed(why))));
            (stuck.text, stuck.way)
        };
        assert_eq!(stuck(&two, &only, Some(Why::Full)), ("Not sent. a@x is full, and you chose only that one.".into(), Way::Another));
        assert_eq!(stuck(&two, &Pick::Usual, Some(Why::Full)), ("Not sent. None of your storages could take this file.".into(), Way::Link));
        assert_eq!(stuck(&two, &Pick::Usual, None), ("Not sent. None of your storages has room for ep4.mov.".into(), Way::Link));
        assert_eq!(stuck(&one, &Pick::Usual, Some(Why::Busy)), ("Not sent. a@x is too busy right now.".into(), Way::Link));
        assert_eq!(stuck(&one, &Pick::Usual, Some(Why::SignedOut)), ("Not sent. a@x signed you out.".into(), Way::SignIn("1".into())));
        assert_eq!(stuck(&one, &Pick::Usual, Some(Why::Other)).0, "Not sent. Said");
        assert_eq!(stuck(&Cloud::default(), &Pick::Usual, None).1, Way::Link);
        let mut out = one.clone();
        out.failed("1", &failed(Why::SignedOut), 0);
        assert_eq!(stuck(&out, &Pick::Usual, None).1, Way::SignIn("1".into()));
    }

    #[test]
    fn a_message_says_where_its_files_went_once_each() {
        let file = |storage: &str, path: &str, instead: Option<Why>| Sent { message_id: Some("m".into()), instead_of: instead.map(|why| ("a@x".to_owned(), why)), ..sent(storage, path, 1) };
        let cloud = Cloud { storages: vec![drive("1", "a@x", 8), drive("2", "b@x", 1)], sent: vec![file("1", "x", None), file("1", "y", None), file("2", "z", Some(Why::Busy))], ..Default::default() };
        let messages = [Message { id: "m".into(), ..Default::default() }];
        let notes = notes(Some(&cloud), &messages);
        let said: Vec<&str> = notes["m"].iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(said, ["In a@x", "Went to b@x instead, a@x was too busy"]);
        assert!(super::notes(Some(&cloud), &[]).is_empty() && super::notes(None, &messages).is_empty());
    }
}
