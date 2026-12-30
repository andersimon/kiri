//! Whether a command plainly writes, moves or deletes outside what a chat is held to: the locked folder, or what
//! `/away` lets it change. It reads the command line by line and word by word, as the shell would, but it cannot see
//! what a program does once it runs: a net, not a wall.

use std::borrow::Cow;
use std::path::Path;

use super::{Lock, parts, real};

/// Commands inside commands this deep are not followed: they are asked about.
const DEEPEST: usize = 6;

/// What a command is held to. The folder lock asks about what it finds; `/away` refuses it, and looks at more.
pub(super) trait Holds {
    /// Whether the file at `path`, as written from `cwd`, may be changed.
    fn allows(&self, path: &str, cwd: &str) -> bool;

    /// Whether what is at `path` may be taken away or moved.
    fn lets_go(&self, path: &str, cwd: &str) -> bool;

    /// What a word will be once the shell has done with it, if that can be told.
    fn spelled(&self, word: &Word, _shell: Shell, _at: Option<&str>) -> Option<String> {
        (!word.expands).then(|| word.text.clone())
    }

    /// Whether what a wildcard stands for in `folder` may be taken away. `rest` is the pattern from there on.
    fn empties(&self, folder: &str, _rest: &str, _shell: Shell, cwd: &str) -> bool {
        self.allows(folder, cwd)
    }

    /// Looks at one command first. `Some` answers for it: whether it is to be stopped. `None` leaves that to what it
    /// writes, moves and deletes.
    fn sees(&self, _run: &Run) -> Option<bool> {
        None
    }

    /// Whether setting that variable of the environment in PowerShell, for what follows, is to be stopped.
    fn sets(&self, _name: &str, _value: &Word, _shell: Shell, _at: Option<&str>) -> bool {
        false
    }

    /// Whether what the lock lets by is followed too: what `xargs` and `iex` run, `$x=command`, `popd`...
    fn follows(&self) -> bool {
        false
    }

    /// Whether a `cd` from `_from` into a folder that is not there yet is believed: an earlier step may make it.
    fn enters(&self, _to: &str, _from: &str) -> bool {
        false
    }

    /// Whether a method of .NET that PowerShell calls on files is to be stopped. `args` as they are written. `from`:
    /// where the shell started, which is where .NET takes a name from whatever `cd` has done since.
    fn calls(&self, _method: &str, _args: &str, _at: Option<&str>, _from: &str) -> bool {
        false
    }
}

impl Holds for Lock {
    fn allows(&self, path: &str, cwd: &str) -> bool {
        Lock::allows(self, path, cwd)
    }

    fn lets_go(&self, path: &str, cwd: &str) -> bool {
        Lock::lets_go(self, path, cwd)
    }
}

/// One command, as `sees` is given it.
pub(super) struct Run<'a> {
    /// The program, in lowercase and without `.exe`. Empty if it cannot be told, or there is none.
    pub name: &'a str,
    pub args: &'a [Word],
    /// What `<` reads.
    pub reads: &'a [Word],
    /// What came in front of the program: variables set for it and programs that run it.
    pub before: &'a [Word],
    /// The folder it runs in, if it can be told.
    pub at: Option<&'a str>,
    pub shell: Shell,
    /// What a `git` command asks for.
    pub git: Option<GitCall<'a>>,
}

/// `git`, with what comes before its command taken apart.
pub(super) struct GitCall<'a> {
    /// The folder `-C` leaves it in, if it can be told.
    pub at: Option<String>,
    /// What `--git-dir` and `--work-tree` name.
    pub folders: Vec<Word>,
    /// What `-c` sets.
    pub settings: Vec<&'a str>,
    pub command: &'a str,
    pub args: &'a [Word],
}

/// Whether that command, run in `cwd`, is to be stopped.
pub(super) fn change_outside(holds: &dyn Holds, command: &str, powershell: bool, cwd: &str) -> bool {
    let shell = if powershell { Shell::Power } else { Shell::Bash };
    Net { holds, shell, from: cwd }.script(command, shell, Some(cwd.to_string()), 0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Shell {
    Bash,
    Power,
    /// What `cmd /c` is given.
    Cmd,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Word {
    pub text: String,
    /// Holds something the shell puts in its place, so what it ends up being is not known.
    pub expands: bool,
    /// And that is not just a variable: what another command says, braces.
    pub opaque: bool,
    /// Where its first wildcard is.
    pub glob: Option<usize>,
    /// Follows a comma in PowerShell: one more of the same list.
    pub joined: bool,
    /// Starts with what `git rev-parse --show-toplevel` says, and nothing else in it is worked out but variables.
    pub top: bool,
}

#[derive(Default)]
struct Simple {
    words: Vec<Word>,
    /// What `>` and its kind write to.
    writes: Vec<Word>,
    /// What `<` reads.
    reads: Vec<Word>,
    /// What `<<<` says to it.
    said: Vec<Word>,
    /// Commands run inside this one, as in `$(...)`.
    inside: Vec<String>,
    /// What `<<` feeds to it.
    fed: Vec<String>,
    /// The methods of .NET on files it calls, each with its arguments as written.
    calls: Vec<(String, String)>,
}

enum Item {
    Run(Simple),
    /// Into a subshell and out of it: a `cd` in there stays there.
    Into,
    Out,
}

// ---------------------------------------------------------------------------------------------
// Reading

enum Target {
    Word,
    Write,
    Read,
    /// What follows `<<<`: a text, not a file.
    Said,
}

struct Reader {
    text: Vec<char>,
    at: usize,
    shell: Shell,
    word: Option<Word>,
    joined: bool,
    target: Target,
    simple: Simple,
    /// Inside `[[ … ]]`, where `>` compares.
    testing: bool,
    /// The words that end what `<<` feeds, and whether tabs in front of them are dropped.
    heres: Vec<(String, bool)>,
    items: Vec<Item>,
    /// A quote or a parenthesis was never closed, so what follows may have been read as part of it.
    lost: bool,
}

/// What is in that command, and whether it could be read to the end.
fn read(text: &str, shell: Shell) -> (Vec<Item>, bool) {
    let mut reader = Reader {
        text: text.chars().collect(),
        at: 0,
        shell,
        word: None,
        joined: false,
        target: Target::Word,
        simple: Simple::default(),
        testing: false,
        heres: vec![],
        items: vec![],
        lost: false,
    };
    reader.all();
    (reader.items, reader.lost)
}

impl Reader {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.text.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let letter = self.peek(0);
        self.at += 1;
        letter
    }

    fn word(&mut self) -> &mut Word {
        let joined = std::mem::take(&mut self.joined);
        self.word.get_or_insert_with(|| Word { joined, ..Word::default() })
    }

    fn push(&mut self, letter: char) {
        self.word().text.push(letter);
    }

    /// The word that is being read is not known, and not for a variable.
    fn odd(&mut self) -> &mut Word {
        let word = self.word();
        (word.expands, word.opaque, word.top) = (true, true, false);
        word
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else { return };
        if self.shell == Shell::Bash && matches!(word.text.as_str(), "[[" | "]]") {
            self.testing = word.text == "[[";
        }
        match std::mem::replace(&mut self.target, Target::Word) {
            Target::Write => self.simple.writes.push(word),
            Target::Read => self.simple.reads.push(word),
            Target::Said => self.simple.said.push(word),
            Target::Word => self.simple.words.push(word),
        }
    }

    fn end(&mut self) {
        self.end_word();
        (self.target, self.joined) = (Target::Word, false);
        let simple = std::mem::take(&mut self.simple);
        let files = simple.writes.is_empty() && simple.reads.is_empty() && simple.said.is_empty();
        if !(simple.words.is_empty() && files && simple.inside.is_empty() && simple.fed.is_empty()) {
            self.items.push(Item::Run(simple));
        }
    }

    fn empty(&self) -> bool {
        self.word.is_none() && self.simple.words.is_empty()
    }

    fn all(&mut self) {
        while let Some(letter) = self.next() {
            let bash = self.shell == Shell::Bash;
            let power = self.shell == Shell::Power;
            match letter {
                '>' | '<' | '&' | '|' | '(' | ')' if self.testing => self.push(letter),
                ' ' | '\t' | '\r' => self.end_word(),
                '\n' => {
                    self.end_word();
                    self.testing = false;
                    self.fed();
                    self.end();
                }
                ';' if self.shell != Shell::Cmd => {
                    self.testing = false;
                    self.end();
                }
                '|' => self.end(),
                '&' => match self.peek(0) {
                    Some('>') => self.end_word(),
                    // PowerShell's way of running what is named next.
                    _ if power && self.empty() => {}
                    _ => self.end(),
                },
                '>' => self.redirect(),
                '<' => self.input(),
                '(' => self.opens(),
                ')' => {
                    self.end();
                    self.items.push(Item::Out);
                }
                '{' | '}' if power => self.end(),
                '{' | '}' if bash => {
                    let alone = self.word.is_none() && self.peek(0).is_none_or(|next| next.is_whitespace() || next == ';');
                    if alone {
                        self.end();
                    } else {
                        self.odd();
                        self.push(letter);
                    }
                }
                '#' if self.word.is_none() && self.shell != Shell::Cmd => {
                    while self.peek(0).is_some_and(|next| next != '\n') {
                        self.at += 1;
                    }
                }
                '\'' if self.shell != Shell::Cmd => self.single(),
                '"' => self.double(),
                '\\' if bash => match self.next() {
                    Some('\n') | None => {}
                    Some(next) => self.push(next),
                },
                '^' if self.shell == Shell::Cmd => {
                    if let Some(next) = self.next() {
                        self.push(next);
                    }
                }
                '`' if power => match self.next() {
                    Some('\n' | '\r') | None => {}
                    Some(next) => self.push(next),
                },
                '`' if bash => self.backquoted(),
                '$' => self.dollar(),
                '@' if power && matches!(self.peek(0), Some('\'' | '"')) && matches!(self.peek(1), Some('\n' | '\r')) => {
                    self.here_string()
                }
                ',' if power => {
                    self.end_word();
                    self.joined = true;
                }
                '*' | '?' | '[' => {
                    let word = self.word();
                    word.glob.get_or_insert(word.text.len());
                    word.text.push(letter);
                }
                _ => self.push(letter),
            }
        }
        self.end();
    }

    fn redirect(&mut self) {
        // The number of what is redirected, or PowerShell's `*`.
        let fd = self.word.as_ref().is_some_and(|word| {
            !word.text.is_empty() && word.text.chars().all(|letter| letter.is_ascii_digit() || letter == '*')
        });
        if fd {
            self.word = None;
        } else {
            self.end_word();
        }
        if matches!(self.peek(0), Some('>' | '|')) {
            self.at += 1;
        }
        if self.peek(0) == Some('&') {
            self.at += 1;
            // `2>&1` is one stream into another, and no file.
            if self.peek(0).is_some_and(|next| next.is_ascii_digit() || next == '-') {
                self.at += 1;
                return;
            }
        }
        if self.shell == Shell::Bash && self.peek(0) == Some('(') {
            return;
        }
        self.target = Target::Write;
    }

    fn input(&mut self) {
        self.end_word();
        if self.shell == Shell::Power && self.peek(0) == Some('#') {
            while self.peek(0).is_some() && !(self.peek(0) == Some('#') && self.peek(1) == Some('>')) {
                self.at += 1;
            }
            self.at += 2;
        } else if self.shell == Shell::Bash && self.peek(0) == Some('<') && self.peek(1) != Some('<') {
            self.at += 1;
            let tabs = self.peek(0) == Some('-');
            self.at += usize::from(tabs);
            while matches!(self.peek(0), Some(' ' | '\t')) {
                self.at += 1;
            }
            let mut end = String::new();
            while let Some(letter) = self.peek(0).filter(|letter| !letter.is_whitespace() && !";|&<>()".contains(*letter)) {
                if !matches!(letter, '\'' | '"' | '\\') {
                    end.push(letter);
                }
                self.at += 1;
            }
            self.heres.push((end, tabs));
        } else {
            let text = self.peek(0) == Some('<');
            while self.peek(0) == Some('<') {
                self.at += 1;
            }
            if self.peek(0) != Some('(') {
                self.target = if text { Target::Said } else { Target::Read };
            }
        }
    }

    /// The lines `<<` feeds to the command before them: data, unless it is given to a shell.
    fn fed(&mut self) {
        for (end, tabs) in std::mem::take(&mut self.heres) {
            let mut body = String::new();
            while self.at < self.text.len() {
                let rest = &self.text[self.at..];
                let length = rest.iter().position(|letter| *letter == '\n').unwrap_or(rest.len());
                let line: String = rest[..length].iter().collect();
                self.at += length + 1;
                let line = line.trim_end_matches('\r');
                if (if tabs { line.trim_start_matches('\t') } else { line }) == end {
                    break;
                }
                body.push_str(line);
                body.push('\n');
            }
            self.simple.fed.push(body);
        }
    }

    /// Where the `)` that closes what is open here is, or the end. What `<<` feeds and what follows `#` are passed over:
    /// an apostrophe there opens nothing.
    fn closing(&self, from: usize) -> usize {
        let (mut at, mut open, mut quote) = (from, 1usize, None);
        let bash = self.shell == Shell::Bash;
        let mut heres: Vec<String> = vec![];
        while let Some(&letter) = self.text.get(at) {
            if bash && quote.is_none() {
                let next = |ahead: usize| self.text.get(at + ahead).copied();
                if letter == '<' && next(1) == Some('<') && next(2) != Some('<') && (at == 0 || self.text[at - 1] != '<') {
                    let rest = self.text[at + 2..].iter().skip_while(|c| matches!(c, ' ' | '\t' | '-' | '\'' | '"' | '\\'));
                    let end: String = rest.take_while(|c| c.is_alphanumeric() || **c == '_').collect();
                    if end.starts_with(|c: char| c.is_alphabetic() || c == '_') {
                        heres.push(end);
                        at += 2;
                        continue;
                    }
                }
                if letter == '#' && at > 0 && self.text[at - 1].is_whitespace() {
                    while self.text.get(at).is_some_and(|c| *c != '\n') {
                        at += 1;
                    }
                    continue;
                }
                if letter == '\n' && !heres.is_empty() {
                    for end in std::mem::take(&mut heres) {
                        while at < self.text.len() {
                            let line: String = self.text[at + 1..].iter().take_while(|c| **c != '\n').collect();
                            at += 1 + line.chars().count();
                            if line.trim() == end {
                                break;
                            }
                        }
                    }
                    continue;
                }
            }
            match (quote, letter) {
                (Some('"') | None, '\\') if self.shell == Shell::Bash => at += 1,
                (Some(mine), _) if mine == letter => quote = None,
                (Some(_), _) => {}
                (None, '\'' | '"') => quote = Some(letter),
                (None, '(') => open += 1,
                (None, ')') => {
                    open -= 1;
                    if open == 0 {
                        return at;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        self.text.len()
    }

    /// What is between here and its `)`, moving past it.
    fn within(&mut self) -> String {
        let end = self.closing(self.at);
        self.lost |= end >= self.text.len();
        let inside: String = self.text[self.at.min(end)..end].iter().collect();
        self.at = end + 1;
        inside
    }

    fn opens(&mut self) {
        // `(( a > b ))` compares.
        if self.shell == Shell::Bash && self.empty() && self.peek(0) == Some('(') {
            self.within();
            return;
        }
        if self.empty() && matches!(self.target, Target::Word) {
            self.items.push(Item::Into);
            return;
        }
        // Among the arguments it is something worked out, run first.
        let called = self.word.as_ref().or(self.simple.words.last()).and_then(|word| dotnet(&word.text));
        let inside = self.within();
        if let Some(method) = called {
            self.simple.calls.push((method, inside.clone()));
        }
        self.simple.inside.push(inside);
        self.odd();
    }

    fn dollar(&mut self) {
        match self.peek(0) {
            Some('(') => {
                self.at += 1;
                // `$((1 > 2))` is arithmetic.
                let sums = self.peek(0) == Some('(');
                let inside = self.within();
                let top = inside.split_whitespace().eq(["git", "rev-parse", "--show-toplevel"]);
                if !sums {
                    self.simple.inside.push(inside);
                }
                let first = self.word.as_ref().is_none_or(|word| word.text.is_empty() && !word.opaque);
                self.odd().top = top && first;
                self.push('$');
            }
            Some('{') => {
                self.word().expands = true;
                self.push('$');
                while let Some(letter) = self.next() {
                    self.push(letter);
                    if letter == '}' {
                        break;
                    }
                }
            }
            Some('\'') if self.shell == Shell::Bash => _ = self.odd(),
            next => {
                if next.is_some_and(|next| next.is_alphanumeric() || "_?@*#!-$".contains(next)) {
                    self.word().expands = true;
                }
                self.push('$');
            }
        }
    }

    fn backquoted(&mut self) {
        let mut inside = String::new();
        while let Some(letter) = self.next().filter(|letter| *letter != '`') {
            inside.push(letter);
        }
        self.simple.inside.push(inside);
        self.odd();
    }

    fn single(&mut self) {
        self.word();
        while let Some(letter) = self.next() {
            if letter != '\'' {
                self.push(letter);
            } else if self.shell == Shell::Power && self.peek(0) == Some('\'') {
                self.at += 1;
                self.push('\'');
            } else {
                return;
            }
        }
        self.lost = true;
    }

    fn double(&mut self) {
        self.word();
        while let Some(letter) = self.next() {
            match letter {
                '"' if self.shell == Shell::Power && self.peek(0) == Some('"') => {
                    self.at += 1;
                    self.push('"');
                }
                '"' => return,
                '\\' if self.shell == Shell::Bash && matches!(self.peek(0), Some('$' | '`' | '"' | '\\' | '\n')) => {
                    match self.next() {
                        Some('\n') | None => {}
                        Some(next) => self.push(next),
                    }
                }
                '`' if self.shell == Shell::Power => {
                    if let Some(next) = self.next() {
                        self.push(next);
                    }
                }
                '`' if self.shell == Shell::Bash => self.backquoted(),
                '$' if self.shell != Shell::Cmd => self.dollar(),
                _ => self.push(letter),
            }
        }
        self.lost = true;
    }

    /// `@'` to `'@` at the start of a line: all of it is one word.
    fn here_string(&mut self) {
        let Some(quote) = self.next() else { return };
        while self.next().is_some_and(|letter| letter != '\n') {}
        self.word();
        while let Some(letter) = self.next() {
            if letter == '\n' && self.peek(0) == Some(quote) && self.peek(1) == Some('@') {
                self.at += 2;
                return;
            }
            if letter == '$' && quote == '"' {
                self.word().expands = true;
            }
            self.push(letter);
        }
    }
}

/// `file.delete` for `[System.IO.File]::Delete`: a method of .NET that works on files, if that word calls one.
fn dotnet(word: &str) -> Option<String> {
    let word = word.to_lowercase();
    let (before, method) = word.rsplit_once("]::")?;
    let of = before.rsplit_once('[')?.1;
    let of = of.strip_prefix("system.").unwrap_or(of).strip_prefix("io.")?;
    matches!(of, "file" | "directory").then(|| format!("{of}.{method}"))
}

/// The top folder of the repository that folder is in, as `git rev-parse --show-toplevel` says it there.
fn top_of(folder: &str) -> Option<String> {
    let top = Path::new(folder).ancestors().find(|one| one.join(".git").exists())?;
    top.to_str().map(String::from)
}

/// What `rimraf` is given, when it is run through one of those that run a package.
fn rimraf_through<'a>(runner: &str, args: &'a [Word]) -> Option<&'a [Word]> {
    let plain = |mut rest: &'a [Word]| {
        while rest.first().is_some_and(|word| word.text.starts_with('-')) {
            rest = &rest[1..];
        }
        rest
    };
    let mut rest = plain(args);
    let asks = rest.first()?.text.as_str();
    if runner == "npm" && !matches!(asks, "exec" | "x") {
        return None;
    }
    if matches!(runner, "npm" | "pnpm" | "yarn") && matches!(asks, "exec" | "x" | "dlx") {
        rest = plain(&rest[1..]);
    }
    let (program, after) = rest.split_first()?;
    (program.text == "rimraf" || program.text.starts_with("rimraf@")).then_some(after)
}

// ---------------------------------------------------------------------------------------------
// Judging

struct Net<'a> {
    holds: &'a dyn Holds,
    /// The shell that reads what is being judged.
    shell: Shell,
    /// The folder the whole command started in.
    from: &'a str,
}

/// Where a redirection throws away what it is given.
fn nowhere(target: &str) -> bool {
    const NOWHERE: [&str; 6] = ["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty", "nul", "$null"];
    NOWHERE.iter().any(|one| one.eq_ignore_ascii_case(target)) || target.starts_with("/dev/fd/")
}

pub(super) fn flag(word: &Word) -> bool {
    word.text.len() > 1 && word.text.starts_with('-')
}

/// The arguments that are not flags, skipping what those in `valued` take. After `--` all of them are.
pub(super) fn operands<'a>(args: &'a [Word], valued: &[&str]) -> Vec<&'a Word> {
    let (mut out, mut rest, mut skip) = (vec![], false, false);
    for word in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if !rest && word.text == "--" {
            rest = true;
        } else if !rest && flag(word) {
            skip = valued.contains(&word.text.as_str());
        } else {
            out.push(word);
        }
    }
    out
}

/// What follows that flag, as `-o file`, `-ofile` or `--output=file`.
pub(super) fn value_of(args: &[Word], flags: &[&str]) -> Option<Word> {
    for (ix, word) in args.iter().enumerate() {
        for flag in flags {
            if word.text == *flag {
                return args.get(ix + 1).cloned();
            }
            let stuck = if flag.starts_with("--") { format!("{flag}=") } else { flag.to_string() };
            if let Some(rest) = word.text.strip_prefix(&stuck).filter(|rest| !rest.is_empty()) {
                return Some(Word { text: rest.to_string(), glob: None, ..word.clone() });
            }
        }
    }
    None
}

/// What short flags of those letters write to, also stuck behind others, as in `-sSLo file`. Letters in `valued` take
/// the rest of their word, so nothing after them is a flag.
fn written_with(args: &[Word], letters: &str, valued: &str) -> Vec<Word> {
    let mut out = vec![];
    for (ix, word) in args.iter().enumerate().filter(|(_, word)| flag(word) && !word.text.starts_with("--")) {
        for (at, letter) in word.text.char_indices().skip(1) {
            if letters.contains(letter) {
                let rest = &word.text[at + letter.len_utf8()..];
                out.extend(match rest {
                    "" => args.get(ix + 1).cloned(),
                    _ => Some(Word { text: rest.into(), glob: None, ..word.clone() }),
                });
            }
            if letters.contains(letter) || valued.contains(letter) {
                break;
            }
        }
    }
    out
}

/// Whether one of its short flags, alone or among others, is that letter.
fn has_letter(args: &[Word], letter: char) -> bool {
    args.iter().any(|word| flag(word) && !word.text.starts_with("--") && word.text[1..].contains(letter))
}

pub(super) fn has(args: &[Word], whole: &[&str]) -> bool {
    args.iter().any(|word| whole.iter().any(|one| word.text.eq_ignore_ascii_case(one)))
}

fn here() -> Word {
    Word { text: ".".into(), ..Word::default() }
}

/// The words of a command again, to be read as one more.
fn again(words: &[Word]) -> String {
    match words {
        [one] => one.text.clone(),
        _ => {
            let quoted = |word: &Word| match word.text.contains(char::is_whitespace) || word.text.is_empty() {
                true => format!("\"{}\"", word.text),
                false => word.text.clone(),
            };
            words.iter().map(quoted).collect::<Vec<_>>().join(" ")
        }
    }
}

impl Net<'_> {
    fn script(&self, text: &str, shell: Shell, mut at: Option<String>, depth: usize) -> bool {
        if depth > DEEPEST {
            return true;
        }
        let net = Net { holds: self.holds, shell, from: self.from };
        let (mut outer, mut pushed) = (vec![], vec![]);
        let (items, lost) = read(text, shell);
        if lost {
            return true;
        }
        for item in items {
            match item {
                Item::Into => outer.push(at.clone()),
                Item::Out => at = outer.pop().unwrap_or(at),
                Item::Run(simple) => {
                    if net.simple(simple, &mut at, &mut pushed, depth) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Whether what `word` names may be changed. With `removes`, it is taken away or moved.
    fn kept(&self, word: &Word, at: Option<&str>, removes: bool) -> bool {
        let Some(text) = self.holds.spelled(word, self.shell, at) else { return false };
        // `%TEMP%` is something else by the time `cmd` sees it.
        if text.matches('%').count() > 1 {
            return false;
        }
        let cwd = at.unwrap_or_default();
        let Some(glob) = word.glob else {
            return if removes { self.holds.lets_go(&text, cwd) } else { self.holds.allows(&text, cwd) };
        };
        let glob = if text == word.text { glob } else { text.find(['*', '?', '[']).unwrap_or(text.len()) };
        // A wildcard stands for what is in the folder before it. `.*` can stand for `..`.
        let cut = text.get(..glob).and_then(|before| before.rfind(['/', '\\'])).map_or(0, |ix| ix + 1);
        let (folder, rest) = text.split_at(cut);
        let climbs = rest.split(['/', '\\']).any(|part| part.starts_with('.'));
        let folder = if folder.is_empty() { "." } else { folder };
        let may = || match removes {
            true => self.holds.empties(folder, rest, self.shell, cwd),
            false => self.holds.allows(folder, cwd),
        };
        !climbs && may()
    }

    fn all_kept<'a>(&self, words: impl IntoIterator<Item = &'a Word>, at: Option<&str>, removes: bool) -> bool {
        words.into_iter().all(|word| self.kept(word, at, removes))
    }

    /// Where a `cd` to that word leads, if it can be told.
    fn goes(&self, to: Option<&Word>, at: Option<&str>) -> Option<String> {
        let word = to.filter(|word| word.glob.is_none() && word.text != "-")?;
        let top = self.holds.follows() && word.top && word.text.starts_with('$') && word.text.matches('$').count() == 1;
        let text = match top {
            true => format!("{}{}", top_of(at?)?, &word.text[1..]),
            false => self.holds.spelled(word, self.shell, at)?,
        };
        let cwd = at.unwrap_or_default();
        // As it was written, not where its links lead: that is where `..` is taken from.
        let (drive, names) = parts(&text, cwd)?;
        let there = real(&text, cwd)?;
        if !there.is_dir() && (there.exists() || !self.holds.enters(&text, cwd)) {
            return None;
        }
        Some(format!("{drive}:\\{}", names.join("\\")))
    }

    fn simple(
        &self,
        simple: Simple,
        at: &mut Option<String>,
        pushed: &mut Vec<Option<String>>,
        depth: usize,
    ) -> bool {
        let shell = self.shell;
        if depth > DEEPEST || simple.inside.iter().any(|inside| self.script(inside, shell, at.clone(), depth + 1)) {
            return true;
        }
        let follows = self.holds.follows();
        let called = |(method, args): &(String, String)| self.holds.calls(method, args, at.as_deref(), self.from);
        if follows && simple.calls.iter().any(called) {
            return true;
        }
        let here_at = at.clone();
        let writes = |word: &Word| !nowhere(&word.text) && !self.kept(word, here_at.as_deref(), false);
        if simple.writes.iter().any(writes) {
            return true;
        }
        // `$env:NAME = value`, however it is spaced.
        if follows && shell == Shell::Power && self.sets_variable(&simple.words, at.as_deref()) {
            return true;
        }
        let mut typed = Cow::Borrowed(&simple.words[..]);
        // `$x=git push`, with no spaces around it.
        if follows
            && shell == Shell::Power
            && let Some((name, rest)) = typed.first().and_then(|first| first.text.split_once('='))
            && name.starts_with('$')
            && !rest.is_empty()
        {
            let rest = rest.to_string();
            let first = &mut typed.to_mut()[0];
            (first.expands, first.text) = (rest.contains('$'), rest);
        }
        // `$x += command` and `foreach ($x in command`: what comes after runs too.
        if follows
            && shell == Shell::Power
            && typed.first().is_some_and(|first| first.text.starts_with('$'))
            && let Some(second) = typed.get(1).map(|word| word.text.to_lowercase())
        {
            const SETS: [&str; 7] = ["+=", "-=", "*=", "/=", "%=", "??=", "="];
            let stuck = SETS.iter().find(|sets| second.len() > sets.len() && second.starts_with(*sets));
            if second == "in" || SETS[..6].contains(&second.as_str()) {
                typed.to_mut().drain(..2);
            } else if let Some(sets) = stuck {
                let words = typed.to_mut();
                words.remove(0);
                let rest = words[0].text[sets.len()..].to_string();
                (words[0].expands, words[0].text) = (rest.contains('$'), rest);
            }
        }
        let mut words = &typed[..];
        // What comes in front of the command: keywords, variables set for it and programs that run it.
        loop {
            let Some(first) = words.first() else { break };
            let text = first.text.as_str();
            let skip = match text {
                _ if shell == Shell::Power && text.starts_with('$') => {
                    if words.get(1).is_some_and(|word| word.text == "=") { 2 } else { return false }
                }
                "if" | "then" | "else" | "elif" | "do" | "while" | "until" | "!" | "time" => 1,
                _ if shell == Shell::Bash && assigns(text) => 1,
                "call" | "start" if follows && shell == Shell::Cmd => 1,
                "sudo" | "doas" | "command" | "builtin" | "exec" | "nohup" | "setsid" | "stdbuf" | "nice" | "ionice"
                | "env" | "timeout" | "winpty" => {
                    let mut skip = 1;
                    while words.get(skip).is_some_and(|word| flag(word) || assigns(&word.text)) {
                        let valued = follows && text == "timeout" && matches!(words[skip].text.as_str(), "-s" | "-k");
                        skip += if words[skip].text == "-n" || valued { 2 } else { 1 };
                    }
                    // `timeout 5 rm`: the time comes first.
                    skip + usize::from(text == "timeout")
                }
                _ => break,
            };
            words = words.get(skip..).unwrap_or_default();
        }
        let here_at = at.as_deref();
        let before = &typed[..typed.len() - words.len()];
        let Some((program, args)) = words.split_first() else {
            let run = Run { name: "", args: &[], reads: &simple.reads, before, at: here_at, shell, git: None };
            return self.holds.sees(&run).unwrap_or(false);
        };
        let name = program.text.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
        // A program in a folder that a variable names is still known by its own name.
        let name = if program.expands && name.contains('$') { String::new() } else { name };
        let exe = name.ends_with(".exe");
        let mut name = [".exe", ".cmd", ".bat"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name);
        // PowerShell's short names for its own.
        if shell == Shell::Power && !exe {
            name = match name {
                "rm" | "ri" | "del" | "erase" | "rd" | "rmdir" => "remove-item",
                "mv" | "mi" | "move" => "move-item",
                "cp" | "cpi" | "copy" => "copy-item",
                "ren" | "rni" => "rename-item",
                "sc" => "set-content",
                "ac" => "add-content",
                "clc" => "clear-content",
                "ni" | "mkdir" | "md" => "new-item",
                "tee" => "tee-object",
                "iwr" | "wget" | "curl" => "invoke-webrequest",
                "irm" => "invoke-restmethod",
                "epcsv" => "export-csv",
                "si" => "set-item",
                "cd" | "chdir" | "sl" => "set-location",
                other => other,
            };
        }
        // Flags of `cmd` start with a slash.
        let all = args;
        let unflagged: Vec<Word>;
        let args = if shell == Shell::Cmd {
            let flags = |word: &&Word| !(word.text.starts_with('/') && word.text.len() <= 3);
            unflagged = args.iter().filter(flags).cloned().collect();
            &unflagged[..]
        } else {
            args
        };
        let git = (name == "git").then(|| self.git_call(args, here_at)).flatten();
        // With the flags of `cmd` too: some of them say what is left out.
        let run = Run { name, args: all, reads: &simple.reads, before, at: here_at, shell, git };
        if let Some(stop) = self.holds.sees(&run) {
            return stop;
        }
        if program.expands {
            return false;
        }
        // What `xargs` runs is a command as any other, with words that are not known.
        if follows && name == "xargs" && xargs_runs(args).first().is_some_and(|run| !run.text.ends_with("xargs")) {
            let unknown = Word { text: "$".into(), expands: true, opaque: true, ..Word::default() };
            let words = xargs_runs(args).iter().cloned().chain([unknown]).collect();
            if self.simple(Simple { words, ..Simple::default() }, &mut at.clone(), &mut vec![], depth + 1) {
                return true;
            }
        }
        let here_at = at.as_deref();
        let changes = |words: Vec<&Word>, removes: bool| !self.all_kept(words, here_at, removes);
        match name {
            "cd" | "chdir" | "pushd" | "set-location" | "push-location" => {
                let to = args.iter().find(|word| !flag(word));
                let went = self.goes(to, here_at);
                if follows && matches!(name, "pushd" | "push-location") {
                    pushed.push(at.clone());
                }
                *at = went;
                false
            }
            "popd" | "pop-location" => {
                *at = if follows { pushed.pop().flatten() } else { None };
                false
            }
            "rm" | "rmdir" | "unlink" | "shred" | "del" | "erase" | "rd" => changes(operands(args, &[]), true),
            "mv" | "move" => {
                let mut all = operands(args, &[]);
                if let Some(folder) = args.iter().find_map(|word| word.text.strip_prefix("--target-directory=")) {
                    let folder = Word { text: folder.into(), ..Word::default() };
                    return !self.kept(&folder, here_at, false) || changes(all, true);
                }
                let last = all.pop();
                last.is_none_or(|last| !self.kept(last, here_at, false)) || changes(all, true)
            }
            "cp" | "install" | "rsync" | "scp" | "copy" | "xcopy" => {
                let all = operands(args, &[]);
                match value_of(args, &["-t", "--target-directory"]) {
                    Some(folder) if name == "cp" || name == "install" => !self.kept(&folder, here_at, false),
                    _ if all.len() < 2 => true,
                    _ => all.last().is_some_and(|last| !self.kept(last, here_at, false)),
                }
            }
            "robocopy" => operands(args, &[]).get(1).is_none_or(|to| !self.kept(to, here_at, false)),
            "ln" => {
                let all = operands(args, &[]);
                // A second name for a file outside, as a hard link is, would let it be written from inside.
                let hard = !has_letter(args, 's') && !has(args, &["--symbolic"]);
                match all.split_last() {
                    Some((link, targets)) if !targets.is_empty() => {
                        !self.kept(link, here_at, false) || hard && changes(targets.to_vec(), false)
                    }
                    _ => !self.kept(&here(), here_at, false),
                }
            }
            "mklink" => true,
            "mkdir" | "md" => changes(operands(args, &["-m", "--mode"]), false),
            "touch" => changes(operands(args, &["-d", "-t", "-r", "--date", "--reference"]), false),
            "truncate" => changes(operands(args, &["-s", "-r", "--size", "--reference"]), false),
            "tee" => changes(operands(args, &[]).into_iter().filter(|word| !nowhere(&word.text)).collect(), false),
            "ren" | "rename" => operands(args, &[]).first().is_some_and(|file| !self.kept(file, here_at, true)),
            "sed" => {
                let in_place = args.iter().any(|word| {
                    let short = flag(word) && !word.text.starts_with("--");
                    word.text.starts_with("--in-place") || short && word.text.contains('i')
                });
                let given = has(args, &["-e", "-f"]) || args.iter().any(|word| word.text.starts_with("--expression"));
                let files = operands(args, &["-e", "-f", "--expression", "--file"]);
                // Without `-e`, the first of them is what to do, not a file.
                in_place && changes(files.into_iter().skip(usize::from(!given)).collect(), false)
            }
            "perl" => {
                let in_place = args.iter().any(|word| flag(word) && word.text.starts_with("-") && {
                    let letters = &word.text[1..];
                    letters.find('i').is_some_and(|i| letters.find('e').is_none_or(|e| i < e))
                });
                in_place && changes(operands(args, &["-e", "-pe", "-ne", "-E"]), false)
            }
            "dd" => {
                let out = args.iter().find_map(|word| Some((word, word.text.strip_prefix("of=")?)));
                out.is_some_and(|(word, to)| {
                    let to = Word { text: to.into(), glob: None, ..word.clone() };
                    !nowhere(&to.text) && !self.kept(&to, here_at, false)
                })
            }
            "patch" if follows => !has(args, &["--dry-run"]) && !self.patches_here(args, &simple.reads, here_at),
            // Which files it changes is in the patch, not here.
            "patch" => !has(args, &["--dry-run"]),
            "rimraf" if follows => changes(operands(args, &[]), true),
            "npx" | "bunx" | "pnpm" | "yarn" | "npm" if follows => {
                rimraf_through(name, args).is_some_and(|args| changes(operands(args, &[]), true))
            }
            "git" => self.git(args, here_at),
            "curl" => {
                const VALUED: &str = "bdeFhmrtuwxyzACEHKPQTUXY";
                let long = ["--output", "--cookie-jar", "--dump-header", "--trace", "--trace-ascii", "--output-dir"];
                let named = long.iter().filter_map(|flag| value_of(args, &[flag]));
                let mut named = named.chain(written_with(args, "ocD", VALUED));
                let elsewhere = named.any(|to| to.text != "-" && !nowhere(&to.text) && !self.kept(&to, here_at, false));
                let by_its_name = has(args, &["--remote-name", "--remote-name-all"]) || has_letter(args, 'O');
                elsewhere || by_its_name && !self.kept(&here(), here_at, false)
            }
            "sort" => {
                let long = value_of(args, &["--output"]);
                let mut named = long.into_iter().chain(written_with(args, "o", "ktST"));
                named.any(|to| !nowhere(&to.text) && !self.kept(&to, here_at, false))
            }
            // They put the packed or unpacked file in the place of the one named.
            "gzip" | "gunzip" | "bzip2" | "bunzip2" | "xz" | "unxz" | "zstd" | "unzstd" => {
                let only_reads = has(args, &["--stdout", "--list", "--test", "--to-stdout"])
                    || ['c', 'l', 't'].iter().any(|letter| has_letter(args, *letter));
                !only_reads && changes(operands(args, &["-S", "-o"]), false)
            }
            "awk" | "gawk" => {
                let in_place = args.iter().any(|word| matches!(word.text.as_str(), "-iinplace" | "--include=inplace"))
                    || args.windows(2).any(|two| matches!(two[0].text.as_str(), "-i" | "--include") && two[1].text == "inplace");
                let given = args.iter().any(|word| word.text.starts_with("-f"));
                let files = operands(args, &["-i", "--include", "-v", "-F", "-f"]);
                // Without `-f`, the first of them is the program.
                in_place && changes(files.into_iter().skip(usize::from(!given)).collect(), false)
            }
            "wget" => {
                if has(args, &["--spider"]) {
                    return false;
                }
                // Its flags can come stuck together, as in `-qO-`.
                let out = args.iter().enumerate().find_map(|(ix, word)| {
                    let rest = if let Some(rest) = word.text.strip_prefix("--output-document=") {
                        rest
                    } else if flag(word) && !word.text.starts_with("--") {
                        &word.text[word.text.find('O')? + 1..]
                    } else {
                        return None;
                    };
                    match rest {
                        "" => args.get(ix + 1).cloned(),
                        _ => Some(Word { text: rest.into(), ..word.clone() }),
                    }
                });
                let folder = value_of(args, &["-P", "--directory-prefix"]);
                let to = out.or(folder).unwrap_or_else(here);
                to.text != "-" && !nowhere(&to.text) && !self.kept(&to, here_at, false)
            }
            "tar" => {
                // Its first word is its flags, with or without the dash.
                let flags = args.first().map(|word| word.text.trim_start_matches('-')).unwrap_or_default();
                if flags.contains('x') || has(args, &["--extract", "--get"]) {
                    let to = value_of(args, &["-C", "--directory"]).unwrap_or_else(here);
                    !self.kept(&to, here_at, false)
                } else if flags.contains(['c', 'r', 'u']) || has(args, &["--create"]) {
                    let file = match flags.ends_with('f') {
                        true => args.get(1).cloned(),
                        false => value_of(args, &["-f", "--file"]),
                    };
                    file.is_some_and(|file| file.text != "-" && !self.kept(&file, here_at, false))
                } else {
                    false
                }
            }
            "unzip" => {
                let looks = ["-l", "-t", "-v", "-p", "-Z"].iter().any(|one| args.iter().any(|word| word.text == *one));
                let to = value_of(args, &["-d"]).unwrap_or_else(here);
                !looks && !self.kept(&to, here_at, false)
            }
            "find" => {
                let runs = args.iter().enumerate().any(|(ix, word)| match word.text.as_str() {
                    "-delete" | "-fprint" | "-fprintf" | "-fls" => true,
                    "-exec" | "-execdir" | "-ok" | "-okdir" => args.get(ix + 1).is_some_and(|run| writer(&run.text, &args[ix + 2..])),
                    _ => false,
                });
                let starts: Vec<&Word> =
                    args.iter().take_while(|word| !flag(word) && !matches!(word.text.as_str(), "!" | "(")).collect();
                let dot = here();
                runs && changes(if starts.is_empty() { vec![&dot] } else { starts }, false)
            }
            // What it gives the command is not known.
            "xargs" => xargs_runs(args).split_first().is_some_and(|(run, args)| writer(&run.text, args)),
            "bash" | "sh" | "zsh" | "dash" => {
                let given = args.iter().position(|word| flag(word) && !word.text.starts_with("--") && word.text.ends_with('c'));
                let script = given.and_then(|ix| args.get(ix + 1)).map(|word| word.text.clone());
                let said = simple.said.iter().filter(|_| follows).map(|word| &word.text);
                let scripts = script.iter().chain(&simple.fed).chain(said);
                scripts.into_iter().any(|script| self.script(script, Shell::Bash, at.clone(), depth + 1))
            }
            "cmd" => {
                let given = args.iter().position(|word| matches!(word.text.to_lowercase().as_str(), "/c" | "//c" | "/k"));
                let rest = given.map(|ix| again(&args[ix + 1..]));
                rest.is_some_and(|rest| self.script(&rest, Shell::Cmd, at.clone(), depth + 1))
            }
            "powershell" | "pwsh" => {
                let mut rest = args;
                while let Some(word) = rest.first().filter(|word| word.text.starts_with(['-', '/'])) {
                    let name = word.text[1..].to_lowercase();
                    if !name.is_empty() && "encodedcommand".starts_with(&name) || name == "ec" {
                        return true;
                    }
                    if !name.is_empty() && "command".starts_with(&name) {
                        rest = &rest[1..];
                        break;
                    }
                    // A script file is a program like any other.
                    if !name.is_empty() && "file".starts_with(&name) {
                        return false;
                    }
                    let takes = ["executionpolicy", "ep", "windowstyle", "version", "workingdirectory"];
                    rest = rest.get(if takes.contains(&name.as_str()) { 2 } else { 1 }..).unwrap_or_default();
                }
                let scripts = (!rest.is_empty()).then(|| again(rest)).into_iter().chain(simple.fed.iter().cloned());
                scripts.into_iter().any(|script| self.script(&script, Shell::Power, at.clone(), depth + 1))
            }
            "eval" => self.script(&again(args), shell, at.clone(), depth + 1),
            "iex" | "invoke-expression" if follows => self.script(&again(args), Shell::Power, at.clone(), depth + 1),
            _ => self.cmdlet(name, args, here_at),
        }
    }

    /// `patch` changes what the diff names, under the folder it runs in, and takes no name that leads out of it. So with a
    /// diff from a file it is held to that folder, to what it is told to write, and to the file it is told to change.
    fn patches_here(&self, args: &[Word], reads: &[Word], at: Option<&str>) -> bool {
        const VALUED: [&str; 18] = [
            "-i", "--input", "-d", "--directory", "-o", "--output", "-r", "--reject-file", "-p", "--strip", "-B",
            "--prefix", "-D", "--ifdef", "-F", "--fuzz", "-z", "--suffix",
        ];
        let folder = value_of(args, &["-d", "--directory"]);
        if !self.kept(&folder.clone().unwrap_or_else(here), at, false) {
            return false;
        }
        let under = folder.map_or_else(|| at.map(String::from), |folder| self.goes(Some(&folder), at));
        let under = under.as_deref();
        let files = operands(args, &VALUED);
        let from_a_file = !reads.is_empty() || value_of(args, &["-i", "--input"]).is_some() || files.len() == 2;
        let writes = ["-o", "--output", "-r", "--reject-file", "-B", "--prefix"];
        let writes = writes.iter().filter_map(|flag| value_of(args, &[flag]));
        from_a_file
            && writes.into_iter().all(|to| self.kept(&to, under, false))
            && files.first().is_none_or(|file| self.kept(file, under, false))
    }

    /// Whether those words of PowerShell set a variable of the environment that is not to be.
    fn sets_variable(&self, words: &[Word], at: Option<&str>) -> bool {
        let env = |word: &Word| word.text.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("$env:"));
        if !words.first().is_some_and(env) {
            return false;
        }
        let mut said = String::new();
        for word in words.iter().take(3) {
            said.push_str(&word.text);
            if let Some((name, value)) = said[5..].split_once('=')
                && !value.is_empty()
            {
                let value = Word { text: value.into(), glob: None, ..word.clone() };
                return self.holds.sets(name, &value, self.shell, at);
            }
        }
        false
    }

    /// What comes before the command of `git`, and the command. Nothing, if there is none.
    fn git_call<'a>(&self, args: &'a [Word], at: Option<&str>) -> Option<GitCall<'a>> {
        let mut at = at.map(String::from);
        let (mut rest, mut folders, mut settings) = (args, vec![], vec![]);
        // What comes before the command.
        while let Some(word) = rest.first().filter(|word| word.text.starts_with('-')) {
            let takes = match word.text.as_str() {
                "-C" => {
                    at = self.goes(rest.get(1), at.as_deref());
                    2
                }
                "-c" => {
                    settings.extend(rest.get(1).map(|word| word.text.as_str()));
                    2
                }
                "--git-dir" | "--work-tree" => {
                    folders.extend(rest.get(1).cloned());
                    2
                }
                text => {
                    if let Some(folder) = text.strip_prefix("--git-dir=").or(text.strip_prefix("--work-tree=")) {
                        folders.push(Word { text: folder.into(), glob: None, ..word.clone() });
                    }
                    1
                }
            };
            rest = rest.get(takes..).unwrap_or_default();
        }
        let (command, args) = rest.split_first()?;
        Some(GitCall { at, folders, settings, command: &command.text, args })
    }

    fn git(&self, args: &[Word], at: Option<&str>) -> bool {
        let Some(GitCall { at, folders, command, args, .. }) = self.git_call(args, at) else { return false };
        let elsewhere = !folders.is_empty();
        let at = at.as_deref();
        let here = here();
        let kept = |words: Vec<&Word>, removes: bool| {
            !elsewhere && !words.is_empty() && self.all_kept(words, at, removes)
        };
        match command {
            "checkout" => {
                let after = args.iter().position(|word| word.text == "--").map(|ix| &args[ix + 1..]);
                !kept(after.unwrap_or_default().iter().collect(), false)
            }
            "restore" => !kept(operands(args, &["-s", "--source"]), false),
            "clean" => {
                let only_says = has(args, &["--dry-run"]) || has_letter(args, 'n');
                let mut paths = operands(args, &["-e", "--exclude"]);
                if paths.is_empty() {
                    paths.push(&here);
                }
                !only_says && !kept(paths, false)
            }
            "rm" => !has(args, &["--cached", "-n", "--dry-run"]) && !kept(operands(args, &[]), true),
            "mv" => !has(args, &["-n", "--dry-run"]) && !kept(operands(args, &[]), false),
            "stash" => !matches!(args.first().map(|word| word.text.as_str()), Some("list" | "show")),
            "apply" => {
                let only_says = has(args, &["--check", "--stat", "--numstat", "--summary"]) && !has(args, &["--apply"]);
                !only_says
            }
            "worktree" => {
                let paths = operands(args, &["-b", "-B"]);
                match paths.split_first() {
                    Some((what, paths)) if what.text == "add" => !kept(paths.iter().take(1).copied().collect(), false),
                    Some((what, paths)) if matches!(what.text.as_str(), "remove" | "move") => !kept(paths.to_vec(), true),
                    _ => false,
                }
            }
            "clone" => {
                let all = operands(args, &["-b", "--branch", "--depth", "-o", "--origin"]);
                !kept(vec![all.get(1).copied().unwrap_or(&here)], false)
            }
            "init" => !kept(vec![operands(args, &["-b", "--initial-branch"]).first().copied().unwrap_or(&here)], false),
            "reset" | "merge" | "rebase" | "pull" | "revert" | "cherry-pick" | "switch" | "am" | "checkout-index"
            | "read-tree" => true,
            _ => false,
        }
    }

    /// PowerShell's own commands, with their named arguments.
    fn cmdlet(&self, name: &str, args: &[Word], at: Option<&str>) -> bool {
        let Params { named, placed } = params(args);
        let given = |names: &[&str]| given(&named, names).cloned();
        if named.iter().any(|one| one.0 == "whatif") {
            return false;
        }
        let at_place = |ix: usize| placed.get(ix).cloned().unwrap_or_default();
        let or_place = |names: &[&str], ix: usize| given(names).unwrap_or_else(|| at_place(ix));
        let kept = |words: &[Word], removes: bool| !words.is_empty() && self.all_kept(words, at, removes);
        let paths = ["path", "literalpath"];
        match name {
            "set-content" | "add-content" | "clear-content" | "set-item" | "clear-item" | "set-itemproperty"
            | "export-csv" | "export-clixml" => !kept(&or_place(&paths, 0), false),
            "out-file" => !kept(&or_place(&["filepath", "literalpath"], 0), false),
            "tee-object" => {
                let file = given(&["filepath", "literalpath"]);
                let to = if given(&["variable"]).is_some() { file } else { Some(file.unwrap_or_else(|| at_place(0))) };
                to.is_some_and(|to| !kept(&to, false))
            }
            "remove-item" => {
                let all = given(&paths).unwrap_or_else(|| placed.concat());
                !kept(&all, true)
            }
            "move-item" => {
                let (from, next) = match given(&paths) {
                    Some(from) => (from, 0),
                    None => (at_place(0), 1),
                };
                let to = given(&["destination"]).unwrap_or_else(|| match at_place(next) {
                    none if none.is_empty() => vec![here()],
                    some => some,
                });
                !kept(&from, true) || !kept(&to, false)
            }
            "copy-item" => {
                let next = usize::from(given(&paths).is_none());
                let to = given(&["destination"]).unwrap_or_else(|| match at_place(next) {
                    none if none.is_empty() => vec![here()],
                    some => some,
                });
                !kept(&to, false)
            }
            "rename-item" => !kept(&or_place(&paths, 0), true),
            "new-item" => {
                let folders = or_place(&["path"], 0);
                let targets = match given(&["name"]) {
                    Some(name) => {
                        let folders = if folders.is_empty() || given(&["path"]).is_none() && placed.is_empty() { vec![here()] } else { folders };
                        name.iter()
                            .flat_map(|name| folders.iter().map(move |folder| Word {
                                text: format!("{}\\{}", folder.text, name.text),
                                expands: folder.expands || name.expands,
                                ..Word::default()
                            }))
                            .collect()
                    }
                    None => folders,
                };
                let hard = given(&["itemtype", "type"]).is_some_and(|kind| {
                    kind.first().is_some_and(|kind| kind.text.eq_ignore_ascii_case("hardlink"))
                });
                !kept(&targets, false) || hard && !kept(&given(&["target", "value"]).unwrap_or_default(), false)
            }
            "invoke-webrequest" | "invoke-restmethod" | "start-bitstransfer" => {
                given(&["outfile", "destination"]).is_some_and(|to| !kept(&to, false))
            }
            "expand-archive" | "compress-archive" => {
                let to = given(&["destinationpath"]).unwrap_or_else(|| match at_place(1) {
                    none if none.is_empty() => vec![here()],
                    some => some,
                });
                !kept(&to, false)
            }
            _ => false,
        }
    }
}

/// The arguments of a PowerShell command: those with a name, and those that are known by their place.
pub(super) struct Params {
    /// Each name in lowercase, without its dash, with what was given to it.
    pub named: Vec<(String, Vec<Word>)>,
    pub placed: Vec<Vec<Word>>,
}

pub(super) fn params(args: &[Word]) -> Params {
    const SWITCHES: [&str; 12] = [
        "force", "recurse", "confirm", "whatif", "passthru", "nonewline", "append", "noclobber", "container",
        "verbose", "usebasicparsing", "notypeinformation",
    ];
    const VALUED: [&str; 18] = [
        "path", "literalpath", "filepath", "destination", "destinationpath", "name", "newname", "value", "itemtype",
        "type", "encoding", "filter", "include", "exclude", "outfile", "variable", "target", "delimiter",
    ];
    let (mut named, mut placed): (Vec<(String, Vec<Word>)>, Vec<Vec<Word>>) = (vec![], vec![]);
    // Whether the next word is the value of the last name.
    let mut waits = false;
    for word in args {
        if word.joined {
            let last = if waits || placed.is_empty() { named.last_mut().map(|one| &mut one.1) } else { placed.last_mut() };
            if let Some(last) = last {
                last.push(word.clone());
                continue;
            }
        }
        if flag(word) && !word.text[1..].starts_with(|letter: char| letter.is_ascii_digit()) {
            let (name, value) = word.text[1..].split_once(':').unwrap_or((&word.text[1..], ""));
            let name = name.to_lowercase();
            // Cut short it is a switch if only switches start that way, as `-r` and `-fo` do.
            let starts = |one: &&str| !name.is_empty() && one.starts_with(&name);
            let switch = SWITCHES.contains(&name.as_str()) || SWITCHES.iter().any(starts) && !VALUED.iter().any(starts);
            let value: Vec<Word> =
                (!value.is_empty()).then(|| Word { text: value.into(), glob: None, ..word.clone() }).into_iter().collect();
            waits = !switch && value.is_empty();
            named.push((name, value));
        } else if waits && named.last().is_some_and(|one| one.1.is_empty()) {
            if let Some(last) = named.last_mut() {
                last.1.push(word.clone());
            }
        } else {
            waits = false;
            placed.push(vec![word.clone()]);
        }
    }
    Params { named, placed }
}

/// What was given to the first of those names. Names can be cut short, as `-Dest`.
pub(super) fn given<'a>(named: &'a [(String, Vec<Word>)], names: &[&str]) -> Option<&'a Vec<Word>> {
    let asked = |one: &&(String, Vec<Word>)| !one.0.is_empty() && names.iter().any(|name| name.starts_with(&one.0));
    named.iter().find(asked).map(|one| &one.1)
}

/// What `xargs` runs, with its arguments: what comes after its own flags.
pub(super) fn xargs_runs(args: &[Word]) -> &[Word] {
    let mut skip = 0;
    while args.get(skip).is_some_and(flag) {
        skip += if matches!(args[skip].text.as_str(), "-I" | "-n" | "-P" | "-d" | "-L" | "-s" | "-E") { 2 } else { 1 };
    }
    args.get(skip..).unwrap_or_default()
}

/// `NAME=value` in front of a command.
pub(super) fn assigns(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else { return false };
    let name = name.strip_suffix('+').unwrap_or(name);
    name.starts_with(|letter: char| letter.is_ascii_alphabetic() || letter == '_')
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// Whether a command that `find` or `xargs` runs writes: what it is run on is not known here.
fn writer(run: &str, args: &[Word]) -> bool {
    const WRITERS: [&str; 10] = ["rm", "rmdir", "mv", "cp", "tee", "truncate", "shred", "unlink", "touch", "ln"];
    let name = run.rsplit(['/', '\\']).next().unwrap_or_default();
    let edits = matches!(name, "sed" | "perl") && args.iter().any(|word| flag(word) && word.text.contains('i'));
    // A shell run like this can do anything.
    WRITERS.contains(&name) || edits || matches!(name, "bash" | "sh" | "zsh")
}
