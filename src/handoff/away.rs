//! A chat left working until it is done, with nobody in front (`/away`). Here, what is decided: what comes after each
//! turn, what its AI is told and when it goes off. `conversacion/away.rs` does it.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::charla::Pieza;

const FAST: bool = cfg!(feature = "manejo");
/// How long it waits before trying again after each failure in a row. From the last on, the same, without an end.
const WAITS: [u64; 6] = [30, 60, 120, 300, 600, 900];
/// The turns in a row without using any tool: it has stopped advancing.
const IDLE: u8 = 3;
/// The checks it is asked for, at most: one that has not ended in done after all of them is not going to.
const CHECKS: u8 = 10;
/// The times it is asked, in all, what does not depend on the person.
const UNBLOCKS: u8 = 5;
/// After these failures in a row the session itself may be what is broken: a fresh one is opened.
const BROKEN: usize = 5;
/// Not signed in: how long until it is tried once more.
const ONCE_MORE: u64 = if FAST { 3 } else { 120 };
/// Commands and helpers left running with nothing said for this long are not waited for any more.
const LONG_BEHIND: Duration = Duration::from_secs(if FAST { 8 } else { 1_800 });
/// A helper left at work of whose AI nothing at all is heard for this long has ended without saying so.
const LOST: Duration = Duration::from_secs(if FAST { 15 } else { 10_800 });
/// After the last of them ends: its AI may be about to go on by itself, and its done would pass for a check's.
const SETTLE: Duration = Duration::from_secs(if FAST { 3 } else { 60 });
/// A turn with nothing heard for this long is stuck; inside a tool, which may be a long command, for the second.
const SILENT: Duration = Duration::from_secs(if FAST { 30 } else { 3_600 });
const SILENT_IN_A_TOOL: Duration = Duration::from_secs(if FAST { 60 } else { 10_800 });
/// A goal shorter than this is also said again in full to a session that does not have it. It is always kept in a file.
const GOAL: usize = 6_000;

/// What its AI is told when a permission or a question has waited and nobody answers. It is never a yes.
pub const REFUSAL: &str = "The person is away: choose the safest way that does not need this.";
/// Added when it is told to carry on with commands of its own still going.
pub const STILL_RUNNING: &str = "Commands you left running in the background are still running.";
/// And with helpers still at work.
pub const STILL_HELPING: &str = "Helpers you left at work are still working.";

const RULES: &str = "This comes from kiri, the program the person is using, not from the person. The person has turned on \
    away mode: they are not in front and cannot answer until everything they asked for is done. Work on your own until \
    then. Do not ask anything: where you would ask, choose the safest option, write down what you chose and why, and go on. \
    Keep your plan as a checklist in a file in the project the goal is about, with the proof of each step that is done, and \
    read it first after any fresh start. Do one step at a time and check it before the next; if there is git and the project's rules allow it, \
    commit each on a branch. If a check fails twice, write down why and take a step that does not depend on it. Never push, \
    publish, delete what is not yours or spend money, unless the person's request itself says so. Stop the helpers and \
    background commands you no longer need before ending your turn. The last line of a turn says how it stands, alone on its \
    line, with nothing around it: KIRI: DONE only when everything asked for is done and proven, KIRI: BLOCKED when nothing at \
    all can go on without the person. Otherwise write neither.";

const SHORT: &str = "This comes from kiri, not from the person, who is still away and cannot answer: go on with what they \
    asked for. Choose the safest option and write it down; never push, publish, delete what is not yours or spend money \
    unless their request says so; if you do not remember where you were, read your checklist. End with KIRI: DONE alone on the \
    last line only when everything asked for is done and proven, or KIRI: BLOCKED when nothing at all can go on without them.";

const CHECK: &str = "You said it is done. Before that counts, check it: go through what the person asked for point by \
    point against the files, run the checks, have a fresh helper agent review it if you have them, and fix what is missing. \
    Say KIRI: DONE again only if all of it holds.";

const UNBLOCK: &str = "You said nothing can go on without the person. Is there anything at all that does not depend on \
    it? If there is, do it. If there is not, say what you need from them and end with KIRI: BLOCKED again.";

/// What the last line of an answer says of how it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Done,
    Blocked,
}

/// How a turn ended.
#[derive(Debug, Clone, Copy)]
pub enum Ended<'a> {
    /// Well: its last answer, whether it used any tool, and whether something it started is still going.
    Well { answer: &'a str, tools: bool, busy: bool },
    /// Cut halfway: by the plan's limit, that is waited for, or by kiri's request to stop for a refresh.
    Cut,
    Failed,
    /// The limit cut it and nothing says when it resets.
    Blind,
    /// kiri stopped it for spending usage credits, and nothing says when the plan resets.
    Spent,
    SignedOut,
}

/// What kiri sends by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Says {
    CarryOn,
    Check,
    Unblock,
    /// What it was on, taken up again.
    GoOn,
}

/// Why it goes off by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    Done,
    Blocked,
    Idle,
    Checks,
    Credits,
    SignedOut,
}

/// What `/away` has counted, to go on from there after kiri goes away: its limits do not start again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counted {
    pub rounds: u32,
    pub checks: u8,
    pub unblocks: u8,
    pub idle: u8,
    pub checking: bool,
    pub unblocking: bool,
}

#[derive(Debug, Default)]
pub struct Away {
    goal: Option<String>,
    /// The messages kiri has sent by itself.
    pub rounds: u32,
    /// What is decided and not yet sent, and from when it may be.
    pending: Option<(Says, u64)>,
    idle: u8,
    failures: usize,
    checks: u8,
    checking: bool,
    unblocking: bool,
    unblocks: u8,
    /// Once already not signed in, or stopped for credits with no known reset.
    signed_out: bool,
    spent: bool,
    /// The next message is to go to a fresh session.
    fresh: bool,
}

/// What goes with the goal's message: how to work with nobody there.
pub fn rules() -> &'static str {
    RULES
}

/// The last line that says anything, when it is one of the two marks and nothing else, whatever it is dressed in.
pub fn mark(answer: &str) -> Option<Mark> {
    // A last line of backticks only closes a block of code.
    let line = answer.lines().rev().map(str::trim).find(|line| !line.trim_matches('`').is_empty())?;
    match line.trim_matches(['*', '_', '`', '"', '.', '!']).trim() {
        // The second of each is what a session was asked for when the program was called Lup.
        "KIRI: DONE" | "LUP: DONE" => Some(Mark::Done),
        "KIRI: BLOCKED" | "LUP: BLOCKED" => Some(Mark::Blocked),
        _ => None,
    }
}

/// Of the pieces of one turn: the last thing it said, if it did nothing more after it, and whether it used any tool.
pub fn of_turn(pieces: &[Pieza]) -> (&str, bool) {
    // A step `/away` refused did nothing.
    let refused = |step: &crate::charla::Paso| step.resultado.as_ref().is_some_and(|end| end.not_in_away());
    let tools = pieces.iter().any(|piece| matches!(piece, Pieza::Paso(step) if !refused(step)));
    let last = pieces.iter().rev().find_map(|piece| match piece {
        Pieza::Respuesta { texto, .. } => Some(Some(texto.as_str())),
        Pieza::Paso(_) => Some(None),
        _ => None,
    });
    (last.flatten().unwrap_or_default(), tools)
}

/// Whether what runs behind, or ran until a moment ago, keeps it from being told anything yet.
pub fn waits_for_behind(running: bool, since_turn: Duration, since_over: Option<Duration>) -> bool {
    running && since_turn < LONG_BEHIND || since_over.is_some_and(|over| over < SETTLE)
}

/// Whether the helpers left at work are not to be waited for any more, with nothing heard of their AI for that long.
pub fn helpers_are_lost(silent: Duration) -> bool {
    silent >= LOST
}

/// Whether the turn that is on is stuck: its engine is there and says nothing. `asking`: it waits for an answer.
pub fn is_stuck(silent: Duration, tool_open: bool, asking: bool) -> bool {
    !asking && silent >= if tool_open { SILENT_IN_A_TOOL } else { SILENT }
}

/// Whether that is something to be done, and not just an order about the session.
pub fn is_a_request(text: &str, images: bool) -> bool {
    let first = text.split_whitespace().next();
    !matches!(first, Some("/clear" | "/compact")) && (images || first.is_some())
}

impl Away {
    pub fn goal(&self) -> Option<&str> {
        self.goal.as_deref()
    }

    pub fn counted(&self) -> Counted {
        let Self { rounds, checks, unblocks, idle, checking, unblocking, .. } = *self;
        Counted { rounds, checks, unblocks, idle, checking, unblocking }
    }

    /// As it was before kiri went away: with its goal and what it had counted, and to be told to go on at once.
    pub fn resumed(goal: String, counted: Counted, now: u64) -> Self {
        let Counted { rounds, checks, unblocks, idle, checking, unblocking } = counted;
        let pending = Some((Says::GoOn, now));
        Self { goal: Some(goal), rounds, checks, unblocks, idle, checking, unblocking, pending, ..Self::default() }
    }

    /// The person writes: what was pending is dropped, and counting starts again. Says whether it is the goal.
    pub fn person_writes(&mut self, text: &str, images: bool) -> bool {
        *self = Self { goal: self.goal.take(), rounds: self.rounds, ..Self::default() };
        let first = self.goal.is_none() && is_a_request(text, images);
        if first {
            let text = if text.trim().is_empty() { "(Given as attached images.)" } else { text };
            self.goal = Some(text.into());
        }
        first
    }

    /// A turn has ended. Why it goes off, if it does; if not, what comes next is left pending.
    pub fn turn_ends(&mut self, ended: Ended, now: u64) -> Option<Off> {
        self.pending = None;
        let wait = |failures: usize| if FAST { 3 } else { WAITS[failures.min(WAITS.len() - 1)] };
        match ended {
            Ended::SignedOut => {
                if std::mem::replace(&mut self.signed_out, true) {
                    return Some(Off::SignedOut);
                }
                self.pending = Some((Says::GoOn, now + ONCE_MORE));
            }
            Ended::Spent if std::mem::replace(&mut self.spent, true) => return Some(Off::Credits),
            Ended::Failed | Ended::Blind | Ended::Spent => {
                let failed = matches!(ended, Ended::Failed);
                let failures = if failed { self.failures } else { usize::MAX };
                self.pending = Some((Says::GoOn, now + wait(failures)));
                self.failures = self.failures.saturating_add(1);
                self.fresh |= failed && self.failures.is_multiple_of(BROKEN);
            }
            Ended::Cut => {
                (self.failures, self.idle, self.signed_out, self.spent) = (0, 0, false, false);
                self.pending = Some((Says::GoOn, now));
            }
            Ended::Well { answer, tools, busy } => {
                (self.failures, self.signed_out, self.spent) = (0, false, false);
                if tools {
                    self.idle = 0;
                } else if !busy {
                    self.idle = self.idle.saturating_add(1);
                }
                let mark = mark(answer);
                match mark {
                    Some(Mark::Done) if self.checking => return Some(Off::Done),
                    Some(Mark::Blocked) if self.unblocking || self.unblocks >= UNBLOCKS => return Some(Off::Blocked),
                    _ => {}
                }
                if self.checks >= CHECKS && (mark == Some(Mark::Done) || self.checking && !busy) {
                    return Some(Off::Checks);
                }
                let says = match mark {
                    Some(Mark::Done) => Says::Check,
                    Some(Mark::Blocked) => Says::Unblock,
                    None if self.idle >= IDLE => return Some(Off::Idle),
                    None => Says::CarryOn,
                };
                self.pending = Some((says, now));
            }
        }
        None
    }

    /// What is to be sent now. With nothing decided, as when what was going to send something has gone, to carry on.
    pub fn due(&self, now: u64) -> Option<Says> {
        self.goal.as_ref()?;
        match self.pending {
            Some((says, from)) => (now >= from).then_some(says),
            None => Some(Says::CarryOn),
        }
    }

    pub fn sent(&mut self, says: Says) {
        self.pending = None;
        self.rounds = self.rounds.saturating_add(1);
        match says {
            Says::Check => {
                (self.checking, self.unblocking) = (true, false);
                self.checks = self.checks.saturating_add(1);
            }
            Says::Unblock => {
                (self.checking, self.unblocking) = (false, true);
                self.unblocks = self.unblocks.saturating_add(1);
            }
            Says::CarryOn => (self.checking, self.unblocking) = (false, false),
            Says::GoOn => {}
        }
    }

    /// Whether the session is to be dropped before the next message. It says so once.
    pub fn take_fresh(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Another message goes to it: that one says what is next.
    pub fn dropped(&mut self) {
        self.pending = None;
    }

    /// What goes in front of a message of kiri's, for the AI alone. `retell`: its session has not been given the goal.
    /// `kept` is the file the goal is in, whole, and with `asks` reading it may be refused, so it is said in full too.
    pub fn note(&self, says: Says, retell: bool, kept: Option<&Path>, asks: bool) -> String {
        let mut note = match self.goal.as_deref().filter(|_| retell) {
            Some(goal) => {
                let mut note = RULES.to_string();
                if let Some(file) = kept {
                    let file = file.display();
                    note += &format!("\n\nWhat the person asked for is kept whole in {file}: read all of it before anything else.");
                }
                if kept.is_none() || asks || goal.chars().count() < GOAL {
                    note += &format!("\n\nThis is what the person asked for, as they wrote it:\n<goal>\n{goal}\n</goal>");
                }
                note
            }
            None => SHORT.into(),
        };
        let asks = match says {
            Says::Check => Some(CHECK),
            Says::Unblock => Some(UNBLOCK),
            Says::GoOn if self.checking => Some(CHECK),
            Says::GoOn if self.unblocking => Some(UNBLOCK),
            _ => None,
        };
        if let Some(asks) = asks {
            note = format!("{note}\n\n{asks}");
        }
        note
    }
}

#[cfg(test)]
mod tests;
