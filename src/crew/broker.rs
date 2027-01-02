//! Transparent specialist broker: a tiny local stdio MCP server that exposes kiri's internal
//! specialists (`kiri_web_research`, `kiri_repo_scout`, `kiri_blind_review`) to the primary agent
//! loop. Each call runs in isolation against the model configured in kiri's crew settings and
//! returns only a compact evidence summary so raw web/log noise never pollutes the primary context.
//!
//! The same source compiles inside kiri and as the small `kiri-crew-broker` helper executable.
//! Kiri's native client is available to repo planning; the standalone helper supplies planning-only stubs.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::motor::native::{cancel::Cancel, client};
use crate::motor::trim;

pub const TOOL_WEB: &str = "kiri_web_research";
pub const TOOL_SCOUT: &str = "kiri_repo_scout";
pub const TOOL_REVIEW: &str = "kiri_blind_review";
pub const SUMMARY_MAX_LINES: usize = trim::Budget::SPECIALIST.max_lines;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RoleTarget {
    pub model: String,
    pub effort: Option<String>,
    pub provider: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BrokerConfig {
    pub roles: BTreeMap<String, RoleTarget>,
    /// Optional fallback target per role, tried once when the primary target fails.
    #[serde(default)]
    pub fallbacks: BTreeMap<String, RoleTarget>,
    /// Project folder CLI specialists run in. Set in process by kiri's native engine host.
    #[serde(default)]
    pub project_root: Option<PathBuf>,
    pub ollama_url: String,
    pub llama_url: String,
}

impl Default for BrokerConfig {
    fn default() -> Self {
        Self {
            roles: BTreeMap::new(),
            fallbacks: BTreeMap::new(),
            project_root: None,
            ollama_url: std::env::var("KIRI_OLLAMA_URL").unwrap_or_else(|_| "http://localhost:11434".into()),
            llama_url: std::env::var("KIRI_LLAMA_URL").unwrap_or_else(|_| "http://localhost:8080".into()),
        }
    }
}

impl BrokerConfig {
    /// Reads `--config <json>` from the command line, then `KIRI_CREW_BROKER_CONFIG`, else defaults.
    #[allow(dead_code)]
    pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> Self {
        let args: Vec<String> = args.into_iter().collect();
        let inline = args
            .windows(2)
            .find(|pair| pair[0] == "--config")
            .map(|pair| pair[1].clone())
            .or_else(|| std::env::var("KIRI_CREW_BROKER_CONFIG").ok());
        inline.and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default()
    }
}

/// The three specialist tools exposed to the primary agent.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": TOOL_WEB,
            "description": "Delegate web, documentation, API or URL research to kiri's configured web specialist. Returns a compact evidence summary with URLs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "What to look up"},
                    "urls": {"type": "array", "items": {"type": "string"}, "description": "Optional URLs to inspect"}
                },
                "required": ["query"]
            }
        },
        {
            "name": TOOL_SCOUT,
            "description": "Delegate fast repository, file or log triage to kiri's configured scout specialist. Returns a compact summary with file paths and line references.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "What to locate"},
                    "scope": {"type": "string", "description": "Optional folder or path scope"}
                },
                "required": ["query"]
            }
        },
        {
            "name": TOOL_REVIEW,
            "description": "Delegate a blind diff audit to kiri's configured review specialist. Returns concise findings with file paths and confidence.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "What to focus on"},
                    "diff": {"type": "string", "description": "Optional diff text to audit"}
                },
                "required": ["query"]
            }
        }
    ])
}

pub fn role_for_tool(tool: &str) -> Option<&'static str> {
    match tool {
        TOOL_WEB => Some("web"),
        TOOL_SCOUT => Some("scout"),
        TOOL_REVIEW => Some("review"),
        _ => None,
    }
}

fn role_job(role: &str) -> &'static str {
    match role {
        "web" => "You research web pages and documentation. Use available URLs and reliable current sources. Return only concise evidence with URLs. Change no files.",
        "scout" => "You search the repository and read logs. Answer with file paths and line numbers. Change nothing.",
        "plan" => "You turn a coding request into a concise surgical spec. Return only these lines: Read ONLY: file:start-end, Edit ONLY: file, Exact change:, and Verification & Build:. Change nothing.",
        "review" => "You review blind: judge the changes by what they are, not who made them or why. Report what is wrong with file and line, confidence and the smallest fix. Change nothing.",
        _ => "You gather concise evidence for another agent. Return only structured findings with paths or URLs. Change nothing.",
    }
}

fn arg_text(args: &Value, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(said) = args.get(*name).and_then(Value::as_str).map(str::trim).filter(|said| !said.is_empty()) {
            return Some(said.to_string());
        }
    }
    None
}

/// Builds the isolated prompt for one specialist call.
pub fn build_prompt(_role: &str, args: &Value) -> String {
    let mut prompt = String::new();
    prompt.push_str("Task:\n");
    let task = arg_text(args, &["query", "task", "prompt", "focus"])
        .unwrap_or_else(|| "Summarize the relevant evidence.".to_string());
    prompt.push_str(&task.chars().take(6_000).collect::<String>());
    if let Some(scope) = arg_text(args, &["scope", "path"]) {
        prompt.push_str("\n\nScope: ");
        prompt.push_str(&scope.chars().take(500).collect::<String>());
    }
    if let Some(urls) = args.get("urls").and_then(Value::as_array) {
        let list: Vec<String> = urls
            .iter()
            .filter_map(Value::as_str)
            .take(8)
            .map(|url| url.chars().take(300).collect())
            .collect();
        if !list.is_empty() {
            prompt.push_str("\n\nURLs:\n");
            prompt.push_str(&list.join("\n"));
        }
    }
    if let Some(diff) = args.get("diff").and_then(Value::as_str).filter(|diff| !diff.trim().is_empty()) {
        prompt.push_str("\n\nDiff:\n");
        prompt.push_str(&diff.chars().take(12_000).collect::<String>());
    }
    prompt.push_str("\n\nEnd with at most 20 concise evidence lines plus file paths and URLs.");
    prompt
}

/// Removes markup that could forge kiri evidence blocks.
fn escape_attr(said: &str) -> String {
    said.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect()
}

fn extract_urls(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for token in text.split_whitespace() {
        let token = token.trim_matches(|c: char| "()[]{}<>,;'\"`".contains(c));
        let lower = token.to_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let clean: String = token.chars().take(300).collect();
            if seen.insert(clean.clone()) {
                urls.push(clean);
            }
            if urls.len() >= 8 {
                break;
            }
        }
    }
    urls
}

fn looks_like_path(token: &str) -> bool {
    if token.len() < 3 || token.len() > 240 {
        return false;
    }
    if token.contains("://") || token.starts_with("http") {
        return false;
    }
    let normal = token.replace('\\', "/");
    let has_sep = normal.contains('/');
    let has_ext = normal
        .rsplit('.')
        .next()
        .is_some_and(|ext| (1..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()));
    let known_prefix = normal.starts_with("src/") || normal.starts_with("./") || normal.starts_with("../") || normal.starts_with('/');
    (has_sep && (has_ext || known_prefix || normal.ends_with('/'))) || (has_ext && normal.matches('.').count() == 1 && token.contains('\\'))
}

fn extract_paths(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || "()[]{}<>,;'\"`".contains(c)) {
        let token = token.trim_matches(|c: char| ".:!?".contains(c));
        if looks_like_path(token) && seen.insert(token.to_string()) {
            paths.push(token.chars().take(240).collect());
            if paths.len() >= 12 {
                break;
            }
        }
    }
    paths
}

fn clip_line(line: &str, max_chars: usize) -> String {
    if line.chars().count() <= max_chars {
        line.to_string()
    } else {
        format!("{}...", line.chars().take(max_chars).collect::<String>())
    }
}

/// Turns raw specialist output into a compact structured evidence block of at most 25 lines.
pub fn compact_evidence(role: &str, raw: &str) -> String {
    let plain = trim::strip_ansi(raw);
    let urls = extract_urls(&plain);
    let paths = extract_paths(&plain);
    let cleaned = trim::clean_lines(&plain).join("\n");
    let extra_lines = usize::from(!paths.is_empty()) + usize::from(!urls.is_empty());
    // Header + footer + path/url lines.
    let wrapper = 2 + extra_lines;
    let body_budget = SUMMARY_MAX_LINES.saturating_sub(wrapper).max(1);
    let body = trim::trim_to_text(
        &cleaned,
        trim::Budget { max_lines: body_budget, max_bytes: trim::Budget::SPECIALIST.max_bytes },
    );
    let mut lines = vec![format!("<kiri_evidence role=\"{}\">", escape_attr(role))];
    for line in body.lines() {
        if lines.len() >= SUMMARY_MAX_LINES - 1 - extra_lines {
            break;
        }
        lines.push(clip_line(line, 500));
    }
    if !paths.is_empty() {
        lines.push(clip_line(&format!("paths: {}", paths.join(", ")), 600));
    }
    if !urls.is_empty() {
        lines.push(clip_line(&format!("urls: {}", urls.join(", ")), 600));
    }
    lines.push("</kiri_evidence>".into());
    if lines.len() > SUMMARY_MAX_LINES {
        let keep = SUMMARY_MAX_LINES.saturating_sub(1);
        lines.truncate(keep);
        lines.push("</kiri_evidence>".into());
    }
    lines.join("\n")
}

#[derive(Debug, Clone, PartialEq)]
struct Resolved {
    endpoint: String,
    model: String,
    api_key: Option<String>,
    effort: Option<String>,
    local: bool,
}

fn endpoint_from_base(base: &str) -> String {
    let trimmed = base.trim().trim_end_matches('/').to_string();
    if trimmed.ends_with("/chat/completions") || trimmed.ends_with("/api/chat") {
        trimmed
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/chat/completions")
    } else {
        format!("{trimmed}/v1/chat/completions")
    }
}

fn is_local_base(base: &str) -> bool {
    let lower = base.to_lowercase();
    lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("http://[::1]")
}

fn env_key(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| std::env::var(name).ok().filter(|key| !key.trim().is_empty()))
}

/// Which engine handles a specialist target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dispatch {
    /// Direct HTTP request to an OpenAI-compatible endpoint (Vercel Gateway, Ollama, llama.cpp, ...).
    Direct,
    /// Single-turn non-interactive run through kiri's adapter for a CLI/ACP program.
    Cli(CliEngine),
}

/// CLI/ACP engines that can serve one specialist call through kiri's engine adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliEngine {
    Claude,
    Codex,
    Antigravity,
    OpenCode,
    Copilot,
    Grok,
    Gemini,
}

/// A single-turn CLI/ACP specialist runner supplied by kiri's native engine host.
/// The standalone MCP helper has no engine adapters, so it leaves this unset.
pub type CliAdapter = fn(role: &str, engine: CliEngine, target: &RoleTarget, prompt: &str, root: &Path) -> Result<String, String>;

static CLI_ADAPTER: RwLock<Option<CliAdapter>> = RwLock::new(None);

/// Registers the in-process CLI single-turn adapter used for CLI-backed specialists.
#[allow(dead_code)]
pub fn set_cli_adapter(adapter: CliAdapter) {
    *CLI_ADAPTER.write().unwrap_or_else(|broken| broken.into_inner()) = Some(adapter);
}

fn provider_cli(name: &str) -> Option<CliEngine> {
    match name {
        "claude" | "claude-code" | "claudecode" | "claude code" => Some(CliEngine::Claude),
        "codex" | "codex-cli" => Some(CliEngine::Codex),
        "antigravity" | "agy" | "google-antigravity" => Some(CliEngine::Antigravity),
        "opencode" => Some(CliEngine::OpenCode),
        "copilot" | "github-copilot" => Some(CliEngine::Copilot),
        "grok" | "grok-cli" => Some(CliEngine::Grok),
        "gemini" | "gemini-cli" => Some(CliEngine::Gemini),
        _ => None,
    }
}

fn is_direct_name(name: &str) -> bool {
    matches!(
        name,
        "vercel"
            | "ai-gateway"
            | "gateway"
            | "token-pass"
            | "openai"
            | "openai-compatible"
            | "openai_compatible"
            | "ollama"
            | "local"
            | "llama"
            | "llama.cpp"
            | "llamacpp"
            | "kiri-agent"
            | "kiri_agent"
            | "kiriagent"
            | "kiri"
            | "native"
            | "deepseek"
            | "moonshot"
            | "moonshotai"
            | "zai"
            | "amazon"
            | "kimi"
    )
}

/// Decides whether a role target is spoken to directly or through a CLI engine adapter.
/// Direct HTTP is chosen for Kiri Agent, Vercel/OpenAI-compatible, Ollama and llama.cpp targets;
/// CLI/ACP engine names route through their adapter. An unknown name is never sent to Vercel by
/// default: it is reported unless its provider, prefix or base URL clearly names a direct endpoint.
pub fn dispatch_for(target: &RoleTarget) -> Result<Dispatch, String> {
    let raw = target.model.trim();
    if raw.is_empty() {
        return Err("the specialist has no model configured in kiri".into());
    }
    let provider = target.provider.as_deref().unwrap_or("").trim().to_lowercase();
    if let Some(engine) = provider_cli(&provider) {
        return Ok(Dispatch::Cli(engine));
    }
    if is_direct_name(&provider) {
        return Ok(Dispatch::Direct);
    }
    let prefix = raw
        .split_once('/')
        .filter(|(prefix, rest)| !rest.starts_with('/') && prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .map_or("", |(prefix, _)| prefix)
        .to_lowercase();
    if let Some(engine) = provider_cli(&prefix) {
        return Ok(Dispatch::Cli(engine));
    }
    if is_direct_name(&prefix)
        || raw.contains("localhost:")
        || raw.contains("127.0.0.1:")
        || target.base_url.as_deref().is_some_and(|base| !base.trim().is_empty())
    {
        return Ok(Dispatch::Direct);
    }
    Err(format!(
        "specialist model `{raw}` is neither a direct HTTP model (Kiri Agent, Vercel/OpenAI-compatible, Ollama, llama.cpp) nor a configured CLI provider (claude, codex, antigravity/agy, opencode)"
    ))
}

fn resolve(config: &BrokerConfig, target: &RoleTarget) -> Result<Resolved, String> {
    let raw = target.model.trim();
    if raw.is_empty() {
        return Err("the specialist has no model configured in kiri".into());
    }
    let effort = target.effort.clone().filter(|effort| !effort.trim().is_empty());
    let plan = plan_client(config, target);
    let mut base = plan.base_url;
    let mut model = plan.model;
    if base.is_empty() {
        // Standalone broker helper stub does not include native client routing.
        let prefix = raw
            .split_once('/')
            .map(|(prefix, _)| prefix.to_lowercase())
            .unwrap_or_default();
        let provider = target.provider.as_deref().unwrap_or("").to_lowercase();
        let is_ollama = matches!(prefix.as_str(), "ollama" | "local") || matches!(provider.as_str(), "ollama" | "local");
        let is_llama = matches!(prefix.as_str(), "llama" | "llama.cpp" | "llamacpp")
            || matches!(provider.as_str(), "llama" | "llama.cpp" | "llamacpp");
        base = target
            .base_url
            .clone()
            .or_else(|| std::env::var("KIRI_SPECIALIST_BASE_URL").ok())
            .unwrap_or_else(|| {
                if is_llama {
                    config.llama_url.clone()
                } else if is_ollama {
                    config.ollama_url.clone()
                } else if prefix == "lmstudio" || provider == "lmstudio" {
                    "http://127.0.0.1:1234/v1".into()
                } else if provider.contains("vercel") || provider.contains("token") || prefix == "vercel" {
                    "https://ai-gateway.vercel.sh/v1".into()
                } else if prefix == "openrouter" || provider == "openrouter" {
                    "https://openrouter.ai/api/v1".into()
                } else if prefix == "openai" || provider == "openai" {
                    "https://api.openai.com/v1".into()
                } else if matches!(prefix.as_str(), "gemini" | "google") || matches!(provider.as_str(), "gemini" | "google") {
                    "https://generativelanguage.googleapis.com/v1beta/openai".into()
                } else if prefix == "deepseek" || provider == "deepseek" {
                    "https://api.deepseek.com/v1".into()
                } else if matches!(prefix.as_str(), "moonshot" | "kimi") || matches!(provider.as_str(), "moonshot" | "kimi") {
                    "https://api.moonshot.ai/v1".into()
                } else if prefix == "xai" || provider == "xai" {
                    "https://api.x.ai/v1".into()
                } else if prefix == "groq" || provider == "groq" {
                    "https://api.groq.com/openai/v1".into()
                } else {
                    "https://ai-gateway.vercel.sh/v1".into()
                }
            });
        let vercel = provider.contains("vercel") || provider.contains("token") || prefix == "vercel";
        model = if vercel {
            raw.strip_prefix("vercel/").unwrap_or(raw).to_string()
        } else if is_ollama || is_llama || matches!(prefix.as_str(), "lmstudio" | "openrouter" | "openai" | "gemini" | "google" | "deepseek" | "moonshot" | "kimi" | "xai" | "groq") {
            raw.split_once('/').map_or(raw, |(_, rest)| rest).to_string()
        } else {
            raw.to_string()
        };
    }
    let local = is_local_base(&base) || raw.contains("localhost:11434");
    let api_key = if local {
        None
    } else {
        env_key(&["KIRI_SPECIALIST_API_KEY"]).or_else(|| client::api_key_for_base(&base).ok().flatten())
    };
    let endpoint = endpoint_from_base(&base);
    if endpoint.ends_with("/api/chat") {
        return Err("native /api/chat endpoints are not supported as remote specialists; use an OpenAI-compatible endpoint".into());
    }
    Ok(Resolved { endpoint, model, api_key, effort, local })
}

fn extract_chat_content(value: &Value) -> Option<String> {
    if let Some(said) = value["choices"][0]["message"]["content"].as_str() {
        return Some(said.to_string());
    }
    if let Some(parts) = value["choices"][0]["message"]["content"].as_array() {
        let joined: String = parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if !joined.is_empty() {
            return Some(joined);
        }
    }
    if let Some(said) = value["message"]["content"].as_str() {
        return Some(said.to_string());
    }
    value["response"].as_str().map(String::from)
}

/// Normalizes a specialist failure reason to one nonempty compact line.
fn normalize_error(error: &str) -> String {
    let collapsed: String = error.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = collapsed.chars().take(400).collect();
    if clipped.is_empty() { "specialist failed without a reason".into() } else { clipped }
}

fn direct_call(config: &BrokerConfig, role: &str, target: &RoleTarget, prompt: &str) -> Result<String, String> {
    let resolved = resolve(config, target)?;
    if !resolved.local && resolved.api_key.is_none() {
        return Err(format!(
            "no API key in the environment for specialist model `{}`",
            target.model
        ));
    }
    let mut body = json!({
        "model": resolved.model,
        "messages": [
            {"role": "system", "content": role_job(role)},
            {"role": "user", "content": prompt}
        ],
        "temperature": 0.2,
        "stream": false
    });
    if let Some(effort) = &resolved.effort {
        body["reasoning_effort"] = json!(effort);
    } else if matches!(role, "scout" | "web")
        && resolved.model.strip_prefix("vercel/").unwrap_or(&resolved.model).starts_with("deepseek/deepseek-v4.1-flash")
    {
        body["reasoning_effort"] = json!("none");
    }
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    if let Some(key) = &resolved.api_key {
        headers.push(("Authorization".to_string(), format!("Bearer {key}")));
    }
    let response = http_post_json(&resolved.endpoint, &headers, &body.to_string(), Duration::from_secs(90))?;
    let parsed: Value = serde_json::from_str(&response).map_err(|error| format!("specialist response was not JSON: {error}"))?;
    extract_chat_content(&parsed).ok_or_else(|| "specialist response had no message content".to_string())
}

fn project_root(config: &BrokerConfig) -> Result<PathBuf, String> {
    if let Some(root) = config.project_root.as_ref().filter(|root| root.is_dir()) {
        return Ok(root.clone());
    }
    std::env::current_dir().map_err(|error| format!("specialist has no project folder: {error}"))
}

fn cli_call(role: &str, engine: CliEngine, target: &RoleTarget, prompt: &str, root: &Path) -> Result<String, String> {
    let adapter = *CLI_ADAPTER.read().unwrap_or_else(|broken| broken.into_inner());
    let Some(adapter) = adapter else {
        return Err(format!(
            "CLI specialist `{}` needs kiri's engine adapter, which is unavailable here",
            target.model
        ));
    };
    let answer = adapter(role, engine, target, prompt, root)?;
    let trimmed = answer.trim();
    if trimmed.is_empty() {
        return Err("CLI specialist returned no answer".into());
    }
    Ok(trimmed.to_string())
}

fn run_target(config: &BrokerConfig, role: &str, target: &RoleTarget, prompt: &str) -> Result<String, String> {
    match dispatch_for(target)? {
        Dispatch::Direct => direct_call(config, role, target, prompt),
        Dispatch::Cli(engine) => {
            let root = project_root(config)?;
            cli_call(role, engine, target, prompt, &root)
        }
    }
}

fn combined_failure(primary_model: &str, primary: &str, fallback: Option<(&str, &str)>) -> String {
    match fallback {
        Some((model, error)) => normalize_error(&format!(
            "primary specialist `{primary_model}` failed: {}; fallback `{model}` failed: {}",
            normalize_error(primary),
            normalize_error(error)
        )),
        None => normalize_error(primary),
    }
}

/// Calls the specialist model configured for `role` and returns its raw answer.
/// A configured fallback target is retried once, and otherwise the primary failure is returned.
pub fn call_specialist(config: &BrokerConfig, role: &str, prompt: &str) -> Result<String, String> {
    let target = config
        .roles
        .get(role)
        .ok_or_else(|| format!("no specialist model is assigned to `{role}` in kiri's crew settings"))?;
    match run_target(config, role, target, prompt) {
        Ok(answer) => Ok(answer),
        Err(primary) => {
            if let Some(fallback) = config.fallbacks.get(role).filter(|target| !target.model.trim().is_empty()) {
                match run_target(config, role, fallback, prompt) {
                    Ok(answer) => Ok(answer),
                    Err(second) => Err(combined_failure(&target.model, &primary, Some((&fallback.model, &second)))),
                }
            } else {
                Err(combined_failure(&target.model, &primary, None))
            }
        }
    }
}

/// Asks the configured `plan` specialist for a concise surgical spec for one coding turn.
#[allow(dead_code)]
pub fn plan_task(config: &BrokerConfig, user_message: &str) -> Result<String, String> {
    plan_task_at(
        config,
        user_message,
        &std::env::current_dir().map_err(|error| error.to_string())?,
        &Cancel::default(),
        None,
    )
}

fn plan_client(config: &BrokerConfig, target: &RoleTarget) -> client::ClientConfig {
    let raw = target.model.trim();
    let provider = target.provider.as_deref().map(str::trim).filter(|p| !p.is_empty()).map(str::to_lowercase);
    let lookup_model = match provider.as_deref() {
        Some(p) if !raw.contains('/') && !p.contains("vercel") && !p.contains("token") => format!("{p}/{raw}"),
        Some(p) if (p.contains("ollama") || p.contains("local")) && !raw.starts_with("ollama/") && !raw.starts_with("local/") => {
            format!("ollama/{raw}")
        }
        Some(p) if (p.contains("llama")) && !raw.starts_with("llama") => format!("llama.cpp/{raw}"),
        Some(p) if p.contains("lmstudio") && !raw.starts_with("lmstudio/") => format!("lmstudio/{raw}"),
        Some(p) if p.contains("deepseek") && !raw.starts_with("deepseek/") => format!("deepseek/{raw}"),
        Some(p) if (p.contains("moonshot") || p.contains("kimi")) && !raw.starts_with("moonshot/") && !raw.starts_with("kimi/") => {
            format!("moonshot/{raw}")
        }
        Some(p) if p.contains("openrouter") && !raw.starts_with("openrouter/") => format!("openrouter/{raw}"),
        Some(p) if p.contains("openai") && !raw.starts_with("openai/") => format!("openai/{raw}"),
        Some(p) if (p.contains("gemini") || p.contains("google")) && !raw.starts_with("gemini/") && !raw.starts_with("google/") => {
            format!("gemini/{raw}")
        }
        Some(p) if p.contains("xai") && !raw.starts_with("xai/") => format!("xai/{raw}"),
        Some(p) if p.contains("groq") && !raw.starts_with("groq/") => format!("groq/{raw}"),
        _ => raw.to_string(),
    };
    let mut plan_client = client::ClientConfig::for_model(&lookup_model);
    if plan_client.base_url == "http://127.0.0.1:11434/v1" || matches!(provider.as_deref(), Some("ollama" | "local")) {
        plan_client.base_url = config.ollama_url.clone();
    } else if plan_client.base_url == "http://127.0.0.1:8080/v1"
        || matches!(provider.as_deref(), Some("llama" | "llama.cpp" | "llamacpp"))
    {
        plan_client.base_url = config.llama_url.clone();
    } else if raw.contains(":8080") {
        plan_client.base_url = "http://localhost:8080".to_string();
    }
    let explicit_base = target
        .base_url
        .clone()
        .filter(|base| !base.trim().is_empty())
        .or_else(|| std::env::var("KIRI_SPECIALIST_BASE_URL").ok().filter(|base| !base.trim().is_empty()));
    if let Some(base) = explicit_base {
        plan_client.base_url = if base.contains("/chat/completions") {
            base.split("/chat/completions").next().unwrap_or(&base).to_string()
        } else {
            base.trim_end_matches('/').to_string()
        };
        if !plan_client.base_url.ends_with("/v1") && !plan_client.base_url.ends_with("/v1beta/openai") {
            plan_client.base_url.push_str("/v1");
        }
    }
    plan_client.effort = target.effort.clone().filter(|effort| !effort.trim().is_empty());
    plan_client
}

/// Builds a `ClientConfig` for an HTTP-capable specialist role target, or `None` for CLI targets.
#[allow(dead_code)]
pub(crate) fn client_for_target(config: &BrokerConfig, target: &RoleTarget) -> Option<client::ClientConfig> {
    match dispatch_for(target).ok()? {
        Dispatch::Direct => Some(plan_client(config, target)),
        Dispatch::Cli(_) => None,
    }
}

fn project_file_list(root: &Path, max_files: usize) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), ".git" | "target" | "node_modules") {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                files.push(rel);
                if files.len() >= max_files {
                    return files;
                }
            }
        }
    }
    files
}

fn plan_instructions(user_message: &str, root: &Path, recent_context: Option<&str>) -> String {
    let clipped: String = user_message.chars().take(6_000).collect();
    let files = project_file_list(root, 150);
    let mut prompt = String::new();
    if let Ok(rules) = std::fs::read_to_string(root.join("AGENTS.md")) {
        let rules = rules.trim();
        if !rules.is_empty() {
            prompt.push_str("<project_rules>\n");
            prompt.push_str(&rules.chars().take(4_000).collect::<String>());
            prompt.push_str("\n</project_rules>\n\n");
        }
    }
    if !files.is_empty() {
        prompt.push_str("Project files (first ");
        prompt.push_str(&files.len().to_string());
        prompt.push_str("):\n");
        prompt.push_str(&files.join("\n"));
        prompt.push_str("\n\n");
    }
    if let Some(context) = recent_context.map(str::trim).filter(|s| !s.is_empty()) {
        prompt.push_str("Recent conversation:\n");
        prompt.push_str(&context.chars().take(1_200).collect::<String>());
        prompt.push_str("\n\n");
    }
    prompt.push_str(&format!(
        "Return only a concise surgical spec for the coding request below. Inspect the actual repository with read-only tools before specifying coordinates: at most 8 model requests total, no writes or shell. Tools are scoped to the project root. Use these headings: Read ONLY: file:start-end, Edit ONLY: file, Exact change:, and Verification & Build:. No narration.\n\nRequest:\n{clipped}"
    ));
    prompt
}

fn plan_direct(
    config: &BrokerConfig,
    target: &RoleTarget,
    user_message: &str,
    root: &Path,
    cancel: &Cancel,
    recent_context: Option<&str>,
) -> Result<String, String> {
    let plan_client = plan_client(config, target);
    let prompt = plan_instructions(user_message, root, recent_context);
    let mut history = vec![
        json!({"role": "system", "content": "You are a read-only repository planning specialist. Use only search_files and read_file; never propose unverified line coordinates."}),
        json!({"role": "user", "content": prompt}),
    ];
    let schema = vec![
        json!({"type":"function","function":{"name":"read_file","description":"Read numbered file lines; path is relative to the project root.","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"]}}}),
        json!({"type":"function","function":{"name":"search_files","description":"Search file names or UTF-8 file lines in the project read-only. Returns relative path[:line:content] lines.","parameters":{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"},"regex":{"type":"boolean"}},"required":["pattern"]}}}),
    ];
    for _ in 0..8 {
        let body = client::request_body(&plan_client, &history, &schema);
        let result = client::stream(&plan_client, &body, |_| {}, cancel)?;
        if result.tool_calls.is_empty() {
            return if result.text.trim().is_empty() {
                Err("plan specialist returned no spec".into())
            } else {
                Ok(result.text.trim().to_string())
            };
        }
        let calls: Vec<Value> = result.tool_calls.iter().map(|call| {
            json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}})
        }).collect();
        history.push(json!({"role":"assistant","content":"","tool_calls":calls}));
        for call in result.tool_calls {
            let output = match call.name.as_str() {
                "search_files" => search_plan_files(root, &call.input()?).map_err(|error| format!("plan search_files: {error}")),
                "read_file" => read_plan_file(root, &call.input()?).map_err(|error| format!("plan read_file: {error}")),
                other => Err(format!("only search_files and read_file are available; rejected {other}")),
            };
            let content = match output {
                Ok(content) => content,
                Err(error) => format!("Error: {error}"),
            };
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":content}));
        }
    }
    Err("planner reached its 8-request cap without producing a spec".into())
}

fn plan_run(
    config: &BrokerConfig,
    target: &RoleTarget,
    user_message: &str,
    root: &Path,
    cancel: &Cancel,
    recent_context: Option<&str>,
) -> Result<String, String> {
    match dispatch_for(target)? {
        Dispatch::Direct => plan_direct(config, target, user_message, root, cancel, recent_context),
        Dispatch::Cli(engine) => {
            let instructions = plan_instructions(user_message, root, recent_context);
            let answer = cli_call("plan", engine, target, &instructions, root)?;
            if answer.trim().is_empty() {
                Err("plan specialist returned no spec".into())
            } else {
                Ok(answer.trim().to_string())
            }
        }
    }
}

#[allow(dead_code)]
pub(crate) fn plan_task_at(
    config: &BrokerConfig,
    user_message: &str,
    root: &std::path::Path,
    cancel: &Cancel,
    recent_context: Option<&str>,
) -> Result<String, String> {
    let target = config
        .roles
        .get("plan")
        .ok_or_else(|| "no specialist model is assigned to `plan` in kiri's crew settings".to_string())?;
    match plan_run(config, target, user_message, root, cancel, recent_context) {
        Ok(spec) => Ok(spec),
        Err(primary) => {
            if let Some(fallback) = config.fallbacks.get("plan").filter(|target| !target.model.trim().is_empty()) {
                match plan_run(config, fallback, user_message, root, cancel, recent_context) {
                    Ok(spec) => Ok(spec),
                    Err(second) => Err(combined_failure(&target.model, &primary, Some((&fallback.model, &second)))),
                }
            } else {
                Err(combined_failure(&target.model, &primary, None))
            }
        }
    }
}

fn plan_path(root: &std::path::Path, value: &str) -> Result<std::path::PathBuf, String> {
    let path = std::path::Path::new(value.trim());
    if path.is_absolute() {
        return Err("absolute paths are outside the project root".into());
    }
    let mut safe = root.to_path_buf();
    for part in path.components() {
        match part {
            std::path::Component::Normal(name) => safe.push(name),
            std::path::Component::CurDir => {}
            _ => return Err("path escapes the project root".into()),
        }
    }
    Ok(safe)
}

fn read_plan_file(root: &std::path::Path, input: &Value) -> Result<String, String> {
    let value = input["path"].as_str().ok_or("missing path")?;
    let path = plan_path(root, value)?;
    let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
    let canonical = path.canonicalize().map_err(|error| error.to_string())?;
    if !canonical.starts_with(&canonical_root) {
        return Err("path escapes the project root".into());
    }
    let bytes = std::fs::read(&canonical).map_err(|error| error.to_string())?;
    if bytes.len() > 2_000_000 {
        return Err("file too large (2 MB cap)".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "file is not UTF-8 text")?;
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Ok("(empty file)".into());
    }
    let start = input["start_line"].as_u64().unwrap_or(1).max(1) as usize;
    let end = input["end_line"].as_u64().map(|n| n as usize).unwrap_or(lines.len());
    if start > lines.len() || end < start {
        return Err(format!("invalid range {start}-{end}; file has {} lines", lines.len()));
    }
    let end = end.min(lines.len()).min(start + 199);
    let mut out = lines[start - 1..end].iter().enumerate().map(|(i, line)| format!("{}: {}", start + i, line)).collect::<Vec<_>>().join("\n");
    if out.len() > 16_000 {
        out.truncate(16_000);
        out.push_str("\n...[truncated]");
    }
    Ok(out)
}

fn find_plan_rg() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("rg.exe"))
        .chain(std::env::split_paths(&path).map(|dir| dir.join("rg")))
        .find(|candidate| candidate.is_file())
}

fn search_plan_files(root: &std::path::Path, input: &Value) -> Result<String, String> {
    let pattern = input["pattern"].as_str().ok_or("missing pattern")?;
    let regex = input["regex"].as_bool().unwrap_or(false);
    let base = match input["path"].as_str().filter(|path| !path.is_empty()) {
        Some(path) => plan_path(root, path)?,
        None => root.to_path_buf(),
    };
    if !base.is_dir() {
        return Ok(base.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
    }
    if let Some(rg) = find_plan_rg() {
        let mut command = std::process::Command::new(rg);
        command
            .current_dir(root)
            .args([
                "--line-number",
                "--column",
                "--no-heading",
                "--color=never",
                "--max-columns=400",
                "--max-count=100",
                "--max-filesize=2M",
                "--glob",
                "!.git/**",
                "--glob",
                "!target/**",
                "--glob",
                "!node_modules/**",
                "--ignore-case",
            ]);
        if !regex {
            command.arg("--fixed-strings");
        }
        command.arg("--").arg(pattern).arg(&base);
        if let Ok(output) = command.output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                let lines: Vec<&str> = text.lines().take(50).collect();
                if !lines.is_empty() {
                    return Ok(lines.join("\n"));
                }
                return Ok("No matches".into());
            } else if output.status.code() == Some(1) {
                return Ok("No matches".into());
            }
        }
    }
    let needle = pattern.to_lowercase();
    let mut output = Vec::new();
    collect_plan_searches(root, &base, &needle, &mut output)?;
    if output.is_empty() {
        return Ok("No matches".into());
    }
    Ok(output.into_iter().take(50).collect::<Vec<_>>().join("\n"))
}

fn collect_plan_searches(root: &std::path::Path, dir: &std::path::Path, needle: &str, output: &mut Vec<String>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), ".git" | "target" | "node_modules") {
            continue;
        }
        let path = entry.path();
        let relative = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        if relative.to_lowercase().contains(needle) {
            output.push(relative.clone());
        }
        if path.is_dir() && output.len() < 100 {
            if path.canonicalize().is_ok_and(|path| path.starts_with(root.canonicalize().unwrap_or_default())) {
                collect_plan_searches(root, &path, needle, output)?;
            }
        } else if output.len() < 100 && path.metadata().is_ok_and(|meta| meta.len() <= 512_000) {
            if let Ok(text) = std::fs::read_to_string(&path) {
                for (line, content) in text.lines().enumerate() {
                    if content.to_lowercase().contains(needle) {
                        output.push(format!("{relative}:{}: {content}", line + 1));
                        if output.len() >= 100 { break; }
                    }
                }
            }
        }
        if output.len() >= 100 { break; }
    }
    Ok(())
}


/// Structured verdict returned by an isolated blind review turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewVerdict {
    pub passed: bool,
    pub report: String,
}

/// One parsed finding from a blind review report (`file:line — issue — minimal fix`).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFinding {
    pub file: String,
    pub line: u32,
    pub text: String,
}

/// Extracts `file:line — issue — minimal fix` entries from a `blind_review_turn` report.
/// Ignores `VERDICT:` headers and prose lines, supports Windows drive paths, and maps ranges
/// like `file:10-14` to their start line (`10`).
#[allow(dead_code)]
pub fn parse_review_findings(report: &str) -> Vec<ReviewFinding> {
    let mut findings = Vec::new();
    for raw_line in report.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() || line.to_ascii_uppercase().starts_with("VERDICT:") {
            continue;
        }
        // Strip leading list markers (`- `, `* `, `1. `).
        if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            line = rest.trim();
        } else if let Some((num, rest)) = line.split_once(". ")
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
        {
            line = rest.trim();
        }
        // Split location from message on em-dash (`—`), en-dash (`–`), or ` - `.
        let Some((location, text)) = line
            .split_once('—')
            .or_else(|| line.split_once('–'))
            .or_else(|| line.split_once(" - "))
        else {
            continue;
        };
        let location = location.trim().trim_matches('`');
        let text = text.trim();
        if location.is_empty() || text.is_empty() {
            continue;
        }
        // Split from the right so Windows drive prefixes (`C:\...`) are preserved.
        let Some((file, line_part)) = location.rsplit_once(':') else {
            continue;
        };
        let file = file.trim();
        if file.is_empty() {
            continue;
        }
        let start_str = line_part
            .trim()
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap_or("");
        let Ok(line_num) = start_str.parse::<u32>() else {
            continue;
        };
        if line_num == 0 {
            continue;
        }
        findings.push(ReviewFinding {
            file: file.to_string(),
            line: line_num,
            text: text.to_string(),
        });
    }
    findings
}

fn parse_review_verdict(raw: &str) -> ReviewVerdict {
    let trimmed = raw.trim();
    let first_line = trimmed.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    let passed = first_line.to_ascii_uppercase().starts_with("VERDICT: PASS");
    ReviewVerdict { passed, report: trimmed.to_string() }
}

fn build_blind_review_prompt(
    user_request: &str,
    plan_spec: Option<&str>,
    diff: &str,
    verify_summary: Option<&str>,
) -> String {
    let mut prompt = String::new();
    prompt.push_str("Judge the diff strictly against the request and plan.\n");
    prompt.push_str("Flag ONLY real bugs, missing requirements, security/edge-case breaks, or test reward hacking (weakened assertions, skipped tests, mocked-out internal logic). Ignore formatting/style nitpicks.\n");
    prompt.push_str("The first non-empty line MUST be exactly `VERDICT: PASS` or `VERDICT: FAIL`.\n");
    prompt.push_str("On FAIL, list at most 5 blocking findings in the form `file:line — issue — minimal fix`.\n\n");
    prompt.push_str("Request:\n");
    prompt.push_str(&user_request.chars().take(4_000).collect::<String>());
    if let Some(plan) = plan_spec.map(str::trim).filter(|s| !s.is_empty()) {
        prompt.push_str("\n\n<kiri_plan>\n");
        prompt.push_str(&plan.chars().take(4_000).collect::<String>());
        prompt.push_str("\n</kiri_plan>");
    }
    if let Some(verify) = verify_summary.map(str::trim).filter(|s| !s.is_empty()) {
        prompt.push_str("\n\nVerification summary:\n");
        prompt.push_str(&verify.chars().take(2_000).collect::<String>());
    }
    prompt.push_str("\n\nDiff:\n");
    prompt.push_str(&diff.chars().take(16_000).collect::<String>());
    prompt
}

fn blind_review_direct(
    config: &BrokerConfig,
    target: &RoleTarget,
    prompt: &str,
    root: &Path,
    cancel: &Cancel,
) -> Result<ReviewVerdict, String> {
    let review_client = plan_client(config, target);
    let mut history = vec![
        json!({"role": "system", "content": role_job("review")}),
        json!({"role": "user", "content": prompt}),
    ];
    let schema = vec![json!({"type":"function","function":{"name":"read_file","description":"Read numbered file lines; path is relative to the project root.","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"]}}})];
    let mut read_calls = 0usize;
    for _ in 0..4 {
        let body = client::request_body(&review_client, &history, &schema);
        let result = client::stream(&review_client, &body, |_| {}, cancel)?;
        if result.tool_calls.is_empty() {
            return if result.text.trim().is_empty() {
                Err("review specialist returned no verdict".into())
            } else {
                Ok(parse_review_verdict(&result.text))
            };
        }
        let calls: Vec<Value> = result
            .tool_calls
            .iter()
            .map(|call| json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}}))
            .collect();
        history.push(json!({"role":"assistant","content":"","tool_calls":calls}));
        for call in result.tool_calls {
            let output = match call.name.as_str() {
                "read_file" => {
                    if read_calls >= 3 {
                        Err("review read_file cap reached (3)".into())
                    } else {
                        read_calls += 1;
                        read_plan_file(root, &call.input()?)
                    }
                }
                other => Err(format!("tool not allowed for review: {other}")),
            };
            let content = match output {
                Ok(text) => text,
                Err(error) => format!("Error: {error}"),
            };
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":content}));
        }
    }
    Err("review specialist reached its 4-request cap without producing a verdict".into())
}

fn blind_review_run(
    config: &BrokerConfig,
    target: &RoleTarget,
    prompt: &str,
    root: &Path,
    cancel: &Cancel,
) -> Result<ReviewVerdict, String> {
    match dispatch_for(target)? {
        Dispatch::Direct => blind_review_direct(config, target, prompt, root, cancel),
        Dispatch::Cli(engine) => {
            let raw = cli_call("review", engine, target, prompt, root)?;
            if raw.trim().is_empty() {
                Err("review specialist returned no verdict".into())
            } else {
                Ok(parse_review_verdict(&raw))
            }
        }
    }
}

/// Runs an isolated blind review against the worktree diff using the configured `review` role.
#[allow(dead_code)]
pub(crate) fn blind_review_turn(
    config: &BrokerConfig,
    user_request: &str,
    plan_spec: Option<&str>,
    diff: &str,
    verify_summary: Option<&str>,
    root: &Path,
    cancel: &Cancel,
) -> Result<ReviewVerdict, String> {
    let target = config
        .roles
        .get("review")
        .ok_or_else(|| "no specialist model is assigned to `review` in kiri's crew settings".to_string())?;
    let prompt = build_blind_review_prompt(user_request, plan_spec, diff, verify_summary);
    match blind_review_run(config, target, &prompt, root, cancel) {
        Ok(verdict) => Ok(verdict),
        Err(primary) => {
            if let Some(fallback) = config.fallbacks.get("review").filter(|t| !t.model.trim().is_empty()) {
                blind_review_run(config, fallback, &prompt, root, cancel)
                    .map_err(|second| combined_failure(&target.model, &primary, Some((&fallback.model, &second))))
            } else {
                Err(combined_failure(&target.model, &primary, None))
            }
        }
    }
}

fn plan_tool_loop(
    config: &BrokerConfig,
    target: &RoleTarget,
    system_prompt: &str,
    user_prompt: &str,
    root: &Path,
    cancel: &Cancel,
    max_requests: usize,
) -> Result<String, String> {
    let plan_client = plan_client(config, target);
    let mut history = vec![
        json!({"role": "system", "content": system_prompt}),
        json!({"role": "user", "content": user_prompt}),
    ];
    let schema = vec![
        json!({"type":"function","function":{"name":"read_file","description":"Read numbered file lines; path is relative to the project root.","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"]}}}),
        json!({"type":"function","function":{"name":"search_files","description":"Search file names or UTF-8 file lines in the project read-only. Returns relative path[:line:content] lines.","parameters":{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"},"regex":{"type":"boolean"}},"required":["pattern"]}}}),
    ];
    for _ in 0..max_requests {
        let body = client::request_body(&plan_client, &history, &schema);
        let result = client::stream(&plan_client, &body, |_| {}, cancel)?;
        if result.tool_calls.is_empty() {
            return if result.text.trim().is_empty() {
                Err("plan specialist returned no output".into())
            } else {
                Ok(result.text.trim().to_string())
            };
        }
        let calls: Vec<Value> = result
            .tool_calls
            .iter()
            .map(|call| json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}}))
            .collect();
        history.push(json!({"role":"assistant","content":"","tool_calls":calls}));
        for call in result.tool_calls {
            let output = match call.name.as_str() {
                "search_files" => search_plan_files(root, &call.input()?).map_err(|error| format!("plan search_files: {error}")),
                "read_file" => read_plan_file(root, &call.input()?).map_err(|error| format!("plan read_file: {error}")),
                other => Err(format!("only search_files and read_file are available; rejected {other}")),
            };
            let content = match output {
                Ok(text) => text,
                Err(error) => format!("Error: {error}"),
            };
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":content}));
        }
    }
    Err(format!("plan specialist reached its {max_requests}-request cap without producing output"))
}

fn run_plan_prompt(
    config: &BrokerConfig,
    system_prompt: &str,
    user_prompt: &str,
    root: &Path,
    cancel: &Cancel,
    max_requests: usize,
) -> Result<String, String> {
    let target = config
        .roles
        .get("plan")
        .ok_or_else(|| "no specialist model is assigned to `plan` in kiri's crew settings".to_string())?;
    let run_one = |t: &RoleTarget| match dispatch_for(t)? {
        Dispatch::Direct => plan_tool_loop(config, t, system_prompt, user_prompt, root, cancel, max_requests),
        Dispatch::Cli(engine) => {
            let answer = cli_call("plan", engine, t, user_prompt, root)?;
            if answer.trim().is_empty() { Err("plan specialist returned no output".into()) } else { Ok(answer.trim().to_string()) }
        }
    };
    match run_one(target) {
        Ok(out) => Ok(out),
        Err(primary) => {
            if let Some(fallback) = config.fallbacks.get("plan").filter(|t| !t.model.trim().is_empty()) {
                run_one(fallback).map_err(|second| combined_failure(&target.model, &primary, Some((&fallback.model, &second))))
            } else {
                Err(combined_failure(&target.model, &primary, None))
            }
        }
    }
}

/// Asks the configured `plan` role for 3-5 high-leverage architecture/edge-case questions for `/grill`.
#[allow(dead_code)]
pub(crate) fn grill_questions(
    config: &BrokerConfig,
    topic: &str,
    root: &Path,
    cancel: &Cancel,
) -> Result<String, String> {
    let files = project_file_list(root, 150);
    let mut prompt = String::new();
    if !files.is_empty() {
        prompt.push_str(&format!("Project files (first {}):\n{}\n\n", files.len(), files.join("\n")));
    }
    prompt.push_str(&format!(
        "Inspect the relevant code first, then output 3-5 numbered, high-leverage architecture or edge-case questions for the topic below. Each question must end with a concise recommended default (`[default: ...]`). No code, no narration.\n\nTopic:\n{}",
        topic.chars().take(4_000).collect::<String>()
    ));
    run_plan_prompt(
        config,
        "You are a read-only planning interviewer. Inspect the repository first and ask only high-leverage numbered questions with [default: ...].",
        &prompt,
        root,
        cancel,
        6,
    )
}

/// Turns a `/grill` topic, questions, and answers into a surgical `<kiri_plan>` spec.
#[allow(dead_code)]
pub(crate) fn grill_to_spec(
    config: &BrokerConfig,
    topic: &str,
    questions: &str,
    answers: &str,
    root: &Path,
    cancel: &Cancel,
) -> Result<String, String> {
    let prompt = format!(
        "Turn the topic, questions, and answers below into a surgical coding spec using atomic `## Task N` blocks. Each block must contain:\n- Read ONLY: file:start-end\n- Edit ONLY: file\n- Exact change:\n- Verification & Build:\n\nHard testing rules to include in the spec: max 5-8 high-signal behavior/integration tests per task; never test compiler/linter guarantees; never mock internal logic under test.\n\nTopic:\n{topic}\n\nQuestions:\n{questions}\n\nAnswers:\n{answers}"
    );
    run_plan_prompt(
        config,
        "You are a read-only repository planning specialist. Produce only a concise, surgical multi-task spec with verified paths.",
        &prompt,
        root,
        cancel,
        4,
    )
}

/// Executes one MCP tool call and returns the compact evidence block.
pub fn handle_tool_call(config: &BrokerConfig, name: &str, arguments: &Value) -> Result<String, String> {
    let role = role_for_tool(name).ok_or_else(|| format!("unknown specialist tool `{name}`"))?;
    let prompt = build_prompt(role, arguments);
    let raw = call_specialist(config, role, &prompt)?;
    Ok(compact_evidence(role, &raw))
}

fn capture_git_diff(root: &Path) -> String {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(["status", "--short"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let diff = std::process::Command::new("git")
        .current_dir(root)
        .args(["diff", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let mut combined = String::new();
    if !status.trim().is_empty() {
        combined.push_str("Status:\n");
        combined.push_str(status.trim());
        combined.push_str("\n\n");
    }
    if !diff.trim().is_empty() {
        combined.push_str("Diff:\n");
        combined.push_str(diff.trim());
    }
    combined.chars().take(16_000).collect()
}

fn specialist_tool_loop(
    config: &BrokerConfig,
    role: &str,
    target: &RoleTarget,
    arguments: &Value,
    root: &Path,
    cancel: &Cancel,
) -> Result<String, String> {
    let mut client_cfg = plan_client(config, target);
    if matches!(role, "scout" | "web")
        && client_cfg.effort.is_none()
        && client_cfg.model.strip_prefix("vercel/").unwrap_or(&client_cfg.model).starts_with("deepseek/deepseek-v4.1-flash")
    {
        client_cfg.effort = Some("none".into());
    }
    let mut args = arguments.clone();
    if role == "review" && args.get("diff").and_then(Value::as_str).map(str::trim).unwrap_or("").is_empty() {
        let captured = capture_git_diff(root);
        if !captured.is_empty() {
            if let Some(obj) = args.as_object_mut() {
                obj.insert("diff".into(), json!(captured));
            }
        }
    }
    let prompt = build_prompt(role, &args);
    let mut history = vec![
        json!({"role": "system", "content": role_job(role)}),
        json!({"role": "user", "content": prompt}),
    ];
    let (max_requests, schema) = if role == "scout" {
        (
            5usize,
            vec![
                json!({"type":"function","function":{"name":"read_file","description":"Read numbered file lines; path is relative to the project root.","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"]}}}),
                json!({"type":"function","function":{"name":"search_files","description":"Search file names or UTF-8 file lines in the project read-only.","parameters":{"type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string"},"regex":{"type":"boolean"}},"required":["pattern"]}}}),
            ],
        )
    } else {
        (
            4usize,
            vec![
                json!({"type":"function","function":{"name":"read_file","description":"Read numbered file lines; path is relative to the project root.","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer","minimum":1},"end_line":{"type":"integer","minimum":1}},"required":["path"]}}}),
            ],
        )
    };
    let mut read_calls = 0usize;
    for _ in 0..max_requests {
        let body = client::request_body(&client_cfg, &history, &schema);
        let result = client::stream(&client_cfg, &body, |_| {}, cancel)?;
        if result.tool_calls.is_empty() {
            return if result.text.trim().is_empty() {
                Err(format!("{role} specialist returned no answer"))
            } else {
                Ok(result.text.trim().to_string())
            };
        }
        let calls: Vec<Value> = result.tool_calls.iter().map(|call| {
            json!({"id":call.id,"type":"function","function":{"name":call.name,"arguments":call.arguments}})
        }).collect();
        history.push(json!({"role":"assistant","content":"","tool_calls":calls}));
        for call in result.tool_calls {
            let output = match call.name.as_str() {
                "read_file" => {
                    if role == "review" && read_calls >= 3 {
                        Err("review read_file cap reached (3)".into())
                    } else {
                        read_calls += 1;
                        read_plan_file(root, &call.input()?)
                    }
                }
                "search_files" if role == "scout" => search_plan_files(root, &call.input()?),
                other => Err(format!("tool not allowed for {role}: {other}")),
            };
            let content = match output {
                Ok(text) => text,
                Err(error) => format!("Error: {error}"),
            };
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":content}));
        }
    }
    Err(format!("{role} specialist reached its {max_requests}-request cap without producing evidence"))
}

/// Executes one specialist tool call in-process with access to the project root and cancel token.
#[allow(dead_code)]
pub(crate) fn handle_tool_call_at(
    config: &BrokerConfig,
    name: &str,
    arguments: &Value,
    root: &Path,
    cancel: &Cancel,
) -> Result<String, String> {
    let role = role_for_tool(name).ok_or_else(|| format!("unknown specialist tool `{name}`"))?;
    let target = config
        .roles
        .get(role)
        .ok_or_else(|| format!("no specialist model is assigned to `{role}` in kiri's crew settings"))?;
    match dispatch_for(target)? {
        Dispatch::Cli(engine) => {
            let prompt = build_prompt(role, arguments);
            let raw = cli_call(role, engine, target, &prompt, root)?;
            Ok(compact_evidence(role, &raw))
        }
        Dispatch::Direct => {
            if matches!(role, "scout" | "review") {
                match specialist_tool_loop(config, role, target, arguments, root, cancel) {
                    Ok(raw) => Ok(compact_evidence(role, &raw)),
                    Err(primary) => {
                        if let Some(fallback) = config.fallbacks.get(role).filter(|t| !t.model.trim().is_empty()) {
                            let raw = specialist_tool_loop(config, role, fallback, arguments, root, cancel)
                                .map_err(|second| combined_failure(&target.model, &primary, Some((&fallback.model, &second))))?;
                            Ok(compact_evidence(role, &raw))
                        } else {
                            Err(combined_failure(&target.model, &primary, None))
                        }
                    }
                }
            } else {
                handle_tool_call(config, name, arguments)
            }
        }
    }
}

fn tool_result(text: String, is_error: bool) -> Value {
    let mut result = json!({
        "content": [{"type": "text", "text": text}],
    });
    if is_error {
        result["isError"] = json!(true);
    }
    result
}

/// Serves MCP JSON-RPC over a line-oriented transport.
pub fn serve<R: BufRead, W: Write>(input: R, output: &mut W, config: &BrokerConfig) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                let reply = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {error}")}});
                writeln!(output, "{reply}")?;
                output.flush()?;
                continue;
            }
        };
        let id = message.get("id").cloned();
        let method = message["method"].as_str().unwrap_or_default();
        if method.starts_with("notifications/") || id.is_none() && method != "initialize" {
            continue;
        }
        let reply = match method {
            "initialize" => {
                let version = message["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05");
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": version,
                        "capabilities": {"tools": {}},
                        "serverInfo": {"name": "kiri_crew", "version": env!("CARGO_PKG_VERSION")}
                    }
                })
            }
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"tools": tool_definitions()}}),
            "tools/call" => {
                let name = message["params"]["name"].as_str().unwrap_or_default();
                let args = message["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                let result = match handle_tool_call(config, name, &args) {
                    Ok(text) => tool_result(text, false),
                    Err(error) => tool_result(format!("specialist broker error: {error}"), true),
                };
                json!({"jsonrpc": "2.0", "id": id, "result": result})
            }
            other => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("method not found: {other}")}
            }),
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(windows)]
fn http_post_json(url: &str, headers: &[(String, String)], body: &str, timeout: Duration) -> Result<String, String> {
    use windows_sys::Win32::Networking::WinHttp::*;

    let parsed = parse_http_url(url)?;
    let agent: Vec<u16> = "kiri-crew-broker\0".encode_utf16().collect();
    let host: Vec<u16> = parsed.host.encode_utf16().chain(std::iter::once(0)).collect();
    let verb: Vec<u16> = "POST\0".encode_utf16().collect();
    let path: Vec<u16> = parsed.path.encode_utf16().chain(std::iter::once(0)).collect();
    let header_text = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect::<String>() + "Connection: close\r\n";
    let header_w: Vec<u16> = header_text.encode_utf16().collect();
    let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;

    unsafe {
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0);
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        WinHttpSetTimeouts(session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let connect = WinHttpConnect(session, host.as_ptr(), parsed.port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".into());
        }
        let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(connect, verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), flags);
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }
        let sent = WinHttpSendRequest(
            request,
            header_w.as_ptr(),
            header_w.len() as u32,
            body.as_ptr() as *const core::ffi::c_void,
            body.len() as u32,
            body.len() as u32,
            0,
        );
        if sent == 0 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpSendRequest failed".into());
        }
        let received = WinHttpReceiveResponse(request, std::ptr::null_mut());
        if received == 0 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("WinHttpReceiveResponse failed".into());
        }
        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut core::ffi::c_void,
            &mut status_len,
            std::ptr::null_mut(),
        );
        let mut response = Vec::new();
        const MAX_BYTES: usize = 4 * 1024 * 1024;
        loop {
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut available) == 0 || available == 0 {
                break;
            }
            let chunk = available.min(64 * 1024) as usize;
            let mut buffer = vec![0u8; chunk];
            let mut read: u32 = 0;
            if WinHttpReadData(request, buffer.as_mut_ptr() as *mut core::ffi::c_void, chunk as u32, &mut read) == 0 || read == 0 {
                break;
            }
            response.extend_from_slice(&buffer[..read as usize]);
            if response.len() >= MAX_BYTES {
                break;
            }
        }
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        let text = String::from_utf8_lossy(&response).into_owned();
        if !(200..300).contains(&status) {
            return Err(format!("specialist HTTP {status}: {}", clip_line(text.trim(), 400)));
        }
        Ok(text)
    }
}

#[cfg(not(windows))]
fn http_post_json(url: &str, headers: &[(String, String)], body: &str, _timeout: Duration) -> Result<String, String> {
    use std::io::Read;
    let parsed = parse_http_url(url)?;
    if parsed.https {
        return Err("HTTPS requires the Windows WinHTTP client".into());
    }
    let address = format!("{}:{}", parsed.host, parsed.port);
    let mut stream = std::net::TcpStream::connect(address).map_err(|error| format!("connect failed: {error}"))?;
    let mut request = format!("POST {} HTTP/1.1\r\nHost: {}\r\n", parsed.path, parsed.host);
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Connection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(request.as_bytes()).map_err(|error| error.to_string())?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|error| error.to_string())?;
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or(("", &raw));
    let status = head.lines().next().and_then(|line| line.split_whitespace().nth(1)).and_then(|code| code.parse::<u16>().ok()).unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(format!("specialist HTTP {status}: {}", clip_line(body.trim(), 400)));
    }
    Ok(body.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Result<ParsedUrl, String> {
    let (scheme, rest) = url.split_once("://").ok_or_else(|| format!("invalid endpoint URL `{url}`"))?;
    let https = match scheme.to_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(format!("unsupported endpoint scheme `{scheme}`")),
    };
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err("invalid endpoint authority".into());
    }
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let (host, tail) = after.split_once(']').ok_or("invalid IPv6 endpoint")?;
        let port = match tail.strip_prefix(':') {
            Some(port) => port.parse().map_err(|_| "invalid endpoint port")?,
            None => if https { 443 } else { 80 },
        };
        (host.to_string(), port)
    } else if let Some((host, port)) = authority.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())) {
        (host.to_string(), port.parse().map_err(|_| "invalid endpoint port")?)
    } else {
        (authority.to_string(), if https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("endpoint has no host".into());
    }
    Ok(ParsedUrl { https, host, port, path })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn compact_evidence_is_structured_and_capped_at_25_lines() {
        let raw = format!(
            "\x1b[31merror noise\x1b[0m\nsee src/motor/trim.rs and https://example.com/docs\n{}",
            (0..120).map(|i| format!("finding {i} at C:\\repo\\src\\file{i}.rs")).collect::<Vec<_>>().join("\n")
        );
        let summary = compact_evidence("scout", &raw);
        assert!(summary.starts_with("<kiri_evidence role=\"scout\">"), "{summary}");
        assert!(summary.ends_with("</kiri_evidence>"), "{summary}");
        assert!(summary.lines().count() <= SUMMARY_MAX_LINES, "{}", summary.lines().count());
        assert!(summary.contains("paths:") && summary.contains("src/motor/trim.rs"), "{summary}");
        assert!(summary.contains("urls:") && summary.contains("https://example.com/docs"), "{summary}");
        assert!(!summary.contains('\x1b'));
        let escaped = compact_evidence("x\"><script>", "ok");
        assert!(escaped.starts_with("<kiri_evidence role=\"xscript\">"), "{escaped}");
    }

    #[test]
    fn mcp_protocol_lists_tools_and_reports_unknown_calls_compactly() {
        let config = BrokerConfig::default();
        let lines = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"kiri_repo_scout","arguments":{"query":"find x"}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#,
        ];
        let mut output = Vec::new();
        serve(Cursor::new(lines.join("\n")), &mut output, &config).unwrap();
        let replies: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "kiri_crew");
        let tools: Vec<&str> = replies[1]["result"]["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect();
        assert_eq!(tools, [TOOL_WEB, TOOL_SCOUT, TOOL_REVIEW]);
        // No model assigned in this empty config: the tool returns a compact error, not a crash.
        assert_eq!(replies[2]["result"]["isError"], true);
        assert!(replies[2]["result"]["content"][0]["text"].as_str().unwrap().contains("no specialist model"));
        assert_eq!(replies[3]["result"], json!({}));
    }

    #[test]
    fn arguments_and_endpoints_resolve_local_and_token_pass_models() {
        let config = BrokerConfig::default();
        let ollama = resolve(
            &config,
            &RoleTarget { model: "ollama/qwen3:9b".into(), effort: Some("high".into()), ..Default::default() },
        )
        .unwrap();
        assert!(ollama.local);
        assert_eq!(ollama.model, "qwen3:9b");
        assert_eq!(ollama.endpoint, "http://localhost:11434/v1/chat/completions");
        assert_eq!(ollama.effort.as_deref(), Some("high"));
        let llama = resolve(
            &config,
            &RoleTarget { model: "llama.cpp/ajax-9b".into(), ..Default::default() },
        )
        .unwrap();
        assert_eq!(llama.endpoint, "http://localhost:8080/v1/chat/completions");
        let gateway = resolve(
            &config,
            &RoleTarget {
                model: "deepseek/deepseek-v4.1-flash".into(),
                provider: Some("vercel".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(gateway.endpoint.starts_with("https://ai-gateway.vercel.sh/"));
        assert_eq!(gateway.model, "deepseek/deepseek-v4.1-flash");
        assert_eq!(
            parse_http_url("https://example.com:8443/v1/chat?q=1").unwrap(),
            ParsedUrl { https: true, host: "example.com".into(), port: 8443, path: "/v1/chat?q=1".into() }
        );
        let prompt = build_prompt("review", &json!({"query":"audit auth","diff":"+ let x = 1;"}));
        assert!(prompt.contains("audit auth") && prompt.contains("+ let x = 1;"));
    }

    #[test]
    fn local_openai_compatible_endpoint_is_called_and_trimmed() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 8192];
            let _ = std::io::Read::read(&mut stream, &mut buffer);
            let body = json!({"choices":[{"message":{"content":"Found src/main.rs and https://docs.rs/x\nline two"}}]}).to_string();
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
            std::io::Write::write_all(&mut stream, reply.as_bytes()).unwrap();
        });
        let mut config = BrokerConfig::default();
        config.roles.insert(
            "scout".into(),
            RoleTarget { model: "ollama/test".into(), base_url: Some(format!("http://127.0.0.1:{port}")), ..Default::default() },
        );
        let summary = handle_tool_call(&config, TOOL_SCOUT, &json!({"query":"find main"})).unwrap();
        server.join().unwrap();
        assert!(summary.contains("Found src/main.rs"), "{summary}");
        assert!(summary.contains("paths:") && summary.contains("urls:"));
    }

    #[test]
    fn plan_client_uses_gateway_defaults_and_checked_effort() {
        if client::STANDALONE_STUB {
            return;
        }
        let config = BrokerConfig::default();
        let gateway = plan_client(
            &config,
            &RoleTarget {
                model: "vercel/deepseek/deepseek-v4.1-flash".into(),
                effort: Some("high".into()),
                ..Default::default()
            },
        );
        assert_eq!(gateway.base_url, "https://ai-gateway.vercel.sh/v1");
        assert_eq!(gateway.model, "deepseek/deepseek-v4.1-flash");
        assert_eq!(gateway.effort.as_deref(), Some("high"));
        let body = client::request_body(&gateway, &[], &[]);
        assert_eq!(body["reasoning_effort"], "high");

        let unsupported = plan_client(
            &config,
            &RoleTarget { model: "vercel/example/model".into(), effort: Some("high".into()), ..Default::default() },
        );
        assert_eq!(unsupported.base_url, "https://ai-gateway.vercel.sh/v1");
        assert_eq!(unsupported.model, "example/model");
        assert_eq!(unsupported.effort.as_deref(), Some("high"));
        assert!(client::request_body(&unsupported, &[], &[]).get("reasoning_effort").is_none());
    }

    #[test]
    fn plan_task_requests_and_returns_a_raw_spec() {
        if client::STANDALONE_STUB {
            return;
        }
        use std::net::TcpListener;
        assert!(plan_task(&BrokerConfig::default(), "rename x").is_err());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            let content = json!({"choices":[{"delta":{"content":"  Read ONLY: src/main.rs:1-10\nEdit ONLY: src/main.rs\nExact change: rename x\nVerification & Build: cargo test  \n"}}]});
            let content = format!("data: {content}\r\n\r\ndata: [DONE]\r\n\r\n");
            {
                let (mut stream, _) = listener.accept().unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let read = std::io::Read::read(&mut stream, &mut buffer).unwrap_or(0);
                    bytes.extend_from_slice(&buffer[..read]);
                    let complete = String::from_utf8_lossy(&bytes).split_once("\r\n\r\n").is_some_and(|(head, body)| {
                        let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                        body.len() >= length.unwrap_or(0)
                    });
                    if complete || read == 0 { break; }
                }
                requests.push(String::from_utf8_lossy(&bytes).into_owned());
                let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", content.len(), content);
                std::io::Write::write_all(&mut stream, reply.as_bytes()).unwrap();
            }
            requests.join("\n")
        });
        let mut config = BrokerConfig::default();
        config.roles.insert(
            "plan".into(),
            RoleTarget { model: "ollama/plan-9b".into(), base_url: Some(format!("http://127.0.0.1:{port}")), ..Default::default() }
        );
        let root = std::env::temp_dir();
        let message = format!("rename the helper x to y {}", "a".repeat(7_000));
        let spec = plan_task_at(&config, &message, &root, &Cancel::default(), None).unwrap();
        let request = server.join().unwrap();
        assert_eq!(
            spec,
            "Read ONLY: src/main.rs:1-10\nEdit ONLY: src/main.rs\nExact change: rename x\nVerification & Build: cargo test"
        );
        assert!(request.contains("rename the helper x to y"), "{}", request);
        assert!(!request.contains(&"a".repeat(6_001)), "user message was not clipped");
        assert!(request.contains("Read ONLY: file:start-end"), "{}", request);
    }

    #[test]
    fn provider_classification_routes_direct_and_cli_targets() {
        let direct = |model: &str, provider: Option<&str>| {
            dispatch_for(&RoleTarget { model: model.into(), provider: provider.map(Into::into), ..Default::default() })
        };
        assert_eq!(direct("vercel/deepseek/deepseek-v4.1-flash", None), Ok(Dispatch::Direct));
        assert_eq!(direct("ollama/qwen3:9b", None), Ok(Dispatch::Direct));
        assert_eq!(direct("llama.cpp/ajax-9b", None), Ok(Dispatch::Direct));
        assert_eq!(direct("openai/gpt-4o", Some("openai-compatible")), Ok(Dispatch::Direct));
        assert_eq!(direct("kiri-agent/deepseek", Some("kiri-agent")), Ok(Dispatch::Direct));
        assert_eq!(direct("sonnet", Some("claude")), Ok(Dispatch::Cli(CliEngine::Claude)));
        assert_eq!(direct("claude/sonnet", None), Ok(Dispatch::Cli(CliEngine::Claude)));
        assert_eq!(direct("codex/gpt-5", None), Ok(Dispatch::Cli(CliEngine::Codex)));
        assert_eq!(direct("gemini-pro", Some("agy")), Ok(Dispatch::Cli(CliEngine::Antigravity)));
        assert_eq!(direct("antigravity/gemini", None), Ok(Dispatch::Cli(CliEngine::Antigravity)));
        assert_eq!(direct("opencode/glm", None), Ok(Dispatch::Cli(CliEngine::OpenCode)));
        // Unknown providers are never silently treated as Vercel and never need an API key.
        assert!(direct("mystery-model", None).is_err());
        assert!(direct("mystery/model", Some("mystery")).is_err());
        // An unknown provider with an explicit endpoint is still direct.
        let custom = RoleTarget {
            model: "mystery/model".into(),
            provider: Some("mystery".into()),
            base_url: Some("http://localhost:9000".into()),
            ..Default::default()
        };
        assert_eq!(dispatch_for(&custom), Ok(Dispatch::Direct));
        // Missing configuration is a clear error.
        assert!(dispatch_for(&RoleTarget::default()).unwrap_err().contains("no model"));
        let empty = BrokerConfig::default();
        assert!(call_specialist(&empty, "plan", "x").unwrap_err().contains("no specialist model"));
        assert!(plan_task_at(&empty, "rename x", &std::env::temp_dir(), &Cancel::default(), None).unwrap_err().contains("no specialist model"));
    }

    /// One guard for every test that swaps the process-wide CLI adapter.
    static CLI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    static CLI_SEEN: std::sync::Mutex<Option<(String, String, Option<String>, String)>> = std::sync::Mutex::new(None);

    fn fake_cli_adapter(
        role: &str,
        engine: CliEngine,
        target: &RoleTarget,
        prompt: &str,
        _root: &Path,
    ) -> Result<String, String> {
        *CLI_SEEN.lock().unwrap() =
            Some((role.into(), format!("{engine:?}"), target.effort.clone(), prompt.into()));
        let model = target.model.as_str();
        if model.ends_with("/error") {
            return Err(format!("cli failed on `{model}`"));
        }
        if model.ends_with("/empty") {
            return Ok("   ".into());
        }
        Ok(format!("answer from {engine:?} with {model}"))
    }

    fn with_fake_cli<T>(run: impl FnOnce() -> T) -> T {
        // Serialize the global CLI adapter swap across every test in this module.
        let _serial = CLI_TEST_LOCK.lock().unwrap_or_else(|broken| broken.into_inner());
        set_cli_adapter(fake_cli_adapter);
        run()
    }

    #[test]
    fn cli_specialists_forward_text_errors_and_keep_plan_instructions() {
        with_fake_cli(|| {
            let mut config = BrokerConfig::default();
            config.roles.insert(
                "scout".into(),
                RoleTarget {
                    model: "claude/sonnet".into(),
                    effort: Some("high".into()),
                    ..Default::default()
                },
            );
            let ok = call_specialist(&config, "scout", "find main").unwrap();
            assert!(ok.contains("Claude") && ok.contains("claude/sonnet"), "{ok}");
            assert_eq!(
                CLI_SEEN.lock().unwrap().clone().map(|seen| (seen.0, seen.1, seen.2)),
                Some(("scout".into(), "Claude".into(), Some("high".into())))
            );
            config.roles.insert("scout".into(), RoleTarget { model: "claude/error".into(), ..Default::default() });
            let failed = call_specialist(&config, "scout", "find main").unwrap_err();
            assert!(failed.contains("cli failed on `claude/error`"), "{failed}");
            config.roles.insert("scout".into(), RoleTarget { model: "claude/empty".into(), ..Default::default() });
            assert!(call_specialist(&config, "scout", "find main").unwrap_err().contains("no answer"));
            // CLI planners receive the same read-only planning instructions as the direct planner.
            config.roles.insert("plan".into(), RoleTarget { model: "opencode/planner".into(), ..Default::default() });
            let spec = plan_task_at(&config, "rename x in src/main.rs", &std::env::temp_dir(), &Cancel::default(), None).unwrap();
            assert!(spec.starts_with("answer from OpenCode"), "{spec}");
            let seen = CLI_SEEN.lock().unwrap().clone().unwrap();
            assert_eq!(seen.0, "plan");
            assert!(seen.3.contains("Read ONLY: file:start-end"), "{}", seen.3);
            assert!(seen.3.contains("at most 8 model requests total"), "{}", seen.3);
            assert!(seen.3.contains("rename x in src/main.rs"), "{}", seen.3);
        });
    }

    #[test]
    fn primary_failure_retries_configured_fallback_once_or_returns_normalized_error() {
        with_fake_cli(|| {
            // Primary fails directly (missing key for a Vercel target), fallback CLI succeeds.
            let mut config = BrokerConfig::default();
            config.roles.insert(
                "review".into(),
                RoleTarget {
                    model: "vercel/unknown-model".into(),
                    provider: Some("vercel".into()),
                    ..Default::default()
                },
            );
            config.fallbacks.insert(
                "review".into(),
                RoleTarget { model: "codex/gpt-5".into(), ..Default::default() },
            );
            let answer = call_specialist(&config, "review", "audit").unwrap();
            assert!(answer.contains("Codex"), "{answer}");
            // Both failing returns one normalized nonempty error naming both attempts.
            config.fallbacks.insert("review".into(), RoleTarget { model: "codex/error".into(), ..Default::default() });
            let error = call_specialist(&config, "review", "audit").unwrap_err();
            assert!(error.contains("primary") && error.contains("fallback") && error.contains("codex/error"), "{error}");
            assert!(!error.contains('\n') && error.len() <= 500);
            // Primary-only failure returns its own normalized reason.
            config.fallbacks.clear();
            let single = call_specialist(&config, "review", "audit").unwrap_err();
            assert!(single.contains("no API key"), "{single}");
            assert!(!single.contains('\n'));
            // @plan uses the same fallback path without network or installed CLIs.
            config.roles.insert(
                "plan".into(),
                RoleTarget { model: "codex/error".into(), ..Default::default() },
            );
            config.fallbacks.insert("plan".into(), RoleTarget { model: "agy/gemini-pro".into(), ..Default::default() });
            let spec = plan_task_at(&config, "rename x", &std::env::temp_dir(), &Cancel::default(), None).unwrap();
            assert!(spec.contains("Antigravity"), "{spec}");
            config.fallbacks.insert("plan".into(), RoleTarget { model: "codex/error".into(), ..Default::default() });
            let failed = plan_task_at(&config, "rename x", &std::env::temp_dir(), &Cancel::default(), None).unwrap_err();
            assert!(failed.contains("primary") && failed.contains("fallback"), "{failed}");
            assert!(!failed.contains('\n'));
        });
    }

    #[test]
    fn read_plan_file_handles_zero_start_and_empty_files() {
        let root = std::env::temp_dir().join(format!("kiri-plan-read-zero-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("empty.txt"), "").unwrap();
        std::fs::write(root.join("lines.txt"), "alpha\nbeta\n").unwrap();
        let empty = read_plan_file(&root, &json!({"path":"empty.txt","start_line":0,"end_line":5})).unwrap();
        assert_eq!(empty, "(empty file)");
        let first = read_plan_file(&root, &json!({"path":"lines.txt","start_line":0,"end_line":1})).unwrap();
        assert_eq!(first, "1: alpha");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn blind_review_verdict_parses_pass_and_fail() {
        let pass = parse_review_verdict("\nVERDICT: PASS\nAll checks good.");
        assert!(pass.passed);
        let fail = parse_review_verdict("VERDICT: FAIL\nsrc/a.rs:10 — bug — fix it");
        assert!(!fail.passed && fail.report.contains("src/a.rs:10"));
    }

    #[test]
    fn parse_review_findings_extracts_lines_ranges_and_windows_paths() {
        let report = "\
VERDICT: FAIL
Ignore this header line
- src/main.rs:42 — off-by-one — use <=
2. `C:\\repo\\src\\lib.rs:10-14` — missing check — return Err
src/a.rs:7 - unchecked unwrap - handle None
";
        let findings = parse_review_findings(report);
        assert_eq!(
            findings,
            vec![
                ReviewFinding { file: "src/main.rs".into(), line: 42, text: "off-by-one — use <=".into() },
                ReviewFinding { file: r"C:\repo\src\lib.rs".into(), line: 10, text: "missing check — return Err".into() },
                ReviewFinding { file: "src/a.rs".into(), line: 7, text: "unchecked unwrap - handle None".into() },
            ]
        );
    }

    #[test]
    fn plan_instructions_include_agents_md_when_present() {
        let root = std::env::temp_dir().join(format!("kiri-plan-agents-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let without = plan_instructions("do x", &root, None);
        assert!(!without.contains("<project_rules>"));
        std::fs::write(root.join("AGENTS.md"), "Always run cargo build --release --bins.").unwrap();
        let with = plan_instructions("do x", &root, None);
        assert!(with.contains("<project_rules>") && with.contains("cargo build --release --bins"));
        std::fs::remove_dir_all(root).ok();
    }
}
