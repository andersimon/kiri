//! Lightweight intent routing for the crew's Auto mode. It reads the words only: no AI is asked, so routing costs
//! nothing and adds no turn before the message goes out.

use super::Role;

/// What a single word points at. Higher is more certain.
const REVIEW: [&str; 9] = ["review", "audit", "diff", "critique", "security", "vulnerability", "vulnerabilities", "awwwards", "pr"];
const PLAN: [&str; 11] = ["plan", "planning", "architecture", "architect", "roadmap", "outline", "approach", "spec", "design", "strategy", "steps"];
const WEB: [&str; 13] = ["docs", "documentation", "web", "browser", "website", "http", "https", "localhost", "port", "url", "fetch", "online", "page"];
const SCOUT: [&str; 12] = ["find", "search", "grep", "logs", "log", "trace", "explore", "locate", "codebase", "repository", "scan", "where"];
const CODE: [&str; 20] = [
    "fix", "implement", "edit", "change", "add", "remove", "delete", "rename", "refactor", "create", "write", "build",
    "test", "commit", "bug", "error", "crash", "patch", "update", "migrate",
];

/// Words that do not carry intent on their own.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#')
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase())
}

fn score<'a>(words: &[String], keywords: &[&'a str]) -> usize {
    words.iter().filter(|word| keywords.contains(&word.as_str())).count()
}

/// Picks a role for a message. `None` when nothing points clearly at one, so ordinary chat stays in its own chat.
pub fn classify(text: &str) -> Option<Role> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return None;
    }
    let words: Vec<String> = words(trimmed).collect();
    if words.is_empty() {
        return None;
    }
    let scores = [
        (Role::Review, score(&words, &REVIEW)),
        (Role::Web, score(&words, &WEB)),
        (Role::Plan, score(&words, &PLAN)),
        (Role::Scout, score(&words, &SCOUT)),
        (Role::Code, score(&words, &CODE)),
    ];
    // A tie is broken from the most specific job to the most general.
    let (role, best) = scores.into_iter().max_by_key(|(role, points)| (*points, tie_break(*role)))?;
    (best > 0).then_some(role)
}

fn tie_break(role: Role) -> u8 {
    match role {
        Role::Review => 5,
        Role::Web => 4,
        Role::Plan => 3,
        Role::Scout => 2,
        Role::Code => 1,
    }
}

/// The role a message goes to: the one picked in the composer, or the classified role in Auto.
pub fn pick(selected: Option<Role>, text: &str) -> Option<Role> {
    selected.or_else(|| classify(text))
}

#[cfg(test)]
mod tests {
    use super::{classify, pick};
    use crate::crew::Role;

    #[test]
    fn clear_intents_go_to_their_role() {
        for (text, expected) in [
            ("plan the architecture for the new importer", Role::Plan),
            ("outline the steps before coding", Role::Plan),
            ("implement the fix for the login bug", Role::Code),
            ("refactor this component and add tests", Role::Code),
            ("search the repo for where settings are stored", Role::Scout),
            ("find the stack trace in the logs", Role::Scout),
            ("read the docs for this http endpoint on localhost", Role::Web),
            ("check the documentation page and port", Role::Web),
            ("review the diff for security issues", Role::Review),
            ("audit the changes before I merge the pr", Role::Review),
        ] {
            assert_eq!(classify(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn ordinary_chat_and_slash_commands_stay_where_they_are() {
        for text in ["", "   ", "hola, que tal?", "thanks, that was fast", "/compact", "/away fix the bug"] {
            assert_eq!(classify(text), None, "{text}");
        }
    }

    #[test]
    fn a_picked_role_overrides_auto() {
        assert_eq!(pick(Some(Role::Scout), "fix the bug"), Some(Role::Scout));
        assert_eq!(pick(None, "fix the bug"), Some(Role::Code));
        assert_eq!(pick(None, "hola"), None);
    }
}
