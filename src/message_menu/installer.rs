// Who let an app run the command it answered: the server that installed it, or the person who did.
use crate::{
    Waffle,
    discord::{Message, User},
    menu::{Item, item},
};

impl Waffle {
    // A server you're in names itself; a person opens their profile. Nothing for one Waffle can't name.
    pub(super) fn installer_item(&self, message: &Message) -> Option<Item> {
        let ran = message.interaction.as_ref()?;
        let hint = format!("Installed {}", message.author.name);
        if let Some(guild) = ran.server_install.as_ref().and_then(|id| self.guilds.iter().find(|g| &g.id == id)) {
            return Some(item(guild.name.clone(), |_, _, _| {}).disabled().hint(hint));
        }
        let user = self.installer(ran.user_install.as_deref()?, &ran.user)?;
        Some(
            item(user.name.clone(), move |this, window, cx| {
                let at = window.mouse_position();
                this.open_profile(user.clone(), at, cx)
            })
            .hint(hint),
        )
    }

    fn installer(&self, id: &str, ran_it: &User) -> Option<User> {
        let friends = self.relationships.iter().map(|r| &r.user);
        std::iter::once(ran_it).chain(self.me.iter()).chain(friends).find(|u| u.id == id).cloned()
    }
}
