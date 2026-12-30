//! Which folders of the project's repository `/away` may change besides the project: what may be changed is what is saved.
//! From the main folder, the worktrees there were when it started whose files are saved, ten at the most. From a worktree
//! or a copy, none of the others. And always the worktrees made while it works. What there was when it started is kept
//! with the run, also over a crash, so that none of it is ever taken for new.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lock::{real, within};

/// The worktrees, at most, whose files are saved as `/away` starts.
pub const SAVED_AT_MOST: usize = 10;

/// The repository the project is in, as the disk has it now.
pub(super) struct Repository {
    /// The top folder of where the project is.
    pub own: PathBuf,
    /// Whether that is the main folder, and not a worktree of it.
    pub main: bool,
    /// The main folder, if it has one.
    pub main_folder: Option<PathBuf>,
    /// The main folder and the worktrees git has down, whether or not they are there.
    pub registered: Vec<PathBuf>,
    /// Those of them that are there: a worktree only if it and the repository point at each other, so that writing a
    /// line in `.git` does not add a folder.
    pub there: Vec<PathBuf>,
}

pub(super) fn repository(project: &Path) -> Option<Repository> {
    let points_at = |file: &Path, from: &Path| {
        let said = fs::read_to_string(file).ok()?;
        Some(from.join(said.trim().strip_prefix("gitdir:")?.trim()))
    };
    let own = project.ancestors().find(|folder| folder.join(".git").exists())?;
    let git = own.join(".git");
    let common = match git.is_dir() {
        true => git,
        false => {
            let its = points_at(&git, own)?;
            let common = fs::read_to_string(its.join("commondir"));
            common.map_or_else(|_| its.clone(), |common| its.join(common.trim()))
        }
    };
    let common = fs::canonicalize(common).ok()?;
    let main = common.file_name().filter(|name| name.eq_ignore_ascii_case(".git")).and(common.parent());
    let mut registered: Vec<PathBuf> = main.into_iter().map(Path::to_path_buf).collect();
    let mut there = registered.clone();
    for entry in fs::read_dir(common.join("worktrees")).into_iter().flatten().flatten() {
        let entry = entry.path();
        let Ok(says) = fs::read_to_string(entry.join("gitdir")) else { continue };
        let its_git = entry.join(says.trim());
        let Some(folder) = its_git.parent() else { continue };
        registered.push(folder.to_path_buf());
        let back = points_at(&its_git, folder).and_then(|back| fs::canonicalize(back).ok());
        if back.is_some_and(|back| Some(back) == fs::canonicalize(&entry).ok()) {
            there.push(folder.to_path_buf());
        }
    }
    let main_folder = main.map(Path::to_path_buf);
    let main = main.is_some_and(|main| same(main, own));
    Some(Repository { own: own.to_path_buf(), main, main_folder, registered, there })
}

/// Where a folder really is, as far as it can be told.
fn resolved(folder: &Path) -> Option<PathBuf> {
    real(folder.to_str()?, "")
}

/// Whether both name one folder.
pub(super) fn same(one: &Path, other: &Path) -> bool {
    let (Some(one), Some(other)) = (resolved(one), resolved(other)) else { return false };
    within(&one, &other) && within(&other, &one)
}

fn among(folder: &Path, folders: &[PathBuf]) -> bool {
    folders.iter().any(|one| same(one, folder))
}

/// What there was of the repository when `/away` started, and what of it is saved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scope {
    /// The main folder and the worktrees there were then.
    pub(super) before: Vec<PathBuf>,
    /// Those of them whose files are saved. Nothing, until that has been done.
    pub(super) saved: Option<Vec<PathBuf>>,
}

impl Scope {
    pub fn at_start(project: &Path) -> Self {
        Self { before: repository(project).map(|one| one.registered).unwrap_or_default(), saved: None }
    }

    /// The other worktrees there were then that the project may reach: none, from a worktree or a copy.
    fn others(&self, repository: &Repository) -> Vec<PathBuf> {
        if !repository.main {
            return vec![];
        }
        let other = |one: &&PathBuf| !same(one, &repository.own) && among(one, &self.before);
        let mut others: Vec<PathBuf> = repository.there.iter().filter(other).cloned().collect();
        others.sort();
        others
    }

    /// The folders of the repository whose files are to be saved before anything goes to the AI, besides the project and
    /// what the goal names: the top of its folder, if the project is under it, and from the main folder the worktrees
    /// there were. After a crash, those that were saved before.
    pub fn to_keep(&self, project: &Path) -> Vec<PathBuf> {
        let Some(repository) = repository(project) else { return vec![] };
        let above = (!same(&repository.own, project)).then(|| repository.own.clone());
        let mut folders: Vec<PathBuf> = above.into_iter().chain(self.others(&repository)).collect();
        if let Some(saved) = &self.saved {
            folders.retain(|one| among(one, saved));
        }
        folders.truncate(SAVED_AT_MOST);
        folders
    }

    /// The files of those folders are saved: of the repository, only they may be changed.
    pub fn keeps(&mut self, folders: &[PathBuf]) {
        self.saved = Some(folders.iter().filter(|one| among(one, &self.before)).cloned().collect());
    }

    /// Whether there are other worktrees the project may reach, to be said.
    pub fn reaches_others(&self, project: &Path) -> bool {
        repository(project).is_some_and(|repository| !self.others(&repository).is_empty())
    }

    /// The worktrees there were that the project might have reached and may not: their files are not saved.
    pub fn left_out(&self, project: &Path) -> Vec<PathBuf> {
        let Some(repository) = repository(project) else { return vec![] };
        let saved = self.saved.as_deref().unwrap_or_default();
        self.others(&repository).into_iter().filter(|one| !among(one, saved)).collect()
    }
}
