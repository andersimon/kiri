//! The notes themselves, in SQLite, with its own full-text search. The file is opened for each thing that is done and
//! closed at once: several programs use it at the same time, and an open one would keep a folder from being deleted.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension as _, Transaction, TransactionBehavior, params};

use super::place::{Place, is_linked};
use super::stale::{Change, Now, Print, look};
use crate::enlace::secretos;
use crate::guardado::insiste;
use crate::lock;
use crate::piezas::ahora;

/// The shape of the file. One made by a later kiri is left alone.
const SHAPE: i64 = 1;
/// What another program that is writing gets to finish.
const WAITS: Duration = Duration::from_secs(3);
/// The most notes that are kept. Past it, the oldest go.
pub(super) const MOST: i64 = 600;
/// The longest a note can be, in letters, and what it is about.
pub const BODY: usize = 2_000;
pub const TOPIC: usize = 160;
/// The most files that are looked at for one note.
pub const FILES: usize = 12;
/// How many of a search are looked at closely, best first.
const CLOSE: usize = 24;
/// The different words of a question that count.
const WORDS: usize = 48;

/// Who left it, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An AI, with `memory_save`.
    Saved,
    /// kiri, on refreshing a chat.
    Refresh,
    /// kiri, on going back with a note.
    Rewind,
}

impl Kind {
    const ALL: [(Self, &str); 3] = [(Self::Saved, "saved"), (Self::Refresh, "refresh"), (Self::Rewind, "rewind")];

    fn word(self) -> &'static str {
        Self::ALL.iter().find(|(kind, _)| *kind == self).map_or("saved", |(_, word)| word)
    }

    fn read(word: &str) -> Self {
        Self::ALL.iter().find(|(_, its)| *its == word).map_or(Self::Saved, |(kind, _)| *kind)
    }
}

/// What is to be kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub topic: String,
    pub body: String,
    /// The files it is about, as the AI names them.
    pub files: Vec<String>,
    /// Which AI, and in which of kiri's chats.
    pub ai: String,
    pub chat: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub id: i64,
    pub kind: Kind,
    pub topic: String,
    pub body: String,
    pub ai: String,
    pub commit: Option<String>,
    /// Seconds since 1970.
    pub when: u64,
    pub files: Vec<String>,
    /// What of that has changed too much since, in the folder that asks.
    pub changed: Vec<(String, Change)>,
}

#[derive(Debug, PartialEq)]
pub struct Saved {
    pub id: i64,
    /// It took the place of one this same chat had left.
    pub replaced: bool,
    /// Files that were named and are not in the project.
    pub left_out: Vec<String>,
}

/// What is asked for.
#[derive(Debug, Clone, Copy)]
pub struct Ask<'a> {
    pub words: &'a str,
    pub limit: usize,
    /// Those this chat left are not for it: it is where they come from.
    pub not_from: Option<&'a str>,
    /// Two of the words at least have to be in it, not just any one.
    pub closely: bool,
}

pub struct Store<'a> {
    place: &'a Place,
    file: Connection,
}

impl<'a> Store<'a> {
    /// Opens it, and makes it the first time.
    pub fn open(place: &'a Place) -> anyhow::Result<Self> {
        anyhow::ensure!(!place.leads_elsewhere(), "the project's memory leads elsewhere");
        bring_over(place);
        if let Some(folder) = place.file.parent() {
            fs::create_dir_all(folder)?;
        }
        Self::opened(place)
    }

    /// Only if there is one already: to look something up nothing is made.
    pub fn existing(place: &'a Place) -> Option<Self> {
        bring_over(place);
        if !place.file.is_file() || place.leads_elsewhere() { None } else { Self::opened(place).ok() }
    }

    fn opened(place: &'a Place) -> anyhow::Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut file = Connection::open_with_flags(&place.file, flags)?;
        file.busy_timeout(WAITS)?;
        // A project may come from someone else with its `.git`: nothing its file says is run.
        file.pragma_update(None, "trusted_schema", false)?;
        let shape = |file: &Connection| file.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0));
        if shape(&file)? == 0 {
            // Another program may be making it right now: whoever comes second finds it made.
            let making = file.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if shape(&making)? == 0 {
                making.execute_batch(&format!(
                    "CREATE TABLE notes (id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, topic TEXT NOT NULL,
                        body TEXT NOT NULL, ai TEXT NOT NULL, chat TEXT NOT NULL, commit_id TEXT, saved INTEGER NOT NULL);
                     CREATE TABLE files (note INTEGER NOT NULL, path TEXT NOT NULL, print BLOB, PRIMARY KEY (note, path));
                     CREATE VIRTUAL TABLE words USING fts5(topic, body, files, content='', contentless_delete=1,
                        tokenize='porter unicode61 remove_diacritics 2');
                     PRAGMA user_version = {SHAPE};"
                ))?;
            }
            making.commit()?;
        }
        anyhow::ensure!(shape(&file)? == SHAPE, "the project's memory was made by a later kiri");
        Ok(Self { place, file })
    }

    /// Keeps it, with how its files are now. Keys are hidden first.
    pub fn save(&mut self, entry: &Entry) -> anyhow::Result<Saved> {
        let topic = crate::motor::herramienta::recorta(&tidy(&entry.topic).replace('\n', " "), TOPIC);
        let body = crate::motor::herramienta::recorta(&tidy(&entry.body), BODY);
        anyhow::ensure!(!topic.is_empty() && !body.is_empty(), "a note needs a topic and a body");
        let (mut files, mut left_out): (Vec<(String, Print)>, _) = (vec![], vec![]);
        for named in &entry.files {
            match self.within(named) {
                Some(path) if files.iter().any(|(other, _)| *other == path) => {}
                Some(path) if files.len() < FILES => {
                    let print = Print::of(&look(&self.place.root.join(&path)));
                    files.push((path, print));
                }
                Some(_) => {}
                None => left_out.push(named.clone()),
            }
        }
        let commit = self.place.commit();
        let writing = self.file.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A chat that says it again, or is refreshed again, knows more now. What another chat said is never touched.
        let before = writing
            .query_row(
                "SELECT id FROM notes WHERE chat = ?1 AND chat <> '' AND kind = ?2 AND (?2 = 'refresh' OR lower(topic) = lower(?3))",
                params![entry.chat, entry.kind.word(), topic],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if let Some(before) = before {
            forget(&writing, before)?;
        }
        writing.execute(
            "INSERT INTO notes (kind, topic, body, ai, chat, commit_id, saved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![entry.kind.word(), topic, body, entry.ai, entry.chat, commit, ahora() as i64],
        )?;
        let id = writing.last_insert_rowid();
        for (path, print) in &files {
            writing.execute("INSERT INTO files (note, path, print) VALUES (?1, ?2, ?3)", params![id, path, print.saved()])?;
        }
        let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        writing.execute(
            "INSERT INTO words (rowid, topic, body, files) VALUES (?1, ?2, ?3, ?4)",
            params![id, spelled(&topic), spelled(&body), spelled(&paths.join(" "))],
        )?;
        let old: Vec<i64> = {
            let mut old = writing.prepare("SELECT id FROM notes ORDER BY id DESC LIMIT -1 OFFSET ?1")?;
            old.query_map([MOST], |row| row.get(0))?.collect::<Result<_, _>>()?
        };
        for id in old {
            forget(&writing, id)?;
        }
        writing.commit()?;
        Ok(Saved { id, replaced: before.is_some(), left_out })
    }

    /// The notes that have to do with those words, the best first. With no word to look for, the latest.
    pub fn search(&self, ask: Ask) -> anyhow::Result<Vec<Note>> {
        let words = words_of(ask.words);
        let mut found: Vec<(i64, f64)> = if words.is_empty() {
            let mut latest = self.file.prepare("SELECT id FROM notes ORDER BY id DESC LIMIT ?1")?;
            let ids = latest.query_map([CLOSE as i64], |row| row.get(0))?;
            ids.map(|id| Ok((id?, 1.0))).collect::<rusqlite::Result<_>>()?
        } else {
            // Its number is lower the better it is: it is turned round. The words of the topic count most.
            let mut best = self.file.prepare(
                "SELECT rowid, -bm25(words, 5.0, 1.0, 3.0) FROM words WHERE words MATCH ?1 ORDER BY 2 DESC LIMIT 200",
            )?;
            let any = words.iter().map(|word| format!("\"{word}\"")).collect::<Vec<_>>().join(" OR ");
            best.query_map([any], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?
        };
        if ask.closely && words.len() > 1 {
            let close = self.with_two_of(&words)?;
            found.retain(|(id, _)| close.contains(id));
        }
        // The same file is often in several notes.
        let mut seen = HashMap::new();
        let mut notes = vec![];
        for (id, score) in found {
            if notes.len() == CLOSE {
                break;
            }
            let Some((note, chat)) = self.note(id, &mut seen)? else { continue };
            if ask.not_from.is_some_and(|own| own == chat) {
                continue;
            }
            // What may no longer be true goes after what is as good and still stands.
            let score = if note.changed.is_empty() { score } else { score / 2.0 };
            notes.push((note, score));
        }
        notes.sort_by(|one, other| other.1.total_cmp(&one.1));
        Ok(notes.into_iter().map(|(note, _)| note).take(ask.limit).collect())
    }

    /// The notes that have two or more of those words. If there are any where one of the two is not in most of the notes,
    /// as the name of the project is, only those.
    fn with_two_of(&self, words: &[String]) -> rusqlite::Result<HashSet<i64>> {
        let all: usize = self.file.query_row("SELECT count(*) FROM notes", [], |row| row.get::<_, i64>(0))? as usize;
        let mut has = self.file.prepare("SELECT rowid FROM words WHERE words MATCH ?1")?;
        let mut times: HashMap<i64, (usize, bool)> = HashMap::new();
        for word in words {
            let ids = has.query_map([format!("\"{word}\"")], |row| row.get(0))?.collect::<Result<Vec<i64>, _>>()?;
            let says_much = all < 10 || ids.len() * 2 <= all;
            for id in ids {
                let (times, much) = times.entry(id).or_default();
                (*times, *much) = (*times + 1, *much || says_much);
            }
        }
        times.retain(|_, (times, _)| *times >= 2);
        let any = times.values().any(|(_, much)| *much);
        Ok(times.into_iter().filter(|(_, (_, much))| *much || !any).map(|(id, _)| id).collect())
    }

    /// One of them, with what has changed of its files, and the chat it is from.
    fn note(&self, id: i64, seen: &mut HashMap<String, Now>) -> anyhow::Result<Option<(Note, String)>> {
        let read = "SELECT kind, topic, body, ai, commit_id, saved, chat FROM notes WHERE id = ?1";
        let note = self.file.query_row(read, [id], |row| {
            let note = Note {
                id,
                kind: Kind::read(&row.get::<_, String>(0)?),
                topic: row.get(1)?,
                body: row.get(2)?,
                ai: row.get(3)?,
                commit: row.get(4)?,
                when: row.get::<_, i64>(5)?.max(0) as u64,
                files: vec![],
                changed: vec![],
            };
            Ok((note, row.get::<_, String>(6)?))
        });
        let Some((mut note, chat)) = note.optional()? else { return Ok(None) };
        let mut files = self.file.prepare("SELECT path, print FROM files WHERE note = ?1 ORDER BY rowid LIMIT ?2")?;
        let files = files.query_map(params![id, FILES as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<Vec<u8>>>(1)?))
        })?;
        for file in files {
            let (path, print) = file?;
            // The same care as on saving: the file may be someone else's.
            if lock::from_inside(&path, &self.place.root, &self.place.root).is_some() {
                let now = seen.entry(path.clone()).or_insert_with(|| look(&self.place.root.join(&path)));
                note.changed.extend(Print::read(print.as_deref()).change(now).map(|change| (path.clone(), change)));
            }
            note.files.push(path);
        }
        Ok(Some((note, chat)))
    }

    /// A file an AI has named, from the top of the repository. What it calls `src/a.rs` is from where it works, or from
    /// the top.
    fn within(&self, named: &str) -> Option<String> {
        let (root, folder) = (&self.place.root, &self.place.folder);
        // `src/a.rs:120` names a line of it.
        let named = match named.rsplit_once(':') {
            Some((file, line)) if line.starts_with(|first: char| first.is_ascii_digit()) => file,
            _ => named,
        };
        let from_folder = lock::from_inside(named, folder, root);
        let there = |path: &Option<String>| path.as_ref().is_some_and(|path| root.join(path).exists());
        if folder == root || there(&from_folder) {
            return from_folder;
        }
        let from_top = lock::from_inside(named, root, root);
        if there(&from_top) { from_top } else { from_folder }
    }
}

/// Brings over, once and whole, the memory the repository had when the program was called Lup. SQLite itself copies it,
/// so that it comes out right while Lup is writing in it, and it is only read: it is left as it was. Whatever goes wrong,
/// kiri's starts empty: nothing here keeps a chat from going on.
fn bring_over(place: &Place) {
    let Some(old) = place.of_lup() else { return };
    if place.file.exists() || !old.is_file() || is_linked(&old) || place.leads_elsewhere() {
        return;
    }
    brings(&old, &place.file).ok();
}

fn brings(old: &Path, file: &Path) -> anyhow::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // One at a time, also of two kiris: whoever comes second waits, and finds it made. Windows lets go of it by itself.
    let turn = file.with_extension("lock");
    anyhow::ensure!(!is_linked(&turn), "the project's memory leads elsewhere");
    let _turn = insiste(100, || fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(&turn))?;
    if file.exists() {
        return Ok(());
    }
    let halfway = file.with_extension(format!("bringing-{}", uuid::Uuid::new_v4()));
    let brought = copies(old, &halfway).and_then(|()| {
        // A second name never goes on top of one made meanwhile, which may have notes by now. A disk that has no second
        // names is renamed on.
        if fs::hard_link(&halfway, file).is_err() && !file.exists() {
            fs::rename(&halfway, file)?;
        }
        Ok(())
    });
    fs::remove_file(&halfway).ok();
    brought
}

fn copies(old: &Path, to: &Path) -> anyhow::Result<()> {
    let from = Connection::open_with_flags(old, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    from.busy_timeout(WAITS)?;
    // It may have come with someone else's project: nothing its file says is run.
    from.pragma_update(None, "trusted_schema", false)?;
    from.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
    let new = Connection::open_with_flags(to, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    new.pragma_update(None, "trusted_schema", false)?;
    // Where the data folder was not copied, kiri numbers its chats from 1 again: an old note is none of theirs, or saying
    // something again would take it away.
    new.execute("UPDATE notes SET chat = 'lup:' || chat WHERE chat <> ''", [])?;
    Ok(())
}

/// Keeps a note. A file that turns out to be broken is put aside, not deleted, and another one started: without that
/// nothing would ever be remembered again.
pub fn keep(place: &Place, entry: &Entry) -> anyhow::Result<Saved> {
    let keeps = || Store::open(place)?.save(entry);
    let broken = |kept: &anyhow::Result<Saved>| kept.as_ref().is_err_and(is_broken);
    let mut kept = keeps();
    // Another program may have just put it aside and started a good one: that one is not to be taken away.
    if broken(&kept) {
        std::thread::sleep(Duration::from_millis(50));
        kept = keeps();
    }
    if broken(&kept) {
        // Each one under its own name, so that none is written over.
        std::fs::rename(&place.file, place.file.with_extension(format!("broken-{}", uuid::Uuid::new_v4())))?;
        kept = keeps();
    }
    kept
}

fn forget(writing: &Transaction, id: i64) -> rusqlite::Result<()> {
    writing.execute("DELETE FROM words WHERE rowid = ?1", [id])?;
    writing.execute("DELETE FROM files WHERE note = ?1", [id])?;
    writing.execute("DELETE FROM notes WHERE id = ?1", [id])?;
    Ok(())
}

fn is_broken(error: &anyhow::Error) -> bool {
    let code = error.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code);
    matches!(code, Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt))
}

/// Without keys, control characters or room to spare.
fn tidy(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let plain: String = text.chars().filter(|letter| !letter.is_control() || matches!(letter, '\n' | '\t')).collect();
    secretos::tapa(plain.trim())
}

/// As it is searched: `buildsEngine` is found by "engine" too.
fn spelled(text: &str) -> String {
    let mut all = text.to_string();
    for word in text.split(|letter: char| !letter.is_alphanumeric()) {
        let mut apart = String::new();
        let mut lower = false;
        for letter in word.chars() {
            if lower && letter.is_uppercase() {
                apart.push(' ');
            }
            lower = letter.is_lowercase();
            apart.push(letter);
        }
        if apart.len() > word.len() {
            all.push(' ');
            all.push_str(&apart);
        }
    }
    all
}

/// Words that say nothing of what a message is about, in the languages kiri is most used in.
const EMPTY: &str = include_str!("empty-words.txt");

/// What to look for in what someone wrote.
pub(super) fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    for word in spelled(text).split(|letter: char| !letter.is_alphanumeric()) {
        let word = word.to_lowercase();
        // Two letters say little in ours, and a lot in Chinese.
        let short = word.chars().count() < 3 && word.is_ascii();
        if !word.is_empty() && !short && !EMPTY.split_whitespace().any(|empty| empty == word) && !words.contains(&word) {
            words.push(word);
        }
    }
    words.truncate(WORDS);
    words
}
