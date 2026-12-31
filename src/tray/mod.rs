//! Closing the window without stopping the AIs. What the close button does, what the icon in the notification area says,
//! where the window stands and which processes of a terminal are ended on quitting are decided here. What is asked of
//! Windows for it is behind `Desk` (`win32.rs`), which the tests stand in for. `taller/tray.rs` does it on the screen.

#[cfg(test)]
mod tests;
mod win32;

use std::collections::HashSet;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::hilo::Estado;

pub use win32::{Event, WindowsDesk, answers_about_consoles, asks_to_open, ends_what_runs_in};

/// The tag of the notification that says, the first time, where kiri has gone. A thread's is its number.
pub const FIRST_TIME: &str = "tray";

/// What the close button does. Saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnClose {
    /// With something under way, kiri goes to the notification area and goes on.
    #[default]
    Tray,
    /// It closes, after asking if that would cut something.
    Ask,
}

/// Who asks kiri to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The close button, Alt+F4 or anything else that closes a window in sight.
    Button,
    /// "Quit" in the notification area, or something else asking a hidden kiri to close, as a script does.
    Quit,
}

/// What there is when it is asked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stands {
    /// Some thread works or waits, or something else goes on that hiding does not stop.
    pub under_way: bool,
    /// Closing would cut or lose something: what the question names.
    pub cuts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Hide,
    Ask,
    Close,
}

pub fn does(asked: Asked, on_close: OnClose, stands: Stands) -> Does {
    if asked == Asked::Button && on_close == OnClose::Tray && stands.under_way {
        Does::Hide
    } else if stands.cuts {
        Does::Ask
    } else {
        Does::Close
    }
}

/// What the icon says when the pointer is on it.
pub fn tip(working: usize, waiting: usize) -> String {
    tip_in(&crate::i18n::current(), working, waiting)
}

fn tip_in(locale: &str, working: usize, waiting: usize) -> String {
    let at_work = (working > 0).then(|| t!("tray.working", locale = locale, count = working));
    let for_you = match waiting {
        0 => None,
        1 => Some(t!("tray.waiting_one", locale = locale, count = waiting)),
        _ => Some(t!("tray.waiting_many", locale = locale, count = waiting)),
    };
    let what = match (at_work, for_you) {
        (Some(working), Some(waiting)) => t!("tray.both", locale = locale, working = working, waiting = waiting),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => t!("tray.idle", locale = locale),
    };
    t!("tray.tip", locale = locale, what = what).into_owned()
}

/// `/away` can end with nothing that changes the state, after a round that left the chat quiet: its end is told then.
pub fn ends_quietly(was_away: bool, away: bool, state: Estado) -> bool {
    was_away && !away && matches!(state, Estado::Quieta | Estado::Duerme)
}

/// What is asked of Windows about the window and its icon.
pub trait Desk {
    /// Takes the window out of sight, or brings it back; `in_front`, on top of what the person has in front.
    fn window(&self, window: isize, seen: bool, in_front: bool);
    /// The icon that stands for the window while it is out of sight, with that tooltip; or none. Whether Windows has it:
    /// it can refuse one.
    fn icon(&self, tip: Option<&str>) -> bool;
    /// Takes the window down to the taskbar, where the person can still reach it.
    fn minimise(&self, window: isize);
}

/// Where the window stands: in sight, or out of it with an icon in its place.
#[derive(Default)]
pub struct Place {
    hidden: bool,
    /// Windows has refused the icon: the window waits in the taskbar until it takes it.
    waits: bool,
    window: isize,
}

impl Place {
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// Whether the window is only minimised, until Windows takes the icon it can hide behind.
    pub fn waits(&self) -> bool {
        self.waits
    }

    pub fn hides(&mut self, desk: &dyn Desk, window: isize, tip: String) {
        self.window = window;
        // The icon first: the window is never gone with nothing in its place.
        let there = desk.icon(Some(&tip));
        match there {
            true => desk.window(window, false, false),
            false => desk.minimise(window),
        }
        (self.hidden, self.waits) = (there, !there);
    }

    /// Brings the window back, or only to the front. Whether it was hidden.
    pub fn shows(&mut self, desk: &dyn Desk, window: isize, in_front: bool) -> bool {
        desk.window(window, true, in_front);
        let was_hidden = std::mem::take(&mut self.hidden);
        if was_hidden | std::mem::take(&mut self.waits) {
            desk.icon(None);
        }
        was_hidden
    }

    /// Every little while out of sight, or waiting to be: the tooltip is brought up to date, and the icon asked for again,
    /// as Explorer can refuse it, or lose it.
    pub fn says(&mut self, desk: &dyn Desk, tip: String) {
        if !self.hidden && !self.waits {
            return;
        }
        let there = desk.icon(Some(&tip));
        if there != self.hidden {
            match there {
                true => desk.window(self.window, false, false),
                false => desk.minimise(self.window),
            }
            (self.hidden, self.waits) = (there, !there);
        }
    }

    /// The person has brought the minimised window back: there is nothing to hide any more.
    pub fn is_back(&mut self, desk: &dyn Desk) {
        if std::mem::take(&mut self.waits) {
            desk.icon(None);
        }
    }
}

/// What is ended, on quitting, of what a terminal's shell has running: all of it but what has a window of its own on
/// screen, which is the person's, with all that one has opened. An editor or a browser opened from there may hold their
/// work. The deepest come first and the shell last.
pub fn to_end(shell: u32, opened_by: impl Fn(u32) -> Vec<(u32, String)>, seen: &HashSet<u32>) -> Vec<u32> {
    let mut all = vec![shell];
    let mut next = 0;
    while let Some(&parent) = all.get(next) {
        next += 1;
        for (child, _) in opened_by(parent) {
            // The window of a console is of the program that shows it, which the program in the console has opened.
            let on_screen = seen.contains(&child)
                || opened_by(child).iter().any(|(one, name)| seen.contains(one) && is_console(name));
            if !on_screen && !all.contains(&child) {
                all.push(child);
            }
        }
    }
    all.reverse();
    all
}

/// The programs Windows puts beside a program in a console to show it.
fn is_console(program: &str) -> bool {
    ["conhost.exe", "openconsole.exe"].iter().any(|console| program.eq_ignore_ascii_case(console))
}
