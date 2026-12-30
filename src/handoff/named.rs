//! The folders and files a goal names by their full path: what `/away` may change besides the project. Some are never
//! taken, however they are named: a whole drive, the person's own folder, those of Windows and of keys, and any folder
//! that has one of those in it. Nor one the goal says is not to be touched (`forbidden`).

use std::ops::Range;
use std::path::{Path, PathBuf};

mod forbidden;

use super::folded;
use crate::lock::away::Secrets;
use crate::lock::parts;

/// The full Windows paths that goal names, without those nothing may be allowed for. They need not be there yet.
pub fn named_in(goal: &str) -> Vec<PathBuf> {
    let home = crate::ias::casa().unwrap_or_default();
    let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    named_with(goal, &Never::of(&home, variable))
}

/// What is never taken.
pub(crate) struct Never {
    /// Not these, nor what has them in it.
    themselves: Vec<String>,
    /// Nor these, nor anything in them.
    wholly: Vec<String>,
    /// Where the folders of the people of this computer are: none of them is taken whole.
    people: Option<String>,
}

/// A path as two of them are compared.
fn key(path: &Path) -> String {
    let path = path.to_string_lossy();
    folded(path.strip_prefix(r"\\?\").unwrap_or(&path)).trim_end_matches('/').to_string()
}

fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Never {
    pub(crate) fn of(home: &Path, variable: impl Fn(&str) -> Option<PathBuf>) -> Self {
        let or = |name: &str, usual: &str| variable(name).unwrap_or_else(|| usual.into());
        let under_home = |folder: &str| variable(folder).unwrap_or_else(|| home.join(folder));
        let appdata = home.join("AppData");
        let mut themselves = vec![home.to_path_buf(), appdata.clone()];
        themselves.extend(["Roaming", "Local", "LocalLow"].map(|folder| appdata.join(folder)));
        themselves.extend([under_home("APPDATA"), under_home("LOCALAPPDATA")]);
        let mut wholly = vec![
            variable("SystemRoot").unwrap_or_else(|| or("windir", r"C:\Windows")),
            or("ProgramFiles", r"C:\Program Files"),
            or("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            or("ProgramW6432", r"C:\Program Files"),
            or("ProgramData", r"C:\ProgramData"),
        ];
        let secrets = Secrets::of(home, variable);
        wholly.extend(secrets.folders.into_iter().chain(secrets.files));
        let people = home.parent().filter(|folder| folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Users")));
        let keys = |all: Vec<PathBuf>| all.iter().map(|path| key(path)).filter(|path| !path.is_empty()).collect();
        Self { themselves: keys(themselves), wholly: keys(wholly), people: people.map(key) }
    }

    /// Whether what starts there, written with no quotes, is one of those that have a space in them.
    fn begins(&self, written: &str) -> bool {
        let written = key(Path::new(written));
        let ends = |rest: &str| rest.chars().next().is_none_or(|c| !c.is_alphanumeric());
        let mut all = self.themselves.iter().chain(&self.wholly);
        all.any(|one| one.contains(' ') && written.strip_prefix(one.as_str()).is_some_and(ends))
    }

    pub(crate) fn forbids(&self, path: &Path) -> bool {
        let drive = path.parent().is_none();
        let path = key(path);
        let holds = self.themselves.iter().chain(&self.wholly).any(|one| within(one, &path));
        let in_one = self.wholly.iter().any(|one| within(&path, one));
        let someones = self.people.as_ref().is_some_and(|people| {
            path.strip_prefix(people.as_str()).and_then(|rest| rest.strip_prefix('/')).is_some_and(|rest| !rest.contains('/'))
        });
        drive || path.ends_with(':') || holds || in_one || someones
    }
}

/// The quotes a path may be written between, each with the one that closes it.
const QUOTES: [(char, char); 5] = [('"', '"'), ('\'', '\''), ('`', '`'), ('\u{201c}', '\u{201d}'), ('\u{ab}', '\u{bb}')];

/// Whether a full path starts there: `C:\`, `C:/` or, as Git Bash writes it, `/c/`.
fn starts(text: &[char], at: usize) -> bool {
    let is = |ix: usize, test: fn(char) -> bool| text.get(at + ix).copied().is_some_and(test);
    let letter = |ix: usize| is(ix, |c| c.is_ascii_alphabetic());
    let slash = |ix: usize| is(ix, |c| c == '\\' || c == '/');
    letter(0) && is(1, |c| c == ':') && slash(2) || is(0, |c| c == '/') && letter(1) && is(2, |c| c == '/')
}

/// Whether it ends going up a folder: those dots are part of it.
fn climbs(path: &str) -> bool {
    path.ends_with("\\..") || path.ends_with("/..")
}

/// Without the punctuation of the sentence after it. A bracket that the name itself opened stays.
fn without_punctuation(mut path: &str) -> &str {
    while let Some(last) = path.chars().next_back().filter(|_| !climbs(path)) {
        let opened = |open: char| path.matches(open).count() >= path.matches(last).count();
        let drops = match last {
            ')' => !opened('('),
            ']' => !opened('['),
            '}' => !opened('{'),
            _ => ".,;:!?'\u{2026}".contains(last),
        };
        if !drops {
            break;
        }
        path = &path[..path.len() - last.len_utf8()];
    }
    path
}

pub(crate) fn named_with(goal: &str, never: &Never) -> Vec<PathBuf> {
    let text: Vec<char> = goal.chars().collect();
    // Each mention of a path, and where it is in the goal.
    let mut mentions: Vec<(PathBuf, Range<usize>)> = vec![];
    let mut at = 0;
    while at < text.len() {
        // In the middle of a word it is part of something else, as the address of a page.
        let before = at.checked_sub(1).map(|ix| text[ix]);
        let opens = |c: char| c.is_whitespace() || "([{<=,;*".contains(c) || QUOTES.iter().any(|quote| quote.0 == c);
        if !before.is_none_or(opens) || !starts(&text, at) {
            at += 1;
            continue;
        }
        let closing = before.and_then(|open| QUOTES.iter().find(|quote| quote.0 == open)).map(|quote| quote.1);
        let line = text[at..].iter().position(|c| *c == '\n').map_or(text.len(), |ix| at + ix);
        let quoted = closing.and_then(|closing| text[at..line].iter().position(|c| *c == closing).map(|ix| at + ix));
        let end = quoted.unwrap_or_else(|| {
            let stops = |c: &char| c.is_whitespace() || "\"<>|*?`\u{201d}\u{bb}".contains(*c);
            text[at..].iter().position(stops).map_or(text.len(), |ix| at + ix)
        });
        let written: String = text[at..end].iter().collect();
        let at_start = at;
        // A wildcard stands for several, and is no path.
        let wild = quoted.is_none() && text.get(end).is_some_and(|c| matches!(c, '*' | '?')) && written.ends_with(['\\', '/']);
        at = end.max(at + 1);
        // Between quotes all of it is the path, but for what Windows would drop at the end.
        let path = match quoted {
            Some(_) if !climbs(&written) => written.trim_end_matches([' ', '.']),
            Some(_) => &written,
            None => without_punctuation(&written),
        };
        // With no quotes, what follows a space may be more of the same name: cut there it would be another folder.
        let next: String = text[end..].iter().skip_while(|c| **c == ' ').take_while(|c| !c.is_whitespace()).collect();
        let next: Vec<char> = next.chars().collect();
        let more = |slash: char| path.contains(slash) && next.contains(&slash) && !starts(&next, 0);
        let spaced = quoted.is_none()
            && text.get(end) == Some(&' ')
            && path.len() == written.len()
            && !path.ends_with(['\\', '/'])
            && (more('\\') || more('/'));
        // `C:\Program Files` with no quotes is not the folder `C:\Program`.
        let cut = quoted.is_none() && never.begins(&text[at_start..line].iter().collect::<String>());
        if wild || spaced || cut {
            continue;
        }
        let Some((drive, names)) = parts(path, "") else { continue };
        // With its quotes, if it has them: what is left of the goal is what is said of it.
        let span = match quoted {
            Some(end) => at_start - 1..end + 1,
            None => at_start..at_start + path.chars().count(),
        };
        mentions.push((PathBuf::from(format!("{drive}:\\{}", names.join("\\"))), span));
    }
    let spans: Vec<Range<usize>> = mentions.iter().map(|(_, span)| span.clone()).collect();
    let out = forbidden::left_out(&text, &spans);
    // Named both ways it does not count.
    let left: Vec<String> = mentions.iter().zip(&out).filter(|(_, out)| **out).map(|((path, _), _)| key(path)).collect();
    let mut found: Vec<PathBuf> = vec![];
    for (path, _) in mentions {
        let key_of_it = key(&path);
        if !left.contains(&key_of_it) && !never.forbids(&path) && !found.iter().any(|one| key(one) == key_of_it) {
            found.push(path);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Never, named_in, named_with};

    /// A computer of its own: nothing of it is looked at on the disk.
    fn never() -> Never {
        Never::of(Path::new(r"C:\Users\ana"), |name| match name {
            "SystemRoot" => Some(r"C:\Windows".into()),
            "ProgramFiles" => Some(r"C:\Program Files".into()),
            "ProgramFiles(x86)" => Some(r"C:\Program Files (x86)".into()),
            "ProgramData" => Some(r"C:\ProgramData".into()),
            _ => None,
        })
    }

    fn named(goal: &str) -> Vec<String> {
        named_with(goal, &never()).iter().map(|path| path.display().to_string()).collect()
    }

    #[test]
    fn full_paths_are_taken_however_they_are_written() {
        for (goal, found) in [
            (r"Fix F:\dev\studio-app today", vec![r"F:\dev\studio-app"]),
            ("Fix F:/dev/studio-app/", vec![r"F:\dev\studio-app"]),
            (r"Work in D:\shop, then stop.", vec![r"D:\shop"]),
            (r"Work in D:\shop.", vec![r"D:\shop"]),
            (r"Is it D:\shop? Or (D:\other)!", vec![r"D:\shop", r"D:\other"]),
            (r"Its file is D:\shop\menu.md; change it:", vec![r"D:\shop\menu.md"]),
            (r#"In "D:\My Games\save slots" please"#, vec![r"D:\My Games\save slots"]),
            (r"In 'D:\My Games\a' please", vec![r"D:\My Games\a"]),
            ("In `D:\\My Games\\a b`, please", vec![r"D:\My Games\a b"]),
            ("**D:\\shop** and <D:\\web>", vec![r"D:\shop", r"D:\web"]),
            ("In “D:\\My Games” and «D:\\Más cosas»", vec![r"D:\My Games", r"D:\Más cosas"]),
            ("Look at /f/dev/x and /c/work/y.txt.", vec![r"F:\dev\x", r"C:\work\y.txt"]),
            ("Twice: D:\\shop and d:/SHOP", vec![r"D:\shop"]),
            ("path=D:\\shop\nD:\\web", vec![r"D:\shop", r"D:\web"]),
            (r"C:\Users\ana\code\lup and C:\Users\ana\AppData\Roaming\lup", vec![
                r"C:\Users\ana\code\lup",
                r"C:\Users\ana\AppData\Roaming\lup",
            ]),
            (r"D:\a\..\b", vec![r"D:\b"]),
            (r#"In "D:\Games (old)" and D:\v(2), now"#, vec![r"D:\Games (old)", r"D:\v(2)"]),
        ] {
            assert_eq!(named(goal), found, "{goal}");
        }
    }

    #[test]
    fn what_is_not_a_full_path_names_nothing() {
        for goal in [
            "",
            "Fix src/main.rs and ./web",
            "See https://example.com/a/b and http://c.example:80/d/e",
            "and/or, s/a/b/, the /s /q flags, /dev/null, /tmp/x",
            r"\\server\share\x",
            "The C: drive is full",
            r"%USERPROFILE%\code",
            "file:///d/x",
            r"D:\shop\*.txt",
        ] {
            assert_eq!(named(goal), Vec::<String>::new(), "{goal}");
        }
    }

    #[test]
    fn a_path_with_spaces_and_no_quotes_names_nothing() {
        // Cut at the space it would be another folder, and a wider one.
        for goal in [r"Open D:\My Games\save", r"Open D:\Work Files\2026\a.txt now", "Open D:/My Games/save"] {
            assert_eq!(named(goal), Vec::<String>::new(), "{goal}");
        }
        assert_eq!(named(r"Open D:\Work and C:\Users\ana\x"), [r"D:\Work", r"C:\Users\ana\x"]);
    }

    #[test]
    fn what_is_never_allowed_however_it_is_named() {
        for path in [
            r"C:\",
            "D:/",
            "/c/",
            r"C:\Users",
            r"C:\Users\ana",
            r"C:\Users\ANA\",
            r"C:\Users\someone-else",
            r"C:\Windows",
            r"C:\Windows\System32\drivers",
            r"C:\Program Files",
            r#""C:\Program Files\Git""#,
            r#""C:\Program Files (x86)""#,
            r"C:\ProgramData\x",
            r"C:\Users\ana\AppData",
            r"C:\Users\ana\AppData\Roaming",
            r"C:\Users\ana\AppData\Local",
            r"C:\Users\ana\.ssh",
            r"C:\Users\ana\.ssh\config",
            r"C:\Users\ana\.aws",
            r"C:\Users\ana\.gnupg",
            r"C:\Users\ana\.claude",
            r"C:\Users\ana\.codex",
            r"C:\Users\ana\.local\share\opencode",
            r"C:\Users\ana\.local",
            r#""C:\Users\ana\AppData\Roaming\GitHub CLI""#,
            r"C:\Users\ana\code\..",
        ] {
            assert_eq!(named(&format!("Change {path} now")), Vec::<String>::new(), "{path}");
        }
    }

    #[test]
    fn a_path_it_is_told_not_to_touch_is_not_opened() {
        for goal in [
            r"Do not touch `C:\work\legacy`.",
            r"Don't touch C:\work\legacy",
            "Don\u{2019}t touch C:\\work\\legacy",
            r"dont modify C:\work\legacy",
            r"Never change C:\work\legacy!",
            r"Change everything except C:\work\legacy",
            r"Port the shop without touching C:\work\legacy",
            r"C:\work\legacy is read-only.",
            r"C:\work\legacy is not to be changed.",
            r"C:\work\legacy must never be modified",
            r"C:\work\legacy (read only)",
            r"C:\work\legacy, which is read-only, has the old code",
            r"C:\work\legacy - leave it alone",
            r"C:\work\legacy: do not modify",
            r"Only read C:\work\legacy",
            r"Leave C:\work\legacy alone",
            r"Leave C:\work\legacy as is",
            r"Keep C:\work\legacy untouched",
            r"C:\work\legacy must stay untouched",
            r"Avoid C:\work\legacy",
            r"No toques C:\work\legacy",
            r"Hazlo sin tocar C:\work\legacy",
            r"Nunca cambies C:\work\legacy.",
            r"Todo excepto C:\work\legacy",
            r"Todo salvo C:\work\legacy",
            r"C:\work\legacy es de solo lectura",
            r"No modifiques C:\work\legacy",
            r"C:\work\legacy no se toca",
            "Do not touch\nC:\\work\\legacy",
            "please do not\ntouch C:\\work\\legacy",
        ] {
            assert_eq!(named(goal), Vec::<String>::new(), "{goal}");
        }
        for goal in [
            r"Do not touch C:\a or C:\b.",
            "Do not touch:\n- C:\\a\n- C:\\b",
            "Folders you must not change\n\n1. C:\\a\n2. C:\\b",
            "## Never edit\nC:\\a",
        ] {
            assert_eq!(named(goal), Vec::<String>::new(), "{goal}");
        }
        // Named both ways it does not count, in whichever order.
        for goal in [
            r"Copy from C:\a into C:\b. Never write to C:\a.",
            r"Never write to c:/A. Copy from C:\a into C:\b.",
        ] {
            assert_eq!(named(goal), [r"C:\b"], "{goal}");
        }
    }

    #[test]
    fn a_no_about_something_else_takes_no_folder_away() {
        for goal in [
            r"Work in C:\a and don't stop until it is done.",
            r"Fix C:\a so that it does not crash.",
            r"Work in C:\a and never push.",
            r"Don't stop until the tests in C:\a pass.",
            r"Work without asking in C:\a.",
            r"Never force push. Work in C:\a",
            r"Do not touch the database. Then fix C:\a.",
            "Work in C:\\a\nNever delete my notes",
            "Never delete my notes\nWork in C:\\a",
            r"No pares hasta que C:\a compile",
            r"Work in C:\a, but do not touch C:\b",
            r"Change C:\a, not C:\b",
            r"Work in C:\a. Do not touch C:\b.",
            r"Make no mistakes, e.g. none. Fix C:\a",
        ] {
            assert_eq!(named(goal), [r"C:\a"], "{goal}");
        }
        assert_eq!(named(r"Not only C:\a but also C:\b."), [r"C:\a", r"C:\b"]);
    }

    #[test]
    fn on_this_computer_a_folder_need_not_exist() {
        let temp = std::env::temp_dir().join("lup-named-not-there").join("new");
        assert_eq!(named_in(&format!("Make `{}` for it", temp.display())), [temp]);
        let home = std::env::var("USERPROFILE").unwrap();
        assert_eq!(named_in(&format!("Look in {home} and C:\\Windows")), Vec::<PathBuf>::new());
    }
}
