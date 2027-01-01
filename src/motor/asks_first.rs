//! What Claude has to ask about in "Ask only if risky".

/// Claude Code's `auto` mode has a second model that reviews each command and blocks what it finds dangerous, but by
/// itself that one does not ask before deleting or pushing. These become "ask" rules, which Claude Code honours in every
/// mode, so they are on in this one only: anywhere else they would add questions, over the person's own "allow" rules
/// too. They match how a command is written, so another way of writing it can get past them: a brake, not a wall.
pub const ASKS_FIRST: [&str; 24] = [
    "git push", "git push *", "git -C * push", "git -C * push *", "git -c * push", "git -c * push *", "git clean",
    "git clean *", "git reset --hard", "git reset --hard *", "git branch -D *",
    "rm *", "rmdir *", "del *", "Remove-Item *", "gh pr merge", "gh pr merge *", "gh release *", "gh repo delete",
    "gh repo delete *", "npm publish", "npm publish *", "cargo publish", "cargo publish *",
];

/// Unified permission decision shared by every engine that forwards permission requests to kiri.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

/// Uses kiri's shared Bash/PowerShell/cmd parser (`crate::crew::guard`) to decide whether a command
/// mutates files, chains risky steps, redirects output, or accesses the network.
pub fn parse_command_is_risky(command: &str) -> bool {
    crate::crew::guard::is_risky_command(command)
}

/// Matches a simple prefix/glob rule (supporting trailing `*` or `:*`).
#[allow(dead_code)]
fn matches_rule(rule: &str, command: &str) -> bool {
    let rule = rule.trim().to_ascii_lowercase();
    let cmd = command.trim().to_ascii_lowercase();
    if rule.is_empty() || rule == "*" {
        return !rule.is_empty();
    }
    if let Some(prefix) = rule.strip_suffix(":*").or_else(|| rule.strip_suffix(" *")) {
        let prefix = prefix.trim_end();
        cmd == prefix || cmd.starts_with(&format!("{prefix} "))
    } else if let Some(prefix) = rule.strip_suffix('*') {
        cmd.starts_with(prefix)
    } else {
        cmd == rule
    }
}

/// Evaluates a shell command under strict precedence:
/// 1. `deny` wins over everything.
/// 2. `ask` ALWAYS beats any saved `allow` rule (preventing saved-approval bypass).
/// 3. Risky/chained/wrapped commands matched by `crate::crew::guard` default to `Ask` unless denied.
/// 4. An explicit `allow` rule allows only non-risky commands not caught by `deny`/`ask`.
/// 5. Unknown/unmatched commands default to `Ask` (never silent allow).
#[allow(dead_code)]
pub fn evaluate_command(command: &str, deny: &[&str], ask: &[&str], allow: &[&str]) -> Decision {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Decision::Ask;
    }
    if deny.iter().any(|rule| matches_rule(rule, trimmed)) {
        return Decision::Deny;
    }
    if ask.iter().any(|rule| matches_rule(rule, trimmed)) {
        return Decision::Ask;
    }
    if parse_command_is_risky(trimmed) {
        return Decision::Ask;
    }
    if allow.iter().any(|rule| matches_rule(rule, trimmed)) {
        return Decision::Allow;
    }
    Decision::Ask
}

#[cfg(test)]
mod tests {
    use super::{Decision, evaluate_command, parse_command_is_risky};

    #[test]
    fn shared_parser_flags_chained_wrapped_and_powershell_risky_commands() {
        for cmd in [
            "git -C repo push",
            "git -c k=v push",
            "ls && rm -rf x",
            "powershell -Command \"Remove-Item x\"",
        ] {
            assert!(parse_command_is_risky(cmd), "expected risky: {cmd}");
            // Even with a broad saved allow rule, risky commands cannot silently auto-allow.
            assert_eq!(evaluate_command(cmd, &[], &[], &["*"]), Decision::Ask, "{cmd}");
        }
        assert!(!parse_command_is_risky("git status"));
        assert!(!parse_command_is_risky("cargo check"));
    }

    #[test]
    fn deny_beats_ask_and_ask_beats_saved_allow() {
        assert_eq!(evaluate_command("git status", &["git status"], &["git *"], &["git status"]), Decision::Deny);
        assert_eq!(evaluate_command("git status", &[], &["git status"], &["git status"]), Decision::Ask);
        assert_eq!(evaluate_command("git status", &[], &[], &["git status"]), Decision::Allow);
        assert_eq!(evaluate_command("unknown-tool --flag", &[], &[], &[]), Decision::Ask);
    }
}
