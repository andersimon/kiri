//! kiri as the single source of truth for every engine it launches.
//! The crew and provider settings saved in kiri are translated into ephemeral per-session engine
//! configuration (OpenCode config content, Claude/Codex MCP flags, ACP MCP server entries) without
//! touching the user's global home files. The same configuration wires kiri's specialist broker.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::crew::{Crew, Role};
use crate::guardado::{Gusto, Lectura, Memoria};

pub const BROKER_SERVER_NAME: &str = "kiri_crew";
pub const BROKER_CONFIG_ARG: &str = "--config";
pub const OPENCODE_CONFIG_ENV: &str = "OPENCODE_CONFIG_CONTENT";
pub const HARNESS_ENV: &str = "KIRI_HARNESS_CONFIG";
pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
pub const DEFAULT_LLAMA_URL: &str = "http://localhost:8080";

/// One specialist role's resolved model target, passed to the local broker.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleTarget {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
}

/// Ephemeral harness configuration derived from kiri's own saved settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HarnessConfig {
    /// Suffix used by the engine to reach one of kiri's specialist tools.
    pub roles: BTreeMap<String, RoleTarget>,
    /// OpenCode-style subagent slots mapped from kiri's crew roles.
    pub subagents: BTreeMap<String, String>,
    /// OpenCode's small/fast model slot.
    pub small_model: Option<String>,
    pub ollama_url: String,
    pub llama_url: String,
}

impl Default for HarnessConfig {
    fn default() -> Self {
        Self {
            roles: BTreeMap::new(),
            subagents: BTreeMap::new(),
            small_model: None,
            ollama_url: std::env::var("KIRI_OLLAMA_URL").unwrap_or_else(|_| DEFAULT_OLLAMA_URL.to_string()),
            llama_url: std::env::var("KIRI_LLAMA_URL").unwrap_or_else(|_| DEFAULT_LLAMA_URL.to_string()),
        }
    }
}

/// The OpenCode agent slot that a crew role maps to.
pub fn opencode_slot(role: Role) -> &'static str {
    match role {
        Role::Plan => "plan",
        Role::Code => "build",
        Role::Web => "web",
        Role::Scout => "explore",
        Role::Review => "review",
    }
}

impl HarnessConfig {
    /// Builds the harness view from kiri's crew settings. Only real configured slots are emitted.
    pub fn from_crew(crew: &Crew) -> Self {
        let mut config = Self::default();
        for role in Role::ALL {
            let Some(slot) = crew.slots.get(&role) else { continue };
            let Some(model) = slot.modelo.clone().filter(|model| !model.trim().is_empty()) else { continue };
            config.subagents.insert(opencode_slot(role).to_string(), model.clone());
            let effort = crew.shown_effort(role).filter(|effort| !effort.trim().is_empty());
            let provider = slot.clave_de.clone().or_else(|| provider_of(slot));
            config.roles.insert(
                role.name().to_string(),
                RoleTarget { model, effort, provider, base_url: None },
            );
        }
        config.small_model = crew
            .slots
            .get(&Role::Scout)
            .and_then(|slot| slot.modelo.clone())
            .or_else(|| {
                Role::ALL
                    .into_iter()
                    .find_map(|role| crew.slots.get(&role).and_then(|slot| slot.modelo.clone()))
            });
        if config.small_model.is_none() {
            config.small_model = config.subagents.values().next().cloned();
        }
        config
    }

    /// Reads kiri's saved memory and builds the harness view. Falls back to defaults when no
    /// saved file exists or cannot be read.
    pub fn from_saved() -> Self {
        let path = crate::guardado::sitio().join("memoria.json");
        match crate::guardado::lee_json::<Memoria>(&path) {
            Lectura::Bien(memoria) => Self::from_crew(&memoria.crew),
            _ => Self::default(),
        }
    }

    /// JSON handed to the local specialist broker (model names only, never API keys).
    pub fn broker_config_json(&self) -> String {
        json!({
            "roles": self.roles,
            "ollama_url": self.ollama_url,
            "llama_url": self.llama_url,
        })
        .to_string()
    }

    /// The ACP `mcpServers` entry that exposes kiri's specialist tools.
    pub fn acp_server_entry(&self) -> Value {
        json!({
            "name": BROKER_SERVER_NAME,
            "command": broker_program(),
            "args": broker_args(&self.broker_config_json()),
        })
    }

    /// Claude Code's ephemeral `--mcp-config` document.
    pub fn claude_mcp_config(&self) -> Value {
        json!({
            "mcpServers": {
                BROKER_SERVER_NAME: {
                    "command": broker_program(),
                    "args": broker_args(&self.broker_config_json()),
                }
            }
        })
    }

    /// The MCP entry used by OpenCode's config.
    pub fn opencode_mcp_entry(&self) -> Value {
        let mut command = vec![Value::String(broker_program())];
        command.extend(broker_args(&self.broker_config_json()).into_iter().map(Value::String));
        json!({
            "type": "local",
            "command": command,
            "enabled": true,
        })
    }

    /// Merges kiri's harness settings into an existing OpenCode config JSON string.
    /// Existing user settings are preserved, while kiri owns `small_model`, crew subagent slots
    /// and the built-in MCP broker entry.
    pub fn merge_opencode(&self, existing: Option<&str>) -> String {
        let mut root = existing
            .and_then(|said| serde_json::from_str::<Value>(said).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        if let Some(small) = self.small_model.as_ref() {
            root.insert("small_model".into(), Value::String(small.clone()));
        }
        if !self.subagents.is_empty() || root.contains_key("agent") {
            let agent = root.entry("agent").or_insert_with(|| json!({}));
            if let Some(agents) = agent.as_object_mut() {
                for (slot, model) in &self.subagents {
                    let entry = agents.entry(slot.clone()).or_insert_with(|| json!({}));
                    if let Some(fields) = entry.as_object_mut() {
                        fields.insert("model".into(), Value::String(model.clone()));
                    }
                }
            }
        }
        let mcp = root.entry("mcp").or_insert_with(|| json!({}));
        if let Some(servers) = mcp.as_object_mut() {
            servers.insert(BROKER_SERVER_NAME.into(), self.opencode_mcp_entry());
        }
        Value::Object(root).to_string()
    }

    /// Adds the broker entry to an existing ACP MCP server array without duplicating it.
    pub fn merge_acp_servers(&self, existing: Value) -> Value {
        let mut servers: Vec<Value> = existing.as_array().cloned().unwrap_or_default();
        servers.retain(|server| server["name"].as_str() != Some(BROKER_SERVER_NAME));
        servers.push(self.acp_server_entry());
        Value::Array(servers)
    }

    /// Merges the broker server into Codex's thread config object.
    pub fn merge_codex_config(&self, existing: Option<Value>) -> Value {
        let mut root = existing.and_then(|value| value.as_object().cloned()).unwrap_or_default();
        let key = if root.contains_key("mcpServers") { "mcpServers" } else { "mcp_servers" };
        let servers = root.entry(key).or_insert_with(|| json!({}));
        if let Some(servers) = servers.as_object_mut() {
            servers.insert(
                BROKER_SERVER_NAME.into(),
                json!({
                    "command": broker_program(),
                    "args": broker_args(&self.broker_config_json()),
                }),
            );
        }
        Value::Object(root)
    }

    /// Appends ephemeral engine flags for the specialist broker where the engine accepts them.
    pub fn augment_args(&self, program: &Path, args: &mut Vec<String>) {
        if !program_is(program, "claude") {
            return;
        }
        let already_there = args.iter().any(|arg| arg.contains(BROKER_SERVER_NAME));
        if already_there {
            return;
        }
        args.push("--mcp-config".into());
        args.push(self.claude_mcp_config().to_string());
    }
}

fn provider_of(slot: &Gusto) -> Option<String> {
    Some(format!("{:?}", slot.ia).to_lowercase())
}

fn is_executable(program: &Path, name: &str) -> bool {
    let stem = program.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_lowercase();
    let full = program.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_lowercase();
    stem == name || full == format!("{name}.cmd") || full == format!("{name}.ps1") || stem.starts_with(name)
}

/// Whether a spawned program looks like the given engine.
pub fn program_is(program: &Path, engine: &str) -> bool {
    match engine {
        "opencode" => is_executable(program, "opencode"),
        "claude" => is_executable(program, "claude"),
        "codex" => is_executable(program, "codex"),
        "gemini" => is_executable(program, "gemini"),
        _ => false,
    }
}

/// The executable that serves kiri's specialist MCP bridge.
pub fn broker_program() -> String {
    if let Some(overridden) = std::env::var_os("KIRI_CREW_BROKER").filter(|value| !value.is_empty()) {
        return PathBuf::from(overridden).to_string_lossy().into_owned();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in ["kiri-crew-broker.exe", "kiri-crew-broker"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    "kiri-crew-broker".to_string()
}

pub fn broker_args(config_json: &str) -> Vec<String> {
    vec![BROKER_CONFIG_ARG.to_string(), config_json.to_string()]
}

impl HarnessConfig {
    /// Applies ephemeral environment configuration for an engine that reads config from its environment.
    /// OpenCode gets merged `OPENCODE_CONFIG_CONTENT`; every engine also sees a diagnostic harness variable.
    pub fn apply_env(
        &self,
        orden: &mut std::process::Command,
        program: &Path,
        existing_env: &[(&'static str, &'static str)],
    ) {
        let existing: Option<String> = existing_env
            .iter()
            .find(|(name, _)| *name == OPENCODE_CONFIG_ENV)
            .map(|(_, value)| (*value).to_string())
            .or_else(|| std::env::var(OPENCODE_CONFIG_ENV).ok());
        orden.env(HARNESS_ENV, self.broker_config_json());
        if let Some(rtk) = crate::motor::trim::rtk_on_path() {
            orden.env("KIRI_RTK", rtk);
        }
        if program_is(program, "opencode") {
            orden.env(OPENCODE_CONFIG_ENV, self.merge_opencode(existing.as_deref()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crew_fixture() -> Crew {
        let mut crew = Crew::default();
        crew.slots.insert(
            Role::Scout,
            Gusto {
                ia: crate::ias::Ia::OpenCode,
                modelo: Some("deepseek/deepseek-v4.1-flash".into()),
                esfuerzo: Some("high".into()),
                clave_de: Some("vercel".into()),
            },
        );
        crew.slots.insert(
            Role::Review,
            Gusto {
                ia: crate::ias::Ia::OpenCode,
                modelo: Some("ollama/qwen3-coder".into()),
                esfuerzo: Some("low".into()),
                clave_de: None,
            },
        );
        crew
    }

    #[test]
    fn harness_maps_crew_slots_and_small_model() {
        let config = HarnessConfig::from_crew(&crew_fixture());
        assert_eq!(config.small_model.as_deref(), Some("deepseek/deepseek-v4.1-flash"));
        assert_eq!(config.subagents.get("explore").map(String::as_str), Some("deepseek/deepseek-v4.1-flash"));
        assert_eq!(config.subagents.get("review").map(String::as_str), Some("ollama/qwen3-coder"));
        assert_eq!(config.subagents.get("plan"), None);
        let scout = &config.roles["scout"];
        assert_eq!(scout.effort.as_deref(), Some("high"));
        assert_eq!(scout.provider.as_deref(), Some("vercel"));
        assert_eq!(config.roles["review"].provider.as_deref(), Some("opencode"));
    }

    #[test]
    fn opencode_config_merges_without_clobbering_existing_settings() {
        let config = HarnessConfig::from_crew(&crew_fixture());
        let existing = r#"{"model":"a/b","agent":{"review":{"prompt":"x"}},"watcher":{"ignore":[".git"]}}"#;
        let merged: Value = serde_json::from_str(&config.merge_opencode(Some(existing))).unwrap();
        assert_eq!(merged["model"], "a/b");
        assert_eq!(merged["watcher"]["ignore"][0], ".git");
        assert_eq!(merged["agent"]["review"]["prompt"], "x");
        assert_eq!(merged["agent"]["review"]["model"], "ollama/qwen3-coder");
        assert_eq!(merged["agent"]["explore"]["model"], "deepseek/deepseek-v4.1-flash");
        assert_eq!(merged["small_model"], "deepseek/deepseek-v4.1-flash");
        assert_eq!(merged["mcp"][BROKER_SERVER_NAME]["type"], "local");
        // Invalid existing content still yields a valid harness config.
        assert!(serde_json::from_str::<Value>(&config.merge_opencode(Some("not json"))).is_ok());
    }

    #[test]
    fn acp_and_codex_entries_are_merged_and_deduplicated() {
        let config = HarnessConfig::from_crew(&crew_fixture());
        let existing = json!([{"name":"memory","command":"kiri.exe","args":["--memory"]}]);
        let servers = config.merge_acp_servers(existing);
        let list = servers.as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|server| server["name"] == "memory"));
        assert_eq!(list.iter().filter(|server| server["name"] == BROKER_SERVER_NAME).count(), 1);
        // Merging twice never duplicates.
        let again = config.merge_acp_servers(servers);
        assert_eq!(again.as_array().unwrap().len(), 2);
        let codex = config.merge_codex_config(Some(json!({"mcp_servers":{"memory":{"command":"kiri.exe"}}})));
        assert!(codex["mcp_servers"]["memory"].is_object());
        assert!(codex["mcp_servers"][BROKER_SERVER_NAME]["args"][0] == BROKER_CONFIG_ARG);
        let from_empty = config.merge_codex_config(None);
        assert!(from_empty["mcp_servers"][BROKER_SERVER_NAME].is_object());
    }

    #[test]
    fn claude_gets_ephemeral_mcp_config_only_once() {
        let config = HarnessConfig::from_crew(&crew_fixture());
        let mut args = vec!["-p".to_string()];
        config.augment_args(Path::new("claude.exe"), &mut args);
        assert!(args.windows(2).any(|pair| pair[0] == "--mcp-config" && pair[1].contains(BROKER_SERVER_NAME)));
        let count = args.len();
        config.augment_args(Path::new("claude.exe"), &mut args);
        assert_eq!(args.len(), count);
        let mut codex_args = vec!["app-server".to_string()];
        config.augment_args(Path::new("codex.exe"), &mut codex_args);
        assert_eq!(codex_args, ["app-server"]);
    }

    #[test]
    fn engine_detection_matches_program_stems_only() {
        assert!(program_is(Path::new(r"C:\x\opencode.exe"), "opencode"));
        assert!(program_is(Path::new(r"C:\x\claude.cmd"), "claude"));
        assert!(program_is(Path::new(r"C:\x\codex.exe"), "codex"));
        assert!(!program_is(Path::new(r"C:\x\notcodex.exe"), "codex"));
    }
}
