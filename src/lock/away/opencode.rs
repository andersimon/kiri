//! `/away` with OpenCode, which does not run Lup's hook before a tool as Claude does. While `/away` is on in "Never
//! ask" it is opened with `opencode_held.json` and Git Bash, which makes it ask Lup before everything it does, over the
//! person's own rules, the agent's and what was allowed "always"; Lup answers each request with the limits Claude is
//! held to. A no ends OpenCode's turn and tells it only that the person declined, so why goes with the next message
//! (`motor/acp.rs`). Code Mode is off, as what it asks does not say what it runs. A tool that runs without Lup's yes
//! all the same ends `/away`: it cannot be held. Seen on the real OpenCode 2.6.7: `pruebas/opencode-away.mjs`.
//!
//! The shell is Git Bash because OpenCode asks only about the commands it finds in a script. In Bash, one with none
//! can change nothing; in PowerShell, `[IO.StreamWriter]'a.txt'` empties a file and is never asked about. Without Git
//! for Windows it is not held.
//!
//! What is not seen, besides what a script or a program does once it runs: what runs without asking is known only once
//! it has started or ended, so the first such call is done, in whole or in part, before it is stopped; a config of the
//! person's, or one that was already in the project, with `policies` that allow `experimental.tool.auto`, turns the
//! asking off until then; and what their plugins do outside a tool.

use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Judging, Limits};
use crate::claves::Entorno;
use crate::lock::parts;
use crate::motor::told::AwayNo;

/// The variable OpenCode takes more settings from, over the person's and the project's.
const GIVEN: &str = "OPENCODE_CONFIG_CONTENT";
const HELD: &str = include_str!("opencode_held.json");
/// What OpenCode 2.6.7 never asks about, although it is opened to ask about everything (seen on the real one): what
/// only says what there is, and making a worktree. What the MCP servers offer is asked about by server, so with none
/// connected nothing is; all it does is list.
const NEVER_ASK: [&str; 4] =
    ["opencode_models", "opencode_worktree_list", "opencode_worktree_create", "opencode_list_mcp_resources"];

/// The Bash of the `bin` of Git's folder: of the one a folder of `path` with `git.exe` is in, or else of one of those
/// Git is usually put in. That one puts Git's tools on the way by itself; the ones further in do not.
pub(crate) fn bash_beside(path: &OsStr, usual: &[PathBuf]) -> Option<PathBuf> {
    // `git.exe` is in `cmd` or `bin` of Git's folder, or in `mingw64\bin`, and Bash in its `bin`.
    let beside = std::env::split_paths(path)
        .filter(|folder| folder.join("git.exe").is_file())
        .flat_map(|folder| folder.ancestors().skip(1).take(2).map(Path::to_path_buf).collect::<Vec<_>>());
    // Git's own folder is the one with `cmd\git.exe`.
    let theirs = beside.chain(usual.iter().cloned()).filter(|git| git.join("cmd").join("git.exe").is_file());
    theirs.map(|git| git.join("bin").join("bash.exe")).find(|bash| bash.is_file())
}

/// Git Bash, by its whole path: a bare "bash" may be the one of another system that Windows has.
pub(crate) fn git_bash() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let usual = [set("ProgramFiles"), set("ProgramW6432"), set("LOCALAPPDATA").map(|own| own.join("Programs"))];
    let usual: Vec<PathBuf> = usual.into_iter().flatten().map(|folder| folder.join("Git")).collect();
    bash_beside(&std::env::var_os("PATH").unwrap_or_default(), &usual)
}

/// What is already given, with what makes it ask added. Nothing, if it cannot be added to, or there is no Git Bash.
fn held(already: Option<&str>) -> Option<String> {
    let mut all: Value = match already.filter(|text| !text.trim().is_empty()) {
        Some(text) => serde_json::from_str(text).ok()?,
        None => json!({}),
    };
    let ours: Value = serde_json::from_str(HELD).ok()?;
    let all_of_it = all.as_object_mut()?;
    all_of_it.insert("shell".into(), json!(git_bash()?.to_str()?));
    for (key, value) in ours.as_object()? {
        match value.as_array() {
            // After the person's: of two rules that say otherwise, the last one is taken.
            Some(more) => {
                all_of_it.entry(key).or_insert_with(|| json!([])).as_array_mut()?.extend(more.iter().cloned());
            }
            None => _ = all_of_it.insert(key.clone(), value.clone()),
        }
    }
    Some(all.to_string())
}

/// Whether what Windows already gives OpenCode can be added to.
pub(crate) fn can_hold_opencode(already: Option<&str>) -> bool {
    held(already).is_some()
}

/// Adds to what OpenCode is given on opening what makes it ask before everything: to what Lup already gives it, or else
/// to what `already` is in Windows. Says whether it could; if not, nothing is changed.
pub(crate) fn hold_opencode(given: &mut Entorno, already: Option<String>) -> bool {
    let at = given.pon.iter().position(|(name, _)| name == GIVEN);
    let before = at.map(|at| given.pon[at].1.clone()).or(already);
    let Some(after) = held(before.as_deref()) else { return false };
    match at {
        Some(at) => given.pon[at].1 = after,
        None => given.pon.push((GIVEN.into(), after)),
    }
    true
}

/// Whether writing there could stop OpenCode asking: it reads its settings and plugins from the project as they change.
pub(super) fn lifts_the_limits(there: &Path) -> bool {
    let names: Vec<String> =
        there.components().map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    names.last().is_some_and(|name| name == "opencode.json" || name == "opencode.jsonc")
        || names.windows(2).any(|pair| {
            pair[0] == ".opencode" && ["plugin", "plugins", "tool", "tools"].contains(&pair[1].as_str())
        })
}

/// The files a patch writes, and those it takes away, as its text says.
fn patched(patch: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut writes, mut takes, mut from) = (vec![], vec![], None);
    for line in patch.lines() {
        // OpenCode takes a header with room in front of it, a byte order mark too.
        let line = line.trim_start_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}');
        let named = |start: &str| line.strip_prefix(start).map(str::trim);
        if let Some(path) = named("*** Add File: ") {
            writes.push(path);
        } else if let Some(path) = named("*** Update File: ") {
            writes.push(path);
            from = Some(path);
        } else if let Some(path) = named("*** Delete File: ") {
            takes.push(path);
        } else if let Some(path) = named("*** Move to: ") {
            writes.push(path);
            takes.extend(from.take());
        }
    }
    (writes, takes)
}

/// Whether that is one variable being given a value, and nothing after it.
fn sets(statement: &str) -> bool {
    let Some((name, value)) = statement.split_once('=') else { return false };
    let mut quoted = None;
    let one_word = value.chars().all(|letter| {
        match quoted {
            Some(quote) if letter == quote => quoted = None,
            Some(_) => {}
            None if letter == '\'' || letter == '"' => quoted = Some(letter),
            None => return !letter.is_whitespace(),
        }
        true
    });
    one_word && is_name(name.strip_suffix('+').unwrap_or(name))
}

fn is_name(word: &str) -> bool {
    let starts = word.starts_with(|letter: char| letter.is_ascii_alphabetic() || letter == '_');
    starts && word.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// Whether a Bash command has no command in it: it only moves, sets, counts or tests, so it can change nothing, and
/// OpenCode does not ask about it. In doubt, it has one.
fn has_no_command(command: &str) -> bool {
    // Writing, or running something from inside a word.
    if command.contains(['>', '<', '`']) || command.contains("$(") {
        return false;
    }
    command.split([';', '\n', '&', '|']).map(str::trim).all(|statement| {
        let (first, rest) = statement.split_once(char::is_whitespace).unwrap_or((statement, ""));
        let between = |open: &str, close: &str| statement.starts_with(open) && statement.ends_with(close);
        let declares = matches!(first, "export" | "readonly" | "declare" | "typeset" | "local")
            && rest.split_whitespace().all(|one| one.starts_with('-') || is_name(one) || sets(one));
        let counts_or_tests = between("((", "))") || between("[[", "]]");
        statement.is_empty() || first == "cd" || first.starts_with('#') || counts_or_tests || declares || sets(statement)
    })
}

/// Whether OpenCode 2.6.7 runs that call without asking although it is opened to ask about everything. `done` is what it
/// says as the call ends.
pub(crate) fn runs_without_asking(tool: &str, input: &Value, done: &Value) -> bool {
    let never = |tool: &str| NEVER_ASK.contains(&tool);
    match tool {
        "shell" | "bash" => input["command"].as_str().is_some_and(has_no_command),
        // It asks for what its script calls, and says at the end what that was, as `opencode.models`.
        "execute" => done["rawOutput"]["metadata"]["toolCalls"].as_array().is_some_and(|calls| {
            calls.iter().all(|call| call["tool"].as_str().is_some_and(|tool| never(&tool.replace('.', "_"))))
        }),
        _ => never(tool),
    }
}

impl Limits {
    /// A path as OpenCode takes it: `~` is the person's folder.
    fn opencode_path(&self, path: &str) -> String {
        let home = path.strip_prefix('~').filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
        home.map_or_else(|| path.to_string(), |rest| format!("{}{rest}", self.home.display()))
    }

    /// Why a request of OpenCode's, of a chat in `project`, is answered no, from what it says of the call. `None` if it
    /// goes on.
    pub(super) fn refuses_request(&self, call: &Value, project: &str) -> Option<AwayNo> {
        let input = &call["rawInput"];
        // A script of Code Mode asks for each call it makes with the script, not with what that call runs.
        let Some(tool) = call["name"].as_str().filter(|tool| *tool != "execute" && input.is_object()) else {
            return Some(AwayNo::Untold);
        };
        // What it was given, and where OpenCode says that leads.
        let text = input["path"].as_str().or(input["filePath"].as_str());
        let places = call["locations"].as_array().into_iter().flatten().filter_map(|place| place["path"].as_str());
        let mut paths: Vec<String> = places.map(String::from).collect();
        let of_a_patch = tool == "patch" || tool == "apply_patch";
        let patch = input["patchText"].as_str().filter(|_| of_a_patch).unwrap_or_default();
        let (writes, takes) = patched(patch);
        paths.extend(text.into_iter().chain(writes).map(|path| self.opencode_path(path)));
        let on_each = |tool: &str| {
            paths.iter().find_map(|path| self.refuses(tool, &json!({ "file_path": path }), project))
        };
        let folder = || text.map(|path| self.opencode_path(path));
        match tool {
            "shell" | "bash" => {
                let command = input["command"].as_str();
                let run_in = input["workdir"].as_str().or(input["cwd"].as_str()).unwrap_or(".");
                let run_in = parts(&self.opencode_path(run_in), project);
                let (Some(command), Some((drive, names))) = (command, run_in) else { return Some(AwayNo::Untold) };
                self.refuses("Bash", &json!({ "command": command }), &format!("{drive}:\\{}", names.join("\\")))
            }
            "write" | "edit" | "patch" | "apply_patch" => {
                if paths.is_empty() && takes.is_empty() {
                    return Some(AwayNo::Untold);
                }
                let judging = Judging { limits: self, command: "", why: Cell::new(None) };
                let gone = takes.iter().any(|path| !judging.may_remove(&self.opencode_path(path), project));
                on_each("Write").or_else(|| gone.then(|| judging.why.get().unwrap_or(AwayNo::Untold)))
            }
            "read" => on_each("Read"),
            "grep" => self.refuses("Grep", &json!({ "path": folder(), "glob": input["include"] }), project),
            "glob" => self.refuses("Glob", &json!({ "path": folder(), "pattern": input["pattern"] }), project),
            // What no checkpoint brings back.
            "opencode_worktree_remove" => Some(AwayNo::NoWayBack),
            "subagent" | "webfetch" | "websearch" | "question" | "skill" | "todowrite" | "todoread" => None,
            // Work left for later, or in another session, whose requests would not come here.
            _ if tool.starts_with("automation_") || tool.starts_with("opencode_session_") => Some(AwayNo::Untold),
            // A connected program or a plugin's, as one of Claude's: by what it is called and what it is given.
            _ => self.refuses(&format!("mcp__opencode__{tool}"), input, project),
        }
    }
}
