//! The folder a chat is locked to, without the screen: whether a path is inside it, and what a tool about to run is
//! answered with. When in doubt, it is outside.
//!
//! The tools that write say which file, and those are held for good. A command can do anything, so `commands` only
//! looks for the ones that plainly change something outside, and those are asked about: a net, not a wall.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::handoff::folded;
use crate::motor::told::{doubt, refusal};

pub mod away;
mod commands;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq)]
pub struct Lock {
    project: PathBuf,
    /// From the project, with forward slashes, so that it holds in a copy of it.
    folder: String,
    /// Claude's own folders: without them its plans, its memory and its scratch files would break.
    papers: Vec<PathBuf>,
}

/// Why something cannot be a lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLock {
    Missing,
    Outside,
    Project,
    File,
}

/// What a tool about to run is told.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    GoOn,
    /// It does not run, and why, for the AI.
    Refuse(String),
    /// The person is asked, in every mode.
    Ask(String),
}

impl Lock {
    /// What the person typed or picked as the folder to lock to.
    pub fn new(project: &Path, typed: &str) -> Result<Self, NoLock> {
        fn bare(typed: &str) -> &str {
            typed.strip_prefix('"').map_or(typed, |rest| rest.strip_suffix('"').unwrap_or(rest))
        }
        let typed = bare(typed.trim());
        // As `@` names it in the box.
        let typed = bare(typed.strip_prefix('@').unwrap_or(typed));
        if typed.is_empty() {
            return Err(NoLock::Missing);
        }
        let home = project.to_str().ok_or(NoLock::Missing)?;
        let root = real(home, "").ok_or(NoLock::Outside)?;
        let Some(there) = real(typed, home) else {
            // Another computer is not asked: it could freeze.
            let elsewhere = typed.replace('/', "\\").starts_with(r"\\");
            return Err(if elsewhere { NoLock::Outside } else { NoLock::Missing });
        };
        match (plain(&there), plain(&root)) {
            (Some(there), Some(root)) if folded(&there) == folded(&root) => return Err(NoLock::Project),
            _ if !within(&there, &root) => return Err(NoLock::Outside),
            _ => {}
        }
        match fs::metadata(&there) {
            Err(_) => return Err(NoLock::Missing),
            Ok(met) if !met.is_dir() => return Err(NoLock::File),
            Ok(_) => {}
        }
        // By the names they have on the disk, however they were typed.
        let names: Option<Vec<&str>> =
            there.components().skip(root.components().count()).map(|part| part.as_os_str().to_str()).collect();
        Ok(Self { folder: names.ok_or(NoLock::Missing)?.join("/"), ..Self::kept(project, "") })
    }

    /// The lock of a saved chat. What kiri would not have saved lets nothing through.
    pub fn kept(project: &Path, folder: &str) -> Self {
        Self { project: project.into(), folder: folder.into(), papers: papers(project) }
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Whether a file at `path`, as a tool or a command would write it from `cwd`, may be changed.
    pub fn allows(&self, path: &str, cwd: &str) -> bool {
        let Some(there) = real(path, cwd) else { return false };
        if self.root().is_some_and(|root| within(&there, &root)) {
            return true;
        }
        let Some(project) = self.project.to_str().and_then(|project| real(project, "")) else { return false };
        let papers = self.papers.iter().filter_map(|paper| real(paper.to_str()?, ""));
        // Not the papers a project is kept in: there they would open all of it.
        papers.into_iter().any(|paper| !within(&project, &paper) && within(&there, &paper))
    }

    /// Whether what is at `path` may be taken away or moved: that changes what is around it, so that has to be inside
    /// too. So it is for the locked folder itself, and for a link that lives outside and leads in.
    fn lets_go(&self, path: &str, cwd: &str) -> bool {
        let Some((drive, mut names)) = parts(path, cwd) else { return false };
        names.pop();
        self.allows(path, cwd) && self.allows(&format!("{drive}:\\{}", names.join("\\")), cwd)
    }

    /// Where the locked folder really is. Nothing, if it no longer leads to somewhere inside the project.
    fn root(&self) -> Option<PathBuf> {
        let odd = |part: &str| part.is_empty() || part == "." || part == "..";
        if self.folder.contains(['\\', ':']) || self.folder.split('/').any(odd) {
            return None;
        }
        let project = self.project.to_str()?;
        let (root, there) = (real(project, "")?, real(&self.folder, project)?);
        (within(&there, &root) && root.components().count() < there.components().count()).then_some(there)
    }

    /// What a tool of that name, about to run with that input in `cwd`, is answered with.
    pub fn judge(&self, tool: &str, input: &Value, cwd: &str) -> Verdict {
        let refused = || Verdict::Refuse(refusal(&self.folder));
        let file = |key: &str| match input[key].as_str() {
            Some(path) if self.allows(path, cwd) => Verdict::GoOn,
            _ => refused(),
        };
        match tool {
            "Edit" | "Write" | "MultiEdit" => file("file_path"),
            "NotebookEdit" => file("notebook_path"),
            "Bash" | "PowerShell" | "Monitor" => {
                let command = input["command"].as_str().unwrap_or_default();
                if commands::change_outside(self, command, tool == "PowerShell", cwd) {
                    Verdict::Ask(doubt(&self.folder))
                } else {
                    Verdict::GoOn
                }
            }
            // Of a connected program, only by what it is called and what it is given.
            _ => match written_by(tool, input) {
                Some(paths) if paths.iter().any(|path| !self.allows(path, cwd)) => refused(),
                _ => Verdict::GoOn,
            },
        }
    }
}

/// Where a file is from `root`, with forward slashes and by the names it has on the disk, when it really is inside. It
/// is named from `cwd`.
pub fn from_inside(path: &str, cwd: &Path, root: &Path) -> Option<String> {
    let (there, root) = (real(path, cwd.to_str()?)?, real(root.to_str()?, "")?);
    if !within(&there, &root) {
        return None;
    }
    let names: Option<Vec<&str>> =
        there.components().skip(root.components().count()).map(|part| part.as_os_str().to_str()).collect();
    names.filter(|names| !names.is_empty()).map(|names| names.join("/"))
}

fn papers(project: &Path) -> Vec<PathBuf> {
    let claude = crate::tu_sistema::Sitios::de_verdad(project).map(|places| places.claude);
    let mut papers: Vec<PathBuf> =
        claude.iter().flat_map(|claude| [claude.join("plans"), claude.join("projects")]).collect();
    papers.push(std::env::temp_dir().join("claude"));
    papers
}

/// Where a path really leads: its links followed as far as it exists, and the rest after. Nothing, if that cannot be
/// told for sure. A relative one is from `cwd`.
fn real(path: &str, cwd: &str) -> Option<PathBuf> {
    let (drive, names) = parts(path, cwd)?;
    let root = PathBuf::from(format!("{drive}:\\"));
    let mut at = fs::canonicalize(&root).unwrap_or(root);
    for (ix, name) in names.iter().enumerate() {
        let next = at.join(name);
        match fs::symlink_metadata(&next) {
            Ok(met) => {
                if met.file_type().is_symlink() && leads_to_another_computer(&next) {
                    return None;
                }
                // A link that leads nowhere fails here: writing through it would make what it points to.
                at = fs::canonicalize(&next).ok()?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                at.extend(&names[ix..]);
                return Some(at);
            }
            Err(_) => return None,
        }
    }
    Some(at)
}

/// The drive of a path and the names after it, without asking the disk. `..` is taken as Windows takes it, before any
/// link is followed. A path on another computer is nothing: it is not to be touched.
pub(crate) fn parts(path: &str, cwd: &str) -> Option<(char, Vec<String>)> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let mut spelled = from_git_bash(path).unwrap_or_else(|| path.to_string()).replace('/', "\\");
    if let Some(rest) = spelled.strip_prefix(r"\\?\") {
        drive_of(rest)?;
        spelled = rest.to_string();
    } else if spelled.starts_with(r"\\") {
        return None;
    }
    if spelled.starts_with('~') {
        return None;
    }
    let (drive, rest, mut names) = if let Some(drive) = drive_of(&spelled) {
        // `C:file` is from wherever that drive was left.
        (drive, spelled[2..].strip_prefix('\\')?, vec![])
    } else if let Some(rest) = spelled.strip_prefix('\\') {
        (parts(cwd, "")?.0, rest, vec![])
    } else {
        let (drive, names) = parts(cwd, "")?;
        (drive, spelled.as_str(), names)
    };
    for name in rest.split('\\') {
        match name {
            "" | "." => {}
            ".." => _ = names.pop()?,
            // Windows drops a dot or a space at the end, and a colon names a part hidden in a file.
            _ if name.ends_with(['.', ' ']) || name.contains([':', '<', '>', '"', '|', '?', '*']) => return None,
            _ => names.push(name.to_string()),
        }
    }
    Some((drive, names))
}

fn drive_of(path: &str) -> Option<char> {
    let mut letters = path.chars();
    let (drive, colon) = (letters.next()?, letters.next()?);
    (drive.is_ascii_alphabetic() && colon == ':').then_some(drive.to_ascii_uppercase())
}

/// `/c/Users/...`, as Git Bash writes `C:\Users\...`.
fn from_git_bash(path: &str) -> Option<String> {
    let rest = path.strip_prefix('/')?;
    let rest = rest.strip_prefix("cygdrive/").unwrap_or(rest);
    let (drive, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let drive = drive.chars().next().filter(|letter| drive.len() == 1 && letter.is_ascii_alphabetic())?;
    Some(format!("{drive}:\\{rest}"))
}

fn leads_to_another_computer(link: &Path) -> bool {
    let Ok(target) = fs::read_link(link) else { return true };
    let target = target.to_string_lossy();
    target.starts_with(r"\\?\UNC\") || (target.starts_with(r"\\") && !target.starts_with(r"\\?\"))
}

/// As text, without the `\\?\` Windows puts in front.
fn plain(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    Some(match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_string(),
    })
}

/// Whether `path` is `folder` or is in it, both as `real` gives them.
fn within(path: &Path, folder: &Path) -> bool {
    let (Some(path), Some(folder)) = (plain(path), plain(folder)) else { return false };
    let (path, folder) = (folded(&path), folded(&folder));
    let folder = folder.trim_end_matches('/');
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The paths a connected program's tool would write to, if its name says it writes files.
fn written_by(tool: &str, input: &Value) -> Option<Vec<String>> {
    const DOES: [&str; 14] = [
        "write", "edit", "create", "move", "delete", "remove", "rename", "append", "patch", "replace", "save",
        "overwrite", "modify", "copy",
    ];
    const WHAT: [&str; 8] = ["file", "files", "directory", "directories", "folder", "folders", "dir", "notebook"];
    let (_, name) = tool.strip_prefix("mcp__")?.split_once("__")?;
    let words = words_of(name);
    let says = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    let names_a_file = ["path", "file_path", "filePath", "filename"].iter().any(|key| input.get(key).is_some());
    if !says(&DOES) || !(says(&WHAT) || names_a_file) {
        return None;
    }
    let mut paths = vec![];
    // Copying only reads where it comes from.
    paths_in(input, says(&["copy"]), &mut paths);
    Some(paths)
}

/// `createFile`, `write_file` and `write-file`, word by word.
fn words_of(name: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    let mut starts = true;
    for letter in name.chars() {
        if !letter.is_alphanumeric() {
            starts = true;
            continue;
        }
        if starts || letter.is_uppercase() {
            words.push(String::new());
        }
        starts = false;
        if let Some(word) = words.last_mut() {
            word.extend(letter.to_lowercase());
        }
    }
    words
}

/// Every value under a key that names a path.
fn paths_in(value: &Value, copies: bool, paths: &mut Vec<String>) {
    const KEYS: [&str; 16] = [
        "path", "paths", "filepath", "filepaths", "filename", "file", "files", "source", "destination", "sourcepath",
        "destinationpath", "directory", "dir", "folder", "targetpath", "uri",
    ];
    match value {
        Value::Array(all) => all.iter().for_each(|one| paths_in(one, copies, paths)),
        Value::Object(all) => {
            for (key, value) in all {
                let key: String = key.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
                let named = KEYS.contains(&key.as_str()) || key.ends_with("path");
                if !named || copies && key.starts_with("source") {
                    paths_in(value, copies, paths);
                    continue;
                }
                let texts = value.as_array().map_or_else(|| vec![value], |all| all.iter().collect());
                for text in texts {
                    match text.as_str() {
                        // A file's contents under one of those names is no path, nor is a page of the web.
                        Some(text) if text.contains('\n') || text.starts_with("http:") || text.starts_with("https:") => {}
                        Some(text) => paths.push(from_uri(text)),
                        None => paths_in(text, copies, paths),
                    }
                }
            }
        }
        _ => {}
    }
}

/// `file:///C:/x` is `C:/x`.
fn from_uri(text: &str) -> String {
    text.strip_prefix("file:///").map_or_else(|| text.to_string(), |path| path.replace("%20", " "))
}
