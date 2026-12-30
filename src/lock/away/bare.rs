//! Whether a Bash script has no command in it: it only moves, sets, counts or tests, so it can change nothing, and
//! OpenCode runs it without asking. Read as Bash reads it, and strict: what is not understood is taken for a command,
//! and so is whatever may run something from inside (`$(`, a backtick, `<(`) or write to a file.

/// What the script is made of.
#[derive(PartialEq)]
enum Piece {
    /// A word, as written.
    Word(String),
    /// `;`, a new line, `&`, `&&`, `|` or `||`.
    Next,
    Open,
    Close,
    /// `((…))` or `[[…]]`, which only count or test.
    Counts,
}

/// The words after which one more statement begins.
const BEFORE_A_STATEMENT: [&str; 9] = ["if", "then", "else", "elif", "while", "until", "do", "!", "{"];
/// The tests that read what a variable holds as arithmetic.
const READ_AS_NUMBERS: [&str; 7] = ["-eq", "-ne", "-lt", "-le", "-gt", "-ge", "-v"];

/// A longer script is not read: it is read by calling itself, and the AI writes it.
const LONGEST: usize = 4_000;

pub(super) fn has_no_command(script: &str) -> bool {
    if script.len() > LONGEST {
        return false;
    }
    let mut read = Reading { letters: script.chars().collect(), at: 0, pieces: vec![], counts: false, brackets: false };
    if read.all().is_none() {
        return false;
    }
    let mut told = Telling { pieces: &read.pieces, at: 0, counts: read.counts };
    let whole = told.list(&[]).is_some() && told.at == read.pieces.len();
    // What a variable holds, read as arithmetic, runs what is in a subscript of it: `x='a[$'; y='(rm a)]'` and `(($x$y))`.
    whole && !(told.counts && read.brackets)
}

fn is_name(word: &str) -> bool {
    let starts = word.starts_with(|letter: char| letter.is_ascii_alphabetic() || letter == '_');
    starts && word.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// The variables whose value Bash reads as arithmetic as they are given it.
const COUNTED: [&str; 4] = ["RANDOM", "SRANDOM", "OPTIND", "HISTCMD"];

/// Whether that word gives a variable a value. What is before the `=` is a name with nothing quoted in it.
fn assigns(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        is_name(name) && !COUNTED.contains(&name)
    })
}

/// The script, letter by letter. `None` from any of these: it runs or writes something, or cannot be read.
struct Reading {
    letters: Vec<char>,
    at: usize,
    pieces: Vec<Piece>,
    /// Something in it reads a variable as arithmetic.
    counts: bool,
    /// Some word of it holds a `[`.
    brackets: bool,
}

impl Reading {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.letters.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let letter = self.peek(0)?;
        self.at += 1;
        Some(letter)
    }

    /// Takes it, if it is what comes.
    fn takes(&mut self, letter: char) -> bool {
        let comes = self.peek(0) == Some(letter);
        self.at += usize::from(comes);
        comes
    }

    fn comment(&mut self) {
        while self.peek(0).is_some_and(|letter| letter != '\n') {
            self.at += 1;
        }
    }

    fn all(&mut self) -> Option<()> {
        // Whether what comes is the start of a statement, where `((` and `[[` mean what they do.
        let mut starts = true;
        while let Some(letter) = self.peek(0) {
            match letter {
                ' ' | '\t' => self.at += 1,
                '#' => self.comment(),
                '\n' | ';' | '|' => {
                    self.at += 1;
                    // `;;` belongs to `case`, which is not read.
                    if letter == ';' && self.peek(0) == Some(';') {
                        return None;
                    }
                    if letter == '|' && !self.takes('|') {
                        self.takes('&');
                    }
                    self.pieces.push(Piece::Next);
                    starts = true;
                }
                '&' if self.peek(1) != Some('>') => {
                    self.at += 1;
                    self.takes('&');
                    self.pieces.push(Piece::Next);
                    starts = true;
                }
                '&' | '<' | '>' => self.redirect()?,
                '(' => {
                    let of_for = self.pieces.last() == Some(&Piece::Word("for".into()));
                    if self.peek(1) == Some('(') && (starts || of_for) {
                        self.at += 2;
                        self.arithmetic(of_for)?;
                        self.pieces.push(Piece::Counts);
                        starts = false;
                    } else {
                        self.at += 1;
                        self.pieces.push(Piece::Open);
                        starts = true;
                    }
                }
                ')' => {
                    self.at += 1;
                    self.pieces.push(Piece::Close);
                    starts = false;
                }
                _ => {
                    let word = self.word()?;
                    // The number of what is redirected, as in `2>`.
                    if word.chars().all(|letter| letter.is_ascii_digit()) && matches!(self.peek(0), Some('<' | '>')) {
                        continue;
                    }
                    if starts && word == "[[" {
                        self.test()?;
                        self.pieces.push(Piece::Counts);
                        starts = false;
                    } else {
                        starts = starts && BEFORE_A_STATEMENT.contains(&word.as_str());
                        self.pieces.push(Piece::Word(word));
                    }
                }
            }
        }
        Some(())
    }

    /// Only what is thrown away, or goes where another one already goes: to `/dev/null`, or `>&2`.
    fn redirect(&mut self) -> Option<()> {
        let both = self.takes('&');
        if !self.takes('>') {
            return None;
        }
        let appends = self.takes('>');
        let joins = !both && !appends && self.takes('&');
        while matches!(self.peek(0), Some(' ' | '\t')) {
            self.at += 1;
        }
        let target = self.word()?;
        let number = joins && (target == "-" || target.chars().all(|letter| letter.is_ascii_digit()));
        (number || target == "/dev/null").then_some(())
    }

    /// One word, as written.
    fn word(&mut self) -> Option<String> {
        let from = self.at;
        while let Some(letter) = self.peek(0) {
            match letter {
                ' ' | '\t' | '\n' | ';' | '&' | '|' | ')' | '<' | '>' => break,
                // A list of values, as in `name=(a b)`.
                '(' => {
                    let before: String = self.letters[from..self.at].iter().collect();
                    if !(before.ends_with('=') && assigns(&before)) {
                        break;
                    }
                    self.array()?;
                }
                '\'' => self.single()?,
                '"' => self.double()?,
                '$' => self.dollar(false)?,
                '`' => return None,
                '\\' => self.escaped()?,
                _ => self.at += 1,
            }
        }
        let word: String = self.letters[from..self.at].iter().collect();
        self.brackets |= word.contains('[') && word != "[[";
        (!word.is_empty()).then_some(word)
    }

    /// At a `\`. One that joins two lines can put together what is not seen here.
    fn escaped(&mut self) -> Option<()> {
        self.at += 1;
        (!matches!(self.next()?, '\n' | '\r')).then_some(())
    }

    /// At a letter inside quotes, which is only text. It may be read again as arithmetic, so nothing that runs is let by.
    fn quoted(&mut self) -> Option<char> {
        let letter = self.next()?;
        let runs = letter == '`' || matches!(letter, '$' | '<' | '>') && self.peek(0) == Some('(');
        (!runs).then_some(letter)
    }

    fn single(&mut self) -> Option<()> {
        self.at += 1;
        while self.quoted()? != '\'' {}
        Some(())
    }

    fn double(&mut self) -> Option<()> {
        self.at += 1;
        loop {
            match self.peek(0)? {
                '"' => break self.at += 1,
                '\\' => self.escaped()?,
                '$' => self.dollar(true)?,
                _ => _ = self.quoted()?,
            }
        }
        Some(())
    }

    /// At a `$`.
    fn dollar(&mut self, quoted: bool) -> Option<()> {
        self.at += 1;
        match self.peek(0) {
            Some('(') => {
                if self.peek(1) != Some('(') {
                    return None;
                }
                self.at += 2;
                self.arithmetic(false)
            }
            Some('{') => self.braces(),
            // The old way of writing arithmetic.
            Some('[') => None,
            Some('\'') if !quoted => self.ansi(),
            _ => Some(()),
        }
    }

    /// `$'…'`, whose escapes by number can spell anything.
    fn ansi(&mut self) -> Option<()> {
        self.at += 1;
        loop {
            match self.quoted()? {
                '\'' => return Some(()),
                '\\' => {
                    let spelled = matches!(self.next()?, 'n' | 't' | 'r' | 'a' | 'b' | 'e' | 'E' | 'f' | 'v' | '?' | '\\' | '\'' | '"');
                    if !spelled {
                        return None;
                    }
                }
                _ => {}
            }
        }
    }

    /// `${…}`, of the kinds that only take a variable's text, also one of a list or a part of it by numbers written out.
    /// Not `${!name}`, `${name@P}`, `${name[i]}` or `${name:i}`, which read what a variable holds as a name, as
    /// arithmetic or as more to run.
    fn braces(&mut self) -> Option<()> {
        self.at += 1;
        if self.peek(0) == Some('#') && self.peek(1) != Some('}') {
            self.at += 1;
        }
        let first = self.next()?;
        if first.is_ascii_alphanumeric() || first == '_' {
            while self.peek(0).is_some_and(|letter| letter.is_ascii_alphanumeric() || letter == '_') {
                self.at += 1;
            }
        } else if !matches!(first, '@' | '*' | '#' | '?' | '$' | '-') {
            return None;
        }
        if self.takes('[') && !((self.takes('@') || self.takes('*') || self.number()) && self.takes(']')) {
            return None;
        }
        match self.next()? {
            '}' => return Some(()),
            ':' => match self.peek(0)? {
                '-' | '=' | '?' | '+' => self.at += 1,
                _ => return self.part(),
            },
            '-' | '=' | '?' | '+' | '#' | '%' | '/' | ',' | '^' => {}
            _ => return None,
        }
        loop {
            match self.peek(0)? {
                '}' => break self.at += 1,
                '\'' => self.single()?,
                '"' => self.double()?,
                '$' => self.dollar(false)?,
                '\\' => self.escaped()?,
                _ => _ = self.quoted()?,
            }
        }
        Some(())
    }

    /// Takes the digits that come. Whether there was any.
    fn number(&mut self) -> bool {
        let from = self.at;
        while self.peek(0).is_some_and(|letter| letter.is_ascii_digit()) {
            self.at += 1;
        }
        self.at > from
    }

    /// Past the `:` of `${name:2:7}`, up to the `}`.
    fn part(&mut self) -> Option<()> {
        loop {
            while self.takes(' ') {}
            self.takes('-');
            if !self.number() {
                return None;
            }
            if self.takes('}') {
                return Some(());
            }
            if !self.takes(':') {
                return None;
            }
        }
    }

    /// Past `((`, up to its `))`. One that does not close as it opened may be two lists of commands. `header`: it is the
    /// one of a `for`, with its `;`.
    fn arithmetic(&mut self, header: bool) -> Option<()> {
        self.counts = true;
        let mut inside = 0;
        loop {
            match self.next()? {
                '(' => inside += 1,
                ')' if inside > 0 => inside -= 1,
                ')' => return (self.next()? == ')').then_some(()),
                ';' if header => {}
                '$' if self.peek(0) == Some('(') && self.peek(1) != Some('(') => return None,
                '<' | '>' if self.peek(0) == Some('(') => return None,
                letter if letter.is_ascii_alphanumeric() || "_$+-*/%<>=!&|^~?:,#{} \t\r\n".contains(letter) => {}
                _ => return None,
            }
        }
    }

    /// Past `[[`, up to its `]]`.
    fn test(&mut self) -> Option<()> {
        loop {
            match self.peek(0)? {
                ' ' | '\t' | '\n' | '(' | ')' => self.at += 1,
                '#' => self.comment(),
                '&' | '|' if self.peek(1) == self.peek(0) => self.at += 2,
                '<' | '>' if self.peek(1) != Some('(') => self.at += 1,
                '&' | '|' | ';' | '<' | '>' => return None,
                _ => {
                    let word = self.word()?;
                    if word == "]]" {
                        return Some(());
                    }
                    self.counts |= READ_AS_NUMBERS.contains(&word.as_str());
                }
            }
        }
    }

    /// At the `(` of a list of values.
    fn array(&mut self) -> Option<()> {
        self.at += 1;
        loop {
            match self.peek(0)? {
                ' ' | '\t' | '\n' => self.at += 1,
                '#' => self.comment(),
                ')' => break self.at += 1,
                // `[i]=x`: what is in a subscript is arithmetic.
                '[' | '(' | ';' | '&' | '|' | '<' | '>' => return None,
                _ => _ = self.word()?,
            }
        }
        Some(())
    }
}

/// The statements. `None` from any of these: there is a command among them, or they are put together as is not read.
struct Telling<'a> {
    pieces: &'a [Piece],
    at: usize,
    counts: bool,
}

impl<'a> Telling<'a> {
    fn next(&mut self) -> Option<&'a Piece> {
        let piece = self.pieces.get(self.at)?;
        self.at += 1;
        Some(piece)
    }

    fn word(&self) -> Option<&'a str> {
        match self.pieces.get(self.at) {
            Some(Piece::Word(word)) => Some(word),
            _ => None,
        }
    }

    fn expect(&mut self, word: &str) -> Option<()> {
        (self.word() == Some(word)).then(|| self.at += 1)
    }

    fn skip_to_the_next(&mut self) -> bool {
        let from = self.at;
        while self.pieces.get(self.at) == Some(&Piece::Next) {
            self.at += 1;
        }
        self.at > from
    }

    /// Whether what comes is one of `ends`; `)` is the one of a `(`.
    fn ends(&self, ends: &[&str]) -> bool {
        match self.pieces.get(self.at) {
            Some(Piece::Close) => ends.contains(&")"),
            _ => self.word().is_some_and(|word| ends.contains(&word)),
        }
    }

    /// Statements one after another, up to one of `ends`, which is left there.
    fn list(&mut self, ends: &[&str]) -> Option<()> {
        loop {
            self.skip_to_the_next();
            if self.at == self.pieces.len() || self.ends(ends) {
                return Some(());
            }
            self.statement()?;
            if !self.skip_to_the_next() && self.at < self.pieces.len() && !self.ends(ends) {
                return None;
            }
        }
    }

    fn statement(&mut self) -> Option<()> {
        match self.next()? {
            Piece::Counts => Some(()),
            Piece::Open => {
                self.list(&[")"])?;
                (self.next()? == &Piece::Close).then_some(())
            }
            Piece::Word(word) => match word.as_str() {
                "!" => self.statement(),
                "{" => {
                    self.list(&["}"])?;
                    self.expect("}")
                }
                "if" => self.condition(),
                "while" | "until" => {
                    self.list(&["do"])?;
                    self.body()
                }
                "for" => self.each(),
                first => self.simple(first),
            },
            Piece::Next | Piece::Close => None,
        }
    }

    fn body(&mut self) -> Option<()> {
        self.expect("do")?;
        self.list(&["done"])?;
        self.expect("done")
    }

    fn condition(&mut self) -> Option<()> {
        loop {
            self.list(&["then"])?;
            self.expect("then")?;
            self.list(&["elif", "else", "fi"])?;
            if self.expect("elif").is_none() {
                break;
            }
        }
        if self.expect("else").is_some() {
            self.list(&["fi"])?;
        }
        self.expect("fi")
    }

    /// Past `for`.
    fn each(&mut self) -> Option<()> {
        match self.next()? {
            Piece::Counts => {}
            Piece::Word(name) if is_name(name) => {
                self.skip_to_the_next();
                if self.expect("in").is_some() {
                    while self.word().is_some() {
                        self.at += 1;
                    }
                }
            }
            _ => return None,
        }
        self.skip_to_the_next();
        self.body()
    }

    /// A statement that begins with that word: it moves, or says what variables hold.
    fn simple(&mut self, first: &str) -> Option<()> {
        let mut rest = vec![];
        while let Some(word) = self.word() {
            rest.push(word);
            self.at += 1;
        }
        let option = |word: &str| word.starts_with(['-', '+']);
        let bare = match first {
            "cd" => true,
            "export" | "readonly" | "declare" | "typeset" | "local" => {
                // A number, or a name of another variable: what is given is read as more than text.
                self.counts |= rest.iter().any(|word| option(word) && word.contains(['i', 'n']));
                rest.iter().all(|word| option(word) || is_name(word) || assigns(word))
            }
            "unset" => rest.iter().all(|word| matches!(*word, "-v" | "-f" | "-n") || is_name(word)),
            _ => assigns(first) && rest.iter().all(|word| assigns(word)),
        };
        bare.then_some(())
    }
}
