//! What a second reader of the lock found to get past it, or to be asked for nothing.
use std::path::Path;

use serde_json::json;

use super::{Lock, Verdict};
use crate::motor::claude::{Claude, Guard};
use crate::motor::{Lengua as _, Suceso};

const SHOP: &str = r"C:\kiri-no-such-shop";
const INSIDE: &str = r"C:\kiri-no-such-shop\src\studio";

fn asks(tool: &str, command: &str) -> bool {
    let lock = Lock::kept(Path::new(SHOP), "src/studio");
    matches!(lock.judge(tool, &json!({ "command": command }), INSIDE), Verdict::Ask(_))
}

fn all_asked(tool: &str, commands: &[&str]) {
    let quiet: Vec<_> = commands.iter().filter(|command| !asks(tool, command)).collect();
    assert!(quiet.is_empty(), "written outside without asking: {quiet:#?}");
}

#[test]
fn curl_with_stuck_together_flags() {
    all_asked("Bash", &["curl -sSLo ../../tool.exe https://example.com/t", "curl -sLo ../../x https://example.com/t"]);
}

#[test]
fn powershell_copy_with_short_recurse() {
    all_asked("PowerShell", &[r"Copy-Item -r build ..\..\out", r"cp -r .\build ..\..\dist"]);
}

#[test]
fn plain_writers_that_are_not_listed() {
    all_asked("Bash", &["gzip ../../notes.txt", "sort -o ../../list.txt list.txt", "awk -i inplace '{print}' ../../a.txt"]);
}

#[test]
fn what_follows_a_commit_message_with_an_apostrophe() {
    all_asked("Bash", &["git commit -m \"$(cat <<'EOF'\nFix: don't crash\nEOF\n)\" && rm -rf ../../other"]);
}

#[test]
fn ordinary_removing_inside_asks_nothing() {
    assert!(!asks("PowerShell", r"rm -r -fo .\build"), "asked though it is inside");
}

#[test]
fn what_the_lock_asked_is_still_held_when_claude_names_another_reason() {
    // Real 2.1.358: with `ask: ["Bash(git push:*)"]` in the settings the card comes as "rule", not "hook".
    let mut claude = Claude::default().guarded(Guard::Inside(Lock::kept(Path::new(SHOP), "src/studio")));
    let call = json!({"command": "rm ../../x.txt"});
    claude.oye(&json!({"type":"control_request","request_id":"r-1","request":{"subtype":"hook_callback",
        "callback_id":"kiri-guard","input":{"cwd":INSIDE,"tool_name":"Bash","tool_input":call,"tool_use_id":"toolu_1"}}}));
    let (events, _) = claude.oye(&json!({"type":"control_request","request_id":"r-2","request":{"subtype":"can_use_tool",
        "tool_name":"Bash","input":call,"decision_reason_type":"rule","tool_use_id":"toolu_1"}}));
    let [Suceso::Permiso(card)] = &events[..] else { panic!("{events:?}") };
    assert!(card.held, "in Never ask, kiri answers yes to this by itself");
}
