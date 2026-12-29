//! Grey while typing: how a message sent before went on, when it began the way this one does. Here are only the rules,
//! without the window. No AI is asked: it all comes from what the person has sent.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};

use crate::enlace::secretos;
use crate::flotante::llana;

/// From this many letters that are not spaces there is something to go by.
const LETTERS: usize = 3;
/// A longer message is a pasted wall of text, not something to say again.
const WALL: usize = 600;
/// The most grey that is offered at once.
const LONGEST: usize = 120;
/// How many messages are kept in mind, the most recent ones.
pub const KEPT: usize = 5_000;

/// The line of a sent message that may be offered some day. Never one with something that looks like a key, a command
/// or a wall of text. Both of Lup's lists of what a key looks like have to let it through.
pub fn kept(message: &str) -> Option<&str> {
    let message = message.trim();
    let never = message.starts_with('/')
        || message.chars().count() > WALL
        || crate::ayuda::tapa(message) != message
        || secretos::tapa(message) != message;
    let line = message.lines().next()?.trim_end();
    (!never && !line.is_empty()).then_some(line)
}

/// How `old` went on, if `typed` is how it begins. Capitals, accents and how many spaces there are do not matter.
fn rest<'a>(typed: &str, old: &'a str) -> Option<&'a str> {
    let mut theirs = old.char_indices().peekable();
    let mut mine = typed.trim_start().chars().peekable();
    while let Some(letter) = mine.next() {
        let (_, other) = theirs.next()?;
        if letter.is_whitespace() && other.is_whitespace() {
            while mine.next_if(|next| next.is_whitespace()).is_some() {}
            while theirs.next_if(|(_, next)| next.is_whitespace()).is_some() {}
        } else if letter != other && llana(letter) != llana(other) {
            return None;
        }
    }
    let rest = &old[theirs.peek().map_or(old.len(), |(at, _)| *at)..];
    (!rest.trim().is_empty()).then(|| short(rest))
}

/// No longer than `LONGEST`, and cut between words if it can be.
fn short(rest: &str) -> &str {
    let Some((end, _)) = rest.char_indices().nth(LONGEST) else { return rest.trim_end() };
    let cut = &rest[..end];
    let whole = match rest[end..].starts_with(char::is_whitespace) {
        true => cut,
        false => cut.rfind(char::is_whitespace).map_or(cut, |at| &cut[..at]),
    };
    if whole.trim().is_empty() { cut } else { whole.trim_end() }
}

/// The next word of the grey, with the space before it.
pub fn first_word(rest: &str) -> &str {
    let start = rest.len() - rest.trim_start().len();
    let end = rest[start..].find(char::is_whitespace).map_or(rest.len(), |at| start + at);
    &rest[..end]
}

struct Message {
    project: PathBuf,
    line: Box<str>,
}

/// What the person has sent, the most recent first. It lives in memory only: nothing of it is saved again.
#[derive(Default)]
pub struct Sent(VecDeque<Message>);

impl Global for Sent {}

impl Sent {
    /// One that has just been sent, in that project.
    pub fn now(&mut self, project: &Path, message: &str) {
        if let Some(line) = kept(message) {
            self.0.push_front(Message { project: project.into(), line: line.into() });
            self.0.truncate(KEPT);
        }
    }

    /// One from before, older than all there are. In the order they are found: the most recent first.
    pub fn before(&mut self, project: &Path, message: &str) {
        if self.0.len() < KEPT && let Some(line) = kept(message) {
            self.0.push_back(Message { project: project.into(), line: line.into() });
        }
    }

    /// What was read from before goes behind what has been sent in the meantime.
    pub fn older(&mut self, mut read: Self) {
        self.0.append(&mut read.0);
        self.0.truncate(KEPT);
    }

    /// The grey for what is typed: from the most recent message of this project that began like it, or else from the
    /// most recent of any other.
    pub fn offer(&self, typed: &str, project: &Path) -> Option<&str> {
        if typed.chars().filter(|letter| !letter.is_whitespace()).count() < LETTERS {
            return None;
        }
        let mut elsewhere = None;
        for message in &self.0 {
            // With one from elsewhere already, only this project's are worth looking at.
            let here = message.project == project;
            if !here && elsewhere.is_some() {
                continue;
            }
            let Some(rest) = rest(typed, &message.line) else { continue };
            if here {
                return Some(rest);
            }
            elsewhere = Some(rest);
        }
        elsewhere
    }

    pub fn add(project: &Path, message: &str, cx: &mut App) {
        cx.default_global::<Self>();
        cx.update_global(|sent: &mut Self, _| sent.now(project, message));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{LONGEST, Sent, first_word, kept, rest};

    #[test]
    fn the_grey_is_how_an_old_message_went_on_as_it_was_written() {
        assert_eq!(rest("fix the", "Fix the oven, please"), Some(" oven, please"));
        assert_eq!(rest("  FIX   the ", "fix the Oven"), Some("Oven"));
        assert_eq!(rest("como esta", "Cómo estás hoy"), Some("s hoy"));
        assert_eq!(rest("fix the oven", "fix the oven"), None);
        assert_eq!(rest("Fix The Oven ", "fix the oven"), None);
        assert_eq!(rest("fix ", "fixture"), None);
        assert_eq!(rest("oven", "fix the oven"), None);
        // Cut between words, and never longer than the most.
        let long = "word ".repeat(60);
        let cut = rest("word", &long).unwrap();
        assert!(cut.chars().count() <= LONGEST && cut.ends_with("word"), "{cut:?}");
        assert_eq!(first_word(" the oven"), " the");
        assert_eq!(first_word("ture the oven"), "ture");
        assert_eq!(first_word(" end"), " end");
    }

    #[test]
    fn keys_commands_and_walls_of_text_are_never_offered() {
        for never in [
            "use API_KEY=abc123 for the test",
            "the token is ghp_0123456789abcdefghij",
            "use sk-abcdefghij0123456789 now",
            "connect to postgres://ana:secret@host.com/bread",
            "first line is fine\nPASSWORD=hunter2",
            "/compact",
            "   ",
            &"a wall ".repeat(200),
        ] {
            assert_eq!(kept(never), None, "{never}");
        }
        assert_eq!(kept("  look at src/oven.rs\nand tell me"), Some("look at src/oven.rs"));
    }

    #[test]
    fn this_project_goes_first_and_then_the_most_recent() {
        let (here, there) = (Path::new("C:/bread"), Path::new("C:/web"));
        let mut sent = Sent::default();
        sent.before(there, "add the hours to the page");
        sent.before(here, "add the rye loaf");
        sent.before(here, "add the oat loaf");
        assert_eq!(sent.offer("add", here), Some(" the rye loaf"));
        assert_eq!(sent.offer("add", there), Some(" the hours to the page"));
        assert_eq!(sent.offer("add the o", there), Some("at loaf"), "nothing here: from another");
        // Three letters that are not spaces.
        assert_eq!(sent.offer("a d", here), None);
        assert_eq!(sent.offer("ad ", here), None);
        sent.now(here, "add the seed loaf");
        assert_eq!(sent.offer("add", here), Some(" the seed loaf"));
        sent.now(here, "add API_KEY=abc123");
        assert_eq!(sent.offer("add", here), Some(" the seed loaf"));
        // What was read late goes behind what was sent in the meantime.
        let mut read = Sent::default();
        read.before(here, "add the old loaf");
        sent.older(read);
        assert_eq!(sent.offer("add", here), Some(" the seed loaf"));
        assert_eq!(sent.offer("add the o", here), Some("at loaf"));
    }
}
