//! Kiri Agent: a pure-Rust, zero-Node.js coding engine. It uses the direct client, the fixed five-tool
//! schema, the same specialist broker as chat modes (in process), and kiri's ordinary permission/events.

pub mod cancel;
pub mod client;
pub mod prompt;
pub mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use smol::channel::{Receiver, Sender};

use crate::claves::TOKEN_PASS_MODELS;
use crate::crew::broker;
use crate::ias::{self, Habla, Ia};
use crate::motor::acp::Acp;
use crate::motor::claude::{self, Claude};
use crate::motor::codex::Codex;
use crate::motor::{
    Arranque, Capacidades, ClaseOpcion, ClasePermiso, DeSiempre, Lengua, Modelo, Motor, OpcionPermiso, Orden, Permiso,
    Respuesta, Suceso,
};
use cancel::Cancel;
use client::{ClientConfig, StreamDelta};
use tools::{NativeTools, ToolOutput};

pub const ENGINE_ID: &str = "kiri-agent";
pub const ENGINE_NAME: &str = "Kiri Agent";
const MAX_REQUESTS_PER_TURN: usize = 250;
const MAX_CONSECUTIVE_READS: usize = 4;

/// Decides whether a user turn is a real coding request worth planning before acting.
fn substantive_coding_turn(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.chars().count() < 24 {
        return false;
    }
    let single_line = !trimmed.contains('\n');
    if single_line && trimmed.ends_with('?') && trimmed.split_whitespace().count() <= 12 {
        return false;
    }
    true
}

/// Everything a native engine needs. `broker` is constructed from kiri settings, not from an external process.
#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub root: PathBuf,
    pub client: ClientConfig,
    pub specialists: broker::BrokerConfig,
}

impl AgentConfig {
    /// Builds a native configuration for a model slug, defaulting to Vercel Token Pass or local loads.
    pub fn for_model(root: impl Into<PathBuf>, model: &str) -> Self {
        let root = root.into();
        broker::set_cli_adapter(run_cli_specialist);
        let specialists_json = crate::motor::harness::HarnessConfig::from_saved().broker_config_json();
        let mut specialists: broker::BrokerConfig = serde_json::from_str(&specialists_json).unwrap_or_default();
        specialists.project_root = Some(root.clone());
        Self { root, client: ClientConfig::for_model(model), specialists }
    }
}

const CLI_SPECIALIST_PATIENCE: Duration = Duration::from_secs(180);

fn crew_role(role: &str) -> crate::crew::Role {
    match role {
        "code" => crate::crew::Role::Code,
        "web" => crate::crew::Role::Web,
        "scout" => crate::crew::Role::Scout,
        "review" => crate::crew::Role::Review,
        _ => crate::crew::Role::Plan,
    }
}

/// Decides how this non-interactive read-only specialist run answers one permission card.
fn read_only_answer(role: &str, permit: &Permiso) -> Respuesta {
    let role = crew_role(role);
    let port = std::env::var("KIRI_PORT").ok().and_then(|port| port.trim().parse().ok());
    let refused = match permit.clase {
        ClasePermiso::Accion => crate::crew::guard::judge(
            role,
            crate::crew::Profile::General,
            port,
            &permit.herramienta,
            &permit.entrada,
        )
        .map(|no| no.sentence(role)),
        _ => Some("This specialist run is non-interactive and read-only.".into()),
    };
    if let Some(why) = refused {
        return Respuesta::Refused(why);
    }
    permit
        .opciones
        .iter()
        .find(|option| matches!(option.clase, ClaseOpcion::Permitir | ClaseOpcion::PermitirSiempre))
        .map(|option| Respuesta::Opcion(option.id.clone()))
        .unwrap_or_else(|| Respuesta::Refused("This specialist run cannot grant that permission.".into()))
}

fn cli_ia(engine: broker::CliEngine) -> Ia {
    match engine {
        broker::CliEngine::Claude => Ia::Claude,
        broker::CliEngine::Codex => Ia::Codex,
        broker::CliEngine::Antigravity => Ia::Antigravity,
        broker::CliEngine::OpenCode => Ia::OpenCode,
        broker::CliEngine::Copilot => Ia::Copilot,
        broker::CliEngine::Grok => Ia::Grok,
        broker::CliEngine::Gemini => Ia::Gemini,
    }
}

/// The model slug forwarded to a CLI engine, dropping a leading provider prefix that names an engine.
fn cli_model(target: &broker::RoleTarget) -> Option<String> {
    let raw = target.model.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((prefix, rest)) = raw.split_once('/')
        && !rest.is_empty()
        && !rest.starts_with('/')
    {
        let lower = prefix.to_lowercase();
        let engine_names = [
            "claude", "claude-code", "codex", "antigravity", "agy", "opencode", "copilot", "grok", "gemini",
            "google-antigravity", "github-copilot",
        ];
        if engine_names.contains(&lower.as_str()) {
            return Some(rest.to_string());
        }
    }
    Some(raw.to_string())
}

fn finish_cli_text(text: String) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Err("CLI specialist returned no answer".into())
    } else {
        Ok(trimmed.to_string())
    }
}

/// Builds the fresh-session arguments and language adapter for one CLI specialist run.
fn cli_session(ia: Ia, folder: &str, model: Option<&str>, effort: Option<&str>) -> Result<(Vec<String>, Box<dyn Lengua>), String> {
    match ia.ficha().habla {
        Habla::Claude => {
            let chosen = model.is_some() || effort.is_some();
            let args = claude::argumentos(None, model, effort, "default");
            Ok((args, Box::new(Claude::nueva(chosen).in_mode("default"))))
        }
        Habla::Codex => Ok((
            vec!["app-server".into()],
            Box::new(Codex::nueva(folder, None, model.map(Into::into), "default")),
        )),
        Habla::Comun(extra) => Ok((
            extra.iter().map(|arg| (*arg).to_string()).collect(),
            Box::new(Acp::nueva(folder, None)),
        )),
        Habla::Native | Habla::SoloTerminal => {
            Err(format!("CLI specialist `{}` has no single-turn adapter", ia.nombre()))
        }
    }
}

/// Orders carrying the assigned model and effort for engines that take them over the wire.
fn cli_orders(ia: Ia, model: Option<&str>, effort: Option<&str>) -> Vec<Orden> {
    if ia == Ia::Claude {
        return vec![];
    }
    let mut orders = Vec::new();
    if let Some(model) = model {
        orders.push(Orden::Modelo(model.to_string()));
    }
    if let Some(effort) = effort {
        orders.push(Orden::Esfuerzo(effort.to_string()));
    }
    orders
}

/// Consumes one CLI specialist turn's events: concatenates streamed text, answers permission cards
/// with the read-only policy, and propagates turn/close errors. Bounded by `patience`.
fn collect_cli_turn(
    events: &Receiver<Suceso>,
    role: &str,
    patience: Duration,
    answer: &mut dyn FnMut(&Permiso, Respuesta),
) -> Result<String, String> {
    let deadline = Instant::now() + patience;
    let mut text = String::new();
    loop {
        while let Ok(event) = events.try_recv() {
            match event {
                Suceso::Texto(chunk) => text.push_str(&chunk),
                Suceso::Permiso(permit) => {
                    let respuesta = read_only_answer(role, &permit);
                    answer(&permit, respuesta);
                }
                Suceso::FinTurno { error: Some(error) } => return Err(error),
                Suceso::FinTurno { error: None } => return finish_cli_text(std::mem::take(&mut text)),
                Suceso::Cerrado(Some(error)) => return Err(error),
                Suceso::Cerrado(None) => return finish_cli_text(std::mem::take(&mut text)),
                _ => {}
            }
        }
        if Instant::now() >= deadline {
            return Err("CLI specialist timed out".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Runs one specialist turn through kiri's existing CLI engine adapters: a fresh session, the
/// assigned model and effort, automatic read-only permission answers, bounded waiting and process
/// cleanup on drop. Streamed `Suceso::Texto` fragments are concatenated; turn/close errors propagate.
fn run_cli_specialist(
    role: &str,
    engine: broker::CliEngine,
    target: &broker::RoleTarget,
    prompt: &str,
    root: &Path,
) -> Result<String, String> {
    let ia = cli_ia(engine);
    let Some(found) = ias::busca(ia, &ias::sitios()) else {
        return Err(format!("CLI specialist `{}` is not installed", ia.nombre()));
    };
    let folder = root.to_string_lossy().into_owned();
    let model = cli_model(target);
    let effort = target.effort.as_deref().map(str::trim).filter(|effort| !effort.is_empty());
    let (arguments, lengua) = cli_session(ia, &folder, model.as_deref(), effort)?;
    let arranque = Arranque {
        programa: found.programa,
        argumentos: arguments,
        entorno: vec![],
        paga: Default::default(),
        carpeta: root.to_path_buf(),
        account_dir: None,
    };
    let (motor, events) =
        Motor::arranca(&arranque, lengua).map_err(|error| format!("could not start {}: {error}", ia.nombre()))?;
    // ACP queues model/effort/message until the session opens; Codex holds them until its thread opens.
    for order in cli_orders(ia, model.as_deref(), effort) {
        motor.dice(order);
    }
    motor.dice(Orden::Mensaje { texto: prompt.to_string(), imagenes: vec![] });
    collect_cli_turn(&events, role, CLI_SPECIALIST_PATIENCE, &mut |permit, respuesta| {
        motor.dice(Orden::Responder { permiso: permit.clone(), respuesta });
    })
}

/// Whether a model should default to Kiri Agent rather than the optional external OpenCode adapter.
pub fn is_native_default_model(model: &str) -> bool {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return false;
    }
    let bare = trimmed.strip_prefix("vercel/").unwrap_or(trimmed);
    if TOKEN_PASS_MODELS.iter().any(|(id, _)| *id == bare) || matches!(bare, "z-ai/glm-5.4" | "zai/glm-5.4") {
        return true;
    }
    trimmed
        .split_once('/')
        .is_some_and(|(prefix, rest)| !prefix.trim().is_empty() && !rest.trim().is_empty() && !rest.starts_with('/'))
}

/// The models the native engine presents to kiri's model picker. Token Pass slugs speak directly
/// to the gateway; curated provider models appear when their key is configured; local Ollama
/// models run on the same machine. No OpenCode adapter is used.
pub fn models() -> Vec<Modelo> {
    let mut list: Vec<Modelo> = TOKEN_PASS_MODELS
        .iter()
        .map(|(id, name)| Modelo {
            valor: (*id).into(),
            nombre: (*name).into(),
            detalle: "Kiri Agent · direct HTTP/SSE".into(),
            esfuerzos: client::supported_efforts(id).iter().map(|level| (*level).into()).collect(),
            antiguo: false,
            sin_abrir: false,
        })
        .collect();
    for (id, name, provider_label) in client::curated_provider_models() {
        if list.iter().any(|entry| entry.valor == id) {
            continue;
        }
        list.push(Modelo {
            valor: id.into(),
            nombre: name.into(),
            detalle: format!("Kiri Agent · {provider_label}"),
            esfuerzos: client::supported_efforts(id).iter().map(|level| (*level).into()).collect(),
            antiguo: false,
            sin_abrir: false,
        });
    }
    list
}

fn ensure_model_in_caps(caps: &mut Capacidades, slug: &str) {
    let trimmed = slug.trim();
    if trimmed.is_empty() || caps.modelos.iter().any(|entry| entry.valor == trimmed) {
        return;
    }
    let display = trimmed.split_once('/').map_or(trimmed, |(_, rest)| rest);
    caps.modelos.push(Modelo {
        valor: trimmed.into(),
        nombre: display.into(),
        detalle: "Kiri Agent · direct HTTP/SSE".into(),
        esfuerzos: client::supported_efforts(trimmed).iter().map(|level| (*level).into()).collect(),
        antiguo: false,
        sin_abrir: false,
    });
}

fn checked_effort_for<'a>(picker_model: &str, effort: Option<&'a str>) -> Option<&'a str> {
    let effort = effort?;
    client::supported_efforts(picker_model).contains(&effort).then_some(effort)
}

/// Applies `Command::Model` semantics: rebuilds `client` for the new provider/endpoint, keeps the
/// prior effort only if supported by the new model, and returns the exact full picker slug.
fn switch_model(client: &mut ClientConfig, picker_model: &mut String, requested: &str) {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        return;
    }
    let previous_effort = client.effort.clone();
    let mut next = ClientConfig::for_model(trimmed);
    next.effort = previous_effort
        .filter(|prev| client::supported_efforts(trimmed).contains(&prev.as_str()))
        .or(next.effort);
    *picker_model = trimmed.to_string();
    *client = next;
}

/// Local Ollama models discovered by kiri, presented as Kiri Agent's own local models.
pub fn local_models(names: &[String]) -> Vec<Modelo> {
    names
        .iter()
        .filter(|name| !name.trim().is_empty())
        .map(|name| Modelo {
            valor: format!("ollama/{name}"),
            nombre: name.clone(),
            detalle: "Kiri Agent · local Ollama".into(),
            esfuerzos: client::supported_efforts(name).iter().map(|level| (*level).into()).collect(),
            antiguo: false,
            sin_abrir: false,
        })
        .collect()
}

pub fn capabilities_with_local(local: &[String]) -> Capacidades {
    let mut list = models();
    list.extend(local_models(local));
    Capacidades {
        modelos: list,
        de_siempre: Some(DeSiempre {
            modelo: client::default_model().into(),
            esfuerzo: ClientConfig::for_model(client::default_model()).effort,
        }),
        ..Default::default()
    }
}

pub fn capabilities() -> Capacidades {
    capabilities_with_local(&[])
}

#[derive(Default)]
struct Answers {
    values: Mutex<HashMap<String, Respuesta>>,
    wakes: Condvar,
}

/// Handle for one in-process native agent. It uses the same `Orden`/`Suceso` boundary as every engine.
pub struct KiriAgent {
    commands: mpsc::Sender<Command>,
    answers: Arc<Answers>,
    cancel: Arc<Cancel>,
    session: String,
}

pub enum Command {
    Prompt(String),
    Model(String),
    Effort(Option<String>),
    Mode(String),
}

impl KiriAgent {
    /// Starts the Rust worker and returns its shared event stream. Nothing is launched on PATH.
    pub fn start(config: AgentConfig) -> (Self, Receiver<Suceso>) {
        let (commands, pending) = mpsc::channel();
        let (events, heard) = smol::channel::unbounded();
        let cancel = Arc::new(Cancel::new());
        let answers = Arc::new(Answers::default());
        let session = uuid::Uuid::new_v4().to_string();
        let handle = Self { commands, answers: answers.clone(), cancel: cancel.clone(), session: session.clone() };
        thread::Builder::new()
            .name("kiri-native-agent".into())
            .spawn(move || worker(config, pending, events, answers, cancel, session))
            .expect("native agent worker can start");
        (handle, heard)
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn dice(&self, order: Orden) {
        match order {
            Orden::Mensaje { texto, .. } | Orden::AMitad { texto, .. } => {
                self.commands.send(Command::Prompt(texto)).ok();
            }
            Orden::Modelo(model) => {
                self.commands.send(Command::Model(model)).ok();
            }
            Orden::Esfuerzo(effort) => {
                self.commands.send(Command::Effort((!effort.is_empty()).then_some(effort))).ok();
            }
            Orden::Modo(mode) => {
                self.commands.send(Command::Mode(mode)).ok();
            }
            Orden::Responder { permiso, respuesta } => {
                let mut answers = self.answers.values.lock().unwrap_or_else(|broken| broken.into_inner());
                answers.insert(permiso.id, respuesta);
                drop(answers);
                self.answers.wakes.notify_all();
            }
            Orden::Interrumpir | Orden::Retira(_) => self.interrupt(),
            _ => {}
        }
    }

    pub fn interrupt(&self) {
        self.cancel.stop();
        self.answers.wakes.notify_all();
    }
}

impl Drop for KiriAgent {
    fn drop(&mut self) {
        self.interrupt();
    }
}

struct GrillState {
    topic: String,
    questions: String,
}

#[derive(Debug, Clone, Default)]
struct TurnOutcome {
    edited: bool,
    verified_after_last_edit: bool,
    last_verify_output: Option<String>,
}

fn capture_worktree_diff(root: &Path) -> String {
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

fn plan_has_verify_line(spec: Option<&str>) -> bool {
    let Some(spec) = spec else { return false };
    let mut saw_header = false;
    for line in spec.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Verification & Build:") {
            if !rest.trim().is_empty() {
                return true;
            }
            saw_header = true;
        } else if saw_header {
            if !trimmed.is_empty() {
                return true;
            }
        }
    }
    false
}

fn is_accept_defaults(text: &str) -> bool {
    matches!(text.trim().to_ascii_lowercase().as_str(), "go" | "ok" | "defaults" | "proceed")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecStatus {
    Pending,
    Done,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SpecTask {
    title: String,
    status: SpecStatus,
    body: String,
}

/// Splits a `.kiri/spec.md` file on `## ` task headings, preserving any preamble before the first `## `.
fn parse_spec_tasks(md: &str) -> Vec<SpecTask> {
    let mut tasks = Vec::new();
    let mut current_title: Option<String> = None;
    let mut current_status = SpecStatus::Pending;
    let mut current_lines: Vec<&str> = Vec::new();

    let flush = |tasks: &mut Vec<SpecTask>,
                 title: &mut Option<String>,
                 status: SpecStatus,
                 lines: &mut Vec<&str>| {
        if let Some(title) = title.take() {
            tasks.push(SpecTask {
                title,
                status,
                body: lines.join("\n").trim().to_string(),
            });
            lines.clear();
        }
    };

    for line in md.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            flush(&mut tasks, &mut current_title, current_status, &mut current_lines);
            let h = heading.trim();
            if let Some(rest) = h.strip_prefix("[x]").or_else(|| h.strip_prefix("[X]")) {
                current_status = SpecStatus::Done;
                current_title = Some(rest.trim().to_string());
            } else if let Some(rest) = h.strip_prefix("[!]") {
                current_status = SpecStatus::Blocked;
                current_title = Some(rest.trim().to_string());
            } else {
                current_status = SpecStatus::Pending;
                current_title = Some(h.to_string());
            }
            current_lines.push(line);
        } else if current_title.is_some() {
            current_lines.push(line);
        }
    }
    flush(&mut tasks, &mut current_title, current_status, &mut current_lines);
    tasks
}

/// Rewrites the `task_index`-th `## ` heading in `path` with `marker` (e.g. `"[x]"` or `"[!]"`) atomically.
fn mark_spec_task(path: &Path, task_index: usize, marker: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path)?;
    let mut seen = 0usize;
    let mut out = Vec::new();
    let mut replaced = false;
    for line in text.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            if seen == task_index {
                let mut clean = heading.trim();
                for prefix in ["[x]", "[X]", "[!]"] {
                    if let Some(rest) = clean.strip_prefix(prefix) {
                        clean = rest.trim();
                        break;
                    }
                }
                out.push(format!("## {marker} {clean}"));
                replaced = true;
            } else {
                out.push(line.to_string());
            }
            seen += 1;
        } else {
            out.push(line.to_string());
        }
    }
    if !replaced {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "task heading not found"));
    }
    let mut rebuilt = out.join("\n");
    if text.ends_with('\n') {
        rebuilt.push('\n');
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, rebuilt.as_bytes())?;
    std::fs::rename(&tmp, path)
}

fn parse_run_minutes(arg: &str) -> u64 {
    arg.trim().parse::<u64>().unwrap_or(60).clamp(5, 180)
}

fn short_task_title(title: &str) -> String {
    let cleaned = title.trim();
    let clipped: String = cleaned.chars().take(60).collect();
    if clipped.is_empty() { "spec task".into() } else { clipped }
}

fn commit_task_changes(root: &Path, title: &str) -> Option<String> {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    if String::from_utf8_lossy(&status.stdout).trim().is_empty() {
        return None;
    }
    let added = std::process::Command::new("git")
        .current_dir(root)
        .args(["add", "-A", "--", ".", ":!.kiri", ":!*.exe", ":!*.old*"])
        .output()
        .ok()
        .is_some_and(|o| o.status.success());
    if !added {
        return None;
    }
    let staged = std::process::Command::new("git")
        .current_dir(root)
        .args(["diff", "--cached", "--quiet"])
        .status()
        .ok()?;
    if staged.success() {
        return None;
    }
    let message = format!("kiri: {}", short_task_title(title));
    let committed = std::process::Command::new("git")
        .current_dir(root)
        .args(["commit", "-m", &message])
        .output()
        .ok()
        .is_some_and(|o| o.status.success());
    if !committed {
        return None;
    }
    std::process::Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn escalation_client(specialists: &broker::BrokerConfig, code_model: &str) -> Option<(&'static str, ClientConfig)> {
    fn bare(m: &str) -> &str {
        m.strip_prefix("vercel/").unwrap_or(m).trim()
    }
    let code_bare = bare(code_model);
    for role in ["escalate", "plan"] {
        if let Some(target) = specialists.roles.get(role).filter(|t| !t.model.trim().is_empty()) {
            if let Some(cfg) = broker::client_for_target(specialists, target) {
                if bare(&cfg.model) != code_bare {
                    return Some((role, cfg));
                }
            }
        }
    }
    None
}

fn format_spec_status(tasks: &[SpecTask]) -> String {
    let mut out = Vec::new();
    for (i, task) in tasks.iter().enumerate() {
        let label = match task.status {
            SpecStatus::Done => "[x]",
            SpecStatus::Blocked => "[!]",
            SpecStatus::Pending => "[ ]",
        };
        out.push(format!("{}. {label} {}", i + 1, task.title));
    }
    out.join("\n")
}

#[allow(clippy::too_many_arguments)]
fn run_spec_queue(
    client: &mut ClientConfig,
    tools: &NativeTools,
    tools_schema: &[Value],
    events: &Sender<Suceso>,
    answers: &Arc<Answers>,
    cancel: &Arc<Cancel>,
    mode: PermissionMode,
    specialists: &broker::BrokerConfig,
    root: &Path,
    spec_path: &Path,
    budget_minutes: u64,
) {
    let emit = |event| events.send_blocking(event).is_ok();
    let raw = match std::fs::read_to_string(spec_path) {
        Ok(text) => text,
        Err(error) => {
            emit(Suceso::FinTurno { error: Some(format!("Cannot read {}: {error}", spec_path.display())) });
            return;
        }
    };
    let tasks = parse_spec_tasks(&raw);
    if tasks.is_empty() {
        emit(Suceso::Texto("No tasks found in .kiri/spec.md.\n".into()));
        emit(Suceso::FinTexto);
        emit(Suceso::FinTurno { error: None });
        return;
    }
    let total = tasks.len();
    let started = Instant::now();
    let budget = Duration::from_secs(budget_minutes * 60);
    let rules = std::fs::read_to_string(root.join("AGENTS.md"))
        .ok()
        .map(|s| s.trim().chars().take(2_500).collect::<String>())
        .filter(|s| !s.is_empty());
    let has_reviewer = specialists.roles.get("review").is_some_and(|t| !t.model.trim().is_empty());

    let mut completed: Vec<String> = Vec::new();
    let mut done_count = 0usize;
    let mut blocked_count = 0usize;
    let mut consecutive_failures = 0usize;

    for (idx, task) in tasks.iter().enumerate() {
        if task.status == SpecStatus::Done {
            completed.push(format!("- {}", task.title));
            continue;
        }
        if task.status != SpecStatus::Pending {
            continue;
        }
        if cancel.is_stopped() || started.elapsed() >= budget {
            break;
        }
        emit(Suceso::Texto(format!("Starting task {}/{total}: {}\n", idx + 1, task.title)));
        emit(Suceso::FinTexto);

        let mut user_msg = String::new();
        if let Some(rules_text) = &rules {
            user_msg.push_str(&format!("<project_rules>\n{rules_text}\n</project_rules>\n\n"));
        }
        if !completed.is_empty() {
            user_msg.push_str(&format!("<completed_tasks>\n{}\n</completed_tasks>\n\n", completed.join("\n")));
        }
        user_msg.push_str(&format!("<kiri_plan>\n{}\n</kiri_plan>\n\nExecute this task, verify, and stop.", task.body));

        let mut task_history = vec![
            json!({"role": "system", "content": prompt::system_prompt()}),
            json!({"role": "user", "content": user_msg}),
        ];

        let mut task_err: Option<String> = None;
        let mut outcome = match run_turn(
            client,
            tools,
            &mut task_history,
            tools_schema,
            events,
            answers,
            cancel,
            mode,
            specialists,
            true,
            45,
        ) {
            Ok(outcome) => outcome,
            Err(error) => {
                task_err = Some(error);
                TurnOutcome::default()
            }
        };

        if task_err.is_none()
            && outcome.edited
            && !outcome.verified_after_last_edit
            && plan_has_verify_line(Some(&task.body))
            && !cancel.is_stopped()
        {
            task_history.push(json!({
                "role": "user",
                "content": "Run the Verification & Build check from <kiri_plan> before finishing."
            }));
            match run_turn(
                client,
                tools,
                &mut task_history,
                tools_schema,
                events,
                answers,
                cancel,
                mode,
                specialists,
                true,
                10,
            ) {
                Ok(v) => {
                    outcome.edited |= v.edited;
                    if v.verified_after_last_edit {
                        outcome.verified_after_last_edit = true;
                        outcome.last_verify_output = v.last_verify_output;
                    }
                }
                Err(error) => task_err = Some(error),
            }
        }

        let mut passed = task_err.is_none();
        let mut fail_reason = task_err.clone().unwrap_or_default();

        if passed && has_reviewer && !cancel.is_stopped() {
            let mut review_passed = false;
            for fix_round in 0..=2 {
                let diff = capture_worktree_diff(root);
                if diff.trim().is_empty() {
                    review_passed = true;
                    break;
                }
                emit(Suceso::Texto("Blind reviewing with @review...\n".into()));
                emit(Suceso::FinTexto);
                match broker::blind_review_turn(
                    specialists,
                    &task.title,
                    Some(&task.body),
                    &diff,
                    outcome.last_verify_output.as_deref(),
                    root,
                    cancel,
                ) {
                    Ok(verdict) if verdict.passed => {
                        review_passed = true;
                        break;
                    }
                    Ok(verdict) => {
                        fail_reason = verdict.report.clone();
                        if fix_round < 2 && !cancel.is_stopped() {
                            task_history.push(json!({
                                "role": "user",
                                "content": format!(
                                    "Fix ONLY these blocking review findings, re-verify, and stop:\n<kiri_review>\n{}\n</kiri_review>",
                                    verdict.report
                                )
                            }));
                            match run_turn(
                                client,
                                tools,
                                &mut task_history,
                                tools_schema,
                                events,
                                answers,
                                cancel,
                                mode,
                                specialists,
                                true,
                                20,
                            ) {
                                Ok(fix) => {
                                    if fix.verified_after_last_edit {
                                        outcome.verified_after_last_edit = true;
                                        outcome.last_verify_output = fix.last_verify_output;
                                    }
                                }
                                Err(error) => {
                                    fail_reason = error;
                                    break;
                                }
                            }
                        }
                    }
                    Err(error) => {
                        fail_reason = error;
                        break;
                    }
                }
            }
            passed = review_passed;
        }

        // One automatic rescue attempt with @escalate or @plan when coder fails.
        if !passed && !cancel.is_stopped() && fail_reason != client::STOPPED {
            if let Some((esc_role, mut esc_client)) = escalation_client(specialists, &client.model) {
                emit(Suceso::Texto(format!("Escalating task to @{esc_role}...\n")));
                emit(Suceso::FinTexto);
                task_history.push(json!({
                    "role": "user",
                    "content": format!("The previous attempt failed. Resolve these issues cleanly, verify, and stop:\n{fail_reason}")
                }));
                match run_turn(
                    &mut esc_client,
                    tools,
                    &mut task_history,
                    tools_schema,
                    events,
                    answers,
                    cancel,
                    mode,
                    specialists,
                    true,
                    25,
                ) {
                    Ok(esc_outcome) => {
                        if esc_outcome.verified_after_last_edit {
                            outcome.verified_after_last_edit = true;
                            outcome.last_verify_output = esc_outcome.last_verify_output;
                        }
                        if has_reviewer {
                            let diff = capture_worktree_diff(root);
                            if diff.trim().is_empty() {
                                passed = true;
                            } else if let Ok(verdict) = broker::blind_review_turn(
                                specialists,
                                &task.title,
                                Some(&task.body),
                                &diff,
                                outcome.last_verify_output.as_deref(),
                                root,
                                cancel,
                            ) {
                                passed = verdict.passed;
                                if !passed {
                                    fail_reason = verdict.report;
                                }
                            }
                        } else {
                            passed = true;
                        }
                    }
                    Err(error) => {
                        fail_reason = error;
                    }
                }
            }
        }

        if cancel.is_stopped() {
            break;
        }

        let elapsed_min = started.elapsed().as_secs() / 60;
        if passed {
            mark_spec_task(spec_path, idx, "[x]").ok();
            let hash = commit_task_changes(root, &task.title).unwrap_or_else(|| "no-diff".into());
            completed.push(format!("- {} ({hash})", task.title));
            done_count += 1;
            consecutive_failures = 0;
            emit(Suceso::Texto(format!("✓ Task {}/{total} done ({hash}) — {elapsed_min}m elapsed\n", idx + 1)));
            emit(Suceso::FinTexto);
        } else {
            mark_spec_task(spec_path, idx, "[!]").ok();
            blocked_count += 1;
            consecutive_failures += 1;
            let short_reason: String = fail_reason.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(240).collect();
            emit(Suceso::Texto(format!("! Task {}/{total} blocked: {short_reason}\n", idx + 1)));
            emit(Suceso::FinTexto);
            if consecutive_failures >= 2 {
                emit(Suceso::Texto("Stopping queue after 2 consecutive blocked tasks.\n".into()));
                emit(Suceso::FinTexto);
                break;
            }
        }
    }

    let elapsed_min = started.elapsed().as_secs() / 60;
    emit(Suceso::Texto(format!(
        "Queue finished: {done_count} done, {blocked_count} blocked, {elapsed_min}m elapsed.\n"
    )));
    emit(Suceso::FinTexto);
    emit(Suceso::FinTurno { error: None });
}

fn worker(
    config: AgentConfig,
    pending: mpsc::Receiver<Command>,
    events: Sender<Suceso>,
    answers: Arc<Answers>,
    cancel: Arc<Cancel>,
    session: String,
) {
    let emit = |event| events.send_blocking(event).is_ok();
    let AgentConfig { root, client, mut specialists } = config;
    let tools = match NativeTools::new(&root) {
        Ok(tools) => tools,
        Err(error) => {
            emit(Suceso::Cerrado(Some(error)));
            return;
        }
    };
    let mut client = client;
    let mut picker_model = client::picker_slug(&client);
    let mut mode = PermissionMode::AskFirst;
    let mut startup_caps = capabilities();
    ensure_model_in_caps(&mut startup_caps, &picker_model);
    emit(Suceso::Lista(startup_caps));
    emit(Suceso::Sesion(session));
    emit(Suceso::Modelo(picker_model.clone()));
    emit(Suceso::Esfuerzo(checked_effort_for(&picker_model, client.effort.as_deref()).map(str::to_string)));
    let tools_schema = tools_schema();
    let mut history = vec![json!({"role":"system","content":prompt::system_prompt()})];
    let mut grill: Option<GrillState> = None;
    while let Ok(command) = pending.recv() {
        match command {
            Command::Model(model) => {
                switch_model(&mut client, &mut picker_model, &model);
                emit(Suceso::Modelo(picker_model.clone()));
                emit(Suceso::Esfuerzo(checked_effort_for(&picker_model, client.effort.as_deref()).map(str::to_string)));
            }
            Command::Effort(effort) => {
                // This model does not support this value: it is dropped, never sent as a silent substitute.
                client.effort = effort.filter(|value| client::supported_efforts(&picker_model).contains(&value.as_str()));
                emit(Suceso::Esfuerzo(client.effort.clone()));
            }
            Command::Mode(requested) => {
                mode = PermissionMode::from_order(&requested);
                emit(Suceso::Modo(mode.as_str().into()));
            }
            Command::Prompt(text) => {
                cancel.reset();
                if !cfg!(test) {
                    let saved_json = crate::motor::harness::HarnessConfig::from_saved().broker_config_json();
                    if let Ok(mut saved) = serde_json::from_str::<broker::BrokerConfig>(&saved_json) {
                        if !saved.roles.is_empty() {
                            saved.project_root = Some(root.clone());
                            specialists = saved;
                        }
                    }
                }
                let trimmed = text.trim();
                if trimmed.eq_ignore_ascii_case("/run status") {
                    let spec_path = root.join(".kiri/spec.md");
                    let summary = match std::fs::read_to_string(&spec_path) {
                        Ok(md) => {
                            let tasks = parse_spec_tasks(&md);
                            if tasks.is_empty() { "No tasks in .kiri/spec.md.\n".into() } else { format!("{}\n", format_spec_status(&tasks)) }
                        }
                        Err(_) => "No .kiri/spec.md found.\n".into(),
                    };
                    emit(Suceso::Texto(summary));
                    emit(Suceso::FinTexto);
                    emit(Suceso::FinTurno { error: None });
                    continue;
                }
                if trimmed == "/run" || trimmed.strip_prefix("/run").is_some_and(|rest| rest.starts_with(char::is_whitespace)) {
                    let arg = trimmed.strip_prefix("/run").unwrap_or("").trim();
                    let minutes = parse_run_minutes(arg);
                    let spec_path = root.join(".kiri/spec.md");
                    run_spec_queue(
                        &mut client,
                        &tools,
                        &tools_schema,
                        &events,
                        &answers,
                        &cancel,
                        mode,
                        &specialists,
                        &root,
                        &spec_path,
                        minutes,
                    );
                    continue;
                }
                if trimmed.eq_ignore_ascii_case("/grill cancel") {
                    grill = None;
                    emit(Suceso::Texto("Grill cancelled.\n".into()));
                    emit(Suceso::FinTexto);
                    emit(Suceso::FinTurno { error: None });
                    continue;
                }
                if let Some(topic) = trimmed.strip_prefix("/grill").and_then(|rest| {
                    if rest.starts_with(char::is_whitespace) {
                        Some(rest.trim())
                    } else {
                        None
                    }
                }) {
                    if !topic.is_empty() {
                        match broker::grill_questions(&specialists, topic, &root, &cancel) {
                            Ok(questions) => {
                                grill = Some(GrillState { topic: topic.to_string(), questions: questions.clone() });
                                emit(Suceso::Texto(format!(
                                    "{questions}\n\nReply with your answers (or 'go' to accept defaults and execute)."
                                )));
                                emit(Suceso::FinTexto);
                                emit(Suceso::FinTurno { error: None });
                            }
                            Err(error) => {
                                emit(Suceso::FinTurno { error: Some(error) });
                            }
                        }
                        continue;
                    }
                }

                let original_text = text.clone();
                let mut text = text;
                let mut plan_spec: Option<String> = None;
                if let Some(state) = grill.take() {
                    let grill_answers = if is_accept_defaults(&original_text) {
                        "Accept all recommended defaults."
                    } else {
                        original_text.trim()
                    };
                    match broker::grill_to_spec(&specialists, &state.topic, &state.questions, grill_answers, &root, &cancel) {
                        Ok(spec) if !spec.trim().is_empty() => {
                            let spec_dir = root.join(".kiri");
                            let spec_path = spec_dir.join("spec.md");
                            let _ = std::fs::create_dir_all(&spec_dir);
                            let _ = std::fs::write(&spec_path, spec.trim());
                            if parse_spec_tasks(spec.trim()).len() >= 2 {
                                emit(Suceso::Texto("Spec saved to .kiri/spec.md; running task queue...\n".into()));
                                emit(Suceso::FinTexto);
                                run_spec_queue(
                                    &mut client,
                                    &tools,
                                    &tools_schema,
                                    &events,
                                    &answers,
                                    &cancel,
                                    mode,
                                    &specialists,
                                    &root,
                                    &spec_path,
                                    60,
                                );
                                continue;
                            }
                            emit(Suceso::Texto("Spec saved to .kiri/spec.md; executing plan...\n".into()));
                            emit(Suceso::FinTexto);
                            text = format!("<kiri_plan>\n{}\n</kiri_plan>\n\n{}", spec.trim(), state.topic);
                            plan_spec = Some(spec.trim().to_string());
                        }
                        Ok(_) => {
                            emit(Suceso::Texto("Grill spec was empty; continuing without a spec.\n".into()));
                            emit(Suceso::FinTexto);
                        }
                        Err(error) => {
                            emit(Suceso::Texto(format!("Grill spec unavailable ({error}); continuing without a spec.\n")));
                            emit(Suceso::FinTexto);
                        }
                    }
                } else if substantive_coding_turn(&text)
                    && specialists.roles.get("plan").is_some_and(|target| !target.model.trim().is_empty())
                {
                    if cancel.is_stopped() {
                        emit(Suceso::FinTurno { error: None });
                        continue;
                    }
                    emit(Suceso::Texto("Planning with @plan...\n".into()));
                    emit(Suceso::FinTexto);
                    let recent = recent_turn_summary(&history, 1_200);
                    let recent_ref = (!recent.is_empty()).then_some(recent.as_str());
                    match broker::plan_task_at(&specialists, &original_text, &root, &cancel, recent_ref) {
                        Ok(spec) if !spec.trim().is_empty() => {
                            plan_spec = Some(spec.trim().to_string());
                            text = format!("<kiri_plan>\n{}\n</kiri_plan>\n\n{}", spec.trim(), text);
                        }
                        result => {
                            let reason = match result {
                                Err(error) => {
                                    let reason: String = error.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(240).collect();
                                    if reason.is_empty() { "planner failed without a reason".into() } else { reason }
                                }
                                Ok(_) => "planner returned an empty spec".into(),
                            };
                            emit(Suceso::Texto(format!("Plan unavailable ({}); continuing without a spec.\n", reason)));
                            emit(Suceso::FinTexto);
                        }
                    }
                }
                let has_plan = plan_spec.is_some();
                history.push(json!({"role":"user","content":text}));
                let mut turn_error: Option<String> = None;
                let mut outcome = match run_turn(
                    &mut client,
                    &tools,
                    &mut history,
                    &tools_schema,
                    &events,
                    &answers,
                    &cancel,
                    mode,
                    &specialists,
                    has_plan,
                    MAX_REQUESTS_PER_TURN,
                ) {
                    Ok(outcome) => outcome,
                    Err(error) => {
                        if error != client::STOPPED {
                            turn_error = Some(error);
                        }
                        TurnOutcome::default()
                    }
                };
                if turn_error.is_none() && outcome.edited && !cancel.is_stopped() {
                    if !outcome.verified_after_last_edit && plan_has_verify_line(plan_spec.as_deref()) {
                        history.push(json!({
                            "role": "user",
                            "content": "Run the Verification & Build check from <kiri_plan> before finishing."
                        }));
                        match run_turn(
                            &mut client,
                            &tools,
                            &mut history,
                            &tools_schema,
                            &events,
                            &answers,
                            &cancel,
                            mode,
                            &specialists,
                            has_plan,
                            10,
                        ) {
                            Ok(verify_outcome) => {
                                outcome.edited |= verify_outcome.edited;
                                if verify_outcome.verified_after_last_edit {
                                    outcome.verified_after_last_edit = true;
                                    outcome.last_verify_output = verify_outcome.last_verify_output;
                                }
                            }
                            Err(error) => {
                                if error != client::STOPPED {
                                    turn_error = Some(error);
                                }
                            }
                        }
                    }
                }
                if turn_error.is_none()
                    && outcome.edited
                    && !cancel.is_stopped()
                    && specialists.roles.get("review").is_some_and(|t| !t.model.trim().is_empty())
                {
                    for fix_round in 0..=2 {
                        let diff = capture_worktree_diff(&root);
                        if diff.trim().is_empty() {
                            break;
                        }
                        emit(Suceso::Texto("Blind reviewing with @review...\n".into()));
                        emit(Suceso::FinTexto);
                        match broker::blind_review_turn(
                            &specialists,
                            &original_text,
                            plan_spec.as_deref(),
                            &diff,
                            outcome.last_verify_output.as_deref(),
                            &root,
                            &cancel,
                        ) {
                            Ok(verdict) if verdict.passed => {
                                emit(Suceso::Texto("Review passed.\n".into()));
                                emit(Suceso::FinTexto);
                                break;
                            }
                            Ok(verdict) => {
                                emit(Suceso::Texto(format!("{}\n", verdict.report)));
                                emit(Suceso::FinTexto);
                                if fix_round < 2 && !cancel.is_stopped() {
                                    history.push(json!({
                                        "role": "user",
                                        "content": format!(
                                            "Fix ONLY these blocking review findings, re-verify, and stop:\n<kiri_review>\n{}\n</kiri_review>",
                                            verdict.report
                                        )
                                    }));
                                    match run_turn(
                                        &mut client,
                                        &tools,
                                        &mut history,
                                        &tools_schema,
                                        &events,
                                        &answers,
                                        &cancel,
                                        mode,
                                        &specialists,
                                        has_plan,
                                        20,
                                    ) {
                                        Ok(fix_outcome) => {
                                            if fix_outcome.verified_after_last_edit {
                                                outcome.verified_after_last_edit = true;
                                                outcome.last_verify_output = fix_outcome.last_verify_output;
                                            }
                                        }
                                        Err(error) => {
                                            if error != client::STOPPED {
                                                turn_error = Some(error);
                                            }
                                            break;
                                        }
                                    }
                                } else {
                                    break;
                                }
                            }
                            Err(error) => {
                                emit(Suceso::Texto(format!("Review unavailable ({error}).\n")));
                                emit(Suceso::FinTexto);
                                break;
                            }
                        }
                    }
                }
                emit(Suceso::FinTurno { error: turn_error });
            }
        }
    }
}

/// The native five-tool schema plus the broker's specialist tools, all in OpenAI function form.
fn tools_schema() -> Vec<Value> {
    let broker_tools = broker::tool_definitions()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|tool| {
            if tool.get("type").is_some() {
                tool
            } else {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool["name"],
                        "description": tool["description"],
                        "parameters": tool["inputSchema"]
                    }
                })
            }
        });
    prompt::native_tool_definitions().into_iter().chain(broker_tools).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PermissionMode {
    AskFirst,
    AskIfRisky,
    NeverAsk,
}

impl PermissionMode {
    fn from_order(mode: &str) -> Self {
        match mode {
            crate::motor::SIN_PREGUNTAR => Self::NeverAsk,
            crate::motor::ONLY_IF_RISKY => Self::AskIfRisky,
            _ => Self::AskFirst,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::AskFirst => "default",
            Self::AskIfRisky => crate::motor::ONLY_IF_RISKY,
            Self::NeverAsk => crate::motor::SIN_PREGUNTAR,
        }
    }

    fn allows_without_asking(self, command: &str) -> bool {
        match self {
            Self::NeverAsk => true,
            Self::AskIfRisky => is_safe_read_only_command(command),
            Self::AskFirst => false,
        }
    }
}

/// Read-only development commands safe enough to run without a prompt in "Ask only if risky".
/// Delegates to the shared shell command parser (`crate::motor::asks_first` -> `crate::crew::guard`)
/// so chained, wrapped, redirected, and PowerShell mutating commands always ask.
fn is_safe_read_only_command(command: &str) -> bool {
    let command = command.trim();
    if command.is_empty()
        || command.contains(['|', '&', ';', '<', '>', '\n', '\r', '`'])
        || command.contains("$(")
        || crate::motor::asks_first::parse_command_is_risky(command)
    {
        return false;
    }
    let words = tools::split_words(command);
    match words.first().map(String::as_str) {
        Some("git") => matches!(words.get(1).map(String::as_str), Some("diff" | "status" | "log")),
        Some("cargo") => matches!(words.get(1).map(String::as_str), Some("check")),
        Some("rg" | "ls") => true,
        _ => false,
    }
}

fn recent_turn_summary(history: &[Value], max_chars: usize) -> String {
    let mut lines = Vec::new();
    for message in history.iter().rev() {
        let role = message["role"].as_str().unwrap_or("");
        if role != "user" && role != "assistant" {
            continue;
        }
        let content = message["content"].as_str().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        let clipped: String = content.chars().take(350).collect();
        lines.push(format!("{role}: {clipped}"));
        if lines.len() >= 4 {
            break;
        }
    }
    lines.reverse();
    let joined = lines.join("\n");
    joined.chars().take(max_chars).collect()
}

fn is_parallel_read_tool(name: &str) -> bool {
    matches!(name, "read_file" | "search_files" | "kiri_repo_scout" | "kiri_web_research")
}

fn run_turn(
    client: &mut ClientConfig,
    tools: &NativeTools,
    history: &mut Vec<Value>,
    schema: &[Value],
    events: &Sender<Suceso>,
    answers: &Arc<Answers>,
    cancel: &Arc<Cancel>,
    mode: PermissionMode,
    specialists: &broker::BrokerConfig,
    has_plan: bool,
    max_requests: usize,
) -> Result<TurnOutcome, String> {
    let read_threshold = if has_plan { 3 } else { MAX_CONSECUTIVE_READS };
    let mut reads_since_edit = 0usize;
    let mut outcome = TurnOutcome::default();
    for _ in 0..max_requests {
        if cancel.is_stopped() {
            return Err(client::STOPPED.into());
        }
        let body = client::request_body(client, history, schema);
        let on_delta = |delta| match delta {
            StreamDelta::Text(text) => {
                events.send_blocking(Suceso::Texto(text)).ok();
            }
            StreamDelta::Reasoning(text) => {
                events.send_blocking(Suceso::Pensando(text)).ok();
            }
        };
        let result = client::stream(client, &body, on_delta, cancel)?;
        if let Some(usage) = &result.usage {
            if let Some(read) = crate::motor::cache::from_claude(usage) {
                events.send_blocking(Suceso::Cache(read)).ok();
            }
            if let Some(output) = usage["completion_tokens"].as_u64() {
                events.send_blocking(Suceso::Output(output)).ok();
            }
        }
        if !result.text.is_empty() {
            events.send_blocking(Suceso::FinTexto).ok();
        }
        if result.tool_calls.is_empty() {
            history.push(json!({
                "role": "assistant",
                "content": result.text
            }));
            return Ok(outcome);
        }
        let assistant_tool_calls: Vec<Value> = result
            .tool_calls
            .iter()
            .map(|call| {
                json!({"id": call.id, "type":"function", "function":{"name": call.name, "arguments": call.arguments}})
            })
            .collect();
        history.push(json!({
            "role": "assistant",
            "content": "",
            "tool_calls": assistant_tool_calls
        }));
        if cancel.is_stopped() {
            return Err(client::STOPPED.into());
        }
        for call in &result.tool_calls {
            events
                .send_blocking(Suceso::Herramienta {
                    id: call.id.clone(),
                    nombre: call.name.clone(),
                    entrada: serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({"_raw": call.arguments})),
                })
                .ok();
        }
        let parallel_reads = result.tool_calls.len() > 1
            && result.tool_calls.iter().all(|call| is_parallel_read_tool(&call.name));
        let outputs: Vec<ToolOutput> = if parallel_reads {
            std::thread::scope(|scope| {
                let handles: Vec<_> = result
                    .tool_calls
                    .iter()
                    .map(|call| {
                        scope.spawn(move || match call.input() {
                            Ok(input) => execute_tool(tools, specialists, answers, cancel, mode, events, call, &input),
                            Err(error) => ToolOutput { text: error, error: true },
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle.join().unwrap_or_else(|_| ToolOutput {
                            text: "parallel tool thread panicked".into(),
                            error: true,
                        })
                    })
                    .collect()
            })
        } else {
            result
                .tool_calls
                .iter()
                .map(|call| match call.input() {
                    Ok(input) => execute_tool(tools, specialists, answers, cancel, mode, events, call, &input),
                    Err(error) => ToolOutput { text: error, error: true },
                })
                .collect()
        };
        for (call, output) in result.tool_calls.iter().zip(outputs) {
            if !output.error && matches!(call.name.as_str(), "edit_file" | "write_file") {
                outcome.edited = true;
                outcome.verified_after_last_edit = false;
            } else if !output.error && call.name == "run_command" {
                outcome.verified_after_last_edit = true;
                outcome.last_verify_output = Some(output.text.chars().take(2_000).collect());
            }
            events
                .send_blocking(Suceso::Resultado { id: call.id.clone(), texto: output.text.clone(), error: output.error })
                .ok();
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":output.text}));
        }
        let edited = result.tool_calls.iter().any(|call| matches!(call.name.as_str(), "edit_file" | "write_file"));
        if edited {
            reads_since_edit = 0;
        } else if result.tool_calls.iter().any(|call| is_parallel_read_tool(&call.name)) {
            reads_since_edit += 1;
            if reads_since_edit == read_threshold || reads_since_edit == read_threshold + 3 {
                history.push(json!({"role":"user","content":"Stop reading files. You have enough context—apply the edits now."}));
            }
        }
    }
    Err(format!("native agent stopped after {max_requests} requests without finishing"))
}

fn execute_tool(
    tools: &NativeTools,
    specialists: &broker::BrokerConfig,
    answers: &Arc<Answers>,
    cancel: &Arc<Cancel>,
    mode: PermissionMode,
    events: &Sender<Suceso>,
    call: &client::ToolCall,
    input: &Value,
) -> ToolOutput {
    if broker::role_for_tool(&call.name).is_some() {
        return match broker::handle_tool_call_at(specialists, &call.name, input, tools.root(), cancel) {
            Ok(summary) => ToolOutput { text: summary, error: false },
            Err(error) => ToolOutput { text: error, error: true },
        };
    }
    let command = input["command"].as_str().unwrap_or_default().to_string();
    tools.call(
        &call.name,
        input,
        &mut |_| {
            if call.name != "run_command" {
                return true;
            }
            if mode.allows_without_asking(&command) {
                return true;
            }
            ask_to_run(events, answers, cancel, &call.id, &command)
        },
        cancel,
    )
}

fn ask_to_run(
    events: &Sender<Suceso>,
    answers: &Arc<Answers>,
    cancel: &Arc<Cancel>,
    step: &str,
    command: &str,
) -> bool {
    let id = format!("native-permission-{}", uuid::Uuid::new_v4());
    let permit = Permiso {
        id: id.clone(),
        paso: Some(step.into()),
        herramienta: "Bash".into(),
        entrada: json!({"command": command}),
        opciones: vec![
            OpcionPermiso::nueva("allow", "Allow once", crate::motor::ClaseOpcion::Permitir),
            OpcionPermiso::nueva("deny", "Deny", crate::motor::ClaseOpcion::Negar),
        ],
        clase: ClasePermiso::Accion,
        de: Some(ENGINE_NAME.into()),
        avisos: vec![],
        delicado: true,
        held: false,
        para_contestar: Value::Null,
    };
    if events.send_blocking(Suceso::Permiso(permit)).is_err() {
        return false;
    }
    let until = std::time::Instant::now() + Duration::from_secs(600);
    loop {
        if cancel.is_stopped() {
            return false;
        }
        let mut guard = answers.values.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(answer) = guard.remove(&id) {
            return match answer {
                Respuesta::Opcion(id) => matches!(id.as_str(), "allow" | "si" | "once" | "yes" | "siempre"),
                _ => false,
            };
        }
        let remaining = until.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        let _ = answers.wakes.wait_timeout(guard, remaining.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    fn local_config(root: PathBuf, port: u16) -> AgentConfig {
        let mut config = AgentConfig::for_model(root, "ollama/ajax-9b");
        config.client.base_url = format!("http://127.0.0.1:{port}/v1");
        config
    }

    fn sse_server(responses: Vec<String>) -> (u16, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut asked = Vec::new();
            for response in responses {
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
                asked.push(String::from_utf8_lossy(&request).into_owned());
                let body = format!("{response}\n\n");
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
            asked
        });
        (port, server)
    }

    fn until(heard: &Receiver<Suceso>, wanted: impl Fn(&Suceso) -> bool, seen: &mut Vec<Suceso>) -> Vec<Suceso> {
        for _ in 0..300 {
            while let Ok(event) = heard.try_recv() {
                seen.push(event);
            }
            if seen.iter().any(&wanted) {
                return seen.clone();
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("event not heard: {seen:?}");
    }

    #[test]
    fn picker_lists_real_models_and_efforts_without_external_adapter() {
        let list = models();
        assert_eq!(list.first().unwrap().valor, "deepseek/deepseek-v4.1-flash-1214");
        let deepseek = &list[0];
        assert_eq!(deepseek.esfuerzos, ["none", "low", "high", "max"]);
        assert!(deepseek.detalle.contains("Kiri Agent"));
        assert!(is_native_default_model("vercel/moonshotai/kimi-k3.1-pro"));
        assert!(is_native_default_model("ollama/ajax-9b"));
        assert!(is_native_default_model("anthropic/claude-opus-5-6"));
        assert!(is_native_default_model("openrouter/openai/gpt-4.1"));
        assert!(is_native_default_model("gemini/gemini-2.5-pro"));
        assert!(!is_native_default_model("claude-opus-5-6"));
        assert!(!is_native_default_model(""));
        assert_eq!(capabilities().de_siempre.unwrap().modelo, client::default_model());
        let with_local = capabilities_with_local(&["ajax-9b".into()]);
        assert!(with_local.modelos.iter().any(|model| model.valor == "ollama/ajax-9b" && model.detalle.contains("local Ollama")));
    }

    #[test]
    fn switching_models_rebuilds_client_keeps_full_slug_and_filters_effort() {
        let mut client = ClientConfig::for_model("deepseek/deepseek-v4.1-flash-1214");
        let mut picker_model = client::picker_slug(&client);
        assert_eq!(picker_model, "deepseek/deepseek-v4.1-flash-1214");
        client.effort = Some("high".into());

        // Switch to Gemini: rebuilds base_url and preserves supported "high" effort.
        switch_model(&mut client, &mut picker_model, "gemini/gemini-2.5-pro");
        assert_eq!(picker_model, "gemini/gemini-2.5-pro");
        assert_eq!(client.base_url, client::GEMINI_BASE_URL);
        assert_eq!(client.model, "gemini-2.5-pro");
        assert_eq!(client.effort.as_deref(), Some("high"));

        // Switch to Ollama: rebuilds base_url, keeps full picker slug, drops unsupported effort.
        switch_model(&mut client, &mut picker_model, "ollama/qwen3:8b");
        assert_eq!(picker_model, "ollama/qwen3:8b");
        assert_eq!(client.base_url, client::OLLAMA_BASE_URL);
        assert_eq!(client.model, "qwen3:8b");
        assert_eq!(client.effort, None);

        // Switch to OpenRouter: rebuilds base_url, keeps full picker slug, no stale base_url.
        switch_model(&mut client, &mut picker_model, "openrouter/openai/gpt-4.1");
        assert_eq!(picker_model, "openrouter/openai/gpt-4.1");
        assert_eq!(client.base_url, client::OPENROUTER_BASE_URL);
        assert_eq!(client.model, "openai/gpt-4.1");
        assert_eq!(client.effort, None);

        // ensure_model_in_caps keeps user-selected local/configured slugs on startup Suceso::Lista.
        let mut caps = capabilities();
        ensure_model_in_caps(&mut caps, "ollama/qwen3:8b");
        assert!(caps.modelos.iter().any(|model| model.valor == "ollama/qwen3:8b"));
    }

    #[test]
    fn native_agent_streams_an_answer_and_exact_usage() {
        let root = std::env::temp_dir().join(format!("kiri-native-agent-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let response = [
            r#"data: {"choices":[{"delta":{"reasoning_content":"thinking"}}]}"#,
            r#"data: {"choices":[{"delta":{"content":"native answer"}}]}"#,
            r#"data: {"choices":[],"usage":{"prompt_tokens":9,"completion_tokens":4,"prompt_tokens_details":{"cached_tokens":6}}}"#,
            "data: [DONE]",
        ]
        .join("\n\n");
        let (port, server) = sse_server(vec![response]);
        let (agent, heard) = KiriAgent::start(local_config(root.clone(), port));
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        assert!(!agent.session().is_empty());
        assert_eq!(ENGINE_ID, "kiri-agent");
        agent.dice(Orden::Mensaje { texto: "hello".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        server.join().unwrap();
        assert!(seen.iter().any(|event| matches!(event, Suceso::Texto(text) if text == "native answer")), "{seen:?}");
        assert!(seen.iter().any(|event| matches!(event, Suceso::Pensando(text) if text == "thinking")));
        assert!(seen.iter().any(|event| matches!(event, Suceso::Output(4))));
        assert!(seen.iter().any(|event| matches!(event, Suceso::Cache(read) if read.cached == 6 && read.fresh == 3)));
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn substantive_coding_turns_are_classified() {
        assert!(!substantive_coding_turn("  hello  "));
        assert!(!substantive_coding_turn("Why does this build fail?"));
        assert!(substantive_coding_turn("rename the helper x to y in src/main.rs and rebuild"));
    }

    #[test]
    fn substantive_turn_plans_once_and_prepends_spec() {
        let root = std::env::temp_dir().join(format!("kiri-native-plan-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let plan_reply = "data: {\"choices\":[{\"delta\":{\"content\":\"Read ONLY: src/main.rs:1-10\\nEdit ONLY: src/main.rs\\nExact change: rename x\\nVerification & Build: cargo test\"}}]}\n\ndata: [DONE]\n\n";
        let plan_reply: &'static str = Box::leak(plan_reply.to_string().into_boxed_str());
        let (plan_address, _plan_requests) = crate::claves::red::de_mentira::servidor(vec![(200, plan_reply)]);
        let response = "data: {\"choices\":[{\"delta\":{\"content\":\"native answer\"}}]}\n\ndata: [DONE]".to_string();
        let (port, server) = sse_server(vec![response]);
        let mut config = local_config(root.clone(), port);
        config.specialists.roles.insert(
            "plan".into(),
            broker::RoleTarget { model: "ollama/plan-9b".into(), base_url: Some(plan_address), ..Default::default() },
        );
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "rename the helper x to y in src/main.rs and rebuild".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        let asked = server.join().unwrap();
        assert!(seen.iter().any(|event| matches!(event, Suceso::Texto(text) if text == "Planning with @plan...\n")), "{seen:?}");
        assert_eq!(asked.len(), 1);
        assert!(asked[0].contains("<kiri_plan>"), "{}", asked[0]);
        assert!(asked[0].contains("rename x"), "{}", asked[0]);
        assert!(asked[0].contains("rename the helper x to y in src/main.rs and rebuild"), "{}", asked[0]);
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn trivial_hello_turn_makes_no_plan_request() {
        let root = std::env::temp_dir().join(format!("kiri-native-noplan-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let plan_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        plan_listener.set_nonblocking(true).unwrap();
        let plan_port = plan_listener.local_addr().unwrap().port();
        let response = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\ndata: [DONE]".to_string();
        let (port, server) = sse_server(vec![response]);
        let mut config = local_config(root.clone(), port);
        config.specialists.roles.insert(
            "plan".into(),
            broker::RoleTarget {
                model: "ollama/plan-9b".into(),
                base_url: Some(format!("http://127.0.0.1:{plan_port}")),
                ..Default::default()
            },
        );
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "hello".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        server.join().unwrap();
        assert!(plan_listener.accept().is_err(), "plan specialist was called for a trivial turn");
        assert!(!seen.iter().any(|event| matches!(event, Suceso::Texto(text) if text.starts_with("Planning with @plan"))), "{seen:?}");
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn specialists_reuse_the_broker_in_process() {
        let root = std::env::temp_dir().join(format!("kiri-native-broker-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (address, _request) = crate::claves::red::de_mentira::servidor(vec![(
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"found src/main.rs\"}}]}\n\ndata: [DONE]\n\n",
        )]);
        let mut specialists = broker::BrokerConfig::default();
        specialists.roles.insert(
            "scout".into(),
            broker::RoleTarget { model: "ollama/ajax-9b".into(), base_url: Some(address), ..Default::default() },
        );
        let tools = NativeTools::new(&root).unwrap();
        let (events, _heard) = smol::channel::unbounded();
        let call = client::ToolCall { id: "c1".into(), name: broker::TOOL_SCOUT.into(), arguments: r#"{"query":"main"}"#.into() };
        let cancel = Arc::new(Cancel::new());
        let output = execute_tool(&tools, &specialists, &Arc::new(Answers::default()), &cancel, PermissionMode::AskFirst, &events, &call, &json!({"query":"main"}));
        assert!(!output.error, "{}", output.text);
        assert!(output.text.contains("src/main.rs") && output.text.lines().count() <= 25, "{}", output.text);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn run_command_is_held_to_allow_and_denial_returns_to_model() {
        let root = std::env::temp_dir().join(format!("kiri-native-permission-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let first = r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"run_command","arguments":"{\"command\":\"echo no\"}"}}]}}]}

data: [DONE]"#;
        let second = r#"data: {"choices":[{"delta":{"content":"acknowledged"}}]}

data: [DONE]"#;
        let (port, server) = sse_server(vec![first.to_string(), second.to_string()]);
        let (agent, heard) = KiriAgent::start(local_config(root.clone(), port));
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "hello".into(), imagenes: vec![] });
        let heard_permission = until(&heard, |event| matches!(event, Suceso::Permiso(_)), &mut seen);
        let permit = heard_permission.iter().find_map(|event| match event { Suceso::Permiso(permit) => Some(permit.clone()), _ => None }).unwrap();
        agent.dice(Orden::Responder { permiso: permit, respuesta: Respuesta::Opcion("deny".into()) });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        server.join().unwrap();
        assert!(seen.iter().any(|event| matches!(event, Suceso::Resultado { texto, error: true, .. } if texto == crate::motor::DICHO_QUE_NO)), "{seen:?}");
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn tools_schema_is_valid_openai_functions() {
        let schema = tools_schema();
        assert!(schema.len() >= 5);
        for tool in &schema {
            assert_eq!(tool["type"], "function", "{tool}");
            let function = &tool["function"];
            assert!(function["name"].as_str().is_some_and(|name| !name.is_empty()), "{tool}");
            assert!(function["description"].as_str().is_some(), "{tool}");
            assert_eq!(function["parameters"]["type"], "object", "{tool}");
        }
        assert_eq!(schema[0]["function"]["name"], "read_file");
        assert_eq!(schema[4]["function"]["name"], "run_command");
    }

    #[test]
    fn permission_modes_gate_commands_without_prompting_in_never_ask() {
        assert!(PermissionMode::NeverAsk.allows_without_asking("rm -rf ."));
        assert!(PermissionMode::AskIfRisky.allows_without_asking("git status --short"));
        assert!(PermissionMode::AskIfRisky.allows_without_asking("cargo check"));
        assert!(PermissionMode::AskIfRisky.allows_without_asking("rg needle"));
        assert!(PermissionMode::AskIfRisky.allows_without_asking("ls src"));
        assert!(!PermissionMode::AskIfRisky.allows_without_asking("rm -rf ."));
        assert!(!PermissionMode::AskIfRisky.allows_without_asking("git status & del x"));
        assert!(!PermissionMode::AskIfRisky.allows_without_asking("rg $(calc)"));
        assert!(!PermissionMode::AskFirst.allows_without_asking("git status"));
        assert_eq!(PermissionMode::from_order(crate::motor::SIN_PREGUNTAR), PermissionMode::NeverAsk);
        assert_eq!(PermissionMode::from_order(crate::motor::ONLY_IF_RISKY), PermissionMode::AskIfRisky);
    }

    #[test]
    fn stop_aborts_an_in_flight_stream_and_unblocks_the_next_prompt() {
        let root = std::env::temp_dir().join(format!("kiri-native-cancel-stream-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (accepted_tx, accepted_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let mut header = [0u8; 4096];
            let _ = first.read(&mut header);
            accepted_tx.send(()).unwrap();
            thread::spawn(move || {
                let _ = release_rx.recv_timeout(Duration::from_secs(10));
                drop(first);
            });
            let (mut second, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = second.read(&mut buffer).unwrap_or(0);
                request.extend_from_slice(&buffer[..read]);
                let complete = String::from_utf8_lossy(&request).split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                    body.len() >= length.unwrap_or(0)
                });
                if complete || read == 0 {
                    break;
                }
            }
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"after stop\"}}]}\n\ndata: [DONE]\n\n";
            write!(second, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let (agent, heard) = KiriAgent::start(local_config(root.clone(), port));
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "first".into(), imagenes: vec![] });
        accepted_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let started = std::time::Instant::now();
        agent.dice(Orden::Interrumpir);
        until(&heard, |event| matches!(event, Suceso::FinTurno { error: None }), &mut seen);
        assert!(started.elapsed() < Duration::from_secs(2), "stop took {:?}", started.elapsed());
        agent.dice(Orden::Mensaje { texto: "second".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::Texto(text) if text == "after stop"), &mut seen);
        release_tx.send(()).ok();
        server.join().unwrap();
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn cli_turn_concatenates_text_answers_read_only_permissions_and_propagates_errors() {
        let (events, heard) = smol::channel::unbounded();
        let sent = std::cell::RefCell::new(Vec::new());
        let permit = |tool: &str, input: Value| Permiso {
            id: "p1".into(),
            paso: None,
            herramienta: tool.into(),
            entrada: input,
            opciones: vec![
                OpcionPermiso::nueva("si", "Allow", ClaseOpcion::Permitir),
                OpcionPermiso::nueva("no", "Deny", ClaseOpcion::Negar),
            ],
            clase: ClasePermiso::Accion,
            de: None,
            avisos: vec![],
            delicado: false,
            held: false,
            para_contestar: Value::Null,
        };
        events.send_blocking(Suceso::Texto(" Read ONLY: ".into())).unwrap();
        events.send_blocking(Suceso::Permiso(permit("Read", json!({"file_path": "src/main.rs"})))).unwrap();
        events.send_blocking(Suceso::Permiso(permit("Edit", json!({"file_path": "src/main.rs"})))).unwrap();
        events.send_blocking(Suceso::Permiso(permit("Bash", json!({"command": "rm -rf ."})))).unwrap();
        events.send_blocking(Suceso::Texto("src/main.rs:1-10".into())).unwrap();
        events.send_blocking(Suceso::FinTurno { error: None }).unwrap();
        let text = collect_cli_turn(&heard, "plan", Duration::from_secs(2), &mut |permit, respuesta| {
            sent.borrow_mut().push((permit.herramienta.clone(), respuesta));
        })
        .unwrap();
        assert_eq!(text, "Read ONLY: src/main.rs:1-10");
        let sent = sent.into_inner();
        assert!(matches!(&sent[0], (tool, Respuesta::Opcion(id)) if tool == "Read" && id == "si"), "{sent:?}");
        assert!(matches!(&sent[1], (tool, Respuesta::Refused(why)) if tool == "Edit" && why.contains("does not change files")), "{sent:?}");
        assert!(matches!(&sent[2], (tool, Respuesta::Refused(why)) if tool == "Bash" && why.contains("does not run what writes")), "{sent:?}");

        let (events, heard) = smol::channel::unbounded();
        events.send_blocking(Suceso::Texto("partial".into())).unwrap();
        events.send_blocking(Suceso::FinTurno { error: Some("engine refused".into()) }).unwrap();
        assert_eq!(
            collect_cli_turn(&heard, "scout", Duration::from_secs(2), &mut |_, _| {}).unwrap_err(),
            "engine refused"
        );
        let (events, heard) = smol::channel::unbounded();
        events.send_blocking(Suceso::Cerrado(Some("program crashed".into()))).unwrap();
        assert_eq!(
            collect_cli_turn(&heard, "scout", Duration::from_secs(2), &mut |_, _| {}).unwrap_err(),
            "program crashed"
        );
        let (events, heard) = smol::channel::unbounded();
        events.send_blocking(Suceso::FinTurno { error: None }).unwrap();
        assert!(collect_cli_turn(&heard, "scout", Duration::from_secs(2), &mut |_, _| {}).is_err());
    }

    #[test]
    fn cli_session_forwards_model_and_effort_for_each_adapter() {
        let args = cli_session(Ia::Claude, "C:\\x", Some("sonnet"), Some("high")).unwrap().0;
        assert!(args.windows(2).any(|pair| pair[0] == "--model" && pair[1] == "sonnet"), "{args:?}");
        assert!(args.windows(2).any(|pair| pair[0] == "--effort" && pair[1] == "high"), "{args:?}");
        assert!(args.iter().any(|arg| arg == "-p"), "{args:?}");
        let acp = cli_session(Ia::Antigravity, "C:\\x", Some("model"), Some("low")).unwrap().0;
        assert_eq!(acp, ["acp"]);
        let opencode = cli_session(Ia::OpenCode, "C:\\x", None, None).unwrap().0;
        assert_eq!(opencode, ["acp"]);
        let codex = cli_session(Ia::Codex, "C:\\x", Some("gpt-5"), Some("high")).unwrap().0;
        assert_eq!(codex, ["app-server"]);
        let mut orders = cli_orders(Ia::Codex, Some("gpt-5"), Some("high"));
        assert!(matches!(orders.remove(0), Orden::Modelo(model) if model == "gpt-5"));
        assert!(matches!(orders.remove(0), Orden::Esfuerzo(effort) if effort == "high"));
        assert!(cli_orders(Ia::Claude, Some("sonnet"), Some("high")).is_empty());
        assert!(cli_session(Ia::KiriAgent, "C:\\x", None, None).is_err());
        assert_eq!(
            cli_model(&broker::RoleTarget { model: "claude/sonnet".into(), ..Default::default() }).as_deref(),
            Some("sonnet")
        );
        assert_eq!(
            cli_model(&broker::RoleTarget { model: "sonnet".into(), ..Default::default() }).as_deref(),
            Some("sonnet")
        );
        assert_eq!(cli_model(&broker::RoleTarget::default()), None);
    }

    #[test]
    fn blind_review_pass_skips_fix_and_emits_one_finturno() {
        let root = std::env::temp_dir().join(format!("kiri-native-review-pass-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "hello\n").unwrap();
        std::process::Command::new("git").current_dir(&root).args(["init"]).output().ok();
        std::process::Command::new("git").current_dir(&root).args(["add", "."]).output().ok();
        std::process::Command::new("git")
            .current_dir(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-m", "init"])
            .output()
            .ok();
        let (coder_url, _coder_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (
                200,
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"edit_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\",\\\"old_string\\\":\\\"hello\\\",\\\"new_string\\\":\\\"world\\\"}\"}}]}}]}\n\ndata: [DONE]\n\n",
            ),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"done\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let (review_url, _review_reqs) = crate::claves::red::de_mentira::servidor(vec![(
            200,
            "data: {\"choices\":[{\"delta\":{\"content\":\"VERDICT: PASS\\nlooks good\"}}]}\n\ndata: [DONE]\n\n",
        )]);
        let mut specialists = broker::BrokerConfig::default();
        specialists.roles.insert(
            "review".into(),
            broker::RoleTarget { model: "ollama/review-m".into(), base_url: Some(review_url), ..Default::default() },
        );
        let config = AgentConfig {
            root: root.clone(),
            client: ClientConfig { base_url: coder_url, model: "coder-m".into(), effort: None },
            specialists,
        };
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "edit".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(ev) = heard.try_recv() {
            seen.push(ev);
        }
        let fin_count = seen.iter().filter(|e| matches!(e, Suceso::FinTurno { .. })).count();
        assert_eq!(fin_count, 1, "expected exactly one FinTurno, got {fin_count}");
        assert!(seen.iter().any(|e| matches!(e, Suceso::Texto(t) if t.contains("Review passed."))));
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn blind_review_fail_caps_at_two_fix_rounds_and_emits_one_finturno() {
        let root = std::env::temp_dir().join(format!("kiri-native-review-fail-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), "hello\n").unwrap();
        std::process::Command::new("git").current_dir(&root).args(["init"]).output().ok();
        std::process::Command::new("git").current_dir(&root).args(["add", "."]).output().ok();
        std::process::Command::new("git")
            .current_dir(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-m", "init"])
            .output()
            .ok();
        let (coder_url, _coder_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (
                200,
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"edit_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\",\\\"old_string\\\":\\\"hello\\\",\\\"new_string\\\":\\\"world\\\"}\"}}]}}]}\n\ndata: [DONE]\n\n",
            ),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"initial done\"}}]}\n\ndata: [DONE]\n\n"),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"fix 1 done\"}}]}\n\ndata: [DONE]\n\n"),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"fix 2 done\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let fail_sse = "data: {\"choices\":[{\"delta\":{\"content\":\"VERDICT: FAIL\\na.txt:1 — bad — fix\"}}]}\n\ndata: [DONE]\n\n";
        let (review_url, _review_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, fail_sse),
            (200, fail_sse),
            (200, fail_sse),
        ]);
        let mut specialists = broker::BrokerConfig::default();
        specialists.roles.insert(
            "review".into(),
            broker::RoleTarget { model: "ollama/review-m".into(), base_url: Some(review_url), ..Default::default() },
        );
        let config = AgentConfig {
            root: root.clone(),
            client: ClientConfig { base_url: coder_url, model: "coder-m".into(), effort: None },
            specialists,
        };
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "edit".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(ev) = heard.try_recv() {
            seen.push(ev);
        }
        let fin_count = seen.iter().filter(|e| matches!(e, Suceso::FinTurno { .. })).count();
        assert_eq!(fin_count, 1, "expected exactly one FinTurno, got {fin_count}");
        let fail_mentions = seen.iter().filter(|e| matches!(e, Suceso::Texto(t) if t.contains("VERDICT: FAIL"))).count();
        assert_eq!(fail_mentions, 3, "expected initial review + 2 fix re-reviews");
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn grill_asks_questions_then_go_writes_spec_and_runs_coder() {
        let root = std::env::temp_dir().join(format!("kiri-native-grill-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (plan_url, _plan_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"1. Keep it simple? [default: yes]\"}}]}\n\ndata: [DONE]\n\n"),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"## Task 1\\nRead ONLY: a.rs:1-5\\nEdit ONLY: a.rs\\nExact change: add fn\\nVerification & Build: cargo test\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let (coder_url, _coder_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"implemented spec\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let mut specialists = broker::BrokerConfig::default();
        specialists.roles.insert(
            "plan".into(),
            broker::RoleTarget { model: "ollama/plan-m".into(), base_url: Some(plan_url), ..Default::default() },
        );
        let config = AgentConfig {
            root: root.clone(),
            client: ClientConfig { base_url: coder_url, model: "coder-m".into(), effort: None },
            specialists,
        };
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "/grill add caching".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        assert!(seen.iter().any(|e| matches!(e, Suceso::Texto(t) if t.contains("Reply with your answers"))));
        seen.clear();
        agent.dice(Orden::Mensaje { texto: "go".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        let spec_path = root.join(".kiri/spec.md");
        assert!(spec_path.is_file(), "expected .kiri/spec.md to be written");
        let spec = std::fs::read_to_string(&spec_path).unwrap();
        assert!(spec.contains("## Task 1"));
        assert!(seen.iter().any(|e| matches!(e, Suceso::Texto(t) if t.contains("implemented spec"))));
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn parse_spec_tasks_and_mark_spec_task_round_trip() {
        let root = std::env::temp_dir().join(format!("kiri-native-spec-parse-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let spec_path = root.join("spec.md");
        let md = "# Title\nPreamble line.\n\n## [x] Task 1: Done\nBody 1\n\n## Task 2: Pending\nBody 2\n\n## [!] Task 3: Blocked\nBody 3\n";
        std::fs::write(&spec_path, md).unwrap();
        let tasks = parse_spec_tasks(md);
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].status, SpecStatus::Done);
        assert_eq!(tasks[1].status, SpecStatus::Pending);
        assert_eq!(tasks[2].status, SpecStatus::Blocked);
        mark_spec_task(&spec_path, 1, "[x]").unwrap();
        mark_spec_task(&spec_path, 2, "[x]").unwrap();
        let reloaded = parse_spec_tasks(&std::fs::read_to_string(&spec_path).unwrap());
        assert!(reloaded.iter().all(|t| t.status == SpecStatus::Done));
        assert!(reloaded[1].body.contains("Body 2"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn spec_queue_runs_two_tasks_with_fresh_history_and_one_finturno() {
        let root = std::env::temp_dir().join(format!("kiri-native-spec-queue-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".kiri")).unwrap();
        std::fs::write(root.join("a.txt"), "old1\n").unwrap();
        std::fs::write(root.join("b.txt"), "old2\n").unwrap();
        let spec_path = root.join(".kiri/spec.md");
        std::fs::write(
            &spec_path,
            "# Plan\n\n## Task 1: Edit a\nEdit a.txt\n\n## Task 2: Edit b\nEdit b.txt\n",
        )
        .unwrap();
        let (coder_url, coder_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (
                200,
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"t1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"a.txt\\\"}\"}}]}}]}\n\ndata: [DONE]\n\n",
            ),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"task1 done\"}}]}\n\ndata: [DONE]\n\n"),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"task2 done\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let config = AgentConfig {
            root: root.clone(),
            client: ClientConfig { base_url: coder_url, model: "coder-m".into(), effort: None },
            specialists: broker::BrokerConfig::default(),
        };
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "/run".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        std::thread::sleep(Duration::from_millis(50));
        while let Ok(ev) = heard.try_recv() {
            seen.push(ev);
        }
        let fin_count = seen.iter().filter(|e| matches!(e, Suceso::FinTurno { .. })).count();
        assert_eq!(fin_count, 1, "expected exactly one FinTurno");
        let reqs: Vec<String> = coder_reqs.try_iter().collect();
        assert!(reqs.len() >= 3, "expected 3 requests, got {}", reqs.len());
        assert!(!reqs[2].contains("old1"), "task 2 history leaked task 1 tool output: {}", reqs[2]);
        let after = parse_spec_tasks(&std::fs::read_to_string(&spec_path).unwrap());
        assert!(after.iter().all(|t| t.status == SpecStatus::Done));
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn spec_queue_escalates_once_and_stops_after_two_consecutive_failures() {
        let root = std::env::temp_dir().join(format!("kiri-native-spec-esc-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".kiri")).unwrap();
        std::fs::write(root.join("a.txt"), "v0\n").unwrap();
        std::process::Command::new("git").current_dir(&root).args(["init"]).output().ok();
        std::process::Command::new("git").current_dir(&root).args(["add", "a.txt"]).output().ok();
        std::process::Command::new("git")
            .current_dir(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-m", "init"])
            .output()
            .ok();
        std::fs::write(root.join("a.txt"), "dirty\n").unwrap();
        let spec_path = root.join(".kiri/spec.md");
        std::fs::write(
            &spec_path,
            "# Plan\n\n## Task 1: Fail 1\nDo 1\n\n## Task 2: Fail 2\nDo 2\n\n## Task 3: Skipped\nDo 3\n",
        )
        .unwrap();
        let coder_sse = "data: {\"choices\":[{\"delta\":{\"content\":\"tried\"}}]}\n\ndata: [DONE]\n\n";
        let (coder_url, _coder_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, coder_sse), (200, coder_sse), (200, coder_sse),
            (200, coder_sse), (200, coder_sse), (200, coder_sse),
        ]);
        let (esc_url, esc_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"rescue1\"}}]}\n\ndata: [DONE]\n\n"),
            (200, "data: {\"choices\":[{\"delta\":{\"content\":\"rescue2\"}}]}\n\ndata: [DONE]\n\n"),
        ]);
        let fail_sse = "data: {\"choices\":[{\"delta\":{\"content\":\"VERDICT: FAIL\\na.txt:1 — bad — fix\"}}]}\n\ndata: [DONE]\n\n";
        let (review_url, _review_reqs) = crate::claves::red::de_mentira::servidor(vec![
            (200, fail_sse), (200, fail_sse), (200, fail_sse), (200, fail_sse),
            (200, fail_sse), (200, fail_sse), (200, fail_sse), (200, fail_sse),
        ]);
        let mut specialists = broker::BrokerConfig::default();
        specialists.roles.insert(
            "review".into(),
            broker::RoleTarget { model: "ollama/review-m".into(), base_url: Some(review_url), ..Default::default() },
        );
        specialists.roles.insert(
            "escalate".into(),
            broker::RoleTarget { model: "ollama/esc-m".into(), base_url: Some(esc_url), ..Default::default() },
        );
        let config = AgentConfig {
            root: root.clone(),
            client: ClientConfig { base_url: coder_url, model: "coder-m".into(), effort: None },
            specialists,
        };
        let (agent, heard) = KiriAgent::start(config);
        let mut seen = Vec::new();
        until(&heard, |event| matches!(event, Suceso::Sesion(_)), &mut seen);
        agent.dice(Orden::Mensaje { texto: "/run".into(), imagenes: vec![] });
        until(&heard, |event| matches!(event, Suceso::FinTurno { .. }), &mut seen);
        let esc_count = esc_reqs.try_iter().count();
        assert_eq!(esc_count, 2, "expected one escalation per failed task");
        let after = parse_spec_tasks(&std::fs::read_to_string(&spec_path).unwrap());
        assert_eq!(after[0].status, SpecStatus::Blocked);
        assert_eq!(after[1].status, SpecStatus::Blocked);
        assert_eq!(after[2].status, SpecStatus::Pending, "task 3 must remain Pending after 2 consecutive failures");
        drop(agent);
        std::fs::remove_dir_all(root).ok();
    }
}
