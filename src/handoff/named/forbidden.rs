//! What a goal says of the paths it names, read twice, as strictly as what hangs on each.
//!
//! To open a folder outside the project there is to be no doubt at all (`doubted`): no word of refusing, keeping or
//! only reading, in English or in Spanish, in the sentence that names it or in the one after it, whatever that word is
//! about. One left closed for nothing is seen, as the chat says which folders can be changed.
//!
//! To close what would be open, as a folder of the project, it has to be clear that it is that one that is not to be
//! changed (`left_out`): closed for nothing, the work would stall all night.

use std::ops::Range;

/// Words of refusing, keeping or only reading. Any of them, or a word ending in `n't`, is a doubt.
const DOUBTS: &[&str] = &[
    "not", "no", "never", "neither", "nor", "none", "nothing", "nobody", "nowhere", "cannot", "without", "except",
    "excepting", "exclude", "excluded", "excluding", "avoid", "avoiding", "ignore", "ignoring", "skip", "skipping",
    "dont", "doesnt", "cant", "wont", "mustnt", "shouldnt", "isnt", "arent", "forbidden", "forbid", "prohibited",
    "refrain", "protected", "protect", "preserve", "preserved", "keep", "keeps", "keeping", "kept", "stay", "stays",
    "staying", "remain", "remains", "leave", "leaves", "leaving", "untouched", "untouchable", "intact", "unchanged",
    "unmodified", "frozen", "freeze", "immutable", "sacred", "off-limits", "readonly", "read-only", "read", "reads",
    "reading", "look", "looks", "looking", "see", "study", "reference", "references", "consult", "inspect",
    // Spanish.
    "nunca", "jamás", "jamas", "ni", "sin", "excepto", "salvo", "tampoco", "nada", "nadie", "ningún", "ningun",
    "ninguna", "ninguno", "menos", "evita", "evitar", "evites", "ignora", "ignorar", "ignores", "omite", "omitir",
    "omitas", "excluye", "excluir", "excluyendo", "prohibido", "prohibida", "deja", "dejar", "dejes", "dejando",
    "déjalo", "déjala", "dejalo", "dejala", "mantén", "manten", "mantener", "mantenga", "mantengan", "conserva",
    "conservar", "conserve", "intacto", "intacta", "intactos", "intactas", "congelado", "congelada", "protegido",
    "protegida", "respeta", "respetar", "respete", "lee", "leer", "lectura", "mira", "mirar", "mires", "estudia",
    "consulta", "consultar", "referencia",
];

/// The same, said in more than one word.
const DOUBT_PHRASES: &[&str] = &[
    "off limits", "hands off", "as is", "as it is", "as they are", "other than", "apart from", "aside from",
    "como está", "como esta", "tal cual",
];

/// A word that says no.
const NO: &[&str] = &[
    "not", "never", "no", "nunca", "jamás", "jamas", "cannot", "dont", "doesnt", "cant", "wont", "mustnt", "shouldnt",
    "without", "sin", "neither", "nor", "ni", "nothing", "none", "nada", "tampoco", "avoid", "avoiding", "refrain",
];

/// Those of them that say nothing of changing by themselves: "neither a nor b is tested".
const NEEDS_A_VERB: &[&str] = &["neither", "nor", "ni", "nothing", "none", "nada", "tampoco"];

/// What tells how things are, and no more: "it does not change", "there are no changes".
const DESCRIBES: &[&str] =
    &["does", "did", "there", "doesn't", "didn't", "isn't", "aren't", "doesnt", "didnt", "isnt", "arent"];

/// What, besides filler, may stand before a path that what is said after is about: "use a as", "make sure a stays".
const LEADS_UP: &[&str] =
    &["make", "sure", "keep", "leave", "use", "treat", "consider", "look", "read", "see", "with", "but", "so", "then"];

/// What makes it hold only for a while: then it is not clear.
const FOR_A_WHILE: &[&str] = &["unless", "until", "hasta"];

/// What says that a line with no colon is still the title of the list under it.
const OF_A_LIST: &[&str] =
    &["folders", "files", "these", "following", "below", "carpetas", "archivos", "estos", "estas", "siguientes"];

/// Changing, as what is not to be done to a folder. Deleting, moving or installing alone are not: "don't delete it,
/// update it".
const CHANGE: &[&str] = &[
    "touch", "touched", "touching", "change", "changed", "changes", "changing", "modify", "modified", "modifying",
    "edit", "edited", "editing", "alter", "altered", "altering", "write", "written", "writing", "overwrite",
    "overwritten",
    // Spanish.
    "toca", "tocan", "toques", "toque", "toquen", "tocar", "tocarse", "tocando", "tocado", "tocada", "cambia",
    "cambian", "cambies", "cambie", "cambien", "cambiar", "cambiarse", "cambiando", "cambiado", "cambiada", "cambios",
    "modifica", "modifican", "modifiques", "modifique", "modifiquen", "modificar", "modificarse", "modificando",
    "modificado", "modificada", "edita", "editan", "edites", "edite", "editen", "editar", "alteres", "altere",
    "alterar", "escriba", "escribir",
];

/// Other things not to be done, which may stand beside changing: "do not commit or change".
const BESIDE: &[&str] = &[
    "commit", "push", "delete", "remove", "rename", "move", "install", "add", "create", "refactor", "reformat",
    "rewrite", "update", "build", "run", "borres", "muevas", "borrar", "mover", "instalar", "crear", "subir",
];

/// What may stand between the no, or the verb, and the folder without making it about something else.
const FILLER: &[&str] = &[
    "the", "a", "an", "any", "anything", "files", "file", "folder", "folders", "directory", "directories", "code",
    "stuff", "project", "repo", "repository", "module", "source", "sources", "in", "into", "inside", "under", "within",
    "of", "to", "at", "from", "on", "and", "or", "also", "ever", "even", "either", "both", "old", "legacy", "other",
    "whole", "existing", "original", "current", "rest", "entire", "things", "these", "those", "this", "that", "your",
    "my", "our", "their", "its", "following", "below", "here", "there", "whatever", "is", "are", "which", "contents",
    "make", "making", "you", "must", "should", "may", "can", "will", "be", "do", "does", "please", "all",
    // Spanish.
    "el", "la", "los", "las", "un", "una", "unos", "unas", "archivos", "archivo", "carpeta", "carpetas", "directorio",
    "directorios", "código", "codigo", "proyecto", "módulo", "modulo", "en", "de", "del", "al", "dentro", "y", "o",
    "también", "tambien", "viejo", "vieja", "antiguo", "antigua", "actual", "otro", "otra", "resto", "todo", "toda",
    "todos", "todas", "mi", "tu", "su", "esta", "este", "estos", "estas", "que", "hay", "se", "hagas", "nada",
];

/// What leaves out what is named right after it.
const LEAVES_OUT: &[&str] = &[
    "except", "excepting", "excluding", "exclude", "excepto", "salvo", "other than", "avoid", "ignore", "skip",
    "hands off", "keep off", "stay out of", "stay away from", "keep out of", "keep away from", "only read",
    "only look at", "just read", "solo lee", "sólo lee", "solo leer", "sólo leer",
];

/// What says that something is to stay as it is, whole.
const AS_IT_IS: &[&str] = &[
    "read-only", "readonly", "read only", "only read", "only reading", "just read", "reference only",
    "only as reference", "only for reference", "just for reference", "leave alone", "leave it alone", "left alone",
    "left as is", "untouched", "untouchable", "unchanged", "unmodified", "intact", "frozen", "off-limits",
    "off limits", "hands off", "stays as it is", "stays as is", "stay as it is", "stay as they are", "remains as it is",
    "stays the same", "solo lectura", "sólo lectura", "solo referencia", "sólo referencia", "intacto", "intacta",
    "intactos", "intactas", "congelado", "congelada", "tal cual", "como está",
];

/// What, after a path, may stand before what is said of it: "is to be", "which is", "you must".
const SAID_OF_IT: &[&str] = &[
    "is", "are", "it", "they", "which", "that", "must", "should", "shall", "may", "can", "will", "would", "has", "have",
    "to", "be", "been", "being", "stays", "stay", "remain", "remains", "kept", "left", "and", "also", "now", "strictly",
    "completely", "totally", "there", "as", "do", "does", "please", "you", "ever",
    // Spanish.
    "es", "son", "está", "están", "se", "debe", "deben", "queda", "quedan", "de",
];

/// What may follow the verb and still be about the path: "at all", "anything in it".
const TAIL: &[&str] = &[
    "it", "them", "at", "all", "ever", "here", "there", "anything", "any", "in", "of", "to", "by", "you", "either",
    "also", "whatsoever", "way", "reason", "circumstances", "under", "files", "file", "nunca", "nada", "bajo", "ningún",
    "concepto",
];

/// Being told to change something. With it before a path, what is said after is what the path is to come to be, and
/// "it" is not what is to be left alone.
const TASKS: &[&str] = &[
    "fix", "add", "write", "rename", "refactor", "update", "change", "make", "implement", "improve", "build", "port",
    "move", "clean", "finish", "solve", "debug", "work", "arregla", "añade", "escribe", "cambia", "renombra",
    "refactoriza", "actualiza", "haz", "implementa", "mejora", "construye", "limpia", "termina", "resuelve", "trabaja",
];

/// What joins two paths into one list, which what is said of one goes for.
const AND: &[&str] = &["and", "or", "nor", "y", "o", "ni", "e", "u", "also"];

#[derive(Debug)]
enum Token {
    /// In lowercase, and whether it was written so.
    Word(String, bool),
    /// A sign, and whether a space or the end follows it.
    Mark(char, bool),
    /// Which of the paths.
    Path(usize),
}

struct Sentence {
    tokens: Vec<Token>,
    /// It is in a line of a list.
    item: bool,
    /// It comes after a title or a line that ends with a colon, with no empty line between.
    under: bool,
    /// It is a title, or ends with a colon: it leads into what follows.
    leads: bool,
    /// It ends with a full stop or its like.
    stopped: bool,
}

impl Sentence {
    fn listed(&self) -> bool {
        self.item || self.under
    }

    fn paths(&self) -> impl Iterator<Item = usize> {
        paths_of(&self.tokens)
    }
}

fn paths_of(tokens: &[Token]) -> impl Iterator<Item = usize> {
    tokens.iter().filter_map(|token| match token {
        &Token::Path(path) => Some(path),
        _ => None,
    })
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

/// Whether the sentence ends with that sign: a full stop after one letter, or after `etc`, is an abbreviation.
fn ends_sentence(sentence: &[Token], sign: char, spaced: bool) -> bool {
    let short = |word: &str| word.chars().count() == 1 || matches!(word, "etc" | "ej" | "vs");
    let abbreviation = sign == '.' && matches!(sentence.last(), Some(Token::Word(word, _)) if short(word));
    spaced && matches!(sign, '.' | '!' | '?') && !abbreviation
}

/// The goal in its sentences. A line goes on in the next if it was left open and that one reads as the rest of it.
fn sentences(text: &[char], paths: &[Range<usize>]) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = vec![];
    let mut open = Sentence { tokens: vec![], item: false, under: false, leads: false, stopped: false };
    let close = |open: &mut Sentence, stopped: bool, out: &mut Vec<Sentence>| {
        if open.tokens.is_empty() {
            return;
        }
        let tokens = std::mem::take(&mut open.tokens);
        let title = matches!(tokens.first(), Some(Token::Mark('#', _)));
        let leads = title || matches!(tokens.last(), Some(Token::Mark(':', _)));
        out.push(Sentence { tokens, item: open.item, under: open.under, leads, stopped });
    };
    let (mut at, mut under) = (0, false);
    for line in text.split(|c| *c == '\n') {
        let line_tokens = tokens(line, at, paths);
        at += line.len() + 1;
        let Some(first) = line_tokens.first() else {
            close(&mut open, false, &mut out);
            under = false;
            continue;
        };
        let numbered = matches!(first, Token::Word(word, _) if word.chars().all(|c| c.is_ascii_digit()))
            && matches!(line_tokens.get(1), Some(Token::Mark('.' | ')', _)));
        let item = numbered || matches!(first, Token::Mark('-' | '*' | '\u{2022}', true));
        let title = matches!(first, Token::Mark('#', _));
        if !matches!(first, Token::Path(_) | Token::Word(_, true)) {
            close(&mut open, false, &mut out);
        }
        if open.tokens.is_empty() {
            (open.item, open.under) = (item, under && !title);
        }
        let colon = matches!(line_tokens.last(), Some(Token::Mark(':', _)));
        let closes = title || colon || matches!(line_tokens.last(), Some(Token::Mark('.' | '!' | '?' | ';', _)));
        for token in line_tokens {
            match token {
                Token::Mark(sign, spaced) if ends_sentence(&open.tokens, sign, spaced) => {
                    close(&mut open, true, &mut out);
                }
                token => open.tokens.push(token),
            }
        }
        if closes {
            close(&mut open, false, &mut out);
        }
        under |= title || colon;
    }
    close(&mut open, false, &mut out);
    out
}

fn doubts(tokens: &[Token]) -> bool {
    let words = words(tokens);
    let text = format!(" {} ", words.join(" "));
    words.iter().any(|word| DOUBTS.contains(word) || word.ends_with("n't"))
        || DOUBT_PHRASES.iter().any(|phrase| text.contains(&format!(" {phrase} ")))
}

/// Marks in `out` the paths with any doubt about them: in their sentence, in the one after it, or in what leads into
/// them.
fn doubted(sentences: &[Sentence], out: &mut [bool]) {
    let doubts: Vec<bool> = sentences.iter().map(|one| doubts(&one.tokens)).collect();
    let at = |ix: usize| doubts.get(ix) == Some(&true);
    for (ix, sentence) in sentences.iter().enumerate() {
        let mut no = at(ix) || at(ix + 1) || ix > 0 && sentences[ix - 1].leads && at(ix - 1);
        // A whole list goes with what stands before it and what comes after it.
        if sentence.listed() {
            let before = sentences[..ix].iter().rposition(|one| !one.listed());
            let after = sentences[ix..].iter().position(|one| !one.listed()).map(|more| ix + more);
            no |= before.is_some_and(at) || after.is_some_and(at);
        }
        if no {
            sentence.paths().for_each(|path| out[path] = true);
        }
    }
}

fn negates(word: &str) -> bool {
    NO.contains(&word) || word.ends_with("n't")
}

/// Whether it is a verb of changing, also with what it changes stuck to it, as `tocarlo`.
fn changes(word: &str) -> bool {
    CHANGE.contains(&word) || stuck(word).is_some()
}

/// What `it` a verb of Spanish has stuck to it.
fn stuck(word: &str) -> Option<&'static str> {
    ["los", "las", "lo", "la"].into_iter().find(|end| word.strip_suffix(end).is_some_and(|verb| CHANGE.contains(&verb)))
}

/// How many of the words one of those phrases takes, if they start with one.
fn starts_with(words: &[&str], phrases: &[&str]) -> Option<usize> {
    let long = |phrase: &&str| {
        let said = phrase.split(' ').count();
        words.iter().take(said).copied().eq(phrase.split(' ')).then_some(said)
    };
    phrases.iter().find_map(long)
}

/// Whether the no at `ix` only tells how things are.
fn describes(words: &[&str], ix: usize) -> bool {
    words[..=ix].iter().any(|word| DESCRIBES.contains(word))
}

/// Whether it is told to change something there.
fn tasked(words: &[&str]) -> bool {
    words.iter().enumerate().any(|(ix, word)| {
        // "make sure" only asks for care.
        let care = *word == "make" && matches!(words.get(ix + 1), Some(&("sure" | "certain")));
        TASKS.contains(word) && !care && !words[..ix].iter().any(|word| negates(word))
    })
}

/// Whether the words before a path clearly say that it is not to be changed.
fn no_before(words: &[&str]) -> bool {
    let filler = |rest: &[&str]| rest.iter().all(|word| FILLER.contains(word));
    (0..words.len()).any(|ix| {
        let (before, rest) = (&words[..ix], &words[ix + 1..]);
        // After a no these mean the opposite: "do not touch anything except".
        let free = !before.iter().any(|word| negates(word));
        // "except a", "only read a".
        let excepted = free && starts_with(&words[ix..], &LEAVES_OUT).is_some_and(|long| filler(&words[ix + long..]));
        // "read-only: a".
        let kept = free
            && before.iter().all(|word| SAID_OF_IT.contains(word) || FILLER.contains(word))
            && starts_with(&words[ix..], &AS_IT_IS).is_some_and(|long| filler(&words[ix + long..]));
        // "do not touch a", "sin tocar a", "not a".
        let beside = |word: &&str| BESIDE.contains(word);
        let refused = negates(words[ix])
            && !describes(words, ix)
            && rest.iter().all(|word| FILLER.contains(word) || changes(word) || beside(word))
            && (rest.iter().any(|word| changes(word))
                || !NEEDS_A_VERB.contains(&words[ix]) && !rest.iter().any(beside));
        excepted || kept || refused
    })
}

/// Whether the words after a path clearly say that it is not to be changed: "is read-only", "must not be changed". With
/// `into_another`, they run into the next path: what is refused is about that one, unless it is said "to be" done.
fn said_after(words: &[&str], into_another: bool) -> bool {
    (0..words.len()).any(|ix| {
        if !words[..ix].iter().all(|word| SAID_OF_IT.contains(word)) {
            return false;
        }
        if starts_with(&words[ix..], &AS_IT_IS).is_some() {
            return true;
        }
        let rest = &words[ix + 1..];
        let refuses = negates(words[ix]) && !describes(words, ix);
        let Some(verb) = rest.iter().position(|word| changes(word)).filter(|_| refuses) else { return false };
        if into_another && !rest.iter().any(|word| matches!(*word, "be" | "been")) {
            return false;
        }
        rest[..verb].iter().all(|word| SAID_OF_IT.contains(word) || BESIDE.contains(word))
            && rest[verb..].iter().all(|word| changes(word) || BESIDE.contains(word) || TAIL.contains(word))
    })
}

/// "may be changed", which only a no before the paths turns round: "neither a nor b may be changed".
fn may_change(words: &[&str]) -> bool {
    let verb = words.iter().position(|word| changes(word));
    verb.is_some_and(|verb| {
        words[..verb].iter().all(|word| SAID_OF_IT.contains(word))
            && words[verb + 1..].iter().all(|word| TAIL.contains(word))
    })
}

/// What is said right after a path: past what opens the remark, up to a "but" or another path. Then also what follows a
/// few words that only say what it is, as in "a, the old shop, must not change". Each with whether it runs into a path.
fn after(rest: &[Token]) -> Vec<(Vec<&str>, bool)> {
    const OPENS: [char; 8] = [',', '(', '[', ':', ';', '-', '\u{2014}', '\u{2013}'];
    let opens = |token: &&Token| matches!(token, Token::Mark(sign, _) if OPENS.contains(sign));
    let rest = &rest[rest.iter().take_while(opens).count()..];
    let ends = rest.iter().position(|token| match token {
        Token::Word(word, _) => word == "but" || word == "pero",
        token => matches!(token, Token::Path(_)),
    });
    let runs = matches!(ends.and_then(|ends| rest.get(ends)), Some(Token::Path(_)));
    let parts: Vec<Vec<&str>> = rest[..ends.unwrap_or(rest.len())]
        .split(|token| {
            matches!(token, Token::Mark(',' | ')' | ']' | ';' | '\u{2014}' | '\u{2013}', _) | Token::Mark('-', true))
        })
        .map(words)
        .collect();
    const SAYS_WHAT: [&str; 10] = ["the", "a", "an", "which", "where", "our", "my", "el", "la", "que"];
    let aside = parts.first().and_then(|first| first.first()).is_some_and(|word| SAYS_WHAT.contains(word));
    let (all, taken) = (parts.len(), if aside { 2 } else { 1 });
    parts.into_iter().enumerate().take(taken).map(|(ix, part)| (part, runs && ix + 1 == all)).collect()
}

/// The paths of a sentence said together, as the first and last of the tokens of each list: "a and b", "a, b or c".
fn lists(tokens: &[Token]) -> Vec<(usize, usize)> {
    let paths: Vec<usize> = (0..tokens.len()).filter(|ix| matches!(tokens[*ix], Token::Path(_))).collect();
    let mut out = vec![];
    let mut first = 0;
    while first < paths.len() {
        let (mut last, mut joined) = (first, false);
        while let Some(&next) = paths.get(last + 1) {
            let between = &tokens[paths[last] + 1..next];
            let and = |token: &Token| matches!(token, Token::Word(word, _) if AND.contains(&word.as_str()));
            let sep = |token: &Token| matches!(token, Token::Mark(',' | '&', _)) || and(token);
            if between.is_empty() || !between.iter().all(sep) {
                break;
            }
            joined |= between.iter().any(and);
            last += 1;
        }
        // With only commas the next may start something else: "do not touch a, b is where the bug is".
        let rest = &tokens[paths[last] + 1..];
        let goes_on = rest.iter().any(|token| matches!(token, Token::Word(..)));
        if !joined && goes_on && !after(rest).iter().any(|(words, into)| said_after(words, *into)) {
            last = first;
        }
        out.push((paths[first], paths[last]));
        first = last + 1;
    }
    out
}

/// Whether those words say that what "it" or "them" stands for is not to be changed, and whether that is several.
fn of_it(words: &[&str]) -> Option<bool> {
    let several = |word: &str| matches!(word, "them" | "they" | "las" | "los");
    for (ix, word) in words.iter().enumerate() {
        let rest = &words[ix + 1..];
        let next = |ahead: usize| rest.get(ahead).copied().unwrap_or_default();
        // "leave it alone", "keep them as they are".
        let stays = ["alone", "as is", "as it is", "as they are", "untouched", "unchanged", "intact"];
        if matches!(*word, "leave" | "keep")
            && matches!(next(0), "it" | "them")
            && starts_with(&rest[1..], &stays).is_some()
        {
            return Some(several(next(0)));
        }
        if !negates(word) {
            continue;
        }
        // "no la toques".
        if matches!(next(0), "la" | "lo" | "las" | "los") && changes(next(1)) {
            return Some(several(next(0)));
        }
        let Some(verb) = rest.iter().position(|word| changes(word)) else { continue };
        if !rest[..verb].iter().all(|word| FILLER.contains(word) || BESIDE.contains(word)) {
            continue;
        }
        // "sin tocarlo".
        if let Some(it) = stuck(rest[verb]) {
            return Some(several(it));
        }
        // "do not touch it", "don't change anything in them".
        let mut object = rest[verb + 1..].iter().skip_while(|word| matches!(**word, "anything" | "in" | "to" | "of"));
        if let Some(it) = object.next().filter(|word| matches!(**word, "it" | "them")) {
            return Some(several(it));
        }
    }
    // "it must not be changed", "they are read-only".
    let start = words.iter().position(|word| !matches!(*word, "and" | "but" | "so" | "please" | "pero" | "y"))?;
    let subject = words[start];
    (matches!(subject, "it" | "they") && said_after(&words[start + 1..], false)).then(|| several(subject))
}

/// Marks in `out` the paths that "it" or "them" stands for, in a clause of that sentence that says not to change them.
fn by_what_stands_for_them(sentences: &[Sentence], ix: usize, out: &mut [bool]) {
    let tokens = &sentences[ix].tokens;
    let mut from = 0;
    for end in 0..=tokens.len() {
        let breaks = match tokens.get(end) {
            Some(Token::Mark(sign, spaced)) => {
                matches!(sign, ',' | ';' | ':' | '(' | ')' | '\u{2014}' | '\u{2013}') || *sign == '-' && *spaced
            }
            Some(Token::Word(word, _)) => word == "but" || word == "pero",
            Some(Token::Path(_)) => false,
            None => true,
        };
        if !breaks {
            continue;
        }
        let clause = &tokens[from..end];
        let (start, told_of) = (from, words(clause));
        let clear = paths_of(clause).next().is_none() && !told_of.iter().any(|word| FOR_A_WHILE.contains(word));
        let said = clear.then(|| of_it(&told_of)).flatten();
        from = end;
        let Some(several) = said else { continue };
        // What it stands for is earlier in the sentence, or else in the one before, a list being one.
        let mut meant = &tokens[..start];
        let mut before: Vec<usize> = paths_of(meant).collect();
        let mut told = tasked(&words(meant));
        if before.is_empty()
            && let Some(last) = ix.checked_sub(1)
        {
            let listed = sentences[..=last].iter().rev().take_while(|one| one.listed()).count().max(1);
            for one in &sentences[last + 1 - listed..=last] {
                meant = &one.tokens;
                before.extend(paths_of(meant));
                told |= tasked(&words(meant));
            }
        }
        // "it" with two to choose from is not clear.
        if !told && (several || before.len() == 1) {
            before.into_iter().for_each(|path| out[path] = true);
        }
    }
}

/// Marks in `out` the paths that are clearly said not to be changed.
fn clearly_left_out(sentences: &[Sentence], out: &mut [bool]) {
    for (ix, sentence) in sentences.iter().enumerate() {
        // What a title, or the line before a list, says of all of it.
        let lead = match sentence.listed() {
            true => sentences[..ix].iter().rev().find(|one| !one.listed()),
            false => ix.checked_sub(1).map(|ix| &sentences[ix]).filter(|one| one.leads),
        };
        let heads = |one: &Sentence| {
            let words = words(&one.tokens);
            let of_a_list = one.leads || words.iter().any(|word| OF_A_LIST.contains(word));
            if one.stopped && !one.leads || !of_a_list || one.paths().next().is_some() {
                return false;
            }
            let of_changing = (0..words.len()).any(|ix| {
                changes(words[ix]) || starts_with(&words[ix..], &AS_IT_IS).is_some()
                    || starts_with(&words[ix..], &LEAVES_OUT).is_some()
            });
            of_changing && no_before(&words)
        };
        if lead.is_some_and(heads) {
            sentence.paths().for_each(|path| out[path] = true);
        }
        let tokens = &sentence.tokens;
        for (first, last) in lists(tokens) {
            let clause = tokens[..first].iter().rposition(|token| {
                matches!(token, Token::Mark(',' | ';' | '\u{2014}' | '\u{2013}', _) | Token::Mark('-', true))
            });
            let before = words(&tokens[clause.map_or(0, |at| at + 1)..first]);
            let said = after(&tokens[last + 1..]);
            let first_said: &[&str] = said.first().map_or(&[], |(words, _)| words.as_slice());
            // "leave a alone", "keep a as is".
            let verb = before.iter().rposition(|word| matches!(*word, "leave" | "keep"));
            let left = verb.is_some_and(|at| before[at + 1..].iter().all(|word| FILLER.contains(word)))
                && starts_with(first_said, &["alone", "as is", "as it is", "as they are"]).is_some();
            // "neither a nor b may be changed".
            let neither = before.last().is_some_and(|word| NEEDS_A_VERB.contains(word))
                && said.iter().any(|(words, _)| may_change(words));
            // What is said after is about the path only if it is what the sentence speaks of.
            let subject = before.iter().all(|word| {
                FILLER.contains(word) || LEADS_UP.contains(word) || NEEDS_A_VERB.contains(word)
            });
            let said_of_it = || said.iter().any(|(words, into)| said_after(words, *into));
            let after_it = subject && !tasked(&before) && (neither || said_of_it());
            // "do not change a unless": not clear.
            let next = tokens[last + 1..].iter().find_map(|token| match token {
                Token::Word(word, _) => Some(word.as_str()),
                _ => None,
            });
            let for_a_while = next.is_some_and(|word| FOR_A_WHILE.contains(&word));
            if !for_a_while && (no_before(&before) || left || after_it) {
                paths_of(&tokens[first..=last]).for_each(|path| out[path] = true);
            }
        }
        by_what_stands_for_them(sentences, ix, out);
    }
}

/// What is said of each path.
pub struct Said {
    /// There is some doubt about it, so it does not open a folder outside the project.
    pub doubted: Vec<bool>,
    /// It is clearly not to be changed, so it is closed also where it would be open.
    pub left_out: Vec<bool>,
}

/// For each of those paths, given by where they are in the text in letters and in order, what is said of it.
pub fn read(text: &[char], paths: &[Range<usize>]) -> Said {
    let sentences = sentences(text, paths);
    let mut said = Said { doubted: vec![false; paths.len()], left_out: vec![false; paths.len()] };
    doubted(&sentences, &mut said.doubted);
    clearly_left_out(&sentences, &mut said.left_out);
    said
}
