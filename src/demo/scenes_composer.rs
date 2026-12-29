// The composer: what can stand in it, over it and under a message it couldn't send.
use super::*;
use crate::discord::{LaterMessage, SendState};

pub(super) fn composer_scenes(waffle: &mut Waffle, scene: &str, window: &mut Window, cx: &mut Context<Waffle>) {
    match scene {
        // A voice message being recorded, and stopped with its playback controls.
        "voice-note-recording" => waffle.demo_voice_note(false, window, cx),
        "voice-note" => waffle.demo_voice_note(true, window, cx),
        // Words selected in the box with their formatting bar, Bold already on.
        "format-bar" => typed(waffle, "meet at the **old mill** at nine, bring snacks", Some(14..22), window, cx),
        "edit-in-place" => {
            let mine = waffle.feeds.get("general").and_then(|f| f.messages.iter().rev().find(|m| m.author.id == waffle.my_id() && !m.content.is_empty())).cloned();
            if let Some(mine) = mine {
                waffle.start_edit(mine, window, cx);
            }
        }
        // Past 90% of the limit: the counter in the corner.
        "char-count" => typed(waffle, &"waffles are better with honey. ".repeat(62), None, window, cx),
        // A pasted link that lost its trackers, with the way back.
        "clean-link" => {
            typed(waffle, "this one: https://waffles.example/recipe?id=4", None, window, cx);
            later(150, |this, _, cx| { let input = this.composer.clone(); this.tell_cleaned(&input, "https://waffles.example/recipe?id=4".into(), "https://waffles.example/recipe?id=4&utm_source=newsletter".into(), 1, cx) }, window, cx);
        }
        // Words in the box and a sticker waiting to go with them.
        "sticker-with-text" => {
            typed(waffle, "good morning", None, window, cx);
            later(150, |this, _, cx| this.pick_sticker(crate::discord::Sticker { id: "781291131828699156".into(), name: "Wave".into(), format: crate::discord::StickerFormat::Apng, tags: String::new() }, cx), window, cx);
        }
        // One word that names a sticker.
        "sticker-word" => {
            super::scenes_media::demo_stickers(waffle);
            typed(waffle, "wave", None, window, cx);
        }
        // The + menu while a game with room in its party is open.
        "plus-party" => {
            let game = crate::discord::RichPresence { name: "Celeste".into(), joinable: true, party: Some((1, 4)), ..Default::default() };
            let me = waffle.my_id().to_owned();
            waffle.presences.update(cx, |p, cx| p.edit(&me, cx).activities = vec![game]);
            let size = window.viewport_size();
            waffle.open_plus_menu(gpui_kit::point(size.width / 2., size.height * 0.9), cx);
        }
        "suggest-people" => typed(waffle, "ask @", None, window, cx),
        "suggest-channels" => typed(waffle, "over in #", None, window, cx),
        // One line of the token-shaped text Hold Up asks about; made up, it opens nothing.
        "hold-up-token" => {
            typed(waffle, "is this safe to post?", None, window, cx);
            later(150, |this, _, cx| {
                this.hold_up = Some(crate::send_options::HoldUp::Token);
                this.redraw_main(cx);
            }, window, cx);
        }
        // A new member under a server's five-minute rule, and one whose email isn't verified.
        "gate-email" | "gate-member" => {
            waffle.my_account.email = Some("me@example.com".into());
            waffle.my_account.email_verified = Some(scene == "gate-member");
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.owner_id = Some("8388608".into());
                guild.roles.iter_mut().for_each(|role| role.permissions = crate::discord::VIEW_CHANNEL | crate::discord::perm::SEND_MESSAGES);
                guild.my_roles.clear();
                guild.verification_level = if scene == "gate-email" { 1 } else { 3 };
                guild.me.joined_at = Some((chrono::Utc::now() - chrono::Duration::minutes(4)).to_rfc3339());
            }
        }
        "send-refused" => {
            let me = me_user();
            waffle.push_local(Message { id: "pending-refused".into(), channel_id: "general".into(), nonce: Some("refused".into()), author: me, content: "are you around later?".into(), timestamp: chrono::Utc::now().to_rfc3339(), state: SendState::Failed, ..Default::default() }, cx);
            waffle.desk.refusals.insert("refused".into(), crate::sending::refusals::Refusal { text: "Your message could not be delivered.".into(), reasons: true, cloud: None });
        }
        // Locked, with a moderator's Unlock in the bar over its composer.
        "thread-locked" => {
            let thread = super::scenes_people::demo_thread();
            let id = thread.id.clone();
            waffle.open_thread_panel(thread, window, cx);
            waffle.update_thread(&id, |t| t.thread.iter_mut().for_each(|meta| meta.locked = true));
        }
        "schedule-bar" => {
            waffle.demo_schedule(cx);
            typed(waffle, "happy birthday!! cake at six", None, window, cx);
        }
        "inbox-scheduled" => {
            let at = |hours: i64| chrono::Utc::now() + chrono::Duration::hours(hours);
            let one = |id: &str, channel_id: &str, content: &str, hours: i64, files: &[&str]| LaterMessage { id: id.into(), channel_id: channel_id.into(), content: content.into(), flags: 0, at: at(hours), files: files.iter().map(|f| (*f).to_owned()).collect(), poll: None, state: Default::default() };
            waffle.demo_later(vec![
                one("1", "general", "happy birthday!! cake at six", 20, &[]),
                one("2", "dm", "here are the photos from the ridge, the last few came out blurry but the sunset ones are great", 50, &["ridge-01.jpg", "ridge-02.jpg"]),
                LaterMessage { poll: Some("What should we cook for the Sunday picnic?".into()), ..one("4", "general", "", 60, &[]) },
                LaterMessage { state: crate::discord::LaterState::Denied, ..one("3", "general", "did this go out?", -2, &[]) },
            ]);
            waffle.inbox_tab = crate::inbox::InboxTab::Scheduled;
            waffle.inbox_open = true;
        }
        // A poll written and set to post tomorrow, and the free limit's dialog.
        "schedule-poll" => {
            waffle.open_poll_creator(window, cx);
            waffle.fill_poll_creator("Which waffle wins?", &[("Belgian", Some("🧇")), ("Chicken and waffles", Some("🍗"))], window, cx);
            waffle.demo_schedule_poll(cx);
        }
        "schedule-limit" => waffle.later_full(cx),
        // Favorites first, then this server's; other servers' last and dimmed.
        "emoji-favorites" => {
            waffle.demo_favorites(&["fire", "waffle", "heart"], Vec::new());
            waffle.open_emoji_picker(crate::EmojiTarget::Composer, window, cx);
        }
        // The most used and one group folded away.
        "emoji-folded" => {
            waffle.account_settings.emoji_folded = vec!["RECENT".into(), "nature".into()];
            waffle.open_emoji_picker(crate::EmojiTarget::Composer, window, cx);
        }
        "gifs-favorites" | "gifs-favorites-empty" => {
            let gifs = [(480., 270.), (320., 420.), (500., 280.), (300., 300.), (480., 200.)].iter().enumerate().map(|(i, &(w, h))| crate::expression_favorites::FavoriteGif::new(&format!("https://gifs.example/{i}"), ["testdata/gifv.mp4", "demo/banner.png"][i % 2], w, h));
            waffle.demo_favorites(&[], if scene == "gifs-favorites" { gifs.collect() } else { Vec::new() });
            waffle.open_gifs(window, cx);
            waffle.gif_picker = Some(crate::overlays::GifPicker { favorites: true, ..Default::default() });
        }
        // The categories, the first pictured by the newest favorite's clip.
        "gifs-categories" => {
            let gif = crate::expression_favorites::FavoriteGif::new("https://gifs.example/0", "testdata/gifv.mp4", 480., 270.);
            waffle.demo_favorites(&[], vec![gif]);
            waffle.open_gifs(window, cx);
            let categories = ["Agree", "Dance", "Thank you"].map(|name| crate::discord::GifCategory { name: name.into(), preview: "demo/banner.png".into() });
            waffle.gif_picker = Some(crate::overlays::GifPicker { categories: Some(Ok(categories.into())), ..Default::default() });
        }
        // Every mark the box draws as it's typed, in a line long enough to wrap.
        "live-preview" => typed(waffle, "# Raid night\n**Bold**, *italic*, ***both***, __underlined__, ~~struck~~, ||the boss dies|| and `code`, see [the plan](https://example.com/plan) or https://example.com/a_b_c\n> quoted from **Kiwi**\n**A whole line in bold that runs past the end of the box so it has to wrap, and then it carries on for a while longer to fill the second one**\n```rs\nlet a = *b;\n```\n-# small print, 2 * 3 * 4, snake_case_name, \\*not italic\\* and **left open", None, window, cx),
        // Inside an open code block and a quote, the lines Tab and Shift+Enter made.
        "code-indent" => {
            typed(waffle, "```rs\nfn main() {\nprintln!(\"hi\");", None, window, cx);
            later(200, |this, window, cx| {
                let at = this.composer.read(cx).value().find("println").unwrap_or(0);
                this.composer.update(cx, |state, cx| state.set_selected_range(at..at, cx));
                this.indent_composer(false, window, cx);
            }, window, cx);
        }
        // Naming a bot, then words one of its commands goes by.
        "bot-commands" => {
            let command = |id: &str, name: &str, what: &str| serde_json::json!({ "id": id, "application_id": "900002", "version": "1", "type": 1, "name": name, "description": what });
            let index = serde_json::json!({ "applications": [{ "id": "900002", "name": "Quizzy" }], "application_commands": [command("1", "quiz", "Start a quiz round for everyone here"), command("2", "quiz-scores", "Who's answered the most"), command("3", "hint", "A nudge for this question")] });
            waffle.command_picker.set_index("1", crate::app_commands::parse_index(&index));
            let bot = crate::discord::User { id: "900002".into(), name: "Quizzy".into(), username: "quizzy".into(), bot: true, ..Default::default() };
            waffle.push_local(Message { id: "bot-1".into(), channel_id: "general".into(), author: bot, content: "Ready when you are.".into(), timestamp: chrono::Utc::now().to_rfc3339(), ..Default::default() }, cx);
            later(0, |this, window, cx| {
                this.composer.update(cx, |state, cx| {
                    let content = gpui_kit::component::input::InputContent::new("@Quizzy quiz").with_token(0..7, crate::InlineToken::new("<@900002>", "@Quizzy"));
                    if let Ok(content) = content {
                        state.set_value(content, window, cx);
                    }
                    state.set_selected_range(12..12, cx);
                    state.focus(window, cx);
                });
                this.on_composer_change(window, cx);
            }, window, cx);
        }
        "gif-command" | "sticker-command" => {
            super::scenes_media::demo_stickers(waffle);
            waffle.command_picker.set_index("1", crate::builtin_commands::with_built_ins(Default::default(), true));
            let gifs = scene == "gif-command";
            typed(waffle, if gifs { "/gif query:waffle" } else { "/sticker query:a" }, None, window, cx);
            if gifs {
                let found = [(480., 270.), (320., 420.), (500., 280.), (300., 300.), (480., 200.), (900., 200.)].iter().enumerate().map(|(i, &(width, height))| crate::discord::Gif { url: format!("https://gifs.example/{i}"), preview: "demo/banner.png".into(), width, height }).collect();
                later(200, |this, _, cx| this.demo_finds(found, cx), window, cx);
            }
        }
        // A server with no stickers of its own, and a folded pack.
        "stickers-empty" => {
            super::scenes_media::demo_stickers(waffle);
            if let Some(guild) = waffle.guilds.iter_mut().find(|g| g.id == "1") {
                guild.stickers.clear();
            }
            waffle.prefs.extras.folded_stickers = vec!["recent".into()];
            waffle.open_stickers(window, cx);
        }
        "upload-too-many" => {
            waffle.tell_refused(Some(crate::attachments::Refused::TooMany), cx);
        }
        _ => {}
    }
}

fn later(ms: u64, then: impl FnOnce(&mut Waffle, &mut Window, &mut Context<Waffle>) + 'static, window: &mut Window, cx: &mut Context<Waffle>) {
    cx.spawn_in(window, async move |this, cx| {
        // The scene types once the window is up; this follows it.
        cx.background_executor().timer(std::time::Duration::from_millis(500 + ms)).await;
        this.update_in(cx, then).ok();
    })
    .detach(); // lint-allow(detached-task): one-shot fixture step; ends after one timer and update, or when the view is gone
}

fn typed(_: &mut Waffle, text: &str, selected: Option<std::ops::Range<usize>>, window: &mut Window, cx: &mut Context<Waffle>) {
    let text = text.to_owned();
    later(0, move |this, window, cx| {
        this.composer.update(cx, |state, cx| {
            state.set_value(text.clone(), window, cx);
            let at = selected.clone().unwrap_or(text.len()..text.len());
            state.set_selected_range(at, cx);
            state.focus(window, cx);
        });
    }, window, cx);
    later(150, |this, window, cx| {
        this.on_composer_change(window, cx);
        this.extras.format_bar = !this.composer.read(cx).selected_range().is_empty();
        this.redraw_main(cx);
    }, window, cx);
}
