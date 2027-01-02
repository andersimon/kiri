//! Direct OpenAI-compatible HTTP/SSE streaming for remote providers and local runtimes.
//! No Node.js or adapter process is involved; streamed deltas become kiri's native `Suceso` events
//! via the caller, and usage retains the provider's exact prompt/output/cached token figures.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};

use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::{TOKEN_PASS_MODELS, almacen};
use crate::motor::native::cancel::Cancel;
use crate::motor::trim;

pub const GATEWAY_BASE_URL: &str = "https://ai-gateway.vercel.sh/v1";
pub const OPENROUTER_BASE_URL: &str = "https://openrouter.ai/api/v1";
pub const OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai";
pub const DEEPSEEK_BASE_URL: &str = "https://api.deepseek.com/v1";
pub const MOONSHOT_BASE_URL: &str = "https://api.moonshot.ai/v1";
pub const XAI_BASE_URL: &str = "https://api.x.ai/v1";
pub const GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const OLLAMA_BASE_URL: &str = "http://127.0.0.1:11434/v1";
pub const LLAMA_BASE_URL: &str = "http://127.0.0.1:8080/v1";
pub const LMSTUDIO_BASE_URL: &str = "http://127.0.0.1:1234/v1";
pub const STOPPED: &str = "[kiri native stopped]";

/// Declarative routing and credential spec for an OpenAI-compatible provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderSpec {
    pub id: &'static str,
    pub prefixes: &'static [&'static str],
    pub base_url: &'static str,
    pub store_key: Option<&'static str>,
    pub env_keys: &'static [&'static str],
    pub strip_prefix: bool,
    pub requires_key: bool,
}

pub const PROVIDERS: &[ProviderSpec] = &[
    ProviderSpec {
        id: "vercel",
        prefixes: &["vercel/"],
        base_url: GATEWAY_BASE_URL,
        store_key: Some("vercel"),
        env_keys: &["AI_GATEWAY_API_KEY", "VERCEL_AI_GATEWAY_KEY", "VERCEL_TOKEN_PASS_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "openrouter",
        prefixes: &["openrouter/"],
        base_url: OPENROUTER_BASE_URL,
        store_key: Some("openrouter"),
        env_keys: &["OPENROUTER_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "openai",
        prefixes: &["openai/"],
        base_url: OPENAI_BASE_URL,
        store_key: Some("openai"),
        env_keys: &["OPENAI_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "gemini",
        prefixes: &["gemini/", "google/"],
        base_url: GEMINI_BASE_URL,
        store_key: Some("gemini"),
        env_keys: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "deepseek",
        prefixes: &["deepseek/"],
        base_url: DEEPSEEK_BASE_URL,
        store_key: Some("deepseek"),
        env_keys: &["DEEPSEEK_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "moonshot",
        prefixes: &["moonshot/", "kimi/"],
        base_url: MOONSHOT_BASE_URL,
        store_key: Some("moonshot"),
        env_keys: &["MOONSHOT_API_KEY", "KIMI_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "xai",
        prefixes: &["xai/"],
        base_url: XAI_BASE_URL,
        store_key: Some("xai"),
        env_keys: &["XAI_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "groq",
        prefixes: &["groq/"],
        base_url: GROQ_BASE_URL,
        store_key: Some("groq"),
        env_keys: &["GROQ_API_KEY"],
        strip_prefix: true,
        requires_key: true,
    },
    ProviderSpec {
        id: "ollama",
        prefixes: &["ollama/", "local/"],
        base_url: OLLAMA_BASE_URL,
        store_key: None,
        env_keys: &[],
        strip_prefix: true,
        requires_key: false,
    },
    ProviderSpec {
        id: "llama.cpp",
        prefixes: &["llama.cpp/", "llama/", "llamacpp/"],
        base_url: LLAMA_BASE_URL,
        store_key: None,
        env_keys: &[],
        strip_prefix: true,
        requires_key: false,
    },
    ProviderSpec {
        id: "lmstudio",
        prefixes: &["lmstudio/"],
        base_url: LMSTUDIO_BASE_URL,
        store_key: None,
        env_keys: &[],
        strip_prefix: true,
        requires_key: false,
    },
];

const CUSTOM_ENV_KEYS: &[&str] = &["KIRI_NATIVE_API_KEY", "OPENAI_API_KEY"];

const CURATED_PROVIDER_MODELS: &[(&str, &str, &str, &str)] = &[
    ("openrouter", "openrouter/anthropic/claude-sonnet-4", "Claude Sonnet 4 (OpenRouter)", "OpenRouter"),
    ("openrouter", "openrouter/openai/gpt-4.1", "GPT-4.1 (OpenRouter)", "OpenRouter"),
    ("openrouter", "openrouter/google/gemini-2.5-pro", "Gemini 2.5 Pro (OpenRouter)", "OpenRouter"),
    ("openrouter", "openrouter/deepseek/deepseek-chat-v3-0324", "DeepSeek V3 (OpenRouter)", "OpenRouter"),
    ("openai", "openai/gpt-4.1", "GPT-4.1", "OpenAI"),
    ("openai", "openai/gpt-4.1-mini", "GPT-4.1 mini", "OpenAI"),
    ("openai", "openai/o3", "o3", "OpenAI"),
    ("gemini", "gemini/gemini-2.5-pro", "Gemini 2.5 Pro", "Gemini"),
    ("gemini", "gemini/gemini-2.5-flash", "Gemini 2.5 Flash", "Gemini"),
    ("deepseek", "deepseek/deepseek-chat", "DeepSeek Chat", "DeepSeek"),
    ("deepseek", "deepseek/deepseek-reasoner", "DeepSeek Reasoner", "DeepSeek"),
    ("moonshot", "moonshot/kimi-k2-0711-preview", "Kimi K2", "Moonshot"),
    ("xai", "xai/grok-3", "Grok 3", "xAI"),
    ("xai", "xai/grok-3-mini", "Grok 3 Mini", "xAI"),
    ("groq", "groq/llama-3.3-70b-versatile", "Llama 3.3 70B (Groq)", "Groq"),
];

fn lookup_key(store_key: Option<&str>, env_keys: &[&str]) -> Option<Clave> {
    store_key.and_then(almacen::lee).or_else(|| {
        env_keys
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.trim().is_empty()).and_then(|key| Clave::nueva(&key)))
    })
}

fn is_token_pass_slug(model: &str) -> bool {
    let bare = model.strip_prefix("vercel/").unwrap_or(model);
    TOKEN_PASS_MODELS.iter().any(|(id, _)| *id == bare)
}

fn match_provider_prefix(model: &str) -> Option<(&'static ProviderSpec, &'static str)> {
    for spec in PROVIDERS {
        for prefix in spec.prefixes {
            if model.starts_with(prefix) {
                return Some((spec, prefix));
            }
        }
    }
    None
}

fn provider_for_base(base_url: &str) -> Option<&'static ProviderSpec> {
    let address = Direccion::de(base_url).ok()?;
    PROVIDERS.iter().find(|spec| {
        Direccion::de(spec.base_url)
            .ok()
            .is_some_and(|spec_addr| spec_addr.servidor.eq_ignore_ascii_case(&address.servidor) && spec_addr.puerto == address.puerto)
    })
}

pub fn provider_has_key(id: &str) -> bool {
    PROVIDERS
        .iter()
        .find(|spec| spec.id == id)
        .is_some_and(|spec| !spec.requires_key || lookup_key(spec.store_key, spec.env_keys).is_some())
}

pub fn provider_for_model(model: &str) -> Option<&'static ProviderSpec> {
    let trimmed = model.trim();
    if let Some((spec, _)) = match_provider_prefix(trimmed) {
        if spec.id == "deepseek" && lookup_key(spec.store_key, spec.env_keys).is_none() {
            if is_token_pass_slug(trimmed) || vercel_api_key().is_some() {
                return PROVIDERS.iter().find(|entry| entry.id == "vercel");
            }
        }
        return Some(spec);
    }
    PROVIDERS.iter().find(|entry| entry.id == "vercel")
}

/// Curated default models for every remote provider with a configured key.
pub fn curated_provider_models() -> Vec<(&'static str, &'static str, &'static str)> {
    CURATED_PROVIDER_MODELS
        .iter()
        .filter(|(provider, _, _, _)| provider_has_key(provider))
        .map(|(_, id, name, label)| (*id, *name, *label))
        .collect()
}

/// Resolves the API key for a target `base_url`, or returns a clear error naming the provider/env var.
pub fn api_key_for_base(base_url: &str) -> Result<Option<String>, String> {
    let address = Direccion::de(base_url).map_err(|error| format!("invalid endpoint: {}", error.dicho()))?;
    if let Some(spec) = provider_for_base(base_url) {
        if !spec.requires_key {
            return Ok(None);
        }
        return lookup_key(spec.store_key, spec.env_keys)
            .map(|key| Some(key.entera().to_string()))
            .ok_or_else(|| {
                format!(
                    "missing {} API key ({}) in kiri's credential store or environment",
                    spec.id,
                    spec.env_keys.join(" / ")
                )
            });
    }
    if address.es_de_casa() {
        return Ok(None);
    }
    lookup_key(None, CUSTOM_ENV_KEYS)
        .map(|key| Some(key.entera().to_string()))
        .ok_or_else(|| {
            format!(
                "missing API key ({}) for custom endpoint {} in environment",
                CUSTOM_ENV_KEYS.join(" / "),
                address.servidor
            )
        })
}

/// Reconstructs the canonical picker slug for a resolved `ClientConfig`.
pub fn picker_slug(config: &ClientConfig) -> String {
    if let Some(spec) = provider_for_base(&config.base_url) {
        if spec.id == "vercel" {
            return config.model.clone();
        }
        if spec.prefixes.iter().any(|prefix| config.model.starts_with(prefix)) {
            return config.model.clone();
        }
        if let Some(prefix) = spec.prefixes.first() {
            return format!("{prefix}{}", config.model);
        }
    }
    config.model.clone()
}

/// Whether this module is the real repository-planning HTTP client (false only in the standalone MCP helper stub).
#[cfg(test)]
pub const STANDALONE_STUB: bool = false;

#[derive(Debug, Clone, PartialEq)]
pub struct ClientConfig {
    pub base_url: String,
    pub model: String,
    pub effort: Option<String>,
}

impl ClientConfig {
    pub fn for_model(model: impl Into<String>) -> Self {
        let raw = model.into();
        let trimmed = raw.trim();
        if let Some((spec, prefix)) = match_provider_prefix(trimmed) {
            if spec.id == "deepseek" && lookup_key(spec.store_key, spec.env_keys).is_none() {
                if is_token_pass_slug(trimmed) || vercel_api_key().is_some() {
                    let effort = trimmed.starts_with("deepseek/deepseek-v4.1-flash").then(|| "low".into());
                    return Self { base_url: GATEWAY_BASE_URL.into(), model: trimmed.to_string(), effort };
                }
            }
            let wire_model = if spec.strip_prefix {
                trimmed.strip_prefix(prefix).unwrap_or(trimmed).to_string()
            } else {
                trimmed.to_string()
            };
            let effort = (spec.id == "vercel" && wire_model.starts_with("deepseek/deepseek-v4.1-flash"))
                .then(|| "low".into());
            return Self { base_url: spec.base_url.into(), model: wire_model, effort };
        }
        let effort = trimmed.starts_with("deepseek/deepseek-v4.1-flash").then(|| "low".into());
        Self { base_url: GATEWAY_BASE_URL.into(), model: trimmed.to_string(), effort }
    }

    pub fn is_local(&self) -> bool {
        Direccion::de(&self.base_url).is_ok_and(|address| address.es_de_casa())
    }

    pub fn checked_effort(&self) -> Option<&str> {
        let effort = self.effort.as_deref()?;
        supported_efforts(&self.model).contains(&effort).then_some(effort)
    }
}

/// Only models whose provider-reported levels kiri knows are listed here; no generic Medium fallback.
pub fn supported_efforts(model: &str) -> &'static [&'static str] {
    let model = model.strip_prefix("vercel/").unwrap_or(model);
    if model.starts_with("deepseek/deepseek-v4.1-flash") {
        &["none", "low", "high", "max"]
    } else if model == "moonshotai/kimi-k3.1-pro" {
        &["low", "high", "max"]
    } else if model.starts_with("gemini/") || model.starts_with("google/") || model.starts_with("gemini-") {
        &["none", "low", "medium", "high"]
    } else {
        &[]
    }
}

pub fn vercel_api_key() -> Option<String> {
    lookup_key(Some("vercel"), &["AI_GATEWAY_API_KEY", "VERCEL_AI_GATEWAY_KEY", "VERCEL_TOKEN_PASS_KEY"])
        .map(|key| key.entera().to_string())
}

pub fn default_model() -> &'static str {
    TOKEN_PASS_MODELS.first().map(|(id, _)| *id).unwrap_or("deepseek/deepseek-v4.1-flash-1214")
}

/// Exact usage is taken from this request, not estimated from characters.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamResult {
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

impl ToolCall {
    pub fn input(&self) -> Result<Value, String> {
        if self.arguments.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(&self.arguments).map_err(|error| format!("invalid tool arguments: {error}"))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamDelta {
    Text(String),
    Reasoning(String),
}

pub fn request_body(config: &ClientConfig, messages: &[Value], tools: &[Value]) -> Value {
    let mut body = json!({
        "model": config.model,
        "messages": messages,
        "stream": true,
        "stream_options": {"include_usage": true}
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    if let Some(effort) = config.checked_effort() {
        body["reasoning_effort"] = json!(effort);
    }
    body
}

/// Sends one streaming request. `on_delta` is called immediately on each content/reasoning fragment.
pub fn stream(
    config: &ClientConfig,
    body: &Value,
    mut on_delta: impl FnMut(StreamDelta),
    cancel: &Cancel,
) -> Result<StreamResult, String> {
    if cancel.is_stopped() {
        return Err(STOPPED.into());
    }
    let base = Direccion::de(&config.base_url).map_err(|error| format!("invalid endpoint: {}", error.dicho()))?;
    let address = base.con("/chat/completions");
    let mut headers = vec![("Accept", "text/event-stream".to_string())];
    if let Some(key) = api_key_for_base(&config.base_url)? {
        headers.push(("Authorization", format!("Bearer {key}")));
    }
    let payload = body.to_string();
    let mut parser = SseParser::default();
    let mut raw_error = Vec::new();
    let response = stream_http(&address, &headers, &payload, cancel, &mut |bytes| {
        if cancel.is_stopped() {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "stopped by the person"));
        }
        parser.push(bytes, &mut on_delta);
        if raw_error.len() < 32 * 1024 {
            raw_error.extend_from_slice(&bytes[..bytes.len().min(32 * 1024 - raw_error.len())]);
        }
        Ok(())
    });
    if cancel.is_stopped() {
        return Err(STOPPED.into());
    }
    let status = response?;
    if !(200..300).contains(&status) {
        let body = String::from_utf8_lossy(&raw_error);
        let compact = trim::trim_to_text(&body, trim::Budget { max_lines: 8, max_bytes: 1_000 });
        return Err(format!("model returned HTTP {status}: {compact}"));
    }
    parser.finish(&mut on_delta);
    Ok(parser.result())
}

#[cfg(windows)]
fn stream_http(
    address: &Direccion,
    headers: &[(&'static str, String)],
    body: &str,
    cancel: &Cancel,
    on_bytes: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<u16, String> {
    use std::ffi::c_void;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    const COMPRESSION: u32 = 3;
    const RESOLVE_TIMEOUT_MS: i32 = 10_000;
    const CONNECT_TIMEOUT_MS: i32 = 15_000;
    const SEND_TIMEOUT_MS: i32 = 30_000;
    const RECEIVE_TIMEOUT_MS: i32 = 60_000;
    const TOTAL_PATIENCE: Duration = Duration::from_secs(600);

    struct Owned(*mut c_void);

    impl Owned {
        fn new(handle: *mut c_void) -> Result<Self, String> {
            if handle.is_null() { Err(winhttp_failure()) } else { Ok(Self(handle)) }
        }

        fn set(&self, option: u32, value: u32) {
            // SAFETY: the handle is open and the option value is a four-byte integer.
            unsafe { WinHttpSetOption(self.0, option, (&raw const value).cast(), size_of::<u32>() as u32) };
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: owned exclusively by this guard.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn failure() -> String {
        winhttp_failure()
    }

    let agent = wide("kiri");
    let server = wide(address.servidor.trim_matches(['[', ']']));
    let path = wide(&address.ruta);
    let verb = wide("POST");
    let null = std::ptr::null();
    let access = if address.es_de_casa() { WINHTTP_ACCESS_TYPE_NO_PROXY } else { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY };
    // SAFETY: all UTF-16 buffers outlive the handles that reference them.
    let session = Owned::new(unsafe { WinHttpOpen(agent.as_ptr(), access, null, null, 0) })?;
    session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3);
    let timed = unsafe {
        WinHttpSetTimeouts(session.0, RESOLVE_TIMEOUT_MS, CONNECT_TIMEOUT_MS, SEND_TIMEOUT_MS, RECEIVE_TIMEOUT_MS)
    };
    if timed == 0 {
        return Err(failure());
    }
    // SAFETY: the session is open and the server name is null-terminated.
    let connection = Owned::new(unsafe { WinHttpConnect(session.0, server.as_ptr(), address.puerto, 0) })?;
    let secure = if address.cifrada { WINHTTP_FLAG_SECURE } else { 0 };
    // SAFETY: connection and path are valid for the duration of the request.
    let request = unsafe { WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(), null, null, std::ptr::null(), secure) };
    if request.is_null() {
        return Err(failure());
    }
    let _guard = cancel.register_request(request as usize).map_err(|_| STOPPED.to_string())?;
    let set_option = |option: u32, value: u32| {
        // SAFETY: the request handle is kept open by the guard for the whole call.
        unsafe { WinHttpSetOption(request, option, (&raw const value).cast(), size_of::<u32>() as u32) };
    };
    set_option(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER);
    set_option(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION);
    set_option(WINHTTP_OPTION_DECOMPRESSION, COMPRESSION);

    let mut header_text: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    header_text.push_str("Content-Type: application/json\r\n");
    let header_wide = wide(&header_text);
    let body_bytes = body.as_bytes();
    let body_len = u32::try_from(body_bytes.len()).map_err(|_| "request body is too large".to_string())?;
    let header_len = u32::try_from(header_wide.len().saturating_sub(1)).map_err(|_| "request headers are too large".to_string())?;
    // SAFETY: header/body slices outlive the synchronous send call.
    let sent = unsafe {
        WinHttpSendRequest(request, header_wide.as_ptr(), header_len, body_bytes.as_ptr().cast(), body_len, body_len, 0)
    };
    if sent == 0 {
        return Err(failure());
    }
    // SAFETY: request handle is valid and the call is synchronous.
    if unsafe { WinHttpReceiveResponse(request, std::ptr::null_mut()) } == 0 {
        return Err(failure());
    }
    let (mut status, mut status_len) = (0_u32, size_of::<u32>() as u32);
    // SAFETY: status is a four-byte output buffer.
    let queried = unsafe {
        let level = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request, level, null, (&raw mut status).cast(), &raw mut status_len, std::ptr::null_mut())
    };
    if queried == 0 {
        return Err(failure());
    }

    let started = Instant::now();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let mut read = 0_u32;
        // SAFETY: buffer has room for the requested length and read receives the count.
        let ok = unsafe { WinHttpReadData(request, buffer.as_mut_ptr().cast(), buffer.len() as u32, &raw mut read) };
        if ok == 0 {
            return Err(failure());
        }
        if read == 0 {
            return Ok(status as u16);
        }
        if started.elapsed() > TOTAL_PATIENCE {
            return Err(crate::claves::red::Fallo::Tarda.dicho("the model"));
        }
        if cancel.is_stopped() {
            return Err(STOPPED.into());
        }
        on_bytes(&buffer[..read as usize]).map_err(|error| {
            if cancel.is_stopped() { STOPPED.to_string() } else { error.to_string() }
        })?;
    }

    fn winhttp_failure() -> String {
        use crate::claves::red::Fallo;
        // SAFETY: reads the calling thread's last WinHTTP error.
        let failure = match unsafe { GetLastError() } {
            ERROR_WINHTTP_TIMEOUT => Fallo::Tarda,
            ERROR_WINHTTP_SECURE_FAILURE
            | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
            | ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
            | ERROR_WINHTTP_SECURE_CERT_REVOKED
            | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE => Fallo::NoSeFia,
            _ => Fallo::NoLlega,
        };
        failure.dicho("the model")
    }
}

#[cfg(not(windows))]
fn stream_http(
    address: &Direccion,
    headers: &[(&'static str, String)],
    body: &str,
    cancel: &Cancel,
    on_bytes: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<u16, String> {
    use crate::claves::red;
    let request = red::Peticion {
        a: address.clone(),
        cabeceras: headers.to_vec(),
        cuerpo: Some(body.to_string()),
        paciencia: Duration::from_secs(600),
        tope: 64 * 1024 * 1024,
    };
    let response = red::streams(&request, Duration::from_secs(60), |bytes| {
        if cancel.is_stopped() {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "stopped by the person"));
        }
        on_bytes(bytes)
    });
    if cancel.is_stopped() {
        return Err(STOPPED.into());
    }
    response.map(|(status, _)| status).map_err(|error| error.why.dicho("the model"))
}

#[derive(Default)]
struct CallBuilder {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct SseParser {
    buffer: String,
    text: String,
    reasoning: String,
    calls: BTreeMap<usize, CallBuilder>,
    next_index: usize,
    usage: Option<Value>,
}

impl SseParser {
    fn push(&mut self, bytes: &[u8], on_delta: &mut dyn FnMut(StreamDelta)) {
        self.buffer.push_str(&String::from_utf8_lossy(bytes));
        self.buffer = self.buffer.replace("\r\n", "\n").replace('\r', "\n");
        while let Some(end) = self.buffer.find("\n\n") {
            let event = self.buffer[..end].to_string();
            self.buffer = self.buffer[end + 2..].to_string();
            self.event(&event, on_delta);
        }
    }

    fn finish(&mut self, on_delta: &mut dyn FnMut(StreamDelta)) {
        if !self.buffer.trim().is_empty() {
            let event = std::mem::take(&mut self.buffer);
            self.event(&event, on_delta);
        }
    }

    fn event(&mut self, event: &str, on_delta: &mut dyn FnMut(StreamDelta)) {
        let data: Vec<String> = event
            .lines()
            .filter_map(|line| line.strip_prefix("data:").map(|data| data.trim_start().to_string()))
            .collect();
        for data in data {
            if data.trim() == "[DONE]" {
                continue;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(&data) else {
                // A proxy may insert plain-text diagnostics; ignore those instead of inventing deltas.
                continue;
            };
            if chunk["usage"].is_object() {
                self.usage = Some(chunk["usage"].clone());
            }
            for choice in chunk["choices"].as_array().into_iter().flatten() {
                let delta = &choice["delta"];
                if let Some(text) = delta_text(delta.get("content")) {
                    self.text.push_str(&text);
                    on_delta(StreamDelta::Text(text));
                }
                for field in ["reasoning_content", "reasoning", "reasoning_text"] {
                    if let Some(text) = delta.get(field).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                        self.reasoning.push_str(text);
                        on_delta(StreamDelta::Reasoning(text.to_string()));
                    }
                }
                for call in delta["tool_calls"].as_array().into_iter().flatten() {
                    let index = call["index"].as_u64().map(|index| index as usize).unwrap_or_else(|| {
                        let index = self.next_index;
                        self.next_index += 1;
                        index
                    });
                    self.next_index = self.next_index.max(index + 1);
                    let builder = self.calls.entry(index).or_default();
                    if let Some(id) = call["id"].as_str().filter(|id| !id.is_empty()) {
                        builder.id = id.to_string();
                    }
                    if let Some(name) = call["function"]["name"].as_str().filter(|name| !name.is_empty()) {
                        builder.name.push_str(name);
                    }
                    if let Some(arguments) = call["function"]["arguments"].as_str() {
                        builder.arguments.push_str(arguments);
                    }
                }
            }
        }
    }

    fn result(self) -> StreamResult {
        let tool_calls = self
            .calls
            .into_iter()
            .map(|(index, call)| ToolCall {
                id: if call.id.is_empty() { format!("native-call-{index}") } else { call.id },
                name: call.name,
                arguments: call.arguments,
            })
            .collect();
        StreamResult { text: self.text, reasoning: self.reasoning, tool_calls, usage: self.usage }
    }
}

fn delta_text(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Array(parts) => {
            let text: String = parts.iter().filter_map(|part| part["text"].as_str()).collect();
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_sse_keeps_text_reasoning_tools_and_exact_usage() {
        let chunks = [
            json!({"choices":[{"delta":{"content":"hello "}}]}).to_string(),
            json!({"choices":[{"delta":{"reasoning_content":"think"}}]}).to_string(),
            json!({"choices":[{"delta":{"content":"world"}}]}).to_string(),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call-1","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}).to_string(),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"src/a.rs\"}"}}]}}]}).to_string(),
            json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":7,"prompt_tokens_details":{"cached_tokens":40}}}).to_string(),
        ];
        let wire = chunks.iter().map(|chunk| format!("data: {chunk}\n\n")).collect::<String>() + "data: [DONE]\n\n";
        let mut deltas = Vec::new();
        let mut parser = SseParser::default();
        for byte in wire.as_bytes().chunks(3) {
            parser.push(byte, &mut |delta| deltas.push(delta));
        }
        parser.finish(&mut |_| {});
        let result = parser.result();
        assert_eq!(result.text, "hello world");
        assert_eq!(result.reasoning, "think");
        assert_eq!(result.tool_calls.len(), 1);
        assert_eq!(result.tool_calls[0].input().unwrap(), json!({"path": "src/a.rs"}));
        let usage = result.usage.unwrap();
        assert_eq!(usage["prompt_tokens"], 100);
        assert_eq!(usage["completion_tokens"], 7);
        assert_eq!(usage["prompt_tokens_details"]["cached_tokens"], 40);
        let read = crate::motor::cache::from_claude(&usage).unwrap();
        assert_eq!((read.cached, read.fresh), (40, 60));
        assert!(deltas.iter().any(|delta| *delta == StreamDelta::Reasoning("think".into())));
    }

    #[test]
    fn effort_is_never_synthesized_for_an_unsupported_model() {
        let supported = ClientConfig::for_model("moonshotai/kimi-k3.1-pro");
        assert_eq!(supported.checked_effort(), None);
        assert_eq!(ClientConfig { effort: Some("max".into()), ..supported }.checked_effort(), Some("max"));
        let glm = ClientConfig::for_model("z-ai/glm-5.4");
        assert_eq!(ClientConfig { effort: Some("medium".into()), ..glm }.checked_effort(), None);
        let local = ClientConfig::for_model("ollama/ajax-9b");
        assert_eq!((local.model.as_str(), local.base_url.as_str(), local.is_local()), ("ajax-9b", OLLAMA_BASE_URL, true));
    }

    #[test]
    fn provider_registry_routes_models_and_auth_requirements() {
        let cases = [
            ("vercel/moonshotai/kimi-k3.1-pro", GATEWAY_BASE_URL, "moonshotai/kimi-k3.1-pro", false),
            ("openrouter/openai/gpt-4.1", OPENROUTER_BASE_URL, "openai/gpt-4.1", false),
            ("openai/gpt-4.1", OPENAI_BASE_URL, "gpt-4.1", false),
            ("gemini/gemini-2.5-pro", GEMINI_BASE_URL, "gemini-2.5-pro", false),
            ("google/gemini-2.5-flash", GEMINI_BASE_URL, "gemini-2.5-flash", false),
            ("moonshot/kimi-k2", MOONSHOT_BASE_URL, "kimi-k2", false),
            ("kimi/kimi-k2", MOONSHOT_BASE_URL, "kimi-k2", false),
            ("xai/grok-3", XAI_BASE_URL, "grok-3", false),
            ("groq/llama-3.3-70b-versatile", GROQ_BASE_URL, "llama-3.3-70b-versatile", false),
            ("ollama/qwen3:8b", OLLAMA_BASE_URL, "qwen3:8b", true),
            ("local/ajax-9b", OLLAMA_BASE_URL, "ajax-9b", true),
            ("llama.cpp/mistral", LLAMA_BASE_URL, "mistral", true),
            ("lmstudio/llama-3", LMSTUDIO_BASE_URL, "llama-3", true),
        ];
        for (input, base, model, local) in cases {
            let cfg = ClientConfig::for_model(input);
            assert_eq!(cfg.base_url, base, "base_url for {input}");
            assert_eq!(cfg.model, model, "model for {input}");
            assert_eq!(cfg.is_local(), local, "is_local for {input}");
            if local {
                assert_eq!(api_key_for_base(&cfg.base_url).unwrap(), None, "no key for {input}");
            }
        }
        // DeepSeek Token Pass slug defaults to Vercel Gateway when no DeepSeek key is set.
        let ds_tp = ClientConfig::for_model("deepseek/deepseek-v4.1-flash-1214");
        assert_eq!(ds_tp.base_url, GATEWAY_BASE_URL);
        assert_eq!(ds_tp.model, "deepseek/deepseek-v4.1-flash-1214");
        // Non-Token-Pass DeepSeek slug routes to DeepSeek API unless Vercel key forces fallback.
        if !provider_has_key("deepseek") && vercel_api_key().is_none() {
            let ds = ClientConfig::for_model("deepseek/deepseek-chat");
            assert_eq!(ds.base_url, DEEPSEEK_BASE_URL);
            assert_eq!(ds.model, "deepseek-chat");
            let err = api_key_for_base(DEEPSEEK_BASE_URL).unwrap_err();
            assert!(err.contains("deepseek") && err.contains("DEEPSEEK_API_KEY"), "{err}");
        }
        assert_eq!(supported_efforts("gemini/gemini-2.5-pro"), &["none", "low", "medium", "high"]);
        assert_eq!(supported_efforts("gemini-2.5-pro"), &["none", "low", "medium", "high"]);
        let gem = ClientConfig { effort: Some("medium".into()), ..ClientConfig::for_model("gemini/gemini-2.5-pro") };
        assert_eq!(gem.checked_effort(), Some("medium"));
        assert_eq!(picker_slug(&ClientConfig::for_model("ollama/qwen3:8b")), "ollama/qwen3:8b");
        assert_eq!(picker_slug(&ClientConfig::for_model("gemini/gemini-2.5-pro")), "gemini/gemini-2.5-pro");
        assert_eq!(picker_slug(&ClientConfig::for_model("openrouter/openai/gpt-4.1")), "openrouter/openai/gpt-4.1");
        if !provider_has_key("openrouter") {
            let err = api_key_for_base(OPENROUTER_BASE_URL).unwrap_err();
            assert!(err.contains("openrouter") && err.contains("OPENROUTER_API_KEY"), "{err}");
        }
        assert_eq!(api_key_for_base("http://127.0.0.1:19999/v1").unwrap(), None);
        if std::env::var("KIRI_NATIVE_API_KEY").is_err() && std::env::var("OPENAI_API_KEY").is_err() {
            let err = api_key_for_base("https://custom.example.com/v1").unwrap_err();
            assert!(err.contains("KIRI_NATIVE_API_KEY") && err.contains("OPENAI_API_KEY"), "{err}");
        }
    }

    #[test]
    fn real_local_sse_stream_reaches_the_client() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                request.extend_from_slice(&buffer[..read]);
                let complete = String::from_utf8_lossy(&request).split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                    body.len() >= length.unwrap_or(0)
                });
                if complete || read == 0 {
                    break;
                }
            }
            let events = [
                r#"data: {"choices":[{"delta":{"reasoning_content":"plan"}}]}"#,
                r#"data: {"choices":[{"delta":{"content":"native "}}]}"#,
                r#"data: {"choices":[{"delta":{"content":"answer"}}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":5}}}"#,
                "data: [DONE]",
            ];
            let body = format!("{}\n\n", events.join("\n\n"));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let config = ClientConfig { base_url: format!("http://127.0.0.1:{port}/v1"), model: "ajax-9b".into(), effort: None };
        let mut deltas = Vec::new();
        let cancel = Cancel::new();
        let result = stream(
            &config,
            &request_body(&config, &[json!({"role":"user","content":"hi"})], &[]),
            |delta| deltas.push(delta),
            &cancel,
        )
        .unwrap();
        server.join().unwrap();
        assert_eq!(result.text, "native answer");
        assert!(deltas.contains(&StreamDelta::Reasoning("plan".into())));
        assert_eq!(result.usage.unwrap()["completion_tokens"], 3);
    }
}
