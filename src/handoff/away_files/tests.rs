//! What is kept before `/away`, with throwaway repositories: it comes back, nothing of the person's moves, and nothing
//! is sent to the AI until it is kept.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{FirstCopy, Record, Taken, keep, read, record_path, take, take_with};
use crate::handoff::checkpoint::tests::git;
use crate::handoff::checkpoint::{Shelf, take as checkpoint};
use crate::handoff::{back, prepare};
use crate::repo::en_bruto;
use crate::repo::pruebas::{Carpeta, como_modulo, guarda_todo, pon, repo_de_usar_y_tirar};

const PLENTY: Duration = Duration::from_secs(60);
const THREAD: u64 = 7;

fn says(base: &Path, path: &str) -> Option<String> {
    fs::read(base.join(path)).ok().map(|bytes| String::from_utf8(bytes).unwrap())
}

/// A repository with three files committed, one of them then changed, and a fourth that git does not follow yet.
fn worked_on(name: &str) -> Carpeta {
    let base = repo_de_usar_y_tirar(name);
    pon(&base, "menu.md", "bread\n");
    pon(&base, "hours.md", "8 to 14\n");
    pon(&base, "old.md", "old\n");
    guarda_todo(&base, "first");
    pon(&base, "stashed.md", "aside\n");
    git(&base, &["stash", "push", "--include-untracked", "--quiet"]);
    pon(&base, "staged.md", "staged\n");
    git(&base, &["add", "staged.md"]);
    pon(&base, "menu.md", "rye, not committed\n");
    pon(&base, "notes/new.md", "never committed\n");
    base
}

/// What an AI with nobody in front might do to them.
fn spoil(base: &Path) {
    pon(base, "menu.md", "ruined\n");
    fs::remove_file(base.join("notes/new.md")).unwrap();
    fs::remove_file(base.join("old.md")).unwrap();
    pon(base, "made/since.md", "made since\n");
}

fn as_before(base: &Path) {
    assert_eq!(says(base, "menu.md").as_deref(), Some("rye, not committed\n"));
    assert_eq!(says(base, "notes/new.md").as_deref(), Some("never committed\n"));
    assert_eq!(says(base, "old.md").as_deref(), Some("old\n"));
    assert_eq!(says(base, "hours.md").as_deref(), Some("8 to 14\n"));
    assert_eq!(says(base, "staged.md").as_deref(), Some("staged\n"));
    assert_eq!(says(base, "made/since.md"), None);
}

/// All of git's that neither keeping the files nor putting them back may move.
fn theirs(base: &Path) -> Vec<Vec<u8>> {
    let asked = [
        &["rev-parse", "HEAD"][..],
        &["symbolic-ref", "HEAD"],
        &["ls-files", "--stage"],
        &["stash", "list"],
        &["for-each-ref", "refs/heads", "refs/stash", "refs/tags"],
    ];
    let said = asked.map(|args| en_bruto(base, args, b"").unwrap());
    said.into_iter().chain([fs::read(base.join(".git/index")).unwrap()]).collect()
}

/// Goes back to one of them, with a Recycle Bin that is a folder.
fn go_back(record: &Record, at: usize, bin: &Path) {
    let entry = &record.before[at];
    let plan = back::plan(&entry.folder, THREAD, &entry.checkpoint, PLENTY).unwrap();
    let bin = |path: &Path, _| {
        let name = format!("{}", uuid::Uuid::new_v4());
        fs::rename(path, bin.join(name)).map_err(|error| error.to_string())
    };
    back::apply(&plan, &bin, PLENTY).unwrap();
}

/// What `/away` does before it starts: takes them and writes down what it took.
fn kept(folders: &[PathBuf], data: &Path, again: bool) -> Taken {
    let taken = take(folders, THREAD, PLENTY, None).unwrap();
    keep(data, THREAD, &folders[0], taken.entries.clone(), again).unwrap();
    taken
}

fn refs(base: &Path) -> usize {
    git(base, &["for-each-ref", "--format=%(refname)", "refs/kiri/away/7"]).lines().count()
}

#[test]
fn what_was_not_committed_was_new_or_was_deleted_since_comes_back() {
    let base = worked_on("away-files-back");
    let (data, bin) = (Carpeta::nueva("away-files-back-data"), Carpeta::nueva("away-files-back-bin"));
    let before = theirs(&base);
    let taken = kept(&[base.to_path_buf()], &data, false);
    assert_eq!((taken.entries.len(), taken.passed_over.len()), (1, 0));
    assert_eq!(theirs(&base), before, "keeping them moved something of the person's");
    spoil(&base);
    // kiri closed and opened again: what there is to go back to is read from its own folder.
    let record = read(&data, THREAD).unwrap();
    go_back(&record, 0, &bin);
    as_before(&base);
    assert_eq!(theirs(&base), before, "going back moved something of the person's");
}

#[test]
fn they_are_kept_beyond_more_refreshes_than_a_refresh_keeps() {
    let base = worked_on("away-files-refreshes");
    let data = Carpeta::nueva("away-files-refreshes-data");
    let taken = kept(&[base.to_path_buf()], &data, false);
    for turn in 0..12 {
        pon(&base, "menu.md", &format!("turn {turn}\n"));
        checkpoint(&base, THREAD, Shelf::Refresh, 0, PLENTY).unwrap().unwrap();
    }
    assert_eq!(refs(&base), 1);
    git(&base, &["gc", "--prune=now", "-q"]);
    let held = format!("{}:menu.md", taken.entries[0].checkpoint.commit);
    assert_eq!(git(&base, &["cat-file", "blob", &held]), "rye, not committed");
}

#[test]
fn each_repository_is_kept_and_what_has_none_is_said() {
    let (base, other) = (worked_on("away-files-two"), worked_on("away-files-two-other"));
    let (data, bin) = (Carpeta::nueva("away-files-two-data"), Carpeta::nueva("away-files-two-bin"));
    let plain = Carpeta::nueva("away-files-two-plain");
    pon(&plain, "loose.md", "no git here\n");
    // Not there yet, though what it will be in is a repository.
    let missing = base.join("not-there-yet");
    let folders = [base.to_path_buf(), other.to_path_buf(), plain.to_path_buf(), missing.clone()];
    let taken = kept(&folders, &data, false);
    assert_eq!(taken.passed_over, [plain.to_path_buf(), missing]);
    let folders: Vec<&Path> = taken.entries.iter().map(|entry| entry.folder.as_path()).collect();
    assert_eq!(folders, [&*base, &*other]);
    spoil(&base);
    spoil(&other);
    let record = read(&data, THREAD).unwrap();
    go_back(&record, 1, &bin);
    as_before(&other);
    assert_eq!(says(&base, "menu.md").as_deref(), Some("ruined\n"));
    go_back(&record, 0, &bin);
    as_before(&base);
    assert_eq!(says(&plain, "loose.md").as_deref(), Some("no git here\n"));
}

fn junction(link: &Path, to: &Path) {
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(to).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
}

/// A home whose own repository, of its dotfiles, ignores all that it is not told to follow.
fn home_of_dotfiles(name: &str) -> Carpeta {
    let home = repo_de_usar_y_tirar(name);
    pon(&home, ".gitignore", "*\n");
    git(&home, &["add", "--force", ".gitignore"]);
    git(&home, &["commit", "--quiet", "-m", "dotfiles"]);
    home
}

#[test]
fn a_folder_that_a_repository_higher_up_ignores_is_passed_over() {
    let home = home_of_dotfiles("away-files-dotfiles");
    let project = home.join("work").join("bakery");
    pon(&project, "menu.md", "bread\n");
    let taken = take(std::slice::from_ref(&project), THREAD, PLENTY, None).unwrap();
    assert_eq!((taken.entries, taken.passed_over), (vec![], vec![project]));
    assert_eq!(refs(&home), 0);
}

#[test]
fn so_is_one_inside_something_ignored_or_inside_what_the_copy_leaves_out() {
    let base = worked_on("away-files-left-out");
    pon(&base, ".gitignore", "build/\n");
    pon(&base, "build/out/app.txt", "built\n");
    // A project taken in whose own git is gone: the repository around it holds none of its files.
    pon(&base, "vendor/lib.md", "theirs\n");
    como_modulo(&base, "vendor");
    // And a link to a folder that has no git.
    let elsewhere = Carpeta::nueva("away-files-left-out-elsewhere");
    pon(&elsewhere, "page.md", "outside\n");
    junction(&base.join("web"), &elsewhere);
    let folders = [base.join("build"), base.join("build").join("out"), base.join("vendor"), base.join("web")];
    let taken = take(&folders, THREAD, PLENTY, None).unwrap();
    assert_eq!((taken.entries, taken.passed_over), (vec![], folders.to_vec()));
}

#[test]
fn a_folder_the_copy_holds_something_of_is_not() {
    let home = home_of_dotfiles("away-files-held");
    // Ignored by the rule, though git follows a file of it.
    pon(&home, "notes/kept.md", "kept\n");
    git(&home, &["add", "--force", "notes/kept.md"]);
    let base = worked_on("away-files-held-repo");
    pon(&base, ".gitignore", "*.log\n");
    pon(&base, "logs/today.log", "noise\n");
    fs::create_dir_all(base.join("new")).unwrap();
    let folders = [home.join("notes"), base.join("logs"), base.join("new"), base.join("notes")];
    let taken = take(&folders, THREAD, PLENTY, None).unwrap();
    assert_eq!((taken.entries.len(), taken.passed_over), (4, vec![]));
}

#[test]
fn two_folders_of_one_repository_share_one_checkpoint() {
    let base = worked_on("away-files-one-repo");
    let folders = [base.to_path_buf(), base.join("notes")];
    let taken = take(&folders, THREAD, PLENTY, None).unwrap();
    assert_eq!(taken.entries.len(), 2);
    assert_eq!(taken.entries[0].checkpoint, taken.entries[1].checkpoint);
    assert_eq!(taken.entries[1].folder, folders[1]);
    assert_eq!(refs(&base), 1);
}

#[test]
fn each_worktree_is_kept_on_its_own_and_one_that_cannot_be_is_only_left_out() {
    let (base, other, plain) = (worked_on("away-main"), Carpeta::nueva("away-other"), Carpeta::nueva("away-plain"));
    let two = other.join("two");
    git(&base, &["worktree", "add", "--quiet", "-b", "two", two.to_str().unwrap()]);
    pon(&two, "menu.md", "of two, not committed\n");
    let others = [two.clone(), plain.to_path_buf(), base.to_path_buf()];
    let taken = take_with(&[base.to_path_buf()], &others, THREAD, PLENTY, None).unwrap();
    let folders: Vec<&Path> = taken.entries.iter().map(|one| one.folder.as_path()).collect();
    assert_eq!(folders, [&*base, two.as_path()]);
    assert_ne!(taken.entries[0].checkpoint, taken.entries[1].checkpoint);
    assert_eq!(taken.passed_over, Vec::<PathBuf>::new());
    // Going back in one leaves the other as it is.
    let data = Carpeta::nueva("away-two-data");
    let record = keep(&data, THREAD, &base, taken.entries, false).unwrap();
    pon(&two, "menu.md", "ruined\n");
    pon(&base, "menu.md", "ruined too\n");
    go_back(&record, 1, &Carpeta::nueva("away-two-bin"));
    assert_eq!(says(&two, "menu.md").as_deref(), Some("of two, not committed\n"));
    assert_eq!(says(&base, "menu.md").as_deref(), Some("ruined too\n"));
}

#[test]
fn if_one_that_has_git_cannot_be_kept_none_is() {
    let (base, other) = (worked_on("away-files-all"), worked_on("away-files-all-other"));
    let data = Carpeta::nueva("away-files-all-data");
    kept(&[base.to_path_buf()], &data, false);
    let first = read(&data, THREAD).unwrap();
    // A file where the folder of kiri's names has to be: git cannot write them.
    pon(&other, ".git/refs/kiri/away", "in the way\n");
    let folders = [base.to_path_buf(), other.to_path_buf()];
    assert!(take(&folders, THREAD, PLENTY, None).is_err());
    // And a git that will not be read is not the same as having none.
    let broken = Carpeta::nueva("away-files-all-broken");
    pon(&broken, ".git", "gitdir: nowhere\n");
    assert!(take(&[base.to_path_buf(), broken.to_path_buf()], THREAD, PLENTY, None).is_err());
    assert_eq!(read(&data, THREAD).unwrap(), first);
}

#[test]
fn a_run_that_can_keep_nothing_leaves_the_way_back_there_was() {
    let base = worked_on("away-files-none");
    let data = Carpeta::nueva("away-files-none-data");
    kept(&[base.to_path_buf()], &data, false);
    let first = read(&data, THREAD).unwrap();
    let plain = Carpeta::nueva("away-files-none-plain");
    let taken = kept(&[plain.to_path_buf()], &data, false);
    assert_eq!((taken.entries.len(), taken.passed_over), (0, vec![plain.to_path_buf()]));
    assert_eq!(read(&data, THREAD).unwrap(), first);
    // With nothing kept ever, there is nothing to go back to.
    let never = Carpeta::nueva("away-files-none-never");
    kept(&[plain.to_path_buf()], &never, false);
    assert!(read(&never, THREAD).is_none_or(|record| record.runs(record.made).is_empty()));
}

/// Goes back to what one of the runs offered holds of its first folder.
fn go_back_to(record: &Record, run: usize, bin: &Path) {
    let (made, entries) = record.runs(record.made)[run];
    go_back(&Record { made, before: entries.to_vec(), ..record.clone() }, 0, bin);
}

#[test]
fn a_new_run_keeps_the_way_back_of_those_before_it() {
    let base = worked_on("away-files-runs");
    let (data, bin) = (Carpeta::nueva("away-files-runs-data"), Carpeta::nueva("away-files-runs-bin"));
    kept(&[base.to_path_buf()], &data, false);
    spoil(&base);
    // It went off by itself and is turned on again, over what it had done.
    kept(&[base.to_path_buf()], &data, false);
    pon(&base, "menu.md", "ruined twice\n");
    let record = read(&data, THREAD).unwrap();
    assert_eq!(record.runs(record.made).len(), 2);
    go_back_to(&record, 0, &bin);
    assert_eq!(says(&base, "menu.md").as_deref(), Some("ruined\n"));
    go_back_to(&record, 1, &bin);
    as_before(&base);
}

#[test]
fn three_earlier_runs_are_kept_and_the_oldest_is_one_of_them() {
    let base = worked_on("away-files-many-runs");
    let data = Carpeta::nueva("away-files-many-runs-data");
    let commits: Vec<String> = (0..6)
        .map(|run| {
            pon(&base, "menu.md", &format!("run {run}\n"));
            kept(&[base.to_path_buf()], &data, false).entries[0].checkpoint.commit.clone()
        })
        .collect();
    let record = read(&data, THREAD).unwrap();
    let offered: Vec<&String> = record.runs(record.made).into_iter().map(|run| &run.1[0].checkpoint.commit).collect();
    assert_eq!(offered, [&commits[5], &commits[4], &commits[3], &commits[0]]);
}

#[test]
fn earlier_runs_go_after_a_month_and_those_of_another_project_at_once() {
    let base = worked_on("away-files-old-runs");
    let data = Carpeta::nueva("away-files-old-runs-data");
    kept(&[base.to_path_buf()], &data, false);
    // As if that had been two months ago.
    let mut record = read(&data, THREAD).unwrap();
    record.made -= 61 * 86_400;
    fs::write(record_path(&data, THREAD), serde_json::to_vec(&record).unwrap()).unwrap();
    kept(&[base.to_path_buf()], &data, false);
    let record = read(&data, THREAD).unwrap();
    assert_eq!((record.earlier.len(), record.runs(record.made).len()), (0, 1));
    let other = worked_on("away-files-old-runs-other");
    kept(&[other.to_path_buf()], &data, false);
    let record = read(&data, THREAD).unwrap();
    assert_eq!((record.project.as_path(), record.earlier.len()), (&*other, 0));
}

#[test]
fn a_record_written_before_earlier_runs_were_kept_opens() {
    let base = worked_on("away-files-old-record");
    let data = Carpeta::nueva("away-files-old-record-data");
    let taken = take(&[base.to_path_buf()], THREAD, PLENTY, None).unwrap();
    let entry = serde_json::to_string(&taken.entries[0]).unwrap();
    let project = serde_json::to_string(&*base).unwrap();
    let json = format!(r#"{{"project":{project},"made":1798000000,"before":[{entry}],"since":[]}}"#);
    fs::create_dir_all(data.join("away")).unwrap();
    fs::write(record_path(&data, THREAD), json).unwrap();
    let record = read(&data, THREAD).unwrap();
    assert_eq!((record.before.clone(), record.earlier.len()), (taken.entries, 0));
    assert_eq!(record.runs(1798000000).len(), 1);
}

#[test]
fn taken_again_the_way_back_to_the_start_stays() {
    let (base, later) = (worked_on("away-files-again"), worked_on("away-files-again-later"));
    let (data, bin) = (Carpeta::nueva("away-files-again-data"), Carpeta::nueva("away-files-again-bin"));
    kept(&[base.to_path_buf()], &data, false);
    let start = read(&data, THREAD).unwrap();
    spoil(&base);
    // Cut off, and going on: by now there is one more folder.
    let taken = kept(&[base.to_path_buf(), later.to_path_buf()], &data, true);
    let record = read(&data, THREAD).unwrap();
    assert_eq!(record.since, taken.entries);
    assert_eq!(record.before, [start.before[0].clone(), taken.entries[1].clone()]);
    assert_eq!(record.made, start.made);
    go_back(&record, 0, &bin);
    as_before(&base);
}

#[test]
fn it_is_offered_for_a_month() {
    let base = worked_on("away-files-month");
    let data = Carpeta::nueva("away-files-month-data");
    kept(&[base.to_path_buf()], &data, false);
    let record = read(&data, THREAD).unwrap();
    assert!(record.made > 1_700_000_000);
    assert_eq!(record.runs(record.made + 29 * 86_400), [(record.made, &record.before[..])]);
    assert!(record.runs(record.made + 31 * 86_400).is_empty());
}

#[test]
fn its_record_is_apart_from_those_of_the_refreshes() {
    let data = Path::new(r"C:\data");
    let ours = record_path(data, 3);
    assert!(!ours.starts_with(data.join("handoff")), "{}", ours.display());
    for n in 1..30 {
        assert_ne!(ours, prepare::record(data, 3, n));
    }
    assert_ne!(ours, record_path(data, 4));
    // Where the goal is kept.
    assert_ne!(ours, data.join("away").join("3.md"));
}

#[test]
fn nothing_goes_before_the_files_are_kept_and_if_they_cannot_be_nothing_goes() {
    let mut copy = FirstCopy::default();
    assert!(copy.begins() && !copy.begins() && copy.is_taking());
    // The goal, and then something else written while it is being taken.
    assert_eq!(copy.lets_through("the goal", false), None);
    assert_eq!(copy.lets_through("and this", false), None);
    assert_eq!(copy.held().copied().collect::<Vec<_>>(), ["the goal", "and this"]);
    // It failed: all of it comes back, and a late "done" sends nothing.
    assert_eq!(copy.unmade(), ["the goal", "and this"]);
    assert!(!copy.is_taking() && copy.made().is_empty() && copy.unmade().is_empty());
    // It is to be tried again the next time.
    assert!(copy.begins());
}

#[test]
fn once_they_are_kept_what_waited_goes_once_and_in_order() {
    let mut copy = FirstCopy::default();
    assert!(copy.begins());
    assert_eq!(copy.lets_through("the goal", false), None);
    // One that was in line before it goes ahead.
    assert_eq!(copy.lets_through("older", true), None);
    assert_eq!(copy.made(), ["older", "the goal"]);
    assert!(copy.made().is_empty() && !copy.is_taking() && !copy.begins());
    assert_eq!(copy.lets_through("later", false), Some("later"));
}

#[test]
fn a_run_says_when_it_was_with_the_day_if_it_is_not_today() {
    use super::when;
    // Noon of December 30, 2026, taken as this computer's time.
    let now = 1_798_632_000;
    assert_eq!(when(now - 3_600 + 5 * 60, now), "before /away, 11:05");
    assert_eq!(when(now - 86_400, now), "before /away, yesterday 12:00");
    assert_eq!(when(now - 3 * 86_400, now), "before /away, on December 27, 12:00");
}

#[test]
fn once_it_is_not_wanted_nothing_is_taken() {
    let base = worked_on("away-files-stopped");
    let stop = std::sync::atomic::AtomicBool::new(true);
    assert!(take(&[base.to_path_buf()], THREAD, PLENTY, Some(&stop)).is_err());
    assert_eq!(refs(&base), 0);
}

/// A repository of its own in that folder of `base`, with a file it has not committed.
fn nested(base: &Path, folder: &str) -> PathBuf {
    let at = base.join(folder);
    fs::create_dir_all(&at).unwrap();
    git(&at, &["init", "--quiet", "-b", "main"]);
    pon(&at, "theirs.md", "theirs\n");
    at
}

#[test]
fn the_repositories_inside_are_kept_too_and_come_back() {
    let base = worked_on("away-files-nested");
    let (data, bin) = (Carpeta::nueva("away-files-nested-data"), Carpeta::nueva("away-files-nested-bin"));
    let lib = nested(&base, "vendor/lib");
    let deeper = nested(&lib, "deeper");
    let taken = kept(&[base.to_path_buf()], &data, false);
    let folders: Vec<(&Path, bool)> = taken.entries.iter().map(|one| (one.folder.as_path(), one.inside)).collect();
    assert_eq!(folders, [(&*base, false), (lib.as_path(), true), (deeper.as_path(), true)]);
    assert!(taken.not_held.is_empty(), "{:?}", taken.not_held);
    pon(&lib, "theirs.md", "ruined\n");
    fs::remove_file(deeper.join("theirs.md")).unwrap();
    let record = read(&data, THREAD).unwrap();
    go_back(&record, 1, &bin);
    go_back(&record, 2, &bin);
    assert_eq!(says(&lib, "theirs.md").as_deref(), Some("theirs\n"));
    assert_eq!(says(&deeper, "theirs.md").as_deref(), Some("theirs\n"));
}

#[test]
fn what_the_copy_does_not_hold_is_named() {
    let base = worked_on("away-files-named");
    pon(&base, ".env", "KEY=made up\n");
    fs::File::create(base.join("video.bin")).unwrap().set_len(crate::handoff::checkpoint::TOO_BIG + 1).unwrap();
    for n in 0..12 {
        nested(&base, &format!("libs/{n:02}"));
    }
    // One taken in whose own git is gone, one never fetched, with nothing in it, and a link to one outside.
    pon(&base, "gone/lib.md", "theirs\n");
    como_modulo(&base, "gone");
    fs::create_dir_all(base.join("never")).unwrap();
    como_modulo(&base, "never");
    let elsewhere = worked_on("away-files-named-elsewhere");
    junction(&base.join("libs").join("linked"), &elsewhere);
    let taken = take(&[base.to_path_buf()], THREAD, PLENTY, None).unwrap();
    // The project and ten of those inside it.
    assert_eq!(taken.entries.len(), 11);
    assert!(!taken.entries.iter().any(|one| one.folder.ends_with("linked")));
    let repositories = ["gone/", "libs/10/", "libs/11/", "libs/linked/"];
    assert_eq!(taken.not_held, [&repositories[..], &[".env", "video.bin"]].concat());
    assert_eq!(refs(&elsewhere), 0);
}

#[test]
fn no_more_than_three_of_them_are_said_by_name() {
    let names: Vec<String> = ["a/", "b.env", "c.bin", "d.key", "e/"].map(String::from).into();
    assert_eq!(super::by_name(&names), "a/, b.env, c.bin and 2 more");
    assert_eq!(super::by_name(&names[..2]), "a/ and b.env");
}

#[test]
fn a_repository_reached_through_a_link_is_not_taken_for_one_inside() {
    let base = worked_on("away-files-through");
    let elsewhere = Carpeta::nueva("away-files-through-elsewhere");
    let theirs = nested(&elsewhere, "their");
    junction(&base.join("way"), &elsewhere);
    let taken = take(&[base.to_path_buf()], THREAD, PLENTY, None).unwrap();
    // Going back to it would write outside the project.
    assert_eq!((taken.entries.len(), taken.not_held), (1, vec!["way/their/".to_string()]));
    assert_eq!(git(&theirs, &["for-each-ref", "refs/kiri"]), "");
}
