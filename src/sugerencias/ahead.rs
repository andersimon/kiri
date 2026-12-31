//! Grey while typing: how a message sent before went on, when it began the way this one does. Here are only the rules,
//! without the window. No AI is asked: it all comes from what the person has sent. And the arrows through the same.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};

use crate::enlace::secretos;
use crate::flotante::llana;

/// From this many letters that are not spaces there is something to go by.
const LETTERS: usize = 3;
/// A longer message is a pasted wall of text, not something to say again.
const WALL: usize = 600;
/// The most grey that is offered at once. A longer message goes on after Tab, so that nobody takes what they do not see.
const LONGEST: usize = 60;
/// With fewer letters than this left there is nothing to save anyone, and it would hide a message worth offering.
const LEAST: usize = 3;
/// A message with one of these may say a password in plain words, which does not look like a key. Not offering a few too
/// many costs nothing. Without accents.
const ABOUT_SECRETS: [&str; 10] = [
    "password", "passwd", "passphrase", "passcode", "contrase", "secret", "credential", "token", "apikey", "clave",
];
const SECRETS_IN_SHORT: [&str; 4] = ["key", "keys", "pwd", "pin"];
/// How begins what a program writes in the person's place in one of Claude's files.
const NOT_THEIRS: [&str; 5] =
    ["/", "<", "[", "Another Claude session sent", "This session is being continued"];
/// How many messages are kept in mind, the most recent ones.
pub const KEPT: usize = 5_000;

/// The line of a sent message that may be offered some day. Never one with something that looks like a key, a command
/// or a wall of text. Both of kiri's lists of what a key looks like have to let it through.
pub fn kept(message: &str) -> Option<&str> {
    let message = message.trim();
    let never = NOT_THEIRS.iter().any(|start| message.starts_with(start))
        || message.chars().count() > WALL
        || about_secrets(message)
        || crate::ayuda::tapa(message) != message
        || secretos::tapa(message) != message;
    let line = message.lines().next()?.trim_end();
    (!never && !line.is_empty()).then_some(line)
}

fn about_secrets(message: &str) -> bool {
    let plain: String = message.chars().map(llana).flat_map(char::to_lowercase).collect();
    plain.split(|letter: char| !letter.is_alphanumeric()).any(|word| {
        SECRETS_IN_SHORT.contains(&word) || ABOUT_SECRETS.iter().any(|start| word.starts_with(start))
    })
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
    (rest.chars().filter(|letter| letter.is_alphanumeric()).count() >= LEAST).then(|| short(rest))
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

/// What there is to walk through with the arrows: the messages as they come, the most recent first, without the empty
/// ones and without one twice in a row, which would look like an arrow that does nothing.
pub fn to_walk<'a>(sent: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut all: Vec<String> = sent.filter(|text| !text.trim().is_empty()).map(|text| text.replace("\r\n", "\n")).collect();
    all.dedup();
    all
}

/// Up and Down in the box, through what was sent in a chat. It goes on only while the box holds what it put there:
/// whoever changes it has made it theirs, and the arrows move the cursor again.
#[derive(Default)]
pub struct Walk(Option<(usize, String)>);

impl Walk {
    /// Whether what is written is what an arrow put there.
    pub fn on(&self, written: &str) -> bool {
        self.0.as_ref().is_some_and(|(_, put)| put == written)
    }

    /// What the box has to say after an arrow, or `None` if the arrow is for the cursor. It only starts in an empty box,
    /// so nothing half written is ever replaced, and in several lines it waits for the first one or the last one.
    pub fn arrow(&mut self, up: bool, written: &str, cursor: usize, sent: &[String]) -> Option<String> {
        let back = self.0.as_ref().filter(|(_, put)| put == written).map(|(back, _)| *back);
        if back.is_none() {
            self.0 = None;
            if !up || !written.is_empty() {
                return None;
            }
        }
        let in_between = if up { &written[..cursor] } else { &written[cursor..] };
        if in_between.contains('\n') {
            return None;
        }
        let next = match back {
            None => 0,
            Some(back) if up => back + 1,
            // Past the most recent one the box is empty, as it was.
            Some(0) => {
                self.0 = None;
                return Some(String::new());
            }
            Some(back) => back - 1,
        };
        let text = sent.get(next)?.clone();
        self.0 = Some((next, text.clone()));
        Some(text)
    }

    /// How the box says what has just been put in it, which may not be letter by letter what was given.
    pub fn landed(&mut self, written: &str) {
        if let Some((_, put)) = &mut self.0 {
            written.clone_into(put);
        }
    }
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

    use super::{LONGEST, Sent, Walk, first_word, kept, rest, to_walk};

    #[test]
    fn the_grey_is_how_an_old_message_went_on_as_it_was_written() {
        assert_eq!(rest("fix the", "Fix the oven, please"), Some(" oven, please"));
        assert_eq!(rest("  FIX   the ", "fix the Oven"), Some("Oven"));
        assert_eq!(rest("como esta", "Cómo estás hoy"), Some("s hoy"));
        // One letter more is nothing to offer.
        assert_eq!(rest("fin", "fine"), None);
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
            "log in with ana, password: hunter2",
            "la contraseña es pan123",
            "the key is 4471",
            "[Request interrupted by user]",
            "Another Claude session sent a message",
            "/compact",
            "   ",
            &"a wall ".repeat(200),
        ] {
            assert_eq!(kept(never), None, "{never}");
        }
        assert_eq!(kept("  look at src/oven.rs\nand tell me"), Some("look at src/oven.rs"));
        assert!(kept("the keyboard is slow").is_some());
    }

    #[test]
    fn the_arrows_walk_through_what_was_sent_and_never_over_a_draft() {
        let sent = to_walk(["third", " ", "third", "two\r\nlines", "first"].into_iter());
        assert_eq!(sent, ["third", "two\nlines", "first"]);
        let mut walk = Walk::default();
        // Up at the end of what there is, which is where the cursor is left.
        let up = |walk: &mut Walk, written: &str| walk.arrow(true, written, written.len(), &sent);
        let down = |walk: &mut Walk, written: &str| walk.arrow(false, written, written.len(), &sent);
        // Something half written is never replaced, and Down alone does nothing.
        assert_eq!(up(&mut walk, "a draft"), None);
        assert_eq!(down(&mut walk, ""), None);
        assert_eq!(up(&mut walk, ""), Some("third".into()));
        assert_eq!(up(&mut walk, "third"), Some("two\nlines".into()));
        assert!(walk.on("two\nlines") && !walk.on("two\nlines!"));
        // In the last line, Up moves the cursor: it walks from the first one. Down, the other way round.
        assert_eq!(up(&mut walk, "two\nlines"), None);
        assert_eq!(walk.arrow(false, "two\nlines", 0, &sent), None);
        assert_eq!(walk.arrow(true, "two\nlines", 0, &sent), Some("first".into()));
        // There is no older one.
        assert_eq!(up(&mut walk, "first"), None);
        assert_eq!(down(&mut walk, "first"), Some("two\nlines".into()));
        assert_eq!(down(&mut walk, "two\nlines"), Some("third".into()));
        assert_eq!(down(&mut walk, "third"), Some(String::new()));
        assert_eq!(down(&mut walk, ""), None);
        // Once changed it is theirs.
        assert_eq!(up(&mut walk, ""), Some("third".into()));
        assert_eq!(up(&mut walk, "third, but mine"), None);
        assert_eq!(down(&mut walk, "third"), None);
        assert_eq!(Walk::default().arrow(true, "", 0, &[]), None);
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
