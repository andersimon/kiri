//! Whether a file a note talks about is still what it was. What is kept of it is not its text but a print of its lines,
//! so it works without git, with changes not committed yet, and in a copy where the file is another.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::Path;

/// How many lines are kept of each file. Of longer ones, always the same sample: those whose sum is lowest.
const KEPT: usize = 512;
/// Nothing is said of one that weighs more than this.
const BIGGEST: u64 = 4 << 20;
/// From this much of it changed on, of a hundred, what was noted about it cannot be trusted.
const MUCH: u32 = 25;

/// How a file was when it was noted.
#[derive(Debug, Clone, PartialEq)]
pub enum Print {
    /// It was not there: the note may be about having taken it away.
    Absent,
    /// It could not be looked at. Nothing is ever said of it.
    Unknown,
    Lines { count: u32, sums: Vec<u32> },
}

/// How it is now.
pub enum Now {
    Absent,
    Unknown,
    Lines(HashSet<u32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// How much of it, of a hundred.
    Much(u32),
    Gone,
    Appeared,
}

pub fn look(path: &Path) -> Now {
    match fs::symlink_metadata(path) {
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Now::Absent,
        Ok(about) if about.is_file() && about.len() <= BIGGEST => match fs::read(path) {
            Ok(bytes) => Now::Lines(sums(&bytes)),
            Err(_) => Now::Unknown,
        },
        _ => Now::Unknown,
    }
}

/// Each different line once, however it ends and whatever it is indented with: tidying a file up does not change it.
fn sums(bytes: &[u8]) -> HashSet<u32> {
    let lines = bytes.split(|letter| *letter == b'\n').map(<[u8]>::trim_ascii);
    lines.filter(|line| !line.is_empty()).map(sum).collect()
}

/// FNV-1a. Rust's own may change from one version to the next, and these are saved.
fn sum(line: &[u8]) -> u32 {
    line.iter().fold(0x811c_9dc5, |sum, letter| (sum ^ u32::from(*letter)).wrapping_mul(0x0100_0193))
}

impl Print {
    pub fn of(now: &Now) -> Self {
        match now {
            Now::Absent => Self::Absent,
            Now::Unknown => Self::Unknown,
            Now::Lines(all) => {
                let lowest: BTreeSet<u32> = all.iter().copied().collect();
                Self::Lines { count: all.len() as u32, sums: lowest.into_iter().take(KEPT).collect() }
            }
        }
    }

    /// What has happened to it since, if it is enough to matter.
    pub fn change(&self, now: &Now) -> Option<Change> {
        match (self, now) {
            (Self::Unknown, _) | (_, Now::Unknown) | (Self::Absent, Now::Absent) => None,
            (Self::Absent, Now::Lines(_)) => Some(Change::Appeared),
            (Self::Lines { .. }, Now::Absent) => Some(Change::Gone),
            (Self::Lines { count, sums }, Now::Lines(now)) => {
                let share = |part: usize, whole: usize| (part * 100).checked_div(whole).unwrap_or(0) as u32;
                let lost = share(sums.iter().filter(|sum| !now.contains(sum)).count(), sums.len());
                // All it had may still be there and be the smaller part of what it is.
                let grown = share(now.len().saturating_sub(*count as usize), now.len());
                Some(lost.max(grown)).filter(|much| *much >= MUCH).map(Change::Much)
            }
        }
    }

    /// As it is saved: nothing for one that was not there, empty for one that could not be looked at.
    pub fn saved(&self) -> Option<Vec<u8>> {
        match self {
            Self::Absent => None,
            Self::Unknown => Some(vec![]),
            Self::Lines { count, sums } => {
                Some([count].into_iter().chain(sums).flat_map(|number| number.to_le_bytes()).collect())
            }
        }
    }

    pub fn read(saved: Option<&[u8]>) -> Self {
        let Some(saved) = saved else { return Self::Absent };
        let mut numbers = saved.as_chunks::<4>().0.iter().map(|four| u32::from_le_bytes(*four));
        match numbers.next() {
            None => Self::Unknown,
            Some(count) => Self::Lines { count, sums: numbers.collect() },
        }
    }
}
