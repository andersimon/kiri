//! The files as they were before and after each turn of a chat: with that, going back can also list what a command
//! changed, or the person. A checkpoint says that a file changed, not who changed it, so nothing of this list is put
//! back unless it is ticked. What puts it back is `back.rs`, with its rules.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::back::{self, Change, Recycle, Stays, Stop};
use super::checkpoint::{self, Checkpoint, KEPT_OF_TURNS, Shelf, Why};
use super::folded;
use super::git::Git;
use crate::volver::copia::real_place;

/// How many turns are remembered of each chat: each has two checkpoints on the shelf.
const TURNS: usize = KEPT_OF_TURNS / 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Turn {
    /// The number of the message that started it.
    pub message: String,
    pub before: Checkpoint,
    pub after: Option<Checkpoint>,
}

/// A checkpoint of now, on the shelf of turns. Nothing, in a folder without git.
pub fn snapshot(
    project: &Path,
    thread: u64,
    budget: Duration,
    stop: Option<&AtomicBool>,
) -> anyhow::Result<Option<Checkpoint>> {
    checkpoint::take_unless(project, thread, Shelf::Turn, 0, budget, stop)
}

fn record(data: &Path, thread: u64) -> PathBuf {
    data.join("turns").join(format!("{thread}.json"))
}

fn turns(data: &Path, thread: u64) -> Vec<Turn> {
    let read = fs::read(record(data, thread)).ok();
    read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Notes what the files were before the turn of that message. The oldest beyond those kept are forgotten.
pub fn remember(data: &Path, thread: u64, message: &str, before: Checkpoint) {
    let mut all = turns(data, thread);
    all.retain(|one| one.message != message);
    all.push(Turn { message: message.into(), before, after: None });
    let spare = all.len().saturating_sub(TURNS);
    all.drain(..spare);
    crate::guardado::escribe_json(&record(data, thread), &all).ok();
}

/// And what they were when it ended.
pub fn ends(data: &Path, thread: u64, message: &str, after: Checkpoint) {
    let mut all = turns(data, thread);
    if let Some(one) = all.iter_mut().find(|one| one.message == message) {
        one.after = Some(after);
        crate::guardado::escribe_json(&record(data, thread), &all).ok();
    }
}

pub fn of(data: &Path, thread: u64, message: &str) -> Option<Turn> {
    turns(data, thread).into_iter().find(|one| one.message == message)
}

/// What happened to the file, as far as two checkpoints can tell.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    Changed,
    Deleted,
    New,
    /// It had that other name, and says the same.
    Renamed(String),
    /// A file where a folder was, or the other way round.
    Swapped,
}

/// One thing that can be ticked.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// From the top of the repository, with "/".
    pub path: String,
    pub what: What,
    /// It is not as the last turn left it either: it changed with no AI at work.
    pub since_the_turn: bool,
    /// Every file that goes back with it, itself too, and what happens to each.
    paths: Vec<(String, Change)>,
}

impl Row {
    /// Every file that ticking it touches, whether the row names it or not.
    pub fn paths(&self) -> &[(String, Change)] {
        &self.paths
    }
}

/// What differs from before a turn and is not among what the AI is known to have edited.
#[derive(Debug, Clone)]
pub struct Commands {
    plan: back::Plan,
    pub rows: Vec<Row>,
    /// What differs and cannot be put back, with why.
    pub stays: Vec<(String, Stays)>,
    /// What no checkpoint holds, by name.
    pub left: Vec<(String, Why)>,
    /// And how many more git ignores, a whole folder as one.
    pub ignored: usize,
    /// How many differ outside the folder of the project: those are left.
    pub outside: usize,
    /// There have been commits or a change of branch since.
    pub head_moved: bool,
}

impl Commands {
    /// The top folder of the repository it is about, and the folder of the project.
    pub fn root(&self) -> &Path {
        self.plan.root()
    }

    pub fn project(&self) -> &Path {
        self.plan.project()
    }

    /// The files that ticking those rows would touch.
    pub fn files(&self, ticked: &BTreeSet<usize>) -> Vec<PathBuf> {
        self.chosen(ticked).iter().map(|path| back::at(self.plan.root(), path)).collect()
    }

    fn chosen(&self, ticked: &BTreeSet<usize>) -> BTreeSet<String> {
        let rows = ticked.iter().filter_map(|ix| self.rows.get(*ix));
        rows.flat_map(|row| &row.paths).map(|(path, _)| path.clone()).collect()
    }
}

/// What changed since before the turn of `message`, leaving out the files of `known`. Nothing, if no checkpoint was
/// taken then. It touches no file.
pub fn changed(
    project: &Path,
    thread: u64,
    data: &Path,
    message: &str,
    known: &[PathBuf],
    budget: Duration,
) -> Result<Option<Commands>, Stop> {
    let Some(turn) = of(data, thread, message) else { return Ok(None) };
    let until = Instant::now() + budget;
    let plan = back::plan(project, thread, &turn.before, budget)?;
    let root = plan.root().to_path_buf();
    let real = |path: &Path| folded(&real_place(path).to_string_lossy());
    let known: HashSet<String> = known.iter().map(|path| real(path)).collect();
    let mine = |path: &str| known.contains(&real(&back::at(&root, path)));
    let last = turns(data, thread).into_iter().rev().find_map(|one| one.after);
    let since = match last {
        Some(after) => {
            let git = Git { folder: &root, index: None, until, stop: None };
            let asked = ["diff-tree", "-r", "-z", "--name-only", "--no-renames", &after.commit, &plan.saved];
            git.pieces(&asked).unwrap_or_default().into_iter().collect::<HashSet<_>>()
        }
        None => HashSet::new(),
    };
    let steps: Vec<&back::Step> = plan.steps.iter().filter(|step| !mine(&step.path)).collect();
    let mut rows: Vec<Row> = back::lots(&steps)
        .into_iter()
        .map(|lot| {
            let paths: Vec<(String, Change)> =
                lot.steps.iter().map(|ix| (steps[*ix].path.clone(), steps[*ix].change)).collect();
            let (path, what) = match (lot.renamed, lot.steps.as_slice()) {
                (Some((old, new)), _) => (steps[new].path.clone(), What::Renamed(steps[old].path.clone())),
                (None, &[one]) => {
                    let what = match steps[one].change {
                        Change::Rewritten => What::Changed,
                        Change::Returns => What::Deleted,
                        Change::Recycled => What::New,
                    };
                    (steps[one].path.clone(), what)
                }
                (None, _) => (paths[0].0.clone(), What::Swapped),
            };
            let since_the_turn = paths.iter().any(|(path, _)| since.contains(path));
            Row { path, what, since_the_turn, paths }
        })
        .collect();
    rows.sort_by(|one, other| one.path.cmp(&other.path));
    let stays = plan.stays.iter().filter(|(path, why)| {
        !matches!(why, Stays::NotInIt(Why::Secret | Why::TooBig | Why::Unread | Why::OwnGit)) && !mine(path)
    });
    let stays = stays.cloned().collect();
    let (left, ignored, outside, head_moved) = (plan.left.clone(), plan.ignored, plan.outside, plan.head_moved);
    Ok(Some(Commands { plan, rows, stays, left, ignored, outside, head_moved }))
}

/// Each file that was put back, and what was written there: nothing, for one that went.
pub type PutBack = Vec<(PathBuf, Option<Vec<u8>>)>;

/// Puts the ticked ones back as they were before the turn.
pub fn put_back(
    found: &Commands,
    ticked: &BTreeSet<usize>,
    recycle: Recycle,
    budget: Duration,
) -> Result<PutBack, Stop> {
    let chosen = found.chosen(ticked);
    if chosen.is_empty() {
        return Ok(vec![]);
    }
    let written = back::apply_only(&found.plan, &chosen, recycle, budget)?;
    Ok(written.into_iter().map(|(path, says)| (back::at(found.plan.root(), &path), says)).collect())
}

#[cfg(test)]
mod tests;
