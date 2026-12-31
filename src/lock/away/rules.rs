//! What `/away` minds in a command beyond the files it writes: pushes and what is deleted on the server, git's own
//! rules, the files it opens, and the few programs that delete more than their words say.

use std::fs;
use std::path::{Path, PathBuf};

use super::Judging;
use super::secrets::{pattern_is_secret, wildcard};
use crate::handoff::named::Never;
use crate::lock::commands::{GitCall, Holds, Run, Shell, Word, assigns, flag, has, operands, value_of};
use crate::lock::real;
use crate::motor::told::AwayNo;

/// The answer for one command, if it is not to be found by the files it writes.
pub(super) fn sees(judging: &Judging, run: &Run) -> Option<bool> {
    let cwd = run.at.unwrap_or_default();
    if run.reads.iter().any(|word| opens(judging, word, run, false)) {
        return stop(judging, AwayNo::Secret);
    }
    // What gives git a folder for the commands that follow is held as what gives it one in front of the command.
    let sets = matches!(
        (run.shell, run.name),
        (Shell::Bash, "" | "export" | "declare" | "typeset" | "readonly" | "local") | (Shell::Cmd, "set")
    );
    let may = |word: &Word| {
        word.text.split_once('=').is_none_or(|(name, folder)| {
            let folder = Word { text: folder.into(), glob: None, ..word.clone() };
            may_send_git(judging, name, &folder, run.shell, run.at)
        })
    };
    if sets && !run.before.iter().chain(run.args).all(may) {
        return Some(true);
    }
    if let Some(git) = &run.git {
        return Some(!git_may(judging, git, run));
    }
    let spelled = |word: &Word| judging.spelled(word, run.shell, run.at);
    // Elsewhere than in Bash, `find` is Windows' own, which reads the files it is given.
    let finds = run.name == "find" && run.shell == Shell::Bash;
    let why = match run.name {
        "gh" => of_gh(run.args),
        "find" if finds => of_find(judging, run),
        _ => None,
    };
    if let Some(why) = why {
        return stop(judging, why);
    }
    if !finds && judging.limits.opens_a_secret(run.name, run.args, run.at, run.shell, spelled) {
        return stop(judging, AwayNo::Secret);
    }
    // Programs that delete what is not named: in a folder with a repository that would take `.git` too.
    let lower = |word: &Word| word.text.to_lowercase();
    // A switch of `robocopy` has one slash in front, or two in Git Bash, and no more.
    let switch = |word: &&Word| word.text.starts_with('/') && !word.text.trim_start_matches('/').contains('/');
    let moves = |word: &Word| switch(&word) && matches!(lower(word).trim_start_matches('/'), "mov" | "move");
    if run.name == "robocopy" && run.args.iter().any(moves) {
        // What is moved goes from where it was.
        let from = operands(run.args, &[]).into_iter().find(|word| !switch(word));
        if from.and_then(&spelled).is_none_or(|from| !judging.lets_go(&from, cwd)) {
            return Some(true);
        }
    }
    let mirrors = match run.name {
        "rsync" => run.args.iter().any(|word| word.text.starts_with("--delete")),
        // Git Bash writes them with two slashes.
        "robocopy" => run.args.iter().any(|word| {
            word.text.starts_with('/') && matches!(lower(word).trim_start_matches('/'), "mir" | "purge")
        }),
        _ => false,
    };
    if mirrors {
        let to = match run.name {
            "rsync" => operands(run.args, &["--exclude", "--include", "-e"]).pop(),
            _ => operands(run.args, &[]).into_iter().filter(|word| !switch(word)).nth(1),
        };
        if to.and_then(&spelled).is_none_or(|to| !judging.lets_go(&to, cwd)) {
            return Some(true);
        }
    }
    // Windows PowerShell goes into the links of a folder it removes, and deletes what is behind.
    let recurses = run.args.iter().any(|word| flag(word) && "recurse".starts_with(&word.text[1..].to_lowercase()));
    if run.shell == Shell::Power && run.name == "remove-item" && recurses {
        let folders = run.args.iter().filter(|word| !flag(word)).filter_map(&spelled);
        if folders.filter_map(|folder| real(&folder, cwd)).any(|folder| leads_out(&folder)) {
            return stop(judging, AwayNo::Outside);
        }
    }
    None
}

/// Whether that variable may be set to that: if it gives git a folder to work in, only one that may be changed.
pub(super) fn may_send_git(judging: &Judging, name: &str, folder: &Word, shell: Shell, at: Option<&str>) -> bool {
    // Windows does not mind the case of these, and Bash does.
    let of_git = |one: &str| if shell == Shell::Bash { name == one } else { name.eq_ignore_ascii_case(one) };
    if !(of_git("GIT_DIR") || of_git("GIT_WORK_TREE")) || folder.text.is_empty() && !folder.opaque {
        return true;
    }
    match judging.spelled(folder, shell, at) {
        Some(path) => judging.may_write(&path, at.unwrap_or_default()),
        None => judging.no(AwayNo::Untold),
    }
}

/// What a method of .NET does with each of the paths it is given first.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Reads,
    Writes,
    Removes,
}

fn of_dotnet(method: &str) -> &'static [Does] {
    let method = method.strip_suffix("async").unwrap_or(method);
    match method {
        "file.writealltext" | "file.writealllines" | "file.writeallbytes" | "file.appendalltext"
        | "file.appendalllines" | "file.create" | "file.createtext" | "file.open" | "file.openwrite"
        | "file.appendtext" | "directory.createdirectory" => &[Does::Writes],
        "file.delete" | "directory.delete" => &[Does::Removes],
        "file.copy" => &[Does::Reads, Does::Writes],
        "file.move" | "directory.move" => &[Does::Removes, Does::Writes],
        "file.replace" => &[Does::Removes, Does::Writes, Does::Writes],
        "file.readalltext" | "file.readalllines" | "file.readallbytes" | "file.readlines" | "file.openread"
        | "file.opentext" => &[Does::Reads],
        _ => &[],
    }
}

/// The arguments between the brackets, parted at the commas that are not inside anything.
fn arguments(text: &str) -> Vec<&str> {
    let (mut out, mut open, mut quote, mut from) = (vec![], 0usize, None, 0);
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(mine), _) if mine == letter => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(letter),
            (None, '(' | '[' | '{') => open += 1,
            (None, ')' | ']' | '}') => open = open.saturating_sub(1),
            (None, ',') if open == 0 => {
                out.push(text[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    out.push(text[from..].trim());
    out
}

/// What that argument says, if it is written out: between single quotes, or between double ones with nothing in it that
/// PowerShell puts something in the place of.
fn literal(argument: &str) -> Option<String> {
    let quote = argument.chars().next().filter(|quote| matches!(quote, '\'' | '"'))?;
    let inside = argument.strip_prefix(quote)?.strip_suffix(quote)?;
    let twice = format!("{quote}{quote}");
    let stray = inside.replace(&twice, "").contains(quote);
    let filled = quote == '"' && inside.contains(['$', '`']);
    (!stray && !filled).then(|| inside.replace(&twice, &quote.to_string()))
}

/// Whether that call of .NET is to be stopped. A path that is not written out stops only what writes or deletes.
pub(super) fn calls(judging: &Judging, method: &str, args: &str, at: Option<&str>, from: &str) -> bool {
    let args = arguments(args);
    of_dotnet(method).iter().zip(&args).any(|(does, argument)| {
        let Some(path) = literal(argument) else {
            return *does != Does::Reads && !judging.no(AwayNo::Untold);
        };
        // .NET takes a name from where the shell started, and a `cd` may be meant: it has to be fine from both.
        [Some(from), at].into_iter().flatten().any(|cwd| match does {
            Does::Reads => judging.limits.secret(&path, cwd, true) && !judging.no(AwayNo::Secret),
            Does::Writes => !judging.may_write(&path, cwd),
            Does::Removes => !judging.may_remove(&path, cwd),
        })
    })
}

fn stop(judging: &Judging, why: AwayNo) -> Option<bool> {
    judging.no(why);
    Some(true)
}

/// Whether that word, as a file the command opens, is a secret. `written`: also if nothing is there.
fn opens(judging: &Judging, word: &Word, run: &Run, written: bool) -> bool {
    let (text, known) = match judging.spelled(word, run.shell, run.at) {
        Some(text) => (text, !written),
        None => (word.text.clone(), false),
    };
    let cwd = run.at.unwrap_or_default();
    judging.limits.word_opens(&text, known, word.glob.is_some(), cwd, run.shell, false)
}

/// Whether there is a link under that folder that leads out of it. One too big to look through may have one.
fn leads_out(folder: &Path) -> bool {
    let Ok(root) = fs::canonicalize(folder) else { return false };
    let mut left = 200_000usize;
    let mut waiting: Vec<PathBuf> = vec![root.clone()];
    while let Some(folder) = waiting.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Some(less) = left.checked_sub(1) else { return true };
            left = less;
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                if fs::canonicalize(entry.path()).is_ok_and(|to| !to.starts_with(&root)) {
                    return true;
                }
            } else if kind.is_dir() {
                waiting.push(entry.path());
            }
        }
    }
    false
}

/// Whether one of the short flags, alone or among others, is one of those letters. Those in `valued` take the rest.
fn letters(args: &[Word], wanted: &str, valued: &str) -> bool {
    args.iter().filter(|word| flag(word) && !word.text.starts_with("--")).any(|word| {
        let before = word.text[1..].split(|letter| valued.contains(letter)).next().unwrap_or_default();
        before.chars().any(|letter| wanted.contains(letter))
    })
}

/// Whether one of the long flags is one of those, also cut short as git takes them.
fn long(args: &[Word], wanted: &[&str]) -> bool {
    args.iter().any(|word| {
        let name = word.text.strip_prefix("--").and_then(|rest| rest.split('=').next()).unwrap_or_default();
        name.len() >= 2 && wanted.iter().any(|one| one.starts_with(name))
    })
}

/// Whether a `git push` forces, or deletes something on the server.
fn forces(args: &[Word], settings: &[&str]) -> bool {
    let set = settings.iter().map(|one| one.to_lowercase());
    let refspec = |word: &Word| word.text.starts_with('+') || word.text.len() > 1 && word.text.starts_with(':');
    set.into_iter().any(|one| one.ends_with(".mirror=true") || one.contains(".push=+"))
        || long(args, &["force", "force-with-lease", "force-if-includes", "mirror", "delete", "prune"])
        || letters(args, "fd", "o")
        || args.iter().any(refspec)
}

/// Commands of git that change nothing.
fn only_reads(command: &str, args: &[Word]) -> bool {
    let first = operands(args, &[]).first().map(|word| word.text.as_str());
    match command {
        "status" | "log" | "diff" | "show" | "ls-files" | "ls-tree" | "rev-parse" | "rev-list" | "check-ignore"
        | "check-attr" | "cat-file" | "for-each-ref" | "show-ref" | "describe" | "blame" | "annotate" | "grep"
        | "shortlog" | "name-rev" | "merge-base" | "whatchanged" | "ls-remote" | "version" | "help" | "count-objects"
        | "diff-tree" | "diff-index" | "diff-files" | "var" | "fsck" | "cherry" | "range-diff" | "verify-commit"
        | "verify-tag" | "check-ref-format" => true,
        "branch" => {
            let changes = long(args, &["delete", "move", "copy", "force", "set-upstream-to", "unset-upstream"]);
            has(args, &["--list"]) || first.is_none() && !changes && !letters(args, "dDmMcCfu", "")
        }
        "tag" => has(args, &["-l", "--list", "-v", "--verify"]) || args.iter().all(flag) && !letters(args, "d", ""),
        "remote" => matches!(first, None | Some("show" | "get-url")),
        "reflog" => matches!(first, None | Some("show" | "exists")),
        "stash" => matches!(first, Some("list" | "show")),
        "worktree" => first == Some("list"),
        "submodule" => matches!(first, None | Some("status" | "summary")),
        "notes" => matches!(first, None | Some("list" | "show")),
        "config" => {
            const ASKS: [&str; 8] = [
                "--get", "--get-all", "--get-regexp", "--get-urlmatch", "--list", "-l", "--get-color", "--get-colorbool",
            ];
            const CHANGES: [&str; 8] = [
                "--unset", "--unset-all", "--add", "--replace-all", "--rename-section", "--remove-section", "--edit", "-e",
            ];
            let words = operands(args, &["-f", "--file", "--blob", "--type", "--default"]);
            let first = words.first().map(|word| word.text.as_str());
            let writes = matches!(first, Some("set" | "unset" | "rename-section" | "remove-section" | "edit"));
            has(args, &ASKS) || matches!(first, Some("get" | "list")) || words.len() < 2 && !writes && !has(args, &CHANGES)
        }
        _ => false,
    }
}

/// Where kiri's own refs are, and those from when it was called Lup.
const OUR_REFS: [&str; 2] = ["refs/kiri", "refs/lup"];

/// Whether a command of git changes or deletes kiri's own refs.
fn touches_kiri(judging: &Judging, command: &str, args: &[Word]) -> bool {
    let names = |text: &str| OUR_REFS.iter().any(|refs| text.contains(refs));
    let ours = |word: &Word| names(&word.text);
    match command {
        // What it is given may come from elsewhere in the command, as through `xargs`.
        "update-ref" | "symbolic-ref" => {
            names(judging.command)
                && (operands(args, &["-m"]).len() > 1 || long(args, &["delete", "stdin"]) || has(args, &["-d"]))
        }
        "fetch" | "push" | "send-pack" => args.iter().any(|word| {
            let into = word.text.split_once(':').is_some_and(|(_, to)| names(to));
            ours(word) && (into || word.text.starts_with('+'))
        }),
        "branch" | "tag" => args.iter().any(ours) && letters(args, "dDf", ""),
        "filter-branch" => has(args, &["--all"]),
        // It rewrites every ref.
        "filter-repo" => true,
        _ => false,
    }
}

/// Whether a command of git opens a secret file, named in it.
fn git_opens(judging: &Judging, git: &GitCall, run: &Run) -> bool {
    const FILES: [&str; 17] = [
        "show", "diff", "difftool", "cat-file", "blame", "annotate", "grep", "add", "checkout", "restore", "stash",
        "archive", "bundle", "mv", "rm", "commit", "hash-object",
    ];
    let shows = git.command == "log" && (letters(git.args, "pu", "SGLn") || has(git.args, &["--patch"]));
    if !(FILES.contains(&git.command) || shows) || git.command == "rm" && has(git.args, &["--cached"]) {
        return false;
    }
    let mut words = vec![];
    let mut skip = false;
    for word in git.args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if flag(word) {
            // A message is only text, also as in `-am`.
            let message = git.command == "commit"
                && (word.text == "--message" || !word.text.starts_with("--") && word.text.ends_with('m'));
            skip = message || git.command == "grep" && word.text == "-e";
            continue;
        }
        words.push(word);
    }
    // What `git grep` looks for comes first.
    let pattern = usize::from(git.command == "grep" && !has(git.args, &["-e"]));
    words.into_iter().skip(pattern).any(|word| {
        // Leaving one out is not opening it.
        let text = word.text.as_str();
        if [":!", ":^", ":(exclude)"].iter().any(|start| text.starts_with(start)) {
            return false;
        }
        // `HEAD:.env` is that file as it was then.
        let drive = text.len() > 2 && text.as_bytes()[1] == b':';
        let path = text.rsplit_once(':').filter(|_| !drive).map_or(text, |(_, path)| path);
        opens(judging, &Word { text: path.into(), ..word.clone() }, run, true)
    })
}

/// Whether that `git` may run.
fn git_may(judging: &Judging, git: &GitCall, run: &Run) -> bool {
    let (command, args) = (git.command, git.args);
    let at = git.at.as_deref();
    let cwd = at.unwrap_or_default();
    let spelled = |word: &Word| judging.spelled(word, run.shell, at);
    // Whether it may write what a word names.
    let writes = |word: &Word| match spelled(word) {
        Some(path) => judging.allows(&path, cwd),
        None => judging.no(AwayNo::Untold),
    };
    if touches_kiri(judging, command, args) {
        return judging.no(AwayNo::NoWayBack);
    }
    if matches!(command, "push" | "send-pack") {
        // An ordinary one changes nothing here, from wherever it is made.
        return !forces(args, &git.settings) || judging.no(AwayNo::Push);
    }
    if git_opens(judging, git, run) {
        return judging.no(AwayNo::Secret);
    }
    let dry = has(args, &["--dry-run"]) || letters(args, "n", "e");
    // Forced twice it also takes folders that have a git of their own.
    let forced: usize = args
        .iter()
        .map(|word| match word.text.strip_prefix('-') {
            _ if word.text == "--force" => 1,
            Some(short) if !short.starts_with('-') => short.split('e').next().unwrap_or_default().matches('f').count(),
            _ => 0,
        })
        .sum();
    if command == "clean" && !dry && (letters(args, "xX", "e") || forced > 1) {
        return judging.no(AwayNo::NoWayBack);
    }
    // What was put aside is in no checkpoint, and it may be the person's.
    let first = operands(args, &[]).first().map(|word| word.text.as_str());
    if command == "stash" && matches!(first, Some("drop" | "clear")) {
        return judging.no(AwayNo::NoWayBack);
    }
    let output = value_of(args, &["--output", "--output-directory"]);
    let output = output.or_else(|| value_of(args, &["-o"]).filter(|_| matches!(command, "archive" | "format-patch")));
    if output.is_some_and(|to| !writes(&to)) {
        return false;
    }
    if only_reads(command, args) || command == "clean" && dry {
        return true;
    }
    // Given from outside git's own folder, by a flag or a variable.
    let set = run.before.iter().filter(|word| assigns(&word.text)).filter_map(|word| {
        let (name, folder) = word.text.split_once('=')?;
        matches!(name, "GIT_DIR" | "GIT_WORK_TREE").then(|| Word { text: folder.into(), ..word.clone() })
    });
    if !git.folders.iter().cloned().chain(set).all(|folder| writes(&folder)) {
        return false;
    }
    let dot = Word { text: ".".into(), ..Word::default() };
    match command {
        // These make the folder they write, so the one they run in is not the point.
        "clone" => {
            const VALUED: [&str; 13] = [
                "-b", "--branch", "--depth", "-o", "--origin", "-c", "--config", "--reference", "--filter", "-j",
                "--jobs", "--template", "--separate-git-dir",
            ];
            let apart = value_of(args, &["--separate-git-dir"]);
            return writes(operands(args, &VALUED).get(1).copied().unwrap_or(&dot))
                && apart.is_none_or(|folder| writes(&folder));
        }
        "init" => {
            let valued = ["-b", "--initial-branch", "--template", "--separate-git-dir"];
            return writes(operands(args, &valued).first().copied().unwrap_or(&dot));
        }
        "config" => {
            if has(args, &["--global", "--system"]) {
                return judging.no(AwayNo::Outside);
            }
            let words = operands(args, &["-f", "--file", "--blob", "--type", "--default"]);
            // It makes every later push a forced one.
            let forced = words.windows(2).any(|two| {
                let (name, value) = (two[0].text.to_lowercase(), two[1].text.as_str());
                name.starts_with("remote.")
                    && (name.ends_with(".mirror") && value != "false" || name.ends_with(".push") && value.starts_with('+'))
            });
            if forced {
                return judging.no(AwayNo::Push);
            }
            // It sends git to work somewhere else.
            let moved = words.iter().position(|word| word.text.eq_ignore_ascii_case("core.worktree"));
            if moved.and_then(|ix| words.get(ix + 1)).is_some_and(|folder| !writes(folder)) {
                return false;
            }
            if let Some(file) = value_of(args, &["-f", "--file"]) {
                return writes(&file);
            }
        }
        "clean" => {
            if !operands(args, &["-e", "--exclude"]).into_iter().all(writes) {
                return false;
            }
        }
        "worktree" => {
            let words = operands(args, &["-b", "-B", "--reason"]);
            let kind = words.first().map(|word| word.text.as_str());
            // A new worktree may be anywhere that takes nothing: a folder that is not there, or an empty one.
            let makes = |word: &&Word| {
                writes(word)
                    || judging.why.get() == Some(AwayNo::Outside)
                        && spelled(word).and_then(|path| real(&path, cwd)).is_some_and(|folder| {
                            let never = Never::of(&judging.limits.home, judging.limits.variable);
                            let empty = fs::read_dir(&folder).map_or(!folder.exists(), |mut all| all.next().is_none());
                            empty && !never.forbids(&folder)
                        })
            };
            let goes = |word: &&Word| {
                let path = spelled(word);
                if path.as_ref().is_some_and(|path| judging.limits.names_closed(path, cwd)) {
                    return judging.no(AwayNo::Outside);
                }
                // With its folder gone or moved, there is no going back for one of before, saved or not.
                if path.as_ref().is_some_and(|path| judging.limits.names_old(path, cwd)) {
                    return judging.no(AwayNo::NoWayBack);
                }
                let folder = path.and_then(|path| real(&path, cwd));
                // git 2.52 on Windows follows the links in it and deletes what is behind.
                !folder.is_some_and(|folder| leads_out(&folder)) || judging.no(AwayNo::Outside)
            };
            let fine = match kind {
                Some("add") => words.get(1).is_none_or(makes),
                Some("remove") => words.get(1).is_none_or(goes),
                Some("move") => words.get(1).is_none_or(goes) && words.get(2).is_none_or(makes),
                Some("repair") => words.iter().skip(1).all(|word| writes(word)),
                _ => true,
            };
            if !fine {
                return false;
            }
        }
        _ => {}
    }
    // What it changes is the repository it runs in.
    judging.allows(".", cwd)
}

/// What `gh` is not let to do.
fn of_gh(args: &[Word]) -> Option<AwayNo> {
    let words: Vec<&str> =
        operands(args, &["-R", "--repo", "--hostname"]).into_iter().map(|word| word.text.as_str()).collect();
    let deletes_branch = || {
        let asked = args.iter().any(|word| word.text == "--delete-branch" || word.text == "--delete-branch=true");
        asked || letters(args, "d", "tbFAR")
    };
    let destroys = match words.as_slice() {
        ["auth", "token", ..] => return Some(AwayNo::Secret),
        ["auth", "status", ..] if letters(args, "t", "h") || has(args, &["--show-token"]) => return Some(AwayNo::Secret),
        ["repo", "delete", ..] => true,
        ["repo", "sync", ..] => has(args, &["--force"]),
        ["pr", "merge" | "close", ..] => deletes_branch(),
        ["release", "delete", ..] => has(args, &["--cleanup-tag"]),
        ["api", ..] => {
            let text: Vec<String> = args.iter().map(|word| word.text.to_lowercase()).collect();
            let method = args.iter().enumerate().any(|(ix, word)| {
                let next = || args.get(ix + 1).map(|word| word.text.as_str()).unwrap_or_default();
                let value = if word.text == "--method" {
                    next()
                } else if let Some(value) = word.text.strip_prefix("--method=") {
                    value
                } else if let Some(at) = word.text.find('X').filter(|_| flag(word) && !word.text.starts_with("--")) {
                    let value = word.text[at + 1..].trim_start_matches('=');
                    if value.is_empty() { next() } else { value }
                } else {
                    return false;
                };
                value.eq_ignore_ascii_case("delete")
            });
            let forced = text.iter().any(|one| one == "force=true");
            method || forced || text.iter().any(|one| one.contains("deleteref") || one.contains("deleterepository"))
        }
        _ => false,
    };
    destroys.then_some(AwayNo::Push)
}

/// What `find` is not let to do: act on secrets, or delete a repository.
fn of_find(judging: &Judging, run: &Run) -> Option<AwayNo> {
    let args = run.args;
    let cwd = run.at.unwrap_or_default();
    let runs: Vec<&str> = args
        .windows(2)
        .filter(|two| matches!(two[0].text.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir"))
        .map(|two| two[1].text.as_str())
        .collect();
    let removes = has(args, &["-delete"]) || runs.iter().any(|one| matches!(*one, "rm" | "mv" | "shred" | "unlink"));
    let opens_them = removes || runs.iter().any(|one| !matches!(*one, "ls" | "stat" | "echo" | "printf" | "du"));
    if !opens_them {
        return None;
    }
    let starts: Vec<String> = args
        .iter()
        .take_while(|word| !flag(word) && !matches!(word.text.as_str(), "!" | "("))
        .filter_map(|word| judging.spelled(word, run.shell, run.at))
        .collect();
    let starts = if starts.is_empty() { vec![".".to_string()] } else { starts };
    // The names it looks for, without those it leaves out.
    let looks: Vec<&Word> = args
        .iter()
        .enumerate()
        .filter(|(ix, word)| {
            let by_name = matches!(word.text.as_str(), "-name" | "-iname" | "-path" | "-ipath" | "-wholename");
            by_name && !(*ix > 0 && matches!(args[ix - 1].text.as_str(), "-not" | "!"))
        })
        .filter_map(|(ix, _)| args.get(ix + 1))
        .collect();
    let secret = |text: &str| judging.limits.word_opens(text, true, true, cwd, Shell::Power, false);
    let secret_name = looks.iter().any(|word| pattern_is_secret(&word.text));
    if secret_name || starts.iter().any(|start| secret(start)) {
        return Some(AwayNo::Secret);
    }
    if !removes {
        return None;
    }
    let takes_git = looks.iter().any(|word| wildcard(&word.text, ".git"));
    let repository = starts.iter().filter_map(|start| real(start, cwd)).any(|start| {
        !judging.limits.throwaway(&start)
            && (super::in_git(&start) || looks.is_empty() && super::holds_a_repository(&start))
    });
    (takes_git || repository).then_some(AwayNo::NoWayBack)
}
