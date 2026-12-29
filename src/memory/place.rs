//! Where the memory of a project is: one file for the whole repository, in the `.git` that all its isolated copies
//! share, so that what one AI finds out reaches the others. Without git, the folder has its own in Lup's data. It only
//! reads files: no git is run, so it can be asked for from anywhere.

use std::fs;
use std::path::{Path, PathBuf};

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
    /// `data` is where Lup keeps its things.
    pub fn of(folder: &Path, data: &Path) -> Self {
        let above = folder.ancestors().find_map(|above| Some((above, dirs(&above.join(".git"))?)));
        match above {
            Some((root, git)) => {
                let file = git.common.join("lup").join(FILE);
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
        let link = |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.is_symlink());
        link(&self.file) || self.file.parent().is_some_and(link)
    }
}

/// What a `.git` leads to: it is a folder in the project, and a file that says where in a copy of it.
fn dirs(git: &Path) -> Option<Dirs> {
    let own = if git.is_dir() {
        git.to_path_buf()
    } else {
        let says = fs::read_to_string(git).ok()?;
        // Joined with a whole path, that one stays.
        std::path::absolute(git.parent()?.join(says.trim().strip_prefix("gitdir:")?.trim())).ok()?
    };
    let common = match fs::read_to_string(own.join("commondir")) {
        Ok(says) => std::path::absolute(own.join(says.trim())).ok()?,
        Err(_) => own.clone(),
    };
    (own.join("HEAD").is_file() && common.join("objects").is_dir()).then_some(Dirs { own, common })
}

fn packed(refs: &str, branch: &str) -> Option<String> {
    let mut lines = refs.lines().filter_map(|line| line.split_once(' '));
    lines.find(|(_, name)| *name == branch).map(|(commit, _)| commit.to_string())
}
