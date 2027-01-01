//! Context refresh: one chat, several sessions behind it. The chat stays as it is and the AI behind it is changed for a
//! fresh one before it fills up, with a note of where things stood and a way back. What does it without the screen is
//! here; the screen's part is in `conversacion/refresh.rs`.

pub mod after_restart;
pub mod at_work;
pub mod away;
pub mod away_files;
pub mod back;
pub mod busy;
pub mod checkpoint;
pub mod gather;
pub mod git;
pub mod midway;
pub mod named;
pub mod note;
pub mod prepare;
pub mod turns;
pub mod when;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use crate::guardado::HiloGuardado;
use crate::ias::Ia;
use crate::lleno::Lleno;
use crate::memory;
use crate::volver::{Corte, Tramo};
use when::Since;

#[link(name = "ntdll")]
unsafe extern "system" {
    /// The capital of one UTF-16 unit, by the table Windows compares the names of files with.
    safe fn RtlUpcaseUnicodeChar(unit: u16) -> u16;
}

/// A path as Windows compares it: capital by capital and one unit at a time, so that where a letter falls in the name
/// changes nothing. Its own table, as other ones join letters that it keeps apart. To compare with, not to be shown.
pub fn folded(path: &str) -> String {
    let slash = u16::from(b'/');
    let units = path.encode_utf16().map(|unit| if unit == u16::from(b'\\') { slash } else { RtlUpcaseUnicodeChar(unit) });
    String::from_utf16_lossy(&units.collect::<Vec<_>>())
}

/// Where kiri keeps its own in a project, and where it did when it was called Lup. Going back and `/away` leave both
/// alone: Lup's still has notes, and the studio of a project that started there, with what was paid for.
const OWN_FOLDERS: [&str; 2] = [".kiri/", ".lup/"];

/// Whether that path is in one of them. `path` and `prefix`, where the project is in its repository, are `folded`.
pub fn in_own_folder(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|inside| OWN_FOLDERS.iter().any(|own| inside.starts_with(&folded(own))))
}

/// What the line of one refresh says. It is kept with the chat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    /// The number of its checkpoint and of its folder in `.kiri/handoff/`.
    pub n: u32,
    /// How full it was.
    pub before: u8,
    /// How full the fresh session said it was, once it says it.
    pub after: Option<u8>,
    /// The checkpoint's short name. Nothing, in a folder without git.
    pub checkpoint: Option<String>,
    /// Something had been allowed to the session before that the fresh one may ask for again.
    pub allowed_lost: bool,
    /// Instead of a refresh, this is going back to before that one, and whether the files went back too.
    pub back: Option<bool>,
}

impl Line {
    /// "Context refreshed (51% → 4%) · Checkpoint a1b2c3d".
    pub fn text(&self) -> String {
        match (self.back, &self.checkpoint) {
            (Some(true), Some(name)) => return t!("handoff.back.done_files", name = name).into_owned(),
            (Some(_), _) => return t!("handoff.back.done").into_owned(),
            (None, _) => {}
        }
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
    pub fill: Option<Lleno>,
    /// What that one still had to be told with the next message.
    pub unread: Option<String>,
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
    /// The note of that refresh has gone, in a turn that ended well.
    pub read: bool,
}

impl History {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl HiloGuardado {
    /// Whether the note a fresh session starts with is still waiting to be read. A turn with a command does not carry it.
    pub fn note_unread(&self) -> bool {
        self.mudado.is_some() && self.handoff.back.is_some() && !self.handoff.read
    }

    /// The session from before the last refresh takes the place of the one of now. `until` is where Claude's is cut to
    /// be taken up as it was, and `line` what is said of it in the chat. `copy` is what one that starts in a copy of the
    /// project is told, and `told` what this one is told of having gone back.
    pub fn take_up(&mut self, back: Before, until: Option<String>, line: &Line, copy: Option<String>, told: String) {
        self.forgets_job();
        // What the fresh one never read was for it: what was waiting before it goes again. Once read, what waits since
        // then is for this one too.
        let waiting = match self.note_unread() {
            true => back.unread,
            false => self.mudado.take(),
        };
        // Claude's history is read from its files: the session being left is a part of it.
        if self.ia == Ia::Claude {
            match self.sesion.take() {
                Some(session) => {
                    let hasta = self.corte.take().and_then(|cut| cut.antes_de);
                    let part = Tramo { hasta, refreshed: Some(line.clone()), ..Tramo::entero(&session) };
                    self.antes.push(Tramo { shown_from: self.shown_from.take(), ..part });
                }
                // Nothing was said to the fresh one: the line of the refresh becomes this one.
                None => {
                    let lines = self.antes.iter_mut().rev().filter_map(|part| part.refreshed.as_mut());
                    if let Some(old) = lines.into_iter().find(|old| old.n == back.n && old.back.is_none()) {
                        *old = line.clone();
                    }
                }
            }
        }
        let cut = match (back.cut, until) {
            (Some(cut), _) => Some(Corte { resumio: None, ..cut }),
            (None, Some(last)) => Some(Corte { hasta: Some(last), antes_de: None, resumio: None }),
            (None, None) => None,
        };
        // Cut out of its own file, the session that follows repeats it up to there.
        self.shown_from = cut.as_ref().filter(|_| self.ia == Ia::Claude).and_then(|cut| cut.hasta.clone());
        (self.sesion, self.corte, self.lleno) = (back.session, cut, back.fill);
        let all = [copy.filter(|_| waiting.is_none()), waiting, Some(told)];
        self.mudado = Some(all.into_iter().flatten().collect::<Vec<_>>().join("\n\n"));
        // Not to be refreshed again at once.
        self.handoff = History { since: Some(Since::default()), ..History::default() };
    }

    /// What it has to be told after moving to another folder. An unread note is not written over: it goes first. Without
    /// one, neither is what is told only once and holds in any folder.
    pub fn moved(&mut self, note: String) {
        self.mudado = match self.mudado.take() {
            Some(unread) if self.handoff.since.is_some() => Some(format!("{unread}\n\n{note}")),
            waits => Some(memory::after_moving(waits).into_iter().chain([note]).collect::<Vec<_>>().join("\n\n")),
        };
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Before, History, Line, Since};
    use crate::volver::{Corte, Tramo};
    use crate::guardado::HiloGuardado;

    fn thread() -> HiloGuardado {
        let thread = json!({"id": 7, "ia": "Codex", "proyecto": "C:\\bakery", "titulo": "Menu", "modo": "", "cuando": 0});
        serde_json::from_value(thread).unwrap()
    }

    /// A chat one refresh after "old", the fresh session being told of it.
    fn refreshed(ai: &str, fresh: Option<&str>) -> HiloGuardado {
        let back = Before { n: 1, session: Some("old".into()), unread: Some("in a copy".into()), ..Before::default() };
        let line = Line { n: 1, ..Line::default() };
        let mut chat = thread();
        chat.ia = serde_json::from_value(json!(ai)).unwrap();
        chat.antes = vec![Tramo { refreshed: Some(line), ..Tramo::entero("old") }];
        chat.sesion = fresh.map(Into::into);
        chat.mudado = Some("the note of the refresh".into());
        chat.handoff = History { since: Some(Since::default()), back: Some(back), ..History::default() };
        chat
    }

    fn goes_back(chat: &mut HiloGuardado, until: Option<&str>) {
        let back = chat.handoff.back.clone().unwrap();
        let line = Line { n: 1, back: Some(false), ..Line::default() };
        chat.take_up(back, until.map(Into::into), &line, Some("a copy".into()), "you went back".into());
    }

    #[test]
    fn going_back_takes_up_claudes_session_cut_where_it_ended_and_keeps_the_rest_to_be_read() {
        let mut chat = refreshed("Claude", Some("fresh"));
        // The fresh one has read its note.
        (chat.mudado, chat.handoff.since) = (None, Some(Since { turns: 1, first: Some(4) }));
        goes_back(&mut chat, Some("m9"));
        let cut = Corte { hasta: Some("m9".into()), antes_de: None, resumio: None };
        assert_eq!((chat.sesion.as_deref(), &chat.corte, chat.shown_from.as_deref()), (Some("old"), &Some(cut), Some("m9")));
        let parts: Vec<(&str, Option<bool>)> =
            chat.antes.iter().map(|part| (part.sesion.as_str(), part.refreshed.as_ref().unwrap().back)).collect();
        assert_eq!(parts, [("old", None), ("fresh", Some(false))]);
        assert_eq!(chat.mudado.as_deref(), Some("a copy\n\nyou went back"));
        assert_eq!(chat.handoff, History { since: Some(Since::default()), ..History::default() });
        // Once it has a session of its own it is still read from there, also after it is left behind.
        chat.esta_en("cut".into());
        assert_eq!((chat.shown_from.as_deref(), chat.antes.len()), (Some("m9"), 2));
        chat.empieza_otra();
        assert_eq!((chat.antes[2].shown_from.as_deref(), chat.shown_from), (Some("m9"), None));
    }

    #[test]
    fn a_turn_that_was_a_command_has_not_read_the_note() {
        let mut chat = refreshed("Claude", Some("fresh"));
        // The first thing after the refresh was "/compact": the turn went well and the note did not go.
        chat.handoff.since = Some(Since { turns: 1, first: Some(4) });
        assert!(chat.note_unread());
        goes_back(&mut chat, Some("m9"));
        assert_eq!(chat.mudado.as_deref(), Some("in a copy\n\nyou went back"));
    }

    #[test]
    fn going_back_before_anything_was_said_drops_the_unread_note() {
        let mut chat = refreshed("Claude", None);
        goes_back(&mut chat, Some("m9"));
        assert_eq!(chat.mudado.as_deref(), Some("in a copy\n\nyou went back"));
        // There is no session of the fresh one to read: the line of the refresh says that it was gone back from.
        assert_eq!(chat.antes.len(), 1);
        assert_eq!(chat.antes[0].refreshed.as_ref().unwrap().back, Some(false));
    }

    #[test]
    fn one_that_kiri_keeps_the_history_of_just_takes_its_session_up_again() {
        let mut chat = refreshed("Codex", Some("fresh"));
        goes_back(&mut chat, None);
        assert_eq!((chat.sesion.as_deref(), chat.corte, chat.shown_from, chat.antes.len()), (Some("old"), None, None, 1));
    }

    #[test]
    fn a_move_does_not_write_over_an_unread_note() {
        let fresh = History { since: Some(Since::default()), back: Some(Before::default()), ..History::default() };
        let mut thread = HiloGuardado { mudado: Some("the note".into()), handoff: fresh, ..thread() };
        assert!(thread.note_unread());
        thread.moved("you are in another folder".into());
        assert_eq!(thread.mudado.as_deref(), Some("the note\n\nyou are in another folder"));
        // Without a refresh, the last move is what counts, as before.
        thread.handoff = History::default();
        assert!(!thread.note_unread());
        thread.moved("and now back".into());
        assert_eq!(thread.mudado.as_deref(), Some("and now back"));
        // Nor is it lost that saving is up to the AI, if that was still to be told.
        thread.mudado = Some(format!("{}\n\nwhat was known there", crate::memory::KEEPS));
        thread.moved("in a copy".into());
        assert_eq!(thread.mudado, Some(format!("{}\n\nin a copy", crate::memory::KEEPS)));
    }
}
