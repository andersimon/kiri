//! The texts people see come from `locales/`, one file per language. English is the default and what shows when a text is
//! missing. A test reads all the code and fails if a text for a person is written there.

use std::borrow::Cow;

use rust_i18n::t;

/// What kiri speaks for now, whatever Windows' language is.
pub const DEFAULT: &str = "en";

/// The other language there is a file for. Outside the tests, only the "/" list asks for it, to find a mode by its
/// Spanish name too.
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
            assert!(!text.contains(['“', '”', '‘', '’', '«', '»']), "English has straight quotes: {key}");
        }
    }

    /// Modules that hold only tests: their `#[cfg(test)]` is where they are declared, not inside them.
    fn is_tests(path: &Path) -> bool {
        path.file_name().is_some_and(|name| ["pruebas.rs", "tropiezos.rs", "tests.rs", "review_tests.rs"].iter().any(|file| name == *file))
    }

    fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") && !is_tests(&path) {
                found.push(path);
            }
        }
    }

    /// The code up to its tests. Only a test module written there ends it: `mod pruebas;` can be declared at the top, and
    /// what follows is not a test.
    fn without_tests(code: &str) -> &str {
        let inline = |at: &usize| {
            let module = code[*at..].lines().nth(1).unwrap_or_default();
            (module.starts_with("mod ") || module.starts_with("pub mod ")) && module.ends_with('{')
        };
        code.match_indices("#[cfg(test)]\n").map(|(at, _)| at).find(inline).map_or(code, |at| &code[..at])
    }

    /// Every text between quotes in the code, without comments or tests, and whether it is the key of a `t!`.
    fn literals(code: &str) -> Vec<(String, bool)> {
        let letters: Vec<char> = without_tests(code).chars().collect();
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
                // A raw text, where a backslash is one more letter.
                'r' if matches!(letters.get(at + 1), Some('"' | '#'))
                    && !(at > 0 && (letters[at - 1].is_alphanumeric() || letters[at - 1] == '_')) =>
                {
                    let marks = letters[at + 1..].iter().take_while(|letter| **letter == '#').count();
                    if letters.get(at + 1 + marks) == Some(&'"') {
                        let start = at + 2 + marks;
                        let closes = |end: usize| letters[end] == '"' && (1..=marks).all(|n| letters.get(end + n) == Some(&'#'));
                        let end = (start..letters.len()).find(|end| closes(*end)).unwrap_or(letters.len());
                        found.push((letters[start..end].iter().collect(), false));
                        at = end + marks;
                    }
                }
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

    /// Files that hold lists of words to recognise things by, which are never shown: Claude's English for its helpers and
    /// skills, the words that sort agents and the keywords of each language of code. There, a text in lowercase with no
    /// Spanish letter is one of those.
    const WORD_LISTS: [&str; 7] = [
        // The programs a role may not run, and what kiri tells an AI when it says no.
        "crew/guard.rs",
        "crew/mod.rs",
        "motor/asks_first.rs",
        "motor/en_llano.rs",
        "esquema/clases.rs",
        "conversacion/pasos/colores.rs",
        "handoff/named/forbidden.rs",
    ];

    /// The starts of the files "Your setup" writes into the person's own folders: a skill, a command, an agent, a hook, a
    /// script and the instructions. An AI reads them, so they are in English for every language and stay out of `locales/`.
    const TEMPLATES: &[&str] = &[
        "# What it does, in one sentence",
        "---nname: {nombre}ndescription: ",
        "---ndescription: ",
        "name = \"{nombre}\"ndescription = ",
        "description = \"What it does",
        "You take care of:",
        "# How I want you to work",
        "# {nombre}nnWhat it is:",
        "@AGENTS.mdnn# Only for Claude",
        "@[My instructions](",
    ];

    /// Files whose long texts are for an AI, in English for every language: there, only Spanish fails.
    const FOR_AN_AI: [&str; 25] = [
        "crew/tell.rs",
        "crew/broker.rs",
        "crew/broker_main.rs",
        "ayuda/al_dia.rs",
        "ayuda/peticion.rs",
        "ayuda/titulos.rs",
        "tu_sistema/peticion.rs",
        "handoff/note.rs",
        "handoff/midway.rs",
        "handoff/away.rs",
        "handoff/after_restart.rs",
        "handoff/gather.rs",
        "memory/mod.rs",
        "memory/capture.rs",
        "memory/server.rs",
        // What it answers when it cannot, and what SQLite is asked.
        "memory/store.rs",
        "volver/learned.rs",
        "motor/told.rs",
        "motor/harness.rs",
        "motor/trim.rs",
        "motor/native/client.rs",
        "motor/native/mod.rs",
        "motor/native/prompt.rs",
        "motor/native/tools.rs",
        // What it answers OpenCode about a conversation no chat is in.
        "motor/shared/route.rs",
    ];

    /// The Spanish those files still understand in an answer, which a person's own prompt may ask for. Excused only there.
    const OLD_SPANISH: &[&str] = &[
        // The labels of a catch-up, asked for in Spanish until now.
        "Pediste",
        "Hecho",
        "Falta",
        "Te toca",
        // Ways of saying there is nothing under one of them: that line is left out.
        "nada",
        "ninguno",
        "ninguna",
        "no hay nada",
        // The labels of a tidied request, asked for in Spanish until now.
        "Modelo",
        "Piensa",
        "Porque",
        "Petición",
        "Peticion",
        // What may come in front of a title, which is taken off.
        "Título:",
    ];

    /// English words that Spanish writes the same and only `es.yml` happens to use.
    const ENGLISH_TOO: [&str; 2] = ["meta", "decide"];

    /// Texts in the code that are not translated, and why.
    const ALLOWED: &[&str] = &[
        // kiri's updates: variables only a driven build reads, the marks of a program and of a zip, the headers of a
        // request, and what GitHub writes at the end of a release's notes.
        "KIRI_UPDATE_KEY",
        "KIRI_UPDATE_IDLE",
        "KIRI_UPDATE_BROKEN",
        "MZ",
        "PKx05x06",
        "PKx01x02",
        "PKx03x04",
        "User-Agent",
        "Accept",
        // What Claude says of its models: it is matched, not shown.
        "For complex work and everyday tasks",
        "For your toughest challenges",
        "Most efficient for simpler tasks",
        "Fastest for quick answers",
        // Variables of Bash.
        "RANDOM",
        "SRANDOM",
        "OPTIND",
        "HISTCMD",
        // What an AI may call its own note, in a title over it: it is matched and taken off.
        "nota",
        "aquí",
        // What Claude answers when it is not signed in: it is matched too.
        "Not logged in",
        // Names of models, programs and keys on the keyboard: the same in every language.
        "PowerShell",
        "GitHub Copilot",
        "OpenCode",
        // Vercel AI Gateway Token Pass models, named as their maker does in every language.
        "DeepSeek V4.1 Flash 1214",
        "DeepSeek V4.1 Flash 1017",
        "DeepSeek V4.1 Flash",
        "GLM 5.3",
        "GLM 5.3 Flash",
        "GLM 5.4",
        "Kimi K3",
        "Kimi K3.1 Pro",
        "Amazon Ergo 1.0",
        "Ctrl K",
        "Ctrl W",
        "Ctrl B",
        "Ctrl N",
        "Ctrl +/−",
        "Alt {}",
        // Names for the code, not for people.
        "Lanzador",
        "Input",
        "Option::is_none",
        "Vec::is_empty",
        "History::is_empty",
        "Esc",
        // Matched against what is saved or said elsewhere, not shown: two plan limits and the end of a provider's name.
        "Semana",
        "Mes",
        ", en tu ordenador",
        // Two errors the chat tells apart by their words, saved in chats with them: translated when shown.
        "Falta entrar con tu cuenta.",
        "Esta conversación ya no está en el ordenador. Lo que mandes ahora empieza otra, sin lo de antes.",
        // What an AI is told when permission is refused, and what older Kiris told it, which saved chats carry.
        "The person said no.",
        "La persona ha dicho que no.",
        // Answers to a request of an AI's program that kiri doesn't serve: they go to the program.
        "kiri does not do this",
        "kiri does not know how to do \"{otro}\"",
        // The version kiri gives those programs.
        "CARGO_PKG_VERSION",
        // Where the build writes what is taken in from there.
        "OUT_DIR",
        // The words for an unnamed answer of an AI, translated when shown.
        "always allow",
        "reject always",
        // Names of tools and helpers in the AIs' own protocols.
        "Agent",
        "AskUserQuestion",
        "Bash",
        "Edit",
        "ExitPlanMode",
        "Explore",
        "Glob",
        "Grep",
        "Monitor",
        "MultiEdit",
        "NotebookEdit",
        "Plan",
        "Read",
        "Skill",
        "Task",
        "TaskCreate",
        "TaskUpdate",
        "TodoWrite",
        "ToolSearch",
        "WebFetch",
        "WebSearch",
        "Workflow",
        "Write",
        // What the programs say in English, which is matched.
        "2+ independent tasks",
        "[Request interrupted",
        "Async agent launched",
        "Command running in background",
        "organization's policy",
        "No conversation found with session ID",
        "No message found with message.uuid of",
        "Renamed to ",
        "A nested command in this command can't be checked before it runs",
        "Path is outside allowed working directories",
        "This command requires approval",
        "Claude requested permissions to ",
        "Connection closed",
        "ENOENT",
        "ENOTFOUND",
        "ECONNREFUSED",
        "not found",
        "timed out",
        "Output is being written to: ",
        // The headers of a patch.
        "*** Add File: ",
        "*** Delete File: ",
        "*** Update File: ",
        "*** Move to: ",
        "nnMoved to: ",
        "new file mode ",
        "deleted file mode ",
        "old mode ",
        "new mode ",
        "similarity index ",
        "dissimilarity index ",
        "rename from ",
        "rename to ",
        "copy from ",
        "copy to ",
        "GIT binary patch",
        // Variables of the environment.
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDECODE",
        "CLAUDE_CODE_",
        "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING",
        "CLAUDE_CODE_ENABLE_TODO_TOOLS",
        "CLAUDE_CODE_ATTRIBUTION_HEADER",
        "CLAUDE_PID",
        // Said only if kiri itself breaks while starting a program.
        "entrada pedida",
        "salida pedida",
        "errores pedidos",
        // Names for the code: where the keyboard is.
        "Esquema",
        // A context of the keyboard: a name for the code.
        "Conversacion",
        "Marcable",
        // Saved in chats and told apart by its words, like the two errors above.
        "No está instalado en este ordenador.",
        // How older Kiris started the notice of a new way of paying, and named a thread that follows another: recognised.
        "Desde tu próximo mensaje, ",
        "Otra vía: ",
        // What an AI is told, in English for every language: a note in front of a message.
        "<system-reminder>n{nota} {THEIR_LANGUAGE}n</system-reminder>",
        "(Note from kiri: {nota} {THEIR_LANGUAGE})",
        "Keep answering in the language the person writes in.",
        "You are working in a copy of the project that kiri made for you: {}, on branch {}. The real folder is {}, \
         and do not change anything there: the person decides later whether to take your changes. Do not use \
         \"git stash\": it is shared by all the copies and the real folder, and one's work would get mixed with another's. \
         If you have to set something aside, save it in your branch.",
        // What an AI is told on going back.
        "Check how each file looks before changing it.",
        "an earlier message of theirs",
        "their message \"{message}\"",
        "The person has put these files back to how they were before {which}: {cuales}. What you \
         remember about them is no longer true. {MIRA}",
        "These stay as they ended up afterwards: {}.",
        "The files did not go back: they stay as they ended up afterwards.",
        "What was done with console commands, with agents or in other programs stays done.",
        "Anything else done with console commands, with agents or in other programs stays done.",
        "The person also put these back to how they were then: {which}.",
        "The person has gone back to this point of the conversation and you no longer see what came after it. {} {MIRA}",
        "This conversation carries on from another one from this point, and that one has carried \
         on its own way in the same folder. The files may not be as you remember them: check them before changing them.",
        "{} and {} more",
        // What an AI that can't take up a conversation halfway is handed.
        " This is only the end: the beginning does not fit.",
        "This conversation carries on from another one the person already had with you. This is what you both said, \
         so you can carry on from there; do not repeat it or answer it.{falta}nn{cabe}",
        "Person",
        // What the programs say, which is matched.
        "Invalid API key",
        "Unauthorized",
        "Credit balance is too low",
        "Insufficient Balance",
        "Please run /login",
        "Links:",
        "No files found",
        "No matches found",
        "[Showing results",
        "(Results are",
        "Found ",
        "Exit code ",
        // The plain answers other brands give to a permission, said in the person's language.
        "allow once",
        "yes, allow once",
        "accept once",
        "approve once",
        "proceed once",
        "run once",
        "allow always",
        "yes, always",
        "yes, allow always",
        "yes, always allow",
        "always approve",
        "approve always",
        "proceed always",
        "allow for session",
        "allow for this session",
        "allow this session",
        "yes, allow for this session",
        "approve for session",
        "approve for this session",
        "reject once",
        "deny once",
        "no, reject",
        "no, thanks",
        "never allow",
        "always reject",
        "always deny",
        "deny always",
        // The frame a drawing is put in.
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {ancho_suyo} {alto_suyo}\">{dentro}</svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {wide} {tall}\">{inside}</svg>",
        // The name of the keys of the image viewer, and the folder of Windows where a copy is offered to be saved.
        "Viewer",
        "Downloads",
        // Written in the message box and sent to the AI as it is: in English in every language.
        "{} (lines {desde} to {hasta})",
        // The context refresh's checkpoints: what git says when it does not get there, which only reaches a log of the
        // chat as the reason, the message of their commits and a variable of git's.
        "git took too long",
        "git did not name every file",
        "kiri: the files as they were before a context refresh",
        "kiri: the files as they were before going back",
        "kiri: the files as they were before /away",
        "kiri: the files around a turn",
        "GIT_{other}",
        "--format=%(refname) %(committerdate:unix)",
        // Variables of the environment, names in git and the folder of older copies.
        "KIRI_DATOS",
        "KIRI_SLOW_COPY",
        "KIRI_SLOW_TAKE_UP",
        "LOCALAPPDATA",
        "Lup",
        "DIR",
        "WORK_TREE",
        "COMMON_DIR",
        "OBJECT_DIRECTORY",
        "INDEX_FILE",
        "PREFIX",
        "GIT_{ajena}",
        "GIT_INDEX_FILE",
        "GIT_AUTHOR",
        "GIT_COMMITTER",
        "HEAD",
        "HEAD^{commit}",
        // What git says, which is matched.
        "not a git repository",
        // Messages of the save points kiri keeps in git: arguments of git, which kiri never shows.
        "The folder as it was when the copy was made",
        "The copy as it was",
        "The folder as it was",
        "The folder as it ends up",
        "kiri: the folder as it was when a message was sent to an AI",
        // What Claude Code and OpenCode say, which is matched.
        "Created file",
        "Wrote file",
        "No file checkpoint found",
        "still being copied",
        "rewinding is not enabled",
        "Unsupported control request",
        "No conversation found",
        // How a goal may say in Spanish that a folder is not to be touched: matched, not shown.
        "jamás",
        "sólo lectura",
        "sólo referencia",
        "sólo leer",
        "sólo lee",
        "como está",
        "está",
        "están",
        "ningún",
        "déjalo",
        "déjala",
        "mantén",
        "también",
        "código",
        "módulo",
        "añade",
        // Where Windows keeps what opens at sign-in.
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        // Where Windows notes how its Recycle Bin works, and the names it keeps for itself.
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\BitBucket\\Volume\\{cual}",
        "NukeOnDelete",
        "MaxCapacity",
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "CONIN$",
        "CONOUT$",
        "COM",
        "LPT",
        // What git says, which is matched, and the names of its files and marks.
        "GIT_OPTIONAL_LOCKS",
        "MERGE_MSG",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "No commits yet on ",
        "DD",
        "AU",
        "UD",
        "UA",
        "DU",
        "AA",
        "UU",
        "AD",
        "n\\ No newline at end of filen",
        "nBinary files ",
        "HEAD..{alli}",
        "HEAD:./{nombre}",
        "FETCH_HEAD",
        "GIT_TERMINAL_PROMPT",
        "LC_ALL",
        "would be overwritten",
        "fetch first",
        "stale info",
        "protected branch",
        "GH006",
        "GH013",
        "terminal prompts disabled",
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "Permission denied",
        "Host key verification failed",
        "Could not resolve host",
        "Could not connect",
        "Connection timed out",
        "Repository not found",
        "does not appear to be a git repository",
        "To ",
        "Done",
        // The review comments, written as a message of the person's to an AI and shown on screen: English in every language.
        "lines {} to {}",
        "{cuales} from before, since removed",
        "I've gone over the changes and have a comment.",
        "I've gone over the changes and have a few comments. Address all of them.",
        "{principio} If I ask something, answer without changing anything because of it.n",
        " (something there has changed since I wrote this)",
        "(plus 1 more line)n",
        "(plus {sobran} more lines)n",
        // What `/away` minds: folders of Windows, variables that move them or a sign-in, the folder of `gh`, variables
        // of git, letters of its flags and file names a pattern is tried against.
        "AppData",
        "Roaming",
        "Local",
        "LocalLow",
        "AppData/Roaming",
        "AppData/Local",
        "Users",
        "SystemRoot",
        "C:\\Windows",
        "ProgramFiles(x86)",
        "C:\\Program Files (x86)",
        "ProgramW6432",
        "ProgramData",
        "C:\\ProgramData",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HOME",
        "CD",
        "NotebookRead",
        "GNUPGHOME",
        "GH_CONFIG_DIR",
        "XDG_DATA_HOME",
        "GitHub CLI",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "SGLn",
        "README.md",
        "Cargo.toml",
        // Variables of the environment, for gh and the terminal.
        "GH_PROMPT_DISABLED",
        "NO_COLOR",
        "GH_NO_UPDATE_NOTIFIER",
        "TERM",
        "COLORTERM",
        "TERM_PROGRAM",
        // The variables a copy of the project finds its port in.
        "KIRI_PORT",
        "PORT",
        "PATH",
        // Names of a syntax, of where the keyboard is and of the comment mark of batch files.
        "Plain Text",
        "Terminal",
        "Archivo",
        "Archivo > (Input && mode == editor)",
        "REM",
        // Keys on the keyboard, the same in every language.
        "Ctrl+Z",
        "Ctrl X",
        "Ctrl C",
        "Ctrl V",
        "Ctrl G",
        "Ctrl F",
        // What an AI is told when the changes of a copy move, or the copy goes.
        "The changes you made in your copy of the project ({de}) are now in the real folder, {a}, \
                     not committed in git. From now on you work in {a}: do not change anything else in the copy.",
        "The changes that were brought over from your copy have been taken out of {de}.{y_a_la_ia} You \
                     are working in your copy of the project again, {a}, where they are still as they were when they were \
                     brought over.",
        "The copy of the project you were working in has been removed. You are now in the real folder, {}, and \
                 the changes you made in the copy are not there.",
        " and {} more",
        " What was changed there after bringing them over, including what you changed, has not been taken out and \
             is not in your copy: {cuales}{y_mas}.",
        // Names for the code: where the keyboard is, and variables of the environment.
        "ListaDeArchivos",
        "Comparar",
        "Ctrl S",
        "KIRI_DELANTE",
        "KIRI_REST",
        "KIRI_VENTANA",
        "KIRI_TRAY_ICON",
        "KIRI_TOASTS",
        // What Explorer calls the message it sends when it starts again.
        "TaskbarCreated",
        // Names of providers, brands, AIs and programs: the same in every language.
        "OpenRouter",
        "Vercel AI Gateway",
        "NEAR AI",
        "Anthropic",
        "OpenAI",
        "Google",
        "DeepSeek",
        "Alibaba (Qwen)",
        "Z.ai",
        "Moonshot (Kimi)",
        "Mistral",
        "Groq",
        "Together AI",
        "Fireworks AI",
        "Claude Code",
        "Codex",
        "Claude",
        "Antigravity",
        "Copilot",
        "GitHub",
        "Grok",
        "Gemini",
        "open source",
        "Alibaba",
        "Moonshot",
        "Meta",
        "MiniMax",
        "Xiaomi",
        "NVIDIA",
        "Microsoft",
        "Cohere",
        "Perplexity",
        "Amazon",
        "ByteDance",
        "Tencent",
        "Baidu",
        "StepFun",
        "Nous Research",
        "Ollama",
        "Cerebras",
        "Hugging Face",
        "Vercel",
        "LM Studio",
        // The name of a provider as it is saved: `shown_name` says it in the language in use.
        "Ollama, en tu ordenador",
        // Where a key is kept in Windows, what stands for it when printed, and what only breaks if kiri itself is wrong.
        "Lup/clave/{id}",
        "«clave tapada»",
        "la de kiri vale",
        "las de kiri valen",
        "BTreeMap::is_empty",
        // Variables of the environment, and the parts of their names that tell a key apart.
        "KEY",
        "TOKEN",
        "SECRET",
        "KEY_ID",
        "OPENROUTER_API_KEY",
        "AI_GATEWAY_API_KEY",
        "NEARAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "GOOGLE_GENERATIVE_AI_API_KEY",
        "XAI_API_KEY",
        "DEEPSEEK_API_KEY",
        "DASHSCOPE_API_KEY",
        "ZHIPU_API_KEY",
        "MOONSHOT_API_KEY",
        "MISTRAL_API_KEY",
        "GROQ_API_KEY",
        "TOGETHER_API_KEY",
        "FIREWORKS_API_KEY",
        "ANTHROPIC_BASE_URL",
        "ANTHROPIC_CUSTOM_HEADERS",
        "ANTHROPIC_MODEL",
        "ANTHROPIC_SMALL_FAST_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_DEFAULT_FABLE_MODEL",
        "ANTHROPIC_DEFAULT_{cual}_MODEL",
        "OPUS",
        "SONNET",
        "FABLE",
        "HAIKU",
        "KIRI_CLAVE",
        "KIRI_CLAVE_{}",
        "CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST",
        "OPENCODE_CONFIG_CONTENT",
        "OPENCODE_SESSION_ID",
        "XDG_CACHE_HOME",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "KIRI_INTERNET",
        "KIRI_WINGET",
        "KIRI_SITIOS",
        "APPDATA",
        "USERPROFILE",
        "ProgramFiles",
        // Folders where Git is put.
        "Programs",
        "Git",
        "Path",
        // Parts of a request.
        "Authorization",
        "Bearer {}",
        "POST",
        "GET",
        "Content-Type: application/jsonrn",
        "Accept: application/jsonrn",
        // Commands, and the folders and places of Windows where programs are.
        "winget install --id ",
        "npm install -g ",
        "winget install --id Anthropic.ClaudeCode -e",
        "winget install --id OpenAI.Codex -e",
        "winget install --id Google.AntigravityCLI -e",
        "winget install --id GitHub.Copilot -e",
        "winget install --id xAI.GrokBuild -e",
        "npm install -g @opencode/cli",
        "npm install -g @google/gemini-cli",
        "OpenJS.NodeJS.LTS",
        "C:\\Program Files",
        "WinGet",
        "HKCU\\Environment",
        "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
        "Microsoft\\WinGet\\Links",
        "GitHubCopilotCLI",
        "REG_EXPAND_SZ",
        "REG_SZ",
        // The files each AI reads, and the names of what Claude runs by itself. Variables of the environment.
        "SKILL.md",
        "GEMINI.md",
        "CLAUDE.md",
        "AGENTS.override.md",
        "AGENTS.md",
        "CLAUDE.local.md",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "UserPromptSubmit",
        "SessionStart",
        "SessionEnd",
        "Stop",
        "SubagentStart",
        "SubagentStop",
        "Notification",
        "PreCompact",
        "PostCompact",
        "PermissionRequest",
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
        "XDG_CONFIG_HOME",
        "COPILOT_HOME",
        "GEMINI_CLI_HOME",
        "GROK_HOME",
        // Marks in a script and in the hook's template, how a key usually starts, the names Windows gives what goes in the clipboard and where the keyboard is.
        "@echo off",
        "REM ",
        "HOOK_FILE",
        "SETTINGS_FILE",
        "AIza",
        "AKIA",
        "ExcludeClipboardContentFromMonitorProcessing",
        "CanIncludeInClipboardHistory",
        "CanUploadToCloudClipboard",
        "TuSistema",
        // Names of Claude's models, of the thinking levels as the AIs call them, of programs, fonts and windows.
        "Haiku",
        "Sonnet",
        "Opus",
        "Low",
        "Medium",
        "High",
        "Extra high",
        "Extra",
        "Max",
        "VS Code",
        "Wix Madefor Text",
        "Cascadia Mono",
        "Zed::Window",
        // For the code: the theme's name inside the toolkit, what is said to Discord, an error nobody reads and the size
        // of a drawing.
        "Tetsu",
        "Washi",
        "SET_ACTIVITY",
        "ERROR",
        "too long",
        "String::is_empty",
        "<svg width=\"{}\" height=\"{}\" ",
        // How begins what Claude Code writes in the person's place in its files.
        "Another Claude session sent",
        "This session is being continued",
        // Units, the same in every language.
        "GB",
        "MB",
        "KB",
        // A PowerShell command Claude is told to ask about, as PowerShell writes it.
        "Remove-Item *",
        // The words that derive the keys of a paired phone: changing one letter unpairs every phone.
        "hacia el móvil",
        "hacia kiri",
        "kiri en el móvil {VERSION} · {quien} · {hacia}",
        // Said only if Windows or kiri itself breaks while encrypting.
        "Windows gives no random numbers",
        "Windows does not do the sum",
        "nobody asks for that many keys",
        "Windows does not set up the key",
        "Windows does not seal the message",
        // What a browser reads: the lines and headers of an answer, and the types of what is served.
        "400 Bad Request",
        "405 Method Not Allowed",
        "404 Not Found",
        "503 Service Unavailable",
        "HTTP/1.1",
        "HTTP/1.1 101 Switching ProtocolsrnUpgrade: websocketrnConnection: UpgradernSec-WebSocket-Accept: {llave}rnrn",
        "text/plain; charset=utf-8",
        "HTTP/1.1 {linea}rnContent-Type: {tipo}rnContent-Length: {}rnConnection: closernCache-Control: no-storern\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; \
         connect-src ws://{sitio}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'rn\
         X-Content-Type-Options: nosniffrnX-Frame-Options: DENYrnReferrer-Policy: no-referrerrn\
         Cross-Origin-Resource-Policy: same-originrnrn",
        "text/javascript; charset=utf-8",
        // The line of the page's `texts.js` where its texts are written.
        "const TEXTS = {};",
        "const TEXTS = {json};",
        // Errors of a broken connection, which nobody reads.
        "odd frame",
        "no mask",
        "frame out of place",
        // Variables of the environment.
        "KIRI_RED",
        "COMPUTERNAME",
        // How the name of a variable or a block tells that it holds a key.
        "PASS",
        "PWD",
        "CLAVE",
        "CREDENTIAL",
        "PRIVATE KEY",
        // The studio: names of models and providers, which are the same in every language.
        "Runware",
        "Pika",
        "Replicate",
        "Wan 3.0",
        "Kling 4.5 Preview",
        "Muse Video 2",
        "MiniMax H3",
        "MiniMax H3 Max",
        "PixVerse V7",
        "Pika H3 Flex",
        "Grok Imagine Video 1.5",
        "HappyWan",
        "MAGI-2",
        "Seedance 2.6",
        "MiniMax H3 Max Turbo",
        "Seedance 2.6 Flash",
        "Veo 3.1 Fast",
        "FLUX 3.1 Image Quality",
        "FLUX 3.1 Image Fast",
        "FLUX 3 Image Edit",
        "Qwen Image 3.5",
        "Muse Image 2",
        "Recraft V4.1 Flash",
        "Seedream 5.5",
        "GPT Image 2.6 Economy",
        "Nano Banana 3",
        "GPT Image 2.6 Flare, high",
        "GPT Image 2.6 Sunburst, max",
        // How Runware's rate cards and answers call things.
        "Text/Image to Video · 720p",
        "Text/Image to Video · 1080p",
        "720p · with audio",
        "1080p · with audio",
        "USD",
        "Credits",
        "Balance",
        "NotFound",
        "N/A",
        // What fal is asked with and answers with.
        "PUT",
        "PATCH",
        "DELETE",
        "Idempotency-Key",
        "SECURE",
        "NEVER",
        "PROVISIONING",
        "STARTING",
        "RUNNING",
        "EXITED",
        "TERMINATED",
        "s=$(({ends}-$(date +%s))); [ $s -gt {most} ] && s={most}; [ $s -gt 0 ] && sleep $s",
        "Key {}",
        "X-Fal-Store-IO",
        "X-API-Key",
        "--{edge}rnContent-Disposition: form-data; name=\"content\"; filename=\"{}\"rnContent-Type: image/{}rnrn",
        "Content-Type",
        "multipart/form-data; boundary={edge}",
        "X-Fal-Object-Lifecycle-Preference",
        "IN_QUEUE",
        "IN_PROGRESS",
        "COMPLETED",
        // How a model knows the pictures it is sent.
        "Image {}",
        "Image{}",
        // What ffmpeg says of a file.
        "Stream #",
        " Audio: ",
        " Video: ",
        "Duration: ",
        // Internal AI review prompts and Kiri Agent product name.
        "Kiri Agent",
        "Failed CI checks:n",
        "Status:n{}nn",
        "Diff:n{}",
        "Review the current worktree diff for bugs, security/edge-case breaks, and test reward hacking.",
        // Strings in FOR_AN_AI files that happen to contain words also found in es.yml ("llama", "total", "memoria", "si", "siempre").
        "KIRI_LLAMA_URL",
        "KIRI_SPECIALIST_BASE_URL",
        "llama",
        "llama.cpp",
        "llama.cpp/",
        "llama.cpp/{raw}",
        "llama/",
        "llama_url",
        "groq/llama-3.3-70b-versatile",
        "Llama 3.3 70B (Groq)",
        "memoria.json",
        "si",
        "siempre",
        "specialist model `{raw}` is neither a direct HTTP model (Kiri Agent, Vercel/OpenAI-compatible, Ollama, llama.cpp) nor a configured CLI provider (claude, codex, antigravity/agy, opencode)",
        "Return only a concise surgical spec for the coding request below. Inspect the actual repository with read-only tools before specifying coordinates: at most 8 model requests total, no writes or shell. Tools are scoped to the project root. Use these headings: Read ONLY: file:start-end, Edit ONLY: file, Exact change:, and Verification & Build:. No narration.nnRequest:n{clipped}",
    ];

    fn outside_braces(text: &str) -> String {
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
        plain
    }

    /// Whether it reads like something written for a person: several words, a capital first or a Spanish letter. One word
    /// in lowercase with no accent would slip through.
    fn looks_visible(text: &str) -> bool {
        let plain = outside_braces(text);
        let words = plain.split_whitespace().filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() > 1).count();
        words > 1
            // A capital first, but not a lone letter: that is a key on the keyboard.
            || plain.trim_start().chars().next().is_some_and(char::is_uppercase) && plain.trim().chars().count() > 1
            || has_spanish_letters(&plain)
    }

    fn has_spanish_letters(text: &str) -> bool {
        text.chars().any(|letter| "áéíóúñ¿¡«»".contains(letter))
    }

    /// The words of a text, in lowercase and without accents. What goes between braces is names of the code.
    fn words(text: &str) -> Vec<String> {
        let plain = |letter: char| match letter {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            other => other,
        };
        let outside = outside_braces(text).to_lowercase().chars().map(plain).collect::<String>();
        outside.split(|letter: char| !letter.is_alphabetic()).filter(|word| word.len() > 1).map(String::from).collect()
    }

    /// The words `es.yml` uses and `en.yml` never does: what tells a text is in Spanish when it has no accent.
    fn spanish_words() -> BTreeSet<String> {
        let all = |locale: &str| texts(locale).values().flat_map(|text| words(text)).collect::<BTreeSet<String>>();
        let mut only = &all(SPANISH) - &all(DEFAULT);
        only.retain(|word| !ENGLISH_TOO.contains(&word.as_str()));
        only
    }

    /// Spanish with or without accents. A set of punctuation marks has no words, and an address is not prose.
    fn in_spanish(text: &str, spanish: &BTreeSet<String>) -> bool {
        !text.starts_with("https://")
            && (has_spanish_letters(text) && text.chars().any(char::is_alphabetic) || words(text).iter().any(|word| spanish.contains(word)))
    }

    /// The texts left in the code that should be in `locales/`, and the entries of the lists above that excuse nothing.
    fn check_the_code() -> (Vec<String>, Vec<&'static str>) {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        sources(&src, &mut files);
        let spanish = spanish_words();
        let (mut left, mut used) = (vec![], BTreeSet::new());
        for file in &files {
            let listed = |list: &[&'static str]| list.iter().copied().find(|name| file.ends_with(name));
            let (word_list, for_an_ai) = (listed(&WORD_LISTS), listed(&FOR_AN_AI));
            used.extend(for_an_ai);
            let writes_files = file.parent().is_some_and(|folder| folder.ends_with("tu_sistema"));
            for (text, is_key) in literals(&read(file)) {
                let fails = if for_an_ai.is_some() { in_spanish(&text, &spanish) } else { looks_visible(&text) };
                if is_key || !fails {
                    continue;
                }
                let exact = |list: &[&'static str]| list.iter().copied().find(|entry| *entry == text);
                let excuse = word_list
                    .filter(|_| !has_spanish_letters(&text) && text.starts_with(|letter: char| letter.is_ascii_lowercase()))
                    .or_else(|| TEMPLATES.iter().copied().find(|start| writes_files && text.starts_with(start)))
                    .or_else(|| for_an_ai.and_then(|_| exact(OLD_SPANISH)))
                    .or_else(|| exact(ALLOWED));
                match excuse {
                    Some(entry) => _ = used.insert(entry),
                    None => left.push(format!("{}: {text}", file.strip_prefix(&src).unwrap().display())),
                }
            }
        }
        let lists = [&FOR_AN_AI[..], &WORD_LISTS[..], TEMPLATES, OLD_SPANISH, ALLOWED];
        let unused = lists.into_iter().flatten().copied().filter(|entry| !used.contains(entry)).collect();
        (left, unused)
    }

    #[test]
    fn no_text_for_a_person_is_left_in_the_code() {
        let (left, _) = check_the_code();
        assert!(left.is_empty(), "move these to locales/:\n{}", left.join("\n"));
    }

    #[test]
    fn every_exception_still_excuses_something() {
        let (_, unused) = check_the_code();
        assert!(unused.is_empty(), "take these out of the lists:\n{}", unused.join("\n"));
    }
}
