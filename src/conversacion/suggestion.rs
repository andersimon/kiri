//! The next message, as Claude suggests it once a turn is over: it waits in grey in the empty box, and Tab puts it there.
//! It is never sent by itself nor saved. Here are only its rules, without the window.

use crate::claves::Cobro;

/// With more letters than this it is not a suggestion any more.
const LONGEST: usize = 300;

/// Whether Claude is asked for one when a chat's program starts: what the person chose, or else only when the chat goes
/// with their plan. Nobody pays by accident.
pub fn wanted(choice: Option<bool>, paid: Cobro) -> bool {
    choice.unwrap_or(paid == Cobro::Cuenta)
}

/// One line, without control characters and not too long. `None` if nothing is left.
fn clean(text: &str) -> Option<String> {
    let words = text.split(|letter: char| letter.is_whitespace() || letter.is_control()).filter(|word| !word.is_empty());
    let line: String = words.collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect();
    let line = line.trim_end().to_string();
    (!line.is_empty()).then_some(line)
}

#[derive(Default)]
pub struct Suggestion(Option<String>);

impl Suggestion {
    /// A new one takes the place of the one before. One that comes with a turn already going is late.
    pub fn arrives(&mut self, text: &str, working: bool) {
        if !working {
            self.0 = clean(text);
        }
    }

    /// Only with nothing written: typing hides it and emptying the box shows it again.
    pub fn shown(&self, written: &str) -> Option<&str> {
        self.0.as_deref().filter(|_| written.is_empty())
    }

    /// Gone for good.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{LONGEST, Suggestion, wanted};
    use crate::claves::Cobro;

    #[test]
    fn it_waits_in_the_empty_box_until_something_happens() {
        let mut suggestion = Suggestion::default();
        assert_eq!(suggestion.shown(""), None);
        suggestion.arrives("give me\n more\toptions\u{7} ", false);
        assert_eq!(suggestion.shown(""), Some("give me more options"));
        // Typed over, and back once the box is empty again.
        assert_eq!((suggestion.shown("h"), suggestion.shown(" ")), (None, None));
        assert_eq!(suggestion.shown(""), Some("give me more options"));
        // With a turn going it is too late for it, and a new one takes its place.
        suggestion.arrives("late", true);
        assert_eq!(suggestion.shown(""), Some("give me more options"));
        suggestion.arrives("another", false);
        assert_eq!(suggestion.shown(""), Some("another"));
        // Sent, dismissed or gone back: it does not come back.
        suggestion.forget();
        assert_eq!(suggestion.shown(""), None);
        suggestion.arrives(" \n ", false);
        assert_eq!(suggestion.shown(""), None);
        suggestion.arrives(&"a".repeat(1_000), false);
        assert_eq!(suggestion.shown("").map(|line| line.len()), Some(LONGEST));
    }

    #[test]
    fn nobody_pays_for_it_without_choosing() {
        assert!(wanted(None, Cobro::Cuenta));
        for paid in [Cobro::PorUso, Cobro::PuedeCobrar, Cobro::NoSeSabe, Cobro::Gratis, Cobro::EnCasa, Cobro::TokenPass] {
            assert!(!wanted(None, paid), "{paid:?}");
            assert!(wanted(Some(true), paid) && !wanted(Some(false), paid));
        }
        assert!(!wanted(Some(false), Cobro::Cuenta));
    }
}
