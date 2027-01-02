//! One program for several chats. OpenCode serves many conversations from one process, each with its own folder, and
//! each of its processes is two programs and most of a gigabyte: so chats that would open it exactly the same sit in
//! one. Here is who sits where, and the program; `shared/route.rs` carries the lines. A chat does not know whether it
//! shares.
//!
//! What keeps a chat out, or out of a particular one, all of it from what OpenCode 2.6.7 does
//! (`pruebas/opencode-shared.mjs` looks whether it still does):
//! - Anything different in program, arguments or environment; held for `/away`; in a copy of the project (its port).
//! - Its MCP servers, and so kiri's memory with the chat's number, are one set for each folder, where a later session's
//!   replace an earlier one's under the same name. A process has one chat for each folder, and none inside another's.
//! - What it watches in a folder keeps Windows from renaming that folder until the process ends. `.git/HEAD` is left
//!   unwatched (`watcher.ignore`); a folder with the other things it watches gets a process to itself.
//! - `session/close` stops nothing a session has left running. It is closed here as the chat goes, unless it was the
//!   last, whose going ends the process and all of it. Each command says whose it is (`OPENCODE_SESSION_ID`), wherever
//!   it works; what says nobody's, as a server, is of the folder it works in. In doubt it is left, to go with the process.

mod route;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use self::route::{Act, Chat, Router};
use super::Arranque;
use crate::claves::Entorno;
use crate::sistema::{self, Atadura, Running};

/// What OpenCode watches inside a folder besides `.git/HEAD`, and there is no setting to have it not.
const WATCHED: [&str; 3] = [".opencode", ".claude/skills", ".agents/skills"];
/// A project's own config, and what in it names other files, which are then watched too.
const CONFIGS: [&str; 2] = ["opencode.json", "opencode.jsonc"];
const NAMES_FILES: [&str; 5] = ["\"instructions\"", "\"skills\"", "\"plugin\"", "\"plugins\"", "\"references\""];
/// How long after closing something in a folder a process is not given that folder again: OpenCode takes a moment to see
/// that a server of its own has gone, and until then hands the dead one to a new session.
const NOT_AGAIN_FOR: Duration = Duration::from_secs(2);
/// When a folder is looked at once more: a turn being stopped may have started something just then.
const LOOKS_AGAIN: Duration = Duration::from_secs(1);
const CONFIG: &str = "OPENCODE_CONFIG_CONTENT";
/// OpenCode 2.6.7 puts the session in the environment of every command it runs, also one from code mode, and a helper's
/// has the helper's session.
const SESSION: &str = "OPENCODE_SESSION_ID";

/// What a chat that may share says of itself.
pub struct Wants {
    /// What tells it from another chat in the same folder: what its memory is opened with, which carries its number.
    pub chat: Vec<String>,
    /// The conversation it takes up, if one.
    pub takes_up: Option<String>,
}

/// What a chat hears where it sits.
pub enum Heard {
    Line(Value),
    /// The program has ended, and if with an error, what it said.
    Ended(Option<String>),
}

static POOL: Mutex<Vec<Arc<Process>>> = Mutex::new(Vec::new());
static CHATS: AtomicU32 = AtomicU32::new(1);

/// A program with chats in it. Locks are taken in this order: where a chat sits, the pool, a process's state.
struct Process {
    /// What a chat has to have alike to sit here. `None`: it is one chat's alone.
    key: Option<Arc<Key>>,
    out: mpsc::Sender<Option<Value>>,
    child: Mutex<Child>,
    knot: Atadura,
    pid: u32,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    router: Router,
    chats: HashMap<Chat, Member>,
    /// Folders where something has just been closed, and when.
    swept: Vec<(String, Instant)>,
    /// The folders of those that left while their session was being opened.
    left: HashMap<Chat, String>,
    /// The first thing run by any of those that have gone, as `sistema::now_as_windows` counts.
    ran_since: Option<u64>,
    /// Nobody else sits down here.
    over: bool,
}

struct Member {
    at: Weak<At>,
    folder: String,
    chat: Vec<String>,
    hears: mpsc::Sender<Heard>,
}

/// Where one chat sits. It may be moved to a process of its own while it is opening.
struct At {
    number: Chat,
    process: Mutex<Arc<Process>>,
    arranque: Arranque,
}

/// A chat's place in a program.
#[derive(Clone)]
pub struct Seat(Arc<At>);

/// All that has to be alike for two chats to share. It holds their keys, to be compared and never written out: it has no
/// way to be printed.
#[derive(PartialEq)]
struct Key {
    program: PathBuf,
    /// Its size and date: once it is updated, those who open go to the new one.
    changed: (u64, SystemTime),
    args: Vec<String>,
    env: Vec<(&'static str, &'static str)>,
    paga: Entorno,
}

impl Key {
    fn of(arranque: &Arranque) -> Option<Self> {
        let file = std::fs::metadata(&arranque.programa).ok()?;
        Some(Self {
            program: arranque.programa.clone(),
            changed: (file.len(), file.modified().ok()?),
            args: arranque.argumentos.clone(),
            env: arranque.entorno.clone(),
            paga: arranque.paga.clone(),
        })
    }
}

/// Which shared program: two are the same if a chat of one could have sat in the other. It can only be compared, as
/// what it is made of has the keys in it.
#[derive(Clone, PartialEq)]
pub struct Program(Arc<Key>);

impl std::fmt::Debug for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

/// A seat for that chat, in a process others are in or in a new one that others may join. `None`: it is to have a
/// process of its own, as a chat that does not share.
pub fn sit(arranque: &Arranque, wants: Wants) -> Option<(Seat, mpsc::Receiver<Heard>)> {
    // In a copy of the project it has a port of its own, so it would share with nobody.
    if crate::copias::port::of(&arranque.carpeta).is_some() {
        return None;
    }
    let neutral = neutral()?;
    let folder = named(&arranque.carpeta)?;
    if overlaps(&folder, &named(&neutral)?) || watched(&arranque.carpeta) {
        return None;
    }
    let (key, config) = (Key::of(arranque)?, config(arranque)?);
    let number = CHATS.fetch_add(1, Ordering::Relaxed);
    let (hears, heard) = mpsc::channel();
    // Held until it is seated: two that open at once end in one, and nobody sits down in one the last is leaving.
    let mut pool = POOL.lock().unwrap();
    let free = pool.iter().find(|one| one.key.as_deref() == Some(&key) && one.state.lock().unwrap().takes(&folder, &wants));
    let process = match free.cloned() {
        Some(process) => process,
        None => {
            let process = Process::opens(arranque, Some((key, neutral, config))).ok()?;
            pool.push(process.clone());
            process
        }
    };
    let at = Arc::new(At { number, process: Mutex::new(process.clone()), arranque: arranque.clone() });
    let member = Member { at: Arc::downgrade(&at), folder, chat: wants.chat, hears };
    process.state.lock().unwrap().seats(number, member);
    Some((Seat(at), heard))
}

impl State {
    /// Whether that chat may sit down here.
    fn takes(&self, folder: &str, wants: &Wants) -> bool {
        // The same chat may be there already: a fresh session is opened before the one before is closed.
        !self.over
            && self.chats.values().all(|one| !overlaps(&one.folder, folder) || one.folder == folder && one.chat == wants.chat)
            && !self.swept.iter().any(|(one, when)| when.elapsed() < NOT_AGAIN_FOR && overlaps(one, folder))
            && !wants.takes_up.as_deref().is_some_and(|session| self.router.holds(session))
    }

    fn seats(&mut self, number: Chat, member: Member) {
        self.router.sits(number);
        self.chats.insert(number, member);
    }
}

impl Seat {
    /// A line from the chat.
    pub fn say(&self, line: Value) {
        let at = &self.0;
        let (process, acts) = {
            // Held while the line is taken in, so that it is not moved out in between.
            let process = at.process.lock().unwrap();
            let acts = process.state.lock().unwrap().router.from_chat(at.number, line);
            (process.clone(), acts)
        };
        process.does(acts);
    }

    /// The same, for what writes to a program's input: a line at a time.
    pub fn says(&self) -> Says {
        Says { seat: self.clone(), rest: vec![] }
    }

    /// The chat closes, `ran_since` being when it first ran something. The process goes with the last one; while others
    /// are in it, only what was this one's is closed.
    pub fn leaves(&self, ran_since: Option<u64>) {
        let at = &self.0;
        // Held to the end: it is not moved while it goes.
        let held = at.process.lock().unwrap();
        let process = held.clone();
        let mut pool = POOL.lock().unwrap();
        let (opening, sessions, acts) = {
            let mut state = process.state.lock().unwrap();
            let (opening, sessions) = (state.router.opening(at.number), state.router.sessions_of(at.number));
            (opening, sessions, state.router.leaves(at.number))
        };
        for act in acts {
            if let Act::Program(line) = act {
                process.out.send(Some(line)).ok();
            }
        }
        let Some(member) = process.takes_out(&mut pool, at.number) else { return };
        let mut state = process.state.lock().unwrap();
        state.ran_since = state.ran_since.into_iter().chain(ran_since).min();
        if state.chats.is_empty() {
            return;
        }
        let gone = Gone { folder: member.folder, sessions };
        if opening {
            state.left.insert(at.number, gone.folder.clone());
        }
        process.sweeps(&mut state, &gone);
        drop(state);
        std::thread::spawn(move || {
            std::thread::sleep(LOOKS_AGAIN);
            process.sweeps(&mut process.state.lock().unwrap(), &gone);
        });
    }

    /// When the first thing was run that closing this chat may end. Alone in its process, that of any chat that has been
    /// there, as what they left goes with it.
    pub fn first_tool(&self, own: Option<u64>) -> Option<u64> {
        let process = self.0.process.lock().unwrap().clone();
        let state = process.state.lock().unwrap();
        match state.chats.len() {
            0 | 1 => own.into_iter().chain(state.ran_since).min(),
            _ => own,
        }
    }

    /// Every process that really ends if this chat closes, for adding up what that gives back. Alone in its program,
    /// the whole of it, its servers too, and which program that is if others could have sat in it. With others, only what
    /// `sweeps` will close: not what cannot be told.
    pub fn ends(&self) -> Option<(Vec<Running>, Option<Program>)> {
        let process = self.0.process.lock().unwrap().clone();
        if process.state.lock().unwrap().chats.len() <= 1 {
            let all = sistema::running(&process.knot, process.pid)?;
            return Some((all, process.key.clone().map(Program)));
        }
        let all = process.seen()?;
        let state = process.state.lock().unwrap();
        let mine = state.chats.get(&self.0.number)?;
        let others = state.chats.iter().filter(|(number, _)| **number != self.0.number);
        let sessions = state.router.sessions_of(self.0.number);
        let others = others.map(|(_, one)| one.folder.as_str()).collect();
        let going = Going { sessions: &sessions, folder: &mine.folder, others };
        let ends = reached(&all, process.pid).into_iter().filter(|one| goes_with(&all, one, &going));
        Some((ends.map(|one| one.running.clone()).collect(), None))
    }

    /// The shared program it sits in, if it sits in one.
    pub fn program(&self) -> Option<Program> {
        self.0.process.lock().unwrap().key.clone().map(Program)
    }

    /// What closing this chat may end (`may_end`). `own` is when it first ran something.
    pub fn running(&self, own: Option<u64>) -> Option<Vec<Running>> {
        let process = self.0.process.lock().unwrap().clone();
        let all = process.seen()?;
        let state = process.state.lock().unwrap();
        let Some(mine) = state.chats.get(&self.0.number) else {
            return Some(all.into_iter().map(|one| one.running).collect());
        };
        let others = state.chats.iter().filter(|(number, _)| **number != self.0.number);
        let sessions = state.router.sessions_of(self.0.number);
        let others = others.map(|(_, one)| one.folder.as_str()).collect();
        let going = Going { sessions: &sessions, folder: &mine.folder, others };
        Some(may_end(&all, &going, own).into_iter().map(|one| one.running.clone()).collect())
    }

    /// The number of the program it sits in.
    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.0.process.lock().unwrap().pid
    }
}

/// What a chat writes, taken as a program's input would take it.
pub struct Says {
    seat: Seat,
    rest: Vec<u8>,
}

impl Write for Says {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.rest.extend_from_slice(bytes);
        while let Some(end) = self.rest.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.rest.drain(..=end).collect();
            if let Ok(line) = serde_json::from_slice(&line) {
                self.seat.say(line);
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Process {
    /// `shared` is what makes it one to share: what its chats have alike, the folder it works in and its config. `None`
    /// opens it as a chat's own always is.
    fn opens(arranque: &Arranque, shared: Option<(Key, PathBuf, String)>) -> std::io::Result<Arc<Self>> {
        let mut order = super::order(arranque);
        // Not one that kiri was opened with: it would make everything that session's.
        order.env_remove(SESSION);
        let key = shared.map(|(key, neutral, config)| {
            // Not in a project's folder, which it would hold.
            order.current_dir(neutral).env(CONFIG, config);
            Arc::new(key)
        });
        let (mut child, knot) = sistema::abre_atado(&mut order)?;
        let mut input = child.stdin.take().expect("piped");
        let output = child.stdout.take().expect("piped");
        let last_words = super::last_words(child.stderr.take().expect("piped"))?;
        let (out, to_write) = mpsc::channel::<Option<Value>>();
        let pid = child.id();
        let router = if key.is_some() { Router::default() } else { Router::of_one() };
        let state = Mutex::new(State { router, ..State::default() });
        let process = Arc::new(Self { key, out, child: Mutex::new(child), knot, pid, state });
        std::thread::Builder::new().name("shared-writes".into()).spawn(move || {
            while let Ok(Some(line)) = to_write.recv() {
                if writeln!(input, "{line}").and_then(|()| input.flush()).is_err() {
                    return;
                }
            }
        })?;
        let hearing = process.clone();
        std::thread::Builder::new().name("shared-hears".into()).spawn(move || {
            // Nobody is waited for here: what a chat has not taken yet waits for it, and the others are heard.
            for line in super::lineas(output) {
                if let Ok(line) = serde_json::from_str(&line) {
                    let acts = hearing.state.lock().unwrap().router.from_program(line);
                    hearing.does(acts);
                }
            }
            let words = last_words();
            hearing.has_ended(super::why_closed(Some(&hearing.child), words));
        })?;
        Ok(process)
    }

    /// What the lines have made happen.
    fn does(self: &Arc<Self>, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Program(line) => drop(self.out.send(Some(line))),
                Act::Chat(chat, line) => self.tells(chat, Heard::Line(line)),
                Act::Retire => self.state.lock().unwrap().over = true,
                Act::Late(chat) => {
                    let mut state = self.state.lock().unwrap();
                    if let Some(folder) = state.left.remove(&chat) {
                        // Nothing has been run in it: only its servers can be there.
                        self.sweeps(&mut state, &Gone { folder, sessions: vec![] });
                    }
                }
                Act::Alone(chat) => self.moves_out(chat),
            }
        }
    }

    fn tells(&self, chat: Chat, heard: Heard) {
        if let Some(member) = self.state.lock().unwrap().chats.get(&chat) {
            member.hears.send(heard).ok();
        }
    }

    /// It did not open here for that chat: it gets a process of its own, and says again what it had said.
    fn moves_out(self: &Arc<Self>, chat: Chat) {
        let Some(at) = self.state.lock().unwrap().chats.get(&chat).and_then(|member| member.at.upgrade()) else { return };
        // Opened before anything is held: whoever drops a chat waits for its place, and a program takes a moment to start.
        let own = Self::opens(&at.arranque, None);
        // Held until it has said it all again: nothing of its gets in between.
        let mut process = at.process.lock().unwrap();
        let mut pool = POOL.lock().unwrap();
        let said = self.state.lock().unwrap().router.takes(chat);
        let Some(member) = self.takes_out(&mut pool, chat) else {
            // It has left meanwhile.
            if let Ok(own) = own {
                own.closes();
            }
            return;
        };
        drop(pool);
        let own = match own {
            Ok(own) => own,
            Err(error) => return drop(member.hears.send(Heard::Ended(Some(error.to_string())))),
        };
        own.state.lock().unwrap().seats(chat, member);
        for line in said {
            let acts = own.state.lock().unwrap().router.from_chat(chat, line);
            own.does(acts);
        }
        *process = own;
    }

    /// Removes a chat. With nobody left, the process is done with.
    fn takes_out(self: &Arc<Self>, pool: &mut Vec<Arc<Self>>, chat: Chat) -> Option<Member> {
        let mut state = self.state.lock().unwrap();
        let member = state.chats.remove(&chat)?;
        if state.chats.is_empty() {
            state.over = true;
            pool.retain(|one| !Arc::ptr_eq(one, self));
            self.closes();
        }
        Some(member)
    }

    /// Without input it ends by itself. If it does not, it is closed with all it has opened.
    fn closes(self: &Arc<Self>) {
        self.out.send(None).ok();
        let process = self.clone();
        std::thread::spawn(move || {
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(100));
                if matches!(process.child.try_lock().map(|mut child| child.try_wait()), Ok(Ok(Some(_)))) {
                    return;
                }
            }
            process.knot.corta();
        });
    }

    /// The program has ended. Those whose session was open are told; the others try with one of their own.
    fn has_ended(self: &Arc<Self>, why: Option<String>) {
        let (open, opening) = {
            let mut pool = POOL.lock().unwrap();
            pool.retain(|one| !Arc::ptr_eq(one, self));
            let mut state = self.state.lock().unwrap();
            state.over = true;
            state.router.dies()
        };
        for chat in opening {
            match self.key {
                Some(_) => self.moves_out(chat),
                None => self.tells(chat, Heard::Ended(why.clone())),
            }
        }
        for chat in open {
            self.tells(chat, Heard::Ended(why.clone()));
        }
        self.state.lock().unwrap().chats.clear();
    }

    /// Closes what a chat that has gone left (`goes_with`). `session/close` ends none of it. What has been cut loose on
    /// purpose is left, as closing a process of its own leaves it.
    fn sweeps(&self, state: &mut State, gone: &Gone) {
        let others = state.chats.values().map(|one| one.folder.as_str()).collect();
        let going = Going { sessions: &gone.sessions, folder: &gone.folder, others };
        let Some(all) = self.seen() else { return };
        // Each by itself: what is below one may be somebody else's.
        let ends = reached(&all, self.pid).into_iter().filter(|one| goes_with(&all, one, &going));
        let mut closed = false;
        for one in ends {
            sistema::closes_if_still(one.running.pid, one.running.born);
            closed = true;
        }
        if closed {
            state.swept.retain(|(_, when)| when.elapsed() < NOT_AGAIN_FOR);
            state.swept.push((gone.folder.clone(), Instant::now()));
        }
    }

    /// Its processes, with what can be told of each. `None` if Windows does not say which they are.
    fn seen(&self) -> Option<Vec<One>> {
        let running = sistema::running(&self.knot, self.pid)?;
        let one = |running: Running| {
            let session = sistema::variable_of(running.pid, SESSION);
            let folder = sistema::works_in(running.pid).and_then(|at| named(&at));
            let name = running.name.to_ascii_lowercase();
            // The program itself, what it serves with and what it keeps terminals in. An `opencode` a command runs names
            // a session.
            let engine = running.pid == self.pid
                || name.starts_with("opencode-pty")
                || name == "opencode.exe" && session == Some(None);
            One { running, engine, session, folder }
        };
        Some(running.into_iter().map(one).collect())
    }
}

/// A chat that has gone, and what was its.
struct Gone {
    folder: String,
    sessions: Vec<String>,
}

/// A chat that goes, or may: its sessions, its folder, and the folders of those that stay.
struct Going<'a> {
    sessions: &'a [String],
    folder: &'a str,
    others: Vec<&'a str>,
}

/// One process of a shared program, and what is known of it.
struct One {
    running: Running,
    /// It is the program's own: never ended with a chat.
    engine: bool,
    /// The session its environment names, or that it names none. `None`: Windows does not say.
    session: Option<Option<String>>,
    /// Where it works, as folders are compared. `None`: Windows does not say.
    folder: Option<String>,
}

enum Whose<'a> {
    Session(&'a str),
    Nobody,
    Unknown,
}

/// Those that opened it, nearest first, as far as they are still there and are not the program's own.
fn above<'a>(all: &'a [One], one: &'a One) -> impl Iterator<Item = &'a One> {
    let up = move |here: &&'a One| {
        let (parent, born, pid) = (here.running.parent, here.running.born, here.running.pid);
        all.iter().find(|up| up.running.pid == parent && up.running.born <= born && up.running.pid != pid)
    };
    std::iter::successors(up(&one), up).take(all.len()).take_while(|up| !up.engine)
}

/// The session it is of: the one it names, or the nearest above it names.
fn whose<'a>(all: &'a [One], one: &'a One) -> Whose<'a> {
    let chain = || std::iter::once(one).chain(above(all, one));
    match chain().find_map(|here| here.session.as_ref()?.as_deref()) {
        Some(session) => Whose::Session(session),
        None if chain().any(|here| here.session.is_none()) => Whose::Unknown,
        None => Whose::Nobody,
    }
}

fn works_inside(one: &One, folder: &str) -> bool {
    one.folder.as_deref().is_some_and(|at| within(at, folder))
}

/// Whether closing that chat ends it. In doubt it does not: what is left goes with the program.
fn goes_with(all: &[One], one: &One, going: &Going) -> bool {
    if one.engine {
        return false;
    }
    match whose(all, one) {
        Whose::Session(session) => going.sessions.iter().any(|its| its == session),
        Whose::Unknown => false,
        // No command: a server, say, which is of the folder it works in, unless somebody else is there too.
        Whose::Nobody => {
            works_inside(one, going.folder)
                && !going.others.iter().any(|other| overlaps(going.folder, other))
                && !above(all, one).any(|up| going.others.iter().any(|other| works_inside(up, other)))
        }
    }
}

/// What closing that chat may end, for whoever looks whether it can rest (`conversacion/rest.rs`). Alone in its program,
/// all of it but what its own folder had before it first ran something, which are its servers. With others, what would
/// be ended and what cannot be told.
fn may_end<'a>(all: &'a [One], going: &Going, own: Option<u64>) -> Vec<&'a One> {
    let may = |one: &&'a One| {
        if going.others.is_empty() {
            let from_the_start = own.is_none_or(|first| one.running.born < first);
            return !(matches!(whose(all, one), Whose::Nobody) && works_inside(one, going.folder) && from_the_start);
        }
        !one.engine
            && match whose(all, one) {
                Whose::Unknown => true,
                Whose::Nobody => one.folder.is_none() || goes_with(all, one, going),
                Whose::Session(_) => goes_with(all, one, going),
            }
    };
    all.iter().filter(may).collect()
}

/// Those reached from that one through parents that are still there, without it.
fn reached(all: &[One], root: u32) -> Vec<&One> {
    let mut found: Vec<&One> = all.iter().filter(|one| one.running.pid == root).collect();
    let mut next = 0;
    while let Some(parent) = found.get(next).map(|one| &one.running) {
        let its = all.iter().filter(|one| {
            let one = &one.running;
            one.parent == parent.pid && one.born >= parent.born && !found.iter().any(|known| known.running.pid == one.pid)
        });
        let its: Vec<&One> = its.collect();
        found.extend(its);
        next += 1;
    }
    found.split_off(found.len().min(1))
}

/// A folder as it is compared: where it really is, in one spelling.
fn named(folder: &Path) -> Option<String> {
    let real = std::fs::canonicalize(folder).ok()?;
    let said = real.to_str()?;
    Some(said.strip_prefix(r"\\?\").unwrap_or(said).trim_end_matches('\\').to_lowercase())
}

fn within(inner: &str, outer: &str) -> bool {
    inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn overlaps(one: &str, other: &str) -> bool {
    within(one, other) || within(other, one)
}

/// Whether OpenCode would keep something of that folder open that it cannot be told to leave.
fn watched(folder: &Path) -> bool {
    let names_files = |file: &&str| {
        std::fs::read_to_string(folder.join(file)).is_ok_and(|said| NAMES_FILES.iter().any(|key| said.contains(key)))
    };
    WATCHED.iter().any(|one| folder.join(one).exists()) || CONFIGS.iter().any(|file| names_files(&file))
}

/// The config a shared OpenCode is given: what it would be given anyway, with `.git` left unwatched. `None` if what
/// there is cannot be read, or says something else there.
fn config(arranque: &Arranque) -> Option<String> {
    let paid = arranque.paga.pon.iter().find(|(name, _)| name == CONFIG).map(|(_, value)| value.clone());
    let set = arranque.entorno.iter().find(|(name, _)| *name == CONFIG).map(|(_, value)| value.to_string());
    let base = leaving_git(paid.or(set).or_else(|| std::env::var(CONFIG).ok()))?;
    let harness = crate::motor::harness::HarnessConfig::from_saved();
    Some(harness.merge_opencode(Some(&base)))
}

fn leaving_git(given: Option<String>) -> Option<String> {
    let mut all: Value = match given.filter(|said| !said.trim().is_empty()) {
        Some(said) => serde_json::from_str(&said).ok()?,
        None => json!({}),
    };
    let watcher = all.as_object_mut()?.entry("watcher").or_insert_with(|| json!({}));
    let ignored = watcher.as_object_mut()?.entry("ignore").or_insert_with(|| json!([])).as_array_mut()?;
    if !ignored.iter().any(|one| one == ".git") {
        ignored.push(json!(".git"));
    }
    Some(all.to_string())
}

/// The folder a shared process works in: one of kiri's, so that it holds no project's.
fn neutral() -> Option<PathBuf> {
    let at = match cfg!(test) {
        true => std::env::temp_dir().join("kiri-shared-neutral"),
        false => crate::guardado::sitio().join("opencode"),
    };
    std::fs::create_dir_all(&at).ok()?;
    std::path::absolute(at).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_compared_where_they_are_and_one_inside_another_counts() {
        let folder = std::env::temp_dir().join(format!("kiri-shared-named-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Sub")).unwrap();
        let name = named(&folder).unwrap();
        assert_eq!(named(&folder.join("Sub").join("..")), Some(name.clone()));
        assert_eq!(named(Path::new(&name.to_uppercase())), Some(name.clone()));
        assert!(overlaps(&name, &named(&folder.join("sub")).unwrap()));
        assert!(overlaps(&named(&folder.join("sub")).unwrap(), &name));
        assert!(!overlaps(&name, &format!("{name}-other")));
        assert!(within(r"c:\a\b", r"c:") && !within(r"c:\ab", r"c:\a"));
        assert_eq!(named(&folder.join("gone")), None);
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn a_folder_with_what_cannot_be_left_unwatched_is_not_given_to_a_shared_one() {
        let folder = std::env::temp_dir().join(format!("kiri-shared-watched-{}", std::process::id()));
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(folder.join(".claude")).unwrap();
        std::fs::write(folder.join("opencode.json"), r#"{"permissions": [], "model": "a/b"}"#).unwrap();
        assert!(!watched(&folder));
        for made in WATCHED {
            std::fs::create_dir_all(folder.join(made)).unwrap();
            assert!(watched(&folder), "{made}");
            std::fs::remove_dir_all(folder.join(made)).unwrap();
        }
        std::fs::write(folder.join("opencode.jsonc"), "// rules\n{\"instructions\": [\"docs/rules.md\"]}").unwrap();
        assert!(watched(&folder));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn git_is_left_unwatched_beside_what_the_config_already_says() {
        let said = |given: Option<&str>| leaving_git(given.map(String::from)).map(|said| {
            serde_json::from_str::<Value>(&said).unwrap()
        });
        assert_eq!(said(None), Some(json!({"watcher": {"ignore": [".git"]}})));
        assert_eq!(said(Some("  ")), Some(json!({"watcher": {"ignore": [".git"]}})));
        assert_eq!(
            said(Some(r#"{"model": "a/b", "watcher": {"ignore": ["dist"]}}"#)),
            Some(json!({"model": "a/b", "watcher": {"ignore": ["dist", ".git"]}}))
        );
        assert_eq!(said(Some(r#"{"watcher": {"ignore": [".git"]}}"#)), Some(json!({"watcher": {"ignore": [".git"]}})));
        // Theirs, not understood, is not written over: that chat has a process of its own.
        for odd in ["// jsonc\n{}", r#"{"watcher": false}"#, r#"{"watcher": {"ignore": "dist"}}"#, "[]"] {
            assert_eq!(said(Some(odd)), None, "{odd}");
        }
    }

    fn one(pid: u32, parent: u32, born: u64, session: Option<Option<&str>>, folder: Option<&str>) -> One {
        let running = Running { pid, parent, born, name: "x.exe".into(), path: None };
        let session = session.map(|named| named.map(String::from));
        One { running, engine: false, session, folder: folder.map(String::from) }
    }

    fn pids(all: Vec<&One>) -> Vec<u32> {
        all.into_iter().map(|one| one.running.pid).collect()
    }

    #[test]
    fn what_has_been_cut_loose_is_not_among_those_under_it() {
        let plain = |pid, parent, born| one(pid, parent, born, Some(None), None);
        // 4's parent has gone; 6 says 2 opened it, and is older than the 2 there is now.
        let all = [plain(1, 0, 10), plain(2, 1, 20), plain(3, 2, 30), plain(4, 9, 30), plain(6, 2, 5)];
        assert_eq!(pids(reached(&all, 1)), [2, 3]);
        assert!(reached(&all, 77).is_empty());
    }

    /// Two chats, in `c:\a` and `c:\b`: the program (1), what keeps its terminals (2) and what it serves with (3).
    fn shared_by_two() -> Vec<One> {
        let (a, none) = (Some(Some("ses_a")), Some(None));
        let engine = |pid, parent| One { engine: true, ..one(pid, parent, 1, Some(None), None) };
        vec![
            engine(1, 0),
            engine(2, 3),
            engine(3, 1),
            // A command of a's that went into b's folder, and one opened there, with what it opened saying nothing.
            one(10, 2, 20, a, Some("c:\\a")),
            one(11, 10, 21, a, Some("c:\\b")),
            one(20, 2, 20, a, Some("c:\\b")),
            one(21, 20, 21, none, Some("c:\\b\\sub")),
            // A server left by a chat that has gone, in b's folder.
            one(30, 2, 20, Some(Some("ses_gone")), Some("c:\\b")),
            // Nothing can be read of one, and only the folder of another cannot.
            one(40, 3, 20, none, None),
            one(41, 3, 20, None, None),
            // The servers of each, and what a's opened in b's folder.
            one(50, 3, 5, none, Some("c:\\b")),
            one(51, 3, 5, none, Some("c:\\a")),
            one(60, 51, 22, none, Some("c:\\b")),
        ]
    }

    #[test]
    fn closing_a_chat_ends_its_commands_wherever_they_work_and_nobody_elses() {
        let all = shared_by_two();
        let ends = |session: &str, folder: &str, others: &[&str]| {
            let sessions = [session.to_string()];
            let going = Going { sessions: &sessions, folder, others: others.to_vec() };
            pids(all.iter().filter(|one| goes_with(&all, one, &going)).collect())
        };
        // Also into b's folder, or opened there. Not what cannot be told.
        assert_eq!(ends("ses_a", "c:\\a", &["c:\\b"]), [10, 11, 20, 21, 51]);
        // Its server, and nothing of a's though it works there: nor what a's server opened, nor what the gone one left.
        assert_eq!(ends("ses_b", "c:\\b", &["c:\\a"]), [50]);
        // The same chat twice in a folder, as at a fresh session: the servers stay.
        assert_eq!(ends("ses_b", "c:\\b", &["c:\\b"]), [] as [u32; 0]);
    }

    #[test]
    fn to_rest_counts_what_cannot_be_told_and_when_alone_what_was_left_behind() {
        let all = shared_by_two();
        let sessions = ["ses_b".to_string()];
        let with = Going { sessions: &sessions, folder: "c:\\b", others: vec!["c:\\a"] };
        // Its server, and the two of which something cannot be read.
        assert_eq!(pids(may_end(&all, &with, Some(10))), [40, 41, 50]);
        // Alone, closing it ends everything: all but what was in its folder from the start.
        let alone = Going { others: vec![], ..with };
        let left = pids(may_end(&all, &alone, Some(10)));
        assert!(left.contains(&30) && left.contains(&10) && left.contains(&60), "{left:?}");
        assert!(!left.contains(&50), "{left:?}");
        // With nothing run of its own, what others left is still there.
        assert!(pids(may_end(&all, &alone, None)).contains(&30));
    }
}

/// With the fake of `pruebas/ia-de-mentira`, which holds several conversations as OpenCode does, opened by `Motor`.
#[cfg(test)]
mod with_a_fake {
    use super::*;
    use crate::memory::server::Tools;
    use crate::motor::acp::Acp;
    use crate::motor::{ClaseOpcion, Motor, Orden, Respuesta, Suceso};

    /// A throwaway folder of one test, and a mark that keeps its chats from sitting with those of another.
    struct Lab {
        root: PathBuf,
        extra: Vec<(String, String)>,
    }

    struct Chat {
        motor: Motor,
        hears: smol::channel::Receiver<Suceso>,
        seen: Vec<Suceso>,
    }

    impl Lab {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("kiri-shared-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&root).ok();
            std::fs::create_dir_all(root.join("data")).unwrap();
            Self { root, extra: vec![] }
        }

        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn arranque(&self, folder: &Path) -> Arranque {
            let path = std::env::var_os("PATH").unwrap();
            let node = std::env::split_paths(&path).map(|one| one.join("node.exe")).find(|one| one.is_file());
            let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("pruebas/ia-de-mentira/ia.mjs");
            let data = ("KIRI_DATOS".to_string(), self.root.join("data").to_string_lossy().into_owned());
            Arranque {
                programa: node.expect("node is needed"),
                argumentos: vec![fake.to_string_lossy().into_owned(), "opencode".into()],
                entorno: vec![],
                paga: Entorno { pon: [vec![data], self.extra.clone()].concat(), ..Entorno::default() },
                carpeta: folder.into(),
                account_dir: None,
            }
        }

        /// A chat of OpenCode's in that folder, with the memory of that chat.
        fn opens(&self, folder: &str, chat: &str) -> Chat {
            self.with(folder, |acp| acp.with_memory(memory(chat)).in_company())
        }

        fn with(&self, folder: &str, made: impl FnOnce(Acp) -> Acp) -> Chat {
            let folder = self.folder(folder);
            let acp = made(Acp::nueva(&folder.to_string_lossy(), None));
            let (motor, hears) = Motor::arranca(&self.arranque(&folder), Box::new(acp)).unwrap();
            Chat { motor, hears, seen: vec![] }
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            // Once the programs have let go of it.
            for _ in 0..40 {
                if std::fs::remove_dir_all(&self.root).is_ok() || !self.root.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn memory(chat: &str) -> Option<Tools> {
        Some(Tools { program: "kiri".into(), args: vec![chat.into()] })
    }

    fn until(what: impl FnMut() -> bool) -> bool {
        let mut what = what;
        (0..300).any(|_| what() || { std::thread::sleep(Duration::from_millis(50)); false })
    }

    impl Chat {
        /// Waits for that to be heard, and gives everything heard since the last time.
        fn hears(&mut self, wanted: impl Fn(&Suceso) -> bool) -> Vec<Suceso> {
            let found = until(|| {
                while let Ok(event) = self.hears.try_recv() {
                    self.seen.push(event);
                }
                self.seen.iter().any(&wanted)
            });
            assert!(found, "not heard: {:?}", self.seen);
            std::mem::take(&mut self.seen)
        }

        fn is_open(&mut self) -> String {
            let heard = self.hears(|event| matches!(event, Suceso::Sesion(_)));
            heard.iter().find_map(|event| if let Suceso::Sesion(id) = event { Some(id.clone()) } else { None }).unwrap()
        }

        fn writes(&self, text: &str) {
            self.motor.dice(Orden::Mensaje { texto: text.into(), imagenes: vec![] });
        }

        /// What it answers to the message, to the end of the turn.
        fn answers(&mut self, message: &str) -> String {
            self.writes(message);
            said(&self.hears(|event| matches!(event, Suceso::FinTurno { .. })))
        }

        fn leftover(&self) -> Vec<u32> {
            let running = self.motor.running().unwrap();
            running.into_iter().filter(|one| one.name.eq_ignore_ascii_case("ping.exe")).map(|one| one.pid).collect()
        }
    }

    fn said(events: &[Suceso]) -> String {
        events.iter().filter_map(|event| if let Suceso::Texto(text) = event { Some(text.as_str()) } else { None }).collect()
    }

    fn gone(pid: u32) -> bool {
        until(|| sistema::nacio(pid).is_none())
    }

    #[test]
    fn two_chats_sit_in_one_program_and_nothing_crosses() {
        let lab = Lab::new("two");
        let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
        assert_ne!(a.is_open(), b.is_open());
        let program = a.motor.pid();
        assert_eq!(b.motor.pid(), program);
        // Both at work at once, each in its folder.
        a.writes("crea notes.md from-a");
        b.writes("crea notes.md from-b");
        let done = |event: &Suceso| matches!(event, Suceso::FinTurno { .. });
        a.hears(done);
        b.hears(done);
        for (folder, text) in [("a", "from-a\n"), ("b", "from-b\n")] {
            assert_eq!(std::fs::read_to_string(lab.folder(folder).join("notes.md")).unwrap(), text);
        }
        a.writes("di one");
        b.writes("di two");
        assert_eq!((said(&a.hears(done)), said(&b.hears(done))), ("one".into(), "two".into()));
        // What is asked goes to who it is of, and its answer back.
        b.writes("permiso");
        let asked = b.hears(|event| matches!(event, Suceso::Permiso(_)));
        let permit = asked.into_iter().find_map(|event| if let Suceso::Permiso(permit) = event { Some(permit) } else { None }).unwrap();
        assert!(a.hears.try_recv().is_err(), "the other one hears nothing of it");
        let yes = permit.opciones.iter().find(|one| one.clase == ClaseOpcion::Permitir).unwrap().id.clone();
        b.motor.dice(Orden::Responder { permiso: permit, respuesta: Respuesta::Opcion(yes) });
        b.hears(done);
        drop(a);
        assert_eq!(b.answers("di still here"), "still here");
        assert_eq!(b.motor.pid(), program);
        drop(b);
        assert!(gone(program), "the last one takes the program with it");
    }

    #[test]
    fn those_that_open_at_once_end_in_one_program() {
        let lab = Lab::new("at-once");
        for name in ["a", "b", "c", "d"] {
            lab.folder(name);
        }
        let mut chats: Vec<Chat> = std::thread::scope(|threads| {
            let opening: Vec<_> = ["a", "b", "c", "d"].map(|name| threads.spawn(|| lab.opens(name, name))).into();
            opening.into_iter().map(|one| one.join().unwrap()).collect()
        });
        let sessions: std::collections::HashSet<String> = chats.iter_mut().map(Chat::is_open).collect();
        assert_eq!(sessions.len(), 4);
        let programs: std::collections::HashSet<u32> = chats.iter().map(|chat| chat.motor.pid()).collect();
        assert_eq!(programs.len(), 1, "{programs:?}");
    }

    #[test]
    fn when_it_dies_all_are_told_and_they_meet_again_in_one() {
        let lab = Lab::new("dies");
        let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
        a.is_open();
        b.is_open();
        let program = a.motor.pid();
        a.writes("vete");
        let closed = |event: &Suceso| matches!(event, Suceso::Cerrado(_));
        a.hears(closed);
        b.hears(closed);
        drop((a, b));
        let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
        a.is_open();
        b.is_open();
        assert_eq!(a.motor.pid(), b.motor.pid());
        assert_ne!(a.motor.pid(), program);
        assert_eq!(b.answers("di back"), "back");
    }

    #[test]
    fn what_is_not_alike_has_a_program_of_its_own() {
        let mut lab = Lab::new("unlike");
        let mut first = lab.opens("a", "1");
        first.is_open();
        let program = first.motor.pid();
        let own = |mut chat: Chat, why: &str| {
            chat.is_open();
            assert_ne!(chat.motor.pid(), program, "{why}");
            chat
        };
        let another = own(lab.opens("a", "2"), "another chat in the same folder: its memory would replace the first's");
        let inside = own(lab.opens("a/inside", "3"), "a folder inside one that is taken");
        std::fs::create_dir_all(lab.folder("skilled").join(".opencode")).unwrap();
        let skilled = own(lab.opens("skilled", "4"), "what it watches there cannot be left");
        let forgetful = own(lab.with("b", Acp::in_company), "without memory it could be left with another's");
        let alone = own(lab.with("c", |acp| acp.with_memory(memory("5"))), "one that was not said to share");
        let held = own(
            lab.with("d", |acp| acp.with_memory(memory("6")).held_to(Default::default(), true).in_company()),
            "held for /away",
        );
        // The same chat again, as when a fresh session is opened before the one before is closed, does sit with it.
        let mut fresh = lab.opens("a", "1");
        assert_ne!(fresh.is_open(), "de-mentira");
        lab.extra = vec![("KIRI_CLAVE_X".into(), "other".into())];
        let paid = own(lab.opens("e", "7"), "it is paid with something else");
        drop((another, inside, skilled, forgetful, alone, held, paid));
    }

    #[test]
    fn what_a_chat_left_running_is_closed_with_it_and_nobody_elses() {
        let lab = Lab::new("behind");
        let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
        a.is_open();
        b.is_open();
        assert_eq!(a.motor.pid(), b.motor.pid());
        // a's works in b's folder: it is a's all the same.
        for (chat, command) in [(&mut a, "behind 40 ../b"), (&mut b, "behind 40")] {
            chat.writes(command);
            chat.hears(|event| matches!(event, Suceso::DeFondo(left) if !left.is_empty()));
        }
        assert!(until(|| a.leftover().len() == 1 && b.leftover().len() == 1), "{:?} {:?}", a.leftover(), b.leftover());
        let (left_by_a, left_by_b) = (a.leftover()[0], b.leftover()[0]);
        assert_ne!(left_by_a, left_by_b, "each sees what closing it may end, and no more");
        let first = a.motor.first_tool().unwrap();
        assert!(b.motor.first_tool().unwrap() >= first);
        drop(a);
        assert!(gone(left_by_a));
        assert!(sistema::nacio(left_by_b).is_some());
        assert_eq!(b.motor.first_tool(), Some(first), "the last one answers for what was run before it too");
        let program = b.motor.pid();
        drop(b);
        assert!(gone(left_by_b) && gone(program));
    }

    #[test]
    fn only_the_last_chat_of_a_shared_program_gives_the_program_back() {
        let lab = Lab::new("holds");
        let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
        a.is_open();
        b.is_open();
        a.writes("behind 40");
        a.hears(|event| matches!(event, Suceso::DeFondo(left) if !left.is_empty()));
        assert!(until(|| a.leftover().len() == 1));
        // With another in it, what was a's and nothing of the program.
        let share = a.motor.holds().unwrap();
        assert_eq!(share.program, None);
        drop(a);
        // The last one: all of it, and which program that was, the one the next to open sits in.
        let whole = b.motor.holds().unwrap();
        assert!(whole.bytes > share.bytes, "{whole:?} {share:?}");
        assert!(whole.program.is_some() && whole.program == b.motor.program());
        let mut c = lab.opens("c", "3");
        c.is_open();
        assert_eq!(c.motor.program(), whole.program);
    }

    #[test]
    fn what_is_refused_twice_is_said_once_and_no_more_programs_are_opened() {
        for what in ["initialize", "session"] {
            let mut lab = Lab::new(&format!("refuses-{what}"));
            lab.extra = vec![("KIRI_REFUSES".into(), what.into())];
            let mut chat = lab.opens("a", "1");
            let closed = chat.hears(|event| matches!(event, Suceso::Cerrado(Some(_))));
            std::thread::sleep(Duration::from_secs(1));
            while let Ok(event) = chat.hears.try_recv() {
                assert!(!matches!(event, Suceso::Cerrado(_)), "{event:?}");
            }
            assert_eq!(closed.iter().filter(|event| matches!(event, Suceso::Cerrado(_))).count(), 1);
            // Each program writes a line as it opens.
            let opened = std::fs::read_to_string(lab.root.join("data/claves-que-ve.txt")).unwrap();
            assert_eq!(opened.lines().count(), 2, "{what}: {opened}");
        }
    }

    #[test]
    fn where_it_does_not_open_for_a_chat_that_chat_gets_one_to_itself() {
        // It says no, or it dies trying.
        for how in ["no", "dies"] {
            let mut lab = Lab::new(&format!("fails-{how}"));
            lab.extra = vec![("KIRI_FAILS_SHARED".into(), how.into())];
            let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
            a.is_open();
            b.is_open();
            assert_ne!(a.motor.pid(), b.motor.pid(), "{how}");
            assert_eq!((a.answers("di one"), b.answers("di two")), ("one".into(), "two".into()));
        }
    }
}
