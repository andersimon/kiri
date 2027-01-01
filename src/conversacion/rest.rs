//! The AI of a chat that has been idle for a while is closed, to give its memory back. It opens again with the next
//! message, or as soon as the person types, and takes the conversation up where it was. Here is when that may be done:
//! only when closing it ends nothing and loses nothing. When in doubt it stays open.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::{Duration, Instant};

use gpui_kit::*;

use super::Conversacion;
use crate::ias::Ia;
use crate::motor::{Held, Motor, Program, Suceso};
use crate::sistema::Running;

/// How long a chat on the table has to be idle.
const ON_THE_TABLE: Duration = Duration::from_secs(10 * 60);
/// And one that is not.
const OFF_THE_TABLE: Duration = Duration::from_secs(3 * 60);
/// How often Taller looks.
const LOOKS: Duration = Duration::from_secs(30);
/// How much older than the news of the first tool a program has to be to count as there before it: what a tool starts may
/// be heard of a moment after. In the count of `sistema::now_as_windows`, two seconds.
const MARGIN: u64 = 2 * 10_000_000;

/// In a driven build, `KIRI_REST=6,4` makes them seconds: how long idle on the table, and off it.
fn driven() -> Option<[Duration; 2]> {
    let said = std::env::var("KIRI_REST").ok().filter(|_| cfg!(feature = "manejo"))?;
    let (on, off) = said.split_once(',')?;
    Some([Duration::from_secs(on.parse().ok()?), Duration::from_secs(off.parse().ok()?)])
}

/// How long Taller's clock waits between one look and the next.
pub fn looks_every() -> Duration {
    driven().map_or(LOOKS, |_| Duration::from_secs(1))
}

fn wait(on_the_table: bool) -> Duration {
    let [on, off] = driven().unwrap_or([ON_THE_TABLE, OFF_THE_TABLE]);
    if on_the_table { on } else { off }
}

/// What a look at a chat finds. Any of these keeps its AI open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Facts {
    /// A turn is on, or it goes on by itself.
    working: bool,
    /// A permission or a question waits.
    asking: bool,
    /// Commands left in the background, helpers at work, or one given up on that may still be at it.
    behind: bool,
    /// Something written has not been sent or read yet.
    waiting: bool,
    /// Its files, what was said or its AI's program are being moved about.
    moving: bool,
    /// Its context is being refreshed, or it has stopped for that.
    refreshing: bool,
    /// `/away` is on, or it waits for the plan's limit to reset.
    away: bool,
    /// Followed or used from a phone, or open in another program.
    elsewhere: bool,
    /// Something was allowed "always" that only the engine that is open knows.
    allowed: bool,
    /// Another engine would not take the conversation up exactly where it is.
    lost: bool,
}

impl Facts {
    fn keeps_it_open(self) -> bool {
        self != Self::default()
    }
}

/// The count towards it, for one chat.
#[derive(Default)]
pub(super) struct Rest {
    /// Since when nothing has happened, as far as the looks and what is heard can tell.
    since: Option<Instant>,
    /// What was in the box at the last look.
    boxed: u64,
    /// A helper of the engine that is open is no longer waited for: it may still be at work inside it.
    gave_up: bool,
    /// Its AI was closed for being idle and no other has been opened since: what its processes held then, if Windows
    /// said.
    closed: Option<Option<Held>>,
}

impl Rest {
    /// Something has happened: the count starts again.
    pub fn stirs(&mut self) {
        self.since = None;
    }

    /// Another engine is open: nothing of the one before counts.
    pub fn new_engine(&mut self) {
        (self.since, self.gave_up, self.closed) = (None, false, None);
    }

    pub fn gives_up_on_a_helper(&mut self) {
        self.gave_up = true;
    }

    /// One look. Whether it has been idle for `wait` by now.
    fn looks(&mut self, facts: Facts, boxed: u64, now: Instant, wait: Duration) -> bool {
        // A draft that stays as it is does not keep it open; one that is being written does.
        if std::mem::replace(&mut self.boxed, boxed) != boxed || facts.keeps_it_open() {
            self.stirs();
        }
        !facts.keeps_it_open() && now.duration_since(*self.since.get_or_insert(now)) >= wait
    }
}

/// Whether hearing this from the engine means something is going on. What it only says of itself does not.
pub(super) fn stirs(event: &Suceso) -> bool {
    !matches!(
        event,
        Suceso::Lista(_)
            | Suceso::Limites(_)
            | Suceso::Lleno(_)
            | Suceso::Cache(_)
            | Suceso::Tools(_)
            | Suceso::Modelo(_)
            | Suceso::Esfuerzo(_)
            | Suceso::Suggestion(_)
            | Suceso::Conexiones(_)
            | Suceso::Movil(_)
    )
}

/// The console Windows puts beside a program that has no window.
fn is_console(one: &Running) -> bool {
    one.name.eq_ignore_ascii_case("conhost.exe")
}

/// What OpenCode keeps the terminals of its AI in: it says nothing of what goes on in them.
fn is_terminal_daemon(one: &Running) -> bool {
    one.name.to_ascii_lowercase().starts_with("opencode-pty")
}

/// Whether it runs the program of one that was there before the AI ran anything, and only the engine runs that program:
/// as Claude's searches, which are Claude itself. A shell or a runtime may be running anything.
fn is_the_engine_again(one: &Running, all: &[Running], first_tool: u64) -> bool {
    const RUNS_ANYTHING: [&str; 8] =
        ["cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe", "sh.exe", "node.exe", "bun.exe", "python.exe"];
    let anything = RUNS_ANYTHING.iter().any(|name| one.name.eq_ignore_ascii_case(name));
    !anything
        && one.path.is_some()
        && all.iter().any(|parent| {
            parent.pid == one.parent
                && parent.path == one.path
                && parent.born <= one.born
                && parent.born.saturating_add(MARGIN) < first_tool
        })
}

/// Whether it belongs to one of the tools Claude opens by itself on starting: they are there from the first second, but
/// what they open in turn (`npx` and the like) takes a few more, and the AI may have begun to work by then.
fn is_of_a_tool_there_from_the_start(one: &Running, all: &[Running], first_tool: u64) -> bool {
    /// How long one of those takes to have all of its own open. Seen on 2026-12-31: five seconds.
    const OPENS_ITS_OWN: u64 = 20 * 10_000_000;
    let mut top = one;
    // Up to the one Claude itself opened. Nothing goes round: each one is at least as old as the one below.
    for _ in 0..all.len() {
        let Some(parent) = all.iter().find(|parent| parent.pid == top.parent && parent.born <= top.born) else { return false };
        if parent.name.eq_ignore_ascii_case("claude.exe") {
            return top.pid != one.pid
                && !top.name.eq_ignore_ascii_case("claude.exe")
                && top.born.saturating_add(MARGIN) < first_tool
                && one.born <= top.born.saturating_add(OPENS_ITS_OWN);
        }
        top = parent;
    }
    false
}

/// Whether among the processes of an engine there may be something its AI left running, which closing it would end.
/// Nothing the AI runs is older than `first_tool`, when the first thing it ran was announced; without one it has run
/// nothing. Left aside: the consoles, OpenCode's terminal daemon while it has nothing in it, and the engine's own program
/// run again with nothing below it.
pub fn may_have_left_running(all: &[Running], first_tool: Option<u64>) -> bool {
    all.iter().filter(|one| !is_console(one)).any(|one| {
        let busy = all.iter().any(|other| other.parent == one.pid && other.born >= one.born && !is_console(other));
        if is_terminal_daemon(one) {
            // Whatever its age: what another AI ran may be in there too.
            return busy;
        }
        first_tool.is_some_and(|first| {
            one.born.saturating_add(MARGIN) >= first
                && !is_of_a_tool_there_from_the_start(one, all, first)
                && (busy || !is_the_engine_again(one, all, first))
        })
    })
}

impl Conversacion {
    /// Whether there is an AI open, which could be closed.
    pub fn has_engine(&self) -> bool {
        self.motor.is_some()
    }

    /// Whether it is hibernating: its AI was closed for being idle, not one that was never opened. Inside, what that
    /// gave back, if Windows said.
    pub fn hibernated(&self) -> Option<Option<Held>> {
        self.rest.closed.clone()
    }

    /// The shared program its open AI runs in, if it runs in one.
    pub fn shared_program(&self) -> Option<Program> {
        self.motor.as_ref().and_then(Motor::program)
    }

    /// A look of Taller's clock. Its AI is closed if the chat has been idle long enough, which is longer on the table.
    /// The chat stays as it is: what says it hibernates, in the header and the rail, is Taller's to draw.
    pub fn looks_for_rest(&mut self, on_the_table: bool, on_the_phone: bool, cx: &mut Context<Self>) {
        if self.motor.is_none() {
            return;
        }
        let facts = self.rest_facts(on_the_phone, cx);
        let boxed = self.what_the_box_holds(cx);
        if !self.rest.looks(facts, boxed, Instant::now(), wait(on_the_table)) {
            return;
        }
        // Only now are its programs looked at. With something there, it is looked at again after as long.
        let left = self.motor.as_ref().is_none_or(|motor| {
            motor.running().is_none_or(|all| may_have_left_running(&all, motor.first_tool()))
        });
        // Nor where opening it again would stop to ask whether the folder is trusted.
        if left || !crate::trust::asks(&self.hilo.proyecto).is_empty() {
            return self.rest.stirs();
        }
        self.closes_while_idle();
    }

    fn rest_facts(&self, on_the_phone: bool, cx: &App) -> Facts {
        // Most of it is what also keeps the context from being refreshed.
        let now = self.moment(cx);
        Facts {
            working: now.working,
            asking: now.asking,
            behind: self.has_behind() || now.helpers || self.rest.gave_up,
            waiting: now.waiting,
            moving: now.moving || self.restoring,
            refreshing: self.refresh.is_under_way() || now.on_request,
            away: now.away || self.limit.waits(),
            elsewhere: now.elsewhere || on_the_phone,
            allowed: self.refresh.has_allowed_for_the_session(),
            lost: !self.can_be_taken_up(),
        }
    }

    fn what_the_box_holds(&self, cx: &App) -> u64 {
        let mut hash = DefaultHasher::new();
        self.entrada.read(cx).value().hash(&mut hash);
        self.adjuntos.len().hash(&mut hash);
        hash.finish()
    }

    /// A session with nothing said in it, of one that is not Claude, which has none until then: taking it up again may
    /// fail, and a new one is the same.
    fn has_an_empty_session(&self) -> bool {
        self.hilo.ia != Ia::Claude && self.hilo.mensajes == 0 && !self.charla.se_ha_hablado()
    }

    /// Whether the next engine finds the conversation exactly where this one leaves it.
    fn can_be_taken_up(&self) -> bool {
        // Gone back to a point with nothing said since: each opening would start yet another session from there.
        if self.hilo.corte.is_some() {
            return false;
        }
        match self.hilo.retoma() {
            None => !self.charla.se_ha_hablado(),
            Some(_) if self.hilo.ia == Ia::Claude || self.has_an_empty_session() => true,
            // Refreshed with nothing said yet, or one that cannot take up a session.
            Some(_) => self.charla.se_ha_hablado() && self.motor.as_ref().is_some_and(Motor::resumes),
        }
    }

    fn closes_while_idle(&mut self) {
        if self.has_an_empty_session() {
            self.hilo.sesion = None;
        }
        // How the last turn ended still holds: the question whether to refresh the context goes by it.
        let ended_well = self.refresh.ended_well();
        // Looked at while its programs are still there. Whatever it answers, or nothing, it is closed all the same.
        let held = self.motor.as_ref().and_then(Motor::holds);
        self.suelta_el_motor();
        self.rest.closed = Some(held);
        self.refresh.keeps_how_it_ended(ended_well);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{Facts, Rest, looks_every, may_have_left_running, stirs, wait};
    use crate::motor::{Held, Suceso};
    use crate::sistema::Running;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn it_rests_after_ten_minutes_on_the_table_and_three_off_it() {
        assert_eq!((wait(true), wait(false), looks_every()), (10 * MINUTE, 3 * MINUTE, Duration::from_secs(30)));
    }

    #[test]
    fn each_thing_going_on_keeps_it_open_however_long() {
        let none = Facts::default();
        let kept = [
            Facts { working: true, ..none },
            Facts { asking: true, ..none },
            Facts { behind: true, ..none },
            Facts { waiting: true, ..none },
            Facts { moving: true, ..none },
            Facts { refreshing: true, ..none },
            Facts { away: true, ..none },
            Facts { elsewhere: true, ..none },
            Facts { allowed: true, ..none },
            Facts { lost: true, ..none },
        ];
        let start = Instant::now();
        for facts in kept {
            let mut rest = Rest::default();
            let looks = (0..20).map(|minute| rest.looks(facts, 0, start + minute * MINUTE, 3 * MINUTE));
            assert!(looks.into_iter().all(|rests| !rests), "{facts:?}");
        }
        let mut rest = Rest::default();
        assert!(!rest.looks(none, 0, start, 3 * MINUTE), "the count starts");
        assert!(!rest.looks(none, 0, start + 2 * MINUTE, 3 * MINUTE));
        assert!(rest.looks(none, 0, start + 3 * MINUTE, 3 * MINUTE));
    }

    /// As seen with the real Claude, opened by its `.cmd`: `npx` is there at once, and what it runs five seconds later.
    #[test]
    fn what_a_tool_from_the_start_opens_late_is_not_left_by_the_ai() {
        const SECOND: u64 = 10_000_000;
        let one = |pid: u32, parent: u32, at: u64, name: &str| Running {
            pid,
            parent,
            born: 1000 * SECOND + at * SECOND / 10,
            name: name.into(),
            path: Some(PathBuf::from("C:/x").join(name)),
        };
        let engine = [
            one(1, 0, 0, "cmd.exe"),
            one(2, 1, 1, "claude.exe"),
            one(3, 2, 7, "cmd.exe"),
            one(4, 3, 11, "node.exe"),
            one(5, 4, 55, "cmd.exe"),
            one(6, 5, 55, "node.exe"),
        ];
        // It begins to work at four seconds, before the last two are there.
        let first = Some(1004 * SECOND);
        let with = |more: Running| engine.iter().cloned().chain([more]).collect::<Vec<_>>();
        assert!(!may_have_left_running(&engine, first));
        assert!(may_have_left_running(&with(one(9, 2, 55, "node.exe")), first), "opened by Claude itself");
        assert!(may_have_left_running(&with(one(9, 2, 55, "bash.exe")), first), "a shell of the AI");
        assert!(may_have_left_running(&with(one(9, 77, 55, "node.exe")), first), "nobody knows whose it is");
        assert!(may_have_left_running(&with(one(9, 6, 600, "chrome.exe")), first), "what a tool opened much later");
        // With another AI they are told apart as before.
        let other: Vec<_> = engine.iter().cloned().map(|mut one| {
            one.name = one.name.replace("claude", "opencode");
            one
        }).collect();
        assert!(may_have_left_running(&other, first));
    }

    #[test]
    fn any_break_starts_the_count_again() {
        let (quiet, busy) = (Facts::default(), Facts { working: true, ..Facts::default() });
        let start = Instant::now();
        let at = |minute: u32| start + minute * MINUTE;
        let wait = 3 * MINUTE;
        // What it was doing at one look, what is heard between two, and a box that changes.
        let mut rest = Rest::default();
        rest.looks(quiet, 0, at(0), wait);
        rest.looks(busy, 0, at(2), wait);
        assert!(!rest.looks(quiet, 0, at(3), wait));
        assert!(!rest.looks(quiet, 0, at(5), wait));
        assert!(rest.looks(quiet, 0, at(6), wait));
        rest.stirs();
        assert!(!rest.looks(quiet, 0, at(7), wait));
        assert!(!rest.looks(quiet, 8, at(10), wait), "something written");
        assert!(!rest.looks(quiet, 9, at(13), wait), "and more");
        // A draft that stays the same does not keep it open.
        assert!(rest.looks(quiet, 9, at(16), wait));
    }

    #[test]
    fn what_it_gave_back_is_counted_only_until_it_wakes() {
        let held = Some(Some(Held { bytes: 5, program: None }));
        let mut rest = Rest { closed: held.clone(), ..Rest::default() };
        rest.stirs();
        assert_eq!(rest.closed, held, "the count starting again opens no AI");
        rest.new_engine();
        assert_eq!(rest.closed, None);
    }

    #[test]
    fn another_engine_counts_from_nothing() {
        let mut rest = Rest::default();
        rest.gives_up_on_a_helper();
        let start = Instant::now();
        rest.looks(Facts::default(), 0, start, MINUTE);
        rest.new_engine();
        assert!(!rest.gave_up);
        assert!(!rest.looks(Facts::default(), 0, start + 5 * MINUTE, MINUTE));
    }

    #[test]
    fn what_an_engine_says_of_itself_is_not_something_going_on() {
        assert!(!stirs(&Suceso::Limites(vec![])));
        assert!(!stirs(&Suceso::Modelo("m".into())));
        assert!(!stirs(&Suceso::Suggestion("go on".into())));
        assert!(stirs(&Suceso::Empieza));
        assert!(stirs(&Suceso::ByItself(false)));
        assert!(stirs(&Suceso::FinTurno { error: None }));
    }

    /// The first tool was announced at this second.
    const FIRST: u64 = 100 * 10_000_000;

    fn program(pid: u32, parent: u32, born: u64, path: &str) -> Running {
        let path = PathBuf::from(path);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        Running { pid, parent, born: born * 10_000_000, name, path: Some(path) }
    }

    fn console(pid: u32, parent: u32, born: u64) -> Running {
        program(pid, parent, born, "C:/Windows/System32/conhost.exe")
    }

    /// Claude as it runs on a real computer, with its servers: all of it there before its first tool.
    fn claude() -> Vec<Running> {
        vec![
            program(1, 0, 10, "C:/Windows/System32/cmd.exe"),
            console(2, 1, 10),
            program(3, 1, 10, "C:/npm/claude.exe"),
            program(4, 3, 11, "C:/Windows/System32/cmd.exe"),
            program(5, 4, 11, "C:/node/node.exe"),
            program(6, 5, 13, "C:/Windows/System32/cmd.exe"),
            program(7, 6, 13, "C:/node/node.exe"),
            program(8, 3, 11, "C:/tools/scrapling-mcp.exe"),
        ]
    }

    /// OpenCode, with a server of its own and its terminal daemon.
    fn opencode() -> Vec<Running> {
        vec![
            program(1, 0, 10, "C:/Windows/System32/cmd.exe"),
            console(2, 1, 10),
            program(3, 1, 10, "C:/npm/opencode.exe"),
            program(4, 3, 11, "C:/npm/opencode.exe"),
            program(5, 4, 12, "C:/tools/StudioMCP.exe"),
            program(6, 4, 150, "C:/cache/opencode-pty.exe"),
        ]
    }

    fn with(mut all: Vec<Running>, more: impl IntoIterator<Item = Running>) -> Vec<Running> {
        all.extend(more);
        all
    }

    #[test]
    fn an_engine_with_only_what_it_started_with_has_left_nothing() {
        for all in [claude(), opencode()] {
            assert!(!may_have_left_running(&all, Some(FIRST)), "{all:?}");
            assert!(!may_have_left_running(&all, None), "{all:?}");
        }
        // Consoles, and Claude searching with itself, after it has run things.
        let searching = program(20, 3, 120, "C:/npm/claude.exe");
        assert!(!may_have_left_running(&with(claude(), [console(21, 3, 130), searching]), Some(FIRST)));
        // The daemon with a console and nothing else in it, however late it came.
        assert!(!may_have_left_running(&with(opencode(), [console(22, 6, 160)]), Some(FIRST)));
    }

    #[test]
    fn what_came_after_the_first_tool_keeps_it_open() {
        let shell = "C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe";
        let cases = [
            // A command still running.
            with(claude(), [program(20, 3, 120, "C:/git/bash.exe")]),
            // What a command left, its shell gone.
            with(claude(), [program(21, 99, 120, "C:/node/node.exe")]),
            // A server one of its own servers opened later, with the same program.
            with(claude(), [program(22, 5, 120, "C:/node/node.exe")]),
            // The engine's program run again by a shell, or with something below it.
            with(claude(), [program(23, 4, 120, "C:/npm/claude.exe")]),
            with(claude(), [program(24, 3, 120, "C:/npm/claude.exe"), program(25, 24, 121, "C:/git/git.exe")]),
            // A new shell of the engine's: it may be in it.
            with(claude(), [program(26, 3, 120, shell)]),
            // Born as the news of the tool was on its way.
            with(claude(), [program(27, 3, 99, shell)]),
            // Windows does not say when.
            with(claude(), [Running { born: u64::MAX, path: None, ..program(28, 3, 0, "C:/x/server.exe") }]),
        ];
        for all in cases {
            assert!(may_have_left_running(&all, Some(FIRST)), "{:?}", all.last());
        }
    }

    #[test]
    fn what_is_in_opencodes_terminals_keeps_it_open_whenever_it_started() {
        // There since before the first tool, with a server in it.
        let mut server = opencode();
        server[5] = program(6, 4, 12, "C:/cache/opencode-pty.exe");
        server.extend([program(30, 6, 40, "C:/Windows/System32/cmd.exe"), console(31, 6, 40)]);
        // Also with no tool of this engine's own: it may be another's.
        assert!(may_have_left_running(&server, None));
        assert!(may_have_left_running(&server, Some(FIRST)));
    }

    #[test]
    fn a_number_given_again_is_not_a_child() {
        // It says 6 opened it, but it is older than the daemon that is 6 now.
        let old = program(30, 6, 12, "C:/tools/other.exe");
        assert!(!may_have_left_running(&with(opencode(), [old]), Some(FIRST)));
    }
}
