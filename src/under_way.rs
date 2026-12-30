//! Where a project is when its folder is chosen: what it is made of, its last commit, what is not committed yet and the
//! notes to carry on from. It is looked at on this computer and by names only: nothing is asked of any AI, no file of
//! the project is opened but the list of what it uses, and nothing in it is changed.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

use rust_i18n::t;
use serde::Deserialize;
use serde_json::Value;

use crate::handoff::git::Git;
use crate::i18n;
use crate::piezas::{Rato, rato};

/// What git gets. A huge project shows what is known by then.
const GIT: Duration = Duration::from_secs(2);
/// How many things it is said to be made of.
const PARTS: usize = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnderWay {
    /// By their own names, that are the same in every language.
    pub made_of: Vec<String>,
    pub branch: Option<String>,
    pub last: Option<Commit>,
    /// Files that are not as they were in that commit.
    pub changed: usize,
    /// Some of those are whole folders, not looked into: there is no number to say.
    pub uncounted: bool,
    /// The notes someone left to carry on from, from the project: one that tells where things are, and a list of what is
    /// left to do.
    pub notes: Vec<String>,
}

/// The ways on from the card of a project that is under way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    CarryOn,
    Add,
    Fix,
    Else,
}

impl Start {
    pub const ALL: [Self; 4] = [Self::CarryOn, Self::Add, Self::Fix, Self::Else];
}

#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub what: String,
    /// Seconds since 1970.
    pub when: u64,
}

/// What there is in that folder. Nothing, for one that is empty or where there is nothing to carry on with. It goes to
/// the disk and runs git: not for the window's thread.
pub fn look(folder: &Path) -> Option<UnderWay> {
    let mut found = UnderWay { made_of: made_of(folder), notes: notes(folder), ..UnderWay::default() };
    let git = Git { folder, index: None, until: Instant::now() + GIT, stop: None };
    // An error is having no git, or one that does not answer: the rest is still worth saying.
    if let Ok(inside) = git.line(&["rev-parse", "--show-prefix"]) {
        let mut log = vec!["log", "-1", "--no-show-signature", "--format=%ct %s"];
        if !inside.is_empty() {
            // One of several projects in the same repository is told of itself. Asked this way of a whole one, git
            // leaves out the merges.
            log.extend(["--", "."]);
        }
        let last = git.line(&log).unwrap_or_default();
        found.last = last.split_once(' ').and_then(|(when, what)| Some(Commit { what: what.trim().into(), when: when.parse().ok()? }));
        let status = status(folder, GIT);
        let (head, files): (Vec<_>, Vec<_>) = status.iter().partition(|line| line.starts_with("## "));
        found.changed = files.len();
        found.uncounted = files.iter().any(|file| file.starts_with("?? ") && file.ends_with('/'));
        found.branch = head.first().and_then(|head| branch(head));
    }
    let any = found.last.is_some() || !found.notes.is_empty() || !found.made_of.is_empty();
    any.then_some(found)
}

/// What git says has changed, with its branch first. With thousands of loose files that nobody ignores, one by one it does
/// not end in time: then each folder of them counts as one.
fn status(folder: &Path, one_by_one: Duration) -> Vec<String> {
    let ask = |new: &str, gets: Duration| {
        let git = Git { folder, index: None, until: Instant::now() + gets, stop: None };
        git.pieces(&["status", "--porcelain=v1", "-z", "--branch", "--no-renames", new, "--", "."])
    };
    ask("--untracked-files=all", one_by_one).or_else(|_| ask("--untracked-files=normal", GIT)).unwrap_or_default()
}

/// "## main...origin/main [ahead 1]" is "main". Without one, as on going back to an old commit, there is nothing to say.
fn branch(head: &str) -> Option<String> {
    let name = head.strip_prefix("## ")?;
    let name = name.strip_prefix("No commits yet on ").unwrap_or(name);
    let name = name.split("...").next()?;
    (!name.contains(" (")).then(|| name.to_string())
}

/// What tells what a project is made of and where its notes are, in `under_way.json`.
#[derive(Deserialize)]
struct Known {
    /// A file, or the end of its name if it starts with a dot, and what there is where it is. `package.json` says it
    /// itself.
    files: Vec<(String, String)>,
    /// What a project of Node can use. The first that is there says the most.
    packages: Vec<(String, String)>,
    script: String,
    typed_script: String,
    /// Only if there is nothing else.
    page: (String, String),
    /// The notes that tell where things are.
    r#where: Vec<String>,
    /// Where each piece of work has a folder of its own, and the note in it.
    each_work: (String, String),
    /// The ones with what is left to do.
    left: Vec<String>,
}

static KNOWN: LazyLock<Known> =
    LazyLock::new(|| serde_json::from_str(include_str!("under_way.json")).expect("under_way.json"));

fn made_of(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten().take(500);
    let names: Vec<String> = entries.map(|entry| entry.file_name().to_string_lossy().to_lowercase()).collect();
    let there = |file: &str| {
        let file = file.to_lowercase();
        names.iter().any(|name| *name == file || file.starts_with('.') && name.ends_with(&file))
    };
    let mut parts: Vec<String> = vec![];
    for (_, is) in KNOWN.files.iter().filter(|(file, _)| there(file)) {
        let new = if is.is_empty() { from_node(folder) } else { vec![is.clone()] };
        parts.extend(new.into_iter().filter(|part| !parts.contains(part)).collect::<Vec<_>>());
    }
    if parts.is_empty() && there(&KNOWN.page.0) {
        parts.push(KNOWN.page.1.clone());
    }
    parts.truncate(PARTS);
    parts
}

/// What it is built with, by what it says it uses.
fn from_node(folder: &Path) -> Vec<String> {
    let path = folder.join("package.json");
    let small = fs::metadata(&path).is_ok_and(|about| about.len() < 1 << 20);
    let says = fs::read(&path).ok().filter(|_| small).and_then(|says| serde_json::from_slice::<Value>(&says).ok());
    let says = says.unwrap_or_default();
    let uses = |name: &str| ["dependencies", "devDependencies"].iter().any(|list| says[*list].get(name).is_some());
    let typed = folder.join("tsconfig.json").is_file() || uses("typescript");
    let known = KNOWN.packages.iter().find(|(name, _)| uses(name)).map(|(_, name)| name);
    known.into_iter().chain([if typed { &KNOWN.typed_script } else { &KNOWN.script }]).cloned().collect()
}

/// One that tells where things are, the last that was written, and one with what is left to do.
fn notes(folder: &Path) -> Vec<String> {
    let written = |name: &str| -> Option<SystemTime> {
        let about = fs::metadata(folder.join(name)).ok()?;
        (about.is_file() && about.len() > 0).then(|| about.modified().ok()).flatten()
    };
    let (place, note) = &KNOWN.each_work;
    let works = fs::read_dir(folder.join(place)).into_iter().flatten().flatten().take(200);
    let works = works.filter_map(|work| Some(format!("{place}/{}/{note}", work.file_name().to_str()?)));
    let stands = KNOWN.r#where.iter().cloned().chain(works);
    let stands = stands.filter_map(|name| Some((written(&name)?, name))).max_by_key(|(when, _)| *when);
    let left = KNOWN.left.iter().find(|name| written(name).is_some());
    stands.map(|(_, name)| name).into_iter().chain(left.cloned()).collect()
}

impl UnderWay {
    /// "Rust and TypeScript, on the branch main".
    pub fn what(&self) -> Option<String> {
        let parts = i18n::and(&self.made_of, &i18n::current()).into_owned();
        match (&self.branch, parts.is_empty()) {
            (Some(branch), false) => Some(t!("under_way.made_on", parts = parts, branch = branch).into_owned()),
            (Some(branch), true) => Some(t!("under_way.on", branch = branch).into_owned()),
            (None, false) => Some(parts),
            (None, true) => None,
        }
    }

    /// What it was left with, one thing in each line.
    pub fn lines(&self) -> Vec<String> {
        let last = self.last.as_ref().map(|last| {
            let what = &last.what;
            match rato(last.when) {
                Rato::Now => t!("under_way.last_now", what = what),
                Rato::Yesterday => t!("under_way.last_yesterday", what = what),
                Rato::Before(when) => t!("under_way.last_before", when = when, what = what),
            }
            .into_owned()
        });
        let changed = match (self.changed, &self.last) {
            (0, _) => None,
            (_, Some(_)) if self.uncounted => Some(t!("under_way.changed_some").into_owned()),
            (_, None) if self.uncounted => Some(t!("under_way.never_some").into_owned()),
            (1, Some(_)) => Some(t!("under_way.changed_one").into_owned()),
            (many, Some(_)) => Some(t!("under_way.changed_many", count = many).into_owned()),
            (1, None) => Some(t!("under_way.never_one").into_owned()),
            (many, None) => Some(t!("under_way.never_many", count = many).into_owned()),
        };
        let notes = (!self.notes.is_empty())
            .then(|| t!("under_way.notes", notes = i18n::and(&self.notes, &i18n::current())).into_owned());
        last.into_iter().chain(changed).chain(notes).collect()
    }

    /// The first message for each way on, for the person to finish, change or send. `named` are its notes as the box
    /// names a file. Those that are not to carry on end where the person says what they want.
    pub fn message(&self, start: Start, named: &[String]) -> String {
        let read = (!named.is_empty()).then(|| t!("under_way.read", notes = i18n::and(named, &i18n::current())).into_owned());
        let said = match start {
            Start::CarryOn => {
                let look = match (&self.last, self.changed) {
                    (Some(_), 0) => t!("under_way.look_commits"),
                    (Some(_), _) => t!("under_way.look_changes"),
                    (None, _) => t!("under_way.look_folder"),
                };
                [Some(t!("under_way.carry_on").into_owned()), read, Some(look.into_owned()), Some(t!("under_way.then").into_owned())]
            }
            Start::Add => [Some(t!("under_way.add_first").into_owned()), read, Some(t!("under_way.add_then").into_owned()), None],
            Start::Fix => [Some(t!("under_way.fix_first").into_owned()), read, Some(t!("under_way.fix_then").into_owned()), None],
            Start::Else => [read, Some(t!("under_way.else_then").into_owned()), None, None],
        };
        said.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;
    use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

    #[test]
    fn an_empty_folder_or_one_with_nothing_to_carry_on_with_says_nothing() {
        let folder = Carpeta::nueva("under-way-empty");
        assert_eq!(look(&folder), None);
        pon(&folder, "holiday.jpg", "x");
        pon(&folder, "TODO.md", "");
        assert_eq!(look(&folder), None);
        assert_eq!(look(&folder.join("gone")), None);
    }

    #[test]
    fn a_project_with_git_says_its_branch_its_last_commit_and_what_is_not_in_it() {
        let base = repo_de_usar_y_tirar("under-way-git");
        pon(&base, "Cargo.toml", "[package]\n");
        pon(&base, "shop/index.html", "<p>\n");
        guarda_todo(&base, "The autumn menu: rye and pumpkin");
        let clean = look(&base).unwrap();
        assert_eq!((clean.made_of, clean.branch.as_deref(), clean.changed), (vec!["Rust".to_string()], Some("main"), 0));
        let last = clean.last.unwrap();
        assert_eq!(last.what, "The autumn menu: rye and pumpkin");
        assert!(crate::piezas::ahora().saturating_sub(last.when) < 600);
        pon(&base, "Cargo.toml", "[package]\nname = \"a\"\n");
        pon(&base, "new one.txt", "x");
        guarda_todo(&base.join("shop"), "Only used to have another commit");
        pon(&base, "new two.txt", "x");
        assert_eq!(look(&base).unwrap().changed, 1);
        // One of the folders of a repository is told of itself, not of the rest.
        let shop = look(&base.join("shop")).unwrap();
        assert_eq!((shop.changed, shop.made_of), (0, vec!["HTML".to_string()]));
        assert_eq!(shop.last.unwrap().what, "The autumn menu: rye and pumpkin");
    }

    #[test]
    fn a_merge_is_a_last_commit_and_every_new_file_counts() {
        let base = repo_de_usar_y_tirar("under-way-merge");
        pon(&base, "Cargo.toml", "");
        guarda_todo(&base, "first");
        let git = |args: &[&str]| crate::repo::en_bruto(&base, args, b"").unwrap();
        git(&["checkout", "-q", "-b", "menu"]);
        pon(&base, "menu.md", "rye");
        guarda_todo(&base, "The menu");
        git(&["checkout", "-q", "main"]);
        git(&["merge", "-q", "--no-ff", "-m", "Merge the menu", "menu"]);
        git(&["config", "status.showUntrackedFiles", "no"]);
        pon(&base, "photos/one.jpg", "x");
        pon(&base, "photos/two.jpg", "x");
        let found = look(&base).unwrap();
        assert_eq!((found.last.unwrap().what.as_str(), found.changed), ("Merge the menu", 2));
        // With no time to count them one by one, there is still a branch and something changed.
        assert_eq!(status(&base, Duration::ZERO), ["## main", "?? photos/"]);
        assert!(!look(&base).unwrap().uncounted);
        // Another repository inside is one thing for git, that does not look into it: no number is made up.
        crate::repo::en_bruto(&base, &["init", "-q", "vendor"], b"").unwrap();
        pon(&base, "vendor/a.txt", "x");
        let found = look(&base).unwrap();
        assert_eq!((found.uncounted, found.lines()[1].as_str()), (true, "Files changed since and not committed"));
        // Out of any branch, as on looking at an old commit, none is said.
        git(&["checkout", "-q", "--detach"]);
        assert_eq!(look(&base).unwrap().branch, None);
    }

    #[test]
    fn before_the_first_commit_nothing_is_said_to_have_changed_since() {
        let folder = Carpeta::nueva("under-way-new");
        crate::repo::en_bruto(&folder, &["init", "-q", "-b", "main"], b"").unwrap();
        pon(&folder, "Cargo.toml", "");
        let mut found = look(&folder).unwrap();
        assert_eq!((found.branch.as_deref(), &found.last, found.changed), (Some("main"), &None, 1));
        assert_eq!(found.lines(), ["1 file, not committed yet"]);
        found.changed = 3;
        assert_eq!(found.lines(), ["3 files, none committed yet"]);
        found.uncounted = true;
        assert_eq!(found.lines(), ["Files not committed yet"]);
    }

    #[test]
    fn it_says_what_it_is_made_of() {
        let folder = Carpeta::nueva("under-way-parts");
        pon(&folder, "package.json", r#"{"dependencies": {"react": "19", "next": "16"}, "devDependencies": {"typescript": "6"}}"#);
        assert_eq!(made_of(&folder), ["Next.js", "TypeScript"]);
        pon(&folder, "Cargo.toml", "");
        pon(&folder, "go.mod", "");
        assert_eq!(made_of(&folder), ["Rust", "Next.js", "TypeScript"], "no more than three");
        pon(&folder, "package.json", "not json");
        assert_eq!(made_of(&folder), ["Rust", "JavaScript", "Go"]);
        let shop = Carpeta::nueva("under-way-parts-net");
        pon(&shop, "Shop.SLN", "");
        assert_eq!(made_of(&shop), ["C#"]);
    }

    #[test]
    fn the_notes_are_the_last_that_tell_where_things_are_and_what_is_left() {
        let folder = Carpeta::nueva("under-way-notes");
        let written = |name: &str, minutes: u64| {
            pon(&folder, name, "x");
            let when = SystemTime::now() - Duration::from_secs(minutes * 60);
            File::options().write(true).open(folder.join(name)).unwrap().set_modified(when).unwrap();
        };
        written("HANDOFF.md", 90);
        written("docs/work/HANDOFF.md", 60);
        written("docs/work/menu/HANDOFF.md", 5);
        written("ROADMAP.md", 1);
        written("PLAN.md", 1);
        assert_eq!(notes(&folder), ["docs/work/menu/HANDOFF.md", "ROADMAP.md"]);
        written("docs/work/HANDOFF.md", 2);
        assert_eq!(notes(&folder)[0], "docs/work/HANDOFF.md");
    }

    #[test]
    fn the_branch_is_read_as_git_says_it() {
        for (head, name) in [
            ("## main...origin/main [ahead 1]", Some("main")), ("## fix/a.b", Some("fix/a.b")),
            ("## No commits yet on main", Some("main")), ("## HEAD (no branch)", None),
        ] {
            assert_eq!(branch(head).as_deref(), name, "{head}");
        }
    }

    #[test]
    fn what_it_says_and_the_message_go_with_what_there_is() {
        let mut shop = UnderWay { made_of: vec!["Rust".into(), "HTML".into()], branch: Some("main".into()), ..Default::default() };
        assert_eq!(shop.what().as_deref(), Some("Rust and HTML, on the branch main"));
        assert_eq!(shop.lines(), [""; 0]);
        assert!(shop.message(Start::CarryOn, &[]).contains("what is in the folder"), "{}", shop.message(Start::CarryOn, &[]));
        let when = crate::piezas::ahora() - 7_300;
        shop.last = Some(Commit { what: "Rye".into(), when });
        (shop.changed, shop.notes) = (1, vec!["TODO.md".into()]);
        assert_eq!(shop.lines(), ["Last commit 2 h ago: Rye", "1 file changed since and not committed", "Notes to carry on from: TODO.md"]);
        let message = shop.message(Start::CarryOn, &["@TODO.md".into()]);
        for part in ["Read @TODO.md first", "not committed", "wait for my answer"] {
            assert!(message.contains(part), "{part}: {message}");
        }
        shop.last = Some(Commit { what: "Rye".into(), when: crate::piezas::ahora() });
        assert_eq!(shop.lines()[0], "Last commit just now: Rye");
        shop.changed = 4;
        assert_eq!(shop.lines()[1], "4 files changed since and not committed");
        assert_eq!(UnderWay { branch: Some("main".into()), ..Default::default() }.what().as_deref(), Some("On the branch main"));
        assert_eq!(UnderWay::default().what(), None);
    }

    #[test]
    fn each_way_on_reads_the_notes_and_the_new_ones_end_where_the_person_says_what_they_want() {
        let shop = UnderWay::default();
        for start in [Start::Add, Start::Fix, Start::Else] {
            let message = shop.message(start, &["@TODO.md".into()]);
            assert!(message.contains("Read @TODO.md first.") && message.ends_with(": "), "{message:?}");
            assert!(!shop.message(start, &[]).contains("Read "), "with no notes, none are asked for");
        }
        let said: Vec<String> = Start::ALL.into_iter().map(|start| shop.message(start, &[])).collect();
        assert!(said.iter().enumerate().all(|(n, one)| !one.trim().is_empty() && !said[..n].contains(one)), "{said:?}");
    }
}
