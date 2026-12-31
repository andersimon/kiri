//! A chat that fills up in the middle of a long turn. Nothing is cut: kiri asks its AI to stop at a good place, the
//! context is refreshed as at the end of any turn, and it is told to carry on. Here, what has been asked and where that
//! stands. `conversacion/refresh.rs` does it, and `when` says when.

use std::time::Duration;

use super::when::GROWTH;

/// A turn has to have lasted this long: a short one ends by itself, and is refreshed then.
pub const LONG: Duration = Duration::from_secs(if cfg!(feature = "manejo") { 4 } else { 120 });
/// How many times it carries on by itself before the person has written again. With `/away` on there is no such count.
const ROUNDS: u8 = 3;

/// What the AI is asked. It goes marked as kiri's, not as something the person has written.
pub fn request(fill: u8) -> String {
    format!(
        "This comes from kiri, the program the person is using, not from the person. This chat is {fill}% full: from here \
         on each step costs more and is answered worse. Reach a good place to stop: finish what you are in the middle of, \
         leave the files in a state that works, and start nothing new. If very little is left of all you were asked for, \
         finish it. Then end your turn by saying, in a few lines, what is done, what is left, and what you found out that \
         is not in the files. Do not ask whether to carry on: kiri gives you a fresh context with a note of this chat and \
         tells you to. If the person writes first, answer them and then go on with what was left."
    )
}

/// Said in front of a message that was waiting when the plan's limit cut the work, and that goes first.
pub const CUT_BY_THE_LIMIT: &str = "The limit of the person's plan cut what you were doing, and it has reset now. Do what this \
    message says first, and then carry on with what was left, unless the message says otherwise.";

#[derive(Debug, Default, PartialEq)]
enum Stands {
    #[default]
    Nothing,
    /// It has gone, with this number, and it has not been read yet.
    Asked(String),
    /// It has read it: when its turn ends, it is because of that.
    Read,
    /// Its turn has ended. It waits to be told to carry on.
    Stopped,
}

#[derive(Default)]
pub struct Midway {
    stands: Stands,
    /// How full the session that is open was the last time it was asked.
    asked_at: Option<u8>,
    rounds: u8,
}

impl Midway {
    pub fn may_ask(&self, fill: u8, away: bool) -> bool {
        let grown = self.asked_at.is_none_or(|at| fill >= at.saturating_add(GROWTH));
        self.stands == Stands::Nothing && (away || self.rounds < ROUNDS) && grown
    }

    pub fn asked(&mut self, id: String, fill: u8) {
        (self.stands, self.asked_at) = (Stands::Asked(id), Some(fill));
    }

    pub fn read(&mut self, id: &str) {
        if matches!(&self.stands, Stands::Asked(asked) if asked == id) {
            self.stands = Stands::Read;
        }
    }

    /// A turn has ended, well or not. If what was asked had not been read, it ended on its own: the number to take back.
    pub fn turn_ends(&mut self, well: bool) -> Option<String> {
        match std::mem::take(&mut self.stands) {
            Stands::Asked(id) => return Some(id),
            Stands::Read | Stands::Stopped if well => self.stands = Stands::Stopped,
            _ => {}
        }
        None
    }

    /// The person stops it, or takes over: it is not carried on. If what was asked had not been read, the number to take
    /// back.
    pub fn cancel(&mut self) -> Option<String> {
        match std::mem::take(&mut self.stands) {
            Stands::Asked(id) => Some(id),
            _ => None,
        }
    }

    /// Whether its turn, when it ends, does so because it was asked to.
    pub fn is_stopping(&self) -> bool {
        self.stands == Stands::Read
    }

    /// It has stopped because it was asked to, and nobody has told it anything since.
    pub fn stopped(&self) -> bool {
        self.stands == Stands::Stopped
    }

    /// Another message goes to it: that one says what is next.
    pub fn told_something_else(&mut self) {
        if self.stopped() {
            self.stands = Stands::Nothing;
        }
    }

    pub fn person_writes(&mut self) {
        self.told_something_else();
        self.rounds = 0;
    }

    /// Whether it has to be told to carry on. It is told once.
    pub fn carries_on(&mut self) -> bool {
        let stopped = self.stopped();
        if stopped {
            (self.stands, self.rounds) = (Stands::Nothing, self.rounds.saturating_add(1));
        }
        stopped
    }

    /// A fresh session has taken the place of the one that was asked.
    pub fn fresh(&mut self) {
        self.asked_at = None;
    }

    /// The session has gone, and with it what it had been asked.
    pub fn session_gone(&mut self) {
        (self.stands, self.asked_at) = (Stands::Nothing, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped() -> Midway {
        let mut midway = Midway::default();
        midway.asked("a".into(), 52);
        midway.read("a");
        assert_eq!(midway.turn_ends(true), None);
        midway
    }

    #[test]
    fn it_is_told_to_carry_on_once_if_it_stopped_because_it_was_asked() {
        let mut midway = stopped();
        assert!(midway.stopped() && midway.carries_on());
        assert!(!midway.stopped() && !midway.carries_on());
    }

    #[test]
    fn a_turn_that_ended_on_its_own_is_not_carried_on() {
        let mut midway = Midway::default();
        assert!(midway.turn_ends(true).is_none() && !midway.carries_on());
        midway.asked("a".into(), 52);
        // Something else has been read, not what was asked.
        midway.read("b");
        assert_eq!(midway.turn_ends(true).as_deref(), Some("a"));
        assert!(!midway.carries_on());
        // It reads it late: that no longer counts.
        midway.read("a");
        assert!(midway.turn_ends(true).is_none() && !midway.carries_on());
    }

    #[test]
    fn stopped_by_the_person_or_with_an_error_it_stays_there() {
        let mut midway = Midway::default();
        midway.asked("a".into(), 52);
        midway.read("a");
        midway.turn_ends(false);
        assert!(!midway.carries_on());
        let mut gone = stopped();
        gone.session_gone();
        assert!(!gone.carries_on());
    }

    #[test]
    fn a_stop_wins_wherever_it_stands() {
        let mut midway = Midway::default();
        assert_eq!(midway.cancel(), None);
        midway.asked("a".into(), 52);
        assert_eq!(midway.cancel().as_deref(), Some("a"), "it has to be taken back");
        midway.read("a");
        midway.turn_ends(true);
        assert!(!midway.carries_on());
        midway.asked("b".into(), 70);
        midway.read("b");
        assert!(midway.is_stopping() && midway.cancel().is_none());
        // The engine may say that the turn it stopped ended well.
        midway.turn_ends(true);
        assert!(!midway.carries_on());
        let mut stopped = stopped();
        stopped.cancel();
        assert!(!stopped.carries_on());
    }

    #[test]
    fn what_the_person_writes_goes_first() {
        let mut midway = stopped();
        midway.person_writes();
        assert!(!midway.carries_on());
        // Before it has stopped, what they write is part of the turn, and what was left still has to be carried on.
        midway.asked("b".into(), 70);
        midway.read("b");
        midway.person_writes();
        midway.turn_ends(true);
        assert!(midway.carries_on());
    }

    #[test]
    fn it_is_not_asked_again_until_it_has_grown_nor_for_ever() {
        let mut midway = Midway::default();
        assert!(midway.may_ask(50, false));
        midway.asked("a".into(), 50);
        assert!(!midway.may_ask(90, false), "it has not answered to the first");
        // It paid no heed and the turn went on to its end.
        midway.turn_ends(true);
        assert!(!midway.may_ask(64, false) && midway.may_ask(65, false));
        midway.fresh();
        for round in 0..ROUNDS {
            assert!(midway.may_ask(50, false), "{round}");
            midway.asked("b".into(), 50);
            midway.read("b");
            midway.turn_ends(true);
            assert!(midway.carries_on());
            midway.fresh();
        }
        assert!(!midway.may_ask(99, false));
        // With `/away` on it goes on being asked, and it still has to have grown.
        assert!(midway.may_ask(99, true));
        midway.asked("c".into(), 60);
        midway.turn_ends(true);
        assert!(!midway.may_ask(74, true) && midway.may_ask(75, true));
        midway.fresh();
        midway.person_writes();
        assert!(midway.may_ask(50, false));
    }
}
