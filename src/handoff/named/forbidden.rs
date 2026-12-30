//! Whether a goal says that a path it names is not to be touched: in its sentence before it, or right after it. In doubt it
//! is taken so: the chat says which folders can be changed, so one that was left out is seen.

use std::ops::Range;

/// A word that says no, in English and in Spanish.
const NO: [&str; 24] = [
    "not", "never", "no", "nunca", "jamás", "jamas", "except", "excepting", "excluding", "exclude", "without", "sin",
    "excepto", "salvo", "cannot", "avoid", "ignore", "skip", "dont", "doesnt", "cant", "wont", "mustnt", "shouldnt",
];

/// What, right after a word that says no, is about something else than the folder: "don't stop", "never push", "not only".
const ABOUT_SOMETHING_ELSE: [&str; 37] = [
    "stop", "stopping", "ask", "asking", "wait", "waiting", "worry", "forget", "crash", "fail", "failing", "push",
    "pushing", "force", "commit", "break", "breaking", "install", "finish", "pause", "give", "only", "just", "publish",
    "deploy", "merge", "solo", "sólo", "pares", "parar", "preguntes", "preguntar", "esperes", "esperar", "olvides",
    "falle", "publiques",
];

/// Words that may stand between the no and what it is about.
const BETWEEN: [&str; 4] = ["to", "ever", "a", "me"];

/// What says that something is to stay as it is, whole.
const AS_IT_IS: [&str; 17] = [
    "read-only", "readonly", "read only", "only read", "only reading", "just read", "leave alone", "leave it alone",
    "untouched", "intact", "intacto", "intacta", "off-limits", "off limits", "hands off", "solo lectura", "sólo lectura",
];

/// The same, for reading it and no more, in Spanish.
const ONLY_READ: [&str; 4] = ["solo leer", "sólo leer", "solo lee", "sólo lee"];

/// The words right after a path that are looked at, at most.
const RIGHT_AFTER: usize = 8;

#[derive(Debug)]
enum Token {
    /// In lowercase, and whether it was written so.
    Word(String, bool),
    /// A sign, and whether a space or the end follows it.
    Mark(char, bool),
    /// Which of the paths.
    Path(usize),
}

fn tokens(line: &[char], at: usize, paths: &[Range<usize>]) -> Vec<Token> {
    let mut out = vec![];
    let mut ix = 0;
    let letter = |ix: usize| line.get(ix).is_some_and(|c| c.is_alphanumeric());
    while ix < line.len() {
        if let Some(path) = paths.iter().position(|one| one.contains(&(at + ix))) {
            out.push(Token::Path(path));
            ix = paths[path].end.saturating_sub(at).max(ix + 1);
        } else if line[ix].is_alphanumeric() {
            let start = ix;
            // `don't` and `read-only` are one word.
            while letter(ix) || matches!(line.get(ix), Some('\'' | '\u{2019}' | '-')) && letter(ix + 1) {
                ix += 1;
            }
            let word: String = line[start..ix].iter().collect();
            out.push(Token::Word(word.to_lowercase().replace('\u{2019}', "'"), line[start].is_lowercase()));
        } else {
            if !line[ix].is_whitespace() {
                let ends = line.get(ix + 1).is_none_or(|next| next.is_whitespace());
                out.push(Token::Mark(line[ix], ends));
            }
            ix += 1;
        }
    }
    out
}

fn words(tokens: &[Token]) -> Vec<&str> {
    let word = |token| match token {
        &Token::Word(ref word, _) => Some(word.as_str()),
        _ => None,
    };
    tokens.iter().filter_map(word).collect()
}

/// Whether those words hold one of those phrases.
fn holds(words: &[&str], phrases: &[&str]) -> bool {
    let text = format!(" {} ", words.join(" "));
    phrases.iter().any(|phrase| text.contains(&format!(" {phrase} ")))
}

/// Where the first no that is about what is around it is.
fn says_no(words: &[&str]) -> Option<usize> {
    words.iter().enumerate().position(|(ix, word)| {
        let next = words[ix + 1..].iter().find(|next| !BETWEEN.contains(next));
        (NO.contains(word) || word.ends_with("n't")) && !next.is_some_and(|next| ABOUT_SOMETHING_ELSE.contains(next))
    })
}

fn says_not_to(words: &[&str]) -> bool {
    says_no(words).is_some() || holds(words, &AS_IT_IS) || holds(words, &ONLY_READ) || holds(words, &["other than"])
}

/// Whether the sentence ends with that sign: a full stop after one letter, or after `etc`, is an abbreviation.
fn ends_sentence(sentence: &[Token], sign: char, spaced: bool) -> bool {
    let short = |word: &str| word.chars().count() == 1 || matches!(word, "etc" | "ej" | "vs");
    let abbreviation = sign == '.' && matches!(sentence.last(), Some(Token::Word(word, _)) if short(word));
    spaced && matches!(sign, '.' | '!' | '?') && !abbreviation
}

/// What one sentence says of the paths in it.
fn judge(sentence: &[Token], out: &mut [bool]) {
    for (ix, token) in sentence.iter().enumerate() {
        let Token::Path(path) = token else { continue };
        let before = words(&sentence[..ix]);
        // Right after it: past what opens the remark, up to where it closes, turns to something else or meets a path.
        let opens = |token: &&Token| matches!(token, Token::Mark(',' | '(' | '[' | ':' | '-' | '\u{2014}' | '\u{2013}', _));
        let rest = &sentence[ix + 1..];
        let rest = &rest[rest.iter().take_while(opens).count()..];
        let ends = rest.iter().position(|token| match token {
            Token::Word(word, _) => matches!(word.as_str(), "but" | "pero"),
            _ => true,
        });
        let after = words(&rest[..ends.unwrap_or(rest.len()).min(RIGHT_AFTER)]);
        let into_another = matches!(ends.and_then(|ends| rest.get(ends)), Some(Token::Path(_)));
        // A no that runs into the next path is about that one, unless it is said of this one: "is not to be changed".
        let of_this = |at: usize| !into_another || after[at..].iter().any(|word| matches!(*word, "be" | "been"));
        let left = before.last() == Some(&"leave") && (after.first() == Some(&"alone") || holds(&after, &["as is"]));
        out[*path] |= says_not_to(&before)
            || left
            || holds(&after, &AS_IT_IS)
            || holds(&after, &ONLY_READ)
            || says_no(&after).is_some_and(of_this);
    }
}

/// For each of those paths, given by where they are in the text in letters and in order, whether what is said around it
/// leaves it out.
pub fn left_out(text: &[char], paths: &[Range<usize>]) -> Vec<bool> {
    let mut out = vec![false; paths.len()];
    let mut lines: Vec<Vec<Token>> = vec![];
    let mut at = 0;
    for line in text.split(|c| *c == '\n') {
        lines.push(tokens(line, at, paths));
        at += line.len() + 1;
    }
    // What a heading says goes for the list under it, and for the lines under a colon.
    let (mut heading, mut under) = (false, false);
    for line in &lines {
        let Some(first) = line.first() else {
            under = false;
            continue;
        };
        let numbered = matches!(first, Token::Word(word, _) if word.chars().all(|c| c.is_ascii_digit()))
            && matches!(line.get(1), Some(Token::Mark('.' | ')', _)));
        let item = matches!(first, Token::Mark('-' | '*' | '\u{2022}', _)) || numbered;
        if item || under {
            for token in line {
                if let Token::Path(path) = token {
                    out[*path] |= heading;
                }
            }
        } else {
            heading = says_not_to(&words(line));
            under = matches!(line.last(), Some(Token::Mark(':', _))) || matches!(first, Token::Mark('#', _));
        }
    }
    // Sentences: a line goes on in the next if it was left open and that one reads as the rest of it.
    let mut sentence: Vec<Token> = vec![];
    for line in lines {
        let goes_on = matches!(line.first(), Some(Token::Path(_) | Token::Word(_, true)));
        if !goes_on {
            judge(&sentence, &mut out);
            sentence.clear();
        }
        let closes = matches!(line.last(), Some(Token::Mark('.' | '!' | '?' | ':' | ';', _))) || line.is_empty();
        for token in line {
            match token {
                Token::Mark(sign, spaced) if ends_sentence(&sentence, sign, spaced) => {
                    judge(&sentence, &mut out);
                    sentence.clear();
                }
                token => sentence.push(token),
            }
        }
        if closes {
            judge(&sentence, &mut out);
            sentence.clear();
        }
    }
    judge(&sentence, &mut out);
    out
}
