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
    // An attack tool is held to this computer whoever uses it.
    if tool.to_lowercase().contains("decepticon") {
        return (!all_here(input, port)).then_some(No::Address);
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
        _ if tool.starts_with("mcp__") => urls_in(input).into_iter().find_map(|url| net.address(url)),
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
        // With a variable in it, where it goes is not known.
        if !self.held || address.is_empty() || address.contains(['$', '%']) && !address.contains("://") {
            return None;
        }
        let no = match place(address) {
            Place::Here(at) => self.port.is_some_and(|port| port != at),
            Place::Disguised => true,
            Place::Elsewhere => self.only_here,
        };
        no.then_some(No::Address)
    }
}

fn place(address: &str) -> Place {
    let (scheme, rest) = address.split_once("://").map_or(("http", address), |(scheme, rest)| (scheme, rest));
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let (user, authority) = authority.rsplit_once('@').map_or((false, authority), |(_, after)| (true, after));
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

/// Every text in there that is a whole address.
fn urls_in(input: &Value) -> Vec<&str> {
    match input {
        Value::String(said) if said.contains("://") && !said.contains(char::is_whitespace) => vec![said],
        Value::Array(many) => many.iter().flat_map(urls_in).collect(),
        Value::Object(fields) => fields.values().flat_map(urls_in).collect(),
        _ => vec![],
    }
}

/// Whether every address and host in those arguments is this project on this computer.
fn all_here(input: &Value, port: Option<u16>) -> bool {
    const NAMES: [&str; 10] =
        ["host", "hosts", "hostname", "target", "targets", "url", "uri", "address", "ip", "domain"];
    fn walk(value: &Value, named: bool, port: Option<u16>, port_said: Option<u64>) -> bool {
        match value {
            Value::String(said) => {
                let looks = said.contains("://") || !said.contains(char::is_whitespace) && said.matches('.').count() == 3;
                if !named && !looks {
                    return true;
                }
                match place(said) {
                    // With no port in the address, the one said beside it counts.
                    Place::Here(at) => port.is_none_or(|port| at == port || port_said == Some(port.into()) && at == 80),
                    _ => false,
                }
            }
            Value::Array(many) => many.iter().all(|one| walk(one, named, port, port_said)),
            Value::Object(fields) => {
                let said = fields.get("port").and_then(|said| said.as_u64().or_else(|| said.as_str()?.parse().ok()));
                fields.iter().all(|(name, one)| walk(one, NAMES.contains(&name.to_lowercase().as_str()), port, said))
            }
            _ => true,
        }
    }
    walk(input, false, port, None)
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

/// A program that goes to the network: what it saves, what it sends and where it goes.
fn online(name: &str, rest: &[String], net: &Net) -> Option<No> {
    const WITH_VALUE: [&str; 30] = [
        "-h", "--header", "-d", "--data", "--data-raw", "--data-binary", "--data-urlencode", "-f", "--form", "-t",
        "--upload-file", "-o", "--output", "-a", "--user-agent", "-e", "--referer", "-u", "--user", "-b", "--cookie", "-m",
        "--max-time", "-w", "--write-out", "--connect-timeout", "-method", "-body", "-headers", "-contenttype",
    ];
    let short = |word: &str, letters: &[char]| word.starts_with('-') && !word.starts_with("--") && word.contains(letters);
    let mut targets = vec![];
    let (mut saves, mut sends) = (false, false);
    let mut skip = false;
    for (at, word) in rest.iter().enumerate() {
        let low = word.to_lowercase();
        let next = rest.get(at + 1).map(|next| next.to_lowercase()).unwrap_or_default();
        let thrown = matches!(next.as_str(), "/dev/null" | "nul" | "-");
        if name == "curl" {
            saves |= (short(word, &['o']) || low == "--output") && !thrown || short(word, &['O']) || low == "--remote-name";
            sends |= short(word, &['d', 'F', 'T']) || low.starts_with("--data") || low.starts_with("--form") || low == "--json" || low == "--upload-file";
        }
        saves |= low == "-outfile";
        sends |= matches!(low.as_str(), "-body" | "-infile");
        if matches!(low.as_str(), "-x" | "--request" | "-method") && !(word == "-x" && name == "curl") {
            sends |= !matches!(next.as_str(), "get" | "head" | "options");
            skip = true;
            continue;
        }
        // These send a name somewhere else than it says.
        if net.only_here && (low.starts_with("--resolve") || low.starts_with("--connect-to")) {
            return Some(No::Address);
        }
        if std::mem::take(&mut skip) {
        } else if low.starts_with('-') || low.starts_with('/') {
            skip = WITH_VALUE.contains(&low.as_str()) || short(word, &['o', 'd', 'H']);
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
    let looks = |target: &&String| {
        target.contains("://") || target.starts_with('[') || {
            let host = target.split(['/', ':']).next().unwrap_or_default();
            host.contains('.') || host.contains('@') || host.eq_ignore_ascii_case("localhost") || host.parse::<u64>().is_ok()
        }
    };
    targets.iter().filter(looks).find_map(|target| net.address(target))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{No, Place, judge, place};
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
}
