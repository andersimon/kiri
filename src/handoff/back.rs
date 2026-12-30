//! Going back to a checkpoint: what it would do to the files, said first, and then doing it. The one rule: what is
//! written over or sent to the Recycle Bin is, byte for byte, in a copy made just before. What is in no copy is left as
//! it is, and so is all that is outside the folder of the project. HEAD, the branch, the index, the stash and the hooks
//! are not touched.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use rust_i18n::t;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_ARCHIVE, SetFileAttributesW};

use super::away_files::holds_something;
use super::checkpoint::{self, Checkpoint, Folders, Shelf, Why, hashes, looks_secret, marks};
use super::folded;
use super::git::{self, Git};
use crate::guardado::insiste;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// It says something else now.
    Rewritten,
    /// It is not there now.
    Returns,
    /// It was made since.
    Recycled,
}

/// Why something that differs is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stays {
    /// What is there now is in no copy.
    NotSaved,
    /// It is, or is reached through, a way out to somewhere else.
    Link,
    /// It is inside a folder with a git of its own.
    OtherGit,
    /// Something that has to stay is where it would go, or it where something else would.
    InTheWay,
    /// Windows or git would take its name for something else.
    BadName,
    /// The checkpoint never held it.
    NotInIt(Why),
    /// It was in the last commit when the checkpoint was made, though not on the disk.
    InTheCommit,
    /// Git follows two names that Windows takes for one file.
    SameName,
    /// It is read-only.
    ReadOnly,
}

/// One thing to do to one file.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// From the top of the repository, with "/".
    pub path: String,
    pub change: Change,
    /// The contents there now and the ones wanted, by git's names for them.
    from: Option<String>,
    to: Option<String>,
    /// The Hidden and System marks it has, or had, to keep them.
    marks: u32,
}

#[derive(Debug, Clone)]
pub struct Plan {
    project: PathBuf,
    thread: u64,
    target: Checkpoint,
    /// The commit of how the files were when it was looked at.
    pub saved: String,
    /// What goes to the Recycle Bin, first, and then what is written.
    pub steps: Vec<Step>,
    pub stays: Vec<(String, Stays)>,
    /// How many differ outside the folder of the project.
    pub outside: usize,
    /// There have been commits or a change of branch since: putting the files back undoes those in them too.
    pub head_moved: bool,
    /// What neither the checkpoint nor the copy of now holds, by name, in the folder of the project.
    pub left: Vec<(String, Why)>,
    /// How many more git ignores there, a whole folder as one.
    pub ignored: usize,
}

impl Plan {
    /// The folder of the project it was made for.
    pub fn project(&self) -> &Path {
        &self.project
    }

    /// The top folder of the repository it is about.
    pub fn root(&self) -> &Path {
        &self.target.root
    }
}

/// Why the files were not put back.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    NoGit,
    /// The chat works in another folder than the checkpoint's.
    Moved,
    /// The checkpoint is no longer kept.
    Gone,
    /// Something changed after it was looked at. Nothing was touched.
    Changed,
    Git(String),
    /// It failed halfway, and all is as it was.
    Undone { why: String },
    /// It failed halfway, and these could not be put as they were. They are in the commit "saved".
    Half { why: String, saved: String, left: Vec<String> },
}

impl From<anyhow::Error> for Stop {
    fn from(error: anyhow::Error) -> Self {
        Stop::Git(format!("{error:#}"))
    }
}

/// How it sends a file to the Recycle Bin, with what it takes up. An error says why not, and then it is still there.
pub type Recycle<'a> = &'a dyn Fn(&Path, u64) -> Result<(), String>;

/// What going back to `target` would do. It touches no file.
pub fn plan(project: &Path, thread: u64, target: &Checkpoint, budget: Duration) -> Result<Plan, Stop> {
    look(project, thread, target, Shelf::Look, budget)
}

/// The same, keeping how the files are now on that shelf.
fn look(project: &Path, thread: u64, target: &Checkpoint, shelf: Shelf, budget: Duration) -> Result<Plan, Stop> {
    let until = Instant::now() + budget;
    let root = git::root(project)?.ok_or(Stop::NoGit)?;
    if folded(&root.to_string_lossy()) != folded(&target.root.to_string_lossy()) {
        return Err(Stop::Moved);
    }
    let git = Git { folder: &root, index: None, until, stop: None };
    let commit = format!("{}^{{commit}}", target.commit);
    git.run(&["cat-file", "-e", &commit], b"").map_err(|_| Stop::Gone)?;
    let prefix = Git { folder: project, ..git }.line(&["rev-parse", "--show-prefix"])?;
    let left = until.saturating_duration_since(Instant::now());
    let now = checkpoint::take(project, thread, shelf, 0, left)?.ok_or(Stop::NoGit)?;
    let (then, is) = (tree(&git, &target.commit)?, tree(&git, &now.commit)?);
    let Compared { steps, stays, outside } = compare(&git, target, &now, &then, &is, &prefix)?;
    let head_moved = target.head.is_some() && target.head != now.head;
    let (left, ignored) = left_out(target, &now, &prefix);
    let (project, target) = (project.to_path_buf(), target.clone());
    Ok(Plan { project, thread, target, saved: now.commit, steps, stays, outside, head_moved, left, ignored })
}

/// What is in neither, by name, and how many more are only ignored. A secret among the ignored is named too.
fn left_out(then: &Checkpoint, now: &Checkpoint, prefix: &str) -> (Vec<(String, Why)>, usize) {
    let (prefix, lups) = (folded(prefix), folded(&format!("{prefix}.lup/")));
    let ours = |path: &str| folded(path).starts_with(&prefix) && !folded(path).starts_with(&lups);
    let mut named: BTreeMap<String, Why> = BTreeMap::new();
    for (path, why) in then.left_out.iter().chain(&now.left_out).filter(|one| ours(&one.0)) {
        named.insert(path.clone(), *why);
    }
    let mut ignored = BTreeSet::new();
    for path in then.ignored.iter().chain(&now.ignored).filter(|path| ours(path)) {
        if looks_secret(path) {
            named.insert(path.clone(), Why::Secret);
        } else if !named.contains_key(path) {
            ignored.insert(folded(path));
        }
    }
    (named.into_iter().collect(), ignored.len())
}

/// Does what was said. It looks again first, and if anything differs from what was said nothing is touched. If one
/// thing fails, what had been done is undone.
pub fn apply(seen: &Plan, recycle: Recycle, budget: Duration) -> Result<(), Stop> {
    does(seen, None, recycle, budget).map(drop)
}

/// A file, from the top of the repository, and what was written there: nothing, if it went to the Recycle Bin.
pub type Written = (String, Option<Vec<u8>>);

/// The same for those files alone. Only they have to be as they were shown: the rest is not touched. It says what each
/// one was left saying.
pub fn apply_only(
    seen: &Plan,
    chosen: &BTreeSet<String>,
    recycle: Recycle,
    budget: Duration,
) -> Result<Vec<Written>, Stop> {
    does(seen, Some(chosen), recycle, budget)
}

fn does(
    seen: &Plan,
    chosen: Option<&BTreeSet<String>>,
    recycle: Recycle,
    budget: Duration,
) -> Result<Vec<Written>, Stop> {
    // How they are now is saved first, where it is kept: it is what "halfway" names.
    let again = look(&seen.project, seen.thread, &seen.target, Shelf::BeforeBack, budget)?;
    let of_these = |steps: &[Step]| -> Vec<Step> {
        steps.iter().filter(|step| chosen.is_none_or(|chosen| chosen.contains(&step.path))).cloned().collect()
    };
    let steps = of_these(&again.steps);
    let changed = match chosen {
        None => again.steps != seen.steps || again.stays != seen.stays || again.head_moved != seen.head_moved,
        Some(chosen) => steps.len() != chosen.len() || steps != of_these(&seen.steps),
    };
    if changed {
        return Err(Stop::Changed);
    }
    let root = git::root(&seen.project)?.ok_or(Stop::NoGit)?;
    let git = Git { folder: &root, index: None, until: Instant::now() + budget, stop: None };
    // All it will need is read before anything is touched.
    let names = steps.iter().flat_map(|step| step.from.iter().chain(&step.to)).map(String::as_str);
    let contents = blobs(&git, &names.collect())?;
    for (done, step) in steps.iter().enumerate() {
        if let Err(why) = one(&root, step, &contents, recycle) {
            return Err(undo(&root, &steps[..done], &contents, why, &again.saved));
        }
    }
    let folder = Git { folder: &seen.project, ..git }.line(&["rev-parse", "--show-prefix"])?;
    let top = at(&root, folder.trim_end_matches('/'));
    for step in steps.iter().filter(|step| step.change == Change::Recycled) {
        remove_emptied(&at(&root, &step.path), &top);
    }
    let said = |step: Step| (step.path, step.to.map(|to| contents[&to].clone()));
    Ok(steps.into_iter().map(said).collect())
}

/// Each file of a commit, with git's name for its contents.
fn tree(git: &Git, commit: &str) -> anyhow::Result<BTreeMap<String, String>> {
    let entries = git.pieces(&["ls-tree", "-r", "-z", "--full-tree", commit])?;
    let file = |entry: &String| {
        // "100644 blob name\tpath"
        let (about, path) = entry.split_once('\t')?;
        let mut about = about.split(' ').skip(1);
        (about.next()? == "blob").then(|| Some((path.to_string(), about.next()?.to_string())))?
    };
    Ok(entries.iter().filter_map(file).collect())
}

/// Git's name for a file with nothing in it: two of those are not the same file under another name.
const EMPTY: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";

/// Steps that only make sense together, by their place in the list.
pub struct Lot {
    pub steps: Vec<usize>,
    /// The one that comes back and the one that goes are one file under two names.
    pub renamed: Option<(usize, usize)>,
}

/// What goes together: a file and the name it had, or one that cannot be written before another has gone.
pub fn lots(steps: &[&Step]) -> Vec<Lot> {
    let mut of: Vec<usize> = (0..steps.len()).collect();
    let join = |of: &mut Vec<usize>, one: usize, other: usize| {
        let (keep, gone) = (of[one], of[other]);
        of.iter_mut().filter(|lot| **lot == gone).for_each(|lot| *lot = keep);
    };
    let low: Vec<String> = steps.iter().map(|step| folded(&step.path)).collect();
    let under = |inner: &str, outer: &str| inner.strip_prefix(outer).is_some_and(|rest| rest.starts_with('/'));
    let mut renames = vec![];
    for (gone, step) in steps.iter().enumerate().filter(|one| one.1.change == Change::Recycled) {
        for written in (0..steps.len()).filter(|ix| steps[*ix].change != Change::Recycled) {
            let (one, other) = (&low[gone], &low[written]);
            if one == other || under(one, other) || under(other, one) {
                join(&mut of, gone, written);
            }
        }
        // The same contents, and only one of each: with more there is no telling which was which.
        let Some(says) = step.from.as_deref().filter(|says| *says != EMPTY) else { continue };
        let same = |change: Change| {
            let says = Some(says);
            (0..steps.len()).filter(move |ix| {
                let step = steps[*ix];
                step.change == change && if change == Change::Returns { step.to.as_deref() == says } else { step.from.as_deref() == says }
            })
        };
        let back: Vec<usize> = same(Change::Returns).collect();
        if let [back] = back[..]
            && same(Change::Recycled).count() == 1
        {
            join(&mut of, gone, back);
            renames.push((back, gone));
        }
    }
    let lots: BTreeSet<usize> = of.iter().copied().collect();
    let lot = |id: usize| {
        let inside: Vec<usize> = (0..steps.len()).filter(|ix| of[*ix] == id).collect();
        let renamed = renames.iter().find(|one| inside.len() == 2 && inside.contains(&one.0) && inside.contains(&one.1));
        Lot { renamed: renamed.copied(), steps: inside }
    };
    lots.into_iter().map(lot).collect()
}

/// A path from the top of the repository, as Windows writes it.
pub(super) fn at(root: &Path, path: &str) -> PathBuf {
    root.components().chain(Path::new(path).components()).collect()
}

/// Whether Windows or git would take one of its parts for something else than a file of that name.
pub fn bad_name(path: &str) -> bool {
    path.split('/').any(|part| {
        let lower = part.to_lowercase();
        let stem = lower.split('.').next().unwrap_or_default().trim_end();
        let numbered = (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.len() == 4
            && stem.ends_with(|last: char| last.is_ascii_digit() && last != '0');
        matches!(part, "" | "." | "..")
            || part.ends_with(['.', ' '])
            || part.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            || part.chars().any(char::is_control)
            // "git~1" is what Windows calls ".git" in short.
            || lower == ".git"
            || lower.starts_with("git~")
            || matches!(stem, "con" | "prn" | "aux" | "nul")
            || numbered
    })
}

/// Why that path must not be reached at all.
fn refused(root: &Path, path: &str) -> Option<Stays> {
    if bad_name(path) {
        return Some(Stays::BadName);
    }
    let mut here = root.to_path_buf();
    for part in path.split('/') {
        here.push(part);
        let Ok(about) = fs::symlink_metadata(&here) else { break };
        if about.is_symlink() {
            return Some(Stays::Link);
        }
        if about.is_dir() && fs::symlink_metadata(here.join(".git")).is_ok() {
            return Some(Stays::OtherGit);
        }
    }
    None
}

#[derive(Debug, PartialEq)]
enum Disk {
    Nothing,
    File,
    Folder,
    Other,
}

fn disk(path: &Path) -> Disk {
    match fs::symlink_metadata(path) {
        Ok(about) if about.is_symlink() => Disk::Other,
        Ok(about) if about.is_dir() => Disk::Folder,
        Ok(about) if about.is_file() => Disk::File,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Disk::Nothing,
        _ => Disk::Other,
    }
}

/// Whether all there is under that folder is going away, so that a file can take its place.
fn all_goes(root: &Path, folder: &str, goes: &HashMap<String, &str>) -> bool {
    let Ok(entries) = fs::read_dir(at(root, folder)) else { return false };
    entries.into_iter().all(|entry| {
        let Ok(entry) = entry else { return false };
        let Ok(kind) = entry.file_type() else { return false };
        let path = format!("{folder}/{}", entry.file_name().to_string_lossy());
        match () {
            _ if kind.is_symlink() || entry.file_name().eq_ignore_ascii_case(".git") => false,
            _ if kind.is_dir() => all_goes(root, &path, goes),
            _ => goes.contains_key(&folded(&path)),
        }
    })
}

struct Compared {
    steps: Vec<Step>,
    stays: Vec<(String, Stays)>,
    outside: usize,
}

/// What has to be done for the files of the project's folder to be as in `then`, being as in `is`.
fn compare(
    git: &Git,
    target: &Checkpoint,
    now: &Checkpoint,
    then: &BTreeMap<String, String>,
    is: &BTreeMap<String, String>,
    prefix: &str,
) -> anyhow::Result<Compared> {
    let root = git.folder;
    // What Lup keeps in the project is nobody's to put back.
    let lups = folded(&format!("{prefix}.lup/"));
    let prefix = folded(prefix);
    // What was in the last commit then was not made since, whether or not it was on the disk.
    let committed = match &target.head {
        Some(head) => tree(git, head)?,
        None => BTreeMap::new(),
    };
    let committed: HashMap<String, &String> = committed.iter().map(|(path, name)| (folded(path), name)).collect();
    let inside = |path: &str| folded(path).starts_with(&prefix);
    let ours = |path: &str| inside(path) && !folded(path).starts_with(&lups);
    // What was there then, though in no checkpoint, has not been made since.
    let since: Vec<&str> = is
        .keys()
        .filter(|path| !then.contains_key(*path) && !target.was_there(path))
        .map(String::as_str)
        .collect();
    let made: Vec<&str> = since.iter().copied().filter(|path| !committed.contains_key(&folded(path))).collect();
    let differ: Vec<&str> =
        then.iter().filter(|(path, name)| is.get(*path) != Some(name)).map(|(path, _)| path.as_str()).collect();
    let outside = made.iter().chain(&differ).filter(|path| !inside(path)).count();
    let mut made: BTreeSet<&str> = made.into_iter().filter(|path| ours(path)).collect();
    let mut wanted: BTreeSet<&str> = differ.into_iter().filter(|path| ours(path)).collect();
    // One made since with the name of one from then in other capitals is the same file to Windows: it goes, and the one
    // from then is written again.
    let goes: HashMap<String, &str> = made.iter().map(|path| (folded(path), *path)).collect();
    wanted.extend(then.keys().map(String::as_str).filter(|path| ours(path) && goes.contains_key(&folded(path))));

    let mut stays: BTreeMap<String, Stays> = BTreeMap::new();
    // Two names that git follows and Windows takes for one file: neither is touched.
    let mut doubled: HashSet<String> = HashSet::new();
    for tree in [then, is] {
        let mut seen = HashSet::new();
        doubled.extend(tree.keys().map(|path| folded(path)).filter(|path| !seen.insert(path.clone())));
    }
    let both: BTreeSet<&str> = then.keys().chain(is.keys()).map(String::as_str).filter(|path| ours(path)).collect();
    let differs: HashSet<String> =
        both.iter().filter(|path| then.get(**path) != is.get(**path)).map(|path| folded(path)).collect();
    for path in both.iter().filter(|path| doubled.contains(&folded(path)) && differs.contains(&folded(path))) {
        stays.insert(path.to_string(), Stays::SameName);
    }
    made.retain(|path| !doubled.contains(&folded(path)));
    wanted.retain(|path| !doubled.contains(&folded(path)));
    // What the copy made now could not hold is not to be touched either.
    for (path, why) in &now.left_out {
        if matches!(why, Why::TooBig | Why::Unread) && (made.contains(path.as_str()) || wanted.contains(path.as_str())) {
            stays.insert(path.clone(), Stays::NotInIt(*why));
        }
    }
    for path in made.iter().chain(&wanted) {
        if let Some(why) = refused(root, path) {
            stays.insert(path.to_string(), why);
        }
    }
    let files: Vec<&str> = made
        .iter()
        .chain(&wanted)
        .copied()
        .filter(|path| !stays.contains_key(*path) && disk(&at(root, path)) == Disk::File)
        .collect();
    let there: HashMap<&str, String> = files.iter().copied().zip(hashes(git, &files)?).collect();

    let mut recycled = vec![];
    for &path in &made {
        if stays.contains_key(path) {
            continue;
        }
        match disk(&at(root, path)) {
            Disk::Nothing => {}
            Disk::File if read_only(&at(root, path)) => _ = stays.insert(path.into(), Stays::ReadOnly),
            Disk::File if is.get(path) == there.get(path) => recycled.push(path),
            Disk::File => _ = stays.insert(path.into(), Stays::NotSaved),
            _ => _ = stays.insert(path.into(), Stays::InTheWay),
        }
    }
    let goes: HashMap<String, &str> = recycled.iter().map(|path| (folded(path), *path)).collect();

    let mut written = vec![];
    for &path in &wanted {
        if stays.contains_key(path) {
            continue;
        }
        let twin = goes.get(&folded(path)).copied();
        let step = |change, from: Option<&String>| {
            let marks = marks_of(root, target, path);
            Some(Step { path: path.into(), change, from: from.cloned(), to: then.get(path).cloned(), marks })
        };
        let found = match disk(&at(root, path)) {
            Disk::Nothing => {
                // A file where one of its folders has to be: only if that file is going.
                let above = path.match_indices('/').map(|(end, _)| &path[..end]);
                let held = above.into_iter().any(|one| {
                    disk(&at(root, one)) == Disk::File && !goes.contains_key(&folded(one))
                });
                (!held).then(|| step(Change::Returns, None)).ok_or(Stays::InTheWay)
            }
            Disk::File => match twin {
                // It is that other one, which goes first.
                Some(twin) if is.get(twin) == there.get(path) => Ok(step(Change::Returns, None)),
                Some(_) => Err(Stays::NotSaved),
                None if then.get(path) == there.get(path) => Ok(None),
                None if is.get(path) == there.get(path) && read_only(&at(root, path)) => Err(Stays::ReadOnly),
                None if is.get(path) == there.get(path) => Ok(step(Change::Rewritten, there.get(path))),
                None => Err(Stays::NotSaved),
            },
            Disk::Folder if all_goes(root, path, &goes) => Ok(step(Change::Returns, None)),
            _ => Err(Stays::InTheWay),
        };
        match found {
            Ok(step) => written.extend(step),
            Err(why) => _ = stays.insert(path.into(), why),
        }
    }

    // What would make room for one that stays, or is the same file as it, stays too.
    let held: Vec<String> = wanted.iter().filter(|path| stays.contains_key(**path)).map(|path| folded(path)).collect();
    let mut steps = vec![];
    for path in recycled {
        let low = folded(path);
        let needed = held.iter().any(|one| {
            low == *one || low.strip_prefix(one).is_some_and(|rest| rest.starts_with('/'))
        });
        if needed {
            stays.insert(path.into(), Stays::InTheWay);
        } else {
            let from = there.get(path).cloned();
            let marks = marks_of(root, target, path);
            steps.push(Step { path: path.into(), change: Change::Recycled, from, to: None, marks });
        }
    }
    steps.extend(written);

    // Those of the last commit that are back on the disk saying something else: they stay, and that is said.
    let held: BTreeSet<String> = then.keys().map(|path| folded(path)).collect();
    for path in since.iter().filter(|path| ours(path)) {
        let low = folded(path);
        if !held.contains(&low) && committed.get(&low).is_some_and(|name| is.get(*path) != Some(*name)) {
            stays.insert(path.to_string(), Stays::InTheCommit);
        }
    }

    // Those from then, and those made since that no copy holds. Of a repository of its own, inside, none of it is.
    let mut folders = Folders::new(root);
    for (path, why) in target.left_out.iter().chain(&now.left_out) {
        let there = match why {
            Why::Secret | Why::TooBig | Why::Unread => disk(&at(root, path)) == Disk::File,
            Why::OwnGit => holds_something(&at(root, path)),
            Why::Link | Why::Skipped => false,
        };
        // Behind a link git lists a repository as one inside, round and round if it leads up: none of that is here.
        if there && ours(path) && !folders.behind_a_link(path) {
            stays.entry(path.clone()).or_insert(Stays::NotInIt(*why));
        }
    }
    Ok(Compared { steps, stays: stays.into_iter().collect(), outside })
}

fn read_only(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|about| about.permissions().readonly())
}

/// The marks of the file that is there, or, if there is none, the ones it had when the checkpoint was made.
fn marks_of(root: &Path, target: &Checkpoint, path: &str) -> u32 {
    let then = || target.attributes.iter().find(|(one, _)| one == path).map_or(0, |one| one.1);
    fs::symlink_metadata(at(root, path)).map_or_else(|_| then(), |about| marks(&about))
}

/// The contents git keeps under each of those names.
fn blobs(git: &Git, names: &BTreeSet<&str>) -> anyhow::Result<HashMap<String, Vec<u8>>> {
    let asked: String = names.iter().map(|name| format!("{name}\n")).collect();
    let said = git.run(&["cat-file", "--batch"], asked.as_bytes())?;
    let mut rest = &said[..];
    let mut contents = HashMap::new();
    // "name blob size\n", the contents and "\n".
    for name in names {
        let short = "git did not name every file";
        let end = rest.iter().position(|byte| *byte == b'\n').context(short)?;
        let head = std::str::from_utf8(&rest[..end])?;
        let size: usize = head.rsplit(' ').next().context(short)?.parse()?;
        let bytes = rest.get(end + 1..end + 1 + size).context(short)?;
        contents.insert(name.to_string(), bytes.to_vec());
        rest = rest.get(end + size + 2..).context(short)?;
    }
    Ok(contents)
}

/// Whether the file says just that.
fn says(path: &Path, bytes: &[u8]) -> bool {
    fs::read(path).is_ok_and(|there| there == bytes)
}

/// Puts its Hidden and System marks on a file.
fn mark(path: &Path, marks: u32) -> io::Result<()> {
    if marks == 0 {
        return Ok(());
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the name ends in zero.
    let done = unsafe { SetFileAttributesW(path.as_ptr(), marks | FILE_ATTRIBUTE_ARCHIVE) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Writes it whole or not at all: beside it first, and then in its place.
fn put(path: &Path, bytes: &[u8], marks: u32) -> io::Result<()> {
    let beside = path.with_file_name(format!(".lup-back-{}.tmp", uuid::Uuid::new_v4()));
    let done = fs::write(&beside, bytes)
        .and_then(|()| mark(&beside, marks))
        .and_then(|()| insiste(10, || fs::rename(&beside, path)));
    if done.is_err() {
        fs::remove_file(&beside).ok();
    }
    done
}

/// Takes away a folder that holds nothing but folders. With a file anywhere inside, it is an error.
pub fn remove_bare(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        remove_bare(&entry.path())?;
    }
    fs::remove_dir(folder)
}

/// Makes way for a file where there is none.
fn clear(path: &Path) -> io::Result<()> {
    match disk(path) {
        Disk::Nothing => {}
        Disk::Folder => remove_bare(path)?,
        _ => return Err(io::ErrorKind::AlreadyExists.into()),
    }
    path.parent().map_or(Ok(()), fs::create_dir_all)
}

/// The folders that a file that has gone leaves empty, up to the project's. If one of them has become a link since, what
/// is under it is somewhere else and the link is the person's: none is taken away.
fn remove_emptied(file: &Path, top: &Path) {
    let above = file.ancestors().skip(1).take_while(|folder| *folder != top && folder.starts_with(top));
    let is_link = |folder: &Path| fs::symlink_metadata(folder).is_ok_and(|about| about.is_symlink());
    if above.clone().any(is_link) {
        return;
    }
    for folder in above {
        // One with something in it stays, and so do those above.
        if fs::remove_dir(folder).is_err() {
            return;
        }
    }
}

/// One step, only if what is there is still what was seen.
fn one(
    root: &Path,
    step: &Step,
    contents: &HashMap<String, Vec<u8>>,
    recycle: Recycle,
) -> Result<(), String> {
    let path = at(root, &step.path);
    let changed = || t!("handoff.back.changed_file", path = step.path.clone()).into_owned();
    let failed = |error: io::Error| t!("undo.not_written", path = step.path.clone(), error = error).into_owned();
    if refused(root, &step.path).is_some() {
        return Err(changed());
    }
    match &step.from {
        Some(from) if !says(&path, &contents[from]) => return Err(changed()),
        Some(from) if step.to.is_none() => return recycle(&path, contents[from].len() as u64),
        Some(_) => {}
        None => clear(&path).map_err(failed)?,
    }
    match &step.to {
        Some(to) => put(&path, &contents[to], step.marks).map_err(failed),
        None => Ok(()),
    }
}

/// Puts back what had been done, the last first. What has changed again meanwhile is not written over.
fn undo(root: &Path, done: &[Step], contents: &HashMap<String, Vec<u8>>, why: String, saved: &str) -> Stop {
    let mut left = vec![];
    for step in done.iter().rev() {
        // A folder may have become a link since it was done: nothing is read or written behind it.
        if refused(root, &step.path).is_some() {
            left.push(step.path.clone());
            continue;
        }
        let path = at(root, &step.path);
        let back = match (&step.from, &step.to) {
            (from, Some(to)) if says(&path, &contents[to]) => match from {
                Some(from) => put(&path, &contents[from], step.marks),
                // It was put there just now, and it is in the checkpoint.
                None => fs::remove_file(&path).inspect(|()| remove_emptied(&path, root)),
            },
            (Some(from), None) => clear(&path).and_then(|()| put(&path, &contents[from], step.marks)),
            _ => Err(io::ErrorKind::Other.into()),
        };
        if back.is_err() {
            left.push(step.path.clone());
        }
    }
    if left.is_empty() { Stop::Undone { why } } else { Stop::Half { why, saved: saved.into(), left } }
}

#[cfg(test)]
mod tests;
