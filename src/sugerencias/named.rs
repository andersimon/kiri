//! The files named with «@» in a message: labels in the box, and standing out once sent. What is written underneath stays
//! as it was, `@src/oven.rs`, and that is what the AI gets.

use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InlineToken, InlineTokenContext, InputContent, InputToken};
use gpui_kit::component::{Icon, StyledExt as _};
use gpui_kit::*;

use crate::marcar::Resalte;
use crate::tema::Tintes;

/// What may come right after a name without being part of it.
const STOPS: &[char] = &['.', ',', ';', ':', ')', '!', '?'];

/// Each name that is finished, with its «@» and its quotes if it has them, and the path it says.
fn names(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut found: Vec<(Range<usize>, &str)> = vec![];
    for (at, _) in text.match_indices('@') {
        let inside = found.last().is_some_and(|(range, _)| at < range.end);
        let stuck = text[..at].chars().next_back().is_some_and(|before| !before.is_whitespace() && before != '(');
        if inside || stuck {
            continue;
        }
        let rest = &text[at + 1..];
        let (path, length) = match rest.strip_prefix('"') {
            Some(quoted) => match quoted.split_once('"') {
                Some((path, _)) if !path.contains('\n') => (path, path.len() + 3),
                _ => continue,
            },
            None => {
                let word = rest.split(char::is_whitespace).next().unwrap_or_default().trim_end_matches(STOPS);
                (word, word.len() + 1)
            }
        };
        if !path.is_empty() {
            found.push((at..at + length, path));
        }
    }
    found
}

/// The path without the lines, and the lines as they are said: `src/oven.rs#L4-9` is `src/oven.rs` and `4-9`.
fn lines_of(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once("#L") {
        Some((file, lines)) if lines.starts_with(|first: char| first.is_ascii_digit()) => (file, Some(lines)),
        _ => (path, None),
    }
}

/// Where a path takes to. One in another computer is not looked at: asking for it could freeze the window.
fn place(path: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let far = path.starts_with("//") || path.starts_with(r"\\");
    let path = Path::new(path);
    let whole = if path.is_absolute() { path.to_path_buf() } else { folder?.join(path) };
    (!far && whole.exists()).then_some(whole)
}

/// What is written, with a label on each file or folder there is. The last name, if the cursor is still at its end, may
/// be half typed: it waits, unless `whole` says that the text did not come letter by letter, or it was one already.
pub fn labelled(text: &SharedString, folder: Option<&Path>, whole: bool, before: &InputContent) -> InputContent {
    let found: Vec<_> = names(text)
        .into_iter()
        .filter(|(range, _)| range.end < text.len() || whole || before.tokens().iter().any(|old| old.range() == *range))
        .filter_map(|(range, path)| Some((range, lines_of(path).1, place(lines_of(path).0, folder)?)))
        .collect();
    let name = |place: &Path| place.file_name().unwrap_or(place.as_os_str()).to_string_lossy().into_owned();
    let mut content = InputContent::new(text.clone());
    for (range, lines, place) in &found {
        // Two files called the same are told apart by their folder.
        let twin = found.iter().any(|(_, _, other)| other != place && name(other) == name(place));
        let mut label = name(place);
        if let Some(parent) = place.parent().filter(|_| twin) {
            label = format!("{}/{label}", name(parent));
        }
        if let Some(lines) = lines {
            label = format!("{label}:{}", lines.replace('L', ""));
        }
        let token = InlineToken::new(place.to_string_lossy().into_owned(), text[range.clone()].to_string()).with_label(label);
        content = content.clone().with_token(range.clone(), token).unwrap_or(content);
    }
    content
}

/// The label as it is drawn in the box.
pub fn label(token: &InlineTokenContext) -> impl IntoElement + use<> {
    let folder = Path::new(token.token().id().as_ref()).is_dir();
    let icon = if folder { IconName::Folder } else { IconName::File };
    InputToken::new(token).icon(Icon::new(icon)).font_medium().cursor_pointer()
}

/// The names in a message already sent, to make them stand out. The file may be gone by now: it is not looked for, only
/// that it looks like one.
pub fn standing_out(text: &str, t: &Tintes) -> Vec<Resalte> {
    let style = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        background_color: Some(t.line_fill()),
        ..HighlightStyle::default()
    };
    names(text).into_iter().filter(|(_, path)| like_a_file(path)).map(|(range, _)| (range, style)).collect()
}

/// With something after a dot in its last part: `src/oven.rs`, and not `types/node`.
fn like_a_file(path: &str) -> bool {
    let last = lines_of(path).0.rsplit(['/', '\\']).next().unwrap_or_default();
    last.trim_start_matches('.').contains('.') || (last.starts_with('.') && last.len() > 1)
}

#[cfg(test)]
mod tests {
    use gpui_kit::SharedString;
    use gpui_kit::component::input::InputContent;

    use super::{labelled, like_a_file, names};
    use crate::repo::pruebas::Carpeta;

    #[test]
    fn a_name_ends_where_it_should_and_an_address_is_not_one() {
        let text = "look (@src/a.rs), @\"my notes/b c.md\" and @web. Mail ana@pan.es @";
        let found: Vec<_> = names(text).into_iter().map(|(range, path)| (&text[range], path)).collect();
        assert_eq!(found, [("@src/a.rs", "src/a.rs"), ("@\"my notes/b c.md\"", "my notes/b c.md"), ("@web", "web")]);
        assert!(["src/a.rs#L4-9", ".env", "my notes/b c.md"].into_iter().all(like_a_file));
        assert!(!["types/node", "web", "v1.2/next", "."].into_iter().any(like_a_file));
    }

    #[test]
    fn only_what_exists_gets_a_label_and_the_text_stays_the_same() {
        let folder = Carpeta::nueva("labels");
        for file in ["src/a.rs", "web/a.rs", "my notes.md"] {
            std::fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
            std::fs::write(folder.join(file), "").unwrap();
        }
        let look = |text: &str, whole: bool, before: &InputContent| {
            let content = labelled(&SharedString::from(text.to_string()), Some(&folder), whole, before);
            assert_eq!(content.text().as_ref(), text);
            content
        };
        let labels = |content: &InputContent| content.tokens().iter().map(|one| one.token().label().to_string()).collect::<Vec<_>>();
        let nothing = InputContent::new("");
        assert_eq!(labels(&look("fix @src/a.rs#L4-9 and @\"my notes.md\" not @types/node", false, &nothing)), ["a.rs:4-9", "my notes.md"]);
        assert_eq!(labels(&look("@src/a.rs or @web/a.rs ?", false, &nothing)), ["src/a.rs", "web/a.rs"]);
        // At the end it may be half typed, unless it came all at once or was already a label.
        assert!(labels(&look("fix @src", false, &nothing)).is_empty());
        assert_eq!(labels(&look("fix @src", true, &nothing)), ["src"]);
        let before = look("fix @src/a.rs ", false, &nothing);
        assert_eq!(labels(&look("fix @src/a.rs", false, &before)), ["a.rs"]);
    }
}
