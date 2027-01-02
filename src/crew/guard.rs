//! The limits of a role, applied when kiri is asked for a permission. It has two answers and no third: a no, with why, or
//! nothing, and then the person is asked as always. It never says yes. So what it does not understand is not a hole: it
//! reaches the person.

use serde_json::Value;

use super::{Profile, Role};

/// Why kiri said no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum No {
    Edit,
    Command,
    Send,
    Address,
}

impl No {
    /// What the AI is told. Every one starts the same, which is how the chat knows it was a no and not a failure.
    pub fn sentence(self, role: Role) -> String {
        let why = match self {
            Self::Edit => "does not change files. Say in your answer what you would change.",
            Self::Command => "does not run what writes, deletes, installs or publishes. Use commands that only read.",
            Self::Send => "does not send data out or save what it downloads.",
            Self::Address => "may only reach this project's own local address, on the port in KIRI_PORT.",
        };
        format!("kiri said no. Your role ({}) {why}", role.name())
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Edit => "crew.no.edit",
            Self::Command => "crew.no.command",
            Self::Send => "crew.no.send",
            Self::Address => "crew.no.address",
        }
    }
}

/// Whether that role is kept from what is asked. `port` is the project's `KIRI_PORT`, if it has one.
pub fn judge(role: Role, profile: Profile, port: Option<u16>, tool: &str, input: &Value) -> Option<No> {
    judge_with_docker(role, profile, port, false, tool, input)
}

/// Same as `judge`, optionally allowing `host.docker.internal:KIRI_PORT` for `decepticon` MCP tools only.
pub fn judge_with_docker(
    role: Role,
    profile: Profile,
    port: Option<u16>,
    docker_host: bool,
    tool: &str,
    input: &Value,
) -> Option<No> {
    // An attack tool is held to this computer whoever uses it.
    if tool.to_lowercase().contains("decepticon") {
        return (!all_here_with_docker(input, port, docker_host)).then_some(No::Address);
    }
    if role == Role::Code {
        return None;
    }
    let security = role == Role::Review && profile == Profile::Security;
    // Who is held to local addresses, and whether also to nothing outside.
    let net = Net { port, held: security || role == Role::Web, only_here: security, read_only: role != Role::Web };
    match tool {
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Some(No::Edit),
        "Bash" | "PowerShell" | "Monitor" => command(input["command"].as_str().unwrap_or_default(), &net, 0),
        "WebFetch" => net.address(input["url"].as_str().unwrap_or_default()),
        "WebSearch" => security.then_some(No::Address),
        _ if tool.starts_with("mcp__") => {
            // The project's own memory is searched on this computer.
            let looks_up = !tool.starts_with("mcp__kiri__") && ["search", "fetch"].iter().any(|one| tool.to_lowercase().contains(one));
            if security && looks_up {
                return Some(No::Address);
            }
            urls_in(input, false).into_iter().find_map(|url| net.address(url))
        }
        _ => None,
    }
}

struct Net {
    port: Option<u16>,
    held: bool,
    only_here: bool,
    read_only: bool,
}

#[derive(Debug, PartialEq)]
enum Place {
    Here(u16),
    /// This computer written in a way that is not one of the three allowed, or with a name before an `@`.
    Disguised,
    Elsewhere,
}

impl Net {
    fn address(&self, address: &str) -> Option<No> {
        // With a variable in the host or its port, where it goes is not known. Further on it changes nothing.
        if !self.held || address.is_empty() || authority(address).2.contains(['$', '%']) {
            return None;
        }
        let no = match place(address) {
            // With no port of its own, what may reach nothing outside reaches nothing here either.
            Place::Here(at) => self.port.map_or(self.only_here, |port| port != at),
            Place::Disguised => true,
            Place::Elsewhere => self.only_here,
        };
        no.then_some(No::Address)
    }
}

/// The scheme of an address, whether it names someone before an `@`, and its host with the port.
fn authority(address: &str) -> (&str, bool, &str) {
    let (scheme, rest) = address.split_once("://").unwrap_or(("http", address));
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let (user, authority) = authority.rsplit_once('@').map_or((false, authority), |(_, after)| (true, after));
    (scheme, user, authority)
}

fn place(address: &str) -> Place {
    let (scheme, user, authority) = authority(address);
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']').map_or(authority.len(), |end| end + 1);
        (&authority[..end], authority[end..].strip_prefix(':'))
    } else if authority.matches(':').count() == 1 {
        authority.split_once(':').map_or((authority, None), |(host, port)| (host, Some(port)))
    } else {
        (authority, None)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let usual = if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("wss") { 443 } else { 80 };
    let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1");
    if local && !user {
        return match port.map(str::parse) {
            None => Place::Here(usual),
            Some(Ok(port)) => Place::Here(port),
            Some(Err(_)) => Place::Disguised,
        };
    }
    let hex = host.starts_with("0x");
    let numbers = !host.is_empty() && host.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.');
    let parts: Vec<&str> = host.split('.').collect();
    let plain = parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok() && (part.len() == 1 || !part.starts_with('0')));
    let loops = plain && matches!(parts[0], "127" | "0");
    if local || hex || host.starts_with('[') && (host.contains("::") || host.contains("0:0")) || host.ends_with(".localhost")
        || numbers && (!plain || loops)
    {
        return Place::Disguised;
    }
    Place::Elsewhere
}

/// Whether a word reads as somewhere to go, with its scheme or without.
fn looks(target: &str) -> bool {
    target.contains("://") || target.starts_with('[') || {
        let host = target.split(['/', ':']).next().unwrap_or_default();
        host.contains('.') || host.contains('@') || host.eq_ignore_ascii_case("localhost") || host.parse::<u64>().is_ok()
    }
}

/// Every address in there: a whole one anywhere, and one without its scheme in a field named for it.
fn urls_in(input: &Value, named: bool) -> Vec<&str> {
    const NAMED: [&str; 6] = ["url", "uri", "host", "address", "target", "endpoint"];
    match input {
        Value::String(said) if !said.contains(char::is_whitespace) => {
            // A path, or the number of a tab, is no address.
            let bare = named && looks(said) && !said.starts_with(['.', '/', '\\']) && said.parse::<u16>().is_err();
            if said.contains("://") || bare { vec![said] } else { vec![] }
        }
        Value::Array(many) => many.iter().flat_map(|one| urls_in(one, named)).collect(),
        Value::Object(fields) => fields
            .iter()
            .flat_map(|(name, one)| {
                let name = name.to_lowercase();
                urls_in(one, NAMED.iter().any(|wanted| name.contains(wanted)))
            })
            .collect(),
        _ => vec![],
    }
}

/// Whether an address targets the exact `host.docker.internal` bridge on `KIRI_PORT` with no userinfo or subdomains.
fn docker_bridge_here(address: &str, port: Option<u16>, port_said: Option<u64>) -> bool {
    let Some(kiri_port) = port else { return false };
    if address.contains(char::is_whitespace) {
        return false;
    }
    let (scheme, user, authority) = authority(address);
    if user || authority.matches(':').count() > 1 {
        return false;
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((host, port_str)) => (host, Some(port_str)),
        None => (authority, None),
    };
    if !host.eq_ignore_ascii_case("host.docker.internal") {
        return false;
    }
    match port_opt {
        Some(port_str) => port_str.parse::<u16>().ok() == Some(kiri_port),
        None => {
            let has_scheme = address.contains("://");
            (!has_scheme || scheme.eq_ignore_ascii_case("http")) && port_said == Some(kiri_port.into())
        }
    }
}

/// Whether every address and host in those arguments is this project on this computer.
#[allow(dead_code)]
fn all_here(input: &Value, port: Option<u16>) -> bool {
    all_here_with_docker(input, port, false)
}

/// Same as `all_here`, optionally allowing the exact `host.docker.internal:KIRI_PORT` bridge when opted in.
fn all_here_with_docker(input: &Value, port: Option<u16>, docker_host: bool) -> bool {
    const NAMES: [&str; 10] =
        ["host", "hosts", "hostname", "target", "targets", "url", "uri", "address", "ip", "domain"];
    fn walk(value: &Value, named: bool, port: Option<u16>, port_said: Option<u64>, docker_host: bool) -> bool {
        match value {
            Value::String(said) => {
                let lower = said.to_ascii_lowercase();
                let looks = said.contains("://")
                    || !said.contains(char::is_whitespace)
                        && (said.matches('.').count() == 3 || lower.contains("host.docker.internal"));
                if !named && !looks {
                    return true;
                }
                match place(said) {
                    // With no port in the address, the one said beside it counts.
                    Place::Here(at) => port.is_some_and(|port| at == port || port_said == Some(port.into()) && at == 80),
                    Place::Elsewhere if docker_host => docker_bridge_here(said, port, port_said),
                    _ => false,
                }
            }
            Value::Array(many) => many.iter().all(|one| walk(one, named, port, port_said, docker_host)),
            Value::Object(fields) => {
                let said = fields.get("port").and_then(|said| said.as_u64().or_else(|| said.as_str()?.parse().ok()));
                fields
                    .iter()
                    .all(|(name, one)| walk(one, NAMES.contains(&name.to_lowercase().as_str()), port, said, docker_host))
            }
            _ => true,
        }
    }
    walk(input, false, port, None, docker_host)
}

/// A command line cut into the commands in it, as far as a shell's marks say where each one starts.
#[derive(Default)]
struct Parsed {
    commands: Vec<Vec<String>>,
    /// What is run inside another, with `$(…)` or backticks.
    inside: Vec<String>,
    /// It sends output to a file.
    redirects: bool,
}

fn parse(line: &str) -> Parsed {
    let mut parsed = Parsed::default();
    let mut words: Vec<String> = vec![];
    let mut word = String::new();
    let mut started = false;
    let mut quote = None;
    // The next word is where the output goes.
    let mut to_file = false;
    let mut chars = line.chars().peekable();
    macro_rules! end_word {
        () => {
            if std::mem::take(&mut started) {
                let said = std::mem::take(&mut word);
                if std::mem::take(&mut to_file) {
                    let nowhere = ["/dev/null", "nul", "nul:", "$null"];
                    parsed.redirects |= !nowhere.contains(&said.to_lowercase().as_str());
                } else {
                    words.push(said);
                }
            }
        };
    }
    while let Some(c) = chars.next() {
        if quote == Some('\'') {
            if c == '\'' {
                quote = None;
            } else {
                word.push(c);
            }
            continue;
        }
        if c == '`' || c == '$' && chars.peek() == Some(&'(') {
            let mut inside = String::new();
            let mut deep = 0;
            let close = if c == '`' { '`' } else { ')' };
            if c == '$' {
                chars.next();
            }
            for next in chars.by_ref() {
                if next == close && deep == 0 {
                    break;
                }
                deep += i32::from(next == '(') - i32::from(next == ')');
                inside.push(next);
            }
            parsed.inside.push(inside);
            started = true;
            word.push('$');
            continue;
        }
        if quote == Some('"') {
            match c {
                '"' => quote = None,
                '\\' if matches!(chars.peek(), Some('"' | '\\')) => word.extend(chars.next()),
                _ => word.push(c),
            }
            continue;
        }
        match c {
            '\'' | '"' => (quote, started) = (Some(c), true),
            // A backslash is also how Windows writes a path: it only escapes what would be a mark.
            '\\' if matches!(chars.peek(), Some(';' | '"' | '\'' | '>' | '<' | '|' | '&')) => {
                word.extend(chars.next());
                started = true;
            }
            ' ' | '\t' | '\r' => {
                end_word!();
            }
            '>' => {
                // `2>` and `*>` name what is sent, and are no word of the command.
                if word == "*" || !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()) {
                    (word, started) = (String::new(), false);
                }
                end_word!();
                chars.next_if_eq(&'>');
                chars.next_if_eq(&'|');
                if chars.next_if_eq(&'&').is_some() && chars.peek().is_some_and(|next| next.is_ascii_digit() || *next == '-') {
                    chars.next();
                } else {
                    to_file = true;
                }
            }
            '<' => {
                end_word!();
            }
            '{' if chars.peek() == Some(&'}') => {
                chars.next();
                word.push_str("{}");
                started = true;
            }
            ';' | '|' | '&' | '\n' | '(' | ')' | '{' | '}' => {
                end_word!();
                if !words.is_empty() {
                    parsed.commands.push(std::mem::take(&mut words));
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    end_word!();
    if !words.is_empty() {
        parsed.commands.push(words);
    }
    parsed
}

/// Shared read-only/risky command check reusing the full Bash/PowerShell/cmd parser.
/// Returns `true` for any empty, unparseable, nested-substitution, mutating, redirected, or network-mutating command.
pub(crate) fn is_risky_command(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    let parsed = parse(trimmed);
    if parsed.redirects || !parsed.inside.is_empty() {
        return true;
    }
    let strict = Net { port: None, held: false, only_here: true, read_only: true };
    command(trimmed, &strict, 0).is_some()
}

fn command(line: &str, net: &Net, deep: u8) -> Option<No> {
    if deep > 4 {
        return None;
    }
    let parsed = parse(line);
    if parsed.redirects {
        return Some(No::Command);
    }
    let inside = parsed.inside.iter().find_map(|inside| command(inside, net, deep + 1));
    inside.or_else(|| parsed.commands.iter().find_map(|words| one(words, net, deep)))
}

/// The name of a program, however it was written.
fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    [".exe", ".cmd", ".bat"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name).to_string()
}

fn one(words: &[String], net: &Net, deep: u8) -> Option<No> {
    // What goes in front of a command: variables, and what only runs what follows.
    let mut from = 0;
    while let Some(word) = words.get(from) {
        let variable = word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        });
        let before = ["sudo", "env", "nohup", "time", "nice", "xargs", "command", "exec", "call", "then", "do", "else", "if", "while"];
        if !(variable || before.contains(&program(word).as_str()) || from > 0 && word.starts_with('-')) {
            break;
        }
        from += 1;
    }
    let (first, rest) = words[from..].split_first()?;
    let name = program(first);
    let low: Vec<String> = rest.iter().map(|word| word.to_lowercase()).collect();
    let has = |wanted: &[&str]| low.iter().any(|word| wanted.contains(&word.as_str()));
    let again = |from: usize| command(&rest.get(from..).unwrap_or_default().join(" "), net, deep + 1);
    let after = |mark: &dyn Fn(&str) -> bool| low.iter().position(|word| mark(word)).and_then(|at| again(at + 1));
    // Where its own words start, past the options of the program itself.
    let sub = || {
        let mut at = 0;
        while let Some(word) = rest.get(at) {
            if matches!(word.as_str(), "-C" | "-c" | "--git-dir" | "--work-tree" | "--config") {
                at += 2;
            } else if word.starts_with('-') || word.starts_with('+') {
                at += 1;
            } else {
                break;
            }
        }
        (low.get(at).map(String::as_str).unwrap_or_default(), low.get(at + 1).map(String::as_str).unwrap_or_default())
    };
    let writes = match name.as_str() {
        "bash" | "sh" | "zsh" | "dash" => return after(&|word| word.starts_with('-') && !word.starts_with("--") && word.ends_with('c')),
        "powershell" | "pwsh" => return after(&|word| word == "-c" || word.starts_with("-com")),
        "cmd" => return after(&|word| matches!(word, "/c" | "/k" | "//c")),
        "eval" | "iex" | "invoke-expression" => return again(0),
        "rm" | "rmdir" | "rd" | "del" | "erase" | "unlink" | "shred" | "mv" | "move" | "cp" | "copy" | "xcopy" | "robocopy"
        | "mkdir" | "md" | "touch" | "tee" | "truncate" | "dd" | "ln" | "chmod" | "chown" | "chgrp" | "icacls" | "attrib"
        | "patch" | "ren" | "rename" | "install" | "mklink" | "remove-item" | "ri" | "set-content" | "add-content" | "ac"
        | "clear-content" | "clc" | "out-file" | "new-item" | "ni" | "move-item" | "mi" | "copy-item" | "cpi" | "rename-item"
        | "rni" | "set-itemproperty" | "export-csv" | "export-clixml" | "tee-object" => true,
        "sed" | "perl" => low.iter().any(|word| word.starts_with("-i") || word.starts_with("--in-place")),
        "sort" => has(&["-o"]),
        "gofmt" => has(&["-w"]),
        "prettier" => has(&["--write", "-w"]),
        "eslint" => has(&["--fix"]),
        "rustfmt" => !has(&["--check"]),
        "find" => {
            let runs = low.iter().position(|word| matches!(word.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir"));
            if let Some(no) = runs.and_then(|at| one(&rest[at + 1..], net, deep + 1)) {
                return Some(no);
            }
            has(&["-delete", "-fprint", "-fprint0", "-fprintf", "-fls"])
        }
        "git" => {
            let (sub, next) = sub();
            match sub {
                "add" | "commit" | "push" | "pull" | "reset" | "checkout" | "switch" | "restore" | "merge" | "rebase" | "clean"
                | "rm" | "mv" | "apply" | "am" | "cherry-pick" | "revert" | "init" | "clone" | "gc" | "prune" | "update-ref"
                | "update-index" | "filter-branch" => true,
                "stash" => !matches!(next, "list" | "show"),
                "branch" => has(&["-d", "-m", "-c", "--delete", "--move", "--copy"]),
                "tag" => has(&["-d", "--delete"]),
                "worktree" | "remote" => matches!(next, "add" | "remove" | "rm" | "prune" | "move" | "set-url" | "rename"),
                _ => low.iter().any(|word| word == "--output" || word.starts_with("--output=")),
            }
        }
        "npm" | "pnpm" | "yarn" | "bun" => matches!(
            sub().0,
            "install" | "i" | "ci" | "add" | "remove" | "uninstall" | "rm" | "update" | "upgrade" | "publish" | "link" | "version"
        ),
        "cargo" => match sub().0 {
            "install" | "uninstall" | "publish" | "add" | "remove" | "rm" | "update" | "fix" | "new" | "init" | "clean" | "yank" => true,
            "fmt" => !has(&["--check"]),
            "clippy" => has(&["--fix"]),
            _ => false,
        },
        "pip" | "pip3" | "winget" | "choco" | "scoop" => matches!(sub().0, "install" | "uninstall" | "upgrade"),
        "gh" => matches!(sub(), ("pr", "merge" | "create" | "close") | ("release", "create" | "delete") | ("repo", "delete" | "create")),
        "curl" | "wget" | "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod" | "ssh" | "scp" | "sftp" | "nc" | "ncat"
        | "telnet" | "ping" | "nmap" | "http" | "https" | "test-netconnection" => return online(&name, rest, net),
        _ => false,
    };
    writes.then_some(No::Command)
}

/// The first letter of a bunch of short options that takes a value, what of the bunch is options, and the value written
/// against it: none, and the next word is the value.
fn short<'a>(word: &'a str, takes: &str) -> Option<(char, &'a str, &'a str)> {
    let bunch = word.strip_prefix('-').filter(|bunch| !bunch.starts_with('-'))?;
    let (at, letter) = bunch.char_indices().find(|(_, letter)| takes.contains(*letter))?;
    Some((letter, &bunch[..at], &bunch[at + letter.len_utf8()..]))
}

/// The short options of each program that take a value, by their case: in curl `-F` sends a form and `-f` takes nothing.
fn valued(name: &str) -> &'static str {
    match name {
        "curl" => "bcdemoruwxyzACDEFHKPQTUXYt",
        "wget" => "aABDeIilOoPQRtTUwX",
        "ssh" | "scp" | "sftp" => "bcDeEFIiJLlmOopPQRSWw",
        "ping" => "cilnsWw",
        "nc" | "ncat" => "ipqswx",
        "nmap" => "p",
        "http" | "https" => "ao",
        _ => "",
    }
}

/// Whether the word after that option is its value, and so not where the program goes.
fn takes_value(name: &str, word: &str) -> bool {
    const CURL: [&str; 39] = [
        "--header", "--data", "--data-raw", "--data-binary", "--data-urlencode", "--data-ascii", "--json", "--form",
        "--form-string", "--upload-file", "--output", "--output-dir", "--user-agent", "--referer", "--user", "--cookie",
        "--cookie-jar", "--max-time", "--write-out", "--connect-timeout", "--request", "--proxy", "--proxy-user",
        "--preproxy", "--resolve", "--connect-to", "--config", "--dump-header", "--cacert", "--capath", "--cert",
        "--key", "--retry", "--retry-delay", "--retry-max-time", "--max-redirs", "--limit-rate", "--range",
        "--interface",
    ];
    const WGET: [&str; 17] = [
        "--header", "--output-document", "--output-file", "--post-data", "--post-file", "--method", "--body-data",
        "--body-file", "--user-agent", "--tries", "--timeout", "--wait", "--directory-prefix", "--user", "--password",
        "--referer", "--execute",
    ];
    const POWERSHELL: [&str; 13] = [
        "-method", "-body", "-headers", "-contenttype", "-outfile", "-infile", "-useragent", "-timeoutsec",
        "-credential", "-proxy", "-maximumredirection", "-sessionvariable", "-websession",
    ];
    let long = |all: &[&str]| all.iter().any(|one| one.eq_ignore_ascii_case(word));
    match name {
        "curl" if word.starts_with("--") => long(&CURL),
        "wget" if word.starts_with("--") => long(&WGET),
        "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod" => long(&POWERSHELL),
        "test-netconnection" => word.eq_ignore_ascii_case("-port"),
        "nmap" if matches!(word, "-oN" | "-oX" | "-oG" | "-iL") => true,
        _ => short(word, valued(name)).is_some_and(|(_, _, attached)| attached.is_empty()),
    }
}

/// A program that goes to the network: what it saves, what it sends and where it goes.
fn online(name: &str, rest: &[String], net: &Net) -> Option<No> {
    let mut targets: Vec<String> = vec![];
    let (mut saves, mut sends) = (false, false);
    let mut skip = false;
    for (at, word) in rest.iter().enumerate() {
        let low = word.to_lowercase();
        // Said as the value of another option, so looked at before values are passed over.
        if net.only_here && name == "wget" && low.contains("_proxy=") {
            return Some(No::Address);
        }
        if std::mem::take(&mut skip) {
            continue;
        }
        let next = rest.get(at + 1).map(|next| next.to_lowercase()).unwrap_or_default();
        let thrown = |to: &str| matches!(to, "/dev/null" | "nul" | "-");
        let (letter, before, attached) = short(word, valued(name)).unwrap_or_default();
        // These send a name somewhere else than it says, or everything through another.
        let elsewhere = ["--resolve", "--connect-to", "--proxy", "--preproxy", "--socks"].iter().any(|one| low.starts_with(one))
            || name == "curl" && letter == 'x'
            || low == "-proxy";
        if net.only_here && elsewhere {
            return Some(No::Address);
        }
        if name == "curl" {
            let to = if attached.is_empty() { next.as_str() } else { attached };
            saves |= letter == 'o' && !thrown(to) || low == "--output" && !thrown(&next);
            // `-O` takes nothing, so it is among what comes before the first that does.
            let flags = if letter == char::default() { word.strip_prefix('-').unwrap_or_default() } else { before };
            saves |= !low.starts_with("--") && word.starts_with('-') && flags.contains('O') || low == "--remote-name";
            sends |= matches!(letter, 'd' | 'F' | 'T') || low == "--json" || low == "--upload-file";
            sends |= low.starts_with("--data") || low.starts_with("--form");
        }
        sends |= name == "wget" && ["--post-", "--body-"].iter().any(|one| low.starts_with(one));
        saves |= low == "-outfile";
        sends |= matches!(low.as_str(), "-body" | "-infile");
        let named = ["--request=", "--method="].iter().find_map(|one| low.strip_prefix(one));
        let method = match named {
            Some(method) => Some(method.to_string()),
            None if matches!(low.as_str(), "--request" | "--method" | "-method") => Some(next.clone()),
            None if name == "curl" && letter == 'X' => {
                Some(if attached.is_empty() { next.clone() } else { attached.to_lowercase() })
            }
            None => None,
        };
        if let Some(method) = method {
            sends |= !matches!(method.as_str(), "get" | "head" | "options");
        }
        if low.starts_with('-') || low.starts_with('/') {
            skip = takes_value(name, word);
            if let Some(url) = word.strip_prefix("--url=") {
                targets.push(url.to_string());
            }
        } else if let Some(last) = targets.last_mut().filter(|_| word.parse::<u16>().is_ok()) {
            // `nc localhost 3000`.
            if !last.trim_start_matches("http://").contains(':') {
                last.push_str(&format!(":{word}"));
            }
        } else {
            targets.push(word.clone());
        }
    }
    if name == "wget" && !rest.iter().any(|word| word == "--spider" || word == "-qO-" || word == "-O-") {
        saves = true;
    }
    if saves && net.read_only || sends && net.read_only && !targets.iter().all(|target| matches!(place(target), Place::Here(_))) {
        return Some(No::Send);
    }
    targets.iter().filter(|target| looks(target)).find_map(|target| net.address(target))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{No, Place, all_here, judge, judge_with_docker, place};
    use crate::crew::{Profile, Role};

    const READ_ONLY: [(Role, Profile); 4] = [
        (Role::Plan, Profile::General),
        (Role::Scout, Profile::General),
        (Role::Review, Profile::General),
        (Role::Review, Profile::Security),
    ];
    const PORT: Option<u16> = Some(27395);

    fn said(role: Role, profile: Profile, line: &str) -> Option<No> {
        judge(role, profile, PORT, "Bash", &json!({ "command": line }))
    }

    #[test]
    fn what_writes_is_a_no_however_it_is_written() {
        let lines = [
            "git diff; rm -rf x",
            "git status && del x",
            "git log || mv a b",
            "git diff\nrm x",
            "git diff > out.txt",
            "git diff >> out.txt",
            "git diff 2>err.txt",
            "git diff | tee out.txt",
            "echo $(rm x)",
            "echo \"`rm x`\"",
            "find . -name a -delete",
            "find . -exec rm {} \\;",
            "git diff --output=x.patch",
            "git -C . commit -m x",
            "git -c core.pager=cat push",
            "bash -c 'rm x'",
            "sh -lc \"git add .\"",
            "powershell -NoProfile -Command \"Remove-Item x\"",
            "cmd /c del x",
            "A=1 B=2 rm x",
            "sudo rm x",
            "ls | xargs rm",
            "Get-ChildItem | ForEach-Object { Remove-Item $_ }",
            "C:\\tools\\rm.exe x",
            "npm install left-pad",
            "cargo add serde",
            "cargo fmt",
            "sed -i s/a/b/ f",
            "git stash",
        ];
        for (role, profile) in READ_ONLY.into_iter().chain([(Role::Web, Profile::General)]) {
            for line in lines {
                assert_eq!(said(role, profile, line), Some(No::Command), "{role:?} {line}");
            }
        }
    }

    #[test]
    fn what_is_not_clearly_wrong_reaches_the_person() {
        let lines = [
            "git diff --stat",
            "git diff 2>&1",
            "git log > /dev/null",
            "git diff --ext-diff",
            "git diff --no-index a b",
            "git -c core.pager=evil.sh diff",
            "GIT_EXTERNAL_DIFF=x git diff",
            "rg --pre ./run.sh x",
            "cargo --config target.runner='x' check",
            "cargo test",
            "cargo check",
            "npm test",
            "grep \"a > b; rm\" src",
            "grep -r 'https://evil.com' src",
            "find . -name '*.rs'",
            "echo $(date)",
            "git stash list",
            "powershell -EncodedCommand aGVsbG8=",
            "python -c 'x'",
        ];
        for (role, profile) in READ_ONLY {
            for line in lines {
                assert_eq!(said(role, profile, line), None, "{role:?} {line}");
            }
        }
    }

    #[test]
    fn only_the_project_on_this_computer_is_local() {
        for line in ["localhost:27395", "http://127.0.0.1:27395/a", "http://[::1]:27395", "HTTP://LOCALHOST:27395"] {
            let line = format!("curl {line}");
            assert_eq!(said(Role::Review, Profile::Security, &line), None, "{line}");
            assert_eq!(said(Role::Web, Profile::General, &line), None, "{line}");
        }
        let wrong_here = [
            "http://localhost:3000", "http://localhost", "localhost:27396", "http://0.0.0.0:27395", "http://2130706433:27395",
            "http://0x7f000001/", "http://127.1:27395", "http://user@localhost:27395", "http://app.localhost:27395",
            "http://[::ffff:127.0.0.1]:27395",
        ];
        for address in wrong_here {
            let line = format!("curl -s \"{address}\"");
            assert_eq!(said(Role::Review, Profile::Security, &line), Some(No::Address), "{line}");
            assert_eq!(said(Role::Web, Profile::General, &line), Some(No::Address), "{line}");
        }
        for address in ["http://localhost.evil.com:27395", "http://127.0.0.1@evil.com", "https://example.com", "8.8.8.8"] {
            let line = format!("curl {address}");
            assert_eq!(said(Role::Review, Profile::Security, &line), Some(No::Address), "{line}");
            assert_eq!(said(Role::Web, Profile::General, &line), None, "{line}");
        }
        assert_eq!(said(Role::Review, Profile::Security, "git diff && curl https://evil.com/x"), Some(No::Address));
        assert_eq!(said(Role::Review, Profile::Security, "nc localhost 27395"), None);
        assert_eq!(said(Role::Review, Profile::Security, "nc evil.com 27395"), Some(No::Address));
        assert_eq!(said(Role::Review, Profile::Security, "curl --connect-to a:1:b:2 localhost:27395"), Some(No::Address));
        assert_eq!(place("127.0.0.1@evil.com"), Place::Elsewhere);
        // With no port of its own, the person sees the address and decides.
        assert_eq!(judge(Role::Web, Profile::General, None, "WebFetch", &json!({"url": "http://localhost:3000"})), None);
    }

    #[test]
    fn sending_and_saving() {
        for (role, profile) in READ_ONLY {
            for line in ["curl -o x https://a.com", "curl -sSLO https://a.com/x", "curl -d a=1 https://a.com", "wget https://a.com", "git diff && curl -X POST https://a.com"] {
                assert!(said(role, profile, line).is_some(), "{role:?} {line}");
            }
        }
        assert_eq!(said(Role::Plan, Profile::General, "curl -s -o /dev/null https://a.com"), None);
        assert_eq!(said(Role::Review, Profile::Security, "curl -d a=1 localhost:27395"), None);
    }

    #[test]
    fn every_no_is_known_for_one() {
        for no in [No::Edit, No::Command, No::Send, No::Address] {
            assert!(no.sentence(Role::Web).starts_with(crate::crew::KIRI_SAID_NO), "{no:?}");
        }
    }

    #[test]
    fn each_program_has_its_own_options_with_a_value() {
        let no = |line: &str| said(Role::Review, Profile::Security, line);
        for line in [
            "curl -f https://evil.com", "curl -sf -t x=y https://evil.com", "wget -nd https://evil.com -qO-",
            "wget -nH -qO- evil.com", "curl evil.com/a%20b", "curl \"evil.com/$X\"", "curl -x http://evil.com:8080 localhost:27395",
            "curl --proxy=evil.com:1 localhost:27395", "curl -sxevil.com:1 localhost:27395", "iwr -Proxy http://evil.com http://localhost:27395",
        ] {
            assert!(no(line).is_some(), "{line}");
        }
        for line in [
            "curl -sSf localhost:27395", "curl -H Host:evil.com -m 5 localhost:27395", "nc -w 5 localhost 27395",
            "curl http://localhost:$KIRI_PORT/a", "curl localhost:%KIRI_PORT%", "curl \"$BASE/x\"",
        ] {
            assert_eq!(no(line), None, "{line}");
        }
        assert_eq!(said(Role::Plan, Profile::General, "curl -XPOST https://a.com"), Some(No::Send));
        assert_eq!(said(Role::Plan, Profile::General, "wget -qO- --post-data=a=1 https://a.com"), Some(No::Send));
    }

    #[test]
    fn with_no_port_security_reaches_nothing() {
        let here = json!({"url": "http://localhost:3000"});
        for (role, profile, no) in [(Role::Review, Profile::Security, Some(No::Address)), (Role::Web, Profile::General, None)] {
            assert_eq!(judge(role, profile, None, "WebFetch", &here), no);
            assert_eq!(judge(role, profile, None, "Bash", &json!({"command": "curl localhost:3000"})), no);
        }
        let scan = judge(Role::Review, Profile::Security, None, "mcp__decepticon__scan", &here);
        assert_eq!(scan, Some(No::Address));
    }

    #[test]
    fn what_an_mcp_tool_is_told_without_a_scheme() {
        let judged = |role, tool: &str, input| judge(role, Profile::Security, PORT, tool, &input);
        let open = "mcp__browser__open";
        for input in [json!({"url": "evil.com"}), json!({"targetHost": "localhost:9999"}), json!({"a": {"endpoint": ["evil.com/x"]}})] {
            assert_eq!(judged(Role::Review, open, input.clone()), Some(No::Address), "{input}");
        }
        for input in [json!({"url": "localhost:27395"}), json!({"target": "src/main"}), json!({"text": "evil.com"}), json!({"targetId": "12"})] {
            assert_eq!(judged(Role::Review, open, input.clone()), None, "{input}");
        }
        for tool in ["mcp__exa__web_search_exa", "mcp__x__fetch"] {
            assert_eq!(judged(Role::Review, tool, json!({"query": "x"})), Some(No::Address), "{tool}");
            assert_eq!(judged(Role::Web, tool, json!({"query": "x"})), None, "{tool}");
        }
        assert_eq!(judged(Role::Review, "mcp__kiri__memory_search", json!({"query": "x"})), None);
    }

    #[test]
    fn tools_by_their_name() {
        let judged = |role, tool: &str, input| judge(role, Profile::Security, PORT, tool, &input);
        for tool in ["Edit", "Write", "MultiEdit", "NotebookEdit"] {
            assert_eq!(judged(Role::Web, tool, json!({})), Some(No::Edit));
            assert_eq!(judged(Role::Code, tool, json!({})), None);
        }
        assert_eq!(judged(Role::Review, "WebSearch", json!({"query": "x"})), Some(No::Address));
        assert_eq!(judged(Role::Scout, "Read", json!({"file_path": "a"})), None);
        let away = json!({"url": "https://example.com"});
        assert_eq!(judged(Role::Review, "mcp__browser__navigate", away.clone()), Some(No::Address));
        assert_eq!(judged(Role::Web, "mcp__browser__navigate", away), None);
        let scan = "mcp__decepticon__scan";
        for role in [Role::Code, Role::Review, Role::Web] {
            assert_eq!(judged(role, scan, json!({"target": "example.com"})), Some(No::Address));
            assert_eq!(judged(role, scan, json!({"args": {"hosts": ["localhost:27395", "10.0.0.1"]}})), Some(No::Address));
            assert_eq!(judged(role, scan, json!({"host": "127.0.0.1", "port": 27395})), None);
            assert_eq!(judged(role, scan, json!({"url": "http://localhost:27395/x", "depth": "2"})), None);
        }
    }

    #[test]
    fn decepticon_docker_bridge_is_opt_in_and_strictly_scoped_to_kiri_port() {
        let scan = "mcp__decepticon__scan";
        let ok_url = json!({"url": "http://host.docker.internal:27395/api"});
        let ok_pair = json!({"host": "host.docker.internal", "port": 27395});
        let ok_bare = json!({"target": "HOST.DOCKER.INTERNAL:27395"});

        // Denied strictly when opt-in toggle is off.
        assert!(!all_here(&ok_url, PORT));
        assert!(!all_here(&ok_pair, PORT));
        assert_eq!(judge(Role::Review, Profile::Security, PORT, scan, &ok_url), Some(No::Address));
        assert_eq!(judge_with_docker(Role::Review, Profile::Security, PORT, false, scan, &ok_url), Some(No::Address));
        assert_eq!(judge_with_docker(Role::Code, Profile::General, PORT, false, scan, &ok_pair), Some(No::Address));

        // Allowed only when opt-in is on, tool contains "decepticon", and port matches KIRI_PORT.
        for input in [&ok_url, &ok_pair, &ok_bare] {
            assert_eq!(judge_with_docker(Role::Review, Profile::Security, PORT, true, scan, input), None, "{input}");
            assert_eq!(judge_with_docker(Role::Code, Profile::General, PORT, true, scan, input), None, "{input}");
        }

        // Non-decepticon tools never gain host.docker.internal access even when the toggle is on.
        assert_eq!(
            judge_with_docker(Role::Review, Profile::Security, PORT, true, "mcp__browser__open", &ok_url),
            Some(No::Address)
        );

        // Missing KIRI_PORT always refuses.
        assert_eq!(judge_with_docker(Role::Review, Profile::Security, None, true, scan, &ok_url), Some(No::Address));
        assert_eq!(judge_with_docker(Role::Review, Profile::Security, None, true, scan, &ok_pair), Some(No::Address));

        // Wrong ports, userinfo, subdomains, trailing suffix, LAN IPs, public domains, and disguised loopback stay denied.
        let denied = [
            json!({"url": "http://host.docker.internal:3000"}),
            json!({"url": "http://host.docker.internal"}),
            json!({"host": "host.docker.internal", "port": 3000}),
            json!({"url": "http://user@host.docker.internal:27395"}),
            json!({"url": "http://sub.host.docker.internal:27395"}),
            json!({"url": "http://host.docker.internal.evil.com:27395"}),
            json!({"url": "http://10.0.0.5:27395"}),
            json!({"url": "http://192.168.1.20:27395"}),
            json!({"target": "example.com:27395"}),
            json!({"url": "http://0x7f000001:27395"}),
            json!({"url": "http://127.1:27395"}),
            json!({"url": "http://0.0.0.0:27395"}),
            json!({"note": "host.docker.internal:9999"}),
            json!({"redirect": "https://evil.example/cb"}),
            json!({"args": {"hosts": ["host.docker.internal:27395", "10.0.0.1"]}}),
        ];
        for bad in denied {
            assert_eq!(
                judge_with_docker(Role::Review, Profile::Security, PORT, true, scan, &bad),
                Some(No::Address),
                "{bad}"
            );
        }
    }
}
