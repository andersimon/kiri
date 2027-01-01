//! What was under way when kiri went away, written down as it changes: which chats had a turn on, which had `/away` on and
//! which waited for the plan's limit, and whether it was the person who closed kiri. What is decided of each as kiri opens
//! again is here too: it goes on by itself only with `/away` on, on a plan, after something that was not the person, and
//! twice in a row at most. Everything else gets a button. `conversacion/at_work.rs` does it, `taller/at_work.rs` takes it up.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::Global;
use serde::{Deserialize, Serialize};

use super::after_restart::still_cut;
use super::away::Counted;
use crate::claves::Cobro;
use crate::guardado::{self, Lectura};
use crate::lock::away::Scope;
use crate::startup;

/// In kiri's own folder. An older kiri does not know it and leaves it be.
const FILE: &str = "at-work.json";
/// The times in a row it goes on by itself without a turn that ends well in between.
pub const IN_A_ROW: u8 = 2;
/// Left longer ago than this, in seconds, the person has gone on without it: work that starts by itself would surprise them.
const A_DAY: u64 = 86_400;

/// Where one chat was.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    /// The chat's `cuando` when this was written. Used since, and it is no longer where it was left.
    pub used: u64,
    /// A turn was on, or had been cut, and none has ended well since.
    pub turn: bool,
    pub away: Option<AwayLeft>,
    /// Until when the plan's limit was waited for.
    pub limit: Option<u64>,
    /// The times in a row that it has gone on by itself.
    pub tries: u8,
    /// It was cut off and the person is to say whether it carries on.
    #[serde(deserialize_with = "crate::guardado::si_se_conoce")]
    pub offer: Option<Offer>,
}

/// `/away`, as it was on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AwayLeft {
    /// The goal had been given. It is kept whole in `away/<chat>.md`.
    pub goal: bool,
    pub counted: Counted,
    /// What there was of the repository when it started, and what of it is saved. Nothing, if it was not written down.
    pub scope: Option<Scope>,
}

/// The line with "Carry on", and why nothing goes until it is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub why: Why,
    /// `/away` had been on, and is not any more.
    pub away: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    Cut,
    /// It has gone on by itself as many times in a row as it may.
    TooOften,
    /// The file with the goal of `/away` cannot be read.
    NoGoal,
}

/// What else is looked at to decide, as kiri opens.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    /// The person closed kiri: nothing goes on by itself.
    pub closed_by_person: bool,
    /// `after-restart.json` names it: it is told what that says, and nothing else.
    pub named: bool,
    /// A message went or a turn ended after this was written.
    pub used_since: bool,
    /// Paid with a key, or for each use.
    pub paid: bool,
    /// The file with its goal can be read and says something.
    pub goal_there: bool,
    pub now: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// `/away` comes back on and it is told to go on, once the limit allows.
    GoOn { until: Option<u64> },
    Offer(Offer),
}

/// Whether kiri may go on by itself with a chat billed like that: only where it knows that nothing is paid for each use.
/// Stricter than what `/away` asks, as with nobody there a doubt is not to cost anyone.
pub fn may_go_on_alone(billed: Cobro) -> bool {
    matches!(billed, Cobro::Cuenta | Cobro::Gratis | Cobro::EnCasa | Cobro::TokenPass)
}

/// What is done with a chat that was left like this.
pub fn next(left: &Left, facts: Facts) -> Next {
    if facts.named || facts.used_since {
        return Next::Nothing;
    }
    if let Some(offer) = left.offer {
        return Next::Offer(offer);
    }
    if !left.is_under_way() {
        return Next::Nothing;
    }
    let button = |why| Next::Offer(Offer { why, away: left.away.is_some() });
    let Some(away) = &left.away else { return button(Why::Cut) };
    if facts.closed_by_person || facts.paid || !away.goal {
        return button(Why::Cut);
    }
    if !facts.goal_there {
        return button(Why::NoGoal);
    }
    // A limit is waited for however long it takes, so it counts from there.
    if facts.now.saturating_sub(left.used.max(left.limit.unwrap_or_default())) > A_DAY {
        return button(Why::Cut);
    }
    if left.tries >= IN_A_ROW {
        return button(Why::TooOften);
    }
    Next::GoOn { until: left.limit.filter(|until| *until > facts.now) }
}

impl Left {
    /// Whether something was going on. `/away` waiting for its goal, with nothing else, has nothing to take up.
    fn is_under_way(&self) -> bool {
        self.turn || self.limit.is_some() || self.away.as_ref().is_some_and(|away| away.goal)
    }

    /// Nothing of it is left to take up: what else it says is not worth keeping.
    fn is_empty(&self) -> bool {
        !self.turn && self.away.is_none() && self.limit.is_none() && self.offer.is_none()
    }

    /// From now on the person says whether it carries on.
    pub fn offers(&mut self, offer: Offer) {
        (self.turn, self.away, self.limit, self.offer) = (false, None, None, Some(offer));
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Written {
    closed_by_person: bool,
    chats: BTreeMap<u64, Left>,
}

/// The record, in memory and on the disk, and with it kiri's line in the start-up list of Windows.
pub struct Book {
    file: PathBuf,
    written: Written,
    /// Chats whose entry waits for them to take it up: nothing writes over it meanwhile.
    waiting: HashSet<u64>,
    list: Box<dyn startup::List>,
    /// kiri's program. Empty if Windows did not say: then nothing is put in the list.
    program: PathBuf,
    /// Whether kiri's line is in the list, as last left. Nothing, until that is first seen to.
    at_sign_in: Option<bool>,
    /// The last writing did not get to the disk.
    unwritten: bool,
    /// The file is there and has not let itself be read: what it says is not known yet.
    unread: bool,
    /// Chats taken off the record meanwhile: what the file says of them is not put back.
    gone: HashSet<u64>,
}

impl Global for Book {}

/// The file with the whole goal of a chat's `/away`.
pub fn goal_file(site: &Path, chat: u64) -> PathBuf {
    site.join("away").join(format!("{chat}.md"))
}

/// What it says, if it can be read and says anything.
pub fn goal_of(site: &Path, chat: u64) -> Option<String> {
    std::fs::read_to_string(goal_file(site, chat)).ok().filter(|goal| !goal.trim().is_empty())
}

impl Book {
    pub fn open(site: &Path, list: Box<dyn startup::List>, program: PathBuf) -> Self {
        let file = site.join(FILE);
        let (written, unread) = match guardado::lee_json(&file) {
            Lectura::Bien(written) => (written, false),
            Lectura::Cogida(_) => (Written::default(), true),
            Lectura::NoHay | Lectura::Rota(_) => (Written::default(), false),
        };
        let (waiting, gone) = (HashSet::new(), HashSet::new());
        Self { file, written, waiting, list, program, at_sign_in: None, unwritten: false, unread, gone }
    }

    /// Reads what could not be read before: a held file is let go of after a moment, and nothing is written over it until
    /// then. `late`: the first look is over, so nothing of what is found goes on by itself: it is offered.
    fn reads_again(&mut self, late: bool) {
        if !self.unread {
            return;
        }
        let found: Written = match guardado::lee_json(&self.file) {
            Lectura::Bien(found) => found,
            Lectura::Cogida(_) => return,
            Lectura::NoHay | Lectura::Rota(_) => Written::default(),
        };
        self.unread = false;
        self.written.closed_by_person |= !late && found.closed_by_person;
        for (chat, mut left) in found.chats {
            if self.gone.contains(&chat) || self.written.chats.contains_key(&chat) {
                continue;
            }
            if late && left.offer.is_none() {
                if !left.is_under_way() {
                    continue;
                }
                left.offers(Offer { why: Why::Cut, away: left.away.is_some() });
            }
            self.written.chats.insert(chat, left);
        }
    }

    pub fn left(&self, chat: u64) -> Option<&Left> {
        self.written.chats.get(&chat)
    }

    pub fn offer(&self, chat: u64) -> Option<Offer> {
        self.left(chat)?.offer
    }

    /// Whether it is still to take up what was written of it.
    pub fn waits(&self, chat: u64) -> bool {
        self.waiting.contains(&chat)
    }

    /// kiri's line is in the start-up list.
    pub fn opens_at_sign_in(&self) -> bool {
        self.at_sign_in == Some(true)
    }

    /// Changes what is written of a chat, and writes it down at once if that changed anything. Whether the disk says
    /// what is asked now: what must not be forgotten is not done if it does not.
    pub fn change(&mut self, chat: u64, how: impl FnOnce(&mut Left)) -> bool {
        let before = self.written.chats.get(&chat).cloned();
        let mut left = before.clone().unwrap_or_default();
        how(&mut left);
        let after = (!left.is_empty()).then_some(left);
        if after == before {
            return !self.unwritten;
        }
        match after {
            Some(left) => _ = self.written.chats.insert(chat, left),
            None => {
                self.gone.insert(chat);
                self.written.chats.remove(&chat);
            }
        }
        self.writes()
    }

    /// The chat is gone, or there is nothing left to say of it.
    pub fn forget(&mut self, chat: u64) {
        self.waiting.remove(&chat);
        self.gone.insert(chat);
        if self.written.chats.remove(&chat).is_some() {
            self.writes();
        }
    }

    /// The chat takes up what was written of it. Nothing, if it was not waiting to.
    pub fn take(&mut self, chat: u64) -> Option<Left> {
        self.waiting.remove(&chat).then(|| self.written.chats.get(&chat).cloned()).flatten()
    }

    /// The person has closed kiri.
    pub fn closed_by_the_person(&mut self) {
        self.written.closed_by_person = true;
        self.writes();
    }

    /// The first look, as kiri opens. `chat`: when the chat of that number was last used and whether it is paid with a key;
    /// none if there is no such chat. `named`: those `after-restart.json` tells. What is offered with a button is written
    /// down at once. Returns those that go on by themselves: each takes it up once it can.
    pub fn opens(
        &mut self,
        chat: impl Fn(u64) -> Option<(u64, bool)>,
        named: &[u64],
        goal_there: impl Fn(u64) -> bool,
        now: u64,
    ) -> Vec<u64> {
        self.reads_again(false);
        // While what was written cannot be read, nothing goes on by itself.
        if self.unread {
            return vec![];
        }
        let closed_by_person = std::mem::take(&mut self.written.closed_by_person);
        let mut go_on = vec![];
        let waiting = &mut self.waiting;
        self.written.chats.retain(|&id, left| {
            let Some((used, paid)) = chat(id) else { return false };
            // Kept until it has been told: if kiri dies before that, it is still there.
            if named.contains(&id) {
                waiting.insert(id);
                return true;
            }
            let facts = Facts {
                closed_by_person,
                named: false,
                used_since: !still_cut(used, left.used),
                paid,
                goal_there: goal_there(id),
                now,
            };
            match next(left, facts) {
                Next::Nothing => return false,
                Next::Offer(offer) => left.offers(offer),
                Next::GoOn { .. } => {
                    waiting.insert(id);
                    go_on.push(id);
                }
            }
            true
        });
        // Writing also sees to the start-up list: a line left behind goes, with nothing written of any chat too.
        self.writes();
        go_on
    }

    fn wants_sign_in(&self) -> bool {
        !self.written.closed_by_person && self.written.chats.values().any(|left| left.away.is_some())
    }

    fn writes(&mut self) -> bool {
        self.reads_again(true);
        let written = guardado::escribe_json(&self.file, &self.written);
        if let Err(error) = &written {
            eprintln!("{error:#}");
        }
        self.unwritten = written.is_err();
        let wanted = self.wants_sign_in();
        // With the record unread, a line that is there is left: what it says of `/away` is not known.
        if (wanted || !self.unread) && self.at_sign_in != Some(wanted) {
            self.at_sign_in = Some(startup::keeps(&*self.list, wanted, &self.program));
        }
        !self.unwritten
    }
}

#[cfg(test)]
mod tests;
