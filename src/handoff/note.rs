//! The note the fresh session gets before the person's next message: made by kiri from what it already has, without
//! asking any AI. It is for an AI, so it is in English for every language. Beside it, in `.kiri/handoff/` in the project,
//! go the note whole and everything the person has written.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::charla::Hecho;

/// About 1,200 tokens, at four letters each.
pub const LIMIT: usize = 4_800;
/// From this many words on, a message of the person's says what they are after.
const LONG: usize = 40;

/// What the note is made of.
#[derive(Debug, Default, Clone)]
pub struct Facts {
    /// All the person has written since the chat last started from nothing, in order.
    pub said: Vec<String>,
    /// The plan they approved, if there was one.
    pub plan: Option<String>,
    /// The AI's list of tasks as it stands.
    pub tasks: Vec<(String, Hecho)>,
    /// What they wrote and what was answered, the newest last.
    pub turns: Vec<(String, String)>,
    pub branch: Option<String>,
    /// Its short name. Nothing, in a folder without git.
    pub checkpoint: Option<String>,
    /// What git says has changed against HEAD.
    pub changes: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// What goes before the message, cut to its limit.
    pub short: String,
    /// Nothing cut: what goes in "note.md".
    pub whole: String,
}

/// What the session from before a refresh is told when the chat goes back to it. `kept` are the files that could not be
/// put back, and nothing there means that none went back. `more`: how many beyond those.
pub fn back_note(folder: &Path, kept: Option<&[String]>, more: usize) -> String {
    let files = match kept {
        None => "The files have not been put back: they may have changes you do not remember making, so look before \
                 relying on what you remember of them."
            .into(),
        Some([]) => "The files of the project have been put back as they were then.".into(),
        Some(kept) => {
            let rest = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!(
                "The files of the project have been put back as they were then, except these, left as they are: {}{rest}.",
                kept.join(", ")
            )
        }
    };
    format!(
        "The person took this chat back to this session, as it was before its context was refreshed. What was said \
         after that is not in your memory. {files} The project's folder is {}.",
        folder.display()
    )
}

/// Where the files of one refresh go, from the project.
pub fn folder(thread: u64, n: u32) -> String {
    format!(".kiri/handoff/{thread}/{n}")
}

pub fn note(facts: &Facts, folder: &str) -> Note {
    let head = "This is the same chat with the person, carried on in a fresh session of yours because the one before \
                was getting full. On their screen it is the chat it was. Carry on from where it stood. Do not greet \
                them and do not sum this up.";
    let rest = format!(
        "## The rest\nIn {folder}/ in the project: note.md is this note whole, and said.md is everything the person \
         has written in this chat, word for word and numbered. What they decided along the way is there: read it \
         before going against something."
    );
    let blocks = blocks(facts);
    let join = |bodies: &[String]| {
        let said = blocks.iter().zip(bodies).map(|(block, body)| format!("{}\n{body}", block.lead));
        let all: Vec<String> = [head.to_string()].into_iter().chain(said).chain([rest.clone()]).collect();
        all.join("\n\n")
    };
    let whole: Vec<String> = blocks.iter().map(|block| block.body.clone()).collect();
    let fixed = join(&vec![String::new(); blocks.len()]).chars().count();
    let room = shares(&blocks, LIMIT.saturating_sub(fixed));
    let cut: Vec<String> = blocks.iter().zip(room).map(|(block, room)| fit(&block.body, room, block.file)).collect();
    Note { short: join(&cut), whole: join(&whole) }
}

/// One thing the note says.
struct Block {
    /// Its title, which is never cut.
    lead: String,
    body: String,
    /// How much of the room it gets when there is not enough for all.
    weight: usize,
    /// Where it is whole.
    file: &'static str,
}

/// Nothing that was said can close the mark the note travels in.
fn safe(text: &str) -> String {
    text.trim().replace("</system-reminder>", "</system reminder>")
}

fn blocks(facts: &Facts) -> Vec<Block> {
    let mut blocks = vec![];
    let mut add = |lead: &str, body: &str, weight, file| {
        blocks.push(Block { lead: lead.into(), body: safe(body), weight, file });
    };
    if let Some(first) = facts.said.first() {
        add("## The goal\nTheir first message, word for word:", first, 3, "said.md");
        // The first one alone is often just "continue".
        let long = facts.said.iter().rfind(|said| said.split_whitespace().count() >= LONG);
        if let Some(long) = long.filter(|long| *long != first) {
            add("Their last long message:", long, 3, "said.md");
        }
    }
    add("## Where things stand", &state(facts), 2, "note.md");
    if let Some(plan) = &facts.plan {
        add("## The plan they approved", plan, 3, "note.md");
    }
    if !facts.tasks.is_empty() {
        let line = |(task, how): &(String, Hecho)| {
            let mark = match how {
                Hecho::Hecho => 'x',
                Hecho::EnMarcha => '>',
                Hecho::Pendiente => ' ',
            };
            format!("- [{mark}] {task}")
        };
        let tasks: Vec<String> = facts.tasks.iter().map(line).collect();
        add("## Your tasks, as they stand", &tasks.join("\n"), 2, "note.md");
    }
    let last = facts.turns.len().saturating_sub(1);
    for (ix, (said, answered)) in facts.turns.iter().enumerate() {
        let lead = match ix {
            0 => "## The last turns, word for word\nThe person:",
            _ => "The person:",
        };
        // The newest is what the next message is most likely about.
        add(lead, said, if ix == last { 4 } else { 2 }, "said.md");
        add("You:", answered, if ix == last { 6 } else { 2 }, "note.md");
    }
    blocks
}

fn state(facts: &Facts) -> String {
    let branch = facts.branch.as_ref().map(|branch| format!("Branch: {branch}."));
    let checkpoint = match &facts.checkpoint {
        Some(name) => format!("Checkpoint of the files, made just before this: commit {name}."),
        None => "This folder has no git: there is no checkpoint of the files.".into(),
    };
    let changes = facts.changes.trim_end();
    let changes = (!changes.is_empty()).then(|| format!("Changed and not committed:\n{changes}"));
    branch.into_iter().chain([checkpoint]).chain(changes).collect::<Vec<_>>().join("\n")
}

/// How much of `room` each block gets: those that need less than their part leave the rest to the others.
fn shares(blocks: &[Block], mut room: usize) -> Vec<usize> {
    let mut shares = vec![0; blocks.len()];
    let mut open: Vec<usize> = (0..blocks.len()).collect();
    loop {
        let weight: usize = open.iter().map(|ix| blocks[*ix].weight).sum();
        let part = |ix: usize| room * blocks[ix].weight / weight.max(1);
        let needs = |ix: usize| blocks[ix].body.chars().count();
        let Some(at) = open.iter().position(|ix| needs(*ix) <= part(*ix)) else {
            open.iter().for_each(|ix| shares[*ix] = part(*ix));
            return shares;
        };
        let ix = open.remove(at);
        shares[ix] = needs(ix);
        room -= shares[ix];
    }
}

/// The whole text if it fits. If not, whole paragraphs from its start and from its end, and between them where the rest
/// is: the start says what it is about and the end is usually what is asked.
fn fit(text: &str, room: usize, file: &str) -> String {
    let long = |text: &str| text.chars().count();
    if long(text) <= room {
        return text.to_string();
    }
    let mark = format!("[cut here: the whole of it is in {file}]");
    let room = room.saturating_sub(long(&mark) + 4);
    let paragraphs: Vec<&str> = text.split("\n\n").collect();
    let (mut start, mut used) = (vec![], 0);
    for paragraph in &paragraphs {
        if used + long(paragraph) + 2 > room * 2 / 3 {
            break;
        }
        used += long(paragraph) + 2;
        start.push(paragraph.to_string());
    }
    if start.is_empty() {
        start.push(shortened(paragraphs[0], room * 2 / 3, false));
        used = long(&start[0]) + 2;
    }
    let mut end = vec![];
    for paragraph in paragraphs[start.len().min(paragraphs.len())..].iter().rev() {
        if used + long(paragraph) + 2 > room {
            break;
        }
        used += long(paragraph) + 2;
        end.insert(0, paragraph.to_string());
    }
    if end.is_empty() {
        end.push(shortened(paragraphs[paragraphs.len() - 1], room.saturating_sub(used), true));
    }
    start.into_iter().chain([mark]).chain(end).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The start of a paragraph that is too long by itself, or its end, without splitting a word if it can.
fn shortened(paragraph: &str, room: usize, from_the_end: bool) -> String {
    let letters: Vec<char> = paragraph.chars().collect();
    let room = room.saturating_sub(1).min(letters.len());
    if room == 0 {
        return String::new();
    }
    let breaks = |letter: &char| letter.is_whitespace();
    if from_the_end {
        let from = letters.len() - room;
        let from = letters[from..].iter().position(breaks).filter(|at| *at < room / 2).map_or(from, |at| from + at + 1);
        format!("…{}", letters[from..].iter().collect::<String>())
    } else {
        let to = letters[..room].iter().rposition(breaks).filter(|at| *at > room / 2).unwrap_or(room);
        format!("{}…", letters[..to].iter().collect::<String>())
    }
}

/// The note of one refresh, if it is still there: kiri's, or the one of when the program was called Lup.
pub fn kept(project: &Path, thread: u64, n: u32) -> Option<PathBuf> {
    let folder = folder(thread, n);
    let of_lup = folder.replacen(".kiri/", ".lup/", 1);
    [folder, of_lup].into_iter().map(|folder| project.join(folder).join("note.md")).find(|path| path.is_file())
}

/// The highest number already used for that thread there, also by the program when it was called Lup.
pub fn last_number(project: &Path, thread: u64) -> u32 {
    let folders = [".kiri", ".lup"].map(|own| project.join(own).join("handoff").join(thread.to_string()));
    let entries = folders.into_iter().flat_map(fs::read_dir).flatten().flatten();
    entries.filter_map(|entry| entry.file_name().to_str()?.parse().ok()).max().unwrap_or(0)
}

/// Writes "note.md" and "said.md". Its folder ignores itself, so git never sees any of it.
pub fn write(project: &Path, thread: u64, n: u32, whole: &str, said: &[String]) -> io::Result<()> {
    let here = project.join(folder(thread, n));
    // Through a link it would be writing somewhere else.
    let above = here.ancestors().take_while(|above| *above != project);
    if above.into_iter().any(|above| fs::symlink_metadata(above).is_ok_and(|about| about.is_symlink())) {
        return Err(io::Error::other("a folder of .kiri leads elsewhere"));
    }
    let ignore = project.join(".kiri").join("handoff").join(".gitignore");
    // Nor to one of its files.
    for file in [&ignore, &here.join("note.md"), &here.join("said.md")] {
        if fs::symlink_metadata(file).is_ok_and(|about| about.is_symlink()) {
            return Err(io::Error::other("a file of .kiri leads elsewhere"));
        }
    }
    fs::create_dir_all(&here)?;
    if !fs::read_to_string(&ignore).is_ok_and(|says| says.trim_end() == "*") {
        put(&ignore, "*\n")?;
    }
    let numbered = said.iter().enumerate().map(|(ix, said)| format!("## {}\n\n{said}\n", ix + 1));
    let said = format!("# What the person has written in this chat\n\n{}", numbered.collect::<Vec<_>>().join("\n"));
    put(&here.join("note.md"), whole)?;
    put(&here.join("said.md"), &said)
}

/// Writes a new file in the place of that name: one that is a second name of a file elsewhere is not written through.
fn put(path: &Path, text: &str) -> io::Result<()> {
    let beside = path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let done = fs::write(&beside, text).and_then(|()| fs::rename(&beside, path));
    if done.is_err() {
        fs::remove_file(&beside).ok();
    }
    done
}

#[cfg(test)]
mod tests;
