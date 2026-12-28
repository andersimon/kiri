//! The texts people see come from `locales/`, one file per language. English is the default and what shows when a text is
//! missing. Screens that have not moved there yet still have their Spanish in the code.

use std::borrow::Cow;

use rust_i18n::t;

/// What Lup speaks for now, whatever Windows' language is.
pub const DEFAULT: &str = "en";

/// For the screens that have not moved yet: they put their own Spanish sentences around these words.
pub const SPANISH: &str = "es";

/// The language in use.
pub fn current() -> String {
    rust_i18n::locale().to_string()
}

/// "a", "a and b" or "a, b and c".
pub fn and(items: &[String], locale: &str) -> Cow<'static, str> {
    let Some((last, others)) = items.split_last() else { return "".into() };
    if others.is_empty() {
        return last.clone().into();
    }
    t!("list.and", locale = locale, first = others.join(", "), last = last)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    fn texts(locale: &str) -> BTreeMap<String, String> {
        let all = crate::_RUST_I18N_BACKEND.messages_for_locale(locale).expect("that language has a file");
        all.into_iter().map(|(key, text)| (key.into_owned(), text.into_owned())).filter(|(key, _)| key != "_version").collect()
    }

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split("%{").skip(1).filter_map(|piece| piece.split_once('}').map(|(name, _)| name)).collect()
    }

    #[test]
    fn every_key_is_in_both_languages_with_the_same_placeholders() {
        let (english, spanish) = (texts(DEFAULT), texts(SPANISH));
        assert!(english.len() > 100);
        let only: Vec<&String> =
            english.keys().filter(|key| !spanish.contains_key(*key)).chain(spanish.keys().filter(|key| !english.contains_key(*key))).collect();
        assert!(only.is_empty(), "only in one file: {only:?}");
        for (key, text) in &english {
            assert!(!text.trim().is_empty() && !spanish[key].trim().is_empty(), "empty: {key}");
            assert_eq!(placeholders(text), placeholders(&spanish[key]), "{key}");
        }
    }

    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }

    /// Every text between quotes in the code, without comments or tests, and whether it is the key of a `t!`.
    fn literals(code: &str) -> Vec<(String, bool)> {
        let code = code.split("#[cfg(test)]\nmod ").next().unwrap_or(code);
        let letters: Vec<char> = code.chars().collect();
        let (mut found, mut at) = (vec![], 0);
        while at < letters.len() {
            match letters[at] {
                '/' if letters.get(at + 1) == Some(&'/') => {
                    while at < letters.len() && letters[at] != '\n' {
                        at += 1;
                    }
                }
                // A character, and not the name of a lifetime.
                '\'' if letters.get(at + 1) == Some(&'\\') => {
                    at += 2;
                    while at < letters.len() && letters[at] != '\'' {
                        at += 1;
                    }
                }
                '\'' if letters.get(at + 2) == Some(&'\'') => at += 2,
                '"' => {
                    let mut end = at;
                    while end > 0 && letters[end - 1].is_whitespace() {
                        end -= 1;
                    }
                    // `t!(` and not `format!(` or `assert!(`.
                    let before: String = letters[end.saturating_sub(4)..end].iter().collect();
                    let call = before.strip_suffix("t!(");
                    let is_key = call.is_some_and(|rest| !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
                    let mut text = String::new();
                    at += 1;
                    while at < letters.len() && letters[at] != '"' {
                        if letters[at] == '\\' {
                            at += 1;
                            // A line that goes on.
                            if letters[at] == '\n' {
                                while letters.get(at + 1).is_some_and(|next| next.is_whitespace()) {
                                    at += 1;
                                }
                                at += 1;
                                continue;
                            }
                        }
                        text.push(letters[at]);
                        at += 1;
                    }
                    found.push((text, is_key));
                }
                _ => {}
            }
            at += 1;
        }
        found
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap().replace("\r\n", "\n")
    }

    #[test]
    fn every_key_the_code_asks_for_exists() {
        let english = texts(DEFAULT);
        let mut files = vec![];
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut asked = 0;
        for file in files {
            for (key, is_key) in literals(&read(&file)) {
                if is_key {
                    asked += 1;
                    assert!(english.contains_key(&key), "{}: {key}", file.display());
                }
            }
        }
        assert!(asked > 100);
    }

    /// The files of the start screen, its lists, the top bar and the sidebar.
    const START_SCREEN: [&str; 15] = [
        "lanzador.rs",
        "lanzador",
        "selector.rs",
        "selector",
        "flows",
        "taller/barra.rs",
        "taller/lateral.rs",
        "taller/principio.rs",
        "taller/ayuda.rs",
        "gasto.rs",
        "gasto",
        "esfuerzo.rs",
        "ayuda/preparador.rs",
        "ayuda/tarjeta.rs",
        "ayuda/recado.rs",
    ];

    /// Texts in those files that are not translated, and why.
    const ALLOWED: [&str; 25] = [
        // What Claude says of its models: it is matched, not shown.
        "For complex work and everyday tasks",
        "For your toughest challenges",
        "Most efficient for simpler tasks",
        "Fastest for quick answers",
        // What Claude answers when it is not signed in: it is matched too.
        "Not logged in",
        // Names of models, programs and keys on the keyboard: the same in every language.
        "Opus 5.6",
        "Sonnet 5.6",
        "PowerShell",
        "GitHub Copilot",
        "OpenCode",
        "Ctrl K",
        "Ctrl W",
        "Ctrl B",
        "Ctrl N",
        "Ctrl +",
        "Ctrl −",
        "Alt {}",
        // Names for the code, not for people.
        "Lanzador",
        "Input",
        "Option::is_none",
        "Vec::is_empty",
        "Esc",
        // Matched against what is saved or said elsewhere, not shown: two plan limits and the end of a provider's name.
        "Semana",
        "Mes",
        ", en tu ordenador",
    ];

    /// Whether it reads like something written for a person: several words, a capital first or a Spanish letter. One word
    /// in lowercase with no accent would slip through.
    fn looks_visible(text: &str) -> bool {
        let mut plain = String::new();
        let mut braces = 0;
        for letter in text.chars() {
            match letter {
                '{' => braces += 1,
                '}' => braces -= 1,
                _ if braces == 0 => plain.push(letter),
                _ => {}
            }
        }
        let words = plain.split_whitespace().filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() > 1).count();
        words > 1
            // A capital first, but not a lone letter: that is a key on the keyboard.
            || plain.trim_start().chars().next().is_some_and(char::is_uppercase) && plain.trim().chars().count() > 1
            || plain.chars().any(|letter| "áéíóúñ¿¡«»".contains(letter))
    }

    #[test]
    fn the_start_screen_has_no_text_left_in_the_code() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        for name in START_SCREEN {
            let path = src.join(name);
            if path.is_dir() {
                sources(&path, &mut files);
            } else {
                files.push(path);
            }
        }
        let mut left = vec![];
        for file in &files {
            for (text, is_key) in literals(&read(file)) {
                if !is_key && looks_visible(&text) && !ALLOWED.contains(&text.as_str()) {
                    left.push(format!("{}: {text}", file.strip_prefix(&src).unwrap().display()));
                }
            }
        }
        assert!(left.is_empty(), "move these to locales/:\n{}", left.join("\n"));
    }
}
