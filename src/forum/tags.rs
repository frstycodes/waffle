// Edit Tags on a post's menu: the entry, each tick, and the save with its rollback.
use super::*;

impl Waffle {
    // Edit Tags on a post's menu, for its author and Manage Threads: each tick saves at once, and at
    // five the unticked ones are disabled.
    pub(crate) fn edit_tags_entry(&self, post: &Channel, manage: bool, owner: bool) -> Option<Entry> {
        if !(manage || owner) {
            return None;
        }
        let forum = self.forum_channel(post.parent_id.as_deref()?).filter(|f| f.kind == ChannelKind::Forum)?;
        let applied = post.thread.as_ref().map(|t| t.applied_tags.clone()).unwrap_or_default();
        let full = applied.len() >= MAX_TAGS;
        let rows: Vec<Entry> = forum
            .props
            .tags
            .iter()
            .filter(|t| manage || !t.moderated)
            .map(|tag| {
                let on = applied.contains(&tag.id);
                let (post_id, tag_id) = (post.id.clone(), tag.id.clone());
                let row = tag_item(tag, move |this, _, cx| this.toggle_post_tag(&post_id, &tag_id, cx)).checked(on);
                (if full && !on { row.disabled() } else { row }).entry()
            })
            .collect();
        (!rows.is_empty()).then(|| submenu("Edit Tags", rows).icon(Glyph::Tag).entry())
    }

    pub(super) fn toggle_post_tag(&mut self, post_id: &str, tag_id: &str, cx: &mut Context<Self>) {
        let Some(post) = self.forum_post(post_id).or_else(|| self.channel.clone().filter(|c| c.id == post_id)) else { return };
        let meta = post.thread.clone().unwrap_or_default();
        let mut tags = meta.applied_tags.clone();
        match tags.iter().position(|t| t == tag_id) {
            Some(at) => drop(tags.remove(at)),
            None if tags.len() < MAX_TAGS => tags.push(tag_id.to_owned()),
            None => return,
        }
        self.show_post_tags(post_id, &tags, false);
        cx.notify(); // lint-allow(global-notify): a post's tags draw in the forum list and the open post's header, in two columns
        let Some(forum_id) = post.parent_id.clone() else { return };
        let saves = &mut self.forums.entry(forum_id.clone()).or_default().tag_saves;
        if let Some(save) = saves.get_mut(post_id) {
            save.wanted = tags;
            return;
        }
        saves.insert(post_id.to_owned(), TagSave { kept: meta.applied_tags, wanted: tags, archived: meta.archived });
        self.send_post_tags(forum_id, post_id.to_owned(), cx);
    }

    fn show_post_tags(&mut self, post_id: &str, tags: &[String], archived: bool) {
        self.update_post(post_id, |p| {
            if let Some(meta) = p.thread.as_mut() {
                (meta.applied_tags, meta.archived) = (tags.to_vec(), archived);
            }
        });
    }

    // One request at a time per post, each with the ticks as they stand by then; a refusal goes back to the last
    // tags Discord took. Discord reopens an archived post before changing its tags (unarchiveThreadIfNecessary).
    fn send_post_tags(&mut self, forum_id: String, post_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        cx.spawn(async move |this, cx| {
            let path = format!("/channels/{post_id}");
            loop {
                let next = this.update(cx, |this, _| this.forums.get(&forum_id)?.tag_saves.get(&post_id).map(|s| (s.wanted.clone(), s.archived)));
                let Ok(Some((tags, archived))) = next else { return };
                let reopened = match archived {
                    true => client.call(Method::PATCH, path.clone(), Some(json!({ "archived": false }))).await.map(|_| ()),
                    false => Ok(()),
                };
                let result = match reopened {
                    Ok(()) => client.call(Method::PATCH, path.clone(), Some(json!({ "applied_tags": tags }))).await.map(|_| ()),
                    Err(error) => Err(error),
                };
                let more = this.update(cx, |this, cx| {
                    let Some(saves) = this.forums.get_mut(&forum_id).map(|f| &mut f.tag_saves) else { return false };
                    let Some(save) = saves.get_mut(&post_id) else { return false };
                    let Err(error) = result else {
                        (save.kept, save.archived) = (tags.clone(), false);
                        let more = save.wanted != tags;
                        if !more {
                            saves.remove(&post_id);
                        }
                        return more;
                    };
                    let (kept, archived) = (save.kept.clone(), save.archived);
                    saves.remove(&post_id);
                    this.show_post_tags(&post_id, &kept, archived);
                    this.show_toast(error, cx);
                    false
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach(); // lint-allow(detached-task): ends once the last ticked tags are saved or refused, and holds only a weak handle
    }
}

// A post's tags on their way to Discord: what it last took, what's ticked now, and whether it still has to be reopened.
#[derive(Default)]
pub(super) struct TagSave {
    kept: Vec<String>,
    wanted: Vec<String>,
    archived: bool,
}
