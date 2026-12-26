// What a thread's member list says beyond a server's: who is in it but can't see it, and who a private one is open to.
use super::*;
use crate::discord::VIEW_CHANNEL;

// How far someone who can't see the thread fades.
const SHUT_OUT: f32 = 0.5;

impl Waffle {
    // Those in the open thread whom its channel is closed to, by id.
    pub(super) fn shut_out(&self, list: &[ListItem]) -> HashSet<String> {
        let Some((guild, parent)) = self.guild().zip(self.thread_listing_members().and_then(|t| self.thread_parent(t))) else { return HashSet::new() };
        list.iter()
            .filter_map(|item| if let ListItem::Member(m) = item { Some(m) } else { None })
            .filter(|m| guild.channel_permissions_with(&m.user.id, &m.roles, &parent) & VIEW_CHANNEL == 0)
            .map(|m| m.user.id.clone())
            .collect()
    }

    pub(super) fn private_thread_foot(&self, cx: &App) -> Option<AnyElement> {
        self.thread_listing_members().filter(|t| t.raw_type == crate::thread_state::PRIVATE_THREAD)?;
        let head = ui::row().gap_1p5().text_color(palette::strong(cx)).font_weight(FontWeight::MEDIUM).child(Icon::new(Glyph::HashtagLock).size(ui::ICON_MD)).child("Private");
        let words = div().text_size(ui::TEXT_SM).text_color(palette::muted(cx)).child("Only people you invite and moderators can see this thread.");
        Some(ui::col().px_4().py_3().gap_1().child(head).child(words).into_any_element())
    }
}

pub(super) fn faded(user_id: &str, row: AnyElement) -> AnyElement {
    div().id(SharedString::from(format!("shut-out-{user_id}"))).opacity(SHUT_OUT).tooltip(ui::Tooltip::text("Cannot view this thread")).child(row).into_any_element()
}
