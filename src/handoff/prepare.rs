//! What a refresh does before the new session is opened, off the window's thread: the checkpoint, the note and its
//! files. If any of it fails there is no refresh: in a folder with git there is none without its checkpoint.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context as _;

use super::checkpoint::{self, Shelf};
use super::{gather, note};
use crate::charla::Pieza;
use crate::historial;
use crate::memory::{Entry, capture};
use crate::volver::Tramo;

/// The checkpoint gets this long. After it, the refresh waits for the next turn.
pub const CHECKPOINT: Duration = Duration::from_secs(20);

pub struct Job {
    pub project: PathBuf,
    pub thread: u64,
    pub pieces: Vec<Pieza>,
    /// Claude's earlier sessions and the one that is open: their files hold what the chat has not brought up.
    pub claude: Option<(Vec<Tramo>, Option<String>)>,
    /// Where kiri keeps its things.
    pub data: PathBuf,
    /// The name of its AI.
    pub ai: String,
}

#[derive(Debug)]
pub struct Prepared {
    /// What goes before the next message.
    pub note: String,
    pub n: u32,
    pub checkpoint: Option<String>,
    /// What the project's memory keeps of it, once it has taken place.
    pub entry: Option<Entry>,
}

/// Where what a checkpoint left out is kept, to leave it alone when going back.
pub fn record(data: &Path, thread: u64, n: u32) -> PathBuf {
    data.join("handoff").join(thread.to_string()).join(format!("{n}.json"))
}

/// The highest number of that thread with a record. A data folder brought over from Lup has some whose note is not where
/// kiri looks for one: none is written over.
fn last_record(data: &Path, thread: u64) -> u32 {
    let records = std::fs::read_dir(data.join("handoff").join(thread.to_string())).into_iter().flatten().flatten();
    records.filter_map(|record| record.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).max().unwrap_or(0)
}

pub fn prepare(job: Job) -> anyhow::Result<Prepared> {
    let after = note::last_number(&job.project, job.thread).max(last_record(&job.data, job.thread));
    let checkpoint = checkpoint::take(&job.project, job.thread, Shelf::Refresh, after, CHECKPOINT)?;
    let mut facts = gather::from_pieces(&job.pieces);
    if let Some((before, session)) = &job.claude {
        let file = |session: &str| historial::archivo_de(&job.project, session);
        let (said, plan) = gather::from_files(&file, before, session.as_deref());
        // With none of its files there, what is on the screen is what there is.
        if said.len() >= facts.said.len() {
            facts.said = said;
        }
        facts.plan = plan.or(facts.plan);
    }
    (facts.branch, facts.changes) = gather::from_git(&job.project, CHECKPOINT / 2);
    facts.checkpoint = checkpoint.as_ref().map(|checkpoint| checkpoint.short().to_string());
    let n = checkpoint.as_ref().map_or(after + 1, |checkpoint| checkpoint.n);
    let made = note::note(&facts, &note::folder(job.thread, n));
    note::write(&job.project, job.thread, n, &made.whole, &facts.said).context(".kiri/handoff")?;
    if let Some(checkpoint) = &checkpoint {
        crate::guardado::escribe_json(&record(&job.data, job.thread, n), checkpoint)?;
    }
    let entry = capture::of_refresh(&facts, &job.pieces, &job.ai, job.thread);
    Ok(Prepared { note: made.short, n, checkpoint: facts.checkpoint, entry })
}

#[cfg(test)]
mod tests;
