//! What the person sent in each conversation, for the grey that finishes what they type. Only the end of each one is
//! read, and nothing of it is saved.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{De, Fuente, fuentes};
use crate::charla::Pieza;
use crate::guardado::{self, HiloGuardado};
use crate::hilo::Estado;
use crate::historial;
use crate::ias::Ia;
use crate::motor::claude;

/// The most recently used conversations that are read. Older ones are rarely said again.
const CONVERSATIONS: usize = 200;
/// How much of the end of each of Claude's files. It is mostly what programs answered, so much more than what was said
/// has to be looked at: this is a good many messages, and even with all of them full it is read in a moment.
const TAIL: u64 = 2 * 1024 * 1024;

/// A message of the person's, with its project and when it was, in seconds since 1970.
#[derive(Debug, PartialEq)]
pub struct Said {
    pub project: PathBuf,
    pub when: u64,
    pub text: String,
}

/// All of them, the most recent first. It reads the disk: not for the window's thread.
pub fn sent(threads: Vec<(HiloGuardado, Estado)>, projects: &[PathBuf]) -> Vec<Said> {
    let of_thread: Vec<(u64, PathBuf)> = threads.iter().map(|(hilo, _)| (hilo.id, hilo.proyecto.clone())).collect();
    let mut sources = fuentes(threads, projects);
    sources.sort_by_key(|source| std::cmp::Reverse(source.cuando));
    let mut said = vec![];
    for source in sources.into_iter().take(CONVERSATIONS) {
        let project = match &source.de {
            De::Hilo(id) => of_thread.iter().find(|(thread, _)| thread == id).map(|(_, project)| project.clone()),
            De::Suelta { proyecto, .. } => Some(proyecto.clone()),
        };
        if let Some(project) = project {
            said.extend(in_one(&source, &project));
        }
    }
    said.sort_by_key(|one| std::cmp::Reverse(one.when));
    said
}

/// Those of one conversation, the last one first.
fn in_one(source: &Fuente, project: &Path) -> Vec<Said> {
    let said = |text: String, when| Said { project: project.into(), when, text };
    if source.ia == Ia::Claude {
        let Ok(length) = std::fs::metadata(&source.ruta).map(|data| data.len()) else { return vec![] };
        let Some((_, tail)) = historial::trozo(&source.ruta, length.saturating_sub(TAIL), length) else { return vec![] };
        return tail.lines().rev().filter_map(of_claude).map(|(text, when)| said(text, when.unwrap_or(source.cuando))).collect();
    }
    let pieces = guardado::mira_charla(&source.ruta).unwrap_or_default();
    let theirs = pieces.into_iter().rev().filter_map(|piece| match piece {
        Pieza::Persona { texto, cuando, .. } => Some(said(texto, cuando.unwrap_or(source.cuando))),
        _ => None,
    });
    theirs.collect()
}

/// What the person wrote in that line of one of Claude's files, and when. Most lines are not theirs, and understanding
/// each one whole costs far more than looking at it first.
fn of_claude(line: &str) -> Option<(String, Option<u64>)> {
    let may_be = line.contains(r#""type":"user""#) || line.contains(r#""type":"queued_command""#);
    if !may_be || line.contains(r#""type":"tool_result""#) {
        return None;
    }
    let row: Value = serde_json::from_str(line).ok()?;
    let theirs = historial::dichos(&row).into_iter().find(|said| said.es_tuyo)?;
    let when = row["timestamp"].as_str().and_then(historial::segundos);
    Some((claude::como_se_escribe(&theirs.texto), when))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// With the conversations of this computer. It says how many there are and how long it takes, never what they say.
    #[test]
    #[ignore = "reads the person's own conversations"]
    fn how_long_the_real_ones_take() {
        let home = std::env::var("USERPROFILE").unwrap();
        let mut folders = std::fs::read_dir(home).unwrap().flatten().map(|entry| entry.path()).collect::<Vec<_>>();
        folders.retain(|folder| folder.is_dir());
        let start = std::time::Instant::now();
        let said = super::sent(vec![], &folders);
        let read = start.elapsed();
        let mut sent = crate::sugerencias::ahead::Sent::default();
        said.iter().for_each(|one| sent.before(&one.project, &one.text));
        let kept = said.iter().filter(|one| crate::sugerencias::ahead::kept(&one.text).is_some()).count();
        let all = start.elapsed();
        let start = std::time::Instant::now();
        let hits = ["now", "fix", "ok ", "make the", "zzz"].iter().filter(|typed| sent.offer(typed, &folders[0]).is_some());
        println!("{} said, {kept} kept, read in {read:?}, all in {all:?}, {} of 5 found in {:?}", said.len(), hits.count(), start.elapsed());
    }

    use super::of_claude;

    #[test]
    fn only_what_the_person_wrote_is_taken() {
        let user = |content| json!({"type": "user", "message": {"content": content}, "timestamp": "1970-01-01T00:01:00.000Z"});
        let line = user(json!("bake the rye")).to_string();
        assert_eq!(of_claude(&line), Some(("bake the rye".into(), Some(60))));
        let answer = user(json!([{"type": "tool_result", "content": "done"}])).to_string();
        let ai = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "sure"}]}}).to_string();
        let helper = json!({"type": "user", "isSidechain": true, "message": {"content": "count"}}).to_string();
        for not_theirs in [answer.as_str(), &ai, &helper, "cut in ha"] {
            assert_eq!(of_claude(not_theirs), None, "{not_theirs}");
        }
    }
}
