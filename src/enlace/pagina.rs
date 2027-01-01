//! La página que ve el móvil, entera dentro del programa: ni se lee del disco ni se pide a internet.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::i18n;

macro_rules! texto {
    ($tipo:literal, $ruta:literal) => {
        (concat!($tipo, "; charset=utf-8"), include_str!(concat!("../../recursos/", $ruta)).as_bytes())
    };
}

const JS: &str = "text/javascript; charset=utf-8";
const LETRA: &str = "font/ttf";

/// Texts the page shares with the rest of the app. Its own are the ones under `phone_page.`.
const SHARED: [&str; 20] = [
    "ago.now",
    "ago.yesterday",
    "card.answer",
    "card.looking",
    "card.more",
    "chat.agents.stop",
    "chat.box.write_to",
    "chat.earlier.see",
    "chat.thinking",
    "chat.thought",
    "chat.to_the_end",
    "comments.send",
    "mobile.retry",
    "panel.new_thread",
    "payment.per_use",
    "permission.deny",
    "phone.chat_gone",
    "start.begin",
    "status.waiting",
    "status.working",
];
/// The line of `texts.js` where its texts are written.
const NO_TEXTS: &str = "const TEXTS = {};";

/// What the page says, in that language. English fills in what the language misses.
fn texts(locale: &str) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    for language in [i18n::DEFAULT, locale] {
        for (key, text) in crate::_RUST_I18N_BACKEND.messages_for_locale(language).unwrap_or_default() {
            if key.starts_with("phone_page.") || SHARED.contains(&key.as_ref()) {
                all.insert(key.into_owned(), text.into_owned());
            }
        }
    }
    all
}

/// The page, with each `%{key}` replaced by its text. It goes written in, so that it also shows without scripts.
fn filled(html: &str, locale: &str) -> String {
    let safe = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let start = html.replace("%{lang}", locale);
    texts(locale).iter().fold(start, |page, (key, text)| page.replace(&format!("%{{{key}}}"), &safe(text)))
}

/// `texts.js` with the texts of that language, written as JSON.
fn script(code: &str, locale: &str) -> String {
    let json = serde_json::to_string(&texts(locale)).unwrap_or_else(|_| "{}".into());
    code.replace(NO_TEXTS, &format!("const TEXTS = {json};"))
}

/// El tipo y lo que hay. Solo lo que está en esta lista: una ruta no lleva nunca al disco.
pub fn de(ruta: &str) -> Option<(&'static str, Cow<'static, [u8]>)> {
    let (tipo, datos) = fixed(ruta)?;
    // The page and its texts go out in the language in use.
    let written = |write: fn(&str, &str) -> String| Cow::Owned(write(&String::from_utf8_lossy(datos), &i18n::current()).into_bytes());
    Some(match ruta {
        "/" => (tipo, written(filled)),
        "/texts.js" => (tipo, written(script)),
        _ => (tipo, Cow::Borrowed(datos)),
    })
}

/// What each route has inside the program.
fn fixed(ruta: &str) -> Option<(&'static str, &'static [u8])> {
    macro_rules! js {
        ($ruta:literal) => {
            (JS, include_str!(concat!("../../recursos/movil/", $ruta)).as_bytes())
        };
    }
    Some(match ruta {
        "/" => texto!("text/html", "movil/kiri.html"),
        "/kiri.css" => texto!("text/css", "movil/kiri.css"),
        "/kiri.js" => js!("kiri.js"),
        "/canal.js" => js!("canal.js"),
        "/cifrado.js" => js!("cifrado.js"),
        "/escrito.js" => js!("escrito.js"),
        "/pinta.js" => js!("pinta.js"),
        "/texts.js" => js!("texts.js"),
        "/noble-ciphers/aes.js" => js!("noble-ciphers/aes.js"),
        "/noble-ciphers/_polyval.js" => js!("noble-ciphers/_polyval.js"),
        "/noble-ciphers/_assert.js" => js!("noble-ciphers/_assert.js"),
        "/noble-ciphers/utils.js" => js!("noble-ciphers/utils.js"),
        "/noble-hashes/sha2.js" => js!("noble-hashes/sha2.js"),
        "/noble-hashes/_md.js" => js!("noble-hashes/_md.js"),
        "/noble-hashes/_u64.js" => js!("noble-hashes/_u64.js"),
        "/noble-hashes/hmac.js" => js!("noble-hashes/hmac.js"),
        "/noble-hashes/hkdf.js" => js!("noble-hashes/hkdf.js"),
        "/noble-hashes/utils.js" => js!("noble-hashes/utils.js"),
        // `icon.png` when there is one (`build.rs`): the type says which it is, whatever the name ends in.
        "/mark-night.svg" | "/mark-day.svg" => include!(concat!(env!("OUT_DIR"), "/phone_mark.rs")),
        "/letra.ttf" => (LETRA, include_bytes!("../../recursos/letras/WixMadeforText-normal-400.ttf")),
        "/letra-fuerte.ttf" => (LETRA, include_bytes!("../../recursos/letras/WixMadeforText-normal-600.ttf")),
        _ => return None,
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn todas() -> Vec<String> {
        let mut vistas = vec!["/".to_string()];
        let mut i = 0;
        while let Some(ruta) = vistas.get(i).cloned() {
            let (_, datos) = de(&ruta).unwrap_or_else(|| panic!("falta {ruta}"));
            let base = ruta.rsplit_once('/').unwrap().0.to_string();
            if let Ok(texto) = std::str::from_utf8(&datos).map(str::to_string)
                && !ruta.ends_with(".svg")
            {
                for (marca, cierra) in [("src=\"", '"'), ("href=\"", '"'), ("srcset=\"", '"'), ("url(\"", '"'), ("from '", '\''), ("from \"", '"')] {
                    for trozo in texto.split(marca).skip(1) {
                        let cual = trozo.split(cierra).next().unwrap();
                        let entera = match cual.strip_prefix("./") {
                            Some(de_al_lado) => format!("{base}/{de_al_lado}"),
                            None if cual.starts_with('/') => cual.to_string(),
                            None => continue,
                        };
                        if !vistas.contains(&entera) {
                            vistas.push(entera);
                        }
                    }
                }
            }
            i += 1;
        }
        vistas
    }

    #[test]
    fn no_le_falta_nada_de_lo_que_usa() {
        let todas = todas();
        for una in ["/kiri.js", "/kiri.css", "/canal.js", "/texts.js", "/noble-ciphers/aes.js", "/noble-hashes/hkdf.js", "/letra.ttf", "/mark-day.svg"] {
            assert!(todas.iter().any(|ruta| ruta == una), "{una} no se usa");
        }
    }

    #[test]
    fn no_pide_nada_a_internet_ni_escribe_html_a_mano() {
        for nuestra in ["/", "/kiri.css", "/kiri.js", "/canal.js", "/cifrado.js", "/escrito.js", "/pinta.js", "/texts.js"] {
            let (_, datos) = de(nuestra).unwrap();
            let texto = std::str::from_utf8(&datos).unwrap();
            for no in ["https://", "innerHTML", "outerHTML", "insertAdjacentHTML", "document.write", "eval(", "new Function", "onclick=", "style=\""] {
                assert!(!texto.contains(no), "{nuestra} lleva {no}");
            }
        }
    }

    /// Our own page files as they are inside the program.
    const OURS: [&str; 7] = ["/", "/kiri.js", "/canal.js", "/cifrado.js", "/escrito.js", "/pinta.js", "/texts.js"];

    fn source(route: &str) -> &'static str {
        std::str::from_utf8(fixed(route).unwrap().1).unwrap()
    }

    /// The keys a page file asks for: `%{key}` in the HTML and `t('key'` in the scripts.
    fn asked(route: &str) -> Vec<&'static str> {
        let code = source(route);
        let (mark, end) = if route == "/" { ("%{", '}') } else { ("t('", '\'') };
        let pieces = code.match_indices(mark).filter(|(at, _)| route == "/" || !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.'));
        pieces.filter_map(|(at, _)| code[at + mark.len()..].split(end).next()).filter(|key| *key != "lang").collect()
    }

    #[test]
    fn every_text_the_page_asks_for_is_in_both_languages() {
        let mut all = std::collections::BTreeSet::new();
        for route in OURS {
            all.extend(asked(route));
        }
        assert!(all.len() > 60, "{all:?}");
        for locale in [i18n::DEFAULT, i18n::SPANISH] {
            let raw: Vec<String> =
                crate::_RUST_I18N_BACKEND.messages_for_locale(locale).unwrap().into_iter().map(|(key, _)| key.into_owned()).collect();
            let served = texts(locale);
            for key in &all {
                assert!(raw.iter().any(|one| one == key) && served.contains_key(*key), "{locale}: {key}");
            }
            // And nothing travels that the page doesn't use.
            for key in served.keys() {
                assert!(all.contains(key.as_str()), "not used: {key}");
            }
        }
    }

    /// Every text between quotes in a script, without its comments or its patterns.
    fn literals(code: &str) -> Vec<String> {
        let letters: Vec<char> = code.chars().collect();
        let (mut found, mut at, mut before) = (vec![], 0, ' ');
        // For each `${` that is open inside a text with backticks, how many braces are open in it.
        let mut inside: Vec<usize> = vec![];
        while at < letters.len() {
            let (letter, next) = (letters[at], letters.get(at + 1).copied().unwrap_or(' '));
            let resumes = letter == '}' && inside.last() == Some(&0);
            if letter == '/' && next == '/' {
                while at < letters.len() && letters[at] != '\n' {
                    at += 1;
                }
            } else if letter == '/' && next == '*' {
                while at + 1 < letters.len() && !(letters[at] == '*' && letters[at + 1] == '/') {
                    at += 1;
                }
                at += 1;
            } else if letter == '/' && " (,=:[!&|?{};>".contains(before) {
                let mut class = false;
                at += 1;
                while at < letters.len() && (class || letters[at] != '/') {
                    match letters[at] {
                        '\\' => at += 1,
                        '[' => class = true,
                        ']' => class = false,
                        _ => {}
                    }
                    at += 1;
                }
                before = 'x';
            } else if matches!(letter, '\'' | '"' | '`') || resumes {
                let quote = if resumes { '`' } else { letter };
                if resumes {
                    inside.pop();
                }
                let mut text = String::new();
                at += 1;
                while at < letters.len() && letters[at] != quote {
                    if letters[at] == '\\' {
                        at += 1;
                    } else if quote == '`' && letters[at] == '$' && letters.get(at + 1) == Some(&'{') {
                        inside.push(0);
                        at += 1;
                        break;
                    }
                    text.push(letters[at]);
                    at += 1;
                }
                found.push(text);
                before = if letters.get(at) == Some(&'{') { '{' } else { 'x' };
            } else {
                if let Some(open) = inside.last_mut() {
                    match letter {
                        '{' => *open += 1,
                        '}' => *open -= 1,
                        _ => {}
                    }
                }
                if !letter.is_whitespace() {
                    before = letter;
                }
            }
            at += 1;
        }
        found
    }

    /// Reads like something for a person: a Spanish letter, two words, or a word with a capital first.
    fn looks_visible(text: &str) -> bool {
        let word = |one: &str| {
            let bare = one.trim_matches(|c: char| !c.is_alphabetic());
            bare.chars().count() > 1 && bare.chars().all(char::is_alphabetic)
        };
        let words: Vec<&str> = text.split_whitespace().filter(|one| word(one)).collect();
        let capital = text.split_whitespace().next().is_some_and(|first| word(first) && first.starts_with(char::is_uppercase));
        words.len() > 1 || capital || text.chars().any(|letter| "áéíóúñ¿¡«»".contains(letter))
    }

    #[test]
    fn no_text_is_left_written_in_the_page() {
        // Not to translate: the name of the program, class names, a selector, a media query, what a link opens with, a key,
        // a kind of phone and the words that derive the keys of the encryption, which can't change.
        const NOT_TEXTS: [&str; 11] = [
            "hueco no",
            "codigo dobla",
            "button, input",
            "(pointer: fine)",
            "noopener noreferrer",
            "Enter",
            "Android",
            "kiri",
            "kiri en el móvil ",
            "hacia kiri",
            "hacia el móvil",
        ];
        for route in OURS.into_iter().filter(|route| *route != "/") {
            let left: Vec<String> =
                literals(source(route)).into_iter().filter(|text| looks_visible(text) && !NOT_TEXTS.contains(&text.as_str())).collect();
            assert!(left.is_empty(), "{route}: move to locales/: {left:?}");
        }

        // In the HTML, what is between tags and what names things is a key, but for the name of the program.
        let html = source("/");
        let mut outside = String::new();
        for piece in html.split('<') {
            outside.push_str(piece.split_once('>').map_or(piece, |(_, after)| after));
            outside.push(' ');
        }
        let words = outside.split_whitespace().filter(|one| !one.starts_with("%{") && *one != "kiri");
        assert_eq!(words.collect::<Vec<_>>(), Vec::<&str>::new());
        for mark in [" aria-label=\"", " placeholder=\"", " title=\"", " alt=\""] {
            for value in html.split(mark).skip(1).filter_map(|after| after.split('"').next()) {
                assert!(value.is_empty() || value.starts_with("%{"), "{mark}{value}");
            }
        }
    }

    #[test]
    fn the_page_goes_out_in_the_language_in_use() {
        let html = filled(source("/"), i18n::DEFAULT);
        assert!(html.contains("<html lang=\"en\">") && html.contains("<noscript>You need JavaScript") && !html.contains("%{"), "{html}");
        assert!(filled(source("/"), i18n::SPANISH).contains("<noscript>Hace falta JavaScript"));
        let code = script(source("/texts.js"), i18n::DEFAULT);
        assert!(!code.contains(NO_TEXTS) && code.contains("\"phone_page.entering\":\"Connecting\""), "{code}");
        // Straight quotes inside a text stay inside it.
        assert!(code.contains("It's on \\\"Never ask\\\""), "{code}");
    }

    #[test]
    fn una_ruta_no_lleva_a_ningun_otro_sitio() {
        for ruta in ["", "/..", "/../Cargo.toml", "/noble-ciphers/../kiri.js", "/kiri.js?x", "//kiri.js", "/%2e%2e/", "/moviles.json", "C:/"] {
            assert!(de(ruta).is_none(), "{ruta}");
        }
    }

    #[test]
    fn lleva_el_cifrado_tal_y_como_salio_con_su_licencia() {
        // Las huellas de lo que hay en `@noble/ciphers` 1.0.0 y `@noble/hashes` 2.5.1. Si alguien los toca, se nota.
        for (ruta, huella) in HUELLAS {
            let (_, datos) = de(ruta).unwrap();
            assert_eq!(super::super::cifrado::sha256_en_hex(&datos), huella, "{ruta}");
        }
        for licencia in [include_str!("../../recursos/movil/noble-ciphers/LICENSE"), include_str!("../../recursos/movil/noble-hashes/LICENSE")] {
            assert!(licencia.starts_with("The MIT License") && licencia.contains("Paul Miller"));
        }
    }

    const HUELLAS: [(&str, &str); 10] = [
        ("/noble-ciphers/aes.js", "84e14d0ec4fcd8860f1da83a5961bccdf276e14efbc1033a29968cc680de79f9"),
        ("/noble-ciphers/_polyval.js", "b3e08bb1644aa2c8da0ce4b5cd402fc11e1bf1a11e1b28508a4c36e77eb5639d"),
        ("/noble-ciphers/_assert.js", "a6e384d18b8c9529a3794b9bcc708f3377c818b05ea333f2788d488b55cc8ed9"),
        ("/noble-ciphers/utils.js", "cb062ce2246db60f035dd72d05b3c42e326c224ad4dd3ea6ae27c21281a3762d"),
        ("/noble-hashes/sha2.js", "795faf0867cf58ba80587d2b0e717228c75522b45fed04859745e0e5dec69ee6"),
        ("/noble-hashes/_md.js", "42e514786ef8c7f68c07c9c421a3163541106fd1bec17b97ca3237335cce1807"),
        ("/noble-hashes/_u64.js", "7d77cd3ac53dff972d8b1287c179a704c073f1699c9b9ecb701bec6d37d29c04"),
        ("/noble-hashes/hmac.js", "45426a78e9df007643354b42d3b5be317751816e08123c096f90d91f703013b4"),
        ("/noble-hashes/hkdf.js", "de2273ee2b59094eaf00e25b6c24dcb31de1c52b9e1ccf089ef454f1953c397a"),
        ("/noble-hashes/utils.js", "5b3845842f4fb7c85cf33eb1071ed1d8db73a7405a72e17223c1d74b6e78f212"),
    ];
}
