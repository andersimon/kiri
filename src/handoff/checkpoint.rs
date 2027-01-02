//! The checkpoint: the files of the project as they are, kept as a commit under `refs/kiri/` that nothing of the
//! person's points at. It is made with an index of its own, so HEAD, the branch, their index, their files, the stash
//! and the hooks are not touched, and an ordinary push does not take it.
//!
//! Each file goes in byte by byte, past every filter (`hash-object --no-filters`, or `fast-import` for many small ones),
//! whatever `core.autocrlf` or `.gitattributes` say: it has to come back exactly as it was.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufWriter, ErrorKind, Write as _};
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};

use super::folded;
use super::git::{self, Git};

/// A new file larger than this is left out.
pub const TOO_BIG: u64 = 20 * 1024 * 1024;
/// How many are kept of each thread, and of the ones made only to look.
const KEPT: usize = 10;
const KEPT_TO_LOOK: usize = 2;
/// Of those taken around each turn, two for a turn: they are many, and push out nobody else's.
pub const KEPT_OF_TURNS: usize = 40;
/// What was saved before going back, and before `/away`, is not thrown away before this, however many there are.
pub const MONTH: u64 = 30 * 86_400;
/// How long `fast-import` has to close its pack once it is told to stop.
const CLOSES: Duration = Duration::from_secs(15);
/// From this size on, a file is written on its own: `fast-import` writes a large one again each time, and takes long to
/// close, so that cut off it would leave all of it behind as rubbish.
const LARGE: u64 = 1024 * 1024;
/// Fewer than these and `fast-import` leaves them loose, where the next time it does not look: they go on their own too.
const A_FEW: usize = 100;

/// Why a file is not in a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    TooBig,
    Secret,
    Link,
    /// A folder with a git of its own.
    OwnGit,
    /// Sparse checkout keeps it off the disk: it is there, and it is not held.
    Skipped,
    /// Windows did not let it be looked at. It is there, and it was not made since.
    Unread,
}

/// Where its name is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    /// Made before a refresh.
    Refresh,
    /// How they were when it was looked at what going back would do.
    Look,
    /// How the files were just before going back: the only copy of what was written over.
    BeforeBack,
    /// Made before `/away` starts, or before it goes on: the way back from all it does with nobody in front.
    Away,
    /// Taken before and after each turn, to see what commands changed.
    Turn,
}

impl Shelf {
    /// Those that may be the only way back to something: of their own even with nothing changed, so that they are
    /// dated today, and kept a month however many there are.
    fn kept_a_month(self) -> bool {
        matches!(self, Shelf::BeforeBack | Shelf::Away)
    }

    fn says(self) -> &'static str {
        match self {
            Shelf::Refresh | Shelf::Look => "kiri: the files as they were before a context refresh",
            Shelf::BeforeBack => "kiri: the files as they were before going back",
            Shelf::Away => "kiri: the files as they were before /away",
            Shelf::Turn => "kiri: the files around a turn",
        }
    }

    fn of(self, thread: u64) -> String {
        match self {
            Shelf::Refresh => format!("refs/kiri/checkpoints/{thread}/"),
            Shelf::Look => format!("refs/kiri/look-back/{thread}/"),
            Shelf::BeforeBack => format!("refs/kiri/before-back/{thread}/"),
            Shelf::Away => format!("refs/kiri/away/{thread}/"),
            Shelf::Turn => format!("refs/kiri/turns/{thread}/"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub n: u32,
    /// With nothing changed, HEAD itself.
    pub commit: String,
    pub root: PathBuf,
    /// Where HEAD was, to tell whether it has moved since.
    #[serde(default)]
    pub head: Option<String>,
    /// What it does not hold, from the root and with "/". A folder ends in "/".
    pub left_out: Vec<(String, Why)>,
    /// What git ignored then, a whole folder as one: it was there, so going back leaves it alone.
    pub ignored: Vec<String>,
    /// Those that were Hidden or System, with which.
    #[serde(default)]
    pub attributes: Vec<(String, u32)>,
}

impl Checkpoint {
    /// As git says it in short.
    pub fn short(&self) -> &str {
        &self.commit[..self.commit.len().min(7)]
    }

    /// Whether that path was there when it was made, though it is not inside it.
    pub fn was_there(&self, path: &str) -> bool {
        let known = self.left_out.iter().map(|(path, _)| path).chain(&self.ignored);
        let path = folded(path);
        known.into_iter().any(|one| {
            // A folder covers what is inside it.
            let one = folded(one);
            if one.ends_with('/') { path.starts_with(&one) } else { path == one }
        })
    }
}

/// Makes one, numbered above `after` and above those there are. Nothing, in a folder without git. It gives up, and
/// says so, after `budget`.
pub fn take(folder: &Path, thread: u64, shelf: Shelf, after: u32, budget: Duration) -> anyhow::Result<Option<Checkpoint>> {
    take_unless(folder, thread, shelf, after, budget, None)
}

/// The same, given up also once `stop` is set, and at once.
pub fn take_unless(
    folder: &Path,
    thread: u64,
    shelf: Shelf,
    after: u32,
    budget: Duration,
    stop: Option<&AtomicBool>,
) -> anyhow::Result<Option<Checkpoint>> {
    let until = Instant::now() + budget;
    let Some(root) = git::root(folder)? else { return Ok(None) };
    let git = Git { folder: &root, index: None, until, stop };
    let head = git.line(&["rev-parse", "-q", "--verify", "HEAD^{commit}"]).ok().filter(|head| !head.is_empty());
    let Listed { files, held, mut left_out, attributes } = list(&git, head.as_deref())?;
    let ignored = git.pieces(&["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"])?;
    // Taken often, or thrown away soon: nothing of what git has is written again.
    let light = matches!(shelf, Shelf::Turn | Shelf::Look);
    let (tree, unread) = write_tree(&git, &files, held, light)?;
    left_out.extend(unread.into_iter().map(|path| (path, Why::Unread)));
    let same_as_head = match &head {
        Some(head) => git.line(&["rev-parse", &format!("{head}^{{tree}}")])? == tree,
        None => false,
    };
    // One that is kept a month is always of its own, so that it is dated today.
    let commit = match head.clone().filter(|_| same_as_head && !shelf.kept_a_month()) {
        Some(head) => head,
        None => commit(&git, &tree, shelf)?,
    };
    let numbers = numbers(&git, shelf, thread)?;
    let n = numbers.iter().map(|kept| kept.0).max().unwrap_or(0).max(after) + 1;
    // The empty name: never on top of one that is there.
    git.run(&["update-ref", &format!("{}{n}", shelf.of(thread)), &commit, ""], b"")?;
    // Those that are one too many. If one does not go now, it goes another time.
    let kept = match shelf {
        Shelf::Look => KEPT_TO_LOOK,
        Shelf::Turn => KEPT_OF_TURNS,
        _ => KEPT,
    };
    let today = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
    for (old, made) in numbers.iter().rev().skip(kept - 1) {
        if shelf.kept_a_month() && today.saturating_sub(*made) < MONTH {
            continue;
        }
        git.run(&["update-ref", "-d", &format!("{}{old}", shelf.of(thread))], b"").ok();
    }
    Ok(Some(Checkpoint { n, commit, root, head, left_out, ignored, attributes }))
}

/// The numbers there are of that thread, from the lowest, each with when its commit was made.
fn numbers(git: &Git, shelf: Shelf, thread: u64) -> anyhow::Result<Vec<(u32, u64)>> {
    let under = shelf.of(thread);
    let said = git.run(&["for-each-ref", "--format=%(refname) %(committerdate:unix)", &under], b"")?;
    let said = String::from_utf8_lossy(&said);
    let kept = |line: &str| {
        let (name, made) = line.split_once(' ')?;
        Some((name.strip_prefix(&under)?.parse().ok()?, made.parse().unwrap_or(u64::MAX)))
    };
    let mut numbers: Vec<(u32, u64)> = said.lines().filter_map(kept).collect();
    numbers.sort_unstable();
    Ok(numbers)
}

struct Listed {
    /// Each with the mode git gives it.
    files: Vec<(String, String)>,
    /// The large ones git already holds, each with its name too: nothing of them is written.
    held: Vec<(String, String, String)>,
    left_out: Vec<(String, Why)>,
    attributes: Vec<(String, u32)>,
}

/// Whether all of it can be read.
fn can_read(path: &Path) -> bool {
    fs::File::open(path).and_then(|mut file| std::io::copy(&mut file, &mut std::io::sink())).is_ok()
}

/// Its Hidden and System marks.
pub(super) fn marks(about: &fs::Metadata) -> u32 {
    about.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
}

/// What goes in: all that git follows or does not ignore, as it is on disk now.
fn list(git: &Git, head: Option<&str>) -> anyhow::Result<Listed> {
    let in_head: HashSet<String> = match head {
        Some(head) => git.pieces(&["ls-tree", "-r", "-z", "--name-only", "--full-tree", head])?.into_iter().collect(),
        None => HashSet::new(),
    };
    // "100644 sha stage\tpath". In the middle of a merge each one comes up to three times.
    let mut followed: Vec<(String, String)> = git
        .pieces(&["ls-files", "-z", "--stage"])?
        .iter()
        .filter_map(|line| {
            let (about, path) = line.split_once('\t')?;
            Some((path.to_string(), about.split(' ').next()?.to_string()))
        })
        .collect();
    followed.dedup_by(|one, other| one.0 == other.0);
    // Those sparse checkout keeps off the disk, marked with an "S".
    let marked = git.pieces(&["ls-files", "-z", "-v"])?;
    let skipped: HashSet<&str> = marked.iter().filter_map(|line| line.strip_prefix("S ").or(line.strip_prefix("s "))).collect();
    let new = git.pieces(&["ls-files", "-z", "--others", "--exclude-standard"])?;
    let new = new.into_iter().map(|path| (path, "100644".to_string()));
    let tracked: HashSet<String> = followed.iter().map(|file| file.0.clone()).collect();
    let (mut files, mut left_out, mut attributes, mut large) = (vec![], vec![], vec![], vec![]);
    let mut folders = Folders::new(git.folder);
    for (path, mode) in followed.into_iter().chain(new) {
        anyhow::ensure!(!git.stopped(), "git took too long");
        // Another project inside: git gives a new one as a folder, and one it follows as a single entry.
        if path.ends_with('/') || mode == "160000" {
            let folder = format!("{}/", path.trim_end_matches('/'));
            left_out.push((folder, Why::OwnGit));
            continue;
        }
        let about = match fs::symlink_metadata(git.folder.join(&path)) {
            Ok(about) => about,
            // One that is in git and is not on the disk: deleted, unless git was told to leave it off.
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                if skipped.contains(path.as_str()) {
                    left_out.push((path, Why::Skipped));
                }
                continue;
            }
            Err(_) => {
                left_out.push((path, Why::Unread));
                continue;
            }
        };
        if about.is_dir() {
            continue;
        }
        if marks(&about) != 0 {
            attributes.push((path.clone(), marks(&about)));
        }
        if about.is_symlink() || folders.behind_a_link(&path) {
            left_out.push((path, Why::Link));
        } else if !in_head.contains(&path) && looks_secret(&path) {
            left_out.push((path, Why::Secret));
        } else if about.len() <= TOO_BIG {
            files.push((path, mode));
        } else if !in_head.contains(&path) && !tracked.contains(&path) {
            left_out.push((path, Why::TooBig));
        } else if can_read(&git.folder.join(&path)) {
            large.push((path, mode));
        } else {
            left_out.push((path, Why::Unread));
        }
    }
    // A large one that git follows goes in only if git already holds just what it says: nothing that size is written.
    let paths: Vec<&str> = large.iter().map(|file| file.0.as_str()).collect();
    let names = hashes(git, &paths)?;
    let mut held = vec![];
    if !names.is_empty() {
        let asked: String = names.iter().map(|name| format!("{name}\n")).collect();
        let said = git.run(&["cat-file", "--batch-check"], asked.as_bytes())?;
        for ((file, name), answer) in large.into_iter().zip(names).zip(String::from_utf8_lossy(&said).lines()) {
            if answer.ends_with(" missing") {
                left_out.push((file.0, Why::TooBig));
            } else {
                held.push((file.0, file.1, name));
            }
        }
    }
    Ok(Listed { files, held, left_out, attributes })
}

/// Which folders of the project are a way out to somewhere else.
pub(super) struct Folders<'a> {
    root: &'a Path,
    seen: HashMap<PathBuf, bool>,
}

impl<'a> Folders<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root, seen: HashMap::new() }
    }

    /// Whether one of the folders that path goes through is a link: what is there is not the project's.
    pub fn behind_a_link(&mut self, path: &str) -> bool {
        let mut folder = self.root.to_path_buf();
        let parts: Vec<&str> = path.split('/').collect();
        parts[..parts.len().saturating_sub(1)].iter().any(|part| {
            folder.push(part);
            *self.seen.entry(folder.clone()).or_insert_with(|| {
                fs::symlink_metadata(&folder).is_ok_and(|about| about.is_symlink())
            })
        })
    }
}

/// Whether the name of a file says it holds something secret.
pub(crate) fn looks_secret(path: &str) -> bool {
    const ENDINGS: [&str; 11] =
        [".env", ".pem", ".key", ".pfx", ".p12", ".p8", ".ppk", ".crt", ".cer", ".jks", ".keystore"];
    const NAMES: [&str; 11] = [
        "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", ".netrc", ".npmrc", ".pypirc", "credentials", "credentials.json",
        "secrets.json", "secrets.yaml",
    ];
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    ENDINGS.iter().any(|ending| name.ends_with(ending))
        || NAMES.contains(&name.as_str())
        || name.starts_with(".env.")
        || matches!(name.as_str(), "secrets.yml" | "secrets.toml" | ".git-credentials")
}

/// The names of the contents of each file, in the same order. Nothing is written.
pub(super) fn hashes(git: &Git, paths: &[&str]) -> anyhow::Result<Vec<String>> {
    named(git, &["hash-object", "--no-filters", "--stdin-paths"], paths)
}

/// What that order of git answers of each of those files.
fn named(git: &Git, order: &[&str], paths: &[&str]) -> anyhow::Result<Vec<String>> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    // Byte by byte: no filter or line ending of the project's comes in between.
    let entries: String = paths.iter().map(|path| format!("{path}\n")).collect();
    let said = git.run(order, entries.as_bytes())?;
    let names: Vec<String> = String::from_utf8_lossy(&said).lines().map(String::from).collect();
    anyhow::ensure!(names.len() == paths.len(), "git did not name every file");
    Ok(names)
}

/// An index that is thrown away afterwards.
struct Index(PathBuf);

impl Drop for Index {
    fn drop(&mut self) {
        fs::remove_file(&self.0).ok();
    }
}

/// Puts the contents of each file in git, byte by byte, and gives its name; one that cannot be read gets none.
fn store(git: &Git, paths: &[&str]) -> anyhow::Result<Vec<Option<String>>> {
    let large = |path: &str| fs::metadata(git.folder.join(path)).is_ok_and(|about| about.len() >= LARGE);
    let (mut alone, mut together): (Vec<usize>, Vec<usize>) = (0..paths.len()).partition(|ix| large(paths[*ix]));
    if together.len() < A_FEW {
        alone.append(&mut together);
    }
    let mut names = vec![None; paths.len()];
    for (which, how) in [(alone, store_each as fn(&Git, &[&str]) -> _), (together, store_in_a_pack)] {
        let paths: Vec<&str> = which.iter().map(|ix| paths[*ix]).collect();
        for (ix, name) in which.into_iter().zip(how(git, &paths)?) {
            names[ix] = name;
        }
    }
    Ok(names)
}

/// As `store`, but what git already has is not written: otherwise each one would cost a copy of the project.
fn store_new(git: &Git, paths: &[&str]) -> anyhow::Result<Vec<Option<String>>> {
    // One that another program has locked stops git naming them: the long way leaves it out.
    let Ok(names) = hashes(git, paths) else { return store(git, paths) };
    if names.is_empty() {
        return Ok(vec![]);
    }
    let asked: String = names.iter().map(|name| format!("{name}\n")).collect();
    let said = git.run(&["cat-file", "--batch-check"], asked.as_bytes())?;
    let said = String::from_utf8_lossy(&said);
    let new: Vec<usize> = said.lines().enumerate().filter(|line| line.1.ends_with(" missing")).map(|line| line.0).collect();
    let mut all: Vec<Option<String>> = names.into_iter().map(Some).collect();
    let asked: Vec<&str> = new.iter().map(|ix| paths[*ix]).collect();
    for (ix, name) in new.into_iter().zip(store(git, &asked)?) {
        all[ix] = name;
    }
    Ok(all)
}

/// Each as an object of its own. One that git already has is not written again, and cut off it leaves the others.
fn store_each(git: &Git, paths: &[&str]) -> anyhow::Result<Vec<Option<String>>> {
    let write = |paths: &[&str]| named(git, &["hash-object", "-w", "--no-filters", "--stdin-paths"], paths);
    match write(paths) {
        Ok(names) => Ok(names.into_iter().map(Some).collect()),
        Err(error) if git.stopped() => Err(error),
        Err(_) => {
            // One that another program has locked stops git: it is left out, and the rest are kept.
            let read: Vec<bool> = paths.iter().map(|path| can_read(&git.folder.join(path))).collect();
            let there: Vec<&str> = paths.iter().zip(&read).filter(|one| *one.1).map(|one| *one.0).collect();
            let mut names = write(&there)?.into_iter();
            Ok(read.into_iter().map(|read| read.then(|| names.next()).flatten()).collect())
        }
    }
}

/// All in one pack with `fast-import`, where `hash-object` makes a file of each, many times slower on Windows.
fn store_in_a_pack(git: &Git, paths: &[&str]) -> anyhow::Result<Vec<Option<String>>> {
    if paths.is_empty() {
        return Ok(vec![]);
    }
    let mut read = vec![false; paths.len()];
    let said = git.fed(&["fast-import", "--quiet"], CLOSES, |into| {
        let mut into = BufWriter::new(into);
        for ((mark, path), read) in (1..).zip(paths).zip(&mut read) {
            // What was written so far stays in git, and the next time there is less to do.
            if git.stopped() {
                break;
            }
            // One that another program has locked is left out, and the rest are kept.
            let Ok(bytes) = fs::read(git.folder.join(path)) else { continue };
            *read = true;
            let sent = writeln!(into, "blob")
                .and_then(|()| writeln!(into, "mark :{mark}"))
                .and_then(|()| writeln!(into, "data {}", bytes.len()))
                .and_then(|()| into.write_all(&bytes))
                .and_then(|()| writeln!(into))
                .and_then(|()| writeln!(into, "get-mark :{mark}"));
            // git has gone: what it said is what counts.
            if sent.is_err() {
                break;
            }
        }
        into.flush().ok();
    })?;
    let said = String::from_utf8_lossy(&said);
    let mut names = said.lines();
    let all = read.iter().map(|read| read.then(|| names.next().map(String::from).context("git did not name every file")));
    all.map(Option::transpose).collect()
}

/// The tree of those files and of those already held. Also, those that could not be read.
fn write_tree(
    git: &Git,
    files: &[(String, String)],
    held: Vec<(String, String, String)>,
    light: bool,
) -> anyhow::Result<(String, Vec<String>)> {
    let paths: Vec<&str> = files.iter().map(|file| file.0.as_str()).collect();
    let (mut entries, mut unread) = (String::new(), vec![]);
    let names = if light { store_new(git, &paths)? } else { store(git, &paths)? };
    for ((path, mode), name) in files.iter().zip(names) {
        match name {
            Some(name) => entries += &format!("{mode} {name}\t{path}\0"),
            None => unread.push(path.clone()),
        }
    }
    entries.extend(held.iter().map(|(path, mode, name)| format!("{mode} {name}\t{path}\0")));
    let index = Index(std::env::temp_dir().join(format!("kiri-index-{}", uuid::Uuid::new_v4())));
    let apart = Git { index: Some(&index.0), ..*git };
    if !entries.is_empty() {
        apart.run(&["update-index", "-z", "--add", "--index-info"], entries.as_bytes())?;
    }
    Ok((apart.line(&["write-tree"])?, unread))
}

fn commit(git: &Git, tree: &str, shelf: Shelf) -> anyhow::Result<String> {
    let parent = git.line(&["rev-parse", "-q", "--verify", "HEAD^{commit}"]).ok().filter(|head| !head.is_empty());
    let mut args = vec!["commit-tree", tree, "-m", shelf.says()];
    if let Some(parent) = &parent {
        args.extend(["-p", parent]);
    }
    git.line(&args)
}

#[cfg(test)]
pub mod tests;

#[cfg(test)]
mod shelf_isolation_tests {
    use super::*;
    use crate::repo::pruebas::{guarda_todo, pon, repo_de_usar_y_tirar};

    #[test]
    fn turn_checkpoints_do_not_evict_refresh_checkpoints() {
        let base = repo_de_usar_y_tirar("shelf-isolation");
        pon(&base, "a.md", "v0\n");
        guarda_todo(&base, "first");
        let budget = Duration::from_secs(60);
        let refresh = take(&base, 7, Shelf::Refresh, 0, budget).unwrap().unwrap();
        for n in 1..=(KEPT_OF_TURNS + 3) {
            pon(&base, "a.md", &format!("v{n}\n"));
            take(&base, 7, Shelf::Turn, 0, budget).unwrap().unwrap();
        }
        let git = Git { folder: &base, index: None, until: Instant::now() + budget, stop: None };
        let refreshes = numbers(&git, Shelf::Refresh, 7).unwrap();
        let turns = numbers(&git, Shelf::Turn, 7).unwrap();
        assert_eq!(refreshes.len(), 1);
        assert_eq!(refreshes[0].0, refresh.n);
        assert_eq!(turns.len(), KEPT_OF_TURNS);
    }
}
