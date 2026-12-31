//! The folders and files a goal names: what `/away` may change besides the project, by their full path, and what it is
//! not to change. Some are never taken, however they are named: a whole drive, the person's own folder, those of
//! Windows and of keys, and any folder that has one of those in it. Nor one there is any doubt about (`forbidden`).

use std::ops::Range;
use std::path::{Path, PathBuf};

mod forbidden;

use super::folded;
use crate::lock::away::Secrets;
use crate::lock::parts;

/// The full Windows paths that goal names and opens: without those nothing may be allowed for, nor those there is any
/// doubt about. They need not be there yet.
pub fn named_in(goal: &str) -> Vec<PathBuf> {
    named_with(goal, &Never::here())
}

/// What that goal clearly says not to change, to be said: in `project` or anywhere else.
pub fn left_out_in(goal: &str, project: &Path) -> Vec<PathBuf> {
    read(goal, Some(project), &Never::here()).left_out
}

/// What it names outside `project` that is not opened only because there is some doubt, to be said.
pub fn doubted_in(goal: &str, project: &Path) -> Vec<PathBuf> {
    let mut doubted = read(goal, Some(project), &Never::here()).doubted;
    doubted.retain(|path| !within(&key(path), &key(project)));
    doubted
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
    /// On this computer.
    fn here() -> Self {
        let home = crate::ias::casa().unwrap_or_default();
        let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        Self::of(&home, variable)
    }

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

/// What a goal says of the paths it names.
#[derive(Debug, Default)]
pub(crate) struct Named {
    /// Those it names whole that may be opened.
    pub opens: Vec<PathBuf>,
    /// Those it clearly says are not to be changed, named whole or, with a project, by their names in it. Not the
    /// project nor what has it in it: closed, there would be nothing left to do.
    pub left_out: Vec<PathBuf>,
    /// Those named whole that are not opened only because there is some doubt.
    pub doubted: Vec<PathBuf>,
}

/// A path as the goal names it, and where it does, in letters.
struct Mention {
    path: PathBuf,
    span: Range<usize>,
    /// Not with a wildcard after it, which only counts to leave it out.
    opens: bool,
}

pub(crate) fn named_with(goal: &str, never: &Never) -> Vec<PathBuf> {
    read(goal, None, never).opens
}

pub(crate) fn read(goal: &str, project: Option<&Path>, never: &Never) -> Named {
    let text: Vec<char> = goal.chars().collect();
    let mut mentions = whole_paths(&text, never);
    if let Some(project) = project {
        let taken: Vec<Range<usize>> = mentions.iter().map(|one| one.span.clone()).collect();
        mentions.extend(by_their_names(&text, &taken, project));
        mentions.sort_by_key(|one| one.span.start);
    }
    let spans: Vec<Range<usize>> = mentions.iter().map(|one| one.span.clone()).collect();
    let said = forbidden::read(&text, &spans);
    // Named both ways it does not count.
    let marked = |marks: &[bool]| -> Vec<String> {
        mentions.iter().zip(marks).filter(|(_, mark)| **mark).map(|(one, _)| key(&one.path)).collect()
    };
    let (doubted, left_out) = (marked(&said.doubted), marked(&said.left_out));
    // Where it really is, as far as it is there.
    let resolved = |path: &Path| key(&std::fs::canonicalize(path).unwrap_or_else(|_| path.into()));
    let project = project.map(resolved);
    let mut named = Named::default();
    for Mention { path, opens, .. } in mentions {
        let key_of_it = key(&path);
        let new = |all: &[PathBuf]| !all.iter().any(|one| key(one) == key_of_it);
        if left_out.contains(&key_of_it) {
            let holds = project.as_ref().is_some_and(|project| within(project, &resolved(&path)));
            if !holds && new(&named.left_out) {
                named.left_out.push(path);
            }
        } else if opens && !never.forbids(&path) {
            let all = if doubted.contains(&key_of_it) { &mut named.doubted } else { &mut named.opens };
            if new(all) {
                all.push(path);
            }
        }
    }
    named
}

/// The full paths written in that text.
fn whole_paths(text: &[char], never: &Never) -> Vec<Mention> {
    let mut mentions: Vec<Mention> = vec![];
    let mut at = 0;
    while at < text.len() {
        // In the middle of a word it is part of something else, as the address of a page.
        let before = at.checked_sub(1).map(|ix| text[ix]);
        let opens = |c: char| c.is_whitespace() || "([{<=,;*".contains(c) || QUOTES.iter().any(|quote| quote.0 == c);
        if !before.is_none_or(opens) || !starts(text, at) {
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
        // A wildcard stands for several, and is no path: nothing is opened by it. All that a folder has is that folder,
        // to leave it out.
        let wild = quoted.is_none() && text.get(end).is_some_and(|c| matches!(c, '*' | '?')) && written.ends_with(['\\', '/']);
        let stars = text[end..].iter().take_while(|c| **c == '*').count();
        // Not `*.txt`: a full stop counts only with nothing stuck after it.
        let space = |ix: usize| text.get(ix).is_none_or(|c| c.is_whitespace());
        let stops = text.get(end + stars).is_some_and(|c| ".,;:)".contains(*c)) && space(end + stars + 1);
        let all_of_it = stars > 0 && (space(end + stars) || stops);
        at = end.max(at + 1);
        // Between quotes all of it is the path, but for what Windows would drop at the end.
        let path = match quoted {
            Some(_) if !climbs(&written) => written.trim_end_matches([' ', '.']),
            Some(_) => &written,
            None => without_punctuation(&written),
        };
        let starred = quoted.and_then(|_| path.strip_suffix("\\*").or_else(|| path.strip_suffix("/*")));
        let (path, opens) = (starred.unwrap_or(path), !wild && starred.is_none());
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
        if wild && !all_of_it || spaced || cut {
            continue;
        }
        let Some((drive, names)) = parts(path, "") else { continue };
        // With its quotes, if it has them: what is left of the goal is what is said of it.
        let span = match quoted {
            Some(end) => at_start - 1..end + 1,
            None => at_start..at_start + path.chars().count(),
        };
        mentions.push(Mention { path: PathBuf::from(format!("{drive}:\\{}", names.join("\\"))), span, opens });
    }
    mentions
}

/// What the goal writes by its name in the project and is there: `src/legacy`, `README.md`, or any name between quotes.
/// `taken`: where the full paths are.
fn by_their_names(text: &[char], taken: &[Range<usize>], project: &Path) -> Vec<Mention> {
    let Some(root) = project.to_str() else { return vec![] };
    let apart = |c: char| c.is_whitespace() || "\"'`<>|()[]{},;=:\u{201c}\u{201d}\u{ab}\u{bb}".contains(c);
    let mut mentions = vec![];
    let mut at = 0;
    while at < text.len() {
        // A quote opens only at the start of a word: not the one in `don't`.
        let opens = at.checked_sub(1).is_none_or(|ix| text[ix].is_whitespace() || "([{".contains(text[ix]));
        let closing = QUOTES.iter().find(|quote| opens && quote.0 == text[at]).map(|quote| quote.1);
        let quoted = closing.and_then(|closing| {
            let mut line = text[at + 1..].iter().take_while(|c| **c != '\n').enumerate();
            let closes = |(ix, c): (usize, &char)| {
                *c == closing && text.get(at + ix + 2).is_none_or(|next| !next.is_alphanumeric())
            };
            line.find(|one| closes(*one)).map(|(ix, _)| at + 1 + ix)
        });
        let (start, end, next) = match quoted {
            Some(close) => (at + 1, close, close + 1),
            None if apart(text[at]) => {
                at += 1;
                continue;
            }
            None => {
                let end = text[at..].iter().position(|c| apart(*c)).map_or(text.len(), |ix| at + ix);
                (at, end, end)
            }
        };
        let written: String = text[start..end].iter().collect();
        // Without the marks of Markdown, the punctuation and what says "all that is in it".
        let bare = written.trim_start_matches('*');
        let lead = written.len() - bare.len();
        let name = without_punctuation(bare).trim_end_matches(['*', '/', '\\']);
        let span = match quoted {
            Some(close) => at..close + 1,
            None => start + lead..start + lead + name.chars().count(),
        };
        at = next;
        let extension = name.rsplit(['/', '\\']).next().and_then(|last| last.rsplit_once('.')).map(|one| one.1);
        let kind = |end: &str| (1..=8).contains(&end.len()) && end.chars().all(char::is_alphanumeric);
        let a_file = extension.is_some_and(kind);
        let looks = quoted.is_some() || a_file || written.contains(['/', '\\']);
        let elsewhere = name.starts_with(['/', '\\', '~', '-']) || name.contains(':');
        let full = || taken.iter().any(|one| span.start < one.end && one.start < span.end);
        if !looks || name.is_empty() || elsewhere || full() {
            continue;
        }
        let Some((drive, names)) = parts(name, root) else { continue };
        let path = PathBuf::from(format!("{drive}:\\{}", names.join("\\")));
        let (its, project) = (key(&path), key(project));
        if its != project && within(&its, &project) && path.exists() {
            mentions.push(Mention { path, span, opens: false });
        }
    }
    mentions
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Never, named_in, named_with, read};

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
            ("Open /f/dev/x and /c/work/y.txt.", vec![r"F:\dev\x", r"C:\work\y.txt"]),
            ("Twice: D:\\shop and d:/SHOP", vec![r"D:\shop"]),
            ("path=D:\\shop\nD:\\web", vec![r"D:\shop", r"D:\web"]),
            (r"C:\Users\ana\code\kiri and C:\Users\ana\AppData\Roaming\kiri", vec![
                r"C:\Users\ana\code\kiri",
                r"C:\Users\ana\AppData\Roaming\kiri",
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
            r"Copy from C:\a into C:\b. Then tidy up. Never write to C:\a.",
            r"Never write to c:/A. Copy from C:\a into C:\b.",
        ] {
            assert_eq!(named(goal), [r"C:\b"], "{goal}");
        }
    }

    fn left_out(goal: &str) -> Vec<String> {
        read(goal, None, &never()).left_out.iter().map(|path| path.display().to_string()).collect()
    }

    #[test]
    fn what_is_clearly_not_to_be_changed_is_left_out() {
        let legacy = [r"C:\work\legacy"];
        for goal in [
            r"There is old code in C:\work\legacy. Do not touch it.",
            r"C:\work\legacy has the old shop; do not modify it",
            r"Look at C:\work\legacy for how it was done, but don't change it",
            "La versión vieja está en C:\\work\\legacy. No la toques.",
            r"C:\work\legacy has the old code, it must not be changed",
            r"Do not commit or change anything in C:\work\legacy",
            r"Never push or touch C:\work\legacy",
            r"C:\work\legacy, the old version of the shop, must not be changed",
            r"C:\work\legacy stays as it is",
            r"C:\work\legacy must remain unchanged",
            r"C:\work\legacy is frozen",
            r"C:\work\legacy is there as reference only",
            r"Only look at C:\work\legacy",
            r"Do not touch the old code in C:\work\legacy",
            r"Do not touch C:\work\legacy\*",
            r#"Do not touch "C:\work\legacy\*""#,
            r"Do not touch `C:\work\legacy`.",
            r"Don't touch C:\work\legacy",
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
            "## Never edit\nC:\\work\\legacy",
        ] {
            assert_eq!(left_out(goal), legacy, "{goal}");
        }
        for goal in [
            r"C:\a and C:\b must not be changed",
            r"C:\a and C:\b are read-only",
            r"Neither C:\a nor C:\b may be changed",
            r"Ni C:\a ni C:\b se tocan",
            r"Do not touch C:\a or C:\b.",
            r"Do not touch C:\a, C:\b.",
            r"C:\a and C:\b are the old ones. Do not touch them.",
            "Do not touch:\n- C:\\a\n- C:\\b",
            "Folders you must not change\n\n1. C:\\a\n2. C:\\b",
            "- C:\\a\n- C:\\b\n\nDo not touch them.",
        ] {
            assert_eq!(left_out(goal), [r"C:\a", r"C:\b"], "{goal}");
        }
        // Also when it is named to be worked on elsewhere.
        assert_eq!(left_out(r"Copy from C:\a into C:\b. Never write to C:\a."), [r"C:\a"]);
        for goal in [
            r"Work in C:\a, but do not touch C:\b",
            r"Change C:\a, not C:\b",
            r"Work in C:\a. Do not touch C:\b.",
            r"Do not touch C:\b, C:\a is where the bug is",
        ] {
            assert_eq!(left_out(goal), [r"C:\b"], "{goal}");
        }
    }

    #[test]
    fn a_no_about_something_else_closes_nothing() {
        for goal in [
            r"Fix C:\a. Do not commit.",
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
            r"Make no mistakes, e.g. none. Fix C:\a",
            r"Not only C:\a but also C:\b.",
            r"C:\a has no tests: add some",
            r"Fix C:\a so the tests don't hang",
            r"Without changing the API, fix C:\a",
            r"There are no tests for C:\a, write them",
            r"Fix C:\a. It does not compile.",
            r"Fix C:\a. Do not change it more than needed.",
            r"Rename the functions in C:\a but don't delete them.",
            r"Don't skip C:\a",
            r"Don't change anything except C:\a",
            r"Refactor C:\a without changing how it works",
            r"Refactor C:\a without changing anything",
            r"Make C:\a read-only when a user freezes it",
            r"Fix why C:\a is frozen",
            "Do not change the API:\n- C:\\a\n- C:\\b",
            r"Neither C:\a nor C:\b is tested",
            r"Port C:\a into C:\b. Do not touch it.",
            r"Do not touch C:\work\*.txt",
            // What is about the next path, a list that only follows, what only tells how things are, something in the
            // folder and not the folder, and what holds only for a while.
            "Do not touch the rest.\n- Fix C:\\a",
            "Don't change anything\n- Fix C:\\a",
            r"The sidebar does not change in C:\a",
            r"C:\a does not change.",
            r"There are no changes in C:\a, find out why",
            r"Make sure the output of C:\a is unchanged",
            r"Do not change C:\a unless it is needed",
            r"No toques C:\a hasta que pasen las pruebas",
        ] {
            assert_eq!(left_out(goal), Vec::<String>::new(), "{goal}");
        }
        // What is said runs into another path, or starts a list that is not of folders.
        for goal in [
            r"Look at C:\a and don't touch C:\b",
            "Do not touch C:\\b.\n- Fix C:\\a\n- Add tests",
        ] {
            assert_eq!(left_out(goal), [r"C:\b"], "{goal}");
        }
        for goal in [
            r"Avoid changing C:\a",
            r"Keep C:\a as it is",
            r"Use C:\a as reference only",
            r"Treat C:\a as read-only",
            r"Never touch C:\a and keep going until it is done",
            "Do not touch these\n- C:\\a",
        ] {
            assert_eq!(left_out(goal), [r"C:\a"], "{goal}");
        }
    }

    #[test]
    fn what_is_in_the_project_is_left_out_by_its_name_there() {
        let project = std::env::temp_dir().join(format!("kiri-named-{}", uuid::Uuid::new_v4())).join("shop");
        for file in ["src/legacy/old.rs", "src/lock/mod.rs", "src/main.rs", "docs/a.md", "README.md"] {
            let path = project.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "a").unwrap();
        }
        let closed = |goal: &str| -> Vec<String> {
            let inside = |path: &PathBuf| {
                let at = path.components().count() - project.components().count();
                let names: Vec<_> = path.components().rev().take(at).map(|one| one.as_os_str()).collect();
                names.iter().rev().map(|one| one.to_string_lossy()).collect::<Vec<_>>().join("/")
            };
            read(goal, Some(&project), &never()).left_out.iter().map(inside).collect()
        };
        for (goal, left) in [
            ("Do not touch src/legacy.", vec!["src/legacy"]),
            (r"Fix src\lock. Do not touch src\legacy\.", vec!["src/legacy"]),
            ("Don't touch `docs`", vec!["docs"]),
            ("Never change README.md", vec!["README.md"]),
            ("**Do not modify** src/legacy/**", vec!["src/legacy"]),
            ("Leave ./src/legacy alone", vec!["src/legacy"]),
            ("No toques src/legacy ni README.md", vec!["src/legacy", "README.md"]),
            ("Change everything except src/legacy, README.md and docs/", vec!["src/legacy", "README.md", "docs"]),
            ("There is old code in src/legacy. Do not touch it.", vec!["src/legacy"]),
            ("src/legacy and docs/ are read-only.", vec!["src/legacy", "docs"]),
            ("Neither src/legacy nor docs/ may be changed", vec!["src/legacy", "docs"]),
            // What is not there, or not in the project, has no name in it.
            ("Do not touch src/nowhere or ../shop", vec![]),
            ("Fix src\\lock. Do not commit.", vec![]),
            ("Don't stop until src/lock is done, and/or src/main.rs", vec![]),
        ] {
            assert_eq!(closed(goal), left, "{goal}");
        }
        // Not the project itself, nor what has it in it.
        let above = project.parent().unwrap();
        let goal = format!("Do not touch {} or {}.", project.display(), above.display());
        assert_eq!(closed(&goal), Vec::<String>::new());
        std::fs::remove_dir_all(above).unwrap();
    }

    #[test]
    fn a_folder_opens_only_with_no_doubt_about_it() {
        for goal in [
            r"There is old code in C:\work\legacy. Do not touch it.",
            "There is old code in C:\\work\\legacy.\n\nDo not touch it.",
            r"C:\work\legacy has the old shop; do not modify it",
            r"Look at C:\work\legacy for how it was done, but don't change it",
            "La versión vieja está en C:\\work\\legacy. No la toques.",
            r"C:\a and C:\b must not be changed",
            r"C:\a and C:\b are read-only",
            r"Neither C:\a nor C:\b may be changed",
            r"Ni C:\a ni C:\b se tocan",
            r"Do not commit or change anything in C:\work\legacy",
            r"Never push or touch C:\work\legacy",
            r"Never install anything in C:\work\legacy",
            r"C:\work\legacy, the old version of the shop, must not be changed",
            r"C:\work\legacy stays as it is",
            r"C:\work\legacy must remain unchanged",
            r"C:\work\legacy is frozen",
            r"C:\work\legacy is there as reference only",
            r"Only look at C:\work\legacy",
            "Do not touch these:\n\n- C:\\a\n- C:\\b",
            "- C:\\a\n- C:\\b\n\nLeave them as they are.",
        ] {
            assert_eq!(named(goal), Vec::<String>::new(), "{goal}");
        }
    }

    #[test]
    fn what_is_not_opened_for_a_doubt_is_told() {
        let doubted = |goal: &str| {
            let told = read(goal, None, &never()).doubted;
            told.iter().map(|path| path.display().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(doubted(r"Work in C:\a. Don't push."), [r"C:\a"]);
        // Not what is open, what is clearly left out, nor what is never taken.
        for goal in [r"Work in C:\a.", r"Do not touch C:\a.", r"Work in C:\Windows. Don't push."] {
            assert_eq!(doubted(goal), Vec::<String>::new(), "{goal}");
        }
    }

    #[test]
    fn on_this_computer_a_folder_need_not_exist() {
        let temp = std::env::temp_dir().join("kiri-named-not-there").join("new");
        assert_eq!(named_in(&format!("Make `{}` for it", temp.display())), [temp]);
        let home = std::env::var("USERPROFILE").unwrap();
        assert_eq!(named_in(&format!("Look in {home} and C:\\Windows")), Vec::<PathBuf>::new());
    }
}
