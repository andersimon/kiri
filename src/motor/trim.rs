//! Native bounded output handling for kiri's internal commands, helpers and specialist calls.
//! Strips terminal escapes, collapses repetitive cargo/git noise, caps text to a strict line/byte
//! budget with a head+tail view, can keep the full output in a temporary file, detects `rtk` on PATH,
//! and watches tool loops so the primary agent can be nudged out of tunnel vision.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A line/byte cap for trimmed output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl Budget {
    /// Default cap for internal helper output.
    #[allow(dead_code)]
    pub const DEFAULT: Self = Self { max_lines: 120, max_bytes: 12_000 };
    /// Cap for a specialist evidence summary returned to the primary agent.
    pub const SPECIALIST: Self = Self { max_lines: 25, max_bytes: 4_000 };
}

/// Result of trimming one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trimmed {
    pub text: String,
    pub truncated: bool,
    /// Where the untrimmed text was kept when it was cut.
    pub full_path: Option<PathBuf>,
    pub original_lines: usize,
    pub original_bytes: usize,
}

/// Removes ANSI terminal control sequences and normalizes line endings.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    // CSI sequence ends with a byte from '@' to '~'.
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    // OSC sequence ends with BEL or ST (ESC backslash).
                    while let Some(n) = chars.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
        } else if c == '\r' {
            if chars.peek() != Some(&'\n') {
                out.push('\n');
            }
        } else if c.is_control() && c != '\n' && c != '\t' {
            // Drop other terminal controls.
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether a line is routine build/tool progress that adds no evidence or error detail.
pub fn is_noise_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    const PREFIXES: &[&str] = &[
        "Compiling ",
        "Checking ",
        "Blocking waiting for file lock",
        "Updating crates.io index",
        "Updating git repository",
        "Locking ",
        "Downloading crates ",
        "Downloaded ",
        "Fresh ",
        "Collecting ",
        "remote: Counting objects",
        "remote: Compressing objects",
        "remote: Enumerating objects",
        "Receiving objects:",
        "Resolving deltas:",
        "Compressing objects:",
        "Counting objects:",
        "Writing objects:",
        "Unpacking objects:",
        "hint: ",
        "warning: unused import",
        "warning: unused variable",
        " * [new branch]",
        " * [new tag]",
    ];
    PREFIXES.iter().any(|prefix| trimmed.starts_with(prefix))
        || trimmed.starts_with("Finished `")
            && trimmed.contains("profile")
        || is_git_status_count(trimmed)
        || is_cargo_metric(trimmed)
}

fn is_git_status_count(line: &str) -> bool {
    let lower = line.to_lowercase();
    (lower.starts_with("remote:") || lower.contains("objects")) && lower.contains("%")
}

fn is_cargo_metric(line: &str) -> bool {
    line.ends_with("s") && line.starts_with("   ") && line.contains(" in ")
}

/// Strips escapes, collapses repetitive noise, and normalizes blank-line runs.
pub fn clean_lines(raw: &str) -> Vec<String> {
    let plain = strip_ansi(raw);
    let mut lines: Vec<String> = Vec::new();
    let mut omitted_noise = 0usize;
    let mut blank_run = 0usize;
    let mut i = 0usize;
    let all: Vec<&str> = plain.lines().collect();
    while i < all.len() {
        let line = all[i].trim_end();
        if is_noise_line(line) {
            omitted_noise += 1;
            i += 1;
            continue;
        }
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                lines.push(String::new());
            }
            i += 1;
            continue;
        }
        blank_run = 0;
        // Collapse consecutive identical lines into one with a repeat count.
        let mut repeats = 1usize;
        while i + repeats < all.len() && all[i + repeats].trim_end() == line {
            repeats += 1;
            omitted_noise += 0;
        }
        if repeats > 1 {
            lines.push(format!("{line}  [x{repeats}]"));
            i += repeats;
        } else {
            lines.push(line.to_string());
            i += 1;
        }
    }
    if omitted_noise > 3 {
        let note = format!("... ({omitted_noise} repetitive cargo/git lines omitted) ...");
        let at = lines.len().min(1);
        lines.insert(at, note);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

fn byte_cap_prefix(line: &str, max_bytes: usize) -> String {
    if line.len() <= max_bytes {
        return line.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &line[..end])
}

fn head_tail_lines(lines: &[String], marker: &str, max_lines: usize, max_bytes: usize) -> String {
    if max_lines == 0 || max_bytes == 0 {
        return String::new();
    }
    let marker_line = marker.to_string();
    let usable = max_lines.saturating_sub(1);
    let head_lines = usable / 2;
    let tail_lines = usable.saturating_sub(head_lines);
    let mut out: Vec<String> = Vec::new();
    for line in lines.iter().take(head_lines) {
        out.push(byte_cap_prefix(line, max_bytes));
    }
    out.push(marker_line);
    if tail_lines > 0 {
        let start = lines.len().saturating_sub(tail_lines);
        for line in lines.iter().skip(start) {
            out.push(byte_cap_prefix(line, max_bytes));
        }
    }
    let mut text = out.join("\n");
    if text.len() > max_bytes {
        // Keep the marker visible even when the byte cap is very small.
        let mut end = max_bytes;
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

fn write_full_output(raw: &str, label: &str) -> Option<PathBuf> {
    let base = std::env::temp_dir().join("kiri-trim");
    std::fs::create_dir_all(&base).ok()?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis();
    let safe: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(48)
        .collect();
    let name = format!("{}-{}-{stamp}.log", if safe.is_empty() { "output" } else { &safe }, std::process::id());
    let path = base.join(name);
    std::fs::write(&path, raw).ok()?;
    Some(path)
}

/// Trims without saving a temporary file.
pub fn trim_to_text(raw: &str, budget: Budget) -> String {
    trim_inner(raw, budget, None).text
}

/// Trims raw output and keeps the full text in a temporary file when the budget cuts it.
pub fn trim_output(raw: &str, budget: Budget, label: &str) -> Trimmed {
    trim_inner(raw, budget, Some(label))
}

fn trim_inner(raw: &str, budget: Budget, label: Option<&str>) -> Trimmed {
    let original_lines = raw.lines().count();
    let original_bytes = raw.len();
    let lines = clean_lines(raw);
    let cleaned = lines.join("\n");
    let within_lines = lines.len() <= budget.max_lines;
    let within_bytes = cleaned.len() <= budget.max_bytes;
    if within_lines && within_bytes {
        return Trimmed {
            text: cleaned,
            truncated: false,
            full_path: None,
            original_lines,
            original_bytes,
        };
    }
    let full_path = label.and_then(|label| write_full_output(raw, label));
    let marker = match &full_path {
        Some(path) => format!(
            "... [trimmed from {} lines / {} bytes; full output: {}] ...",
            original_lines,
            original_bytes,
            path.display()
        ),
        None => format!("... [trimmed from {} lines / {} bytes] ...", original_lines, original_bytes),
    };
    let text = head_tail_lines(&lines, &marker, budget.max_lines, budget.max_bytes);
    Trimmed {
        text,
        truncated: true,
        full_path,
        original_lines,
        original_bytes,
    }
}

/// Finds `rtk` on the given PATH entries.
pub fn rtk_on_path_in(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    for dir in paths {
        for name in ["rtk.exe", "rtk", "rtk.cmd"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Auto-detects `rtk` on the current PATH.
#[allow(dead_code)]
pub fn rtk_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    rtk_on_path_in(std::env::split_paths(&path))
}

/// Wraps a git/cargo command through `rtk` when it is available on PATH, otherwise leaves it untouched.
/// `rtk_path` is passed explicitly so this is deterministic and testable.
pub fn maybe_through_rtk_with(rtk_path: Option<&Path>, program: &str, args: &[String]) -> (PathBuf, Vec<String>) {
    let command = Path::new(program).file_stem().and_then(|name| name.to_str()).unwrap_or(program).to_lowercase();
    let eligible = matches!(command.as_str(), "cargo" | "git");
    match (eligible, rtk_path) {
        (true, Some(rtk)) => {
            let mut wrapped = Vec::with_capacity(args.len() + 1);
            wrapped.push(program.to_string());
            wrapped.extend(args.iter().cloned());
            (rtk.to_path_buf(), wrapped)
        }
        _ => (PathBuf::from(program), args.to_vec()),
    }
}

/// Same as `maybe_through_rtk_with`, using the real PATH.
#[allow(dead_code)]
pub fn maybe_through_rtk(program: &str, args: &[String]) -> (PathBuf, Vec<String>) {
    let rtk = rtk_on_path();
    maybe_through_rtk_with(rtk.as_deref(), program, args)
}

/// Whether a tool only reads and cannot move the work forward by itself.
pub fn is_read_only_tool(tool: &str) -> bool {
    let lower = tool.to_lowercase();
    if lower.contains("kiri_repo_scout") || lower.contains("kiri_web_research") || lower.contains("kiri_blind_review") {
        return true;
    }
    let bare = lower.rsplit(['_', ':', '.']).next().unwrap_or(&lower);
    matches!(
        bare,
        "read"
            | "readfile"
            | "read_file"
            | "grep"
            | "glob"
            | "search"
            | "find"
            | "list"
            | "ls"
            | "cat"
            | "head"
            | "tail"
            | "view"
            | "webfetch"
            | "websearch"
            | "web_search"
            | "notebookread"
            | "codebase_search"
    ) || lower.starts_with("mcp__") && (lower.contains("search") || lower.contains("read") || lower.contains("fetch"))
}

/// Watches tool calls for repeated identical failures and runaway read-only exploration.
#[derive(Debug, Clone)]
pub struct LoopBreaker {
    repeat_limit: usize,
    read_only_limit: usize,
    last_failure: Option<(String, usize)>,
    consecutive_read_only: usize,
}

impl Default for LoopBreaker {
    fn default() -> Self {
        Self { repeat_limit: 3, read_only_limit: 14, last_failure: None, consecutive_read_only: 0 }
    }
}

impl LoopBreaker {
    pub fn with_limits(repeat_limit: usize, read_only_limit: usize) -> Self {
        Self {
            repeat_limit: repeat_limit.max(1),
            read_only_limit: read_only_limit.max(1),
            last_failure: None,
            consecutive_read_only: 0,
        }
    }

    /// Observes one finished tool call. Returns a concise tail hint when the loop guard fires.
    pub fn observe(&mut self, tool: &str, input: &str, failed: bool) -> Option<String> {
        if failed {
            let fingerprint = format!("{tool}|{input}");
            let count = match &self.last_failure {
                Some((last, count)) if last == &fingerprint => count + 1,
                _ => 1,
            };
            if count >= self.repeat_limit {
                self.last_failure = None;
                self.consecutive_read_only = 0;
                return Some(format!(
                    "[kiri recovery] Repeated failing call `{tool}` ({count}x). Stop repeating the same call; read the error, change the approach, or summarize what is blocked."
                ));
            }
            self.last_failure = Some((fingerprint, count));
        } else {
            self.last_failure = None;
        }
        if is_read_only_tool(tool) {
            self.consecutive_read_only += 1;
            if self.consecutive_read_only >= self.read_only_limit {
                let steps = self.consecutive_read_only;
                self.consecutive_read_only = 0;
                return Some(format!(
                    "[kiri recovery] {steps} consecutive read-only steps without progress. Stop broad exploration; summarize the evidence you have or make the next concrete change."
                ));
            }
        } else {
            self.consecutive_read_only = 0;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn strips_ansi_and_normalizes_controls() {
        let raw = "\x1b[31merror\x1b[0m\r\nplain\x1b]0;title\x07 ok\rnext";
        let plain = strip_ansi(raw);
        assert_eq!(plain, "error\nplain ok\nnext");
        assert!(!plain.contains('\x1b'));
    }

    #[test]
    fn collapses_cargo_and_git_noise_and_duplicate_lines() {
        let raw = "Compiling a v1\nCompiling b v2\nChecking c v3\nwarning: real issue\nsame\nsame\nsame\nerror: boom\nhint: noisy\nFinished `dev` profile in 1.20s";
        let lines = clean_lines(raw);
        let text = lines.join("\n");
        assert!(text.contains("warning: real issue"), "{text}");
        assert!(text.contains("error: boom"), "{text}");
        assert!(text.contains("same  [x3]"), "{text}");
        assert!(text.contains("repetitive cargo/git lines omitted"), "{text}");
        assert!(!text.contains("Compiling a"), "{text}");
        assert!(!text.contains("hint: noisy"), "{text}");
    }

    #[test]
    fn caps_to_line_and_byte_budget_with_head_tail_and_full_copy() {
        let raw = (0..400).map(|i| format!("line {i}: evidence item")).collect::<Vec<_>>().join("\n");
        let budget = Budget { max_lines: 12, max_bytes: 600 };
        let trimmed = trim_output(&raw, budget, "unit");
        assert!(trimmed.truncated);
        assert!(trimmed.text.lines().count() <= 12, "{}", trimmed.text);
        assert!(trimmed.text.len() <= 600, "{}", trimmed.text);
        assert!(trimmed.text.contains("line 0:"), "{}", trimmed.text);
        assert!(trimmed.text.contains("line 399:"), "{}", trimmed.text);
        assert!(trimmed.text.contains("trimmed from 400 lines"), "{}", trimmed.text);
        let path = trimmed.full_path.expect("full output path");
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        fs::remove_file(path).ok();
        // Small inputs stay untouched.
        let short = trim_output("hi\nthere", budget, "unit");
        assert!(!short.truncated);
        assert_eq!(short.text, "hi\nthere");
        assert!(short.full_path.is_none());
        // The text-only entry point never writes a file.
        let text = trim_to_text(&raw, budget);
        assert!(text.len() <= 600);
    }

    #[test]
    fn detects_rtk_and_wraps_only_read_heavy_commands() {
        let dir = std::env::temp_dir().join(format!("kiri-rtk-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let rtk = dir.join("rtk.exe");
        fs::write(&rtk, "").unwrap();
        assert_eq!(rtk_on_path_in([dir.clone()]), Some(rtk.clone()));
        let args = vec!["status".to_string()];
        assert_eq!(maybe_through_rtk_with(Some(&rtk), "git", &args), (rtk.clone(), vec!["git".into(), "status".into()]));
        assert_eq!(maybe_through_rtk_with(Some(&rtk), "python", &args), (PathBuf::from("python"), args.clone()));
        assert_eq!(maybe_through_rtk_with(None, "git", &args), (PathBuf::from("git"), args));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn loop_breaker_flags_repeated_failures_and_runaway_reads() {
        let mut breaker = LoopBreaker::with_limits(3, 3);
        assert!(breaker.observe("Bash", "cargo test", true).is_none());
        assert!(breaker.observe("Bash", "cargo test", true).is_none());
        let hint = breaker.observe("Bash", "cargo test", true).unwrap();
        assert!(hint.contains("Repeated failing call"), "{hint}");
        assert!(breaker.observe("Bash", "cargo test", false).is_none());
        assert!(breaker.observe("Read", "a", false).is_none());
        assert!(breaker.observe("Grep", "b", false).is_none());
        assert!(breaker.observe("Read", "c", false).is_some());
        // A write resets the read-only streak.
        assert!(breaker.observe("Edit", "x", false).is_none());
        assert!(breaker.observe("Read", "d", false).is_none());
        assert!(breaker.observe("Edit", "x", true).is_none());
        assert!(breaker.observe("Edit", "x", true).is_none());
        assert!(breaker.observe("Edit", "x", true).is_some());
    }
}
