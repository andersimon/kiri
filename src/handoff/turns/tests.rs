//! What a command changed during a turn, with throwaway repositories: listed, and put back only if ticked.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Commands, Row, What, changed, ends, of, put_back, snapshot};
use crate::handoff::back::Stays;
use crate::handoff::checkpoint::tests::{git, made};
use crate::handoff::checkpoint::{KEPT_OF_TURNS, Shelf, Why, take};
use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

const PLENTY: Duration = Duration::from_secs(60);
const CHAT: u64 = 7;

/// A turn of the message "m1" begins in that project, with a folder of kiri's own for the records.
fn begins(project: &Path, name: &str) -> Carpeta {
    let data = Carpeta::nueva(&format!("turns-data-{name}"));
    let checkpoint = snapshot(project, CHAT, PLENTY, None).unwrap().unwrap();
    super::remember(&data, CHAT, "m1", checkpoint);
    data
}

fn look(project: &Path, data: &Path, known: &[PathBuf]) -> Commands {
    changed(project, CHAT, data, "m1", known, PLENTY).unwrap().unwrap()
}

fn rows(found: &Commands) -> Vec<(&str, What)> {
    found.rows.iter().map(|row: &Row| (row.path.as_str(), row.what.clone())).collect()
}

/// A Recycle Bin that only notes what it took.
#[derive(Default)]
struct Bin(RefCell<Vec<String>>);

impl Bin {
    fn put_back(&self, found: &Commands, ticked: &[&str]) -> Result<(), crate::handoff::back::Stop> {
        let ticked: BTreeSet<usize> = ticked
            .iter()
            .map(|path| found.rows.iter().position(|row| row.path == *path).unwrap_or_else(|| panic!("{path} is not listed")))
            .collect();
        let recycle = |path: &Path, _| {
            self.0.borrow_mut().push(path.file_name().unwrap().to_string_lossy().into_owned());
            fs::remove_file(path).map_err(|error| error.to_string())
        };
        put_back(found, &ticked, &recycle, PLENTY).map(drop)
    }
}

fn says(base: &Path, path: &str) -> Option<Vec<u8>> {
    fs::read(base.join(path)).ok()
}

#[test]
fn what_a_command_deleted_renamed_and_reformatted_is_listed_and_ticking_restores_it() {
    let base = repo_de_usar_y_tirar("turns-command");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    // None of the three is in git.
    pon(&base, "notes.md", "only here\n");
    pon(&base, "old name.md", "the recipe\n");
    pon(&base, "code.rs", "fn  main( ){ }\r\n");
    let data = begins(&base, "command");
    fs::remove_file(base.join("notes.md")).unwrap();
    fs::rename(base.join("old name.md"), base.join("new name.md")).unwrap();
    pon(&base, "code.rs", "fn main() {}\n");
    let found = look(&base, &data, &[]);
    assert_eq!(rows(&found), [
        ("code.rs", What::Changed),
        ("new name.md", What::Renamed("old name.md".into())),
        ("notes.md", What::Deleted),
    ]);
    // Looking changes nothing, and nor does a yes with nothing ticked.
    let bin = Bin::default();
    bin.put_back(&found, &[]).unwrap();
    assert_eq!(says(&base, "code.rs").as_deref(), Some(&b"fn main() {}\n"[..]));
    bin.put_back(&found, &["code.rs", "new name.md", "notes.md"]).unwrap();
    assert_eq!(says(&base, "code.rs").as_deref(), Some(&b"fn  main( ){ }\r\n"[..]));
    assert_eq!(says(&base, "old name.md").as_deref(), Some(&b"the recipe\n"[..]));
    assert_eq!(says(&base, "notes.md").as_deref(), Some(&b"only here\n"[..]));
    assert_eq!(says(&base, "new name.md"), None);
    assert_eq!(bin.0.into_inner(), ["new name.md"]);
}

#[test]
fn what_the_person_edited_is_listed_and_stays_unless_ticked() {
    let base = repo_de_usar_y_tirar("turns-person");
    pon(&base, "mine.md", "as it was\n");
    pon(&base, "formatted.md", "as it was\n");
    guarda_todo(&base, "first");
    let data = begins(&base, "person");
    pon(&base, "mine.md", "I wrote this while it worked\n");
    pon(&base, "formatted.md", "by a command\n");
    pon(&base, "new of mine.md", "mine\n");
    let found = look(&base, &data, &[]);
    assert_eq!(rows(&found), [
        ("formatted.md", What::Changed), ("mine.md", What::Changed), ("new of mine.md", What::New),
    ]);
    let bin = Bin::default();
    bin.put_back(&found, &["formatted.md"]).unwrap();
    assert_eq!(says(&base, "formatted.md").as_deref(), Some(&b"as it was\n"[..]));
    assert_eq!(says(&base, "mine.md").as_deref(), Some(&b"I wrote this while it worked\n"[..]));
    assert_eq!(says(&base, "new of mine.md").as_deref(), Some(&b"mine\n"[..]));
    assert!(bin.0.into_inner().is_empty());
}

#[test]
fn the_ais_own_edits_are_not_listed_again() {
    let base = repo_de_usar_y_tirar("turns-known");
    pon(&base, "theirs.md", "one\n");
    pon(&base, "web/command.md", "one\n");
    guarda_todo(&base, "first");
    let data = begins(&base, "known");
    pon(&base, "theirs.md", "two\n");
    pon(&base, "web/command.md", "two\n");
    // As the AI names it: whole, with any capitals.
    let known = [PathBuf::from(base.join("THEIRS.md").to_string_lossy().to_uppercase())];
    assert_eq!(rows(&look(&base, &data, &known)), [("web/command.md", What::Changed)]);
}

#[test]
fn what_changed_since_the_last_turn_ended_is_told_apart() {
    let base = repo_de_usar_y_tirar("turns-after");
    pon(&base, "a.md", "one\n");
    pon(&base, "b.md", "one\n");
    guarda_todo(&base, "first");
    let data = begins(&base, "after");
    pon(&base, "a.md", "in the turn\n");
    ends(&data, CHAT, "m1", snapshot(&base, CHAT, PLENTY, None).unwrap().unwrap());
    pon(&base, "b.md", "after it\n");
    let found = look(&base, &data, &[]);
    let since: Vec<_> = found.rows.iter().map(|row| (row.path.as_str(), row.since_the_turn)).collect();
    assert_eq!(since, [("a.md", false), ("b.md", true)]);
    assert!(of(&data, CHAT, "m1").unwrap().after.is_some());
}

#[test]
fn a_file_behind_a_junction_is_named_and_never_touched() {
    let base = repo_de_usar_y_tirar("turns-junction");
    pon(&base, "web/page.md", "page\n");
    guarda_todo(&base, "first");
    let data = begins(&base, "junction");
    let outside = Carpeta::nueva("turns-outside");
    pon(&outside, "page.md", "not the project's\n");
    fs::remove_dir_all(base.join("web")).unwrap();
    let link = base.join("web");
    let out = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&*outside).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let found = look(&base, &data, &[]);
    assert!(found.rows.is_empty(), "{:?}", rows(&found));
    assert_eq!(found.stays, [("web/page.md".to_string(), Stays::Link)]);
    assert_eq!(says(&outside, "page.md").as_deref(), Some(&b"not the project's\n"[..]));
    fs::remove_dir(link).unwrap();
}

#[test]
fn secrets_are_said_to_be_left_out() {
    let base = repo_de_usar_y_tirar("turns-secrets");
    pon(&base, ".gitignore", "build/\nweb/.env\n");
    pon(&base, "a.md", "one\n");
    pon(&base, "web/page.md", "page\n");
    guarda_todo(&base, "first");
    pon(&base, ".env", "KEY=made up\n");
    pon(&base, "web/.env", "KEY=made up\n");
    pon(&base, "build/out.bin", "built\n");
    let data = begins(&base, "secrets");
    fs::remove_file(base.join(".env")).unwrap();
    pon(&base, "web/.env", "KEY=another\n");
    let found = look(&base, &data, &[]);
    assert!(found.rows.is_empty() && found.stays.is_empty(), "{:?}", rows(&found));
    // One that was deleted is still said: it does not come back.
    assert_eq!(found.left, [(".env".to_string(), Why::Secret), ("web/.env".to_string(), Why::Secret)]);
    assert_eq!(found.ignored, 1);
}

#[test]
fn a_message_with_no_checkpoint_says_so() {
    let base = repo_de_usar_y_tirar("turns-none");
    let data = Carpeta::nueva("turns-data-none");
    assert!(changed(&base, CHAT, &data, "m1", &[], PLENTY).unwrap().is_none());
    // Nor is one made where there is no git.
    let bare = Carpeta::nueva("turns-bare");
    assert!(snapshot(&bare, CHAT, PLENTY, None).unwrap().is_none());
}

#[test]
fn many_turns_never_push_out_the_checkpoints_of_a_refresh_or_of_away() {
    let base = repo_de_usar_y_tirar("turns-ring");
    pon(&base, "a.md", "one\n");
    guarda_todo(&base, "first");
    pon(&base, "a.md", "two\n");
    let refresh = made(&base);
    let away = take(&base, CHAT, Shelf::Away, 0, PLENTY).unwrap().unwrap();
    for _ in 0..KEPT_OF_TURNS + 5 {
        snapshot(&base, CHAT, PLENTY, None).unwrap().unwrap();
    }
    let turns = git(&base, &["for-each-ref", "--format=%(refname)", "refs/kiri/turns"]);
    assert_eq!(turns.lines().count(), KEPT_OF_TURNS);
    assert_eq!(git(&base, &["rev-parse", "refs/kiri/checkpoints/7/1"]), refresh.commit);
    assert_eq!(git(&base, &["rev-parse", "refs/kiri/away/7/1"]), away.commit);
}

#[test]
fn a_turn_with_nothing_new_writes_nothing_new_into_git() {
    let base = repo_de_usar_y_tirar("turns-light");
    for n in 0..150 {
        pon(&base, &format!("f/{n}.md"), &format!("file {n}\n"));
    }
    let packs = || fs::read_dir(base.join(".git/objects/pack")).map_or(0, |all| all.count());
    snapshot(&base, CHAT, PLENTY, None).unwrap().unwrap();
    let first = packs();
    snapshot(&base, CHAT, PLENTY, None).unwrap().unwrap();
    assert!(first > 0 && packs() == first, "{first} then {}", packs());
}

#[test]
fn only_the_records_of_the_turns_still_kept_are_remembered() {
    let base = repo_de_usar_y_tirar("turns-records");
    pon(&base, "a.md", "one\n");
    let data = Carpeta::nueva("turns-data-records");
    let checkpoint = snapshot(&base, CHAT, PLENTY, None).unwrap().unwrap();
    for n in 0..KEPT_OF_TURNS {
        super::remember(&data, CHAT, &format!("m{n}"), checkpoint.clone());
    }
    assert!(of(&data, CHAT, "m0").is_none());
    assert!(of(&data, CHAT, &format!("m{}", KEPT_OF_TURNS - 1)).is_some());
    assert!(of(&data, CHAT + 1, &format!("m{}", KEPT_OF_TURNS - 1)).is_none());
}
