// The rarer one-line notices: apps, server applications, voice hangouts, friend requests, and types Waffle doesn't know.
use super::*;

const APP_HELP: &str = "https://support.discord.com/hc/en-us/articles/15104189280151";
const GAME_HELP: &str = "https://support.discord.com/hc/en-us/articles/27893392334359";

// `s` already holds the author's name.
pub(super) fn line(message: &Message, s: Sentence, ctx: &Rc<RowContext>, cx: &App) -> (Glyph, Hsla, Sentence) {
    let (muted, positive, danger) = (palette::muted(cx), palette::positive_ink(cx), palette::danger_ink(cx));
    let app = message.application_name.as_deref();
    let plain = |text: &str| Sentence::new(&message.id, cx).text(text);
    match message.kind {
        32 => {
            let s = match app {
                Some(app) => s.text(" upgraded ").strong(app),
                None => s.text(" upgraded a deleted application"),
            };
            (Glyph::Gem, muted, s.text(" to premium for this server! 🎉"))
        }
        33 => (Glyph::ArrowRight, positive, app_help(app_line(s.text(" added"), app))),
        34 => (Glyph::ArrowLeft, danger, app_help(app_line(s.text(" removed"), app))),
        49 => (Glyph::Retry, positive, s.text(" has linked this channel to ").strong(app.unwrap_or("an app")).text(". Messages are now syncing.")),
        51 => {
            let s = s.text(" messaged you from ").strong(app.unwrap_or("a game")).text(". In-game chat may not include rich messaging features such as images, polls, or apps. ");
            (Glyph::Game, muted, outside(s, "Learn More", GAME_HELP))
        }
        // GAP: Discord names the applicant and the server from the application itself, which isn't fetched here;
        // these are its words for when it can't.
        52 => (Glyph::ArrowRight, positive, plain("This application was approved! Welcome!")),
        53 => (Glyph::ArrowLeft, danger, plain("This application was rejected.")),
        54 => (Glyph::ArrowLeft, danger, plain("This application has been withdrawn.")),
        65 => (Glyph::VolumeHigh, positive, hangout(message, s, ctx)),
        67 => (Glyph::User, positive, friends(message, s, ctx, cx)),
        _ => (Glyph::Info, muted, plain("Your Discord client doesn\u{2019}t support this message type. Please update it to see this message.")),
    }
}

fn app_line(s: Sentence, app: Option<&str>) -> Sentence {
    match app {
        Some(app) => s.text(" the ").strong(app).text(" app."),
        None => s.text(" a deleted application."),
    }
}

fn app_help(s: Sentence) -> Sentence {
    outside(s.text(" See our "), "help center", APP_HELP).text(" for more info.")
}

fn outside(s: Sentence, label: &'static str, url: &'static str) -> Sentence {
    let link = s.link(label).on_click(move |_, _, cx| {
        cx.stop_propagation();
        cx.open_url(url);
    });
    s.part(link)
}

fn hangout(message: &Message, s: Sentence, ctx: &Rc<RowContext>) -> Sentence {
    let Some(call) = &message.hangout else { return s.text(" started a voice hangout.") };
    let time = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
    let Some(lasted) = call.ended.as_deref().and_then(time).zip(time(&message.timestamp)).map(|(end, start)| crate::dm_call::lasted((end - start).num_seconds())) else {
        return s.text(" started a voice hangout.");
    };
    let others: Vec<String> = call.participants.iter().filter(|id| **id != message.author.id).filter_map(|id| ctx.name_for_id(id)).collect();
    company(&others).into_iter().fold(s, |s, (strong, text)| if strong { s.strong(&text) } else { s.text(&text) }).text(&format!(" hanging out for {lasted}."))
}

// Who hung out besides the one already named: two names, then how many more. Bold parts are `true`.
// Not verified: the joining words. Discord's plural forms for this line weren't readable, only its two names and count.
fn company(others: &[String]) -> Vec<(bool, String)> {
    let words = |text: &str| (false, text.to_owned());
    let name = |text: &String| (true, text.clone());
    match others {
        [] => vec![words(" was")],
        [one] => vec![words(" and "), name(one), words(" were")],
        [one, two] => vec![words(", "), name(one), words(", and "), name(two), words(" were")],
        [one, two, rest @ ..] => {
            let more = if rest.len() == 1 { "1 other".to_owned() } else { format!("{} others", rest.len()) };
            vec![words(", "), name(one), words(", "), name(two), words(&format!(", and {more} were"))]
        }
    }
}

// Whoever accepted is the author; the note is what the request said.
fn friends(message: &Message, s: Sentence, ctx: &Rc<RowContext>, cx: &App) -> Sentence {
    let mine = ctx.me.as_ref().is_some_and(|me| me.id == message.author.id);
    let (s, said) = match &ctx.notices.friend {
        Some(friend) if mine => (Sentence::new(&message.id, cx).text("You accepted ").name(friend, ctx).text("'s friend request."), " They said: "),
        _ => (s.text(" accepted your friend request."), " You said: "),
    };
    if message.content.is_empty() { s } else { s.text(said).strong(&message.content) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hangout_names_two_and_counts_the_rest() {
        let read = |names: &[&str]| company(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).into_iter().map(|(_, text)| text).collect::<String>();
        assert_eq!(read(&[]), " was");
        assert_eq!(read(&["Ana"]), " and Ana were");
        assert_eq!(read(&["Ana", "Jun"]), ", Ana, and Jun were");
        assert_eq!(read(&["Ana", "Jun", "Kai"]), ", Ana, Jun, and 1 other were");
        assert_eq!(read(&["Ana", "Jun", "Kai", "Mira"]), ", Ana, Jun, and 2 others were");
    }
}
