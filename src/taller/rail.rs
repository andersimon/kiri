//! The rail along the bottom of the window: the mascot, how many AIs are at work, and how many chats hibernate (their AI
//! closed for being idle, `conversacion/rest.rs`) with the memory that gave back. It has no ground of its own: the
//! chassis is seen. With nothing to say it says nothing. Nothing is looked at by a clock for it: it is drawn again as
//! the chats change, and the memory was measured once, as each AI was closed.

use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::hilo::Estado;
use crate::mascot::{MascotState, MascotStatus};
use crate::piezas::peso_en;
use crate::tema::ConTintes as _;

/// What the rail says, out of how each chat and terminal is going.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    alert: bool,
    working: usize,
    hibernated: usize,
    /// The bytes the hibernated ones gave back, of those Windows said it for.
    given_back: u64,
    /// Those with an AI or a terminal open.
    open: usize,
}

impl Seen {
    /// One more: how it goes, whether it has something open, and if it hibernates what it gave back.
    fn counts(mut self, (state, open, hibernated): (Estado, bool, Option<Option<u64>>)) -> Self {
        self.alert |= matches!(state, Estado::Espera | Estado::Fallo);
        self.working += usize::from(state == Estado::Trabaja);
        self.open += usize::from(open);
        self.hibernated += usize::from(hibernated.is_some());
        self.given_back += hibernated.flatten().unwrap_or(0);
        self
    }

    fn words(&self, locale: &str) -> Vec<String> {
        let working = (self.working > 0).then(|| match self.working {
            1 => t!("rail.working_one", locale = locale).into_owned(),
            count => t!("rail.working", locale = locale, count = count).into_owned(),
        });
        let hibernated = (self.hibernated > 0).then(|| match self.hibernated {
            1 => t!("rail.hibernated_one", locale = locale).into_owned(),
            count => t!("rail.hibernated", locale = locale, count = count).into_owned(),
        });
        // Under a megabyte is not worth saying, and would read as nothing.
        let given_back = (self.hibernated > 0 && self.given_back >= 1_000_000)
            .then(|| t!("rail.given_back", locale = locale, memory = peso_en(self.given_back, locale)).into_owned());
        [working, hibernated, given_back].into_iter().flatten().collect()
    }
}

impl Taller {
    pub(super) fn rail(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let seen = self.vivos.iter().fold(Seen::default(), |seen, (id, alive)| {
            let (open, hibernated) = match alive {
                Vivo::Charla(chat) => (chat.read(cx).has_engine(), chat.read(cx).hibernated()),
                Vivo::Terminal { ventana, .. } => (!ventana.read(cx).acabado, None),
            };
            seen.counts((self.estado(*id, cx), open, hibernated))
        });
        let mascot = MascotState::of(seen.alert, seen.working > 0, seen.hibernated, seen.open);
        let words = seen.words(&crate::i18n::current());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(24.))
            .px_3()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_xs()
            .text_color(t.ink_muted())
            .child(MascotStatus::new("rail-mascot", mascot, px(16.)))
            .children(words.into_iter().map(|words| div().flex_none().child(words)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Seen;
    use crate::hilo::Estado;

    #[test]
    fn what_hibernating_chats_gave_back_goes_up_and_down_with_them() {
        let awake = (Estado::Quieta, true, None);
        let rested = |held| (Estado::Quieta, false, Some(held));
        let count = |chats: &[_]| chats.iter().copied().fold(Seen::default(), Seen::counts);
        let two = count(&[rested(Some(300_000_000)), rested(Some(112_000_000)), awake]);
        assert_eq!(two.words("en"), ["2 chats hibernated", "412 MB given back"]);
        // One wakes: its share goes.
        let one = count(&[rested(Some(300_000_000)), awake, awake]);
        assert_eq!(one.words("en"), ["1 chat hibernated", "300 MB given back"]);
        // Windows did not say: only the count. And nothing at all says nothing.
        assert_eq!(count(&[rested(None), awake]).words("en"), ["1 chat hibernated"]);
        assert!(count(&[awake, awake]).words("en").is_empty());
        let working = count(&[(Estado::Trabaja, true, None), rested(None)]);
        assert_eq!(working.words("en"), ["1 agent working", "1 chat hibernated"]);
    }
}
