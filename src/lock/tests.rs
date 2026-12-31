//! What is inside the folder and what is not, on folders made for it, with their links.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::{Lock, NoLock, Verdict};

/// A project with `src/studio`, `src/studio2`, `other` and a folder with spaces, and a folder outside it.
struct Stage {
    base: PathBuf,
    project: PathBuf,
    links: Vec<PathBuf>,
}

impl Stage {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("kiri-lock-{}", uuid::Uuid::new_v4()));
        let project = base.join("shop");
        for folder in ["src/studio/deep", "src/studio2", "other", "a folder with spaces"] {
            fs::create_dir_all(project.join(folder)).unwrap();
        }
        fs::create_dir_all(base.join("outside")).unwrap();
        fs::write(project.join("src/studio/a.txt"), "a").unwrap();
        fs::write(project.join("src/file.txt"), "a").unwrap();
        Self { base, project, links: vec![] }
    }

    /// A junction: the link a person can make without being an administrator.
    fn junction(&mut self, link: &str, to: &Path) {
        let link = link.split('/').fold(self.project.clone(), |path, part| path.join(part));
        // `mklink` takes a forward slash for the start of one of its flags.
        let to = to.display().to_string().replace('/', "\\");
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(to).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        self.links.push(link);
    }

    /// Locked to `src/studio`, with no papers of its own: everything here is under the temporary folder.
    fn lock(&self) -> Lock {
        Lock { papers: vec![], ..Lock::new(&self.project, "src/studio").unwrap() }
    }

    fn at(&self, path: &str) -> String {
        format!("{}\\{}", self.project.display(), path.replace('/', "\\"))
    }

    fn cwd(&self) -> String {
        self.project.display().to_string()
    }

    /// As Git Bash writes it.
    fn bash(&self, path: &str) -> String {
        let spelled = self.at(path).replace('\\', "/");
        format!("/{}{}", spelled[..1].to_lowercase(), &spelled[2..])
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // The links first, so that nothing is followed.
        for link in &self.links {
            fs::remove_dir(link).ok();
        }
        fs::remove_dir_all(&self.base).ok();
    }
}

#[test]
fn what_is_inside_however_it_is_written() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    for path in [
        "src/studio",
        "src/studio/a.txt",
        "src\\studio\\a.txt",
        "src/studio/new/not/there/yet.rs",
        "SRC/Studio/A.TXT",
        "./src/studio/a.txt",
        "src/studio/deep/../a.txt",
        "src/studio/../studio/a.txt",
        "src//studio///a.txt",
        "src/studio/",
    ] {
        assert!(lock.allows(path, &cwd), "{path}");
        assert!(lock.allows(&stage.at(path), &cwd), "absolute {path}");
    }
    assert!(lock.allows(&stage.bash("src/studio/a.txt"), &cwd));
    assert!(lock.allows(&format!(r"\\?\{}", stage.at("src/studio/a.txt")), &cwd));
    assert!(lock.allows("a.txt", &stage.at("src/studio")));
    assert!(lock.allows("../studio/a.txt", &stage.at("src/studio")));
}

#[test]
fn what_is_outside() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    for path in [
        ".",
        "src",
        "src/file.txt",
        "src/studio2",
        "src/studio2/a.txt",
        "src/studio-old/a.txt",
        "other/x.txt",
        "src/studio/../file.txt",
        "src/studio/deep/../../file.txt",
        "src/studio/../../../outside/x.txt",
        "new.txt",
    ] {
        assert!(!lock.allows(path, &cwd), "{path}");
        assert!(!lock.allows(&stage.at(path), &cwd), "absolute {path}");
    }
    assert!(!lock.allows(&stage.bash("other/x.txt"), &cwd));
    assert!(!lock.allows("../a.txt", &stage.at("src/studio")));
    assert!(!lock.allows(r"C:\Windows\win.ini", &cwd));
    assert!(!lock.allows("/etc/hosts", &cwd));
    assert!(!lock.allows(r"\src\studio\a.txt", &cwd), "rooted on the drive, not on the project");
}

#[test]
fn what_cannot_be_told_for_sure_is_outside() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.at("src/studio"));
    for path in [
        "",
        "a\0b",
        "a.txt:stream",
        "src:stream",
        "deep./a.txt",
        "deep /a.txt",
        "a.txt.",
        "a.txt ",
        ".../a.txt",
        "*.txt",
        "a?.txt",
        "~/a.txt",
        "~",
        "C:a.txt",
        r"\\server\share\a.txt",
        "//server/share/a.txt",
        r"\\.\C:\a.txt",
        r"\\?\UNC\server\share\a.txt",
    ] {
        assert!(!lock.allows(path, &cwd), "{path:?}");
    }
    assert!(!lock.allows("a.txt", ""), "with no folder to be relative to");
    assert!(!lock.allows("a.txt", "src/studio"), "nor with one that is itself relative");
}

#[test]
fn links_are_followed_before_deciding() {
    let mut stage = Stage::new();
    let (inside, outside) = (stage.project.join("src/studio/deep"), stage.base.join("outside"));
    stage.junction("src/studio/way-out", &outside);
    stage.junction("other/way-in", &inside);
    stage.junction("src/studio/broken", &stage.base.join("gone"));
    let (lock, cwd) = (stage.lock(), stage.cwd());
    for path in ["src/studio/way-out", "src/studio/way-out/x.txt", "src/studio/way-out/new/x.txt"] {
        assert!(!lock.allows(path, &cwd), "{path}");
    }
    assert!(lock.allows("other/way-in/x.txt", &cwd));
    // But taking that link away changes a folder outside.
    let asked = |command: &str| matches!(lock.judge("Bash", &json!({ "command": command }), &cwd), Verdict::Ask(_));
    assert!(asked("rmdir other/way-in") && asked("mv other/way-in src/studio/x"));
    assert!(asked("rm -rf src/studio/way-out/x.txt") && !asked("rm other/way-in/x.txt"));
    // Writing through a link that leads nowhere would make what it points to.
    assert!(!lock.allows("src/studio/broken/x.txt", &cwd));
    assert!(!lock.allows("src/studio/broken", &cwd));
}

#[test]
fn a_locked_folder_that_has_become_a_way_out_keeps_nothing() {
    let mut stage = Stage::new();
    let lock = stage.lock();
    let folder = stage.project.join("src/studio");
    fs::remove_dir_all(&folder).unwrap();
    stage.junction("src/studio", &stage.base.join("outside"));
    assert!(!lock.allows("src/studio/x.txt", &stage.cwd()));
}

#[test]
fn a_short_name_is_the_same_folder() {
    let stage = Stage::new();
    let long = stage.project.join("a folder with spaces");
    let wide: Vec<u16> = long.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
    let mut short = [0u16; 600];
    // SAFETY: both end where they say, and the room given is the room there is.
    let length = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32)
    };
    let short = String::from_utf16_lossy(&short[..length as usize]);
    // Some disks have them turned off: there is nothing to try there.
    if !short.contains('~') {
        return;
    }
    let lock = Lock { papers: vec![], ..Lock::new(&stage.project, "a folder with spaces").unwrap() };
    assert!(lock.allows(&format!("{short}\\x.txt"), &stage.cwd()), "{short}");
    assert_eq!(Lock::new(&stage.project, &short).unwrap().folder(), "a folder with spaces");
}

#[test]
fn the_folder_is_typed_in_any_of_these_ways() {
    let stage = Stage::new();
    for typed in [
        "src/studio",
        "  src/studio  ",
        "src\\studio\\",
        "src/studio/",
        "./src/studio",
        "@src/studio",
        "@src/studio/",
        "\"src/studio\"",
        "@\"src/studio\"",
        "SRC/STUDIO",
        "src/studio2/../studio",
    ] {
        assert_eq!(Lock::new(&stage.project, typed).map(|lock| lock.folder().to_string()), Ok("src/studio".into()), "{typed}");
    }
    let whole = stage.at("src/studio");
    for typed in [whole.clone(), whole.replace('\\', "/"), stage.bash("src/studio"), format!("\"{whole}\"")] {
        assert_eq!(Lock::new(&stage.project, &typed).map(|lock| lock.folder().to_string()), Ok("src/studio".into()), "{typed}");
    }
    for typed in ["a folder with spaces", "\"a folder with spaces\"", "@\"a folder with spaces\""] {
        assert_eq!(Lock::new(&stage.project, typed).unwrap().folder(), "a folder with spaces", "{typed}");
    }
}

#[test]
fn what_cannot_be_a_lock() {
    let mut stage = Stage::new();
    let outside = stage.base.join("outside");
    stage.junction("way-out", &outside);
    for (typed, why) in [
        ("src/nothing", NoLock::Missing),
        ("src/st*", NoLock::Missing),
        ("", NoLock::Missing),
        ("..", NoLock::Outside),
        ("../outside", NoLock::Outside),
        ("../nothing", NoLock::Outside),
        ("C:\\Windows", NoLock::Outside),
        ("\\\\server\\share", NoLock::Outside),
        ("//server/share", NoLock::Outside),
        ("way-out", NoLock::Outside),
        (".", NoLock::Project),
        ("src/..", NoLock::Project),
        ("src/file.txt", NoLock::File),
    ] {
        assert_eq!(Lock::new(&stage.project, typed), Err(why), "{typed}");
    }
    assert_eq!(Lock::new(&stage.project, &stage.cwd()), Err(NoLock::Project));
}

#[test]
fn what_was_saved_holds_in_a_copy_of_the_project() {
    let stage = Stage::new();
    let copy = stage.base.join("copy");
    fs::create_dir_all(&copy).unwrap();
    // The folder is not in the copy yet: what is made there is inside all the same.
    let lock = Lock { papers: vec![], ..Lock::kept(&copy, "src/studio") };
    let cwd = copy.display().to_string();
    assert!(lock.allows("src/studio/a.txt", &cwd));
    assert!(!lock.allows("other/x.txt", &cwd));
    assert!(!lock.allows(&stage.at("src/studio/a.txt"), &cwd), "the real folder is not the copy's");
    // Nothing kiri writes: whatever it is, it lets nothing through.
    for saved in ["", ".", "..", "../outside", "src/../..", "/src", "C:/Windows", "src\\studio", "src//studio"] {
        let lock = Lock { papers: vec![], ..Lock::kept(&stage.project, saved) };
        assert!(!lock.allows("src/studio/a.txt", &stage.cwd()), "{saved:?}");
    }
}

#[test]
fn claude_keeps_its_own_papers() {
    let stage = Stage::new();
    let papers = stage.base.join("claude");
    let lock = Lock { papers: vec![papers.join("plans"), papers.join("projects")], ..stage.lock() };
    let cwd = stage.cwd();
    let plan = papers.join("plans").join("a.md").display().to_string();
    assert!(lock.allows(&plan, &cwd));
    assert!(lock.allows(&papers.join("projects/x/memory/MEMORY.md").display().to_string(), &cwd));
    assert!(!lock.allows(&papers.join("settings.json").display().to_string(), &cwd));
    // A project kept inside one of them would otherwise not be locked at all.
    let lock = Lock { papers: vec![stage.base.clone()], ..stage.lock() };
    assert!(!lock.allows("other/x.txt", &cwd));
    // And one that holds them, like the person's own folder, still leaves them writable.
    let lock = Lock { papers: vec![stage.project.join("other")], ..stage.lock() };
    assert!(lock.allows("other/x.txt", &cwd) && !lock.allows("src/file.txt", &cwd));
}

#[test]
fn its_papers_are_found_where_claude_keeps_them() {
    let stage = Stage::new();
    let papers = Lock::new(&stage.project, "src/studio").unwrap().papers;
    let ends: Vec<String> = papers.iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(ends, ["plans", "projects", "claude"]);
    assert_eq!(papers[2], std::env::temp_dir().join("claude"));
}

fn refused(verdict: Verdict) -> bool {
    matches!(verdict, Verdict::Refuse(why) if why.contains("src/studio") && why.contains("Do not go round it"))
}

#[test]
fn the_tools_that_write_are_refused_outside() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    for (tool, key) in [("Edit", "file_path"), ("Write", "file_path"), ("MultiEdit", "file_path"), ("NotebookEdit", "notebook_path")] {
        let judged = |path: String| lock.judge(tool, &json!({ key: path }), &cwd);
        assert_eq!(judged(stage.at("src/studio/a.txt")), Verdict::GoOn, "{tool}");
        assert!(refused(judged(stage.at("other/x.txt"))), "{tool}");
        assert!(refused(lock.judge(tool, &json!({}), &cwd)), "{tool} with no path");
    }
    // What only reads goes on, wherever it looks.
    for tool in ["Read", "Grep", "Glob", "Agent", "Task", "WebFetch", "TodoWrite", "AskUserQuestion", "ExitPlanMode"] {
        assert_eq!(lock.judge(tool, &json!({"file_path": stage.at("other/x.txt")}), &cwd), Verdict::GoOn, "{tool}");
    }
}

#[test]
fn a_connected_program_that_says_it_writes_a_file_is_refused_outside() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    let (inside, outside) = (stage.at("src/studio/a.txt"), stage.at("other/x.txt"));
    for (tool, input) in [
        ("mcp__files__write_file", json!({"path": outside})),
        ("mcp__files__edit_file", json!({"path": outside, "edits": []})),
        ("mcp__files__create_directory", json!({"path": "other/new"})),
        ("mcp__files__move_file", json!({"source": inside, "destination": outside})),
        ("mcp__files__move_file", json!({"source": outside, "destination": inside})),
        ("mcp__files__delete_files", json!({"paths": [inside, outside]})),
        ("mcp__ide__createFile", json!({"filePath": outside})),
        ("mcp__files__write", json!({"file_path": outside})),
        ("mcp__files__copy_file", json!({"source": inside, "destination": outside})),
        ("mcp__files__write_file", json!({"options": {"path": outside}})),
        ("mcp__files__write_file", json!({"uri": format!("file:///{}", outside.replace('\\', "/"))})),
    ] {
        assert!(refused(lock.judge(tool, &input, &cwd)), "{tool} {input}");
    }
    for (tool, input) in [
        ("mcp__files__write_file", json!({"path": inside, "content": "../../x"})),
        ("mcp__files__read_file", json!({"path": outside})),
        ("mcp__files__list_directory", json!({"path": outside})),
        ("mcp__files__copy_file", json!({"source": outside, "destination": inside})),
        ("mcp__notes__create_note", json!({"title": "x", "body": "y"})),
        ("mcp__files__write_file", json!({"content": "no path to go by"})),
        ("mcp__web__create_page", json!({"url": "https://example.com/a"})),
    ] {
        assert_eq!(lock.judge(tool, &input, &cwd), Verdict::GoOn, "{tool} {input}");
    }
}

#[test]
fn a_command_that_changes_things_outside_is_asked_about() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    let judged = |tool: &str, command: &str| lock.judge(tool, &json!({ "command": command }), &cwd);
    let asked = |tool: &str, command: &str| {
        matches!(judged(tool, command), Verdict::Ask(why) if why.contains("src/studio"))
    };
    for command in [
        "rm other/x.txt",
        "rm -rf .",
        "rm -rf src/studio",
        "rm -rf src/studio/.*",
        "rm -rf src/*",
        "rm src/studio/a.txt other/x.txt",
        "rm $FILE",
        "rm ~/notes.txt",
        "rm -- -x",
        "mv src/studio/a.txt other/a.txt",
        "mv other/x.txt src/studio/x.txt",
        "cp src/studio/a.txt other/",
        "cp -t other src/studio/a.txt",
        "ln -s /c/x other/link",
        "mkdir -p other/new",
        "touch other/new.txt",
        "echo hi > made.txt",
        "echo hi >> other/x.txt",
        "echo hi >other/x.txt",
        "ls 2> errors.txt",
        "ls &> all.txt",
        "cat <<'EOF' > other/x.txt\nsome > text\nEOF",
        "echo hi | tee other/x.txt",
        "echo hi | tee -a src/studio/a.txt other/x.txt",
        "sed -i 's/a/b/' other/x.txt",
        "sed -i.bak -e 's/a/b/' src/file.txt",
        "perl -pi -e 's/a/b/' other/x.txt",
        "dd if=/dev/zero of=other/x.bin count=1",
        "truncate -s 0 other/x.txt",
        "git checkout main",
        "git checkout -- .",
        "git checkout -- src/file.txt",
        "git restore .",
        "git restore src/studio/a.txt src/file.txt",
        "git reset --hard",
        "git reset HEAD~1",
        "git clean -fd",
        "git stash",
        "git stash pop",
        "git apply change.patch",
        "git merge other",
        "git rebase main",
        "git pull",
        "git -C src/studio pull",
        "git rm other/x.txt",
        "patch -p1 < change.patch",
        "curl -o other/x.html https://example.com",
        "curl -O https://example.com/a.zip",
        "wget https://example.com/a.zip",
        "tar xzf a.tar.gz",
        "unzip a.zip -d other",
        "find . -name '*.tmp' -delete",
        "find other -type f -exec rm {} \\;",
        "ls | xargs rm",
        "bash -c \"rm other/x.txt\"",
        "bash <<EOF\nrm other/x.txt\nEOF",
        "sh -c 'echo x > other/x.txt'",
        "cmd //c \"del /q other\\x.txt\"",
        "powershell -Command \"Remove-Item other/x.txt\"",
        "eval \"rm other/x.txt\"",
        "echo $(rm other/x.txt)",
        "echo `rm other/x.txt`",
        "echo \"$(rm other/x.txt)\"",
        "(cd src/studio && ls); rm a.txt",
        "cd other && rm x.txt",
        "cd src/studio && cd .. && rm file.txt",
        "cd src/nothing; rm a.txt",
        "cd $SOMEWHERE && rm a.txt",
        "cd && rm a.txt",
        "ls && rm other/x.txt",
        "ls; rm other/x.txt",
        "ls\nrm other/x.txt",
        "true || rm other/x.txt",
        "if [ -f other/x.txt ]; then rm other/x.txt; fi",
        "for f in *.txt; do rm \"$f\"; done",
        "FOO=1 rm other/x.txt",
        "sudo rm other/x.txt",
        "timeout 5 rm other/x.txt",
        "env A=b rm other/x.txt",
        "/usr/bin/rm other/x.txt",
        "rm src/studio/{a,b}.txt",
        "rm src/studio/../file.txt",
        "echo x > \"other/a b.txt\"",
        "echo x > src/studio/../../outside.txt",
    ] {
        assert!(asked("Bash", command), "should ask: {command}");
    }
    let inside = stage.at("src/studio/a.txt");
    for command in [
        "ls -la",
        "cargo build",
        "python make.py",
        "npm test 2>&1",
        "ls 2>/dev/null",
        "ls >/dev/null 2>&1",
        "ls > /dev/null",
        "ls 1>&2",
        "dir > NUL",
        "echo \"a > b\"",
        "echo 'rm -rf /'",
        "grep -r \">\" .",
        "awk '$1 > 5' other/x.txt",
        "[[ $a > $b ]] && echo yes",
        "(( a > 2 )) && echo yes",
        "echo $((1>2))",
        "git status",
        "git log --oneline > /dev/null",
        "git diff main...HEAD",
        "git stash list",
        "git clean -n",
        "git apply --check change.patch",
        "git checkout -- src/studio/a.txt",
        "git restore src/studio",
        "git rm src/studio/a.txt",
        "rm src/studio/a.txt",
        "rm -rf src/studio/deep",
        "rm src/studio/*.tmp",
        "rm -rf src/studio/*",
        "mv src/studio/a.txt src/studio/deep/a.txt",
        "cp other/x.txt src/studio/",
        "cp -r other src/studio",
        "mkdir -p -m 755 src/studio/new",
        "echo hi > src/studio/a.txt",
        "echo hi | tee src/studio/a.txt",
        "sed -i 's/a/b/' src/studio/a.txt",
        "sed 's/a/b/' other/x.txt",
        "sed -n '1,5p' other/x.txt",
        "cd src/studio && rm a.txt",
        "cd src/studio; echo x > b.txt",
        "find . -name '*.rs'",
        "find src/studio -name '*.tmp' -delete",
        "unzip -l a.zip",
        "tar tzf a.tar.gz",
        "curl https://example.com",
        "curl -s -o /dev/null -w '%{http_code}' https://example.com",
        "cat <<'EOF'\nrm other/x.txt > y\nEOF",
        "ls # rm other/x.txt",
        "git commit -m 'a > b; rm x'",
    ] {
        assert_eq!(judged("Bash", command), Verdict::GoOn, "should go on: {command}");
    }
    for command in [format!("rm \"{inside}\""), format!("rm '{inside}'"), format!("echo x > {}", stage.bash("src/studio/a.txt"))] {
        assert_eq!(judged("Bash", &command), Verdict::GoOn, "should go on: {command}");
    }
}

#[test]
fn a_powershell_command_that_changes_things_outside_is_asked_about() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    let judged = |command: &str| lock.judge("PowerShell", &json!({ "command": command }), &cwd);
    for command in [
        "Remove-Item other\\x.txt",
        "Remove-Item -Recurse -Force .",
        "remove-item -Path src\\studio\\a.txt, other\\x.txt",
        "rm -Recurse other",
        "del other\\x.txt",
        "Set-Content -Path other\\x.txt -Value 'a'",
        "Set-Content other\\x.txt 'a'",
        "'a' | Add-Content -LiteralPath other\\x.txt",
        "Get-Process | Out-File -FilePath other\\p.txt",
        "Get-Process | Out-File other\\p.txt",
        "Move-Item src\\studio\\a.txt other",
        "Move-Item -Path other\\x.txt -Destination src\\studio",
        "Copy-Item src\\studio\\a.txt -Destination other",
        "cp src\\studio\\a.txt other",
        "Rename-Item other\\x.txt y.txt",
        "New-Item -ItemType File -Path other\\x.txt",
        "New-Item -Path other -Name x.txt",
        "mkdir other\\new",
        "New-Item -ItemType HardLink -Path src\\studio\\h -Target other\\x.txt",
        "Get-ChildItem other | Remove-Item",
        "Get-ChildItem | ForEach-Object { Remove-Item $_ }",
        "Remove-Item (Join-Path . 'x')",
        "if ($true) { Remove-Item other\\x.txt }",
        "$made = New-Item other\\x.txt",
        "Invoke-WebRequest https://example.com -OutFile other\\x.html",
        "Expand-Archive a.zip -DestinationPath other",
        "'a' > other\\x.txt",
        "Get-Process *> other\\x.txt",
        "cd other; Remove-Item x.txt",
        "Set-Location ..; Set-Content x.txt a",
        "& 'C:\\Program Files\\Git\\bin\\git.exe' reset --hard",
        "git checkout main",
        "cmd /c del other\\x.txt",
        "Set-Content \"$env:TEMP\\..\\x\" a",
        "Set-Content -Path @'\nother\\x.txt\n'@ -Value a",
        "Remove-Item `\n  other\\x.txt",
    ] {
        assert!(matches!(judged(command), Verdict::Ask(_)), "should ask: {command}");
    }
    for command in [
        "Get-ChildItem -Recurse",
        "Get-Content other\\x.txt",
        "if ($a -gt 1) { Write-Output 'big' }",
        "Write-Output 'a > b'",
        "git status 2>$null",
        "Get-Process > $null",
        "Get-Process | Out-Null",
        "Get-Content other\\x.txt | Select-String 'Remove-Item'",
        "Remove-Item src\\studio\\a.txt",
        "Remove-Item -Recurse -Force src\\studio\\deep",
        "Remove-Item other -WhatIf",
        "Set-Content -Path src\\studio\\a.txt -Value 'other\\x'",
        "Set-Content -Encoding utf8 src\\studio\\a.txt -Value a",
        "Copy-Item other\\x.txt src\\studio",
        "cd src\\studio; Set-Content b.txt a",
        "New-Item -ItemType Directory -Path src\\studio -Name new",
        "Invoke-WebRequest https://example.com",
        "@'\nRemove-Item other\\x.txt\n'@ | Write-Output",
        "# Remove-Item other\\x.txt\nGet-Date",
        "<# Remove-Item other\\x.txt #> Get-Date",
    ] {
        assert_eq!(judged(command), Verdict::GoOn, "should go on: {command}");
    }
}

#[test]
fn a_command_that_cannot_be_read_to_the_end_does_not_break_anything() {
    let stage = Stage::new();
    let (lock, cwd) = (stage.lock(), stage.cwd());
    for command in ["echo \"unfinished", "echo 'unfinished", "rm $(", "((", "[[ a", "cat <<EOF", "echo \\", "`", "a >", "é > ñ.txt", "${", "@'\n"] {
        for tool in ["Bash", "PowerShell"] {
            lock.judge(tool, &json!({ "command": command }), &cwd);
        }
    }
    let deep = format!("{}{}", "echo $(".repeat(40), ")".repeat(40));
    assert!(matches!(lock.judge("Bash", &json!({"command": deep}), &cwd), Verdict::Ask(_)));
    assert_eq!(lock.judge("Bash", &Value::Null, &cwd), Verdict::GoOn);
}
