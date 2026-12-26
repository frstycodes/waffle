// Voice & Video › Entrance Sounds: the soundboard sound that plays when you join a voice channel. It is saved
// on the account (settings proto, `guilds["0"].join_sound`), so Discord's own clients play it too.
use gpui_kit::{Context, ParentElement, SharedString, StatefulInteractiveElement, Styled};

use super::{Section, Select};
use crate::{Waffle, discord::{AccountSettings, SoundboardSound}, ui};

const DETAIL: &str = "Choose a Soundboard sound to automatically play whenever you join a voice channel.";
const NITRO_ONLY: &str = "Use custom sounds and personalized entrance sounds across voice channels. Only with Nitro.";
const PICKER_HEIGHT: f32 = 40.;

impl AccountSettings {
    /// What plays as you join a call: the server's own sound, else the one for all of them.
    pub(crate) fn entrance_sound(&self, guild_id: Option<&str>) -> Option<&(String, String)> {
        guild_id.and_then(|id| self.guild_join_sounds.get(id)).or(self.join_sound.as_ref())
    }
}

impl Waffle {
    pub(super) fn entrance_group(&mut self, cx: &mut Context<Self>) -> Section {
        let choices = self.soundboard.entrance_choices();
        let chosen = self.account_settings.join_sound.clone();
        let nitro = self.has_nitro_soundboard();
        let can_turn_on = nitro && !choices.is_empty();
        let detail = if nitro { DETAIL } else { NITRO_ONLY };
        let switch = ui::Switch::new("entrance-switch").checked(chosen.is_some());
        let first = choices.first().map(|s| (s.id.clone(), s.guild_id.clone()));
        let toggle = ui::Item::setting("entrance-sound", false, cx).child(ui::settings_text("Play an entrance sound", Some(detail), cx));
        let toggle = match can_turn_on {
            true => ui::settings_choice(toggle, cx).child(switch).on_click(cx.listener(move |this, _, _, cx| {
                let next = match this.account_settings.join_sound {
                    Some(_) => None,
                    None => first.clone(),
                };
                this.set_entrance_sound("0", next, cx);
            })),
            false => toggle.child(switch.opacity(0.45)),
        };
        let mut card = ui::Card::new(cx).child(toggle);
        if let Some((sound_id, _)) = chosen {
            card = card.child(self.entrance_picker(&choices, &sound_id, cx));
        }
        Section::keyed("Entrance Sounds", ui::settings_group("Entrance Sounds", cx).child(card))
    }

    // The sound picked, in a dropdown of everything usable, with Preview beside it.
    fn entrance_picker(&mut self, choices: &[SoundboardSound], sound_id: &str, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let options: Vec<(String, String)> = choices.iter().map(|s| (s.id.clone(), self.entrance_label(s))).collect();
        let current = choices.iter().find(|s| s.id == sound_id);
        let label = current.map_or_else(|| "Sound removed".to_owned(), |s| self.entrance_label(s));
        let field = self.select_field(Select::EntranceSound, None, &options, sound_id, SharedString::from(label), PICKER_HEIGHT, cx);
        let preview = current.cloned().map(|sound| {
            ui::Button::new("entrance-preview").variant(ui::ButtonVariant::Secondary).size(ui::ButtonSize::Sm).child("Preview").on_click(cx.listener(move |this, _, _, cx| this.preview_sound(&sound, cx)))
        });
        ui::Item::setting("entrance-picker", true, cx).gap_2().child(ui::row().flex_1().min_w_0().child(field)).children(preview)
    }

    // A server's sound says whose it is, since two servers can name theirs alike.
    fn entrance_label(&self, sound: &SoundboardSound) -> String {
        match self.guilds.iter().find(|g| g.id == sound.guild_id) {
            Some(guild) => format!("{} ({})", sound.name, guild.name),
            None => sound.name.clone(),
        }
    }

    // For one server, or for every one without its own ("0").
    pub(crate) fn set_entrance_sound(&mut self, guild_id: &str, sound: Option<(String, String)>, cx: &mut Context<Self>) {
        let before = self.account_settings.clone();
        let written = super::proto::join_sound(guild_id, sound.as_ref().map(|(s, g)| (s.as_str(), g.as_str())));
        let sounds = &mut self.account_settings.guild_join_sounds;
        match sound {
            sound if guild_id == "0" => self.account_settings.join_sound = sound,
            Some(sound) => _ = sounds.insert(guild_id.to_owned(), sound),
            None => _ = sounds.remove(guild_id),
        }
        self.save_settings_proto(before, written, cx);
    }
}
