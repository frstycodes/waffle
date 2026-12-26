// What a channel's settings load from Discord: its invites, webhooks and, for voice, the regions to pick from.
use super::*;

impl Waffle {
    pub(super) fn load_channel_lists(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else { return };
        let Some(session) = self.channel_settings.as_ref().map(|v| v.session) else { return };
        let (id, voice) = (channel.id.clone(), channel.kind == ChannelKind::Voice);
        cx.spawn(async move |this, cx| {
            let invites = client.call(Method::GET, format!("/channels/{id}/invites"), None).await;
            let webhooks = client.call(Method::GET, format!("/channels/{id}/webhooks"), None).await;
            let regions = if voice { client.call(Method::GET, "/voice/regions".into(), None).await.ok() } else { None };
            this.update(cx, |this, cx| {
                let Some(guild_id) = this.channel_settings.as_ref().filter(|v| v.session == session).map(|v| v.guild_id.clone()) else { return };
                this.store_channel_follows(guild_id, &id, &webhooks);
                let Some(view) = &mut this.channel_settings else { return };
                view.invites = load_list(invites, parse_invite);
                view.webhooks = load_list(webhooks, parse_webhook);
                view.regions = regions
                    .and_then(|r| r.as_array().cloned())
                    .into_iter()
                    .flatten()
                    .filter(|r| !r["deprecated"].as_bool().unwrap_or(false))
                    .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r["name"].as_str()?.to_owned())))
                    .collect();
                cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
            })
            .ok();
        })
        .detach(); // lint-allow(detached-task): one request that ends when the lists land, holding only a WeakEntity
    }

    // The lists again, in place, when an event says one changed.
    pub(crate) fn refresh_channel_lists(&mut self, guild_id: &str, channel_id: Option<&str>, cx: &mut Context<Self>) {
        let here = self.channel_settings.as_ref().is_some_and(|v| v.guild_id == guild_id && channel_id.is_none_or(|id| v.is_for(id)));
        if let Some(channel) = self.settings_channel().filter(|_| here).cloned() {
            self.load_channel_lists(&channel, cx);
        }
    }
}

impl Waffle {
    fn reload_channel_lists(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.settings_channel().cloned() else { return };
        if let Some(view) = &mut self.channel_settings {
            (view.invites, view.webhooks) = (Load::Loading, Load::Loading);
        }
        self.load_channel_lists(&channel, cx);
        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
    }

    pub(super) fn invites_page(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.channel_settings.as_ref() else { return Vec::new() };
        let invites = match &view.invites {
            Load::Loading => return vec![crate::server_settings::view::loading_rows()],
            Load::Failed(error) => return vec![retry_lists("Couldn't load invites", error, cx)],
            Load::Ready(list) => list.clone(),
        };
        let (guild_id, channel_id) = (view.guild_id.clone(), view.channel_id.clone());
        let create = ui::Button::new("cs-invite-new").size(ui::ButtonSize::Sm).child("Create Invite Link").on_click(cx.listener(move |this, _, window, cx| this.open_invite_dialog(guild_id.clone(), channel_id.clone(), window, cx)));
        let head = ui::row().justify_end().child(create).into_any_element();
        if invites.is_empty() {
            return vec![head, ui::Empty::new("cs-invites-none", crate::mascot::Mood::Idle, "No active invite links", "Create an invite link anyone can use to join, or invite friends directly.", cx).into_any_element()];
        }
        let rows: Vec<_> = invites.into_iter().enumerate().map(|(i, invite)| {
            let uses = if invite.max_uses == 0 { invite.uses.to_string() } else { format!("{} of {}", invite.uses, invite.max_uses) };
            let (code, link) = (invite.code.clone(), format!("https://discord.gg/{}", invite.code));
            let face: AnyElement = match invite.avatar.clone() {
                Some(url) => ui::Avatar::new(url, ui::AVATAR_LG).flex_none().into_any_element(),
                None => ui::AvatarFallback::new(&invite.inviter, ui::AVATAR_LG).flex_none().into_any_element(),
            };
            let copy = ui::Button::new(SharedString::from(format!("cs-invite-copy-{code}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Copy).tooltip_text("Copy link").on_click(cx.listener(move |this, _, _, cx| this.copy_text(link.clone(), cx)));
            ui::Item::setting(SharedString::from(format!("cs-invite-{code}")), i > 0, cx)
                .flex_nowrap()
                .child(face)
                .child(ui::settings_text(invite.inviter.clone(), Some(crate::streamer_mode::invite_code(&code).to_owned()), cx))
                .child(div().w_20().flex_none().text_color(palette::text(cx)).child(uses))
                .child(div().w(px(EXPIRES_WIDTH)).flex_none().text_color(palette::muted(cx)).child(expiry_clock(&code, invite.expires_at.as_deref(), window, cx)))
                .child(copy)
                .child(ui::Button::new(SharedString::from(format!("cs-revoke-{code}"))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::X).tooltip_text("Revoke").on_click(cx.listener(move |this, _, _, cx| {
                    let code = code.clone();
                    this.rest(Method::DELETE, format!("/invites/{code}"), None, move |this, cx| {
                        if let Some(Load::Ready(list)) = this.channel_settings.as_mut().map(|v| &mut v.invites) {
                            list.retain(|i| i.code != code);
                        }
                        cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                    }, cx);
                })))
        }).collect();
        vec![head, ui::Card::new(cx).children(rows).into_any_element()]
    }

    pub(super) fn webhooks_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(view) = self.channel_settings.as_ref() else { return Vec::new() };
        let hooks = match &view.webhooks {
            Load::Loading => return vec![crate::server_settings::view::loading_rows()],
            Load::Failed(error) => return vec![retry_lists("Couldn't load webhooks", error, cx)],
            Load::Ready(list) => list.clone(),
        };
        let session = view.session;
        let guild_id = view.guild_id.clone();
        let create = {
            let channel_id = view.channel_id.clone();
            ui::Button::new("cs-hook-new").size(ui::ButtonSize::Sm).child("New Webhook").on_click(cx.listener(move |this, _, _, cx| {
                this.server_call(crate::server_settings::api::create_webhook(&channel_id, "Captain Hook"), move |this, result, cx| match result {
                    // The list only when it is still this channel's; the webhook itself is made either way.
                    Ok(body) => {
                        if let (Some(Load::Ready(list)), Some(hook)) = (this.channel_settings.as_mut().filter(|v| v.session == session).map(|v| &mut v.webhooks), parse_webhook(&body))
                            && !list.iter().any(|h| h.id == hook.id)
                        {
                            list.push(hook);
                        }
                    }
                    Err(error) => this.show_failure(error, cx),
                }, cx);
            }))
        };
        // The full editor (name, picture, channel) is the server's Integrations page.
        let manages = self.guilds.iter().find(|g| g.id == guild_id).zip(self.me.as_ref()).is_some_and(|(g, me)| g.permissions(&me.id) & perm::MANAGE_WEBHOOKS != 0);
        let edit = manages.then(|| {
            ui::Button::new("cs-hooks-edit").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Edit in Server Settings").on_click(cx.listener(move |this, _, window, cx| {
                this.close_channel_settings(false, cx);
                if this.channel_settings.is_none() {
                    this.open_server_settings(guild_id.clone(), window, cx);
                    this.open_server_page(crate::server_settings::access::Page::Integrations, cx);
                }
            }))
        });
        let head = ui::row().justify_end().gap_2().children(edit).child(create).into_any_element();
        // Only a text or announcement channel can follow another.
        let followed = self.settings_channel().filter(|c| matches!(c.raw_type, 0 | 5)).map(|c| self.followed_channels_group(&view.guild_id, Some(&c.id), cx));
        if hooks.is_empty() {
            let none = ui::Empty::new("cs-hooks-none", crate::mascot::Mood::Idle, "You have no webhooks!", "Webhooks are a simple way to post messages from other apps and websites into Discord.", cx).into_any_element();
            return [head, none].into_iter().chain(followed).collect();
        }
        let rows = hooks.into_iter().enumerate().map(|(i, hook)| {
            let (id, url, name) = (hook.id.clone(), hook.url.clone(), hook.name.clone());
            let copy = url.map(|url| ui::Button::new(SharedString::from(format!("cs-hook-copy-{}", hook.id))).variant(ui::ButtonVariant::Secondary).child("Copy URL").on_click(cx.listener(move |this, _, _, cx| this.copy_text(url.clone(), cx))));
            ui::Item::setting(SharedString::from(format!("cs-hook-{}", hook.id)), i > 0, cx)
                .child(ui::ItemMedia::icon(Glyph::AppWindow, palette::selected(cx), palette::strong(cx)).flex_none())
                .child(ui::settings_text(hook.name.clone(), hook.by.as_ref().map(|by| format!("Made by {by}")), cx))
                .children(copy)
                .child(ui::Button::new(SharedString::from(format!("cs-hook-del-{}", hook.id))).variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::IconSm).icon(Glyph::Trash).tooltip_text(format!("Delete {}", hook.name)).on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.confirm_delete(format!("Delete {name}"), format!("Are you sure you want to delete the {name} webhook? This action cannot be undone."), "Delete", move |this, _, cx| {
                        let id = id.clone();
                        this.rest(Method::DELETE, format!("/webhooks/{id}"), None, move |this, cx| {
                            if let Some(Load::Ready(list)) = this.channel_settings.as_mut().map(|v| &mut v.webhooks) {
                                list.retain(|h| h.id != id);
                            }
                            cx.notify(); // lint-allow(global-notify): the dialog is built by render_root, not by a column
                        }, cx);
                    }, cx);
                })))
        });
        let hooks = ui::settings_group("Webhooks", cx).child(ui::Card::new(cx).children(rows)).into_any_element();
        [head, hooks].into_iter().chain(followed).collect()
    }
}

// A list that didn't load, with Discord's reason and a way to ask again.
pub(super) fn retry_lists(title: &'static str, error: &str, cx: &mut Context<Waffle>) -> AnyElement {
    let retry = ui::Button::retry("cs-lists-retry").on_click(cx.listener(|this, _, _, cx| this.reload_channel_lists(cx)));
    ui::Alert::with_actions(Notice::Danger, Glyph::WarningCircle, title, error.to_owned(), ui::row().justify_end().child(retry), cx).into_any_element()
}

fn load_list<T>(result: Result<Value, String>, parse: fn(&Value) -> Option<T>) -> Load<Vec<T>> {
    match result {
        Ok(v) => Load::Ready(v.as_array().into_iter().flatten().filter_map(parse).collect()),
        Err(e) => Load::Failed(e),
    }
}
