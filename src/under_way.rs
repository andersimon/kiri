//! Where a project is when its folder is chosen: what it is made of, its last commit, what is not committed yet and the
//! notes to carry on from. It is looked at on this computer and by names only: nothing is asked of any AI, no file of
//! the project is opened but the list of what it uses, and nothing in it is changed.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use rust_i18n::t;

use crate::handoff::git::{Git, root};
use crate::i18n;
use crate::piezas::hace_en;

/// What git gets. A huge project shows what is known by then.
const GIT: Duration = Duration::from_secs(2);
/// How many things it is said to be made of.
const PARTS: usize = 3;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnderWay {
    /// By their own names, that are the same in every language.
    pub made_of: Vec<&'static str>,
    pub branch: Option<String>,
    pub last: Option<Commit>,
    /// Files that are not as they were in that commit.
    pub changed: usize,
    /// The notes someone left to carry on from, from the project: one that tells where things are, and a list of what is
    /// left to do.
    pub notes: Vec<String>,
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
    if let Ok(Some(_)) = root(folder) {
        let git = Git { folder, index: None, until: Instant::now() + GIT };
        // Only of this folder: the project may be one of several in the same repository.
        let last = git.line(&["log", "-1", "--no-show-signature", "--format=%ct %s", "--", "."]).unwrap_or_default();
        found.last = last.split_once(' ').and_then(|(when, what)| Some(Commit { what: what.trim().into(), when: when.parse().ok()? }));
        let status = git.pieces(&["status", "--porcelain=v1", "-z", "--branch", "--no-renames", "--", "."]).unwrap_or_default();
        let (head, files): (Vec<_>, Vec<_>) = status.iter().partition(|line| line.starts_with("## "));
        found.changed = files.len();
        found.branch = head.first().and_then(|head| branch(head));
    }
    let any = found.last.is_some() || !found.notes.is_empty() || !found.made_of.is_empty();
    any.then_some(found)
}

/// "## main...origin/main [ahead 1]" is "main". Without one, as on going back to an old commit, there is nothing to say.
fn branch(head: &str) -> Option<String> {
    let name = head.strip_prefix("## ")?;
    let name = name.strip_prefix("No commits yet on ").unwrap_or(name);
    let name = name.split("...").next()?;
    (!name.starts_with("HEAD (")).then(|| name.to_string())
}

fn made_of(folder: &Path) -> Vec<&'static str> {
    let there = |name: &str| folder.join(name).is_file();
    let ends = |ending: &str| {
        let mut names = fs::read_dir(folder).into_iter().flatten().flatten().take(500).map(|entry| entry.file_name());
        names.any(|name| name.to_string_lossy().to_lowercase().ends_with(ending))
    };
    let mut parts = vec![];
    if there("Cargo.toml") {
        parts.push("Rust");
    }
    if there("package.json") {
        parts.extend(from_node(folder));
    }
    let others: [(&'static str, bool); 12] = [
        ("Python", there("pyproject.toml") || there("requirements.txt") || there("setup.py")),
        ("Go", there("go.mod")),
        ("C#", ends(".sln") || ends(".csproj") || ends(".slnx")),
        ("Flutter", there("pubspec.yaml")),
        ("Java", there("pom.xml") || there("build.gradle")),
        ("Kotlin", there("build.gradle.kts")),
        ("Swift", there("Package.swift") || ends(".xcodeproj")),
        ("PHP", there("composer.json")),
        ("Ruby", there("Gemfile")),
        ("C++", there("CMakeLists.txt")),
        ("Godot", there("project.godot")),
        ("Roblox", there("default.project.json")),
    ];
    parts.extend(others.into_iter().filter(|(_, is)| *is).map(|(name, _)| name));
    if parts.is_empty() && there("index.html") {
        parts.push("HTML");
    }
    parts.truncate(PARTS);
    parts
}

/// What it is built with, by what it says it uses. The first that is there says the most.
fn from_node(folder: &Path) -> Vec<&'static str> {
    const KNOWN: [(&str, &str); 12] = [
        ("next", "Next.js"), ("nuxt", "Nuxt"), ("astro", "Astro"), ("@sveltejs/kit", "SvelteKit"), ("expo", "Expo"),
        ("react-native", "React Native"), ("electron", "Electron"), ("@angular/core", "Angular"), ("vue", "Vue"),
        ("svelte", "Svelte"), ("react", "React"), ("express", "Express"),
    ];
    let path = folder.join("package.json");
    let small = fs::metadata(&path).is_ok_and(|about| about.len() < 1 << 20);
    let says = fs::read(&path).ok().filter(|_| small).and_then(|says| serde_json::from_slice::<serde_json::Value>(&says).ok());
    let says = says.unwrap_or_default();
    let uses = |name: &str| ["dependencies", "devDependencies"].iter().any(|list| says[*list].get(name).is_some());
    let typed = folder.join("tsconfig.json").is_file() || uses("typescript");
    let known = KNOWN.iter().find(|(name, _)| uses(name)).map(|(_, name)| *name);
    known.into_iter().chain([if typed { "TypeScript" } else { "JavaScript" }]).collect()
}

/// One that tells where things are, the last that was written, and one with what is left to do.
fn notes(folder: &Path) -> Vec<String> {
    const WHERE: [&str; 5] = ["HANDOFF.md", "docs/HANDOFF.md", "docs/work/HANDOFF.md", ".planning/STATE.md", "NOTES.md"];
    const LEFT: [&str; 8] =
        ["TODO.md", "docs/TODO.md", "NEXT.md", "ROADMAP.md", "docs/ROADMAP.md", "PLAN.md", "docs/PLAN.md", "PENDIENTES.md"];
    let written = |name: &str| -> Option<SystemTime> {
        let about = fs::metadata(folder.join(name)).ok()?;
        (about.is_file() && about.len() > 0).then(|| about.modified().ok()).flatten()
    };
    // Each piece of work with a folder of its own.
    let works = fs::read_dir(folder.join("docs").join("work")).into_iter().flatten().flatten().take(200);
    let works = works.filter_map(|work| Some(format!("docs/work/{}/HANDOFF.md", work.file_name().to_str()?)));
    let stands = WHERE.iter().map(|name| name.to_string()).chain(works);
    let stands = stands.filter_map(|name| Some((written(&name)?, name))).max_by_key(|(when, _)| *when);
    let left = LEFT.iter().find(|name| written(name).is_some());
    stands.map(|(_, name)| name).into_iter().chain(left.map(|name| name.to_string())).collect()
}

impl UnderWay {
    /// "Rust and TypeScript, on the branch main".
    pub fn what(&self) -> Option<String> {
        let parts: Vec<String> = self.made_of.iter().map(|part| part.to_string()).collect();
        let parts = i18n::and(&parts, &i18n::current()).into_owned();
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
            t!("under_way.last", when = hace_en(last.when, &i18n::current()), what = last.what).into_owned()
        });
        let changed = match self.changed {
            0 => None,
            1 => Some(t!("under_way.changed_one").into_owned()),
            many => Some(t!("under_way.changed_many", count = many).into_owned()),
        };
        let notes = (!self.notes.is_empty())
            .then(|| t!("under_way.notes", notes = i18n::and(&self.notes, &i18n::current())).into_owned());
        last.into_iter().chain(changed).chain(notes).collect()
    }

    /// The first message to carry on, for the person to change or send. `named` are its notes as the box names a file.
    pub fn message(&self, named: &[String]) -> String {
        let mut said = vec![t!("under_way.carry_on").into_owned()];
        if !named.is_empty() {
            said.push(t!("under_way.read", notes = i18n::and(named, &i18n::current())).into_owned());
        }
        said.push(match (&self.last, self.changed) {
            (Some(_), 0) => t!("under_way.look_commits").into_owned(),
            (Some(_), _) => t!("under_way.look_changes").into_owned(),
            (None, _) => t!("under_way.look_folder").into_owned(),
        });
        said.push(t!("under_way.then").into_owned());
        said.join(" ")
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
        assert_eq!((clean.made_of.as_slice(), clean.branch.as_deref(), clean.changed), (&["Rust"][..], Some("main"), 0));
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
        assert_eq!((shop.changed, shop.made_of.as_slice()), (0, &["HTML"][..]));
        assert_eq!(shop.last.unwrap().what, "The autumn menu: rye and pumpkin");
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
        let mut shop = UnderWay { made_of: vec!["Rust", "HTML"], branch: Some("main".into()), ..Default::default() };
        assert_eq!(shop.what().as_deref(), Some("Rust and HTML, on the branch main"));
        assert_eq!(shop.lines(), [""; 0]);
        assert!(shop.message(&[]).contains("what is in the folder"), "{}", shop.message(&[]));
        let when = crate::piezas::ahora() - 7_300;
        shop.last = Some(Commit { what: "Rye".into(), when });
        (shop.changed, shop.notes) = (1, vec!["TODO.md".into()]);
        assert_eq!(shop.lines(), ["Last commit 2 h ago: Rye", "1 file changed since and not committed", "Notes to carry on from: TODO.md"]);
        let message = shop.message(&["@TODO.md".into()]);
        for part in ["Read @TODO.md first", "not committed", "wait for my answer"] {
            assert!(message.contains(part), "{part}: {message}");
        }
        shop.changed = 4;
        assert_eq!(shop.lines()[1], "4 files changed since and not committed");
        assert_eq!(UnderWay { branch: Some("main".into()), ..Default::default() }.what().as_deref(), Some("On the branch main"));
        assert_eq!(UnderWay::default().what(), None);
    }
}
