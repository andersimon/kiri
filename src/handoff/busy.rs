//! What counts as busy while files are put back, and what stands in the way of putting them back.

use std::path::{Path, PathBuf};

use gpui_kit::{App, Global};

use super::folded;

/// The repositories whose files are being put back right now.
#[derive(Default)]
pub struct Restoring(Vec<PathBuf>);

impl Global for Restoring {}

impl Restoring {
    pub fn starts(root: &Path, cx: &mut App) {
        cx.default_global::<Self>().0.push(root.into());
    }

    pub fn ends(root: &Path, cx: &mut App) {
        let all = &mut cx.default_global::<Self>().0;
        if let Some(at) = all.iter().position(|one| one == root) {
            all.remove(at);
        }
    }

    pub fn any(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|all| !all.0.is_empty())
    }

    /// Whether files that work in that folder sees are going back.
    pub fn covers(folder: &Path, cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|all| all.0.iter().any(|root| reaches(root, folder)))
    }
}

/// Why the files cannot be put back at the moment of the yes.
#[derive(Debug, PartialEq)]
pub enum InTheWay {
    /// The chat no longer works where it did when the list was made.
    Moved,
    /// Another chat is at work in the same repository.
    Others,
}

fn compared(folder: &Path) -> String {
    folded(&folder.to_string_lossy()).trim_end_matches('/').to_string()
}

/// Whether work in that folder can change what is in that repository, or be changed by putting it back.
pub fn reaches(root: &Path, folder: &Path) -> bool {
    let holds = |outer: &str, inner: &str| {
        inner.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let (root, folder) = (compared(root), compared(folder));
    holds(&root, &folder) || holds(&folder, &root)
}

/// `others`: the folder of every other chat, and whether it is at a turn, in background work or with helpers.
pub fn in_the_way(seen: &Path, now: &Path, root: &Path, others: &[(PathBuf, bool)]) -> Option<InTheWay> {
    if compared(seen) != compared(now) {
        return Some(InTheWay::Moved);
    }
    let at_work = others.iter().any(|(folder, busy)| *busy && reaches(root, folder));
    at_work.then_some(InTheWay::Others)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{InTheWay, in_the_way, reaches};

    #[test]
    fn a_folder_inside_the_repository_or_around_it_is_reached() {
        let root = Path::new(r"C:\work\bakery");
        for folder in [r"C:\work\bakery", r"c:\Work\BAKERY\web", "C:/work/bakery/web", r"C:\work"] {
            assert!(reaches(root, Path::new(folder)), "{folder}");
        }
        for folder in [r"C:\work\bakery-copy", r"C:\work\other", r"D:\work\bakery"] {
            assert!(!reaches(root, Path::new(folder)), "{folder}");
        }
    }

    #[test]
    fn at_the_yes_the_chat_is_where_it_was_and_no_one_else_is_at_work_there() {
        let (root, project) = (Path::new(r"C:\bakery"), Path::new(r"C:\bakery\web"));
        let at = |now: &str, others: &[(&str, bool)]| {
            let others: Vec<(PathBuf, bool)> = others.iter().map(|(folder, busy)| (folder.into(), *busy)).collect();
            in_the_way(project, Path::new(now), root, &others)
        };
        assert_eq!(at(r"C:\bakery\web", &[]), None);
        assert_eq!(at(r"C:\Bakery\Web", &[(r"C:\bakery", false), (r"C:\elsewhere", true)]), None);
        assert_eq!(at(r"C:\copies\bakery-1", &[]), Some(InTheWay::Moved));
        assert_eq!(at(r"C:\bakery\web", &[(r"C:\bakery\api", true)]), Some(InTheWay::Others));
    }
}
