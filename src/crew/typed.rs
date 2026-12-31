//! A message that hands work to a role: it starts with `@role`. Nowhere else in it, and never in what an AI says, so no AI
//! can set another going.

use super::Role;

/// The role, and the words for it.
pub fn typed(message: &str) -> Option<(Role, &str)> {
    let rest = message.trim_start().strip_prefix('@')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let role = Role::ALL.into_iter().find(|role| rest[..end].eq_ignore_ascii_case(role.name()))?;
    Some((role, rest[end..].trim()))
}

#[cfg(test)]
mod tests {
    use super::typed;
    use crate::crew::Role;

    #[test]
    fn only_at_the_start_and_only_a_whole_name() {
        assert_eq!(typed("@review the login"), Some((Role::Review, "the login")));
        assert_eq!(typed("  @Code\nfix it "), Some((Role::Code, "fix it")));
        assert_eq!(typed("@web"), Some((Role::Web, "")));
        for other in ["look at @review", "@reviewer x", "@review/a.rs", "@codex hi", "review", "@"] {
            assert_eq!(typed(other), None, "{other}");
        }
    }
}
