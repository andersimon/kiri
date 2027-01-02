//! Five native tools scoped to one chat worktree. File access cannot escape it; commands require a
//! person-approved decision from the engine, and command/search output goes through kiri's trimmer.

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::motor::native::cancel::Cancel;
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

    pub fn call(
        &self,
        name: &str,
        arguments: &Value,
        permit: &mut dyn FnMut(&str) -> bool,
        cancel: &Cancel,
    ) -> ToolOutput {
        match name {
            "read_file" => read_file_result(self, arguments),
            "write_file" => write_file(self, arguments),
            "edit_file" => edit_file(self, arguments),
            "search_files" => search_files(self, arguments),
            "run_command" => run_command(self, arguments, permit, cancel),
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
    let total = lines.len();
    if total == 0 {
        return Ok(ToolOutput::okay("(empty file)"));
    }
    let start_arg = arguments["start_line"].as_u64();
    let end_arg = arguments["end_line"].as_u64();
    let start = start_arg.unwrap_or(1).max(1) as usize;
    let raw_end = match (start_arg, end_arg) {
        (None, None) => 250.min(total),
        (_, Some(end)) => end.min(total as u64) as usize,
        (Some(_), None) => total,
    };
    if start > raw_end {
        return Err("start_line is after end_line".into());
    }
    if start > total {
        return Ok(ToolOutput::okay("no lines in that range"));
    }
    let end = raw_end.min(total).min(start.saturating_add(399));
    let max_bytes = 24_000usize;
    let mut shown = Vec::with_capacity(end.saturating_sub(start) + 1);
    let mut used_bytes = 0usize;
    let mut actual_end = start;
    for (index, line) in lines[start - 1..end].iter().enumerate() {
        let formatted = format!("{}: {line}", start + index);
        let added = formatted.len() + usize::from(!shown.is_empty());
        if !shown.is_empty() && used_bytes + added > max_bytes {
            break;
        }
        used_bytes += added;
        actual_end = start + index;
        shown.push(formatted);
    }
    if start > 1 || actual_end < total {
        shown.push(format!("[showing lines {start}-{actual_end} of {total}]"));
    }
    Ok(ToolOutput { text: shown.join("\n"), error: false })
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
        if matches > 1 {
            let lines: Vec<String> = text
                .match_indices(old)
                .take(5)
                .map(|(byte_index, _)| (text[..byte_index].bytes().filter(|&b| b == b'\n').count() + 1).to_string())
                .collect();
            return ToolOutput::failed(format!(
                "old_string occurs {matches} times (lines {}); include more surrounding context",
                lines.join(", ")
            ));
        }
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

fn run_command(tools: &NativeTools, arguments: &Value, permit: &mut dyn FnMut(&str) -> bool, cancel: &Cancel) -> ToolOutput {
    let Some(command) = arguments["command"].as_str().map(str::trim).filter(|command| !command.is_empty()) else {
        return ToolOutput::failed("command must be a non-empty string");
    };
    if cancel.is_stopped() {
        return ToolOutput::failed(crate::motor::native::client::STOPPED);
    }
    if !permit(command) {
        return ToolOutput::failed(crate::motor::DICHO_QUE_NO);
    }
    let timeout = Duration::from_secs(arguments["timeout_seconds"].as_u64().unwrap_or(30).clamp(1, 300));
    match execute_project_command(tools, command, timeout, cancel) {
        Ok((code, output)) => {
            let status = format!("exit_code: {}\n", code.map_or("terminated".to_string(), |code| code.to_string()));
            let trimmed = trim::trim_output(&format!("{status}{output}"), trim::Budget::DEFAULT, "native-run-command");
            ToolOutput { text: trimmed.text, error: code != Some(0) }
        }
        Err(error) => ToolOutput::failed(error),
    }
}

pub(crate) fn split_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in command.chars() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => current.push(character),
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character.is_whitespace() => {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            }
            None => current.push(character),
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// PowerShell with an encoded UTF-16 command string: Windows quoting and shell metacharacters never touch `$`,
/// regex anchors or inner quotes.
#[cfg(windows)]
fn shell_invocation(command: &str) -> (PathBuf, Vec<String>) {
    use base64::Engine as _;
    let script = format!(
        "$ErrorActionPreference = 'Stop'\ntry {{\n{command}\n}} catch {{\n  Write-Error $_\n  exit 1\n}}\nif ($null -ne $LASTEXITCODE) {{ exit $LASTEXITCODE }}"
    );
    let mut utf16 = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let encoded = base64::prelude::BASE64_STANDARD.encode(utf16);
    (
        PathBuf::from("powershell.exe"),
        vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-EncodedCommand".into(), encoded],
    )
}

#[cfg(not(windows))]
fn shell_invocation(command: &str) -> (PathBuf, Vec<String>) {
    (PathBuf::from("sh"), vec!["-c".into(), command.to_string()])
}

fn execute_project_command(
    tools: &NativeTools,
    command: &str,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<(Option<i32>, String), String> {
    if cancel.is_stopped() {
        return Err(crate::motor::native::client::STOPPED.into());
    }
    let words = split_words(command);
    let first = words.first().map(String::as_str).unwrap_or_default();
    let direct = ["cargo", "git"].contains(&first) && !command.contains(['|', '&', '<', '>', ';', '\n', '\r']);
    let (program, args) = if direct {
        trim::maybe_through_rtk(first, &words[1..])
    } else {
        shell_invocation(command)
    };
    let mut command = orden_sin_ventana(&program);
    let mut child = command
        .current_dir(tools.root())
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start command: {error}"))?;
    let pid = child.id();
    let mut job = create_job();
    if job != 0 && !assign_job(job, &child) {
        close_job(job);
        job = 0;
    }
    let _process = match cancel.register_process(pid, job) {
        Ok(guard) => guard,
        Err(()) => {
            terminate_job(job);
            child.kill().ok();
            child.wait().ok();
            close_job(job);
            return Err(crate::motor::native::client::STOPPED.into());
        }
    };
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
    let mut stopped = false;
    let status = loop {
        if cancel.is_stopped() {
            stopped = true;
            terminate_job(job);
            child.kill().ok();
            child.wait().ok();
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                terminate_job(job);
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
    if stopped {
        return Err(crate::motor::native::client::STOPPED.into());
    }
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

#[cfg(windows)]
fn create_job() -> usize {
    use std::ffi::c_void;
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: null attributes/name request an anonymous job owned by this process.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return 0;
    }
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: info is a valid extended limit structure for the lifetime of the call.
    unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast::<c_void>(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
    }
    job as usize
}

#[cfg(not(windows))]
fn create_job() -> usize {
    0
}

#[cfg(windows)]
fn assign_job(job: usize, child: &std::process::Child) -> bool {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
    // SAFETY: both handles are open for the duration of the call.
    unsafe { AssignProcessToJobObject(job as *mut c_void, child.as_raw_handle() as *mut c_void) != 0 }
}

#[cfg(not(windows))]
fn assign_job(_job: usize, _child: &std::process::Child) -> bool {
    false
}

#[cfg(windows)]
fn terminate_job(job: usize) {
    use windows_sys::Win32::System::JobObjects::TerminateJobObject;
    if job != 0 {
        // SAFETY: the job handle belongs to this command while the process guard is alive.
        unsafe { TerminateJobObject(job as *mut std::ffi::c_void, 1) };
    }
}

#[cfg(not(windows))]
fn terminate_job(_job: usize) {}

#[cfg(windows)]
fn close_job(job: usize) {
    use windows_sys::Win32::Foundation::CloseHandle;
    if job != 0 {
        // SAFETY: closes this command's job handle exactly once.
        unsafe { CloseHandle(job as *mut std::ffi::c_void) };
    }
}

#[cfg(not(windows))]
fn close_job(_job: usize) {}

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
        let cancel = Cancel::new();
        let writes = tools.call("write_file", &json!({"path":"src/a.txt","content":"alpha\nbeta\nalpha\n"}), &mut |_| false, &cancel);
        assert!(!writes.error);
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "alpha\nbeta\nalpha\n");
        let read = tools.call("read_file", &json!({"path":"src/a.txt","start_line":2,"end_line":2}), &mut |_| false, &cancel);
        assert_eq!(read.text, "2: beta\n[showing lines 2-2 of 3]");
        let ambiguous = tools.call("edit_file", &json!({"path":"src/a.txt","old_string":"alpha","new_string":"x"}), &mut |_| false, &cancel);
        assert!(ambiguous.error && ambiguous.text.contains("2 times"));
        let edit = tools.call("edit_file", &json!({"path":"src/a.txt","old_string":"beta","new_string":"replaced"}), &mut |_| false, &cancel);
        assert!(!edit.error);
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "alpha\nreplaced\nalpha\n");
        let outside = tools.call("read_file", &json!({"path":"../outside.txt"}), &mut |_| false, &cancel);
        assert!(outside.error && outside.text.contains("outside"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn search_finds_lines_without_leaving_the_worktree() {
        let (root, tools) = project("search");
        let cancel = Cancel::new();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "fn alpha() {}\nconst NEEDLE: i32 = 1;\n").unwrap();
        std::fs::write(root.join("other.txt"), "nothing here").unwrap();
        let found = tools.call("search_files", &json!({"pattern":"NEEDLE"}), &mut |_| false, &cancel);
        assert!(!found.error, "{}", found.text);
        assert!(found.text.contains("a.rs") && found.text.contains(":2:") && found.text.contains("NEEDLE"), "{}", found.text);
        let none = tools.call("search_files", &json!({"pattern":"absent-token"}), &mut |_| false, &cancel);
        assert!(!none.error && none.text == "no matches");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn commands_need_permission_and_output_is_bounded() {
        let (root, tools) = project("commands");
        let cancel = Cancel::new();
        let denied = tools.call("run_command", &json!({"command":"echo should-not-run"}), &mut |_| false, &cancel);
        assert!(denied.error && denied.text == crate::motor::DICHO_QUE_NO);
        let allowed = tools.call("run_command", &json!({"command":"echo native-ok","timeout_seconds":10}), &mut |_| true, &cancel);
        assert!(!allowed.error, "{}", allowed.text);
        assert!(allowed.text.contains("exit_code: 0") && allowed.text.contains("native-ok"), "{}", allowed.text);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn powershell_dollar_variables_and_regex_anchors_are_preserved() {
        let (root, tools) = project("dollar");
        let cancel = Cancel::new();
        let script = "$value = 'dollar-kept'; if ('abc' -match '^abc$') { Write-Output $value }; Write-Output 'regex-kept$'";
        let output = tools.call("run_command", &json!({"command":script,"timeout_seconds":20}), &mut |_| true, &cancel);
        assert!(!output.error, "{}", output.text);
        assert!(output.text.contains("dollar-kept") && output.text.contains("regex-kept$"), "{}", output.text);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn stop_kills_a_running_command_tree() {
        let (root, tools) = project("cancel");
        let cancel = std::sync::Arc::new(Cancel::new());
        let started = Instant::now();
        let output = std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                tools.call("run_command", &json!({"command":"Start-Sleep -Seconds 30","timeout_seconds":60}), &mut |_| true, &cancel)
            });
            for _ in 0..150 {
                if cancel.has_active_process() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(cancel.has_active_process(), "command did not start");
            cancel.stop();
            handle.join().unwrap()
        });
        assert!(output.error && output.text == crate::motor::native::client::STOPPED, "{}", output.text);
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn edit_file_reports_line_numbers_for_ambiguous_matches() {
        let (root, tools) = project("ambiguous");
        let cancel = Cancel::new();
        std::fs::write(root.join("dup.txt"), "one\nrepeat\nthree\nrepeat\nfive\nrepeat\n").unwrap();
        let res = tools.call("edit_file", &json!({"path":"dup.txt","old_string":"repeat","new_string":"x"}), &mut |_| false, &cancel);
        assert!(res.error);
        assert!(res.text.contains("3 times") && res.text.contains("lines 2, 4, 6"), "{}", res.text);
        std::fs::remove_dir_all(root).ok();
    }
}
