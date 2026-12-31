//! When a chat is refreshed: the person's choice, and every condition that has to be met. It is one pure function, so
//! that each condition can be told apart.

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

/// The limits there are to choose from.
pub const LIMITS: [u8; 4] = [30, 40, 50, 60];
/// How much a session that was just opened or taken up again has to grow, from its first reading, before it happens
/// again. With many tools a fresh one can start at 25 %, and it would go round and round.
pub(super) const GROWTH: u8 = 15;
/// And the turns it has to have done.
const TURNS: u32 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    ByItself,
    #[default]
    AskMe,
    Never,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::ByItself, Self::AskMe, Self::Never];
}

/// What the person chose, for all chats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setting {
    pub mode: Mode,
    /// From this percentage on.
    pub limit: u8,
    /// Whether Claude has all its room in OpenCode, that by itself leaves it at `claves::CAP`. It is asked for:
    /// each step reads the whole chat again, and with a key that is paid.
    pub whole_room: bool,
}

impl Default for Setting {
    fn default() -> Self {
        Self { mode: Mode::AskMe, limit: 50, whole_room: false }
    }
}

impl Global for Setting {}

impl Setting {
    pub fn get(cx: &App) -> Self {
        cx.try_global().copied().unwrap_or_default()
    }
}

/// How the session that is open is doing, since it was opened by a refresh or taken up again by going back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Since {
    /// Turns that ended well.
    pub turns: u32,
    /// How full it said it was the first time.
    pub first: Option<u8>,
}

/// How a chat stands.
#[derive(Debug, Clone, Copy, Default)]
pub struct Moment {
    /// Its AI says how full it is and can start another session.
    pub can: bool,
    pub fill: Option<u8>,
    /// Something was said to the session that is open.
    pub talked: bool,
    /// The last turn ended well, and nothing has happened since.
    pub ended_well: bool,
    pub working: bool,
    /// A message is waiting to go.
    pub waiting: bool,
    /// A permission or a question is open.
    pub asking: bool,
    /// Something is running in the background.
    pub background: bool,
    /// Its helpers are working.
    pub helpers: bool,
    /// Its folder is being changed or its files are going back.
    pub moving: bool,
    /// The conversation is open in another program.
    pub elsewhere: bool,
    /// It ended its turn because kiri asked it to: that turn was a long one, and counts for all that are needed.
    pub on_request: bool,
    pub since: Option<Since>,
    /// How full it was when the person said "not now".
    pub dismissed: Option<u8>,
    /// `/away` is on: nobody is in front to be asked.
    pub away: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Nothing,
    Refresh,
    Ask,
}

/// Whether the person could have it done right now, whatever they chose.
pub fn possible(setting: Setting, now: &Moment) -> bool {
    let under_way = [now.working, now.waiting, now.asking, now.background, now.helpers, now.moving, now.elsewhere];
    now.can && now.talked && now.fill.is_some_and(|fill| fill >= setting.limit) && !under_way.contains(&true)
}

/// Whether one that has started still goes ahead: it is asked again before the fresh session is opened, and before it
/// takes the place of the one before. By hand there is no limit to reach.
pub fn goes_ahead(setting: Setting, now: &Moment, by_hand: bool) -> bool {
    if by_hand {
        possible(Setting { limit: 0, ..setting }, now)
    } else {
        what(setting, now) == What::Refresh
    }
}

/// What happens by itself at this moment.
pub fn what(setting: Setting, now: &Moment) -> What {
    // `possible` has seen to it that there is a reading.
    if !now.ended_well || !possible(setting, now) {
        return What::Nothing;
    }
    let fill = now.fill.unwrap_or_default();
    let grown = |from: u8| fill >= from.saturating_add(GROWTH);
    let enough = |since: Since| (now.on_request || since.turns >= TURNS) && since.first.is_some_and(grown);
    if !now.since.is_none_or(enough) {
        return What::Nothing;
    }
    match setting.mode {
        Mode::Never => What::Nothing,
        Mode::ByItself => What::Refresh,
        // A night's work does not stop at a question.
        Mode::AskMe if now.away => What::Refresh,
        Mode::AskMe if now.dismissed.is_some_and(|at| !grown(at)) => What::Nothing,
        Mode::AskMe => What::Ask,
    }
}

/// Whether an AI in the middle of a long turn is asked to stop at a good place: when, with its turn ended, it would be
/// refreshed by itself.
pub fn asks_midway(setting: Setting, now: &Moment) -> bool {
    let ended = Moment { working: false, ended_well: true, on_request: true, ..*now };
    now.working && what(setting, &ended) == What::Refresh
}

#[cfg(test)]
mod tests;
