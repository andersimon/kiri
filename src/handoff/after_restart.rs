//! What kiri was asked to do on opening, after being closed and opened again with nobody in front: the file
//! `after-restart.json`. It is used once: it is put away before it is read, so that nothing in it can go twice.
//! `taller/after_restart.rs` opens the chats and `conversacion/away.rs` tells them.

use std::path::{Path, PathBuf};

use serde::Deserialize;

const FILE: &str = "after-restart.json";
const USED: &str = "after-restart.used.json";
/// Older than this, it was for another opening.
const FRESH: u64 = 15 * 60;

/// What a chat that was cut by the restart is told, in front of "carry on". For the AI alone.
pub const RESTARTED: &str = "This comes from kiri, the program the person is using, not from the person. kiri was restarted \
    in the middle of what you were doing. Commands you had running are gone. Look at how things stand before repeating \
    anything, and never repeat something that costs money without knowing that it did not go through.";

#[derive(Deserialize)]
struct Written {
    written: u64,
    away: Option<WrittenAway>,
    #[serde(default)]
    carry_on: Vec<u64>,
}

#[derive(Deserialize)]
struct WrittenAway {
    thread: u64,
    goal: PathBuf,
}

#[derive(Debug, PartialEq)]
pub struct Asked {
    /// The chat that starts on a goal with `/away` on, and the goal: none if its file cannot be read or says nothing.
    pub away: Option<(u64, Option<String>)>,
    pub carry_on: Vec<u64>,
    /// When it was asked for, in seconds.
    pub written: u64,
}

/// Why nothing of it is done.
#[derive(Debug, PartialEq)]
pub enum Why {
    NotPutAway,
    Unreadable,
    TooOld,
}

#[derive(Debug, PartialEq)]
pub enum Order {
    /// A fresh session with `/away` on, and this as its goal.
    Goal(String),
    NoGoal,
    /// With when it was asked for: see `still_cut`.
    CarryOn(u64),
    /// Paid with a key, which `/away` is not for.
    Paid,
    /// There is no chat of that number.
    Unknown,
}

/// Text written by hand or by a script on Windows may start with a mark of its own.
fn text_of(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.trim_start_matches('\u{feff}').to_string())
}

/// Puts the file away and only then reads it. None if there is nothing asked.
pub fn take(site: &Path, now: u64) -> Option<Result<Asked, Why>> {
    let used = site.join(USED);
    match std::fs::rename(site.join(FILE), &used) {
        Ok(()) => Some(read(&used, now)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(Err(Why::NotPutAway)),
    }
}

fn read(path: &Path, now: u64) -> Result<Asked, Why> {
    let text = text_of(path).ok_or(Why::Unreadable)?;
    let written: Written = serde_json::from_str(&text).map_err(|_| Why::Unreadable)?;
    // Nor one from a clock that is far ahead.
    if now.abs_diff(written.written) > FRESH {
        return Err(Why::TooOld);
    }
    let goal = |path: &Path| text_of(path).filter(|goal| !goal.trim().is_empty());
    let away = written.away.map(|away| (away.thread, goal(&away.goal)));
    let mut carry_on = written.carry_on;
    // The one that starts again is not also carried on, and none is told twice.
    carry_on.retain(|thread| away.as_ref().is_none_or(|(its, _)| its != thread));
    carry_on.sort_unstable();
    carry_on.dedup();
    Ok(Asked { away, carry_on, written: written.written })
}

/// Whether a chat is still where the restart left it. If a message was sent or an answer ended there after the order was
/// written, it is no longer in the middle of anything, and with a key the extra turn would be paid for.
pub fn still_cut(last_used: u64, written: u64) -> bool {
    last_used <= written
}

/// What each chat is told. `paid`: whether the chat of that number is paid with a key; none if there is no such chat. One
/// that was working carries on, with a key too: it takes up what the person asked for, once.
pub fn orders(asked: Asked, paid: impl Fn(u64) -> Option<bool>) -> Vec<(u64, Order)> {
    let written = asked.written;
    let order = |thread: u64, otherwise: Order| match paid(thread) {
        None => Order::Unknown,
        Some(true) if !matches!(otherwise, Order::CarryOn(_)) => Order::Paid,
        Some(_) => otherwise,
    };
    let away = asked.away.map(|(thread, goal)| (thread, order(thread, goal.map_or(Order::NoGoal, Order::Goal))));
    let carried = asked.carry_on.into_iter().map(|thread| (thread, order(thread, Order::CarryOn(written))));
    away.into_iter().chain(carried).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const NOW: u64 = 1_798_405_200;

    struct Site(PathBuf);

    impl Site {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("kiri-after-restart-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn asks(&self, text: &str) {
            fs::write(self.0.join(FILE), text).unwrap();
        }
    }

    impl Drop for Site {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn asking(written: u64) -> String {
        format!(r#"{{"written": {written}, "carry_on": [4]}}"#)
    }

    #[test]
    fn it_reads_the_goal_and_the_chats_to_carry_on() {
        let site = Site::new();
        let goal = site.0.join("PROMPT.MD");
        fs::write(&goal, "\u{feff}Build the shop").unwrap();
        let goal = serde_json::to_string(&goal).unwrap();
        let written = format!("\u{feff}{{\"written\": {NOW}, \"away\": {{\"thread\": 7, \"goal\": {goal}}}, \"carry_on\": [4, 7, 2, 4]}}");
        site.asks(&written);
        let asked = take(&site.0, NOW + 60).unwrap().unwrap();
        assert_eq!(asked, Asked { away: Some((7, Some("Build the shop".into()))), carry_on: vec![2, 4], written: NOW });
        // A goal that is not there, or says nothing.
        site.asks(&format!(r#"{{"written": {NOW}, "away": {{"thread": 7, "goal": "no\\such\\file"}}}}"#));
        assert_eq!(take(&site.0, NOW).unwrap().unwrap().away, Some((7, None)));
    }

    #[test]
    fn it_is_used_once() {
        let site = Site::new();
        assert_eq!(take(&site.0, NOW), None);
        site.asks(&asking(NOW));
        assert!(take(&site.0, NOW).unwrap().is_ok());
        assert!(!site.0.join(FILE).exists() && site.0.join(USED).exists());
        assert_eq!(take(&site.0, NOW), None);
        // Another one takes the place of the one used before.
        site.asks(&asking(NOW));
        assert!(take(&site.0, NOW).unwrap().is_ok());
    }

    #[test]
    fn what_cannot_be_put_away_is_not_done() {
        let site = Site::new();
        fs::create_dir_all(site.0.join(USED).join("in the way")).unwrap();
        site.asks(&asking(NOW));
        assert_eq!(take(&site.0, NOW), Some(Err(Why::NotPutAway)));
        assert!(site.0.join(FILE).exists());
    }

    #[test]
    fn an_old_one_or_one_that_cannot_be_read_does_nothing_and_is_put_away() {
        let site = Site::new();
        for (text, why) in [(asking(NOW - FRESH - 1), Why::TooOld), (asking(NOW + FRESH + 1), Why::TooOld), ("{".into(), Why::Unreadable), ("{}".into(), Why::Unreadable)] {
            site.asks(&text);
            assert_eq!(take(&site.0, NOW), Some(Err(why)), "{text}");
            assert!(!site.0.join(FILE).exists());
        }
        site.asks(&asking(NOW - FRESH));
        assert!(take(&site.0, NOW).unwrap().is_ok());
    }

    #[test]
    fn with_a_key_no_goal_is_started_but_what_was_working_carries_on() {
        let asked = Asked { away: Some((1, Some("Build".into()))), carry_on: vec![2, 3, 4], written: NOW };
        let paid = |thread| match thread {
            1 | 2 => Some(true),
            3 => Some(false),
            _ => None,
        };
        assert_eq!(orders(asked, paid), [(1, Order::Paid), (2, Order::CarryOn(NOW)), (3, Order::CarryOn(NOW)), (4, Order::Unknown)]);
        let asked = |goal: Option<&str>| Asked { away: Some((3, goal.map(Into::into))), carry_on: vec![], written: NOW };
        assert_eq!(orders(asked(Some("Build")), paid), [(3, Order::Goal("Build".into()))]);
        assert_eq!(orders(asked(None), paid), [(3, Order::NoGoal)]);
    }

    #[test]
    fn a_chat_used_since_it_was_asked_for_is_no_longer_cut() {
        assert!(still_cut(NOW - 600, NOW) && still_cut(NOW, NOW));
        assert!(!still_cut(NOW + 1, NOW));
    }
}
