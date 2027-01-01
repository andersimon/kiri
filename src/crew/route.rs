//! Single-owner conversation routing. kiri no longer bounces a message into a separate visible
//! role chat by keyword heuristics: one primary agent loop owns the thread and delegates work to
//! the configured specialists through its built-in broker tools. An explicitly picked role in the
//! composer is kept for callers that still show it, but automatic keyword classification is off.

use super::Role;

/// Keyword routing is intentionally disabled so the primary loop keeps its prefix cache intact.
/// Messages always stay in the primary conversation and specialists are called as tools instead.
#[allow(dead_code)]
pub fn classify(_text: &str) -> Option<Role> {
    None
}

/// The role a message goes to: only an explicit selection, never an automatic keyword match.
pub fn pick(selected: Option<Role>, _text: &str) -> Option<Role> {
    selected
}

#[cfg(test)]
mod tests {
    use super::{classify, pick};
    use crate::crew::Role;

    #[test]
    fn heuristics_never_bounce_messages_to_another_chat() {
        for text in [
            "plan the architecture for the new importer",
            "implement the fix for the login bug",
            "search the repo for where settings are stored",
            "read the docs for this http endpoint on localhost",
            "review the diff for security issues",
        ] {
            assert_eq!(classify(text), None, "{text}");
        }
    }

    #[test]
    fn only_an_explicit_selection_chooses_a_role() {
        assert_eq!(pick(Some(Role::Scout), "fix the bug"), Some(Role::Scout));
        assert_eq!(pick(None, "fix the bug"), None);
        assert_eq!(pick(None, "hola"), None);
    }
}
