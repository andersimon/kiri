//! Context refresh: one chat, several sessions behind it. The chat stays as it is and the AI behind it is changed for a
//! fresh one before it fills up, with a note of where things stood and a way back. What does it without the screen is
//! here; the screen's part is in `conversacion/refresh.rs`.

pub mod back;
pub mod checkpoint;
pub mod gather;
mod git;
pub mod note;
pub mod prepare;
pub mod when;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::guardado::HiloGuardado;
use crate::lleno::Lleno;
use crate::volver::{Corte, Tramo};
use when::Since;

/// What the line of one refresh says. It is kept with the chat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    /// The number of its checkpoint and of its folder in `.lup/handoff/`.
    pub n: u32,
    /// How full it was.
    pub before: u8,
    /// How full the fresh session said it was, once it says it.
    pub after: Option<u8>,
    /// The checkpoint's short name. Nothing, in a folder without git.
    pub checkpoint: Option<String>,
    /// Something had been allowed to the session before that the fresh one may ask for again.
    pub allowed_lost: bool,
}

impl Line {
    /// "Context refreshed (51% → 4%) · Checkpoint a1b2c3d".
    pub fn text(&self) -> String {
        let percent = |value: u8| t!("usage.percent", value = value).into_owned();
        let refreshed = match self.after {
            Some(after) => t!("handoff.refreshed", before = percent(self.before), after = percent(after)),
            None => t!("handoff.refreshed_waiting", before = percent(self.before)),
        };
        let checkpoint = match &self.checkpoint {
            Some(name) => t!("handoff.checkpoint", name = name),
            None => t!("handoff.no_checkpoint"),
        };
        format!("{refreshed} · {checkpoint}")
    }
}

/// The session a refresh left behind, as the chat had it, to go back to it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub n: u32,
    pub session: Option<String>,
    pub cut: Option<Corte>,
    pub earlier: Vec<Tramo>,
    pub fill: Option<Lleno>,
}

/// What a chat remembers of its refreshes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// The session that is open, since it was opened by a refresh or taken up again by going back.
    pub since: Option<Since>,
    /// How full it was when the person said "not now" to being asked.
    pub dismissed: Option<u8>,
    /// What the last refresh left behind.
    pub back: Option<Before>,
}

impl History {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl HiloGuardado {
    /// Whether the note a fresh session starts with may still be waiting to be read: no turn of it has ended well.
    pub fn note_unread(&self) -> bool {
        self.mudado.is_some() && self.handoff.since.is_some_and(|since| since.turns == 0)
    }

    /// What it has to be told after moving to another folder. An unread note is not written over: it goes first.
    pub fn moved(&mut self, note: String) {
        self.mudado = match self.mudado.take() {
            Some(unread) if self.handoff.since.is_some() => Some(format!("{unread}\n\n{note}")),
            _ => Some(note),
        };
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{History, Since};
    use crate::guardado::HiloGuardado;

    fn thread() -> HiloGuardado {
        let thread = json!({"id": 7, "ia": "Codex", "proyecto": "C:\\bakery", "titulo": "Menu", "modo": "", "cuando": 0});
        serde_json::from_value(thread).unwrap()
    }

    #[test]
    fn a_move_does_not_write_over_an_unread_note() {
        let fresh = History { since: Some(Since::default()), ..History::default() };
        let mut thread = HiloGuardado { mudado: Some("the note".into()), handoff: fresh, ..thread() };
        assert!(thread.note_unread());
        thread.moved("you are in another folder".into());
        assert_eq!(thread.mudado.as_deref(), Some("the note\n\nyou are in another folder"));
        // Without a refresh, the last move is what counts, as before.
        thread.handoff = History::default();
        assert!(!thread.note_unread());
        thread.moved("and now back".into());
        assert_eq!(thread.mudado.as_deref(), Some("and now back"));
    }
}
