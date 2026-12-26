// Copying an emoji to another server you may add to: its picture from the CDN, uploaded there under the same name.
use gpui_kit::{Context, Pixels, Point};

use super::{Expression, upload::refusal};
use crate::{
    Waffle,
    menu::{Entry, item},
    server_settings::{
        access::Page,
        api::{self, image_data},
        perms,
    },
};

// The size the CDN is asked for: what an emoji is stored at.
const SIDE: u32 = 128;

fn source(id: &str, animated: bool) -> (String, &'static str) {
    let (ext, mime) = if animated { ("gif", "image/gif") } else { ("png", "image/png") };
    (format!("https://cdn.discordapp.com/emojis/{id}.{ext}?size={SIDE}"), mime)
}

impl Waffle {
    pub(super) fn open_clone_menu(&mut self, from: &str, emoji: &Expression, at: Point<Pixels>, cx: &mut Context<Self>) {
        let entries: Vec<Entry> = self
            .guilds
            .iter()
            .filter(|g| g.id != from && self.with_access(&g.id, |me| me.has(perms::MANAGE_GUILD_EXPRESSIONS | perms::CREATE_GUILD_EXPRESSIONS)).unwrap_or(false))
            .map(|g| {
                let (guild_id, server, emoji) = (g.id.clone(), g.name.clone(), emoji.clone());
                item(g.name.clone(), move |this, _, cx| this.clone_emoji(guild_id.clone(), server.clone(), &emoji, cx)).entry()
            })
            .collect();
        if entries.is_empty() {
            return self.show_toast("You can't add emoji to any other server.", cx);
        }
        self.open_menu(at, entries, cx);
    }

    fn clone_emoji(&mut self, guild_id: String, server: String, emoji: &Expression, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let (name, (url, mime)) = (emoji.name.clone(), source(&emoji.id, emoji.animated));
        cx.spawn(async move |this, cx| {
            let fetch = crate::discord::runtime().spawn(async move { reqwest::get(url).await?.error_for_status()?.bytes().await });
            let said = match fetch.await {
                Ok(Ok(bytes)) => match api::create_emoji(&guild_id, &name, image_data(mime, &bytes)).send_coded(&client).await {
                    Ok(_) => Ok(format!("Added :{name}: to {server}.")),
                    Err(error) => Err(refusal(&error).0),
                },
                _ => Err("Couldn't get that emoji's picture.".to_owned()),
            };
            this.update(cx, |this, cx| {
                match said {
                    Ok(done) => this.show_toast(done, cx),
                    Err(why) => this.show_failure(why, cx),
                }
                if this.server_settings.as_ref().is_some_and(|v| v.guild_id == guild_id) {
                    this.reload_server_page(Page::Emoji, cx);
                }
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one download and one upload, holding only a weak handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moving_emoji_is_copied_as_a_gif() {
        assert_eq!(source("5", true), ("https://cdn.discordapp.com/emojis/5.gif?size=128".into(), "image/gif"));
        assert_eq!(source("5", false).1, "image/png");
    }
}
