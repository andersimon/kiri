//! What `/away` does not let a chat do, with nobody in front: forced pushes and deleting what is on the server, what no
//! checkpoint brings back, changing anything outside the folders it works in, and secret files. It is refused at once and
//! nobody is asked.
//!
//! It goes by what a tool is given and by what a command says, so it is a net, not a wall: a script the AI writes and runs
//! is not seen, nor is what a program does once it runs.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::commands::{self, Holds, Run, Shell, Word};
use super::{Verdict, papers, parts, paths_in, real, within, words_of, written_by};
use crate::handoff::named::{self, Never};
use crate::motor::told::{AwayNo, not_in_away};

mod bare;
mod opencode;
mod rules;
mod scope;
mod secrets;
#[cfg(test)]
mod tests;

pub(crate) use opencode::{can_hold_opencode, hold_opencode, runs_without_asking};
#[cfg(test)]
use opencode::{bash_beside, git_bash};
pub use scope::Scope;
pub(crate) use secrets::Secrets;
use secrets::Kept;

/// What it may change, and what is secret.
#[derive(Debug, Clone)]
pub struct Limits {
    project: PathBuf,
    /// The folders and files the goal names, whole.
    named: Vec<PathBuf>,
    /// The temporary folders.
    temp: Vec<PathBuf>,
    /// Claude's own folders.
    papers: Vec<PathBuf>,
    home: PathBuf,
    secrets: Kept,
    /// Held for OpenCode, which reads its settings from the project as they change.
    opencode: bool,
    /// A variable of the environment that names a folder.
    variable: fn(&str) -> Option<PathBuf>,
    /// The folders of the repository there were when `/away` started, as they really are (`scope`): those whose files are
    /// saved, and the rest, which may not be changed. `before` has both.
    before: Vec<PathBuf>,
    saved: Vec<PathBuf>,
    closed: Vec<PathBuf>,
    /// The folders and files the goal says are not to be changed, which are closed too.
    left_out: Vec<PathBuf>,
}

/// Whether an AI can be held to its limits in that project. In a folder that cannot be followed, as one on a network or
/// in WSL (`\\...`), nothing can be told to be inside, and every change would be refused all night.
pub fn can_hold_in(project: &Path) -> bool {
    project.to_str().is_some_and(|folder| real(folder, "").is_some())
}

/// Where things are on a computer, as far as `/away` minds.
pub struct Computer {
    pub home: PathBuf,
    pub temp: Vec<PathBuf>,
    pub papers: Vec<PathBuf>,
    pub variable: fn(&str) -> Option<PathBuf>,
}

impl Computer {
    fn this(project: &Path) -> Self {
        let variable: fn(&str) -> Option<PathBuf> =
            |name| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let temp = [Some(std::env::temp_dir()), variable("TEMP"), variable("TMP")];
        let home = crate::ias::casa().unwrap_or_default();
        Self { home, temp: temp.into_iter().flatten().collect(), papers: papers(project), variable }
    }
}

impl Limits {
    pub fn new(project: &Path, goal: Option<&str>) -> Self {
        Self::on(project, goal, Computer::this(project))
    }

    pub fn on(project: &Path, goal: Option<&str>, computer: Computer) -> Self {
        let Computer { home, temp, papers, variable } = computer;
        let never = Never::of(&home, variable);
        let goal = goal.map(|goal| named::read(goal, Some(project), &never)).unwrap_or_default();
        let (named, left_out) = (goal.opens, goal.left_out.iter().filter_map(|one| Self::resolved(one)).collect());
        let secrets = Secrets::of(&home, variable).resolved();
        let (before, saved, closed) = (vec![], vec![], vec![]);
        let (project, opencode) = (project.to_path_buf(), false);
        let limits =
            Self { project, named, temp, papers, home, secrets, opencode, variable, before, saved, closed, left_out };
        // Until the run says otherwise, everything there is now is of before and none of it saved.
        let scope = Scope::at_start(&limits.project);
        limits.scoped(&scope)
    }

    /// With what there was when `/away` started.
    pub fn scoped(mut self, scope: &Scope) -> Self {
        let resolved = |folders: &[PathBuf]| folders.iter().filter_map(|one| Self::resolved(one)).collect::<Vec<_>>();
        self.before = resolved(&scope.before);
        self.saved = resolved(scope.saved.as_deref().unwrap_or_default());
        let is = |one: &Path, other: &Path| within(one, other) && within(other, one);
        // One the goal leaves out is not opened by having been saved.
        self.saved.retain(|one| !self.left_out.iter().any(|left| is(one, left)));
        let open: Vec<&PathBuf> = self.saved.iter().collect();
        let project = Self::resolved(&self.project);
        let shut = |one: &&PathBuf| !open.iter().any(|open| is(one, open)) && project.as_ref().is_none_or(|p| !is(one, p));
        self.closed = self.before.iter().filter(shut).chain(&self.left_out).cloned().collect();
        self
    }

    /// The same, for a chat of OpenCode's: what would lift them is not to be written either.
    pub fn for_opencode(self) -> Self {
        Self { opencode: true, ..self }
    }

    /// What a tool of that name, about to run with that input in `cwd`, is answered with.
    pub fn judge(&self, tool: &str, input: &Value, cwd: &str) -> Verdict {
        match self.refuses(tool, input, cwd) {
            Some(why) => Verdict::Refuse(not_in_away(why).into()),
            None => Verdict::GoOn,
        }
    }

    fn refuses(&self, tool: &str, input: &Value, cwd: &str) -> Option<AwayNo> {
        let command = input["command"].as_str().unwrap_or_default();
        let judging = Judging { limits: self, command, why: Cell::new(None) };
        let why = || judging.why.get().unwrap_or(AwayNo::Untold);
        let written = |key: &str| match input[key].as_str() {
            Some(path) => (!judging.may_write(path, cwd)).then(why),
            None => Some(AwayNo::Untold),
        };
        let secret = |yes: bool| yes.then_some(AwayNo::Secret);
        let text = |key: &str| input[key].as_str();
        match tool {
            "Edit" | "Write" | "MultiEdit" => written("file_path"),
            "NotebookEdit" => written("notebook_path"),
            "Read" | "NotebookRead" => {
                let path = text("file_path").or(text("notebook_path"));
                secret(path.is_some_and(|path| self.secret(path, cwd, true)))
            }
            "Grep" => secret(self.searches_a_secret(text("path"), text("glob"), cwd)),
            "Glob" => secret(self.lists_a_secret(text("path"), text("pattern"), cwd)),
            "Bash" | "PowerShell" | "Monitor" => {
                commands::change_outside(&judging, command, tool == "PowerShell", cwd).then(why)
            }
            _ => self.of_a_program(&judging, tool, input, cwd),
        }
    }

    /// Of a connected program, only by what it is called and what it is given.
    fn of_a_program(&self, judging: &Judging, tool: &str, input: &Value, cwd: &str) -> Option<AwayNo> {
        if !tool.starts_with("mcp__") {
            return None;
        }
        let mut all = vec![];
        paths_in(input, false, &mut all);
        // A value with no sign of being a file, as `$.store.key`, is not taken for one.
        let a_file = |path: &str| {
            path.contains(['/', '\\']) || path.starts_with(".env") || real(path, cwd).is_some_and(|path| path.exists())
        };
        if all.iter().any(|path| a_file(path) && self.secret(path, cwd, true)) {
            return Some(AwayNo::Secret);
        }
        let takes = tool.rsplit("__").next().map(words_of).unwrap_or_default();
        let takes = takes.iter().any(|word| matches!(word.as_str(), "delete" | "remove" | "move" | "rename"));
        let may = |path: &String| match takes {
            true => judging.may_remove(path, cwd),
            false => judging.may_write(path, cwd),
        };
        let refused = !written_by(tool, input)?.iter().all(may);
        refused.then(|| judging.why.get().unwrap_or(AwayNo::Untold))
    }

    fn resolved(folder: &Path) -> Option<PathBuf> {
        real(folder.to_str()?, "")
    }

    /// Whether `there`, as `real` gives it, is in one of those folders.
    fn in_one_of<'a>(there: &Path, folders: impl IntoIterator<Item = &'a PathBuf>) -> bool {
        folders.into_iter().filter_map(|folder| Self::resolved(folder)).any(|folder| within(there, &folder))
    }

    /// Whether it is in a folder it works in: the project, temp, Claude's papers, what the goal names, the worktrees of
    /// before whose files are saved and those made since. The deepest folder around it says: one that may not be changed
    /// can lie inside the project.
    fn inside(&self, there: &Path) -> bool {
        let project = Self::resolved(&self.project);
        let deepest = |folders: &mut dyn Iterator<Item = PathBuf>| {
            folders.filter(|folder| within(there, folder)).map(|folder| folder.components().count()).max()
        };
        // Not the papers a project is kept in: there they would open all of it.
        let apart = |paper: &PathBuf| project.as_ref().is_none_or(|project| !within(project, paper));
        let papers = self.papers.iter().filter_map(|paper| Self::resolved(paper)).filter(apart);
        let own = [&self.project].into_iter().chain(&self.temp).chain(&self.named).filter_map(|one| Self::resolved(one));
        let open = deepest(&mut own.chain(papers).chain(self.saved.iter().cloned()));
        let closed = deepest(&mut self.closed.iter().cloned());
        let wins = |open: Option<usize>| open.is_some_and(|open| closed.is_none_or(|closed| open >= closed));
        // Those made since are read from the disk each time, and only if needed: more are made during the night.
        wins(open) || wins(deepest(&mut self.made_since()))
    }

    /// The worktrees that were not there when `/away` started. A `.git` file can be written to point at any repository:
    /// one counts only if it has a folder that was there then, or if the project's own is its main folder, as after
    /// `git init`. A main folder is never new.
    fn made_since(&self) -> impl Iterator<Item = PathBuf> {
        let same = |one: &Path, other: &Path| within(one, other) && within(other, one);
        let old = move |folder: &PathBuf| {
            Self::resolved(folder).is_some_and(|folder| self.before.iter().any(|old| same(&folder, old)))
        };
        let repository = scope::repository(&self.project);
        let ours = repository.as_ref().is_some_and(|one| one.main || one.registered.iter().any(old));
        let main = repository.and_then(|one| one.main_folder).and_then(|one| Self::resolved(&one));
        let all = if ours { self.worktrees() } else { vec![] };
        let new = move |folder: &PathBuf| !old(folder) && main.as_ref().is_none_or(|main| !same(folder, main));
        all.into_iter().filter_map(|one| Self::resolved(&one)).filter(new)
    }

    /// Whether that folder has in it, or is, one that may not be changed, or a worktree there was when `/away` started:
    /// with its folder gone there is no going back for that one, saved or not.
    fn holds_kept(&self, there: &Path) -> bool {
        self.closed.iter().chain(&self.before).any(|kept| within(kept, there))
    }

    /// Whether that names one that may not be changed, as `git worktree` takes it: by its path or by the end of it.
    fn names_closed(&self, path: &str, cwd: &str) -> bool {
        let there = real(path, cwd);
        let inside = |closed: &PathBuf| there.as_ref().is_some_and(|there| within(there, closed));
        self.closed.iter().any(|closed| inside(closed) || ends_as(path, closed))
    }

    /// Whether that names, in the same way, a folder of the repository there was when `/away` started.
    fn names_old(&self, path: &str, cwd: &str) -> bool {
        let there = real(path, cwd);
        let is = |old: &PathBuf| there.as_ref().is_some_and(|there| within(there, old) && within(old, there));
        self.before.iter().any(|old| is(old) || ends_as(path, old))
    }

    /// Whether it is only in a temporary folder, where what has a git of its own is thrown away too.
    fn throwaway(&self, there: &Path) -> bool {
        Self::in_one_of(there, &self.temp)
            && !Self::in_one_of(there, [&self.project].into_iter().chain(&self.named))
            && !Self::in_one_of(there, &self.worktrees())
    }

    /// The folders of the repository of the project that are there: the main one and its worktrees.
    fn worktrees(&self) -> Vec<PathBuf> {
        let mut all = scope::repository(&self.project).map(|one| one.there).unwrap_or_default();
        let never = Never::of(&self.home, self.variable);
        all.retain(|folder| !Self::resolved(folder).is_none_or(|folder| never.forbids(&folder)));
        all
    }

    /// A text with its variables put in, if they are all of those whose value is known.
    fn filled(&self, text: &str, shell: Shell, at: Option<&str>, command: &str) -> Option<String> {
        let value = |name: &str| -> Option<String> {
            // Windows does not mind the case of these, and Bash does.
            let upper = if shell == Shell::Bash { name.to_string() } else { name.to_ascii_uppercase() };
            // The command gives it a value of its own.
            let set = |spelled: &str| [format!("{spelled}="), format!("{spelled} =")].iter().any(|one| {
                if shell == Shell::Bash {
                    command.contains(one.as_str())
                } else {
                    command.to_ascii_uppercase().contains(&one.to_ascii_uppercase())
                }
            });
            let folder = |path: Option<PathBuf>| path.and_then(|path| path.to_str().map(String::from));
            let appdata = |variable: &str, folder_name: &str| {
                (self.variable)(variable).unwrap_or_else(|| self.home.join("AppData").join(folder_name))
            };
            match upper.as_str() {
                "PWD" | "CD" => at.map(String::from),
                _ if set(name) => None,
                "TEMP" | "TMP" => folder(self.temp.first().cloned()),
                "TMPDIR" => folder((self.variable)("TMPDIR")),
                "HOME" | "USERPROFILE" => folder(Some(self.home.clone())),
                "APPDATA" => folder(Some(appdata("APPDATA", "Roaming"))),
                "LOCALAPPDATA" => folder(Some(appdata("LOCALAPPDATA", "Local"))),
                _ => None,
            }
        };
        let mut out = String::new();
        let mut rest = text;
        if shell == Shell::Cmd {
            while let Some((before, after)) = rest.split_once('%') {
                let (name, after) = after.split_once('%')?;
                out.push_str(before);
                out.push_str(&value(name)?);
                rest = after;
            }
        } else {
            while let Some((before, after)) = rest.split_once('$') {
                out.push_str(before);
                let (after, braced) = after.strip_prefix('{').map_or((after, false), |after| (after, true));
                let has_env = after.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("env:"));
                let after = if has_env && shell == Shell::Power { &after[4..] } else { after };
                let ends = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(after.len());
                let (name, after) = after.split_at(ends);
                out.push_str(&value(name)?);
                rest = if braced { after.strip_prefix('}')? } else { after };
            }
        }
        out.push_str(rest);
        Some(out)
    }
}

/// One tool being judged.
struct Judging<'a> {
    limits: &'a Limits,
    /// The whole command, if it is one.
    command: &'a str,
    /// Why the last thing that was not let was not.
    why: Cell<Option<AwayNo>>,
}

/// A place that is no file: where output is thrown away, and what PowerShell keeps in memory.
fn is_no_file(path: &str) -> bool {
    const PROVIDERS: [&str; 4] = ["env:", "variable:", "function:", "alias:"];
    let path = path.to_ascii_lowercase();
    matches!(path.as_str(), "/dev/null" | "/dev/stdout" | "/dev/stderr" | "nul" | "$null")
        || PROVIDERS.iter().any(|provider| path.starts_with(provider))
}

/// Whether that path, as written, is how `folder` ends.
fn ends_as(path: &str, folder: &Path) -> bool {
    let end = PathBuf::from(path.trim_end_matches(['/', '\\']).replace('/', "\\"));
    let mut mine = folder.components().rev();
    let same = |part: std::path::Component| {
        mine.next().is_some_and(|one| one.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
    };
    end.components().rev().all(same)
}

/// Whether one of the folders it goes through is a `.git`, or it is one.
fn in_git(path: &Path) -> bool {
    path.components().any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

/// A lock git left behind when something killed it: while it is there, nothing more can be committed.
fn left_lock(path: &Path) -> bool {
    path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("lock")) && path.is_file()
}

/// What in a `.git` is not to be written: the checkpoints, and what says which folders are worktrees.
fn kept_by_git(path: &Path) -> bool {
    let all: Vec<String> =
        path.components().map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    let Some(git) = all.iter().position(|part| part == ".git") else { return false };
    let under = all[git + 1..].join("/");
    let starts = |folder: &str| under.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    // Under kiri's name and under Lup's, from before: its refs, and the folder it keeps inside git.
    ["refs/kiri", "logs/refs/kiri", "kiri", "refs/lup", "logs/refs/lup", "lup", "packed-refs", "worktrees"].iter().any(|folder| starts(folder))
}

/// Whether that folder has a repository in it, a few folders down at most. What is built is not looked through.
fn holds_a_repository(folder: &Path) -> bool {
    const DEEP: usize = 3;
    let mut left = 4_000usize;
    let mut waiting = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, depth)) = waiting.pop() {
        if folder.join(".git").is_dir() {
            return true;
        }
        if depth == DEEP {
            continue;
        }
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Some(less) = left.checked_sub(1) else { return false };
            left = less;
            let name = entry.file_name();
            let built = name.eq_ignore_ascii_case("node_modules") || name.eq_ignore_ascii_case("target");
            if !built && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                waiting.push((entry.path(), depth + 1));
            }
        }
    }
    false
}

impl Judging<'_> {
    fn no(&self, why: AwayNo) -> bool {
        self.why.set(Some(why));
        false
    }

    /// Whether what is at `path`, written from `cwd`, may be made or changed.
    fn may_write(&self, path: &str, cwd: &str) -> bool {
        if is_no_file(path) {
            return true;
        }
        if self.limits.secret(path, cwd, true) {
            return self.no(AwayNo::Secret);
        }
        let Some(there) = real(path, cwd) else { return self.no(AwayNo::Untold) };
        if !self.limits.inside(&there) {
            return self.no(AwayNo::Outside);
        }
        if kept_by_git(&there) && !self.limits.throwaway(&there) {
            return self.no(AwayNo::NoWayBack);
        }
        if self.limits.opencode && opencode::lifts_the_limits(&there) {
            return self.no(AwayNo::Settings);
        }
        true
    }

    /// Whether it may be taken away or moved.
    fn may_remove(&self, path: &str, cwd: &str) -> bool {
        if is_no_file(path) {
            return true;
        }
        if !self.may_write(path, cwd) {
            return false;
        }
        let Some(there) = real(path, cwd) else { return self.no(AwayNo::Untold) };
        let limits = self.limits;
        // The project, or a temporary folder, with all that is in it.
        let around = |folder: &PathBuf| Limits::resolved(folder).is_some_and(|folder| within(&folder, &there));
        if [&limits.project].into_iter().chain(&limits.temp).any(around) || limits.holds_kept(&there) {
            return self.no(AwayNo::NoWayBack);
        }
        if !limits.throwaway(&there) && (in_git(&there) && !left_lock(&there) || holds_a_repository(&there)) {
            return self.no(AwayNo::NoWayBack);
        }
        // Taking it changes the folder around it, so that has to be one it works in. Not for what the goal names itself.
        let Some((drive, mut names)) = parts(path, cwd) else { return self.no(AwayNo::Untold) };
        names.pop();
        let around = format!("{drive}:\\{}", names.join("\\"));
        let named = limits.named.iter().any(|named| {
            Limits::resolved(named).is_some_and(|named| within(&there, &named) && within(&named, &there))
        });
        named || self.may_write(&around, cwd)
    }

    /// Whether what a wildcard stands for in `folder` may be taken away. `rest` is the pattern from there on.
    fn may_empty(&self, folder: &str, rest: &str, shell: Shell, cwd: &str) -> bool {
        if !self.may_write(folder, cwd) {
            return false;
        }
        let Some(there) = real(folder, cwd) else { return self.no(AwayNo::Untold) };
        let limits = self.limits;
        if !limits.throwaway(&there) && in_git(&there) {
            return self.no(AwayNo::NoWayBack);
        }
        let (first, after) = rest.split_once(['/', '\\']).unwrap_or((rest, ""));
        for entry in fs::read_dir(&there).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            // Bash leaves the hidden ones out.
            let hidden = shell == Shell::Bash && name.starts_with('.') && !first.starts_with('.');
            if hidden || !secrets::wildcard(first, &name) {
                continue;
            }
            let one = entry.path();
            let one = if after.is_empty() || after.contains(['*', '?', '[']) { one } else { one.join(after) };
            let project = Limits::resolved(&limits.project).is_some_and(|project| within(&project, &one));
            let spared = project || limits.holds_kept(&one);
            if spared || !limits.throwaway(&one) && (in_git(&one) || holds_a_repository(&one)) {
                return self.no(AwayNo::NoWayBack);
            }
        }
        true
    }
}

impl Holds for Judging<'_> {
    fn allows(&self, path: &str, cwd: &str) -> bool {
        self.may_write(path, cwd)
    }

    fn lets_go(&self, path: &str, cwd: &str) -> bool {
        self.may_remove(path, cwd)
    }

    fn spelled(&self, word: &Word, shell: Shell, at: Option<&str>) -> Option<String> {
        if word.opaque {
            return None;
        }
        let odd = word.expands || shell == Shell::Cmd && word.text.contains('%');
        let text = match odd {
            true => self.limits.filled(&word.text, shell, at, self.command)?,
            false => word.text.clone(),
        };
        // `~` is the person's folder, and Git Bash has the temporary one at `/tmp`.
        let under = |start: &str, folder: Option<&PathBuf>| {
            let rest = text.strip_prefix(start)?;
            let is_it = rest.is_empty() || rest.starts_with(['/', '\\']);
            is_it.then(|| folder?.to_str().map(|folder| format!("{folder}{rest}"))).flatten()
        };
        let temp = if shell == Shell::Bash { under("/tmp", self.limits.temp.first()) } else { None };
        Some(under("~", Some(&self.limits.home)).or(temp).unwrap_or(text))
    }

    fn empties(&self, folder: &str, rest: &str, shell: Shell, cwd: &str) -> bool {
        self.may_empty(folder, rest, shell, cwd)
    }

    fn sees(&self, run: &Run) -> Option<bool> {
        rules::sees(self, run)
    }

    fn sets(&self, name: &str, value: &Word, shell: Shell, at: Option<&str>) -> bool {
        !rules::may_send_git(self, name, value, shell, at)
    }

    fn follows(&self) -> bool {
        true
    }

    fn calls(&self, method: &str, args: &str, at: Option<&str>, from: &str) -> bool {
        rules::calls(self, method, args, at, from)
    }

    fn enters(&self, to: &str, from: &str) -> bool {
        // If it is not there after all, what follows runs where it was: both have to be folders it works in.
        self.may_write(to, from) && self.may_write(".", from)
    }
}

/// The limits as they are now, shared with the guard of the engine that is open. With none, it lets everything through.
#[derive(Debug, Clone, Default)]
pub struct Shared(Arc<Mutex<Both>>);

/// The limits there are, and, with none, the ones there were until they were lifted: an engine that still has something
/// at work under them goes on being held to those.
#[derive(Debug, Default)]
struct Both {
    now: Option<Arc<Limits>>,
    lifted: Option<Arc<Limits>>,
}

impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Shared {
    fn held(&self) -> std::sync::MutexGuard<'_, Both> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set(&self, limits: Option<Limits>) {
        let mut held = self.held();
        let before = std::mem::replace(&mut held.now, limits.map(Arc::new));
        held.lifted = if held.now.is_some() { None } else { before.or_else(|| held.lifted.take()) };
    }

    /// Whether there are limits now: `/away` is on.
    pub fn is_set(&self) -> bool {
        self.held().now.is_some()
    }

    pub fn judge(&self, tool: &str, input: &Value, cwd: &str) -> Verdict {
        // Let go before judging, which looks at the disk: the window sets them and must not wait for that.
        let limits = self.held().now.clone();
        limits.map_or(Verdict::GoOn, |limits| limits.judge(tool, input, cwd))
    }

    /// Why a request of OpenCode's is to be answered no, for a chat in `project`. With no limits, never.
    pub fn refuses_request(&self, call: &Value, project: &str) -> Option<AwayNo> {
        let limits = self.held().now.clone();
        limits.and_then(|limits| limits.refuses_request(call, project))
    }

    /// The same, for an engine whose limits are not to be lifted yet: with none now, by the ones there were.
    pub fn still_refuses_request(&self, call: &Value, project: &str) -> Option<AwayNo> {
        let held = self.held();
        let limits = held.now.clone().or_else(|| held.lifted.clone());
        drop(held);
        limits.and_then(|limits| limits.refuses_request(call, project))
    }
}
