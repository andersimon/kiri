//! The checkpoint, with throwaway repositories: it holds the files byte by byte and moves nothing of the person's.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{Checkpoint, Shelf, TOO_BIG, Why, take};
use crate::repo::en_bruto;
use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

const PLENTY: Duration = Duration::from_secs(60);

pub fn git(base: &Path, args: &[&str]) -> String {
    String::from_utf8_lossy(&en_bruto(base, args, b"").unwrap()).trim().to_string()
}

pub fn made(base: &Path) -> Checkpoint {
    take(base, 7, Shelf::Refresh, 0, PLENTY).unwrap().unwrap()
}

/// What a checkpoint holds, by name.
pub fn held(base: &Path, checkpoint: &Checkpoint) -> Vec<String> {
    let said = en_bruto(base, &["ls-tree", "-r", "-z", "--name-only", &checkpoint.commit], b"").unwrap();
    String::from_utf8(said).unwrap().split_terminator('\0').map(String::from).collect()
}

/// What it holds of one file, byte by byte.
pub fn inside(base: &Path, checkpoint: &Checkpoint, path: &str) -> Vec<u8> {
    en_bruto(base, &["cat-file", "blob", &format!("{}:{path}", checkpoint.commit)], b"").unwrap()
}

/// All that must not move: HEAD, the branch, the index, the stash and the files.
fn as_it_stands(base: &Path, files: &[&str]) -> Vec<Vec<u8>> {
    let asked = [
        &["rev-parse", "HEAD"][..],
        &["symbolic-ref", "HEAD"],
        &["ls-files", "--stage"],
        &["stash", "list"],
        &["status", "--porcelain=v1", "--untracked-files=all"],
        &["for-each-ref", "refs/heads", "refs/stash"],
    ];
    let said = asked.map(|args| en_bruto(base, args, b"").unwrap());
    let index = fs::read(base.join(".git/index")).unwrap();
    said.into_iter().chain([index]).chain(files.iter().map(|file| fs::read(base.join(file)).unwrap())).collect()
}

#[test]
fn nothing_of_the_persons_moves() {
    let base = repo_de_usar_y_tirar("handoff-still");
    pon(&base, ".gitignore", "*.log\nbuild/\n");
    pon(&base, "menu.md", "bread\n");
    pon(&base, "hours.md", "8 to 14\n");
    guarda_todo(&base, "first");
    pon(&base, "stashed.md", "aside\n");
    git(&base, &["stash", "push", "--include-untracked", "--quiet"]);
    // Something staged, something on top of it, something new and something ignored.
    pon(&base, "menu.md", "staged\n");
    git(&base, &["add", "menu.md"]);
    pon(&base, "menu.md", "staged and more\n");
    pon(&base, "hours.md", "9 to 14\n");
    pon(&base, "new.md", "new\n");
    pon(&base, "noise.log", "noise\n");
    pon(&base, "build/out.bin", "built\n");
    // Hooks that would leave a mark if git ran them.
    for hook in ["reference-transaction", "post-index-change", "pre-commit", "post-commit"] {
        pon(&base, &format!(".git/hooks/{hook}"), "#!/bin/sh\necho ran >> ran-a-hook.txt\n");
    }
    let files = [".gitignore", "menu.md", "hours.md", "new.md", "noise.log", "build/out.bin"];
    let before = as_it_stands(&base, &files);
    let checkpoint = made(&base);
    assert!(!base.join("ran-a-hook.txt").exists(), "a hook of the project ran");
    assert_eq!(as_it_stands(&base, &files), before);
    assert_eq!(held(&base, &checkpoint), [".gitignore", "hours.md", "menu.md", "new.md"]);
    assert_eq!(inside(&base, &checkpoint, "menu.md"), b"staged and more\n");
    assert_eq!(git(&base, &["rev-parse", "refs/kiri/checkpoints/7/1"]), checkpoint.commit);
    assert_eq!(git(&base, &["rev-parse", &format!("{}^", checkpoint.commit)]), git(&base, &["rev-parse", "HEAD"]));
    assert_eq!((checkpoint.n, checkpoint.short().len()), (1, 7));
    assert_eq!(checkpoint.ignored, ["build/", "noise.log"]);
    assert!(checkpoint.was_there("build/out.bin") && checkpoint.was_there("noise.log"));
    assert!(!checkpoint.was_there("new.md") && !checkpoint.was_there("noise.log.md"));
}

#[test]
fn what_is_too_big_or_looks_secret_is_left_out_and_named() {
    let base = repo_de_usar_y_tirar("handoff-left-out");
    // Already in git: it is not new, and stays in.
    pon(&base, ".env.sample", "KEY=\n");
    guarda_todo(&base, "first");
    pon(&base, ".env.sample", "KEY=more\n");
    pon(&base, ".env", "KEY=made up\n");
    pon(&base, "web/.env.local", "KEY=made up\n");
    pon(&base, "certs/server.pem", "made up\n");
    pon(&base, "certs/server.key", "made up\n");
    pon(&base, "id_ed25519", "made up\n");
    pon(&base, "id_ed25519.pub", "public\n");
    pon(&base, "src/secretos.rs", "// code, not a secret\n");
    let big = fs::File::create(base.join("video.bin")).unwrap();
    big.set_len(TOO_BIG + 1).unwrap();
    drop(big);
    let fits = fs::File::create(base.join("fits.bin")).unwrap();
    fits.set_len(1024).unwrap();
    drop(fits);
    let nested = base.join("other");
    fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "-q"]);
    pon(&base, "other/theirs.md", "theirs\n");
    let checkpoint = made(&base);
    assert_eq!(held(&base, &checkpoint), [".env.sample", "fits.bin", "id_ed25519.pub", "src/secretos.rs"]);
    let mut left = checkpoint.left_out.clone();
    left.sort();
    let secret = |path: &str| (path.to_string(), Why::Secret);
    assert_eq!(left, [
        secret(".env"), secret("certs/server.key"), secret("certs/server.pem"), secret("id_ed25519"),
        ("other/".to_string(), Why::OwnGit), ("video.bin".to_string(), Why::TooBig), secret("web/.env.local"),
    ]);
    assert!(checkpoint.was_there("other/theirs.md") && checkpoint.was_there("video.bin"));
}

impl PartialOrd for Why {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Why {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

#[test]
fn what_was_deleted_or_renamed_is_held_as_it_is_now() {
    let base = repo_de_usar_y_tirar("handoff-renamed");
    for file in ["gone.md", "old.md", "removed.md"] {
        pon(&base, file, &format!("{file}\n"));
    }
    guarda_todo(&base, "first");
    fs::remove_file(base.join("gone.md")).unwrap();
    fs::rename(base.join("old.md"), base.join("renamed.md")).unwrap();
    git(&base, &["rm", "--quiet", "removed.md"]);
    let checkpoint = made(&base);
    assert_eq!(held(&base, &checkpoint), ["renamed.md"]);
    assert_eq!(inside(&base, &checkpoint, "renamed.md"), b"old.md\n");
}

#[test]
fn a_repository_without_commits() {
    let base = repo_de_usar_y_tirar("handoff-unborn");
    pon(&base, "one.md", "one\n");
    let checkpoint = made(&base);
    assert_eq!(held(&base, &checkpoint), ["one.md"]);
    assert!(en_bruto(&base, &["rev-parse", "--verify", "HEAD"], b"").is_err());
    assert_eq!(git(&base, &["rev-list", "--count", &checkpoint.commit]), "1");
}

#[test]
fn in_the_middle_of_a_merge() {
    let base = repo_de_usar_y_tirar("handoff-merge");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    git(&base, &["switch", "-q", "-c", "other"]);
    pon(&base, "menu.md", "rye\n");
    guarda_todo(&base, "rye");
    git(&base, &["switch", "-q", "main"]);
    pon(&base, "menu.md", "wheat\n");
    guarda_todo(&base, "wheat");
    assert!(en_bruto(&base, &["merge", "other"], b"").is_err());
    let stages = git(&base, &["ls-files", "--stage"]);
    let on_disk = fs::read(base.join("menu.md")).unwrap();
    let checkpoint = made(&base);
    assert_eq!(inside(&base, &checkpoint, "menu.md"), on_disk);
    assert_eq!(git(&base, &["ls-files", "--stage"]), stages);
    assert!(base.join(".git/MERGE_HEAD").is_file());
}

#[test]
fn in_a_worktree() {
    let base = repo_de_usar_y_tirar("handoff-main-tree");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let apart = Carpeta::nueva("handoff-worktree");
    let folder = apart.join("copy");
    git(&base, &["worktree", "add", "-q", "-b", "copy", folder.to_str().unwrap()]);
    pon(&folder, "menu.md", "in the copy\n");
    let checkpoint = made(&folder);
    assert_eq!(inside(&folder, &checkpoint, "menu.md"), b"in the copy\n");
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), git(&base, &["rev-parse", "main"]));
    assert_eq!(fs::read(base.join("menu.md")).unwrap(), b"bread\n");
}

#[test]
fn from_a_folder_inside_it_holds_the_whole_repository() {
    let base = repo_de_usar_y_tirar("handoff-inside");
    pon(&base, "top.md", "top\n");
    pon(&base, "web/page.md", "page\n");
    let checkpoint = made(&base.join("web"));
    assert_eq!(held(&base, &checkpoint), ["top.md", "web/page.md"]);
}

#[test]
fn a_folder_without_git_has_none_and_a_broken_one_is_an_error() {
    let folder = Carpeta::nueva("handoff-no-git");
    pon(&folder, "menu.md", "bread\n");
    assert_eq!(take(&folder, 7, Shelf::Refresh, 0, PLENTY).unwrap(), None);
    pon(&folder, ".git", "gitdir: nowhere\n");
    assert!(take(&folder, 7, Shelf::Refresh, 0, PLENTY).is_err());
}

#[test]
fn past_its_time_it_gives_up() {
    let base = repo_de_usar_y_tirar("handoff-slow");
    pon(&base, "menu.md", "bread\n");
    assert!(take(&base, 7, Shelf::Refresh, 0, Duration::ZERO).is_err());
    assert_eq!(git(&base, &["for-each-ref", "refs/kiri"]), "");
}

#[test]
fn only_the_last_ten_of_each_thread_are_kept() {
    let base = repo_de_usar_y_tirar("handoff-ten");
    for turn in 1..=12 {
        pon(&base, "menu.md", &format!("turn {turn}\n"));
        assert_eq!(made(&base).n, turn);
    }
    // Another thread's are its own, and numbers never go down.
    assert_eq!(take(&base, 8, Shelf::Refresh, 0, PLENTY).unwrap().unwrap().n, 1);
    assert_eq!(take(&base, 8, Shelf::Refresh, 40, PLENTY).unwrap().unwrap().n, 41);
    let refs = git(&base, &["for-each-ref", "--format=%(refname)", "refs/kiri/checkpoints/7/"]);
    let mut numbers: Vec<u32> = refs.lines().map(|line| line.rsplit('/').next().unwrap().parse().unwrap()).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (3..=12).collect::<Vec<_>>());
}

#[test]
fn spaces_and_line_endings_come_back_byte_for_byte() {
    let base = repo_de_usar_y_tirar("handoff-bytes");
    git(&base, &["config", "core.autocrlf", "true"]);
    pon(&base, ".gitattributes", "*.txt text eol=crlf\n*.sh text eol=lf\n");
    pon(&base, "committed.txt", "one\r\ntwo\r\n");
    guarda_todo(&base, "first");
    let files: [(&str, &[u8]); 5] = [
        ("committed.txt", b"one\r\ntwo\r\n"),
        ("año nuevo/la carta ñ.txt", b"mixed\r\nendings\nhere\r\n"),
        ("run.sh", b"crlf in a script\r\n"),
        ("with space.md", b"\xef\xbb\xbfa mark at the start\r\n"),
        ("bytes.bin", b"\0\r\n\n\r\xff"),
    ];
    for (path, bytes) in files {
        fs::create_dir_all(base.join(path).parent().unwrap()).unwrap();
        fs::write(base.join(path), bytes).unwrap();
    }
    let checkpoint = made(&base);
    for (path, bytes) in files {
        assert_eq!(inside(&base, &checkpoint, path), bytes, "{path}");
    }
}

#[test]
fn with_nothing_changed_it_is_head_and_nothing_is_made() {
    let base = repo_de_usar_y_tirar("handoff-clean");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    let objects = git(&base, &["count-objects"]);
    let checkpoint = made(&base);
    assert_eq!(checkpoint.commit, git(&base, &["rev-parse", "HEAD"]));
    assert_eq!(git(&base, &["count-objects"]), objects);
}

/// The numbers kept under `/away`'s shelf of thread 7, from the lowest.
fn away_numbers(base: &Path) -> Vec<u32> {
    let under = "refs/kiri/away/7/";
    let said = git(base, &["for-each-ref", "--format=%(refname)", under]);
    let mut numbers: Vec<u32> = said.lines().filter_map(|name| name.strip_prefix(under)?.parse().ok()).collect();
    numbers.sort();
    numbers
}

#[test]
fn what_is_kept_before_away_is_of_its_own_and_dated_today() {
    let base = repo_de_usar_y_tirar("handoff-away-shelf");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    // With nothing changed since the last commit, which may be from long ago.
    let kept = take(&base, 7, Shelf::Away, 0, PLENTY).unwrap().unwrap();
    assert_eq!(git(&base, &["rev-parse", "refs/kiri/away/7/1"]), kept.commit);
    assert_ne!(kept.commit, git(&base, &["rev-parse", "HEAD"]));
    let message = git(&base, &["log", "-1", "--format=%B", &kept.commit]);
    assert_eq!(message, "kiri: the files as they were before /away");
    assert!(git(&base, &["for-each-ref", "refs/kiri/checkpoints"]).is_empty());
}

#[test]
fn nothing_kept_before_away_in_the_last_month_is_thrown_away() {
    let base = repo_de_usar_y_tirar("handoff-away-month");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    // Three from long ago.
    let tree = git(&base, &["rev-parse", "HEAD^{tree}"]);
    for number in 1..=3 {
        let old = std::process::Command::new("git")
            .current_dir(&*base)
            .args(["commit-tree", &tree, "-m", &format!("old {number}")])
            .env("GIT_COMMITTER_DATE", "2001-02-03T04:05:06Z")
            .output()
            .unwrap();
        let commit = String::from_utf8(old.stdout).unwrap().trim().to_string();
        git(&base, &["update-ref", &format!("refs/kiri/away/7/{number}"), &commit]);
    }
    for _ in 0..12 {
        take(&base, 7, Shelf::Away, 0, PLENTY).unwrap().unwrap();
    }
    // More than the ten a refresh keeps: only those older than a month have gone.
    assert_eq!(away_numbers(&base), (4..=15).collect::<Vec<_>>());
}

/// One file of each git would make, apart from those in a pack.
fn loose(base: &Path) -> usize {
    let said = git(base, &["count-objects"]);
    said.split(' ').next().unwrap().parse().unwrap()
}

#[test]
fn many_new_files_go_in_byte_for_byte_and_not_as_a_file_each() {
    let base = repo_de_usar_y_tirar("handoff-many");
    git(&base, &["config", "core.autocrlf", "true"]);
    pon(&base, "first.md", "one\n");
    guarda_todo(&base, "first");
    let files: Vec<(String, Vec<u8>)> = (0..300)
        .map(|n| (format!("lot/año {n}.txt"), format!("line {n}\r\nmixed\nand a mark \0\u{feff}{n}\r\n").into_bytes()))
        .collect();
    fs::create_dir_all(base.join("lot")).unwrap();
    for (path, bytes) in &files {
        fs::write(base.join(path), bytes).unwrap();
    }
    fs::write(base.join("lot/empty.txt"), b"").unwrap();
    let before = loose(&base);
    let checkpoint = made(&base);
    // The tree of each folder and the commit: not one of the 300 files.
    assert!(loose(&base) - before < 10, "{} loose objects more", loose(&base) - before);
    for (path, bytes) in &files {
        assert_eq!(&inside(&base, &checkpoint, path), bytes, "{path}");
    }
    assert_eq!(inside(&base, &checkpoint, "lot/empty.txt"), b"");
    git(&base, &["gc", "--prune=now", "-q"]);
    assert_eq!(&inside(&base, &checkpoint, &files[299].0), &files[299].1);
}

#[test]
fn one_that_cannot_be_read_is_left_out_and_the_rest_are_kept() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let base = repo_de_usar_y_tirar("handoff-locked");
    pon(&base, "a.md", "a\n");
    pon(&base, "locked.md", "locked\n");
    pon(&base, "z.md", "z\n");
    let held_open = fs::OpenOptions::new().write(true).share_mode(0).open(base.join("locked.md")).unwrap();
    let checkpoint = made(&base);
    drop(held_open);
    assert_eq!(held(&base, &checkpoint), ["a.md", "z.md"]);
    assert_eq!(checkpoint.left_out, [("locked.md".to_string(), Why::Unread)]);
}

#[test]
fn large_ones_among_many_small_are_written_once_and_whatever_is_locked_is_left_out() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let base = repo_de_usar_y_tirar("handoff-large");
    git(&base, &["config", "core.autocrlf", "true"]);
    fs::create_dir_all(base.join("lot")).unwrap();
    // Each different, and none that shrinks to nothing.
    let bytes = |seed: u32| -> Vec<u8> {
        let mut last = seed;
        let mut next = || {
            last = last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (last >> 24) as u8
        };
        (0..1_500_000).map(|_| next()).chain(*b"\r\nend\r\n").collect()
    };
    let mut files: Vec<(String, Vec<u8>)> = (0..150).map(|n| (format!("lot/{n}.txt"), format!("{n}\r\n").into_bytes())).collect();
    files.extend((0..4).map(|n| (format!("lot/video {n}.bin"), bytes(n + 1))));
    for (path, bytes) in &files {
        fs::write(base.join(path), bytes).unwrap();
    }
    let locked = ["lot/7.txt", "lot/video 2.bin"];
    let held_open = locked.map(|path| fs::OpenOptions::new().write(true).share_mode(0).open(base.join(path)).unwrap());
    let checkpoint = made(&base);
    drop(held_open);
    let mut left_out: Vec<&str> = checkpoint.left_out.iter().map(|one| one.0.as_str()).collect();
    left_out.sort_unstable();
    assert_eq!(left_out, locked);
    for (path, bytes) in files.iter().filter(|file| !locked.contains(&file.0.as_str())) {
        assert!(&inside(&base, &checkpoint, path) == bytes, "{path}");
    }
    // Again with all of them: only what was locked is new.
    let size = || git(&base, &["count-objects"]).split(' ').nth(2).unwrap().parse::<u64>().unwrap();
    let before = size();
    let again = made(&base);
    assert_eq!(held(&base, &again).len(), files.len());
    let more = size() - before;
    assert!((1_000..3_000).contains(&more), "{more} KiB more");
}
