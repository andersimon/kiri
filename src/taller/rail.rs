//! The rail along the bottom of the window: the mascot, how many AIs are at work, and how many chats hibernate (their AI
//! closed for being idle, `conversacion/rest.rs`) with the memory that gave back. It has no ground of its own: the
//! chassis is seen. With nothing to say it says nothing. Nothing is looked at by a clock for it: it is drawn again as
//! the chats change, and the memory was measured once, as each AI was closed.

use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::hilo::Estado;
use crate::mascot::{MascotState, MascotStatus};
use crate::motor::{Held, Program};
use crate::piezas::peso_en;
use crate::tema::ConTintes as _;

/// One chat or terminal, as the rail counts it.
#[derive(Clone)]
struct One {
    state: Estado,
    /// It has an AI or a terminal open.
    open: bool,
    /// The shared program its open AI runs in.
    runs_in: Option<Program>,
    /// Whether it hibernates, and what that gave back, if Windows said.
    hibernated: Option<Option<Held>>,
}

/// What the rail says, out of how each chat and terminal is going.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    alert: bool,
    working: usize,
    hibernated: usize,
    /// The bytes the hibernated ones gave back of their own, of those Windows said it for.
    own: u64,
    /// And those that gave back a whole shared program.
    whole: Vec<(Program, u64)>,
    /// The shared programs that open chats run in.
    running: Vec<Program>,
    /// Those with an AI or a terminal open.
    open: usize,
}

impl Seen {
    /// One more.
    fn counts(mut self, one: One) -> Self {
        self.alert |= matches!(one.state, Estado::Espera | Estado::Fallo);
        self.working += usize::from(one.state == Estado::Trabaja);
        self.open += usize::from(one.open);
        self.running.extend(one.runs_in);
        self.hibernated += usize::from(one.hibernated.is_some());
        match one.hibernated.flatten() {
            Some(Held { bytes, program: Some(program) }) => self.whole.push((program, bytes)),
            Some(Held { bytes, program: None }) => self.own += bytes,
            None => {}
        }
        self
    }

    /// What has been given back, never more. A whole shared program counts once, however many of its chats saw it go,
    /// and not at all while another like it runs again.
    fn given_back(&self) -> u64 {
        let mut programs: Vec<(&Program, u64)> = vec![];
        for (program, bytes) in self.whole.iter().filter(|(program, _)| !self.running.contains(program)) {
            match programs.iter_mut().find(|(one, _)| *one == program) {
                Some((_, most)) => *most = (*most).max(*bytes),
                None => programs.push((program, *bytes)),
            }
        }
        self.own + programs.iter().map(|(_, bytes)| bytes).sum::<u64>()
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
        let bytes = self.given_back();
        let given_back = (bytes >= 1_000_000)
            .then(|| t!("rail.given_back", locale = locale, memory = peso_en(bytes, locale)).into_owned());
        [working, hibernated, given_back].into_iter().flatten().collect()
    }
}

impl Taller {
    pub(super) fn rail(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let seen = self.vivos.iter().fold(Seen::default(), |seen, (id, alive)| {
            let state = self.estado(*id, cx);
            seen.counts(match alive {
                Vivo::Charla(chat) => {
                    let chat = chat.read(cx);
                    One { state, open: chat.has_engine(), runs_in: chat.shared_program(), hibernated: chat.hibernated() }
                }
                Vivo::Terminal { ventana, .. } => {
                    One { state, open: !ventana.read(cx).acabado, runs_in: None, hibernated: None }
                }
            })
        });
        let mascot = MascotState::of(seen.alert, seen.working > 0, seen.hibernated, seen.open);
        // Said here and nowhere else: the start screen, painted after this, shows the same one.
        crate::mascot::tell(mascot, cx);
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
            .child(MascotStatus::new("rail-mascot", mascot, px(20.)))
            .children(words.into_iter().map(|words| div().flex_none().child(words)))
            .child(div().flex_1())
            .children(self.update_line(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Held, One, Seen};
    use crate::hilo::Estado;

    #[test]
    fn what_hibernating_chats_gave_back_goes_up_and_down_with_them() {
        let awake = One { state: Estado::Quieta, open: true, runs_in: None, hibernated: None };
        let rested = |bytes: Option<u64>| {
            let held = bytes.map(|bytes| Held { bytes, program: None });
            One { open: false, hibernated: Some(held), ..awake.clone() }
        };
        let count = |chats: &[One]| chats.iter().cloned().fold(Seen::default(), Seen::counts);
        let two = count(&[rested(Some(300_000_000)), rested(Some(112_000_000)), awake.clone()]);
        assert_eq!(two.words("en"), ["2 chats hibernated", "412 MB given back"]);
        // One wakes: its share goes.
        let one = count(&[rested(Some(300_000_000)), awake.clone(), awake.clone()]);
        assert_eq!(one.words("en"), ["1 chat hibernated", "300 MB given back"]);
        // Windows did not say: only the count. And nothing at all says nothing.
        assert_eq!(count(&[rested(None), awake.clone()]).words("en"), ["1 chat hibernated"]);
        assert!(count(&[awake.clone(), awake.clone()]).words("en").is_empty());
        let working = count(&[One { state: Estado::Trabaja, ..awake.clone() }, rested(None)]);
        assert_eq!(working.words("en"), ["1 agent working", "1 chat hibernated"]);
    }
}
