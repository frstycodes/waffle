// Prune Members: how long gone, which roles count too, and how many that would remove, counted again on every
// change. A count that lands after the choice moved on is dropped.
use gpui_kit::{AppContext as _, Context, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div};

use crate::{
    Waffle, admin_dialog,
    channel_settings::Load,
    palette,
    server_settings::{access::Page, api, view::plural},
    ui,
};

const DAYS: [u8; 2] = [7, 30];
// How far under its trigger the role list opens.
const DROP: f32 = 40.;

pub struct PruneMembers {
    waffle: WeakEntity<Waffle>,
    guild_id: String,
    server: String,
    // The server's roles by name, minus @everyone and the managed ones.
    all_roles: Vec<(String, String)>,
    days: u8,
    // lint-allow(unbounded-growth): roles ticked in one dialog, a server's few dozen at most
    roles: Vec<String>,
    count: Load<u64>,
    choosing: bool,
    busy: bool,
    error: Option<SharedString>,
}

impl PruneMembers {
    fn chose(&mut self, cx: &mut Context<Self>) {
        self.count = Load::Loading;
        let (guild_id, days, roles, view) = (self.guild_id.clone(), self.days, self.roles.clone(), cx.weak_entity());
        self.waffle.update(cx, |this, cx| this.count_prunable(guild_id, days, roles, view, cx)).ok();
        cx.notify();
    }

    fn prune(&mut self, cx: &mut Context<Self>) {
        (self.busy, self.error) = (true, None);
        let call = api::prune(&self.guild_id, self.days, &self.roles);
        let (view, guild_id) = (cx.weak_entity(), self.guild_id.clone());
        self.waffle
            .update(cx, |this, cx| {
                this.server_call(call, move |this, result, cx| match result {
                    Ok(_) => {
                        if view.upgrade().is_some() {
                            this.close_admin_dialog(cx);
                        }
                        this.show_toast("Pruning inactive members", cx);
                        if this.server_settings.as_ref().is_some_and(|v| v.guild_id == guild_id) {
                            this.reload_server_page(Page::Members, cx);
                        }
                    }
                    Err(error) => admin_dialog::refused(&view, error, |v, error| (v.busy, v.error) = (false, Some(error)), this, cx),
                }, cx);
            })
            .ok();
        cx.notify();
    }

    #[cfg(debug_assertions)]
    pub fn demo(&mut self, count: u64) {
        self.count = Load::Ready(count);
        self.roles = self.all_roles.iter().take(1).map(|(id, _)| id.clone()).collect();
    }
}

fn days_label(days: u8) -> String {
    format!("Last seen more than {days} days ago")
}

// The trigger's text: what is ticked, or that nothing is.
fn roles_label(all: &[(String, String)], picked: &[String]) -> String {
    let names: Vec<&str> = all.iter().filter(|(id, _)| picked.contains(id)).map(|(_, name)| name.as_str()).collect();
    if names.is_empty() { "No roles".into() } else { names.join(", ") }
}

impl Render for PruneMembers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::probe("PruneMembers");
        let days = DAYS.map(|days| {
            ui::DropdownMenuItem::new(("prune-days", usize::from(days)), cx).child(ui::RadioGroupItem::mark(self.days == days)).child(div().text_color(palette::text(cx)).child(days_label(days))).on_click(cx.listener(move |this, _, _, cx| {
                if this.days != days {
                    this.days = days;
                    this.chose(cx);
                }
            }))
        });
        let trigger = ui::Select::new("prune-roles", None, roles_label(&self.all_roles, &self.roles), self.choosing, cx).on_click(cx.listener(|this, _, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        }));
        let list = self.choosing.then(|| {
            let options: Vec<(String, String, bool)> = self.all_roles.iter().map(|(id, name)| (id.clone(), name.clone(), self.roles.contains(id))).collect();
            let (toggler, closer) = (cx.weak_entity(), cx.weak_entity());
            let toggle = move |id: String, _: &mut Window, cx: &mut gpui_kit::App| {
                toggler
                    .update(cx, |this, cx| {
                        match this.roles.iter().position(|r| *r == id) {
                            Some(i) => drop(this.roles.remove(i)),
                            None => this.roles.push(id),
                        }
                        this.chose(cx);
                    })
                    .ok();
            };
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                closer
                    .update(cx, |this, cx| {
                        this.choosing = false;
                        cx.notify();
                    })
                    .ok();
            };
            ui::Select::check_options("prune-roles-options", &options, DROP, toggle, dismiss, cx)
        });
        let who = match &self.count {
            Load::Loading => ui::Skeleton::new("prune-count").h_3().w_full().into_any_element(),
            Load::Failed(error) => ui::row()
                .gap_3()
                .child(div().flex_1().min_w_0().child(ui::FieldError::new(format!("Couldn't count: {error}"), cx)))
                .child(ui::Button::retry("prune-recount").on_click(cx.listener(|this, _, _, cx| this.chose(cx))))
                .into_any_element(),
            Load::Ready(n) => {
                let roles = if self.roles.is_empty() { "are not assigned to any roles" } else { "have no roles besides the ones ticked above" };
                div().line_height(ui::LINE_SM).text_color(palette::text(cx)).child(format!("Pruning will kick {} who have not been seen on Discord in {} days and {roles}. They can rejoin the server using a new invite.", plural(*n, "member", "members"), self.days)).into_any_element()
            }
        };
        let some = matches!(self.count, Load::Ready(n) if n > 0);
        ui::col()
            .gap_4()
            .child(admin_dialog::head("Prune Members", self.server.clone(), cx))
            .child(ui::Field::new("Last seen", cx).child(ui::col().children(days)))
            .child(ui::Field::new("Also include members with these roles", cx).child(div().relative().w_full().child(trigger).children(list)))
            .child(who)
            .children(self.error.clone().map(|e| ui::FieldError::new(e, cx)))
            .child(admin_dialog::actions(&self.waffle, "Prune", ui::ButtonVariant::Destructive, some, self.busy.then_some("Pruning"), |v: &mut Self, _, cx| v.prune(cx), cx))
    }
}

impl Waffle {
    fn count_prunable(&mut self, guild_id: String, days: u8, roles: Vec<String>, view: WeakEntity<PruneMembers>, cx: &mut Context<Self>) {
        self.server_call(api::prune_count(&guild_id, days, &roles), move |_, result, cx| {
            view.update(cx, |v, cx| {
                if v.days != days || v.roles != roles {
                    return;
                }
                v.count = match result {
                    Ok(body) => Load::Ready(body["pruned"].as_u64().unwrap_or(0)),
                    Err(error) => Load::Failed(error),
                };
                cx.notify(); // lint-allow(global-notify): notifies the dialog's own entity, not Waffle
            })
            .ok();
        }, cx);
    }

    pub(crate) fn open_prune(&mut self, guild_id: String, cx: &mut Context<Self>) -> Option<gpui_kit::Entity<PruneMembers>> {
        let guild = self.guilds.iter().find(|g| g.id == guild_id)?;
        let mut roles: Vec<_> = guild.roles.iter().filter(|r| r.id != guild_id && !r.managed).collect();
        roles.sort_by_key(|r| std::cmp::Reverse(r.position));
        let all_roles = roles.into_iter().map(|r| (r.id.clone(), r.name.clone())).collect();
        let (waffle, server) = (cx.weak_entity(), guild.name.clone());
        let days = DAYS[0];
        let view = cx.new(|_| PruneMembers { waffle, guild_id: guild_id.clone(), server, all_roles, days, roles: Vec::new(), count: Load::Loading, choosing: false, busy: false, error: None });
        self.count_prunable(guild_id, days, Vec::new(), view.downgrade(), cx);
        self.open_admin_dialog(view.clone(), ui::DIALOG_SM, cx);
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trigger_lists_what_is_ticked() {
        let all = [("1".to_owned(), "Mods".to_owned()), ("2".to_owned(), "Artists".to_owned())];
        assert_eq!(roles_label(&all, &[]), "No roles");
        assert_eq!(roles_label(&all, &["2".into(), "1".into()]), "Mods, Artists");
    }
}
