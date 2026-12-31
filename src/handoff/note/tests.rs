//! The note: what it says, in what order, how it is cut, and the files beside it.

use std::fs;

use super::{Facts, LIMIT, folder, kept, last_number, note, write};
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
        ".kiri/handoff/7/2/", "said.md", "before going against",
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
    assert_eq!(fs::read_to_string(base.join(".kiri/handoff/.gitignore")).unwrap(), "*\n");
    assert_eq!(pendiente(&base), Vec::<String>::new());
    assert_eq!((last_number(&base, 7), last_number(&base, 8)), (12, 0));
}

#[test]
fn a_folder_that_leads_elsewhere_is_not_written_into() {
    let base = Carpeta::nueva("handoff-note-link");
    let elsewhere = Carpeta::nueva("handoff-note-elsewhere");
    let link = base.join(".kiri");
    // A junction: it needs no permission from Windows.
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&*elsewhere).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(write(&base, 7, 1, "note", &[]).is_err());
    assert_eq!(fs::read_dir(&*elsewhere).unwrap().count(), 0);
    fs::remove_dir(&link).unwrap();
}

#[test]
fn going_back_names_what_stayed_and_counts_the_rest() {
    let folder = std::path::Path::new("C:\\bakery");
    let kept = ["a.md".to_string(), "b.md".to_string()];
    let told = super::back_note(folder, Some(&kept), 5);
    assert!(told.contains("a.md, b.md and 5 more."), "{told}");
    assert!(super::back_note(folder, Some(&kept), 0).contains("a.md, b.md."));
}

#[test]
fn the_folder_of_the_notes_ignores_itself_again_and_is_never_reached_through_a_link() {
    let project = crate::repo::pruebas::Carpeta::nueva("handoff-ignore");
    let ignore = project.join(".kiri").join("handoff").join(".gitignore");
    let write = || super::write(&project, 1, 1, "note", &[]);
    write().unwrap();
    for spoilt in ["", "!said.md\n", "nothing\n"] {
        std::fs::write(&ignore, spoilt).unwrap();
        write().unwrap();
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), "*\n", "after {spoilt:?}");
    }
    let outside = crate::repo::pruebas::Carpeta::nueva("handoff-ignore-out");
    let theirs = outside.join("theirs");
    // A second name of a file of theirs: what is written takes its place, and theirs stays as it was.
    for name in [ignore.clone(), project.join(".kiri/handoff/1/1/said.md")] {
        std::fs::write(&theirs, "their own\n").unwrap();
        std::fs::remove_file(&name).unwrap();
        std::fs::hard_link(&theirs, &name).unwrap();
        write().unwrap();
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "their own\n", "{}", name.display());
    }
    // A way out to another folder, where a file should be: nothing is written at all.
    std::fs::remove_file(&ignore).unwrap();
    let way_out = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&ignore).arg(&*outside).output();
    assert!(way_out.unwrap().status.success());
    let refused = write().is_err();
    std::fs::remove_dir(&ignore).unwrap();
    assert!(refused);
    write().unwrap();
    for name in [ignore.clone(), project.join(".kiri/handoff/1/1/said.md")] {
        std::fs::write(&theirs, "their own\n").unwrap();
        std::fs::remove_file(&name).unwrap();
        // Making one needs Windows' developer mode: without it there is nothing to try here.
        if std::os::windows::fs::symlink_file(&theirs, &name).is_err() {
            eprintln!("no file links on this computer: not tried");
            return;
        }
        assert!(write().is_err(), "{}", name.display());
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "their own\n");
        std::fs::remove_file(&name).unwrap();
        write().unwrap();
    }
}

#[test]
fn a_note_of_when_it_was_called_lup_still_opens_and_kiris_goes_first() {
    let project = std::env::temp_dir().join(format!("kiri-note-kept-{}", uuid::Uuid::new_v4()));
    assert_eq!(kept(&project, 7, 2), None);
    for own in [".lup", ".kiri"] {
        let there = project.join(own).join("handoff/7/2");
        fs::create_dir_all(&there).unwrap();
        fs::write(there.join("note.md"), own).unwrap();
        assert_eq!(fs::read_to_string(kept(&project, 7, 2).unwrap()).unwrap(), own);
    }
    fs::remove_dir_all(project).ok();
}
