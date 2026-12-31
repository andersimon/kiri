//! Where the memory of a project is: one file for the whole repository, in the `.git` that all its isolated copies
//! share, so that what one AI finds out reaches the others. Without git, the folder has its own in kiri's data. It only
//! reads files, and runs no git.
//!
//! A project may come from someone else with a `.git` of theirs. One that is a file says where the real one is, and it
//! is only believed if that other one says the same back: if not, a downloaded folder could read and write the memory of
//! another project, or of another computer. What is not believed is a folder without git.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::copias;
use crate::handoff::folded;

const FILE: &str = "memory.db";

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// The top of the repository, or of the copy, the folder is in. Paths of files are kept from here.
    pub root: PathBuf,
    /// Where the AI works: what it names is from here.
    pub folder: PathBuf,
    pub file: PathBuf,
    git: Option<Dirs>,
}

#[derive(Debug, Clone, PartialEq)]
struct Dirs {
    /// The one of this copy, with its own HEAD.
    own: PathBuf,
    /// The one they all share.
    common: PathBuf,
}

impl Place {
    /// `data` is where kiri keeps its things.
    pub fn of(folder: &Path, data: &Path) -> Self {
        let root = folder.ancestors().find(|above| fs::symlink_metadata(above.join(".git")).is_ok());
        match root.and_then(|root| Some((root, dirs(root)?))) {
            Some((root, git)) => {
                let file = git.common.join("kiri").join(FILE);
                Self { root: root.into(), folder: folder.into(), file, git: Some(git) }
            }
            None => {
                let name = uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, folded(&folder.to_string_lossy()).as_bytes());
                let file = data.join("memory").join(format!("{name}.db"));
                Self { root: folder.into(), folder: folder.into(), file, git: None }
            }
        }
    }

    /// The commit that is out in this folder, in short. Nothing without git, before the first commit, or if the
    /// repository keeps its branches in a way that is not plain files.
    pub fn commit(&self) -> Option<String> {
        let git = self.git.as_ref()?;
        let head = fs::read_to_string(git.own.join("HEAD")).ok()?;
        let whole = match head.trim().strip_prefix("ref: ") {
            None => head.trim().to_string(),
            // Written as a whole path, it would be read from there, which may be another computer.
            Some(branch) if !is_a_branch(branch) => return None,
            Some(branch) => match fs::read_to_string(git.common.join(branch)) {
                Ok(commit) => commit.trim().to_string(),
                Err(_) => packed(&fs::read_to_string(git.common.join("packed-refs")).ok()?, branch)?,
            },
        };
        let hex = whole.len() >= 40 && whole.bytes().all(|letter| letter.is_ascii_hexdigit());
        hex.then(|| whole[..7].to_string())
    }

    /// Whether the file, or the folder it is in, is a link: it would be writing somewhere else.
    pub fn leads_elsewhere(&self) -> bool {
        is_linked(&self.file)
    }

    /// Where the repository's memory was when the program was called Lup. A folder without git had its own in Lup's data,
    /// which comes with that folder if the person copies it.
    pub fn of_lup(&self) -> Option<PathBuf> {
        self.git.as_ref().map(|git| git.common.join("lup").join(FILE))
    }
}

/// Whether that file, or the folder it is in, is a link.
pub(super) fn is_linked(file: &Path) -> bool {
    let link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.is_symlink());
    link(file) || file.parent().is_some_and(link)
}

/// "refs/heads/main", and nothing that leads out of where they are.
fn is_a_branch(name: &str) -> bool {
    name.starts_with("refs/") && !name.contains(['\\', ':']) && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// What the `.git` of a folder leads to: it is a folder in a project, and a file that says where in a copy of it or in a
/// project inside another.
fn dirs(root: &Path) -> Option<Dirs> {
    let git = root.join(".git");
    let about = fs::symlink_metadata(&git).ok()?;
    if about.is_dir() {
        return (git.join("HEAD").is_file() && git.join("objects").is_dir()).then(|| Dirs { own: git.clone(), common: git });
    }
    if !about.is_file() || about.len() > 4_096 {
        return None;
    }
    let says = fs::read_to_string(&git).ok()?;
    let own = leads_to(root, says.trim().strip_prefix("gitdir:")?)?;
    if let Ok(says) = fs::read_to_string(own.join("commondir")) {
        // A copy: the one they share has it in its list, and there it says which folder it is of.
        let common = leads_to(&own, &says)?;
        let back = leads_to(&own, &fs::read_to_string(own.join("gitdir")).ok()?)?;
        return (same(own.parent()?, &common.join("worktrees")) && same(&back, &git)).then_some(Dirs { own, common });
    }
    // A project inside another: it is kept in the `.git` of the one it is in.
    let mut outside = root.ancestors().skip(1).map(|above| above.join(".git").join("modules"));
    let inside = outside.any(|modules| folded(&own.to_string_lossy()).starts_with(&format!("{}/", folded(&modules.to_string_lossy()))));
    (inside && own.join("HEAD").is_file()).then(|| Dirs { own: own.clone(), common: own })
}

/// Where a path written in one of those files goes. Another computer is not even asked, unless the project is in it or
/// it is one of the copies kiri makes, which are always in this one.
fn leads_to(from: &Path, says: &str) -> Option<PathBuf> {
    // Joined with a whole path, that one stays.
    let there = std::path::absolute(from.join(says.trim())).ok()?;
    let drive = |path: &Path| match path.components().next() {
        Some(Component::Prefix(drive)) => Some(folded(&drive.as_os_str().to_string_lossy())),
        _ => None,
    };
    let elsewhere = there.to_string_lossy().starts_with(r"\\");
    let of_kiri = || folded(&from.to_string_lossy()).starts_with(&format!("{}/", folded(&copias::sitio().to_string_lossy())));
    (!elsewhere || drive(&there) == drive(from) || of_kiri()).then_some(there)
}

/// Whether two paths are the same one, also when one of them goes through a short name or a link.
fn same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| fs::canonicalize(path).ok().map(|path| folded(&path.to_string_lossy()));
    real(one).is_some_and(|one| real(other) == Some(one))
}

fn packed(refs: &str, branch: &str) -> Option<String> {
    let mut lines = refs.lines().filter_map(|line| line.split_once(' '));
    lines.find(|(_, name)| *name == branch).map(|(commit, _)| commit.to_string())
}
