// Notifications through UNUserNotificationCenter, posted as Waffle's bundle with its name and icon. A bare
// binary has no bundle to post as (UNUserNotificationCenter raises on one), so `cargo run` wraps the build
// in a dev bundle first (tools/macos-run.sh).
use std::{
    cell::OnceCell,
    path::Path,
    sync::{Arc, Mutex, Once},
};

use block2::{DynBlock, RcBlock};
use objc2::{
    AllocAnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString, NSURL, ns_string};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationActionOptions, UNNotificationAttachment, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNTextInputNotificationAction, UNTextInputNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use super::{Click, Note, Picture, clicked};

// The category of notifications that take a reply, and its one action.
const REPLY: &str = "reply";

define_class!(
    // Shows banners while Waffle is in front (macOS hides them by default) and routes clicks back to it.
    #[unsafe(super(NSObject))]
    #[name = "WaffleNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            if let Some(link) = response.notification().request().content().targetContentIdentifier() {
                let link = link.to_string();
                if response.actionIdentifier().to_string() != REPLY {
                    clicked(Click::Open(link));
                } else if let Some(typed) = response.downcast_ref::<UNTextInputNotificationResponse>() {
                    clicked(Click::Reply { link, text: typed.userText().to_string() });
                }
            }
            done.call(());
        }
    }
);

thread_local! {
    // The center holds its delegate weakly.
    static DELEGATE: OnceCell<Retained<Delegate>> = const { OnceCell::new() };
}

// Takes clicks from launch on, so one that started Waffle still opens its channel.
pub fn install() {
    let Some(center) = center() else { return };
    DELEGATE.with(|cell| {
        // SAFETY: a plain NSObject subclass with no ivars.
        let delegate = cell.get_or_init(|| unsafe { msg_send![Delegate::alloc(), init] });
        center.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));
        center.setNotificationCategories(&categories());
    });
}

// Beside the text goes one picture: the message's own, or else its sender's.
pub fn picture_of(note: &Note) -> Option<&str> {
    note.avatar.as_deref()
}

pub fn image_of(note: &Note) -> Option<&str> {
    note.image.as_deref()
}

// Asks for permission the first time (later calls answer at once), then posts.
pub fn post(note: &Note, sender: Option<Picture>, image: Option<Picture>) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&note.title));
    content.setBody(&NSString::from_str(&note.body));
    content.setTargetContentIdentifier(Some(&NSString::from_str(&note.link)));
    if note.reply {
        content.setCategoryIdentifier(&NSString::from_str(REPLY));
    }
    let picture = Arc::new(image.or(sender));
    if let Some(attachment) = picture.as_ref().as_ref().and_then(|p| attachment(p.path())) {
        content.setAttachments(&NSArray::from_retained_slice(&[attachment]));
    }
    // Every notice about Waffle itself has no link; an empty identifier would be refused.
    let id = if note.link.is_empty() { crate::nonce() } else { note.link.clone() };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
    if let Ok(mut posted) = POSTED.lock() {
        posted.retain(|p| *p != id);
        if posted.len() >= POSTED_KEPT {
            posted.remove(0);
        }
        posted.push(id);
    }
    let poster = center.clone();
    let then_post = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        if granted.as_bool() {
            // The file has to outlast the hand-over, and is deleted after it if macOS left it.
            let picture = picture.clone();
            let handed_over = RcBlock::new(move |_: *mut NSError| _ = &picture);
            poster.addNotificationRequest_withCompletionHandler(&request, Some(&handed_over));
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge, &then_post);
}

// macOS moves the file into its own store.
fn attachment(path: &Path) -> Option<Retained<UNNotificationAttachment>> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    // SAFETY: a file URL and no options.
    unsafe { UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(ns_string!(""), &url, None) }.ok()
}

// The notifications posted this run, by their link, oldest first: what `forget` looks through.
static POSTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
const POSTED_KEPT: usize = 100;

// Takes the notifications whose link passes `gone` out of Notification Center.
pub fn forget(gone: impl Fn(&str) -> bool) {
    let Ok(mut posted) = POSTED.lock() else { return };
    let ids: Vec<Retained<NSString>> = posted.extract_if(.., |link| gone(link)).map(|link| NSString::from_str(&link)).collect();
    drop(posted);
    if let Some(center) = (!ids.is_empty()).then(center).flatten() {
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&ids));
    }
}

// A message's notification takes a text reply in place, as Discord's does.
fn categories() -> Retained<NSSet<UNNotificationCategory>> {
    let reply = UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &NSString::from_str(REPLY),
        ns_string!("Reply"),
        UNNotificationActionOptions::empty(),
        ns_string!("Send"),
        ns_string!("Reply"),
    );
    let actions = NSArray::from_retained_slice(&[Retained::into_super(reply)]);
    let category = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(&NSString::from_str(REPLY), &actions, &NSArray::new(), UNNotificationCategoryOptions::empty());
    NSSet::from_retained_slice(&[category])
}

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        static WARN: Once = Once::new();
        WARN.call_once(|| eprintln!("[notify] not running from an app bundle, so macOS has nothing to post notifications as"));
        return None;
    }
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

// The Dock icon bouncing until this is dropped or Waffle comes forward.
pub(super) struct Bounce(isize);

const CRITICAL_REQUEST: usize = 0;

impl Bounce {
    pub(super) fn start() -> Self {
        // SAFETY: NSApplication's own shared object, asked on the main thread, where calls ring.
        Self(unsafe {
            let app: Retained<objc2::runtime::AnyObject> = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
            objc2::msg_send![&*app, requestUserAttention: CRITICAL_REQUEST]
        })
    }
}

impl Drop for Bounce {
    fn drop(&mut self) {
        // SAFETY: as above, with the request it answered.
        unsafe {
            let app: Retained<objc2::runtime::AnyObject> = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
            let _: () = objc2::msg_send![&*app, cancelUserAttentionRequest: self.0];
        }
    }
}
