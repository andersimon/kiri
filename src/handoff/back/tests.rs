//! Going back to a checkpoint, with throwaway repositories and a Recycle Bin of their own: what goes back, and above
//! all what is left alone.

use std::cell::RefCell;
use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::Path;
use std::time::Duration;

use super::{Change, Plan, Stays, Stop, apply, bad_name, folded, plan};
use crate::handoff::checkpoint::tests::{git, made};
use crate::handoff::checkpoint::{Checkpoint, Shelf, TOO_BIG, Why, take};
use crate::repo::en_bruto;
use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

const PLENTY: Duration = Duration::from_secs(60);

/// A Recycle Bin that is a folder, and can be told to refuse a name.
struct Bin {
    folder: Carpeta,
    took: RefCell<Vec<String>>,
    refuses: &'static str,
}

impl Bin {
    fn new(name: &str) -> Self {
        Self { folder: Carpeta::nueva(&format!("bin-{name}")), took: RefCell::default(), refuses: "" }
    }

    fn take(&self, path: &Path) -> Result<(), String> {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == self.refuses {
            return Err("the Recycle Bin is off".into());
        }
        let mut took = self.took.borrow_mut();
        fs::rename(path, self.folder.join(format!("{}-{name}", took.len()))).map_err(|error| error.to_string())?;
        took.push(name);
        Ok(())
    }

    fn took(&self) -> Vec<String> {
        let mut took = self.took.borrow().clone();
        took.sort();
        took
    }
}

fn look(project: &Path, target: &Checkpoint) -> Plan {
    plan(project, 7, target, PLENTY).unwrap()
}

fn go(plan: &Plan, bin: &Bin) -> Result<(), Stop> {
    apply(plan, &|path, _| bin.take(path), PLENTY)
}

fn steps(plan: &Plan) -> Vec<(&str, Change)> {
    plan.steps.iter().map(|step| (step.path.as_str(), step.change)).collect()
}

fn stays(plan: &Plan) -> Vec<(&str, Stays)> {
    plan.stays.iter().map(|(path, why)| (path.as_str(), *why)).collect()
}

fn says(base: &Path, path: &str) -> Option<String> {
    fs::read(base.join(path)).ok().map(|bytes| String::from_utf8(bytes).unwrap())
}

/// Every file under a folder with what it says, without git's own.
fn all(base: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, folder: &Path, found: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let (path, kind) = (entry.path(), entry.file_type().unwrap());
            if entry.file_name() == ".git" || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(base, &path, found);
            } else {
                let name = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                found.push((name, fs::read(&path).unwrap()));
            }
        }
    }
    let mut found = vec![];
    walk(base, base, &mut found);
    found.sort();
    found
}

/// All of git's that going back must not move.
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

fn junction(link: &Path, to: &Path) {
    let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(to).output().unwrap();
    assert!(made.status.success(), "{made:?}");
}

/// What kiri keeps in the project is nobody's to put back, and nor is what it kept there when it was called Lup: the
/// list of shots of a studio that started there is in it, with what was paid for and what is on its way.
#[test]
fn what_kiri_and_lup_kept_in_the_project_is_left_as_it_is() {
    let base = repo_de_usar_y_tirar("back-own");
    let project = base.join("web");
    pon(&base, "web/menu.md", "bread\n");
    guarda_todo(&base, "first");
    let lists = ["web/.kiri/studio/manifest.json", "web/.lup/studio/manifest.json"];
    for list in lists {
        pon(&base, list, "one shot\n");
    }
    let target = made(&project);
    pon(&base, "web/menu.md", "rye\n");
    for list in lists {
        pon(&base, list, "two shots, one on its way\n");
    }
    for new in ["web/.kiri/handoff/7/1/said.md", "web/.LUP/handoff/7/1/said.md", "web/.lup/studio/cast/mira.png"] {
        pon(&base, new, "made since\n");
    }
    let found = look(&project, &target);
    assert_eq!(steps(&found), [("web/menu.md", Change::Rewritten)]);
    assert_eq!((found.stays.len(), found.outside), (0, 0));
    let bin = Bin::new("back-own");
    go(&found, &bin).unwrap();
    assert!(bin.took().is_empty(), "{:?}", bin.took());
    assert_eq!(says(&base, "web/menu.md").as_deref(), Some("bread\n"));
    for list in lists {
        assert_eq!(says(&base, list).as_deref(), Some("two shots, one on its way\n"), "{list}");
    }
}

#[test]
fn what_changed_goes_back_and_what_is_new_goes_to_the_bin() {
    let base = repo_de_usar_y_tirar("back-plain");
    pon(&base, "menu.md", "bread\n");
    pon(&base, "gone.md", "still here\n");
    pon(&base, "same.md", "same\n");
    guarda_todo(&base, "first");
    pon(&base, "staged.md", "staged\n");
    git(&base, &["add", "staged.md"]);
    pon(&base, "notes.md", "not in git yet\n");
    let target = made(&base);
    pon(&base, "menu.md", "rye\n");
    fs::remove_file(base.join("gone.md")).unwrap();
    pon(&base, "notes.md", "changed\n");
    pon(&base, "staged.md", "staged and more\n");
    pon(&base, "new/deep/made.md", "made since\n");
    for hook in ["reference-transaction", "post-index-change", "post-checkout"] {
        pon(&base, &format!(".git/hooks/{hook}"), "#!/bin/sh\necho ran >> ran-a-hook.txt\n");
    }
    let before = theirs(&base);
    let found = look(&base, &target);
    assert_eq!(steps(&found), [
        ("new/deep/made.md", Change::Recycled), ("gone.md", Change::Returns), ("menu.md", Change::Rewritten),
        ("notes.md", Change::Rewritten), ("staged.md", Change::Rewritten),
    ]);
    assert_eq!((found.stays.len(), found.outside), (0, 0));
    // Looking keeps how it is now, apart from the copies made when going back.
    assert_eq!(git(&base, &["show", &format!("{}:menu.md", found.saved)]), "rye");
    assert_eq!(git(&base, &["rev-parse", "refs/kiri/look-back/7/1"]), found.saved);
    assert_eq!(git(&base, &["for-each-ref", "refs/kiri/before-back"]), "");
    let bin = Bin::new("plain");
    go(&found, &bin).unwrap();
    assert_eq!(all(&base), [
        ("gone.md".to_string(), b"still here\n".to_vec()), ("menu.md".into(), b"bread\n".to_vec()),
        ("notes.md".into(), b"not in git yet\n".to_vec()), ("same.md".into(), b"same\n".to_vec()),
        ("staged.md".into(), b"staged\n".to_vec()),
    ]);
    assert_eq!(bin.took(), ["made.md"]);
    assert!(!base.join("new").exists(), "the folders made for it are gone");
    assert_eq!(theirs(&base), before);
    assert!(!base.join("ran-a-hook.txt").exists());
}

#[test]
fn what_was_there_and_is_in_no_checkpoint_is_never_made_since() {
    let base = repo_de_usar_y_tirar("back-left-out");
    pon(&base, ".gitignore", "*.log\nbuild/\n");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, ".env", "KEY=made up\n");
    pon(&base, "certs/server.pem", "made up\n");
    pon(&base, "old.log", "ignored\n");
    pon(&base, "build/out.bin", "built\n");
    fs::File::create(base.join("video.bin")).unwrap().set_len(TOO_BIG + 1).unwrap();
    let target = made(&base);
    // Nothing is ignored any more, the big one is small now, and there is a new secret.
    pon(&base, ".gitignore", "");
    pon(&base, "video.bin", "small now\n");
    pon(&base, ".env", "KEY=another\n");
    pon(&base, "new.key", "made up\n");
    pon(&base, "new.md", "made since\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("new.md", Change::Recycled), (".gitignore", Change::Rewritten)]);
    let kept: Vec<(&str, Stays)> = stays(&found);
    // The new secret is in no copy, so it stays, and that is said.
    assert_eq!(kept, [
        (".env", Stays::NotInIt(Why::Secret)), ("certs/server.pem", Stays::NotInIt(Why::Secret)),
        ("new.key", Stays::NotInIt(Why::Secret)), ("video.bin", Stays::NotInIt(Why::TooBig)),
    ]);
    let bin = Bin::new("left-out");
    go(&found, &bin).unwrap();
    assert_eq!(bin.took(), ["new.md"]);
    for (path, text) in [
        (".env", "KEY=another\n"), ("certs/server.pem", "made up\n"), ("old.log", "ignored\n"),
        ("build/out.bin", "built\n"), ("video.bin", "small now\n"), ("new.key", "made up\n"),
    ] {
        assert_eq!(says(&base, path).as_deref(), Some(text), "{path}");
    }
}

#[test]
fn what_no_copy_holds_is_not_written_over() {
    let base = repo_de_usar_y_tirar("back-no-copy");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, "plan.md", "the plan\n");
    let target = made(&base);
    // Ignored from now on and written again: the copy made now does not hold it.
    pon(&base, ".gitignore", "plan.md\n");
    pon(&base, "plan.md", "only here\n");
    let found = look(&base, &target);
    assert_eq!(stays(&found), [("plan.md", Stays::NotSaved)]);
    let bin = Bin::new("no-copy");
    go(&found, &bin).unwrap();
    assert_eq!(says(&base, "plan.md").as_deref(), Some("only here\n"));
    assert_eq!(bin.took(), [".gitignore"]);
}

#[test]
fn what_changes_between_the_list_and_the_yes_stops_it_all() {
    let base = repo_de_usar_y_tirar("back-meanwhile");
    pon(&base, "a.md", "one\n");
    pon(&base, "b.md", "one\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "a.md", "two\n");
    pon(&base, "made.md", "new\n");
    for (path, text) in [("a.md", "three\n"), ("b.md", "two\n"), ("made.md", "newer\n")] {
        let found = look(&base, &target);
        let was = says(&base, path);
        pon(&base, path, text);
        let before = all(&base);
        let bin = Bin::new("meanwhile");
        assert_eq!(go(&found, &bin), Err(Stop::Changed), "{path}");
        assert_eq!((all(&base), bin.took().len()), (before, 0), "{path}");
        pon(&base, path, was.as_deref().unwrap());
    }
}

#[test]
fn nothing_is_reached_through_a_junction() {
    let base = repo_de_usar_y_tirar("back-junction");
    pon(&base, "web/page.md", "page\n");
    pon(&base, "web/other.md", "other\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    // The folder is now a way out to another one, with files of the same names that are not the project's.
    let outside = Carpeta::nueva("back-outside");
    pon(&outside, "page.md", "theirs\n");
    pon(&outside, "secret-of-theirs.md", "theirs\n");
    fs::remove_dir_all(base.join("web")).unwrap();
    junction(&base.join("web"), &outside);
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    assert_eq!(stays(&found), [("web/other.md", Stays::Link), ("web/page.md", Stays::Link)]);
    let bin = Bin::new("junction");
    go(&found, &bin).unwrap();
    assert_eq!(bin.took().len(), 0);
    assert_eq!(says(&outside, "page.md").as_deref(), Some("theirs\n"));
    assert_eq!(says(&outside, "secret-of-theirs.md").as_deref(), Some("theirs\n"));
    assert!(!outside.join("other.md").exists());
    fs::remove_dir(base.join("web")).unwrap();
}

#[test]
fn a_folder_where_a_file_was_and_a_file_where_a_folder_was() {
    let base = repo_de_usar_y_tirar("back-swapped");
    pon(&base, "one", "a file\n");
    pon(&base, "two/inside.md", "inside\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    fs::remove_file(base.join("one")).unwrap();
    pon(&base, "one/now.md", "a folder now\n");
    fs::remove_dir_all(base.join("two")).unwrap();
    pon(&base, "two", "a file now\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [
        ("one/now.md", Change::Recycled), ("two", Change::Recycled), ("one", Change::Returns),
        ("two/inside.md", Change::Returns),
    ]);
    let bin = Bin::new("swapped");
    go(&found, &bin).unwrap();
    assert_eq!(all(&base), [("one".to_string(), b"a file\n".to_vec()), ("two/inside.md".into(), b"inside\n".to_vec())]);
    assert_eq!(bin.took(), ["now.md", "two"]);
}

#[test]
fn a_folder_with_something_that_must_stay_is_left_as_it_is() {
    let base = repo_de_usar_y_tirar("back-in-the-way");
    pon(&base, ".gitignore", "*.log\n");
    pon(&base, "one", "a file\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    fs::remove_file(base.join("one")).unwrap();
    pon(&base, "one/now.md", "new\n");
    pon(&base, "one/keep.log", "ignored: in no copy\n");
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    assert_eq!(stays(&found), [("one", Stays::InTheWay), ("one/now.md", Stays::InTheWay)]);
    let bin = Bin::new("in-the-way");
    go(&found, &bin).unwrap();
    assert_eq!(says(&base, "one/keep.log").as_deref(), Some("ignored: in no copy\n"));
    assert_eq!(says(&base, "one/now.md").as_deref(), Some("new\n"));
}

#[test]
fn names_that_differ_only_in_capitals_lose_nothing() {
    let base = repo_de_usar_y_tirar("back-capitals");
    pon(&base, "start.md", "start\n");
    guarda_todo(&base, "first");
    pon(&base, "Menu.md", "bread\n");
    pon(&base, "Same.md", "same\n");
    let target = made(&base);
    fs::rename(base.join("Menu.md"), base.join("menu.md")).unwrap();
    pon(&base, "menu.md", "rye\n");
    fs::rename(base.join("Same.md"), base.join("same.md")).unwrap();
    let found = look(&base, &target);
    assert!(found.stays.is_empty(), "{:?}", stays(&found));
    let bin = Bin::new("capitals");
    go(&found, &bin).unwrap();
    let names: Vec<(String, Vec<u8>)> = all(&base);
    assert_eq!(names, [
        ("Menu.md".to_string(), b"bread\n".to_vec()), ("Same.md".into(), b"same\n".to_vec()),
        ("start.md".into(), b"start\n".to_vec()),
    ]);
    assert_eq!(bin.took(), ["menu.md", "same.md"]);
}

#[test]
fn another_git_inside_is_not_touched() {
    let base = repo_de_usar_y_tirar("back-nested");
    pon(&base, "lib/a.md", "ours\n");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let other = base.join("theirs");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q"]);
    pon(&base, "theirs/file.md", "theirs\n");
    let target = made(&base);
    // The folder that was the project's gets a git of its own, and theirs stops having one.
    pon(&base, "lib/a.md", "changed\n");
    git(&base.join("lib"), &["init", "-q"]);
    pon(&base, "lib/new.md", "new in there\n");
    fs::remove_dir_all(other.join(".git")).unwrap();
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    let theirs_stays = ("theirs/", Stays::NotInIt(Why::OwnGit));
    assert_eq!(stays(&found), [("lib/a.md", Stays::OtherGit), ("lib/new.md", Stays::OtherGit), theirs_stays]);
    let bin = Bin::new("nested");
    go(&found, &bin).unwrap();
    assert_eq!(says(&base, "lib/a.md").as_deref(), Some("changed\n"));
    assert_eq!(says(&base, "theirs/file.md").as_deref(), Some("theirs\n"));
    assert_eq!(bin.took().len(), 0);
}

#[test]
fn commits_and_branch_switches_since_are_said() {
    let base = repo_de_usar_y_tirar("back-moved");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, "menu.md", "rye\n");
    let target = made(&base);
    pon(&base, "menu.md", "wheat\n");
    assert!(!look(&base, &target).head_moved);
    guarda_todo(&base, "since");
    let found = look(&base, &target);
    assert!(found.head_moved);
    let before = theirs(&base);
    go(&found, &Bin::new("moved")).unwrap();
    // The files are as they were, and the commit made since stays where it is.
    assert_eq!((says(&base, "menu.md").as_deref(), theirs(&base)), (Some("rye\n"), before));
}

#[test]
fn a_repository_without_commits_goes_back_too() {
    let base = repo_de_usar_y_tirar("back-unborn");
    pon(&base, "one.md", "one\n");
    let target = made(&base);
    pon(&base, "one.md", "two\n");
    pon(&base, "made.md", "new\n");
    let found = look(&base, &target);
    go(&found, &Bin::new("unborn")).unwrap();
    assert_eq!(all(&base), [("one.md".to_string(), b"one\n".to_vec())]);
    assert!(en_bruto(&base, &["rev-parse", "--verify", "HEAD"], b"").is_err());
}

#[test]
fn in_a_worktree_only_the_worktree_goes_back() {
    let base = repo_de_usar_y_tirar("back-main-tree");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let apart = Carpeta::nueva("back-worktree");
    let folder = apart.join("copy");
    git(&base, &["worktree", "add", "-q", "-b", "copy", folder.to_str().unwrap()]);
    let target = made(&folder);
    pon(&folder, "menu.md", "in the copy\n");
    pon(&base, "menu.md", "in the main one\n");
    let found = look(&folder, &target);
    go(&found, &Bin::new("worktree")).unwrap();
    assert_eq!(says(&folder, "menu.md").as_deref(), Some("bread\n"));
    assert_eq!(says(&base, "menu.md").as_deref(), Some("in the main one\n"));
    // Its checkpoint is not for another folder.
    assert_eq!(plan(&base, 7, &target, PLENTY).err(), Some(Stop::Moved));
}

#[test]
fn a_project_that_is_a_folder_of_the_repository_touches_only_its_own() {
    let base = repo_de_usar_y_tirar("back-subfolder");
    pon(&base, "web/page.md", "page\n");
    pon(&base, "api/server.md", "server\n");
    guarda_todo(&base, "first");
    let target = made(&base.join("web"));
    pon(&base, "web/page.md", "new page\n");
    pon(&base, "web/made.md", "made\n");
    pon(&base, "api/server.md", "someone else's work\n");
    pon(&base, "api/made.md", "theirs too\n");
    let found = look(&base.join("web"), &target);
    assert_eq!(steps(&found), [("web/made.md", Change::Recycled), ("web/page.md", Change::Rewritten)]);
    assert_eq!(found.outside, 2);
    go(&found, &Bin::new("subfolder")).unwrap();
    assert_eq!(says(&base, "web/page.md").as_deref(), Some("page\n"));
    assert_eq!(says(&base, "api/server.md").as_deref(), Some("someone else's work\n"));
    assert_eq!(says(&base, "api/made.md").as_deref(), Some("theirs too\n"));
}

#[test]
fn if_the_bin_refuses_one_all_is_as_it_was() {
    let base = repo_de_usar_y_tirar("back-refused");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "menu.md", "rye\n");
    pon(&base, "a.md", "new a\n");
    pon(&base, "deep/b.md", "new b\n");
    let found = look(&base, &target);
    let before = all(&base);
    let bin = Bin { refuses: "b.md", ..Bin::new("refused") };
    assert_eq!(go(&found, &bin), Err(Stop::Undone { why: "the Recycle Bin is off".into() }));
    assert_eq!(all(&base), before);
}

#[test]
fn if_one_cannot_be_written_all_is_as_it_was() {
    let base = repo_de_usar_y_tirar("back-held");
    for file in ["a.md", "b.md", "c.md"] {
        pon(&base, file, "old\n");
    }
    guarda_todo(&base, "first");
    let target = made(&base);
    for file in ["a.md", "b.md", "c.md", "made.md"] {
        pon(&base, file, "new\n");
    }
    fs::remove_file(base.join("a.md")).unwrap();
    let found = look(&base, &target);
    let before = all(&base);
    // Another program has it open: it can be read, and not taken away from under it.
    let held = fs::File::options().read(true).share_mode(1).open(base.join("c.md")).unwrap();
    let bin = Bin::new("held");
    let stopped = go(&found, &bin);
    drop(held);
    assert!(matches!(stopped, Err(Stop::Undone { .. })), "{stopped:?}");
    assert_eq!(all(&base), before);
}

#[test]
fn a_checkpoint_that_is_no_longer_there_is_said() {
    let base = repo_de_usar_y_tirar("back-gone");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let target = Checkpoint { commit: "0123456789012345678901234567890123456789".into(), ..made(&base) };
    assert_eq!(plan(&base, 7, &target, PLENTY).err(), Some(Stop::Gone));
}

#[test]
fn a_name_windows_cannot_keep_is_never_written() {
    for path in [
        ".git/config", "web/.GIT/hooks/post-checkout", "git~1/config", "a:b", "nul", "web/CON.txt", "com1.md", "dot.",
        "space ", "../up.md", "a//b", r"back\slash", "what?.md",
    ] {
        assert!(bad_name(path), "{path}");
    }
    for path in [".gitignore", "web/.github/ci.yml", "console.md", "a b/c.d.md", "año.md", "com10.md"] {
        assert!(!bad_name(path), "{path}");
    }
}

/// What is kept under one of kiri's shelves of thread 7: the commits, by their number.
fn shelf(base: &Path, name: &str) -> Vec<(u32, String)> {
    let under = format!("refs/kiri/{name}/7/");
    let said = git(base, &["for-each-ref", "--format=%(refname) %(objectname)", &under]);
    let mut kept: Vec<(u32, String)> = said
        .lines()
        .filter_map(|line| line.strip_prefix(&under)?.split_once(' '))
        .map(|(number, commit)| (number.parse().unwrap(), commit.to_string()))
        .collect();
    kept.sort();
    kept
}

fn kept_says(base: &Path, commit: &str, path: &str) -> Option<String> {
    en_bruto(base, &["cat-file", "blob", &format!("{commit}:{path}")], b"").ok().map(|b| String::from_utf8(b).unwrap())
}

#[test]
fn looking_never_uses_up_the_copies_made_when_going_back() {
    let base = repo_de_usar_y_tirar("back-shelves");
    pon(&base, "a.md", "one\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "a.md", "the only copy of this\n");
    go(&look(&base, &target), &Bin::new("shelves")).unwrap();
    let [(_, saved)] = &shelf(&base, "before-back")[..] else { panic!("{:?}", shelf(&base, "before-back")) };
    for turn in 0..12 {
        pon(&base, "a.md", &format!("look {turn}\n"));
        look(&base, &target);
    }
    assert_eq!(shelf(&base, "before-back"), [(1, saved.clone())]);
    assert_eq!(shelf(&base, "look-back").len(), 2);
    git(&base, &["gc", "--prune=now", "-q"]);
    assert_eq!(kept_says(&base, saved, "a.md").as_deref(), Some("the only copy of this\n"));
}

#[test]
fn no_copy_of_the_last_thirty_days_is_ever_thrown_away() {
    let base = repo_de_usar_y_tirar("back-thirty-days");
    pon(&base, "a.md", "one\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    let bin = Bin::new("thirty-days");
    // Twelve from long ago, under the numbers 1 to 12.
    let tree = git(&base, &["rev-parse", "HEAD^{tree}"]);
    for number in 1..=12 {
        let old = std::process::Command::new("git")
            .current_dir(&*base)
            .args(["commit-tree", &tree, "-m", &format!("old {number}")])
            .env("GIT_COMMITTER_DATE", "2001-02-03T04:05:06Z")
            .output()
            .unwrap();
        let commit = String::from_utf8(old.stdout).unwrap().trim().to_string();
        git(&base, &["update-ref", &format!("refs/kiri/before-back/7/{number}"), &commit]);
    }
    // And twelve just now, also with nothing changed against HEAD.
    for _ in 0..12 {
        go(&look(&base, &target), &bin).unwrap();
    }
    let numbers: Vec<u32> = shelf(&base, "before-back").iter().map(|kept| kept.0).collect();
    assert_eq!(numbers, (13..=24).collect::<Vec<_>>());
}

#[test]
fn the_commit_named_when_it_stays_halfway_is_one_that_is_kept() {
    let base = repo_de_usar_y_tirar("back-halfway");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "a.md", "new a\n");
    pon(&base, "b.md", "new b\n");
    let found = look(&base, &target);
    let bin = Bin::new("halfway");
    // The second is refused, and meanwhile something takes the place of the first, so that it cannot be put back.
    let recycle = |path: &Path, _: u64| {
        if path.ends_with("b.md") {
            pon(&base, "a.md/theirs.md", "theirs\n");
            return Err("refused".to_string());
        }
        bin.take(path)
    };
    let Err(Stop::Half { saved, left, .. }) = apply(&found, &recycle, PLENTY) else { panic!("it was not left halfway") };
    assert_eq!(left, ["a.md"]);
    assert!(shelf(&base, "before-back").iter().any(|kept| kept.1 == saved), "{saved}");
    assert_eq!(kept_says(&base, &saved, "a.md").as_deref(), Some("new a\n"));
}

#[test]
fn a_folder_whose_name_starts_with_a_space_is_not_taken_for_its_neighbour() {
    let base = repo_de_usar_y_tirar("back-space");
    pon(&base, " web/a.md", "mine\n");
    pon(&base, "web/a.md", "theirs\n");
    guarda_todo(&base, "first");
    let project = base.join(" web");
    let target = made(&project);
    pon(&base, " web/a.md", "mine 2\n");
    pon(&base, "web/a.md", "theirs 2\n");
    pon(&base, "web/made-since.md", "their work\n");
    let found = look(&project, &target);
    assert_eq!(steps(&found), [(" web/a.md", Change::Rewritten)]);
    let bin = Bin::new("space");
    go(&found, &bin).unwrap();
    assert_eq!(says(&base, " web/a.md").as_deref(), Some("mine\n"));
    assert_eq!(says(&base, "web/a.md").as_deref(), Some("theirs 2\n"));
    assert_eq!((says(&base, "web/made-since.md").as_deref(), bin.took().len()), (Some("their work\n"), 0));
}

#[test]
fn a_greek_capital_at_the_end_of_a_name_loses_nothing() {
    let base = repo_de_usar_y_tirar("back-sigma");
    pon(&base, "start.md", "start\n");
    guarda_todo(&base, "first");
    pon(&base, "ΟΔΟΣ", "road\n");
    let target = made(&base);
    fs::rename(base.join("ΟΔΟΣ"), base.join("οδοσ")).unwrap();
    let found = look(&base, &target);
    go(&found, &Bin::new("sigma")).unwrap();
    assert_eq!(says(&base, "ΟΔΟΣ").as_deref(), Some("road\n"), "{:?} {:?}", steps(&found), stays(&found));
}

#[test]
fn what_sparse_checkout_takes_off_the_disk_was_not_made_since() {
    let base = repo_de_usar_y_tirar("back-sparse");
    pon(&base, "web/a.md", "a\n");
    pon(&base, "api/b.md", "b\n");
    guarda_todo(&base, "first");
    git(&base, &["sparse-checkout", "set", "web"]);
    assert!(!base.join("api/b.md").exists());
    pon(&base, "web/a.md", "a2\n");
    let target = made(&base);
    git(&base, &["sparse-checkout", "disable"]);
    pon(&base, "web/a.md", "a3\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("web/a.md", Change::Rewritten)]);
    let bin = Bin::new("sparse");
    go(&found, &bin).unwrap();
    assert_eq!((says(&base, "api/b.md").as_deref(), bin.took().len()), (Some("b\n"), 0));
}

#[test]
fn what_was_in_the_last_commit_then_is_never_recycled() {
    let base = repo_de_usar_y_tirar("back-in-head");
    pon(&base, "gone.md", "committed\n");
    pon(&base, "same.md", "committed\n");
    guarda_todo(&base, "first");
    fs::remove_file(base.join("gone.md")).unwrap();
    fs::remove_file(base.join("same.md")).unwrap();
    let target = made(&base);
    pon(&base, "gone.md", "written again, differently\n");
    pon(&base, "same.md", "committed\n");
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    // Only the one that says something else is worth telling.
    assert_eq!(stays(&found), [("gone.md", Stays::InTheCommit)]);
}

#[test]
fn names_are_taken_for_one_as_windows_takes_them() {
    let folder = Carpeta::nueva("back-fold");
    let pairs = [
        ("ΟΔΟΣ", "οδοσ"), ("ΟΔΟΣ2", "οδος2"), ("Ärger", "ärger"), ("straße", "STRASSE"), ("ımp", "imp"),
        ("ﬁle", "file"), ("Ωmega", "ωMEGA"), ("Menu.md", "menu.MD"), ("a", "b"), ("ǅ", "ǆ"),
    ];
    for (ix, (one, other)) in pairs.into_iter().enumerate() {
        let here = folder.join(ix.to_string());
        fs::create_dir_all(&here).unwrap();
        fs::write(here.join(one), "x").unwrap();
        let same_to_windows = here.join(other).exists();
        assert_eq!(folded(one) == folded(other), same_to_windows, "{one} and {other}");
    }
}

#[test]
fn two_names_that_windows_takes_for_one_stay_and_the_rest_goes_back() {
    let base = repo_de_usar_y_tirar("back-collide");
    pon(&base, "readme.md", "one\n");
    guarda_todo(&base, "first");
    let blob = git(&base, &["rev-parse", "HEAD:readme.md"]);
    git(&base, &["update-index", "--add", "--cacheinfo", &format!("100644,{blob},README.md")]);
    git(&base, &["commit", "-q", "-m", "both"]);
    pon(&base, "readme.md", "two\n");
    let target = made(&base);
    pon(&base, "readme.md", "three\n");
    pon(&base, "other.md", "new\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("other.md", Change::Recycled)]);
    assert_eq!(stays(&found), [("README.md", Stays::SameName), ("readme.md", Stays::SameName)]);
    go(&found, &Bin::new("collide")).unwrap();
    assert_eq!(says(&base, "readme.md").as_deref(), Some("three\n"));
}

fn attributes(path: &Path) -> u32 {
    use std::os::windows::fs::MetadataExt as _;
    fs::metadata(path).unwrap().file_attributes()
}

fn attrib(path: &Path, what: &str) {
    assert!(std::process::Command::new("attrib").arg(what).arg(path).status().unwrap().success());
}

fn read_only(path: &Path, on: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(on);
    fs::set_permissions(path, permissions).unwrap();
}

#[test]
fn what_is_read_only_stays_and_the_rest_goes_back() {
    let base = repo_de_usar_y_tirar("back-read-only");
    for file in ["held.md", "free.md", "same.md"] {
        pon(&base, file, "one\n");
    }
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "held.md", "two\n");
    pon(&base, "free.md", "two\n");
    pon(&base, "made.md", "new\n");
    for file in ["held.md", "made.md", "same.md"] {
        read_only(&base.join(file), true);
    }
    let found = look(&base, &target);
    let seen = (steps(&found), stays(&found));
    let result = go(&found, &Bin::new("read-only"));
    for file in ["held.md", "made.md", "same.md"] {
        read_only(&base.join(file), false);
    }
    assert_eq!(seen.0, [("free.md", Change::Rewritten)]);
    assert_eq!(seen.1, [("held.md", Stays::ReadOnly), ("made.md", Stays::ReadOnly)]);
    assert_eq!(result, Ok(()));
    assert_eq!((says(&base, "held.md").as_deref(), says(&base, "free.md").as_deref()), (Some("two\n"), Some("one\n")));
}

#[test]
fn what_another_program_has_locked_is_left_out_and_the_checkpoint_is_still_made() {
    let base = repo_de_usar_y_tirar("back-locked");
    pon(&base, "data.db", "one\n");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let lock = || fs::File::options().read(true).write(true).share_mode(0).open(base.join("data.db")).unwrap();
    let held = lock();
    let target = take(&base, 7, Shelf::Refresh, 0, PLENTY).unwrap().unwrap();
    assert_eq!(target.left_out, [("data.db".to_string(), Why::Unread)]);
    drop(held);
    // And the other way round: held when it was made, locked when going back.
    let target = made(&base);
    pon(&base, "data.db", "two\n");
    pon(&base, "menu.md", "rye\n");
    let held = lock();
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("menu.md", Change::Rewritten)]);
    assert_eq!(stays(&found), [("data.db", Stays::NotInIt(Why::Unread))]);
    go(&found, &Bin::new("locked")).unwrap();
    drop(held);
    assert_eq!((says(&base, "data.db").as_deref(), says(&base, "menu.md").as_deref()), (Some("two\n"), Some("bread\n")));
}

/// Git's name for what a file says, without keeping it.
fn name_of(base: &Path, path: &str) -> String {
    git(base, &["hash-object", "--no-filters", path])
}

#[test]
fn a_file_over_the_limit_that_git_does_not_have_is_not_written_into_it() {
    let base = repo_de_usar_y_tirar("back-big");
    let big = |path: &str, first: u8| {
        let mut bytes = vec![0; TOO_BIG as usize + 1];
        bytes[0] = first;
        fs::write(base.join(path), bytes).unwrap();
    };
    big("kept.bin", 1);
    pon(&base, "large.bin", "small, as a pointer of LFS is\n");
    guarda_todo(&base, "first");
    big("large.bin", 2);
    let target = made(&base);
    assert_eq!(target.left_out, [("large.bin".to_string(), Why::TooBig)]);
    let name = name_of(&base, "large.bin");
    assert!(en_bruto(&base, &["cat-file", "-e", &name], b"").is_err(), "it was written into git");
    // The one git already holds is held.
    assert!(crate::handoff::checkpoint::tests::held(&base, &target).contains(&"kept.bin".to_string()));
    big("large.bin", 3);
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    assert!(en_bruto(&base, &["cat-file", "-e", &name_of(&base, "large.bin")], b"").is_err());
}

#[test]
fn a_commit_between_the_list_and_the_yes_is_a_change() {
    let base = repo_de_usar_y_tirar("back-commit-between");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, "menu.md", "rye\n");
    let target = made(&base);
    pon(&base, "menu.md", "wheat\n");
    let found = look(&base, &target);
    guarda_todo(&base, "since");
    let bin = Bin::new("commit-between");
    assert_eq!(go(&found, &bin), Err(Stop::Changed));
    assert_eq!(says(&base, "menu.md").as_deref(), Some("wheat\n"));
}

#[test]
fn hidden_and_system_files_come_back_as_they_were() {
    const HIDDEN: u32 = 2;
    const SYSTEM: u32 = 4;
    let base = repo_de_usar_y_tirar("back-hidden");
    for file in ["changed.md", "deleted.md", "system.md"] {
        pon(&base, file, "one\n");
    }
    guarda_todo(&base, "first");
    attrib(&base.join("changed.md"), "+h");
    attrib(&base.join("deleted.md"), "+h");
    attrib(&base.join("system.md"), "+s");
    let target = made(&base);
    for file in ["changed.md", "system.md"] {
        attrib(&base.join(file), "-h");
        attrib(&base.join(file), "-s");
        pon(&base, file, "two\n");
    }
    attrib(&base.join("changed.md"), "+h");
    attrib(&base.join("system.md"), "+s");
    attrib(&base.join("deleted.md"), "-h");
    fs::remove_file(base.join("deleted.md")).unwrap();
    go(&look(&base, &target), &Bin::new("hidden")).unwrap();
    for (file, has) in [("changed.md", HIDDEN), ("deleted.md", HIDDEN), ("system.md", SYSTEM)] {
        assert_eq!(says(&base, file).as_deref(), Some("one\n"), "{file}");
        assert_eq!(attributes(&base.join(file)) & (HIDDEN | SYSTEM), has, "{file}");
    }
}

#[test]
fn a_repository_of_its_own_inside_is_said_to_stay() {
    let base = repo_de_usar_y_tirar("back-inside");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let inner = base.join("vendor");
    fs::create_dir_all(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    pon(&inner, "lib.md", "theirs\n");
    let target = made(&base);
    pon(&inner, "lib.md", "changed\n");
    pon(&base, "menu.md", "rye\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("menu.md", Change::Rewritten)]);
    assert_eq!(stays(&found), [("vendor/", Stays::NotInIt(Why::OwnGit))]);
}

// ---------------------------------------------------------------------------------------------
// Ways out to somewhere else. Nothing behind one is read into a deletion, deleted, written over or sent to the bin.

/// Takes the links away first, so that removing the throwaway folders cannot go through them.
struct Links(Vec<std::path::PathBuf>);

impl Links {
    fn junction(&mut self, link: &Path, to: &Path) {
        junction(link, to);
        self.0.push(link.to_path_buf());
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        for link in self.0.drain(..).rev() {
            // `remove_dir` takes the link and nothing behind it, and fails on a folder with something in it.
            fs::remove_dir(&link).or_else(|_| fs::remove_file(&link)).ok();
        }
    }
}

#[test]
fn what_a_new_link_leads_to_was_not_made_since() {
    let base = repo_de_usar_y_tirar("back-new-links");
    pon(&base, "web/page.md", "page\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    let outside = Carpeta::nueva("back-new-links-outside");
    pon(&outside, "theirs.md", "theirs\n");
    pon(&outside, "deep/theirs.md", "theirs too\n");
    fs::create_dir(outside.join("empty")).unwrap();
    let mut links = Links(vec![]);
    links.junction(&base.join("shortcut"), &outside);
    links.junction(&base.join("web").join("inside"), &outside);
    // One that leads back up: round and round for whoever follows it.
    links.junction(&base.join("web").join("up"), &base);
    pon(&base, "web/page.md", "changed\n");
    pon(&base, "made.md", "made since\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("made.md", Change::Recycled), ("web/page.md", Change::Rewritten)], "{:?}", stays(&found));
    let bin = Bin::new("new-links");
    go(&found, &bin).unwrap();
    assert_eq!(bin.took(), ["made.md"]);
    assert_eq!(all(&outside), [("deep/theirs.md".to_string(), b"theirs too\n".to_vec()), ("theirs.md".into(), b"theirs\n".to_vec())]);
    assert!(outside.join("empty").is_dir());
    assert!(base.join("shortcut").symlink_metadata().unwrap().is_symlink());
    assert_eq!(says(&base, "web/page.md").as_deref(), Some("page\n"));
}

#[test]
fn where_a_file_was_there_is_a_link_now_and_it_is_left() {
    let base = repo_de_usar_y_tirar("back-file-now-link");
    pon(&base, "one", "a file\n");
    pon(&base, "two", "another\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    let outside = Carpeta::nueva("back-file-now-link-outside");
    pon(&outside, "theirs.md", "theirs\n");
    fs::remove_file(base.join("one")).unwrap();
    fs::remove_file(base.join("two")).unwrap();
    let mut links = Links(vec![]);
    links.junction(&base.join("one"), &outside);
    // And one that leads to the folder it is in.
    links.junction(&base.join("two"), &base);
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    assert_eq!(stays(&found), [("one", Stays::Link), ("two", Stays::Link)]);
    let bin = Bin::new("file-now-link");
    go(&found, &bin).unwrap();
    assert_eq!((bin.took().len(), says(&outside, "theirs.md").as_deref()), (0, Some("theirs\n")));
    assert!(base.join("one").symlink_metadata().unwrap().is_symlink());
}

#[test]
fn a_folder_that_becomes_a_link_after_looking_stops_it() {
    let base = repo_de_usar_y_tirar("back-link-after-looking");
    pon(&base, "web/page.md", "page\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "web/page.md", "changed\n");
    pon(&base, "web/made.md", "made since\n");
    let found = look(&base, &target);
    // Outside, the same names saying the same: only that it is a way out tells them apart.
    let outside = Carpeta::nueva("back-link-after-looking-outside");
    pon(&outside, "page.md", "changed\n");
    pon(&outside, "made.md", "made since\n");
    fs::rename(base.join("web"), base.join("web-before")).unwrap();
    let mut links = Links(vec![]);
    links.junction(&base.join("web"), &outside);
    let bin = Bin::new("after-looking");
    assert_eq!(go(&found, &bin), Err(Stop::Changed));
    assert_eq!(bin.took().len(), 0);
    assert_eq!(all(&outside), [("made.md".to_string(), b"made since\n".to_vec()), ("page.md".into(), b"changed\n".to_vec())]);
}

/// A program still running can swap a folder for a link between one step and the next, and undoing must not follow it.
#[test]
fn undoing_does_not_write_through_a_folder_that_has_become_a_link() {
    let base = repo_de_usar_y_tirar("back-undo-link");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    pon(&base, "a/made.md", "made since\n");
    pon(&base, "b.md", "made since too\n");
    let found = look(&base, &target);
    assert_eq!(steps(&found), [("a/made.md", Change::Recycled), ("b.md", Change::Recycled)]);
    let outside = Carpeta::nueva("back-undo-link-outside");
    let bin = Bin::new("undo-link");
    let links = RefCell::new(Links(vec![]));
    // The second is refused, and meanwhile the folder of the first is now a way out.
    let recycle = |path: &Path, _: u64| {
        if path.ends_with("b.md") {
            fs::remove_dir(base.join("a")).unwrap();
            links.borrow_mut().junction(&base.join("a"), &outside);
            return Err("refused".to_string());
        }
        bin.take(path)
    };
    let Err(Stop::Half { left, .. }) = apply(&found, &recycle, PLENTY) else { panic!("it was written behind the link") };
    assert_eq!(left, ["a/made.md"]);
    assert_eq!(all(&outside), []);
}

#[test]
fn undoing_leaves_what_is_behind_a_link_however_it_was_changed() {
    let base = Carpeta::nueva("back-undo-steps");
    let outside = Carpeta::nueva("back-undo-steps-outside");
    // Behind the link, just what was written and recycled: the one thing that keeps it is that it is a way out.
    pon(&outside, "rewritten.md", "wanted\n");
    pon(&outside, "returned.md", "wanted\n");
    let mut links = Links(vec![]);
    links.junction(&base.join("web"), &outside);
    let step = |path: &str, change, from: Option<&str>, to: Option<&str>| super::Step {
        path: path.into(),
        change,
        from: from.map(Into::into),
        to: to.map(Into::into),
        marks: 0,
    };
    let done = [
        step("web/recycled.md", Change::Recycled, Some("before"), None),
        step("web/rewritten.md", Change::Rewritten, Some("before"), Some("wanted")),
        step("web/returned.md", Change::Returns, None, Some("wanted")),
    ];
    let contents = [("before".to_string(), b"before\n".to_vec()), ("wanted".into(), b"wanted\n".to_vec())].into();
    let Stop::Half { left, .. } = super::undo(&base, &done, &contents, "no".into(), "saved") else { panic!("it was undone") };
    assert_eq!(left.len(), 3);
    assert_eq!(all(&outside), [("returned.md".to_string(), b"wanted\n".to_vec()), ("rewritten.md".into(), b"wanted\n".to_vec())]);
}

#[test]
fn no_empty_folder_is_taken_away_behind_a_link() {
    let base = Carpeta::nueva("back-emptied");
    let outside = Carpeta::nueva("back-emptied-outside");
    fs::create_dir_all(outside.join("sub")).unwrap();
    let mut links = Links(vec![]);
    links.junction(&base.join("web"), &outside);
    super::remove_emptied(&base.join("web").join("sub").join("gone.md"), &base);
    assert!(outside.join("sub").is_dir(), "the empty folder behind the link is theirs");
    // Nor the link itself, which is the person's.
    super::remove_emptied(&base.join("web").join("gone.md"), &base);
    assert!(base.join("web").symlink_metadata().is_ok());
}

/// Symbolic links ask for developer mode or an administrator: without them there is nothing to try.
#[test]
fn symbolic_links_are_ways_out_too() {
    let base = repo_de_usar_y_tirar("back-symlink");
    pon(&base, "web/page.md", "page\n");
    pon(&base, "single.md", "single\n");
    guarda_todo(&base, "first");
    let target = made(&base);
    let outside = Carpeta::nueva("back-symlink-outside");
    pon(&outside, "page.md", "theirs\n");
    fs::remove_dir_all(base.join("web")).unwrap();
    fs::remove_file(base.join("single.md")).unwrap();
    let folder = std::os::windows::fs::symlink_dir(&*outside, base.join("web"));
    let file = std::os::windows::fs::symlink_file(outside.join("page.md"), base.join("single.md"));
    if folder.is_err() || file.is_err() {
        println!("Windows does not let this account make symbolic links: {:?}", folder.err());
        return;
    }
    let links = Links(vec![base.join("web"), base.join("single.md")]);
    let found = look(&base, &target);
    assert!(found.steps.is_empty(), "{:?}", steps(&found));
    assert_eq!(stays(&found), [("single.md", Stays::Link), ("web/page.md", Stays::Link)]);
    go(&found, &Bin::new("symlink")).unwrap();
    assert_eq!(says(&outside, "page.md").as_deref(), Some("theirs\n"));
    drop(links);
}
