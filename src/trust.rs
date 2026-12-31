//! Whether a folder may run things. Git runs programs that a project's own settings name, some of them by looking alone
//! (`core.fsmonitor`, the `clean` of a filter), so a downloaded folder could run anything by being chosen. Before git or
//! an AI is started in a folder, its git files are read here, as text, without running git. If they name programs, git
//! and the AIs do not start there until the person trusts the folder.
//!
//! It is asked the first time a folder is seen. What appears in its settings later was put there by working in it (husky
//! does, on `npm install`), and asks nothing. Another folder in the same place is another one: it is told by when its
//! git folder was made.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::guardado;

/// For git folders inside the project. It goes from the outside in; one so big shows what was found by then.
const LOOKS: Duration = Duration::from_secs(3);

/// Something that would run: the setting, and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct Runs {
    pub setting: String,
    pub what: String,
}

/// A git folder, and the one it shares its settings with if it is a copy of the project made by git.
struct Place {
    top: PathBuf,
    own: PathBuf,
    common: PathBuf,
}

/// The git folders already looked at, or trusted, and when they were made.
static KNOWN: LazyLock<Mutex<BTreeMap<String, u64>>> = LazyLock::new(|| {
    let kept = if cfg!(test) { None } else { fs::read(kept_in()).ok() };
    Mutex::new(kept.and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default())
});

fn kept_in() -> PathBuf {
    guardado::sitio().join("trusted.json")
}

/// What would run in that folder, or in one right inside it, without the person having trusted it. It goes to the disk.
pub fn asks(folder: &Path) -> Vec<Runs> {
    match Place::of(folder) {
        Some(place) => place.asks(),
        // Not to the bottom: it may be where someone keeps all their projects.
        None => places(folder).iter().filter(|place| !place.known()).flat_map(Place::named).collect(),
    }
}

/// Whether git has to stay out of there.
pub fn keeps_git_out(folder: &Path) -> bool {
    Place::of(folder).is_some_and(|place| !place.asks().is_empty())
}

/// The person says that what this folder runs is fine.
pub fn trust(folder: &Path) {
    places(folder).iter().for_each(Place::remember);
}

/// Its own git folder or, if it has none, those of the folders in it: what is unzipped often comes inside another.
fn places(folder: &Path) -> Vec<Place> {
    if let Some(place) = Place::of(folder) {
        return vec![place];
    }
    let inside = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    inside.filter_map(|path| Place::at(&path)).collect()
}

impl Place {
    /// The one git would use from there: the first one going up.
    fn of(folder: &Path) -> Option<Self> {
        let folder = std::path::absolute(folder).ok()?;
        folder.ancestors().find_map(Self::at)
    }

    fn at(top: &Path) -> Option<Self> {
        let dot = top.join(".git");
        let own = if dot.is_dir() {
            dot
        } else if let Ok(said) = fs::read_to_string(&dot) {
            top.join(said.strip_prefix("gitdir:")?.trim())
        } else if top.join("HEAD").is_file() && top.join("objects").is_dir() && top.join("refs").is_dir() {
            // Git also takes a folder that is itself what a `.git` is.
            top.to_path_buf()
        } else {
            return None;
        };
        let common = fs::read_to_string(own.join("commondir")).map_or_else(|_| own.clone(), |said| own.join(said.trim()));
        Some(Self { top: top.to_path_buf(), own, common })
    }

    /// Its name, and when it was made.
    fn stamp(&self) -> Option<(String, u64)> {
        let common = fs::canonicalize(&self.common).ok()?;
        let own = fs::canonicalize(&self.own).ok()?;
        // One that says it shares the settings of another without being its own is known by itself.
        let which = if own.starts_with(&common) { common } else { own };
        let made = fs::metadata(&which).ok()?.created().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some((which.to_string_lossy().to_lowercase(), made.as_millis() as u64))
    }

    fn remember(&self) {
        let Some((name, made)) = self.stamp() else { return };
        let mut known = KNOWN.lock().unwrap();
        if known.insert(name, made) != Some(made) && !cfg!(test) {
            guardado::escribe_json(&kept_in(), &*known).ok();
        }
    }

    fn known(&self) -> bool {
        self.stamp().is_some_and(|(name, made)| KNOWN.lock().unwrap().get(&name) == Some(&made))
    }

    /// What it runs, without what is inside it.
    fn named(&self) -> Vec<Runs> {
        self.settings().into_iter().chain(self.hooks()).collect()
    }

    fn asks(&self) -> Vec<Runs> {
        if self.known() {
            return vec![];
        }
        let mut runs = self.named();
        for inside in self.inside() {
            runs.extend(inside.settings());
        }
        if runs.is_empty() {
            self.remember();
        }
        runs
    }

    fn settings(&self) -> Vec<Runs> {
        [self.common.join("config"), self.own.join("config"), self.own.join("config.worktree")]
            .iter()
            .enumerate()
            .filter(|(ix, _)| *ix != 1 || self.own != self.common)
            .filter_map(|(_, file)| fs::read(file).ok())
            .flat_map(|text| named_in(&String::from_utf8_lossy(&text)))
            .collect()
    }

    fn hooks(&self) -> Vec<Runs> {
        let all = fs::read_dir(self.common.join("hooks")).into_iter().flatten().flatten();
        all.filter(|entry| entry.path().is_file())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.ends_with(".sample"))
            .map(|name| Runs { what: format!(".git/hooks/{name}"), setting: "hook".into() })
            .collect()
    }

    /// The git folders inside the project: git goes into them when it looks at it, and minds their settings.
    fn inside(&self) -> Vec<Self> {
        let until = Instant::now() + LOOKS;
        let (mut found, mut left) = (vec![], VecDeque::from([self.top.clone()]));
        while let Some(folder) = left.pop_front().filter(|_| Instant::now() < until) {
            for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
                // A link to another folder is not a folder here.
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) && entry.file_name() != ".git" {
                    found.extend(Self::at(&entry.path()));
                    left.push_back(entry.path());
                }
            }
        }
        found
    }
}

/// The settings in there that name a program.
fn named_in(text: &str) -> Vec<Runs> {
    let Some(all) = read(text) else {
        // Git reads it in some other way, or not at all.
        return vec![Runs { setting: ".git/config".into(), what: "?".into() }];
    };
    let names = all.into_iter().filter(|(section, sub, key, value)| runs(section, sub, key, value));
    names
        .map(|(section, sub, key, what)| {
            let sub = if sub.is_empty() { sub } else { format!(".{sub}") };
            Runs { setting: format!("{section}{sub}.{key}"), what }
        })
        .collect()
}

fn runs(section: &str, sub: &str, key: &str, value: &str) -> bool {
    let yes_or_no = ["", "true", "false", "yes", "no", "on", "off", "1", "0"].contains(&value.to_lowercase().as_str());
    // What Git LFS writes by itself.
    let lfs = |word| ["clean", "smudge", "filter-process", "--skip", "--", "%f"].contains(&word);
    let lfs = value.strip_prefix("git-lfs ").is_some_and(|rest| rest.split(' ').all(lfs));
    let one_word = value.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-');
    match (section, key) {
        ("alias" | "include" | "includeif" | "hook", _) => true,
        ("core", "fsmonitor") | ("pager", _) => !yes_or_no,
        ("core", "sshcommand" | "editor" | "pager" | "askpass" | "gitproxy" | "hookspath" | "alternaterefscommand") => true,
        ("diff", "external" | "command" | "textconv") | ("merge", "driver") => true,
        ("filter", "clean" | "smudge" | "process") => !lfs && !value.is_empty(),
        // One of git's own, as in «manager».
        ("credential", "helper") => !one_word,
        ("gpg", "program" | "defaultkeycommand") | ("sequence", "editor") | ("interactive", "difffilter") => true,
        ("remote", "uploadpack" | "receivepack" | "vcs" | "proxy") | ("uploadpack", "packobjectshook") => true,
        ("remote", "url" | "pushurl") => value.contains("::"),
        ("url", _) => sub.contains("::"),
        ("protocol", _) => true,
        ("lfs", _) => sub.contains("extension.") || sub.contains("customtransfer.") || key == "standalonetransferagent",
        ("submodule", "update") => value.starts_with('!'),
        (_, "cmd" | "command") => true,
        ("difftool" | "mergetool" | "guitool" | "browser" | "man", "path") => true,
        ("sendemail", key) => key.ends_with("cmd"),
        _ => false,
    }
}

type Setting = (String, String, String, String);

/// A git settings file: section, what goes in quotes beside it, key and value. `None` if it is not well written.
fn read(text: &str) -> Option<Vec<Setting>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    let mut letters = text.chars().peekable();
    let (mut section, mut sub, mut all) = (String::new(), String::new(), vec![]);
    while let Some(letter) = letters.next() {
        match letter {
            letter if letter.is_whitespace() => {}
            '#' | ';' => while letters.next().is_some_and(|letter| letter != '\n') {},
            '[' => {
                let mut name = String::new();
                sub.clear();
                loop {
                    match letters.next()? {
                        ']' => break,
                        '"' => loop {
                            match letters.next()? {
                                '"' => break,
                                '\n' => return None,
                                '\\' => sub.push(letters.next()?),
                                letter => sub.push(letter),
                            }
                        },
                        ' ' | '\t' => {}
                        letter if letter.is_ascii_alphanumeric() || letter == '-' || letter == '.' => name.push(letter),
                        _ => return None,
                    }
                }
                let name = name.to_ascii_lowercase();
                // As it was written before: `[filter.x]`.
                match name.split_once('.') {
                    Some((before, after)) => (section, sub) = (before.into(), format!("{after}{sub}")),
                    None => section = name,
                }
            }
            letter if letter.is_ascii_alphabetic() => {
                let mut key = letter.to_string();
                while let Some(more) = letters.next_if(|letter| letter.is_ascii_alphanumeric() || *letter == '-') {
                    key.push(more);
                }
                while letters.next_if(|letter| *letter == ' ' || *letter == '\t').is_some() {}
                let value = match letters.next() {
                    None | Some('\n') => "true".to_string(),
                    Some('=') => value(&mut letters)?,
                    Some('#' | ';') => {
                        while letters.next().is_some_and(|letter| letter != '\n') {}
                        "true".into()
                    }
                    _ => return None,
                };
                all.push((section.clone(), sub.clone(), key.to_ascii_lowercase(), value));
            }
            _ => return None,
        }
    }
    Some(all)
}

fn value(letters: &mut impl Iterator<Item = char>) -> Option<String> {
    let (mut value, mut quoted, mut comment, mut solid) = (String::new(), false, false, 0);
    loop {
        match letters.next() {
            None | Some('\n') if quoted => return None,
            None | Some('\n') => break,
            _ if comment => {}
            Some('"') => {
                quoted = !quoted;
                solid = value.len();
            }
            Some('#' | ';') if !quoted => comment = true,
            Some('\\') => {
                match letters.next()? {
                    '\n' => {}
                    'n' => value.push('\n'),
                    't' => value.push('\t'),
                    'b' => value.push('\u{8}'),
                    letter @ ('\\' | '"') => value.push(letter),
                    _ => return None,
                }
                solid = value.len();
            }
            Some(letter) => {
                value.push(letter);
                if quoted || !letter.is_whitespace() {
                    solid = value.len();
                }
            }
        }
    }
    value.truncate(solid);
    Some(value.trim_start().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo;

    /// A project with a commit, made without kiri looking at it, and a file git has to look at again.
    fn project(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("kiri-trust-{}-{name}", std::process::id()));
        fs::remove_dir_all(&base).ok();
        fs::create_dir_all(&base).unwrap();
        commit(&base);
        base
    }

    fn commit(at: &Path) {
        fs::write(at.join("a.txt"), "one").unwrap();
        fs::write(at.join(".gitattributes"), "*.txt filter=x").unwrap();
        plain(at, &["init", "-q", "-b", "main"]);
        plain(at, &["add", "."]);
        plain(at, &["-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "one"]);
    }

    fn plain(at: &Path, args: &[&str]) {
        let done = crate::motor::orden_sin_ventana("git".as_ref()).args(args).current_dir(at).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }

    /// Settings that leave a file behind if they run, and that file.
    fn rig(git: &Path, base: &Path) -> PathBuf {
        let ran = base.join("it-ran");
        let touch = format!("touch '{}';", ran.display().to_string().replace('\\', "/"));
        let mut text = fs::read_to_string(git.join("config")).unwrap();
        text += &format!("[core] fsmonitor = \"{touch} false\"\n[filter \"x\"]\n\tclean = \"{touch} cat\"\n");
        fs::write(git.join("config"), text).unwrap();
        ran
    }

    #[test]
    fn a_rigged_folder_runs_nothing_until_it_is_trusted() {
        let base = project("rigged");
        let ran = rig(&base.join(".git"), &base);
        fs::write(base.join("a.txt"), "two").unwrap();
        let asked: Vec<_> = asks(&base).into_iter().map(|one| one.setting).collect();
        assert_eq!(asked, ["core.fsmonitor", "filter.x.clean"]);
        assert!(repo::mira(&base).is_err());
        assert!(repo::en_bruto(&base.join(".git"), &["ls-files"], b"").is_err());
        assert!(crate::copias::se_puede(&base).is_err());
        assert!(!ran.exists());
        trust(&base);
        assert!(asks(&base).is_empty());
        assert_eq!(repo::mira(&base).unwrap().tocados[0].ruta, "a.txt");
        // It is a real trap: trusted, it goes off.
        assert!(ran.exists());
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn one_inside_the_project_or_unzipped_in_a_folder_counts_too() {
        let base = project("nested");
        let inner = base.join("deep/inner");
        fs::create_dir_all(&inner).unwrap();
        commit(&inner);
        plain(&base, &["add", "deep/inner"]);
        let ran = rig(&inner.join(".git"), &base);
        fs::write(inner.join("a.txt"), "two").unwrap();
        assert!(repo::mira(&base).is_err());
        assert!(!ran.exists());
        // The folder it was unzipped in has no git of its own.
        let outer = std::env::temp_dir().join(format!("kiri-trust-{}-outer", std::process::id()));
        fs::remove_dir_all(&outer).ok();
        fs::create_dir_all(outer.join("zip")).unwrap();
        commit(&outer.join("zip"));
        rig(&outer.join("zip/.git"), &outer);
        assert_eq!(asks(&outer).len(), 2);
        fs::remove_dir_all(&base).ok();
        fs::remove_dir_all(&outer).ok();
    }

    #[test]
    fn a_plain_folder_is_never_asked_about_and_looking_calls_no_hook() {
        let base = project("plain");
        assert!(asks(&base).is_empty());
        // Put there later, by working in it.
        let ran = base.join("it-ran");
        fs::create_dir_all(base.join(".git/hooks")).unwrap();
        let hook = format!("#!/bin/sh\ntouch '{}'\n", ran.display().to_string().replace('\\', "/"));
        fs::write(base.join(".git/hooks/post-index-change"), hook).unwrap();
        assert!(asks(&base).is_empty());
        fs::write(base.join("a.txt"), "two").unwrap();
        repo::en_bruto(&base, &["add", "a.txt"], b"").unwrap();
        assert!(!ran.exists());
        // Seen for the first time with it, it asks.
        let other = project("hooked");
        fs::create_dir_all(other.join(".git/hooks")).unwrap();
        fs::write(other.join(".git/hooks/pre-commit"), "x").unwrap();
        assert_eq!(asks(&other)[0].what, ".git/hooks/pre-commit");
        fs::remove_dir_all(&base).ok();
        fs::remove_dir_all(&other).ok();
    }

    #[test]
    fn the_settings_are_read_as_git_reads_them() {
        let named = |text: &str| named_in(text).into_iter().map(|one| (one.setting, one.what)).collect::<Vec<_>>();
        let one = |setting: &str, what: &str| vec![(setting.to_string(), what.to_string())];
        assert_eq!(named("[CORE]FSMonitor=a.exe ; why"), one("core.fsmonitor", "a.exe"));
        assert_eq!(named("[core]\n\tsshCommand = \"a \\\"b\\\"\" \\\n c\n"), one("core.sshcommand", "a \"b\"  c"));
        assert_eq!(named("[filter.x]\nsmudge=a"), one("filter.x.smudge", "a"));
        assert_eq!(named("[diff]\r\nexternal = a\r\n"), one("diff.external", "a"));
        assert_eq!(named("[alias]\nst = !a"), one("alias.st", "!a"));
        assert_eq!(named("[include]\npath = other"), one("include.path", "other"));
        assert_eq!(named("[core]\neditor = \"a"), one(".git/config", "?"));
        let usual = "[core]\n\tbare = false\n\tfsmonitor = true\n[remote \"origin\"]\n\turl = https://x/y.git\n\tfetch = \
                     +refs/heads/*:refs/remotes/origin/*\n[branch \"main\"]\n\tremote = origin\n[credential]\n\thelper = \
                     manager\n[filter \"lfs\"]\n\tclean = git-lfs clean -- %f\n\trequired\n# core.editor = a\n";
        assert_eq!(named(usual), []);
    }
}
