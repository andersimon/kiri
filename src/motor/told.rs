//! What an AI is told when kiri holds it to something. It is for the AI, not for the person: all of it in English.

/// When a tool is asked for where only words are wanted.
pub const WORDS_ONLY: &str = "kiri asked for words only here, so no tool can be used. Answer in plain text with what you already know.";

/// When the person allows a command the lock asked about.
pub const SAID_YES: &str = "The person said yes.";

/// How the note about a lock starts, to tell it apart from the other notes waiting with it.
const LOCKED: &str = "The person has locked this chat to the folder";

/// What the AI is told, with the next message, when a chat is locked.
pub fn note_locked(folder: &str) -> String {
    format!(
        "{LOCKED} \"{folder}\" of the project: you can read anywhere, but change files only inside it. Do not go round \
         this with commands or scripts. If something outside it has to change, say what and why, and carry on with the \
         rest."
    )
}

/// And when the lock is taken away.
pub const NOTE_UNLOCKED: &str =
    "The person has unlocked this chat: you are no longer limited to one folder of the project.";

/// Why a tool that writes outside the folder does not run.
pub fn refusal(folder: &str) -> String {
    format!(
        "{LOCKED} \"{folder}\"{REFUSED} Do not go round it with commands or scripts. If something outside has to change, \
         say what and why, and carry on with the rest."
    )
}

const REFUSED: &str = ": nothing outside it can be changed.";

/// What a step answered, without the hook's name that Claude may put before what a hook said.
pub fn after_hook_name(result: &str) -> &str {
    let said = result.trim_start();
    let named = said.strip_prefix("PreToolUse:").and_then(|named| named.split_once("hook error: "));
    named.map_or(said, |(_, said)| said)
}

/// The folder, if that is what a step answered because the lock refused it.
/// Read from what is kept, so a chat opened again says it too.
pub fn refused_folder(result: &str) -> Option<&str> {
    after_hook_name(result).strip_prefix(LOCKED)?.strip_prefix(" \"")?.split_once(&format!("\"{REFUSED}")).map(|(folder, _)| folder)
}

/// Why the person is asked about a command.
pub fn doubt(folder: &str) -> String {
    format!("This command could change files outside \"{folder}\", the folder the person has locked this chat to.")
}

/// Why `/away` does not let something run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwayNo {
    /// A forced push, or deleting what is on the server.
    Push,
    /// The checkpoint could not bring it back.
    NoWayBack,
    Outside,
    Secret,
    /// What it would change cannot be told.
    Untold,
    /// The settings of the AI's own program, which could lift these limits.
    Settings,
}

/// How all of those start, to tell them apart in what a step answered.
const NOT_IN_AWAY: &str = "Not allowed in /away: ";

/// Whether that is what a step answered because `/away` did not let it run. Read from what is kept.
pub fn refused_in_away(result: &str) -> bool {
    after_hook_name(result).starts_with(NOT_IN_AWAY)
}

/// What the AI is told when `/away` does not let a tool run.
pub fn not_in_away(why: AwayNo) -> &'static str {
    match why {
        AwayNo::Push => "Not allowed in /away: forcing a push or deleting anything on the server; go on without it.",
        AwayNo::NoWayBack => {
            "Not allowed in /away: it could not be undone (.git, kiri's checkpoints or ignored files); go on without it."
        }
        AwayNo::Outside => {
            "Not allowed in /away: changing anything outside the project and what the request names; go on without it."
        }
        AwayNo::Secret => "Not allowed in /away: opening or changing a secret file or a sign-in; go on without it.",
        AwayNo::Untold => {
            "Not allowed in /away: kiri cannot tell what this would change; write the paths out in full (`find … -exec sed \
             -i … {} +` and `git apply` pass too), or go on without it."
        }
        AwayNo::Settings => {
            "Not allowed in /away: changing OpenCode's settings or plugins, which could lift these limits; go on without it."
        }
    }
}

/// What waits to be told, with only the last word on the lock in it: locked to `now`, or no longer locked, or nothing
/// said of it at all. The notes waiting together are one paragraph each.
pub fn with_lock(waiting: Option<String>, now: Option<Option<&str>>) -> Option<String> {
    let older = |part: &str| part.starts_with(LOCKED) || part == NOTE_UNLOCKED && now.is_some();
    let waiting = waiting.unwrap_or_default();
    let mut parts: Vec<String> =
        waiting.split("\n\n").filter(|part| !part.is_empty() && !older(part)).map(String::from).collect();
    parts.extend(now.map(|folder| folder.map_or_else(|| NOTE_UNLOCKED.to_string(), note_locked)));
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::{AwayNo, NOTE_UNLOCKED, not_in_away, note_locked, refusal, refused_folder, refused_in_away, with_lock};

    #[test]
    fn a_step_that_away_refused_is_known_by_what_it_answered() {
        for why in [AwayNo::Push, AwayNo::NoWayBack, AwayNo::Outside, AwayNo::Secret, AwayNo::Untold, AwayNo::Settings] {
            assert!(refused_in_away(not_in_away(why)), "{why:?}");
            assert!(refused_in_away(&format!("PreToolUse:Write hook error: {}", not_in_away(why))), "{why:?}");
        }
        assert!(!refused_in_away(&refusal("a")));
        assert!(!refused_in_away(&format!("The file says: {}", not_in_away(AwayNo::Push))));
    }

    #[test]
    fn a_step_the_lock_refused_is_known_by_what_it_answered() {
        assert_eq!(refused_folder(&refusal("src/studio")), Some("src/studio"));
        assert_eq!(refused_folder(&format!("PreToolUse:Write hook error: {}", refusal("src/my \"own\""))), Some("src/my \"own\""));
        for other in [note_locked("a"), "PreToolUse:Write hook error: something else".into(), format!("The file says: {}", refusal("a"))] {
            assert_eq!(refused_folder(&other), None, "{other}");
        }
    }

    #[test]
    fn only_the_last_word_on_the_lock_waits_and_the_other_notes_stay() {
        let said = |waiting: &str, now| with_lock((!waiting.is_empty()).then(|| waiting.to_string()), now);
        let (a, b) = (note_locked("a"), note_locked("b"));
        assert!(a.contains("\"a\"") && !a.contains('\n'));
        assert_eq!(said("", Some(Some("a"))), Some(a.clone()));
        assert_eq!(said(&format!("you moved\n\n{a}"), Some(Some("b"))), Some(format!("you moved\n\n{b}")));
        assert_eq!(said(&a, Some(None)), Some(NOTE_UNLOCKED.into()));
        assert_eq!(said(NOTE_UNLOCKED, Some(Some("a"))), Some(a.clone()));
        // Said nothing of: an old lock goes all the same, and that it was taken away still has to be said.
        assert_eq!(said(&format!("{a}\n\nyou moved"), None), Some("you moved".into()));
        assert_eq!(said(NOTE_UNLOCKED, None), Some(NOTE_UNLOCKED.into()));
        assert_eq!(said(&a, None), None);
    }
}
