//! What kiri notes by itself, from what it already has: no AI is asked for anything.

use std::path::{Path, PathBuf};

use super::store::FILES;
use super::{Entry, Kind};
use crate::charla::{Hecho, Pieza};
use crate::handoff::note::Facts;
use crate::motor::herramienta::{cambios, primera_linea, recorta};

/// How much of each thing a chat had goes in its note.
const EACH: usize = 320;
/// And how many of its tasks, of each kind.
const TASKS: usize = 6;

/// Where a chat stood when it was refreshed. Nothing, if the AI had not said anything yet.
pub fn of_refresh(facts: &Facts, pieces: &[Pieza], ai: &str, chat: u64) -> Option<Entry> {
    let goal = facts.said.first()?;
    // The last thing it did is what the next one needs to know.
    let answer = facts.turns.iter().rev().map(|(_, answer)| answer.trim()).find(|answer| !answer.is_empty())?;
    // The first one alone is often just "continue".
    let asked = facts.said.iter().rfind(|said| said.split_whitespace().count() >= 8).unwrap_or(goal);
    let (done, left): (Vec<_>, Vec<_>) = facts.tasks.iter().partition(|(_, how)| *how == Hecho::Hecho);
    let named = |tasks: &[&(String, Hecho)]| tasks.iter().map(|(task, _)| task.as_str()).collect::<Vec<_>>().join("; ");
    let mut body = vec![format!("Asked: {}", in_one_line(asked))];
    if !done.is_empty() {
        body.push(format!("Done: {}", named(&done[done.len().saturating_sub(TASKS)..])));
    }
    if !left.is_empty() {
        body.push(format!("Not done yet: {}", named(&left[..left.len().min(TASKS)])));
    }
    body.push(format!("The AI's last answer began: {}", in_one_line(answer)));
    Some(Entry {
        kind: Kind::Refresh,
        // Short, as a title: what was asked comes right after.
        topic: recorta(&primera_linea(goal), 60),
        body: body.join("\n"),
        files: touched(pieces),
        ai: ai.into(),
        chat: chat.to_string(),
    })
}

/// What an attempt that was taken back left learned. The note is the one the AI wrote for it.
pub fn of_rewind(message: &str, note: &str, files: &[PathBuf], ai: &str, chat: u64) -> Entry {
    Entry {
        kind: Kind::Rewind,
        topic: match primera_linea(message) {
            line if line.is_empty() => "An attempt that was taken back".into(),
            line => line,
        },
        body: note.into(),
        files: files.iter().take(FILES).map(|file| file.to_string_lossy().into_owned()).collect(),
        ai: ai.into(),
        chat: chat.to_string(),
    }
}

fn in_one_line(text: &str) -> String {
    recorta(&text.split_whitespace().collect::<Vec<_>>().join(" "), EACH)
}

/// The files the chat has changed, the last ones first.
fn touched(pieces: &[Pieza]) -> Vec<String> {
    let mut files: Vec<String> = vec![];
    let steps = pieces.iter().rev().filter_map(|piece| match piece {
        Pieza::Paso(step) if step.resultado.as_ref().is_some_and(|end| !end.error) => Some(step),
        _ => None,
    });
    for change in steps.flat_map(|step| cambios(&step.nombre, &step.entrada)) {
        if !change.ruta.is_empty() && !files.iter().any(|file| Path::new(file) == Path::new(&change.ruta)) {
            files.push(change.ruta);
        }
        if files.len() == FILES {
            break;
        }
    }
    files
}
