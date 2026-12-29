//! Context refresh: one chat, several sessions behind it. The chat stays as it is and the AI behind it is changed for a
//! fresh one before it fills up, with a note of where things stood and a way back. What does it without the screen is
//! here; the screen's part is in `conversacion/refresh.rs`.

pub mod checkpoint;
pub mod gather;
mod git;
pub mod note;
pub mod prepare;
pub mod when;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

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
