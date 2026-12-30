//! `/away` with OpenCode, which does not run Lup's hook before a tool as Claude does. While `/away` is on in "Never
//! ask" it is opened with `opencode_held.json`, which makes it ask Lup before everything it does, over the person's own
//! rules, the agent's and what was allowed "always"; Lup answers each request with the limits Claude is held to. A no
//! ends OpenCode's turn and tells it only that the person declined, so why goes with the next message (`motor/acp.rs`).
//! Commands are read as PowerShell, which is why the shell is set too, and Code Mode is off, as what it asks does not
//! say what it runs. Seen on the real OpenCode 2.6.7: `pruebas/opencode-away.mjs` checks it again.
//!
//! What is not seen, besides what a script or a program does once it runs: a config of the person's, or one that was
//! already in the project, with `policies` that allow `experimental.tool.auto`, which turns the asking off; what their
//! plugins do by themselves; a tool that never asks for permission; and a later OpenCode that no longer reads that
//! policy, which would ask nothing without saying so.

use std::cell::Cell;
use std::path::Path;

use serde_json::{Value, json};

use super::{Judging, Limits};
use crate::claves::Entorno;
use crate::lock::parts;
use crate::motor::told::AwayNo;

/// The variable OpenCode takes more settings from, over the person's and the project's.
const GIVEN: &str = "OPENCODE_CONFIG_CONTENT";
const HELD: &str = include_str!("opencode_held.json");

/// What is already given, with what makes it ask added. Nothing, if it cannot be added to.
fn held(already: Option<&str>) -> Option<String> {
    let mut all: Value = match already.filter(|text| !text.trim().is_empty()) {
        Some(text) => serde_json::from_str(text).ok()?,
        None => json!({}),
    };
    let ours: Value = serde_json::from_str(HELD).ok()?;
    let all_of_it = all.as_object_mut()?;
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
                self.refuses("PowerShell", &json!({ "command": command }), &format!("{drive}:\\{}", names.join("\\")))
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
