//! The files `/away` keeps before it starts, so that there is a way back from all it does with nobody in front: a
//! checkpoint of each repository among the folders it is told of, on a shelf of their own, written down in Lup's own
//! folder so that going back outlives Lup. Going back is `back.rs`'s. Here too, the rule of the wait: while they are
//! being kept, nothing goes to the AI.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::checkpoint::{self, Checkpoint, Folders, MONTH, Shelf, Why};
use super::git::{self, Git};
use super::folded;
use crate::gasto::fecha;
use crate::piezas::ahora;

/// How long all of them may take to be kept. A first time of tens of thousands of files is a matter of minutes where
/// git writes each on its own; past this, `/away` does not start.
pub const BUDGET: Duration = Duration::from_secs(600);
/// A run is dated when all of it is kept, and each copy when it was made: what is offered is never a copy that may be gone.
const MARGIN: u64 = 3_600;
/// How many repositories inside the folders asked for are kept, each as one more folder.
const INSIDE: usize = 10;
/// How many runs before the latest one are kept written down.
const EARLIER: usize = 3;

/// What was kept for one folder. Two folders of one repository share the checkpoint, which is of all of it: going back
/// only touches the folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub folder: PathBuf,
    pub checkpoint: Checkpoint,
    /// A repository inside one of the folders asked for, kept though nobody named it.
    #[serde(default)]
    pub inside: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Taken {
    pub entries: Vec<Entry>,
    /// Those that are not there, have no git, or git leaves out: nothing of them is kept.
    pub passed_over: Vec<PathBuf>,
    /// What is in the folders kept and not in the copy, by name: repositories of their own first, and then new secret
    /// files, new files too big and those that could not be read.
    pub not_held: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Where the chat worked when they were kept. From another folder, nothing is put back.
    pub project: PathBuf,
    /// When, in seconds since 1970.
    pub made: u64,
    /// The files as they were before `/away`: what going back goes to.
    pub before: Vec<Entry>,
    /// Those taken again the last time it went on after being cut off.
    pub since: Vec<Entry>,
    /// The runs of `/away` before this one, the oldest first.
    pub earlier: Vec<Run>,
}

/// The files as one run of `/away` found them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    pub made: u64,
    pub before: Vec<Entry>,
}

impl Record {
    /// What there is to go back to, the latest run first, each with when it was: none that is no longer sure to be
    /// kept, nor one that kept nothing.
    pub fn runs(&self, now: u64) -> Vec<(u64, &[Entry])> {
        let earlier = self.earlier.iter().rev().map(|run| (run.made, &run.before[..]));
        let all = std::iter::once((self.made, &self.before[..])).chain(earlier);
        all.filter(|(made, entries)| !entries.is_empty() && now.saturating_sub(*made) < MONTH - MARGIN).collect()
    }

    /// What a new run leaves behind it, the oldest first. When they are too many, those in the middle are let go: the
    /// oldest is the way back to before all of it.
    fn behind(self, now: u64) -> Vec<Run> {
        let mut runs = self.earlier;
        runs.push(Run { made: self.made, before: self.before });
        runs.retain(|run| !run.before.is_empty() && now.saturating_sub(run.made) < MONTH - MARGIN);
        while runs.len() > EARLIER {
            runs.remove(1);
        }
        runs
    }
}

/// When a run was, as it is said: the time, with the day if it is not today. Both in this computer's time.
pub fn when(made: u64, now: u64) -> String {
    const DAY: u64 = 86_400;
    let time = format!("{}:{:02}", made % DAY / 3_600, made % 3_600 / 60);
    match (now / DAY).saturating_sub(made / DAY) {
        0 => t!("away.before", time = time),
        1 => t!("away.before_yesterday", time = time),
        _ => t!("away.before_day", day = fecha(made / DAY), time = time),
    }
    .into_owned()
}

/// Keeps the files of each of those folders as they are, with `budget` for all of them, and only until `stop` is set.
/// One that is not there, has no git, or that git leaves out, is passed over and said. Of those with git, all or none:
/// if one cannot be kept, that is an error. The repositories inside them are kept too, the first ten; one that cannot
/// be is named, with the new files the copy does not hold.
pub fn take(folders: &[PathBuf], thread: u64, budget: Duration, stop: Option<&AtomicBool>) -> anyhow::Result<Taken> {
    let until = Instant::now() + budget;
    let mut taken = Taken::default();
    let mut made: HashMap<String, Checkpoint> = HashMap::new();
    let mut within = Within::default();
    for folder in folders {
        let there = match fs::metadata(folder) {
            Ok(about) => about.is_dir(),
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            // It may well have git: that is not the same as not being there.
            Err(error) => return Err(error).context(folder.display().to_string()),
        };
        let root = if there { root_of(folder)? } else { None };
        let Some(root) = root else {
            taken.passed_over.push(folder.clone());
            continue;
        };
        let git = Git { folder: &root, index: None, until, stop };
        let prefix = Git { folder, ..git }.line(&["rev-parse", "--show-prefix"])?;
        // One a rule of git's leaves out, with nothing in it followed: there is nothing of it to keep. A repository
        // higher up, as one of the dotfiles in the home, can say that of the whole project.
        if !prefix.is_empty() && git.says(&["check-ignore", "--quiet", "--", &prefix])? {
            taken.passed_over.push(folder.clone());
            continue;
        }
        let repository = folded(&root.to_string_lossy());
        let checkpoint = match made.get(&repository) {
            Some(made) => made.clone(),
            None => {
                let left = until.saturating_duration_since(Instant::now());
                let one = checkpoint::take_unless(folder, thread, Shelf::Away, 0, left, stop)?;
                let one = one.context("git did not name every file")?;
                made.entry(repository).or_insert(one).clone()
            }
        };
        // Nor of one inside a project taken in whose own git is not there: the copy leaves that out whole.
        let inside = |out: &str| folded(&prefix).starts_with(&folded(out));
        if checkpoint.left_out.iter().any(|(out, why)| *why == Why::OwnGit && inside(out)) {
            taken.passed_over.push(folder.clone());
            continue;
        }
        within.of(&checkpoint, &prefix);
        taken.entries.push(Entry { folder: folder.clone(), checkpoint, inside: false });
    }
    let mut own = vec![];
    let mut kept = 0;
    while let Some((folder, link)) = within.repositories.pop_front() {
        if taken.entries.iter().any(|one| same(&one.folder, &folder)) {
            continue;
        }
        let repository = !link && git::root(&folder).ok().flatten().is_some_and(|root| same(&root, &folder));
        if repository && kept < INSIDE {
            let left = until.saturating_duration_since(Instant::now());
            if let Ok(Some(checkpoint)) = checkpoint::take_unless(&folder, thread, Shelf::Away, 0, left, stop) {
                kept += 1;
                within.of(&checkpoint, "");
                taken.entries.push(Entry { folder, checkpoint, inside: true });
                continue;
            }
        // A submodule never fetched has nothing to keep.
        } else if !repository && !holds_something(&folder) {
            continue;
        }
        own.push(folder);
    }
    let project = folders.first().map_or(Path::new(""), PathBuf::as_path);
    let repositories = own.iter().map(|folder| format!("{}/", said_from(project, folder)));
    let files = within.files.iter().map(|file| said_from(project, file));
    for name in repositories.chain(files) {
        if !taken.not_held.contains(&name) {
            taken.not_held.push(name);
        }
    }
    Ok(taken)
}

/// The same, and then each of `others` on its own, in the time that is left: one that cannot be kept is only not there.
/// What the copy of one does not hold is named with its folder.
pub fn take_with(
    folders: &[PathBuf],
    others: &[PathBuf],
    thread: u64,
    budget: Duration,
    stop: Option<&AtomicBool>,
) -> anyhow::Result<Taken> {
    let until = Instant::now() + budget;
    let mut taken = take(folders, thread, budget, stop)?;
    for other in others {
        // Inside the project, it can have been kept with it.
        if taken.entries.iter().any(|one| same(&one.folder, other)) {
            continue;
        }
        let left = until.saturating_duration_since(Instant::now());
        let Ok(one) = take(std::slice::from_ref(other), thread, left, stop) else { continue };
        let new = one.entries.into_iter().filter(|new| !taken.entries.iter().any(|one| same(&one.folder, &new.folder)));
        let new: Vec<Entry> = new.collect();
        taken.entries.extend(new);
        let names = one.not_held.iter().map(|name| format!("{}/{name}", other.display()));
        taken.not_held.extend(names);
    }
    Ok(taken)
}

/// What a checkpoint leaves out that would be expected in it.
#[derive(Default)]
struct Within {
    /// Folders with a git of their own, and whether each is reached through a link: what is there is not inside, and
    /// going back to it would write somewhere else.
    repositories: VecDeque<(PathBuf, bool)>,
    /// New files that are secret or too big, and those another program has locked.
    files: Vec<PathBuf>,
}

impl Within {
    /// Takes note of those inside that folder of its repository, given from the top and ending in "/".
    fn of(&mut self, checkpoint: &Checkpoint, prefix: &str) {
        let (prefix, lups) = (folded(prefix), folded(&format!("{prefix}.lup/")));
        for (path, why) in &checkpoint.left_out {
            let low = folded(path);
            if !low.starts_with(&prefix) || low.starts_with(&lups) {
                continue;
            }
            let there = checkpoint.root.components().chain(Path::new(path).components()).collect();
            match why {
                // It ends in "/", so the folder itself is looked at too.
                Why::OwnGit => self.repositories.push_back((there, Folders::new(&checkpoint.root).behind_a_link(path))),
                Why::Secret | Why::TooBig | Why::Unread => self.files.push(there),
                _ => {}
            }
        }
    }
}

fn same(one: &Path, other: &Path) -> bool {
    folded(&one.to_string_lossy()) == folded(&other.to_string_lossy())
}

pub(super) fn holds_something(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut inside| inside.next().is_some())
}

/// A path as it is said to whoever works in `project`: from there, if it is inside.
pub fn said_from(project: &Path, path: &Path) -> String {
    path.strip_prefix(project).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// The top folder of its repository. A link to a folder that has none has none, though it stands inside one.
fn root_of(folder: &Path) -> anyhow::Result<Option<PathBuf>> {
    git::root(folder).or_else(|error| {
        let real = fs::canonicalize(folder)?;
        if real.ancestors().any(|above| above.join(".git").exists()) { Err(error) } else { Ok(None) }
    })
}

/// Up to three of those names, and how many more there are, as it is said.
pub fn by_name(names: &[String]) -> String {
    let mut said: Vec<String> = names.iter().take(3).cloned().collect();
    if names.len() > said.len() {
        said.push(t!("list.more", count = names.len() - said.len()).into_owned());
    }
    crate::i18n::and(&said, &crate::i18n::current()).into_owned()
}

/// Where what was taken is written down. Those of the refreshes are under `handoff/`.
pub fn record_path(data: &Path, thread: u64) -> PathBuf {
    data.join("away").join(format!("{thread}.files.json"))
}

pub fn read(data: &Path, thread: u64) -> Option<Record> {
    serde_json::from_slice(&fs::read(record_path(data, thread)).ok()?).ok()
}

/// Writes down what was taken. The runs before it on the same project stay behind it, and one that could keep nothing
/// changes nothing. `again`: it is going on after being cut off, so the way back to before it started stays, and only
/// a folder that had none gets one now.
pub fn keep(data: &Path, thread: u64, project: &Path, taken: Vec<Entry>, again: bool) -> anyhow::Result<Record> {
    let old = read(data, thread);
    if taken.is_empty()
        && let Some(old) = old
    {
        return Ok(old);
    }
    let now = ahora();
    let record = match old.filter(|record| same(&record.project, project)) {
        Some(mut record) if again => {
            for entry in &taken {
                if !record.before.iter().any(|one| same(&one.folder, &entry.folder)) {
                    record.before.push(entry.clone());
                }
            }
            record.since = taken;
            record
        }
        old => {
            let earlier = old.map_or_else(Vec::new, |old| old.behind(now));
            Record { project: project.into(), made: now, before: taken, since: vec![], earlier }
        }
    };
    crate::guardado::escribe_json(&record_path(data, thread), &record)?;
    Ok(record)
}

/// Where a run of `/away` stands with keeping the files, and what waits for that to be sent. While they are being kept
/// nothing goes, and what waited comes out once: to be sent if they were kept, back to the person if not.
#[derive(Debug, Default)]
pub enum FirstCopy<M> {
    #[default]
    Not,
    Taking(VecDeque<M>),
    Made,
}

impl<M> FirstCopy<M> {
    /// Whether they have to be taken now. It says so once, and from then on what is sent waits.
    pub fn begins(&mut self) -> bool {
        let not = matches!(self, Self::Not);
        if not {
            *self = Self::Taking(VecDeque::new());
        }
        not
    }

    pub fn is_taking(&self) -> bool {
        matches!(self, Self::Taking(_))
    }

    /// Something is about to be sent. Given back, it goes now; if not, it waits here. `first`: ahead of the others.
    pub fn lets_through(&mut self, message: M, first: bool) -> Option<M> {
        let Self::Taking(held) = self else { return Some(message) };
        if first {
            held.push_front(message);
        } else {
            held.push_back(message);
        }
        None
    }

    /// They are kept: what waited, to be sent.
    pub fn made(&mut self) -> VecDeque<M> {
        self.ends(Self::Made)
    }

    /// They are not: what waited, to be given back.
    pub fn unmade(&mut self) -> VecDeque<M> {
        self.ends(Self::Not)
    }

    fn ends(&mut self, how: Self) -> VecDeque<M> {
        let Self::Taking(held) = self else { return VecDeque::new() };
        let held = std::mem::take(held);
        *self = how;
        held
    }

    pub fn held(&self) -> impl Iterator<Item = &M> {
        let held = match self {
            Self::Taking(held) => Some(held),
            _ => None,
        };
        held.into_iter().flatten()
    }
}

#[cfg(test)]
mod tests;
