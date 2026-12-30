//! What is secret, and which words of a command name a file that it opens: naming one is not opening it.

use std::fs;
use std::path::{Path, PathBuf};

use super::Limits;
use crate::handoff::checkpoint::looks_secret;
use crate::lock::commands::{Shell, Word, flag, given, params};
use crate::lock::{parts, real, within};

/// The folders of keys, and the files each program keeps its sign-in in.
#[derive(Debug, Clone)]
pub struct Secrets {
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
}

/// Where those really lead, found once: a command may name hundreds of files.
#[derive(Debug, Clone)]
pub struct Kept {
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl Secrets {
    /// Of the person whose folder is `home`, who may have moved some with a variable.
    pub fn of(home: &Path, variable: impl Fn(&str) -> Option<PathBuf>) -> Self {
        let or = |name: &str, usual: &str| variable(name).unwrap_or_else(|| home.join(usual));
        let appdata = or("APPDATA", "AppData/Roaming");
        let mut folders = vec![home.join(".ssh"), home.join(".aws"), home.join(".gnupg"), appdata.join("gnupg")];
        folders.extend(variable("GNUPGHOME"));
        let mut files = vec![home.join("_netrc")];
        // gh.
        let config = or("XDG_CONFIG_HOME", ".config");
        let gh = [Some(appdata.join("GitHub CLI")), Some(config.join("gh")), variable("GH_CONFIG_DIR")];
        files.extend(gh.into_iter().flatten().map(|folder| folder.join("hosts.yml")));
        // Claude, which keeps a key also in `.claude.json`.
        let claude = variable("CLAUDE_CONFIG_DIR");
        files.push(claude.as_deref().unwrap_or(home).join(".claude.json"));
        files.push(claude.clone().unwrap_or_else(|| home.join(".claude")).join(".credentials.json"));
        // Codex.
        files.push(or("CODEX_HOME", ".codex").join("auth.json"));
        // OpenCode: since its second version the keys are in its database.
        let data = or("XDG_DATA_HOME", ".local/share");
        let local = or("LOCALAPPDATA", "AppData/Local");
        for folder in [data, appdata, local].map(|folder| folder.join("opencode")) {
            let kept = ["auth.json", "mcp-auth.json", "opencode.db", "opencode.db-wal", "opencode.db-shm"];
            files.extend(kept.map(|file| folder.join(file)));
        }
        Self { folders, files }
    }

    pub fn resolved(&self) -> Kept {
        let resolve = |all: &[PathBuf]| all.iter().filter_map(|path| real(path.to_str()?, "")).collect();
        Kept { folders: resolve(&self.folders), files: resolve(&self.files) }
    }
}

impl Kept {
    /// Whether `there` is one of those files, or is in one of those folders.
    fn has(&self, there: &Path) -> bool {
        let is_one = |file: &PathBuf| within(there, file) && within(file, there);
        self.folders.iter().any(|folder| within(there, folder)) || self.files.iter().any(is_one)
    }
}

/// The name a path ends in, as Windows would take it.
fn name_of(path: &str) -> &str {
    let name = path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default();
    // A colon names a part hidden in the file, and dots and spaces at the end are dropped.
    name.split(':').next().unwrap_or_default().trim_end_matches([' ', '.'])
}

/// Whether the name of a file says it holds something secret. An example of one does not.
fn named_as_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    let example = name.starts_with(".env")
        && [".example", ".sample", ".template", ".dist"].iter().any(|end| name.ends_with(end));
    !example && !name.is_empty() && looks_secret(&name)
}

/// Whether a name is one that a pattern stands for. Capitals do not tell names apart.
pub fn wildcard(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some('?') => (p, n) = (p + 1, n + 1),
            // One of those letters: any of them will do here.
            Some('[') if pattern[p..].contains(&']') => {
                p += pattern[p..].iter().position(|c| *c == ']').unwrap_or_default() + 1;
                n += 1;
            }
            Some(letter) if *letter == name[n] => (p, n) = (p + 1, n + 1),
            _ => match star {
                Some((at, taken)) => {
                    (p, n, star) = (at + 1, taken + 1, Some((at, taken + 1)));
                }
                None => return false,
            },
        }
    }
    pattern[p.min(pattern.len())..].iter().all(|c| *c == '*')
}

/// `a.{b,c}` is `a.b` and `a.c`.
fn braces(text: &str) -> Vec<String> {
    let mut all = vec![text.to_string()];
    let mut ix = 0;
    while ix < all.len() && all.len() < 64 {
        let one = all[ix].clone();
        let group = one.match_indices('{').find_map(|(open, _)| {
            let close = open + one[open..].find('}')?;
            one[open + 1..close].contains(',').then_some((open, close))
        });
        let Some((open, close)) = group else {
            ix += 1;
            continue;
        };
        let spelled = one[open + 1..close].split(',').map(|part| format!("{}{part}{}", &one[..open], &one[close + 1..]));
        all.splice(ix..=ix, spelled);
    }
    all
}

/// Whether a pattern goes after secret files: it takes some of their names and none of the everyday ones.
fn aimed(pattern: &str) -> bool {
    const SECRET: [&str; 18] = [
        ".env", ".env.local", ".env.production", "prod.env", "server.pem", "server.key", "cert.pfx", "cert.p12",
        "id_rsa", "id_ed25519", "credentials", "credentials.json", "secrets.json", "secrets.yaml", "secrets.yml",
        ".netrc", ".npmrc", ".git-credentials",
    ];
    const ORDINARY: [&str; 14] = [
        "a", "main.rs", "index.ts", "app.js", "data.json", "notes.txt", "README.md", "env.rs", "Cargo.toml",
        "config.yaml", ".gitignore", "package.json", "style.css", "a.example",
    ];
    let takes = |name: &&str| wildcard(pattern, name);
    pattern.contains(['*', '?', '[']) && SECRET.iter().any(takes) && !ORDINARY.iter().any(takes)
}

/// Whether a name, or a pattern of names, is after secret files.
pub fn pattern_is_secret(pattern: &str) -> bool {
    let name = name_of(pattern);
    aimed(name) || !name.contains(['*', '?', '[']) && named_as_secret(name)
}

/// Programs that only say the names they are given, or look at what a file is like.
fn only_names(name: &str, shell: Shell) -> bool {
    const BOTH: [&str; 6] = ["echo", "cd", "chdir", "pushd", "popd", "if"];
    const BASH: [&str; 34] = [
        "printf", "print", "ls", "exa", "eza", "tree", "dir", "test", "[", "[[", "stat", "du", "df", "which", "where",
        "command", "type", "file", "basename", "dirname", "realpath", "readlink", "mkdir", "export", "unset", "set",
        "local", "declare", "for", "case", "select", "function", "ssh-add", "return",
    ];
    const POWER: [&str; 20] = [
        "write-output", "write-host", "write-warning", "write-error", "write-verbose", "write-debug", "ls", "dir", "gci",
        "get-childitem", "gi", "get-item", "test-path", "join-path", "split-path", "resolve-path", "set-location", "sl",
        "push-location", "out-null",
    ];
    const CMD: [&str; 4] = ["dir", "for", "rem", "set"];
    let of_the_shell = match shell {
        Shell::Bash => BASH.contains(&name),
        Shell::Power => POWER.contains(&name),
        Shell::Cmd => CMD.contains(&name),
    };
    BOTH.contains(&name) || of_the_shell
}

/// Programs given a whole command as text, which is read and judged on its own.
fn runs_text(name: &str) -> bool {
    const ALL: [&str; 9] = ["bash", "sh", "zsh", "dash", "cmd", "powershell", "pwsh", "eval", "iex"];
    ALL.contains(&name)
}

/// Programs that read or copy whole folders, with what is under them. Those that delete or move them are stopped by
/// what they would change.
fn takes_folders(name: &str) -> bool {
    const ALL: [&str; 15] = [
        "cp", "copy", "rsync", "scp", "robocopy", "xcopy", "tar", "zip", "7z", "grep", "rg", "findstr", "select-string",
        "copy-item", "compress-archive",
    ];
    ALL.contains(&name)
}

/// The words after a program that names files it opens, changes or copies. Not the patterns and scripts it is told, nor
/// the files it is given to load by itself, as `--env-file`.
fn opened(name: &str, args: &[Word], shell: Shell) -> Vec<Word> {
    match name {
        "select-string" | "set-content" | "add-content" | "out-file" | "new-item" if shell == Shell::Power => {
            return of_a_cmdlet(name, args);
        }
        "grep" | "egrep" | "fgrep" | "zgrep" | "rg" | "ag" | "ack" | "findstr" | "sed" | "awk" | "gawk" | "jq" | "yq" => {
            return after_a_pattern(name, args);
        }
        _ => {}
    }
    const LOADS: [&str; 13] = [
        "--env-file", "--env-file-if-exists", "--envfile", "--env_file", "--dotenv", "--dotenv-path", "--identity-file",
        "--identity", "--ssh-key", "--cert", "--key", "--cacert", "--kubeconfig",
    ];
    const READS: [&str; 8] =
        ["--file", "--input", "--from-file", "--upload-file", "--post-file", "--data", "--data-binary", "--in"];
    let remote = matches!(name, "ssh" | "scp" | "sftp" | "rsync");
    // Also run through another program, as `npx dotenv -e .env`.
    let dotenv = name == "dotenv" || args.iter().any(|word| matches!(word.text.as_str(), "dotenv" | "dotenv-cli"));
    let loads = |flag: &str| {
        LOADS.contains(&flag) || remote && flag == "-i" || dotenv && matches!(flag, "-e" | "-f" | "--env")
    };
    let as_word = |word: &Word, text: &str| Word { text: text.into(), glob: None, ..word.clone() };
    // What it is told to leave out is not opened.
    let leaves = |flag: &str| {
        matches!(flag, "--exclude" | "--exclude-dir" | "--ignore-pattern")
            || shell == Shell::Power && flag.eq_ignore_ascii_case("-exclude")
    };
    let mut out = vec![];
    let (mut skip, mut skipped) = (false, false);
    // After `-x` of `zip` and `/XF` of `robocopy`, every name is one that is left out.
    let mut leaving = false;
    for word in args {
        // With commas, as PowerShell writes a list, it is all the same value.
        skipped = std::mem::take(&mut skip) || skipped && word.joined;
        if skipped {
            continue;
        }
        let text = word.text.as_str();
        let switch = flag(word) || name == "robocopy" && text.starts_with('/');
        if switch {
            let robocopy = text.trim_start_matches('/');
            leaving = name == "zip" && text == "-x"
                || name == "robocopy" && (robocopy.eq_ignore_ascii_case("xf") || robocopy.eq_ignore_ascii_case("xd"));
        } else if leaving {
            continue;
        }
        // What `curl` sends from a file, as `-d @x` or `-F name=@x`.
        if matches!(name, "curl" | "invoke-webrequest" | "http")
            && let Some((_, file)) = text.split_once('@')
        {
            out.push(as_word(word, file.split(';').next().unwrap_or(file)));
            continue;
        }
        if flag(word) {
            skip = loads(text) || leaves(text);
            let valued = text.split_once('=').filter(|(name, _)| READS.contains(name));
            let valued = valued.or_else(|| text.split_once(':').filter(|_| shell == Shell::Power));
            if let Some((_, value)) = valued {
                out.push(as_word(word, value.trim_start_matches('@')));
            }
            continue;
        }
        match text.strip_prefix("if=").or(text.strip_prefix("of=")).filter(|_| name == "dd") {
            Some(file) => out.push(as_word(word, file)),
            None => out.push(word.clone()),
        }
    }
    out
}

/// What a container is given of this computer, as `-v here:there`: any command inside it can read that.
fn mounted(name: &str, args: &[Word]) -> Vec<Word> {
    if !matches!(name, "docker" | "podman" | "docker-compose") {
        return vec![];
    }
    let here = |flag: &str, value: &str| match flag {
        "-v" | "--volume" => {
            // The colon after a drive is not the one that parts it.
            let from = if value.as_bytes().get(1) == Some(&b':') { 2 } else { 0 };
            value[from..].find(':').map(|ix| value[..from + ix].to_string())
        }
        "--mount" => value.split(',').find_map(|one| {
            one.strip_prefix("source=").or(one.strip_prefix("src=")).map(String::from)
        }),
        _ => None,
    };
    let spaced = args.windows(2).filter_map(|two| Some((&two[1], here(&two[0].text, &two[1].text)?)));
    let stuck = args.iter().filter_map(|word| {
        let (flag, value) = word.text.split_once('=')?;
        Some((word, here(flag, value)?))
    });
    spaced.chain(stuck).map(|(word, text)| Word { text, glob: None, ..word.clone() }).collect()
}

/// PowerShell's commands that are also given texts: only what names a file.
fn of_a_cmdlet(name: &str, args: &[Word]) -> Vec<Word> {
    let params = params(args);
    let (named, placed) = (&params.named, &params.placed);
    let given = |names: &[&str]| given(named, names).cloned();
    if name == "select-string" {
        let skip = usize::from(given(&["pattern"]).is_none());
        let files = placed.iter().skip(skip).flatten().cloned();
        return given(&["path", "literalpath"]).into_iter().flatten().chain(files).collect();
    }
    let path = given(&["path", "literalpath", "filepath"]).or_else(|| placed.first().cloned());
    path.into_iter().chain(given(&["name"])).flatten().collect()
}

/// The names of files a search is told to look in, as `--include` and `-g`, without those it leaves out.
fn searched_in<'a>(name: &str, args: &'a [Word]) -> Vec<&'a str> {
    if !matches!(name, "grep" | "egrep" | "fgrep" | "zgrep" | "rg" | "ag" | "ack") {
        return vec![];
    }
    let is_filter = |flag: &str| matches!(flag, "--include" | "--glob" | "--iglob") || name == "rg" && flag == "-g";
    let spaced = args.windows(2).filter(|two| is_filter(&two[0].text)).map(|two| two[1].text.as_str());
    let stuck = args.iter().filter_map(|word| word.text.split_once('=').filter(|(flag, _)| is_filter(flag)));
    spaced.chain(stuck.map(|(_, value)| value)).filter(|value| !value.starts_with('!')).collect()
}

/// Programs that are told what to look for, or what to do, before the files.
fn after_a_pattern(name: &str, args: &[Word]) -> Vec<Word> {
    let searches = matches!(name, "grep" | "egrep" | "fgrep" | "zgrep" | "rg" | "ag" | "ack" | "findstr");
    // The flags whose value is the next word, and which of them hold the pattern and which name a file.
    let (valued, told, files): (&[&str], &[&str], &[&str]) = match name {
        "sed" => (&["-e", "-f", "--expression", "--file"], &["-e", "-f", "--expression", "--file"], &["-f", "--file"]),
        "awk" | "gawk" => (&["-f", "-v", "-F", "-i"], &["-f"], &["-f"]),
        "jq" | "yq" => (&["-f", "--from-file"], &["-f", "--from-file"], &["-f", "--from-file"]),
        _ => (
            &[
                "-e", "-f", "-A", "-B", "-C", "-m", "-d", "-D", "--regexp", "--file", "--include", "--exclude",
                "--exclude-dir", "--glob", "--iglob", "--type", "--max-depth", "--color", "--sort", "--replace",
            ],
            &["-e", "-f", "--regexp", "--file"],
            &["-f", "--file"],
        ),
    };
    // Only in `rg` do these take a value: in `grep`, `-r` is "in every folder".
    let of_rg = |text: &str| name == "rg" && matches!(text, "-g" | "-t" | "-T" | "-r" | "-j" | "-M");
    // Flags of `findstr` start with a slash, and `/c:` is the pattern.
    let slashed = |word: &Word| name == "findstr" && word.text.starts_with('/');
    let mut waiting = !args.iter().any(|word| {
        told.contains(&word.text.as_str()) || slashed(word) && word.text.to_lowercase().starts_with("/c:")
    });
    let (mut out, mut ix) = (vec![], 0);
    while let Some(word) = args.get(ix) {
        ix += 1;
        let text = word.text.as_str();
        if matches!(text, "--arg" | "--argjson") && !searches {
            ix += 2;
        } else if matches!(text, "--slurpfile" | "--rawfile") {
            ix += 1;
        } else if valued.contains(&text) || of_rg(text) {
            out.extend(args.get(ix).filter(|_| files.contains(&text)).cloned());
            ix += 1;
        } else if flag(word) || slashed(word) {
        } else if waiting {
            waiting = false;
        } else {
            out.push(word.clone());
        }
    }
    out
}

impl Limits {
    /// Whether that path is a secret file. `there_or_not`: also if nothing is there, as when it is to be written.
    pub(super) fn secret(&self, path: &str, cwd: &str, there_or_not: bool) -> bool {
        let there = real(path, cwd);
        let spelled =
            parts(path, cwd).map(|(drive, names)| PathBuf::from(format!("{drive}:\\{}", names.join("\\"))));
        if [there.as_deref(), spelled.as_deref()].into_iter().flatten().any(|one| self.secrets.has(one)) {
            return true;
        }
        // By the name it was given and by the one it has on the disk, as a short name hides it.
        let own = there.as_deref().and_then(|there| there.file_name()).and_then(|name| name.to_str());
        if !named_as_secret(name_of(path)) && !own.is_some_and(named_as_secret) {
            return false;
        }
        match there {
            Some(there) => !there.is_dir() && (there_or_not || there.exists()),
            // What cannot be told: a sentence that ends like one of those names is not a file.
            None => !name_of(path).contains(' '),
        }
    }

    /// Whether a folder has the person's folder or their keys under it: reading all of it reads them.
    fn around_secrets(&self, path: &str, cwd: &str) -> bool {
        let Some(there) = real(path, cwd) else { return false };
        let home = self.home.to_str().and_then(|home| real(home, ""));
        home.iter().chain(&self.secrets.folders).any(|kept| within(kept, &there))
    }

    /// Whether what a pattern stands for, from `cwd`, has a secret file among it.
    fn pattern_opens(&self, pattern: &str, cwd: &str, shell: Shell) -> bool {
        let wild = pattern.find(['*', '?', '[']).unwrap_or(pattern.len());
        let cut = pattern[..wild].rfind(['/', '\\']).map_or(0, |ix| ix + 1);
        let (folder, rest) = pattern.split_at(cut);
        let folder = if folder.is_empty() { "." } else { folder };
        if real(folder, cwd).is_some_and(|folder| self.secrets.has(&folder)) || aimed(name_of(rest)) {
            return true;
        }
        if rest.contains(['/', '\\']) {
            return false;
        }
        let Some(there) = real(folder, cwd) else { return false };
        fs::read_dir(there).into_iter().flatten().flatten().take(5_000).any(|entry| {
            let Ok(name) = entry.file_name().into_string() else { return false };
            let hidden = shell == Shell::Bash && name.starts_with('.') && !rest.starts_with('.');
            !hidden && wildcard(rest, &name) && entry.path().to_str().is_some_and(|path| self.secret(path, "", false))
        })
    }

    /// Whether that command, by the words that name files, opens a secret. `spelled` gives each word as the shell will
    /// have it, and nothing if it cannot be told.
    pub(super) fn opens_a_secret(
        &self,
        name: &str,
        args: &[Word],
        at: Option<&str>,
        shell: Shell,
        spelled: impl Fn(&Word) -> Option<String>,
    ) -> bool {
        let name = if name == "sls" && shell == Shell::Power { "select-string" } else { name };
        if only_names(name, shell) || runs_text(name) {
            return false;
        }
        // A search told to look only in secret files.
        if searched_in(name, args).into_iter().any(|one| braces(one).iter().any(|one| pattern_is_secret(one))) {
            return true;
        }
        opened(name, args, shell).iter().chain(&mounted(name, args)).any(|word| {
            let known = spelled(word);
            let (text, known) = match known {
                Some(text) => (text, true),
                None => (word.text.clone(), false),
            };
            self.word_opens(&text, known, word.glob.is_some(), at.unwrap_or_default(), shell, takes_folders(name))
        })
    }

    /// Whether one word, as a file a command opens, is a secret.
    pub(super) fn word_opens(
        &self,
        text: &str,
        known: bool,
        glob: bool,
        cwd: &str,
        shell: Shell,
        folders: bool,
    ) -> bool {
        // A page of the web is not a file.
        if text.is_empty() || text.contains("://") {
            return false;
        }
        braces(text).iter().any(|one| {
            // PowerShell and `cmd` let the program see the wildcard, quoted or not.
            let wild = one.contains(['*', '?', '[']) && (glob || shell != Shell::Bash);
            // A name may also hold those letters as they are.
            wild && self.pattern_opens(one, cwd, shell)
                || self.secret(one, cwd, !known)
                || folders && self.around_secrets(one, cwd)
        })
    }

    /// Whether `Grep`, on that folder and with that filter, is aimed at a secret.
    pub(super) fn searches_a_secret(&self, path: Option<&str>, glob: Option<&str>, cwd: &str) -> bool {
        let path = path.unwrap_or(cwd);
        if self.secret(path, cwd, true) || self.around_secrets(path, cwd) {
            return true;
        }
        let filters = glob.map(braces).unwrap_or_default();
        filters.iter().filter(|one| !one.starts_with('!')).any(|one| pattern_is_secret(one))
    }

    /// Whether `Glob`, on that folder and for that pattern, is aimed at a secret.
    pub(super) fn lists_a_secret(&self, path: Option<&str>, pattern: Option<&str>, cwd: &str) -> bool {
        if path.is_some_and(|path| self.secret(path, cwd, true)) {
            return true;
        }
        let base = path.unwrap_or(cwd);
        braces(pattern.unwrap_or_default()).iter().any(|one| {
            let wild = one.find(['*', '?', '[']).unwrap_or(one.len());
            let folder = &one[..one[..wild].rfind(['/', '\\']).map_or(0, |ix| ix + 1)];
            let folder = folder.strip_prefix("~").map_or_else(
                || folder.to_string(),
                |rest| format!("{}{rest}", self.home.display()),
            );
            let secret_folder = !folder.is_empty() && real(&folder, base).is_some_and(|there| self.secrets.has(&there));
            secret_folder || pattern_is_secret(one)
        })
    }
}
