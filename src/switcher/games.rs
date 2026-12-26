// The switcher's games: Discord searches them, so what's typed is sent once the typing rests and what it finds
// joins the lines that are already there.
use std::time::Duration;

use gpui_kit::{Context, Task};

use super::{Line, Purpose, Row, Target, find::{Narrow, narrow}};
use crate::Waffle;

const SEARCH_AFTER: Duration = Duration::from_millis(300);
// Beside every other kind of place, only the closest few.
const BESIDE: usize = 3;

#[derive(Default)]
pub(crate) struct Search {
    // What `found` answers.
    text: String,
    found: Vec<String>,
    // Dropped, and with it the request, when more is typed or the switcher closes.
    asking: Option<Task<()>>,
}

impl Search {
    // Games alone were asked for and Discord hasn't answered.
    pub(super) fn waiting(&self, typed: &str) -> bool {
        self.asking.is_some() && narrow(typed).0 == Narrow::Games
    }

    // The games to list for `text`. Alone, the last answer stays until the next one comes.
    fn shown(&self, kind: Narrow, text: &str) -> &[String] {
        match kind {
            _ if text.is_empty() => &[],
            Narrow::Games => &self.found,
            Narrow::All if self.text == text => &self.found[..self.found.len().min(BESIDE)],
            _ => &[],
        }
    }
}

impl Waffle {
    pub(super) fn switcher_games(&self, kind: Narrow, text: &str) -> Vec<Row> {
        let ids = self.switcher.as_ref().map(|s| s.games.shown(kind, text)).unwrap_or_default();
        ids.iter()
            .filter_map(|id| self.game(id))
            .map(|game| Row {
                target: Target::Game(game.id.clone()),
                label: game.name.clone().into(),
                icon: game.icon.clone(),
                detail: Some("Game Profile".into()),
                place: (!game.platforms.is_empty()).then(|| game.platforms.join(", ").into()),
                unread: false,
                mentions: 0,
            })
            .collect()
    }

    pub(super) fn search_switcher_games(&mut self, cx: &mut Context<Self>) {
        let typed = self.switcher_input.read(cx).value().trim().to_owned();
        let (kind, text) = narrow(&typed);
        let text = text.to_owned();
        let client = self.client.clone();
        let Some(switcher) = self.switcher.as_mut() else { return };
        switcher.games.asking = None;
        let wanted = matches!(kind, Narrow::All | Narrow::Games) && switcher.purpose == Purpose::Go;
        if !wanted || text.is_empty() || text == switcher.games.text {
            return;
        }
        let Some(client) = client else { return };
        switcher.games.asking = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_AFTER).await;
            let found = client.find_games(&text).await;
            this.update(cx, |this, cx| {
                let ids = match found {
                    Ok(games) => {
                        let ids = games.iter().map(|g| g.id.clone()).collect();
                        this.learn_games(games);
                        ids
                    }
                    Err(error) => {
                        // Games nobody asked for by name fail quietly; the rest of the list stands without them.
                        if kind == Narrow::Games {
                            this.show_toast(error, cx);
                        }
                        Vec::new()
                    }
                };
                this.show_switcher_games(text, ids, cx);
            })
            .ok();
        }));
    }

    pub(crate) fn show_switcher_games(&mut self, text: String, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some(switcher) = self.switcher.as_mut() else { return };
        let purpose = switcher.purpose;
        (switcher.games.text, switcher.games.found, switcher.games.asking) = (text, ids, None);
        let lines = self.switcher_lines(purpose, cx);
        if let Some(switcher) = self.switcher.as_mut() {
            // The games go in under what was listed, so the row in hand stays the row in hand.
            if !matches!(lines.get(switcher.picked), Some(Line::Row(_))) {
                switcher.picked = lines.iter().position(|l| matches!(l, Line::Row(_))).unwrap_or(0);
            }
            switcher.lines = lines;
        }
        self.redraw_overlays(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_show_beside_the_rest_only_for_the_words_they_answer() {
        let search = Search { text: "bala".into(), found: ["1", "2", "3", "4"].map(String::from).to_vec(), asking: None };
        assert_eq!(search.shown(Narrow::All, "bala").len(), BESIDE);
        assert!(search.shown(Narrow::All, "balat").is_empty());
        assert_eq!(search.shown(Narrow::Games, "balat").len(), 4, "alone, the last answer stays until the next");
        assert!(search.shown(Narrow::Games, "").is_empty());
        assert!(search.shown(Narrow::Users, "bala").is_empty());
    }
}
