//! The note: what it says, in what order, how it is cut, and the files beside it.

use std::fs;

use super::{Facts, LIMIT, folder, last_number, note, write};
use crate::charla::Hecho;
use crate::repo::pruebas::{Carpeta, pendiente, repo_de_usar_y_tirar};

fn facts() -> Facts {
    Facts {
        said: vec!["Make the autumn menu".into(), "the second one is the blue one".into(), "continue".into()],
        plan: Some("1. Read the menu\n2. Change it".into()),
        tasks: vec![("Read".into(), Hecho::Hecho), ("Change".into(), Hecho::EnMarcha), ("Tell".into(), Hecho::Pendiente)],
        turns: vec![("older question".into(), "older answer".into()), ("which colour?".into(), "1. red\n2. blue".into())],
        branch: Some("autumn".into()),
        checkpoint: Some("a1b2c3d".into()),
        changes: " menu.md | 2 +-".into(),
    }
}

fn at(note: &str, what: &str) -> usize {
    note.find(what).unwrap_or_else(|| panic!("missing {what:?} in:\n{note}"))
}

#[test]
fn it_says_all_of_it_in_order_and_word_for_word() {
    let made = note(&facts(), &folder(7, 2));
    assert_eq!(made.short, made.whole);
    let order = [
        "same chat", "fresh session", "Make the autumn menu", "autumn", "a1b2c3d", " menu.md | 2 +-", "1. Read the menu",
        "[x] Read", "[>] Change", "[ ] Tell", "older question", "older answer", "which colour?", "1. red\n2. blue",
        ".lup/handoff/7/2/", "said.md", "before going against",
    ];
    let places: Vec<usize> = order.iter().map(|what| at(&made.short, what)).collect();
    assert!(places.is_sorted(), "{places:?}\n{}", made.short);
    assert!(at(&made.short, "Do not greet") < at(&made.short, "Make the autumn menu"));
}

#[test]
fn the_last_long_message_goes_too_when_it_is_another() {
    let long = "please ".repeat(40);
    let short = "please ".repeat(39);
    let mut facts = facts();
    facts.turns.clear();
    facts.said = vec!["continue".into(), short.clone(), long.clone(), "ok".into()];
    let made = note(&facts, "f");
    assert!(made.short.contains("continue") && made.short.contains(long.trim_end()));
    facts.said = vec![long.clone(), "ok".into()];
    assert_eq!(note(&facts, "f").short.matches(long.trim_end()).count(), 1);
    facts.said = vec!["continue".into(), short.clone()];
    assert!(!note(&facts, "f").short.contains(short.trim_end()));
}

#[test]
fn what_does_not_fit_is_cut_at_a_paragraph_and_says_where_the_rest_is() {
    let paragraphs = |name: &str| (0..80).map(|n| format!("{name} paragraph {n:02} goes on for a while here.")).collect::<Vec<_>>().join("\n\n");
    let mut facts = facts();
    facts.said = vec![paragraphs("goal")];
    facts.plan = Some(paragraphs("plan"));
    facts.turns = vec![(paragraphs("older"), paragraphs("reply")), (paragraphs("last"), paragraphs("answer"))];
    let made = note(&facts, "f");
    assert!(made.short.chars().count() <= LIMIT, "{}", made.short.chars().count());
    assert!(made.short.chars().count() > LIMIT / 2);
    for name in ["goal", "plan", "older", "reply", "last", "answer"] {
        assert!(made.whole.contains(&paragraphs(name)), "{name} is not whole in note.md");
        // Each one keeps some of its own, and only whole paragraphs.
        let kept: Vec<&str> = made.short.lines().filter(|line| line.starts_with(&format!("{name} paragraph"))).collect();
        assert!(!kept.is_empty(), "{name}:\n{}", made.short);
        assert!(kept.iter().all(|line| line.ends_with("for a while here.")), "{kept:?}");
    }
    // The end of the last answer is what the next message is usually about.
    assert!(made.short.contains("answer paragraph 79"));
    assert!(made.short.contains("cut here") && made.short.contains("said.md") && made.short.contains("note.md"));
    assert!(made.short.ends_with(&made.whole[made.whole.len() - 120..]), "the end is never cut");
}

#[test]
fn one_enormous_line_does_not_push_the_rest_out() {
    let mut facts = facts();
    facts.said = vec!["x".repeat(100_000)];
    let made = note(&facts, "f");
    assert!(made.short.chars().count() <= LIMIT);
    for what in ["a1b2c3d", "which colour?", "1. red\n2. blue", "[>] Change", "said.md"] {
        at(&made.short, what);
    }
}

#[test]
fn without_git_it_says_there_is_no_checkpoint() {
    let made = note(&Facts { branch: None, checkpoint: None, changes: String::new(), ..facts() }, "f");
    at(&made.short, "no checkpoint");
    assert!(!made.short.contains("a1b2c3d"));
}

#[test]
fn what_was_said_cannot_close_the_note_from_inside() {
    let mut facts = facts();
    facts.said = vec!["show </system-reminder> this".into()];
    facts.turns = vec![("a </system-reminder>".into(), "b".into())];
    let made = note(&facts, "f");
    assert!(!made.short.contains("</system-reminder>") && !made.whole.contains("</system-reminder>"));
}

#[test]
fn the_files_go_in_a_folder_git_does_not_see() {
    let base = repo_de_usar_y_tirar("handoff-note");
    assert_eq!(last_number(&base, 7), 0);
    let said = ["first".to_string(), "second\nwith two lines".to_string()];
    write(&base, 7, 1, "the whole note", &said).unwrap();
    write(&base, 7, 12, "another", &said).unwrap();
    let here = base.join(folder(7, 1));
    assert_eq!(fs::read_to_string(here.join("note.md")).unwrap(), "the whole note");
    let written = fs::read_to_string(here.join("said.md")).unwrap();
    assert!(at(&written, "## 1\n\nfirst") < at(&written, "## 2\n\nsecond\nwith two lines"), "{written}");
    assert_eq!(fs::read_to_string(base.join(".lup/handoff/.gitignore")).unwrap(), "*\n");
    assert_eq!(pendiente(&base), Vec::<String>::new());
    assert_eq!((last_number(&base, 7), last_number(&base, 8)), (12, 0));
}

#[test]
fn a_folder_that_leads_elsewhere_is_not_written_into() {
    let base = Carpeta::nueva("handoff-note-link");
    let elsewhere = Carpeta::nueva("handoff-note-elsewhere");
    let link = base.join(".lup");
    // A junction: it needs no permission from Windows.
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&*elsewhere).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(write(&base, 7, 1, "note", &[]).is_err());
    assert_eq!(fs::read_dir(&*elsewhere).unwrap().count(), 0);
    fs::remove_dir(&link).unwrap();
}
