//! Gathering what the note is made of: from the chat on the screen, from Claude's own files, which hold what the chat
//! has not brought up, and from git.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::git::{self, Git};
use super::note::Facts;
use crate::charla::Pieza;
use crate::historial::{dichos, es_de_la_charla};
use crate::motor::claude::como_se_escribe;
use crate::volver::Tramo;

/// A command with nothing after it, such as "/compact": it is for the program, not something they want.
fn bare_command(text: &str) -> bool {
    text.starts_with('/') && !text.contains(char::is_whitespace)
}

/// What the chat on the screen says: the messages, the plan, the tasks and the last two turns. It only counts from the
/// last time the chat started from nothing.
pub fn from_pieces(pieces: &[Pieza]) -> Facts {
    let from = pieces.iter().rposition(|piece| *piece == Pieza::DeNuevo).map_or(0, |at| at + 1);
    let mut facts = Facts::default();
    for piece in &pieces[from..] {
        match piece {
            Pieza::Persona { texto, .. } if !texto.trim().is_empty() && !bare_command(texto.trim()) => {
                facts.said.push(texto.trim().to_string());
                facts.turns.push((texto.trim().to_string(), String::new()));
            }
            Pieza::Respuesta { texto, .. } => {
                if let Some((_, answered)) = facts.turns.last_mut() {
                    let gap = if answered.is_empty() { "" } else { "\n\n" };
                    answered.push_str(gap);
                    answered.push_str(texto.trim());
                }
            }
            Pieza::Lista(tasks) => facts.tasks = tasks.clone(),
            Pieza::Paso(step) if step.nombre == "ExitPlanMode" => {
                let approved = step.resultado.as_ref().is_some_and(|end| !end.error);
                if let Some(plan) = step.entrada["plan"].as_str().filter(|_| approved) {
                    facts.plan = Some(plan.to_string());
                }
            }
            _ => {}
        }
    }
    facts.turns.drain(..facts.turns.len().saturating_sub(2));
    facts
}

/// What Claude's files say the person wrote, and the plan they approved last. `ends` gives the file of each session.
pub fn from_files(
    ends: &dyn Fn(&str) -> Option<PathBuf>,
    before: &[Tramo],
    session: Option<&str>,
) -> (Vec<String>, Option<String>) {
    // A whole one that nothing carries on from ends in a start from nothing: from there back, it was forgotten.
    let from = before.iter().rposition(|part| !part.sigue && part.refreshed.is_none()).map_or(0, |at| at + 1);
    let parts = before[from..].iter().map(|part| (part.sesion.as_str(), part.hasta.as_deref()));
    let mut read = Read::default();
    for (session, until) in parts.chain(session.map(|session| (session, None))) {
        if let Some(path) = ends(session) {
            read.file(&path, until);
        }
    }
    (read.said, read.plan)
}

#[derive(Default)]
struct Read {
    said: Vec<String>,
    plan: Option<String>,
    /// Plans shown and not yet answered, each with the number of its step.
    shown: Vec<(String, String)>,
    /// One session that carries on from another holds some of its messages again.
    seen: HashSet<String>,
}

impl Read {
    /// Line by line: there are files of a gigabyte, and most lines need no more than a look.
    fn file(&mut self, path: &Path, until: Option<&str>) {
        let Ok(file) = File::open(path) else { return };
        let mut file = BufReader::with_capacity(1 << 20, file);
        let mut line = vec![];
        while file.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
            let text = String::from_utf8_lossy(&line);
            let results = text.contains(r#""type":"tool_result""#);
            let typed = !results && (text.contains(r#""type":"user""#) || text.contains(r#""type":"queued_command""#));
            let plan = text.contains("ExitPlanMode") || results && !self.shown.is_empty();
            let stops = until.is_some_and(|until| text.contains(until));
            if (typed || plan || stops)
                && let Ok(row) = serde_json::from_str::<Value>(&text)
            {
                if until.is_some_and(|until| row["uuid"] == until) {
                    return;
                }
                self.row(&row);
            }
            line.clear();
        }
    }

    fn row(&mut self, row: &Value) {
        if !es_de_la_charla(row) {
            return;
        }
        let blocks = row["message"]["content"].as_array().into_iter().flatten();
        for block in blocks {
            if block["name"] == "ExitPlanMode" {
                if let (Some(id), Some(plan)) = (block["id"].as_str(), block["input"]["plan"].as_str()) {
                    self.shown.push((id.into(), plan.into()));
                }
            } else if let Some(at) = self.shown.iter().position(|(id, _)| block["tool_use_id"] == id.as_str()) {
                let (_, plan) = self.shown.remove(at);
                if block["is_error"] != true {
                    self.plan = Some(plan);
                }
            }
        }
        // One cut from another holds its messages again, under numbers of its own, each with the one it had beside.
        let numbers = [row["uuid"].as_str(), row["forkedFrom"]["messageUuid"].as_str()];
        let again = numbers.iter().flatten().any(|number| self.seen.contains(*number));
        self.seen.extend(numbers.iter().flatten().map(|number| number.to_string()));
        for said in dichos(row).into_iter().filter(|said| said.es_tuyo) {
            let text = como_se_escribe(&said.texto).trim().to_string();
            if !again && !text.is_empty() && !bare_command(&text) {
                self.said.push(text);
            }
        }
    }
}

/// The branch and what has changed against HEAD. Nothing, where there is no git.
pub fn from_git(folder: &Path, budget: Duration) -> (Option<String>, String) {
    const NEW_NAMED: usize = 20;
    let Ok(Some(root)) = git::root(folder) else { return (None, String::new()) };
    let git = Git { folder: &root, index: None, until: Instant::now() + budget, stop: None };
    let branch = git.line(&["symbolic-ref", "--short", "-q", "HEAD"]).ok().filter(|branch| !branch.is_empty());
    let compare = ["diff", "--no-ext-diff", "--no-textconv", "--stat=100", "--stat-count=30", "HEAD", "--"];
    let mut changes = git.line(&compare).unwrap_or_default();
    let new = git.pieces(&["ls-files", "-z", "--others", "--exclude-standard"]).unwrap_or_default();
    if !new.is_empty() {
        let more = match new.len().saturating_sub(NEW_NAMED) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let named = new[..new.len().min(NEW_NAMED)].join(", ");
        let gap = if changes.is_empty() { "" } else { "\n" };
        changes = format!("{changes}{gap}New, not yet in git: {named}{more}");
    }
    (branch, changes)
}

#[cfg(test)]
mod tests;
