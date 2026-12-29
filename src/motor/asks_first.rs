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
