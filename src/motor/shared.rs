//! One program for several chats. OpenCode serves many conversations from one process, each with its own folder, and
//! each of its processes is two programs and most of a gigabyte: so chats that would open it exactly the same sit in
//! one. Here is who sits where, and the program; `shared/route.rs` carries the lines. A chat does not know whether it
//! shares.
//!
//! What keeps a chat out, or out of a particular one, all of it from what OpenCode 2.6.7 does
//! (`pruebas/opencode-shared.mjs` looks whether it still does):
//! - Anything different in program, arguments or environment; held for `/away`; in a copy of the project (its port).
//! - Its MCP servers, and so Lup's memory with the chat's number, are one set for each folder, where a later session's
//!   replace an earlier one's under the same name. A process has one chat for each folder, and none inside another's.
//! - What it watches in a folder keeps Windows from renaming that folder until the process ends. `.git/HEAD` is left
//!   unwatched (`watcher.ignore`); a folder with the other things it watches gets a process to itself.
//! - `session/close` stops nothing a session has left running. What works in a chat's folder is closed here as it goes,
//!   unless it was the last, whose going ends the process and all of it.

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
    key: Option<Key>,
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
    let free = pool.iter().find(|one| one.key.as_ref() == Some(&key) && one.state.lock().unwrap().takes(&folder, &wants));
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

    /// The chat closes. The process goes with the last one; while others are in it, only what was this one's is closed.
    pub fn leaves(&self) {
        let at = &self.0;
        // Held to the end: it is not moved while it goes.
        let held = at.process.lock().unwrap();
        let process = held.clone();
        let mut pool = POOL.lock().unwrap();
        let (opening, acts) = {
            let mut state = process.state.lock().unwrap();
            (state.router.opening(at.number), state.router.leaves(at.number))
        };
        for act in acts {
            if let Act::Program(line) = act {
                process.out.send(Some(line)).ok();
            }
        }
        let Some(member) = process.takes_out(&mut pool, at.number) else { return };
        let mut state = process.state.lock().unwrap();
        if state.chats.is_empty() {
            return;
        }
        if opening {
            state.left.insert(at.number, member.folder.clone());
        }
        process.sweeps(&mut state, &member.folder);
        drop(state);
        std::thread::spawn(move || {
            std::thread::sleep(LOOKS_AGAIN);
            process.sweeps(&mut process.state.lock().unwrap(), &member.folder);
        });
    }

    /// What closing this chat may end: everything, if it is alone in its process, and else what works in its folder.
    pub fn running(&self) -> Option<Vec<Running>> {
        let process = self.0.process.lock().unwrap().clone();
        let mut all = sistema::running(&process.knot, process.pid)?;
        let state = process.state.lock().unwrap();
        if let Some(mine) = state.chats.get(&self.0.number)
            && state.chats.len() > 1
        {
            all.retain(|one| works_within(one.pid, &mine.folder));
        }
        Some(all)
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
        let key = shared.map(|(key, neutral, config)| {
            // Not in a project's folder, which it would hold.
            order.current_dir(neutral).env(CONFIG, config);
            key
        });
        let (mut child, knot) = sistema::abre_atado(&mut order)?;
        let mut input = child.stdin.take().expect("piped");
        let output = child.stdout.take().expect("piped");
        let last_words = super::last_words(child.stderr.take().expect("piped"))?;
        let (out, to_write) = mpsc::channel::<Option<Value>>();
        let pid = child.id();
        let process = Arc::new(Self { key, out, child: Mutex::new(child), knot, pid, state: Mutex::default() });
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
                        self.sweeps(&mut state, &folder);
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
        // Held until it has said it all again: nothing of its gets in between.
        let mut process = at.process.lock().unwrap();
        let mut pool = POOL.lock().unwrap();
        let said = self.state.lock().unwrap().router.takes(chat);
        // It may have left by now.
        let Some(member) = self.takes_out(&mut pool, chat) else { return };
        drop(pool);
        let own = match Self::opens(&at.arranque, None) {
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

    /// Closes what works in a folder nobody here is in any more: the commands a session left running, which
    /// `session/close` does not end, and its servers. All of it was opened by this process, for that folder. What has
    /// been cut loose from it on purpose is left, as closing a process of its own leaves it.
    fn sweeps(&self, state: &mut State, folder: &str) {
        if state.chats.values().any(|one| overlaps(&one.folder, folder)) {
            return;
        }
        let Some(all) = sistema::running(&self.knot, self.pid) else { return };
        let mut closed = false;
        for one in under(&all, self.pid) {
            if works_within(one.pid, folder) {
                sistema::closes_with_its_own(one.pid, one.born);
                closed = true;
            }
        }
        if closed {
            state.swept.retain(|(_, when)| when.elapsed() < NOT_AGAIN_FOR);
            state.swept.push((folder.into(), Instant::now()));
        }
    }
}

/// Those reached from that one through parents that are still there, without it.
fn under(all: &[Running], root: u32) -> Vec<&Running> {
    let mut found: Vec<&Running> = all.iter().filter(|one| one.pid == root).collect();
    let mut next = 0;
    while let Some(parent) = found.get(next).copied() {
        let its = all.iter().filter(|one| {
            one.parent == parent.pid && one.born >= parent.born && !found.iter().any(|known| known.pid == one.pid)
        });
        let its: Vec<&Running> = its.collect();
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

fn works_within(pid: u32, folder: &str) -> bool {
    sistema::works_in(pid).and_then(|at| named(&at)).is_some_and(|at| within(&at, folder))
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
    leaving_git(paid.or(set).or_else(|| std::env::var(CONFIG).ok()))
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

/// The folder a shared process works in: one of Lup's, so that it holds no project's.
fn neutral() -> Option<PathBuf> {
    let at = match cfg!(test) {
        true => std::env::temp_dir().join("lup-shared-neutral"),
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
        let folder = std::env::temp_dir().join(format!("lup-shared-named-{}", std::process::id()));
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
        let folder = std::env::temp_dir().join(format!("lup-shared-watched-{}", std::process::id()));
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

    #[test]
    fn what_has_been_cut_loose_is_not_among_those_under_it() {
        let one = |pid, parent, born| Running { pid, parent, born, name: "x.exe".into(), path: None };
        // 4's parent has gone; 6 says 2 opened it, and is older than the 2 there is now.
        let all = [one(1, 0, 10), one(2, 1, 20), one(3, 2, 30), one(4, 9, 30), one(6, 2, 5)];
        let pids: Vec<u32> = under(&all, 1).iter().map(|one| one.pid).collect();
        assert_eq!(pids, [2, 3]);
        assert!(under(&all, 77).is_empty());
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
            let root = std::env::temp_dir().join(format!("lup-shared-{name}-{}", std::process::id()));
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
            let data = ("LUP_DATOS".to_string(), self.root.join("data").to_string_lossy().into_owned());
            Arranque {
                programa: node.expect("node is needed"),
                argumentos: vec![fake.to_string_lossy().into_owned(), "opencode".into()],
                entorno: vec![],
                paga: Entorno { pon: [vec![data], self.extra.clone()].concat(), ..Entorno::default() },
                carpeta: folder.into(),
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
        Some(Tools { program: "lup".into(), args: vec![chat.into()] })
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
        lab.extra = vec![("LUP_CLAVE_X".into(), "other".into())];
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
        for chat in [&mut a, &mut b] {
            chat.writes("behind 40");
            chat.hears(|event| matches!(event, Suceso::DeFondo(left) if !left.is_empty()));
        }
        assert!(until(|| a.leftover().len() == 1 && b.leftover().len() == 1), "{:?} {:?}", a.leftover(), b.leftover());
        let (left_by_a, left_by_b) = (a.leftover()[0], b.leftover()[0]);
        assert_ne!(left_by_a, left_by_b, "each sees what closing it may end, and no more");
        drop(a);
        assert!(gone(left_by_a));
        assert!(sistema::nacio(left_by_b).is_some());
        let program = b.motor.pid();
        drop(b);
        assert!(gone(left_by_b) && gone(program));
    }

    #[test]
    fn where_it_does_not_open_for_a_chat_that_chat_gets_one_to_itself() {
        // It says no, or it dies trying.
        for how in ["no", "dies"] {
            let mut lab = Lab::new(&format!("fails-{how}"));
            lab.extra = vec![("LUP_FAILS_SHARED".into(), how.into())];
            let (mut a, mut b) = (lab.opens("a", "1"), lab.opens("b", "2"));
            a.is_open();
            b.is_open();
            assert_ne!(a.motor.pid(), b.motor.pid(), "{how}");
            assert_eq!((a.answers("di one"), b.answers("di two")), ("one".into(), "two".into()));
        }
    }
}
