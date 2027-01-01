//! Kiri Agent: a pure-Rust, zero-Node.js coding engine. It uses the direct client, the fixed five-tool
//! schema, the same specialist broker as chat modes (in process), and kiri's ordinary permission/events.

pub mod cancel;
pub mod client;
pub mod prompt;
pub mod tools;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use smol::channel::{Receiver, Sender};

use crate::crew::broker;
use crate::claves::TOKEN_PASS_MODELS;
use crate::motor::{
    Capacidades, ClasePermiso, DeSiempre, Modelo, OpcionPermiso, Orden, Permiso, Respuesta, Suceso,
};
use cancel::Cancel;
use client::{ClientConfig, StreamDelta};
use tools::{NativeTools, ToolOutput};

pub const ENGINE_ID: &str = "kiri-agent";
pub const ENGINE_NAME: &str = "Kiri Agent";
const MAX_REQUESTS_PER_TURN: usize = 250;
const MAX_CONSECUTIVE_READS: usize = 10;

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
        let specialists_json = crate::motor::harness::HarnessConfig::from_saved().broker_config_json();
        let specialists = serde_json::from_str(&specialists_json).unwrap_or_default();
        Self { root: root.into(), client: ClientConfig::for_model(model), specialists }
    }
}

/// Whether a model should default to Kiri Agent rather than the optional external OpenCode adapter.
pub fn is_native_default_model(model: &str) -> bool {
    if model.starts_with("ollama/") || model.starts_with("local/") || model.starts_with("llama.cpp/") || model.starts_with("llama/") {
        return true;
    }
    let bare = model.strip_prefix("vercel/").unwrap_or(model);
    TOKEN_PASS_MODELS.iter().any(|(id, _)| *id == bare) || bare == "z-ai/glm-5.4"
}

/// The models the native engine presents to kiri's model picker. Token Pass slugs speak directly
/// to the gateway; local Ollama models run on the same machine. No OpenCode adapter is used.
/// OpenCode/Claude/Codex adapters remain untouched.
pub fn models() -> Vec<Modelo> {
    TOKEN_PASS_MODELS
        .iter()
        .map(|(id, name)| Modelo {
            valor: (*id).into(),
            nombre: (*name).into(),
            detalle: "Kiri Agent · direct HTTP/SSE".into(),
            esfuerzos: client::supported_efforts(id).iter().map(|level| (*level).into()).collect(),
            antiguo: false,
            sin_abrir: false,
        })
        .collect()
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
        de_siempre: Some(DeSiempre { modelo: client::default_model().into(), esfuerzo: None }),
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

fn worker(
    config: AgentConfig,
    pending: mpsc::Receiver<Command>,
    events: Sender<Suceso>,
    answers: Arc<Answers>,
    cancel: Arc<Cancel>,
    session: String,
) {
    let emit = |event| events.send_blocking(event).is_ok();
    let AgentConfig { root, client, specialists } = config;
    let tools = match NativeTools::new(&root) {
        Ok(tools) => tools,
        Err(error) => {
            emit(Suceso::Cerrado(Some(error)));
            return;
        }
    };
    let mut client = client;
    let mut mode = PermissionMode::AskFirst;
    emit(Suceso::Lista(capabilities()));
    emit(Suceso::Sesion(session));
    emit(Suceso::Modelo(client.model.clone()));
    emit(Suceso::Esfuerzo(client.checked_effort().map(str::to_string)));
    let tools_schema = tools_schema();
    let mut history = vec![json!({"role":"system","content":prompt::system_prompt()})];
    while let Ok(command) = pending.recv() {
        match command {
            Command::Model(model) => {
                client.model = model.strip_prefix("vercel/").map(String::from).unwrap_or(model);
                emit(Suceso::Modelo(client.model.clone()));
                emit(Suceso::Esfuerzo(client.checked_effort().map(str::to_string)));
            }
            Command::Effort(effort) => {
                // This model does not support this value: it is dropped, never sent as a silent substitute.
                client.effort = effort.filter(|value| client::supported_efforts(&client.model).contains(&value.as_str()));
                emit(Suceso::Esfuerzo(client.effort.clone()));
            }
            Command::Mode(requested) => {
                mode = PermissionMode::from_order(&requested);
                emit(Suceso::Modo(mode.as_str().into()));
            }
            Command::Prompt(text) => {
                cancel.reset();
                let original_text = text.clone();
                let mut text = text;
                if substantive_coding_turn(&text)
                    && specialists.roles.get("plan").is_some_and(|target| !target.model.trim().is_empty())
                {
                    if cancel.is_stopped() {
                        emit(Suceso::FinTurno { error: None });
                        continue;
                    }
                    emit(Suceso::Texto("Planning with @plan...\n".into()));
                    emit(Suceso::FinTexto);
                    match broker::plan_task_at(&specialists, &original_text, &root) {
                        Ok(spec) if !spec.trim().is_empty() => {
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
                history.push(json!({"role":"user","content":text}));
                let result = run_turn(
                    &mut client,
                    &tools,
                    &mut history,
                    &tools_schema,
                    &events,
                    &answers,
                    &cancel,
                    mode,
                    &specialists,
                );
                if let Err(error) = result {
                    if error == client::STOPPED {
                        emit(Suceso::FinTurno { error: None });
                    } else {
                        emit(Suceso::FinTurno { error: Some(error) });
                    }
                }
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
fn is_safe_read_only_command(command: &str) -> bool {
    let command = command.trim();
    if command.is_empty() || command.contains(['|', '&', ';', '<', '>', '\n', '\r', '`']) || command.contains("$(") {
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
) -> Result<(), String> {
    let mut consecutive_reads = 0;
    for _ in 0..MAX_REQUESTS_PER_TURN {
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
        let assistant_tool_calls: Vec<Value> = result
            .tool_calls
            .iter()
            .map(|call| {
                json!({"id": call.id, "type":"function", "function":{"name": call.name, "arguments": call.arguments}})
            })
            .collect();
        history.push(json!({
            "role":"assistant",
            "content": result.text,
            "tool_calls": assistant_tool_calls
        }));
        if result.tool_calls.is_empty() {
            events.send_blocking(Suceso::FinTurno { error: None }).ok();
            return Ok(());
        }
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
            let output = match call.input() {
                Ok(input) => execute_tool(tools, specialists, answers, cancel, mode, events, call, &input),
                Err(error) => ToolOutput { text: error, error: true },
            };
            events
                .send_blocking(Suceso::Resultado { id: call.id.clone(), texto: output.text.clone(), error: output.error })
                .ok();
            history.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":output.text}));
        }
        let read_only = result.tool_calls.iter().all(|call| matches!(call.name.as_str(), "read_file" | "search_files"));
        if read_only {
            consecutive_reads += 1;
            if consecutive_reads >= MAX_CONSECUTIVE_READS {
                history.push(json!({"role":"user","content":"Stop reading files. You have enough context—apply the edits now."}));
            }
        } else {
            consecutive_reads = 0;
        }
    }
    Err(format!("native agent stopped after {MAX_REQUESTS_PER_TURN} requests without finishing"))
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
        return match broker::handle_tool_call(specialists, &call.name, input) {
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
        assert_eq!(deepseek.esfuerzos, ["low", "high", "max"]);
        assert!(deepseek.detalle.contains("Kiri Agent"));
        assert!(is_native_default_model("vercel/moonshotai/kimi-k3.1-pro"));
        assert!(is_native_default_model("ollama/ajax-9b"));
        assert!(!is_native_default_model("anthropic/claude-opus-5-6"));
        assert_eq!(capabilities().de_siempre.unwrap().modelo, client::default_model());
        let with_local = capabilities_with_local(&["ajax-9b".into()]);
        assert!(with_local.modelos.iter().any(|model| model.valor == "ollama/ajax-9b" && model.detalle.contains("local Ollama")));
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
        let (address, _request) = crate::claves::red::de_mentira::servidor(vec![(200, r#"{"choices":[{"message":{"content":"found src/main.rs"}}]}"#)]);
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
}
