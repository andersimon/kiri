//! Five native tools scoped to one chat worktree. File access cannot escape it; commands require a
//! person-approved decision from the engine, and command/search output goes through kiri's trimmer.

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::motor::{orden_sin_ventana, trim};

const MAX_FILE_READ: u64 = 2 * 1024 * 1024;
const MAX_FILE_WRITE: usize = 1024 * 1024;
const MAX_WALK_FILES: usize = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub error: bool,
}

impl ToolOutput {
    fn okay(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: false }
    }

    fn failed(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: true }
    }
}

/// Executes native tools. The permission callback is invoked only for `run_command`.
#[derive(Debug, Clone)]
pub struct NativeTools {
    root: PathBuf,
}

impl NativeTools {
    pub fn new(root: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|error| format!("cannot open project folder: {error}"))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn call(&self, name: &str, arguments: &Value, permit: &mut dyn FnMut(&str) -> bool) -> ToolOutput {
        match name {
            "read_file" => read_file_result(self, arguments),
            "write_file" => write_file(self, arguments),
            "edit_file" => edit_file(self, arguments),
            "search_files" => search_files(self, arguments),
            "run_command" => run_command(self, arguments, permit),
            other => ToolOutput::failed(format!("unknown native tool: {other}")),
        }
    }

    fn path(&self, requested: &str) -> Result<PathBuf, String> {
        let requested = Path::new(requested.trim());
        let joined = if requested.is_absolute() { requested.to_path_buf() } else { self.root.join(requested) };
        let normalized = lexical_normalize(&joined)?;
        if !normalized.starts_with(&self.root) {
            return Err("path is outside this chat's project folder".into());
        }
        // Also reject a symlink inside the project pointing outside it.
        if normalized.exists() {
            let actual = normalized.canonicalize().map_err(|error| format!("cannot resolve path: {error}"))?;
            if !actual.starts_with(&self.root) {
                return Err("resolved path is outside this chat's project folder".into());
            }
            return Ok(actual);
        }
        // For a new file, its nearest existing parent must still resolve inside the worktree.
        let mut parent = normalized.as_path();
        while !parent.exists() {
            parent = parent.parent().ok_or("path does not exist")?;
        }
        let actual_parent = parent.canonicalize().map_err(|error| format!("cannot resolve parent path: {error}"))?;
        if !actual_parent.starts_with(&self.root) {
            return Err("resolved path is outside this chat's project folder".into());
        }
        Ok(normalized)
    }
}

fn lexical_normalize(path: &Path) -> Result<PathBuf, String> {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => clean.push(prefix.as_os_str()),
            Component::RootDir => clean.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !clean.pop() {
                    return Err("path escapes the project folder".into());
                }
            }
            Component::Normal(part) => clean.push(part),
        }
    }
    Ok(clean)
}

fn argument_path(tools: &NativeTools, arguments: &Value) -> Result<PathBuf, String> {
    let path = arguments["path"].as_str().or_else(|| arguments["file_path"].as_str()).unwrap_or_default();
    tools.path(path)
}

fn read_file_result(tools: &NativeTools, arguments: &Value) -> ToolOutput {
    match read_file(tools, arguments) {
        Ok(result) => result,
        Err(error) => ToolOutput::failed(error),
    }
}

fn read_file(tools: &NativeTools, arguments: &Value) -> Result<ToolOutput, String> {
    let path = argument_path(tools, arguments)?;
    let metadata = path.metadata().map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("not a file: {}", path.display()));
    }
    if metadata.len() > MAX_FILE_READ {
        return Err(format!("file is larger than {MAX_FILE_READ} bytes"));
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("cannot read file: {error}"))?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = arguments["start_line"].as_u64().unwrap_or(1).max(1) as usize;
    let end = arguments["end_line"].as_u64().unwrap_or(lines.len() as u64).min(lines.len() as u64) as usize;
    if start > end {
        return Err("start_line is after end_line".into());
    }
    if start > lines.len() {
        return Ok(ToolOutput::okay("no lines in that range"));
    }
    let mut shown = Vec::with_capacity(end.saturating_sub(start) + 1);
    for (index, line) in lines[start - 1..end].iter().enumerate() {
        shown.push(format!("{}: {line}", start + index));
    }
    let output = shown.join("\n");
    let trimmed = trim::trim_output(&output, trim::Budget::DEFAULT, "native-read-file");
    Ok(ToolOutput { text: trimmed.text, error: false })
}

fn write_file(tools: &NativeTools, arguments: &Value) -> ToolOutput {
    let path = match argument_path(tools, arguments) {
        Ok(path) => path,
        Err(error) => return ToolOutput::failed(error),
    };
    let Some(content) = arguments["content"].as_str() else {
        return ToolOutput::failed("content must be a string");
    };
    if content.len() > MAX_FILE_WRITE {
        return ToolOutput::failed(format!("content exceeds the {MAX_FILE_WRITE}-byte write limit"));
    }
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return ToolOutput::failed(format!("cannot create parent folder: {error}"));
    }
    match std::fs::write(&path, content) {
        Ok(()) => ToolOutput::okay(format!("wrote {} ({} bytes)", path.display(), content.len())),
        Err(error) => ToolOutput::failed(format!("write failed: {error}")),
    }
}

fn edit_file(tools: &NativeTools, arguments: &Value) -> ToolOutput {
    let path = match argument_path(tools, arguments) {
        Ok(path) => path,
        Err(error) => return ToolOutput::failed(error),
    };
    let Some(old) = arguments["old_string"].as_str().filter(|old| !old.is_empty()) else {
        return ToolOutput::failed("old_string must be a non-empty string");
    };
    let Some(new) = arguments["new_string"].as_str() else {
        return ToolOutput::failed("new_string must be a string");
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => return ToolOutput::failed(format!("cannot read file: {error}")),
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return ToolOutput::failed("edit_file only edits UTF-8 text files");
    };
    let matches = text.matches(old).count();
    if matches != 1 {
        return ToolOutput::failed(format!("old_string occurs {matches} times; exactly one occurrence is required"));
    }
    let changed = text.replacen(old, new, 1);
    if changed.len() > MAX_FILE_WRITE {
        return ToolOutput::failed("edited file exceeds the write limit");
    }
    match std::fs::write(&path, changed) {
        Ok(()) => ToolOutput::okay(format!("edited {}: one exact replacement", path.display())),
        Err(error) => ToolOutput::failed(format!("edit failed: {error}")),
    }
}

fn search_files(tools: &NativeTools, arguments: &Value) -> ToolOutput {
    let Some(pattern) = arguments["pattern"].as_str().filter(|pattern| !pattern.is_empty()) else {
        return ToolOutput::failed("pattern must be a non-empty string");
    };
    let scope = match arguments["path"].as_str() {
        Some(path) => argument_path(tools, &serde_json::json!({"path": path})),
        None => Ok(tools.root.clone()),
    }
    .map_err(|error| ToolOutput::failed(error));
    let scope = match scope {
        Ok(scope) => scope,
        Err(output) => return output,
    };
    let regex = arguments["regex"].as_bool().unwrap_or(false);
    let ignore_case = arguments["ignore_case"].as_bool().unwrap_or(false);
    let result = match find_rg() {
        Some(rg) => search_with_rg(tools, &rg, &scope, pattern, regex, ignore_case),
        None if regex => Err("regex search requires ripgrep (`rg`) on PATH".into()),
        None => search_without_rg(&scope, pattern, ignore_case),
    };
    match result {
        Ok(raw) => {
            if raw.is_empty() {
                return ToolOutput::okay("no matches");
            }
            let trimmed = trim::trim_output(&raw, trim::Budget::DEFAULT, "native-search-files");
            ToolOutput { text: trimmed.text, error: false }
        }
        Err(error) => ToolOutput::failed(error),
    }
}

fn find_rg() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|dir| dir.join("rg.exe")).chain(std::env::split_paths(&path).map(|dir| dir.join("rg"))).find(|candidate| candidate.is_file())
}

fn search_with_rg(
    tools: &NativeTools,
    rg: &Path,
    scope: &Path,
    pattern: &str,
    regex: bool,
    ignore_case: bool,
) -> Result<String, String> {
    let mut command = orden_sin_ventana(rg);
    command
        .current_dir(&tools.root)
        .args(["--line-number", "--column", "--no-heading", "--color=never", "--max-columns=400", "--max-count=100", "--max-filesize=2M", "--glob", "!.git/**", "--glob", "!target/**", "--glob", "!node_modules/**"]);
    if ignore_case {
        command.arg("--ignore-case");
    }
    if !regex {
        command.arg("--fixed-strings");
    }
    command.arg("--").arg(pattern).arg(scope).stdout(Stdio::piped()).stderr(Stdio::piped());
    let output = command.output().map_err(|error| format!("cannot run ripgrep: {error}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        match output.status.code() {
            // No matches is an ordinary empty result.
            Some(1) => return Ok(String::new()),
            _ => {
                let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if !why.is_empty() {
                    return Err(why);
                }
            }
        }
    }
    if output.stdout.is_empty() {
        text = String::from_utf8_lossy(&output.stderr).into_owned();
        if text.trim().is_empty() {
            return Err("ripgrep returned no output".into());
        }
    }
    Ok(text)
}

fn search_without_rg(scope: &Path, pattern: &str, ignore_case: bool) -> Result<String, String> {
    let wanted = if ignore_case { pattern.to_lowercase() } else { pattern.to_string() };
    let mut results = Vec::new();
    let mut visited = 0usize;
    let mut visit = |path: &Path| -> Result<(), String> {
        let Ok(bytes) = std::fs::read(path) else { return Ok(()) };
        if bytes.len() as u64 > MAX_FILE_READ {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&bytes);
        for (index, line) in text.lines().enumerate() {
            let haystack = if ignore_case { line.to_lowercase() } else { line.to_string() };
            if haystack.contains(&wanted) {
                results.push(format!("{}:{}:{line}", path.display(), index + 1));
                if results.len() >= 500 {
                    return Err("match limit reached".to_string());
                }
            }
        }
        Ok(())
    };
    walk_files(scope, &mut visited, &mut visit)?;
    Ok(results.join("\n"))
}

fn walk_files(path: &Path, visited: &mut usize, visit: &mut dyn FnMut(&Path) -> Result<(), String>) -> Result<(), String> {
    if *visited >= MAX_WALK_FILES {
        return Ok(());
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    if metadata.is_file() {
        *visited += 1;
        return visit(path);
    }
    if !metadata.is_dir() {
        return Ok(());
    }
    let entries = std::fs::read_dir(path).map_err(|error| error.to_string())?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if matches!(name.to_str(), Some(".git" | "target" | "node_modules" | ".kiri")) {
            continue;
        }
        walk_files(&entry.path(), visited, &mut *visit)?;
    }
    Ok(())
}

fn run_command(tools: &NativeTools, arguments: &Value, permit: &mut dyn FnMut(&str) -> bool) -> ToolOutput {
    let Some(command) = arguments["command"].as_str().map(str::trim).filter(|command| !command.is_empty()) else {
        return ToolOutput::failed("command must be a non-empty string");
    };
    if !permit(command) {
        return ToolOutput::failed(crate::motor::DICHO_QUE_NO);
    }
    let timeout = Duration::from_secs(arguments["timeout_seconds"].as_u64().unwrap_or(30).clamp(1, 300));
    match execute_project_command(tools, command, timeout) {
        Ok((code, output)) => {
            let status = format!("exit_code: {}\n", code.map_or("terminated".to_string(), |code| code.to_string()));
            let trimmed = trim::trim_output(&format!("{status}{output}"), trim::Budget::DEFAULT, "native-run-command");
            ToolOutput { text: trimmed.text, error: code != Some(0) }
        }
        Err(error) => ToolOutput::failed(error),
    }
}

fn execute_project_command(tools: &NativeTools, command: &str, timeout: Duration) -> Result<(Option<i32>, String), String> {
    let words: Vec<String> = command.split_whitespace().map(String::from).collect();
    let first = words.first().map(String::as_str).unwrap_or_default();
    let direct = ["cargo", "git"].contains(&first) && !command.contains(['|', '&', '<', '>']);
    let (program, args) = if direct {
        let args = words[1..].to_vec();
        trim::maybe_through_rtk(first, &args)
    } else {
        #[cfg(windows)]
        let program = PathBuf::from("cmd.exe");
        #[cfg(not(windows))]
        let program = PathBuf::from("sh");
        #[cfg(windows)]
        let args = vec!["/C".to_string(), command.to_string()];
        #[cfg(not(windows))]
        let args = vec!["-c".to_string(), command.to_string()];
        (program, args)
    };
    let mut command = orden_sin_ventana(&program);
    let mut child = command
        .current_dir(tools.root())
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start command: {error}"))?;
    let read_all = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let result = pipe.read_to_end(&mut bytes);
            (result.map(|_| ()), bytes)
        })
    };
    let stdout = read_all(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>).unwrap_or_else(|| Box::new(std::io::empty())));
    let stderr = read_all(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>).unwrap_or_else(|| Box::new(std::io::empty())));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                child.kill().ok();
                child.wait().ok();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break None,
        }
    };
    let (out_result, out) = stdout.join().map_err(|_| "command output thread failed")?;
    let (err_result, err) = stderr.join().map_err(|_| "command error thread failed")?;
    out_result.map_err(|error| error.to_string())?;
    err_result.map_err(|error| error.to_string())?;
    if status.is_none() {
        return Err(format!("command exceeded {} seconds", timeout.as_secs()));
    }
    let mut combined = String::from_utf8_lossy(&out).into_owned();
    if !err.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&String::from_utf8_lossy(&err));
    }
    Ok((status.map(|status| status.code()).unwrap_or(Some(1)), combined))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(name: &str) -> (PathBuf, NativeTools) {
        let root = std::env::temp_dir().join(format!("kiri-native-tools-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        let tools = NativeTools::new(&root).unwrap();
        (root, tools)
    }

    #[test]
    fn file_tools_are_scoped_and_edit_is_exact() {
        let (root, tools) = project("files");
        let writes = tools.call("write_file", &json!({"path":"src/a.txt","content":"alpha\nbeta\nalpha\n"}), &mut |_| false);
        assert!(!writes.error);
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "alpha\nbeta\nalpha\n");
        let read = tools.call("read_file", &json!({"path":"src/a.txt","start_line":2,"end_line":2}), &mut |_| false);
        assert_eq!(read.text, "2: beta");
        let ambiguous = tools.call("edit_file", &json!({"path":"src/a.txt","old_string":"alpha","new_string":"x"}), &mut |_| false);
        assert!(ambiguous.error && ambiguous.text.contains("2 times"));
        let edit = tools.call("edit_file", &json!({"path":"src/a.txt","old_string":"beta","new_string":"replaced"}), &mut |_| false);
        assert!(!edit.error);
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "alpha\nreplaced\nalpha\n");
        let outside = tools.call("read_file", &json!({"path":"../outside.txt"}), &mut |_| false);
        assert!(outside.error && outside.text.contains("outside"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn search_finds_lines_without_leaving_the_worktree() {
        let (root, tools) = project("search");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "fn alpha() {}\nconst NEEDLE: i32 = 1;\n").unwrap();
        std::fs::write(root.join("other.txt"), "nothing here").unwrap();
        let found = tools.call("search_files", &json!({"pattern":"NEEDLE"}), &mut |_| false);
        assert!(!found.error, "{}", found.text);
        assert!(found.text.contains("a.rs") && found.text.contains(":2:") && found.text.contains("NEEDLE"), "{}", found.text);
        let none = tools.call("search_files", &json!({"pattern":"absent-token"}), &mut |_| false);
        assert!(!none.error && none.text == "no matches");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn commands_need_permission_and_output_is_bounded() {
        let (root, tools) = project("commands");
        let denied = tools.call("run_command", &json!({"command":"echo should-not-run"}), &mut |_| false);
        assert!(denied.error && denied.text == crate::motor::DICHO_QUE_NO);
        let allowed = tools.call("run_command", &json!({"command":"echo native-ok","timeout_seconds":10}), &mut |_| true);
        assert!(!allowed.error, "{}", allowed.text);
        assert!(allowed.text.contains("exit_code: 0") && allowed.text.contains("native-ok"), "{}", allowed.text);
        std::fs::remove_dir_all(root).ok();
    }
}
