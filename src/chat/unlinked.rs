// People writing from a game who haven't linked their Discord account: Discord posts the same stand-in line for each
// message of theirs, so a run of them folds into one.
use super::*;
use crate::hidden::run_at;

// Discord's app that posts the stand-ins.
const SOCIAL_LAYER_APP: &str = "1384671873593512078";
const LEAD: &str = "Sent a message to ";
const TAIL: &str = " but has not yet linked their Discord account.";

fn stands_in(message: &Message) -> bool {
    message.kind == 0
        && message.application_id.as_deref() == Some(SOCIAL_LAYER_APP)
        && message.media.is_empty()
        && message.files.is_empty()
        && message.embeds.is_empty()
        && message.content.strip_prefix(LEAD).and_then(|rest| rest.strip_suffix(TAIL)).is_some_and(|to| !to.is_empty())
}

/// The runs of stand-ins among `messages`, leaving out what `folded` already folds.
pub(crate) fn unlinked_runs(messages: &[Message], folded: &[Run]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for ix in (0..messages.len()).filter(|&ix| stands_in(&messages[ix]) && run_at(folded, ix).is_none()) {
        match runs.last_mut().filter(|run| run.start + run.len == ix) {
            Some(run) => run.len += 1,
            None => runs.push(Run { start: ix, len: 1, kind: Fold::Unlinked, shown: false }),
        }
    }
    runs
}

pub(super) fn unlinked_label(fold: &[Message], ctx: &RowContext) -> String {
    let mut people: Vec<&User> = Vec::new();
    for message in fold {
        if !people.iter().any(|u| u.id == message.author.id) {
            people.push(&message.author);
        }
    }
    let names: Vec<String> = people.iter().take(2).map(|u| ctx.name_of(u)).collect();
    label(&names, people.len(), fold.len())
}

fn label(names: &[String], people: usize, messages: usize) -> String {
    match names {
        [one] => format!("{one} sent {} in game but hasn't linked their Discord account yet.", if messages == 1 { "a message" } else { "messages" }),
        [a, b] if people == 2 => format!("{a}, {b} sent messages in game but haven't linked their Discord accounts yet."),
        [a, b] => format!("{a}, {b} +{} sent messages in game but haven't linked their Discord accounts yet.", people - 2),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand_in(author: &str) -> Message {
        Message { author: User { id: author.into(), ..Default::default() }, application_id: Some(SOCIAL_LAYER_APP.into()), content: format!("{LEAD}#harbour{TAIL}"), ..Default::default() }
    }

    #[test]
    fn a_run_of_stand_ins_folds_into_one() {
        let feed = vec![Message::default(), stand_in("1"), stand_in("2"), Message::default(), stand_in("1")];
        let found = unlinked_runs(&feed, &[]);
        assert_eq!(found.iter().map(|r| (r.start, r.len)).collect::<Vec<_>>(), [(1, 2), (4, 1)]);
        let folded = [Run { start: 1, len: 1, kind: Fold::Skimmed, shown: false }];
        assert_eq!(unlinked_runs(&feed, &folded).iter().map(|r| (r.start, r.len)).collect::<Vec<_>>(), [(2, 1), (4, 1)]);
    }

    #[test]
    fn the_same_words_from_a_person_stay() {
        assert!(!stands_in(&Message { application_id: None, ..stand_in("1") }));
        assert!(!stands_in(&Message { content: "hello".into(), ..stand_in("1") }));
    }

    #[test]
    fn the_line_names_two_and_counts_the_rest() {
        let names = ["Wren".to_owned(), "Moss".to_owned()];
        assert_eq!(label(&names[..1], 1, 1), "Wren sent a message in game but hasn't linked their Discord account yet.");
        assert_eq!(label(&names, 2, 3), "Wren, Moss sent messages in game but haven't linked their Discord accounts yet.");
        assert_eq!(label(&names, 5, 9), "Wren, Moss +3 sent messages in game but haven't linked their Discord accounts yet.");
    }
}
