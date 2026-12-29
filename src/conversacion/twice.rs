//! A key pressed twice. It is easy to press once by accident, so one press of Esc never stops the AI nor says no to it,
//! and one press of Enter never answers its questions with what was written before they came: each only asks for another
//! one. Here is the decision alone, with the time passed in.

use std::time::{Duration, Instant};

/// How long the first press waits for the second.
pub const WAIT: Duration = Duration::from_secs(3);

/// What the second press would do, and to which one: a later turn or another request is not the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The turn that started then.
    Stop(Instant),
    /// The request with that id.
    Deny(String),
    /// The questions with that id, answered with what was already written.
    Answer(String),
}

#[derive(Default)]
pub struct Armed(Option<(Target, Instant)>);

impl Armed {
    /// A press that would do that. `true`: it is the second one, do it.
    pub fn press(&mut self, target: Target, now: Instant) -> bool {
        let second = self.waits_for(&target, now);
        self.0 = (!second).then_some((target, now));
        second
    }

    /// Whether the next press would do that, which is what the hint says.
    pub fn waits_for(&self, target: &Target, now: Instant) -> bool {
        self.0.as_ref().is_some_and(|(armed, since)| armed == target && now.saturating_duration_since(*since) < WAIT)
    }

    /// Esc was used for something else, such as closing a list: that press does not count.
    pub fn disarm(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Armed, Target, WAIT};

    #[test]
    fn only_the_second_press_on_the_same_thing_acts() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let (turn, later_turn) = (Target::Stop(start), Target::Stop(after(1)));
        let (request, another) = (Target::Deny("p1".into()), Target::Deny("p2".into()));
        let mut armed = Armed::default();
        assert!(!armed.press(turn.clone(), start));
        assert!(armed.press(turn.clone(), after(200)));
        // It starts over.
        assert!(!armed.press(turn.clone(), after(400)));
        // Something else is in front now: that press only arms it again.
        for other in [request.clone(), another, later_turn, turn.clone()] {
            assert!(!armed.press(other, after(600)));
        }
        // Too late.
        assert!(!armed.press(turn.clone(), after(600) + WAIT));
        assert!(!armed.waits_for(&turn, after(600) + WAIT + WAIT));
        // Spent on closing something in between.
        assert!(!armed.press(request.clone(), after(9_000)));
        armed.disarm();
        assert!(!armed.press(request.clone(), after(9_100)));
        assert!(armed.press(request, after(9_200)));
    }
}
