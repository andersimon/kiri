//! La lengua común de las demás IA: el «Agent Client Protocol», versión 1.
//!
//! La hablan Antigravity, Copilot, OpenCode, Gemini y Grok, cada una desde su propio programa. Las formas de
//! los mensajes salen de https://agentclientprotocol.com/protocol (leído el 2026-12-26).

use crate::kept::Picture;
use crate::motor::with_images;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::discriminant;
use std::time::Duration;

use rust_i18n::t;
use serde_json::{Value, json};

use super::herramienta::{a_la_vista, recorta};
use super::shared::Wants;
use super::told::{AwayNo, not_in_away};
use super::{
    Capacidades, ClaseOpcion, ClasePermiso, DeSiempre, Lengua, Modelo, OpcionPermiso, Orden, OrdenDeIa,
    ONLY_IF_RISKY, PACIENCIA, Permiso, RESUME, Respuesta, SIN_PREGUNTAR, Suceso, cae_fuera, fuera, texto,
};
use crate::lleno::Lleno;
use crate::lock::away;
use crate::memory::server::Tools;
use crate::sistema;

/// What a client says for OpenCode to tell it what helpers do also after the turn, and how it then tells it.
const ASKS_FOR_HELPERS: &str = "opencode/child-session-updates";
const OF_A_HELPER: &str = "opencode/session/child_update";

/// Qué se estaba esperando con cada número de petición.
#[derive(Debug, Clone, PartialEq)]
enum Espera {
    Saludo,
    Sesion,
    Turno,
    /// The session of that helper is being closed.
    Closes(String),
    /// Un cambio, y cómo queda si contesta sin decirlo.
    Cambio(Suceso),
}

pub struct Acp {
    carpeta: String,
    retoma: Option<String>,
    /// It has said that it can take up a conversation from before.
    loads: bool,
    sesion: Option<String>,
    numero: u64,
    esperas: HashMap<u64, Espera>,
    /// Lo que se ha pedido y aún no puede salir: falta abrir la sesión, o que conteste a un cambio.
    esperan: VecDeque<Orden>,
    /// El cambio que se está esperando.
    cambio: Option<u64>,
    /// Con qué va, como lo ha dicho la última vez: el modelo, el modo y cuánto piensa.
    puesto: Vec<Suceso>,
    /// Permisos sin contestar: si se para, hay que contestarlos igualmente.
    pendientes: Vec<Value>,
    /// Lo que se sabe de cada herramienta: se anuncia, y luego va llegando a trozos.
    herramientas: HashMap<String, Value>,
    elegibles: Elegibles,
    /// The tools of the project's memory.
    memory: Option<Tools>,
    /// The program it talks to may serve other chats too.
    in_company: bool,
    /// The commands it has left running, which go on when the turn ends.
    behind: Vec<Behind>,
    /// It has left something running at some point, and may go on by itself because of it.
    left_some: bool,
    /// The tools it has opened by itself, outside any turn, and has not finished.
    open_by_itself: Vec<String>,
    /// What `/away` refuses, for one that is held to it (OpenCode, `lock/away/opencode.rs`).
    away: Option<away::Shared>,
    /// The steps refused, and why: of them it only says that the person declined.
    refused: HashMap<String, AwayNo>,
    /// Why, of what has been refused and it has not been told of yet.
    to_tell: Vec<AwayNo>,
    /// It was opened to ask kiri about everything (`hold_opencode`): what runs without kiri's yes cannot be held.
    asks_all: bool,
    /// The calls kiri has let run.
    let_through: HashSet<String>,
    /// The commands seen under way once.
    started: HashSet<String>,
    /// That something ran unasked has been said.
    sounded: bool,
    /// The number of a call that has been used again while held, and the name the call that has it now goes by here.
    again: HashMap<String, String>,
    /// The helpers at work, by their session, each with what it does. They go on when the turn ends.
    helpers: Vec<(String, String)>,
    /// Those set going in the turn that is on, or in the last one.
    of_this_turn: HashSet<String>,
}

/// A command left running. OpenCode says which process it is, and says nothing to kiri when it ends: it only goes on by
/// itself. So the process is looked at.
struct Behind {
    what: String,
    pid: u32,
    /// Windows gives the numbers out again: this tells it from another one.
    born: u64,
}

impl Behind {
    /// What a tool leaves running, if it says so.
    fn from_result(update: &Value, command: &str) -> Option<Self> {
        let pid = Self::said(update)?;
        Some(Self { what: command.into(), pid, born: sistema::nacio(pid)? })
    }

    /// The process of a command that it says it leaves running, which may have ended by now.
    fn said(update: &Value) -> Option<u32> {
        let about = &update["rawOutput"]["metadata"];
        // One that is waited for says it is running too, while it is.
        let left = texto(update, "status") == "completed" && texto(about, "status") == "running";
        about["pid"].as_u64().filter(|_| left)?.try_into().ok()
    }

    fn runs(&self) -> bool {
        sistema::nacio(self.pid) == Some(self.born)
    }
}

/// Con qué nombre se cambia el modelo, el modo y cuánto piensa: cada IA lo llama a su manera.
#[derive(Default)]
struct Elegibles {
    modelo: Option<String>,
    modo: Option<String>,
    esfuerzo: Option<String>,
    /// Los modos que tiene, con sus palabras.
    modos: Vec<String>,
}

impl Elegibles {
    /// Cómo llama ella a un modo de kiri: «acceptEdits» puede ser «accept-edits». Cuando no tiene que preguntar nada le
    /// contesta kiri, así que ella se queda preguntando. Claude's "Ask only if risky" is asking first too: an `auto` of
    /// theirs may ask nothing.
    fn a_su_manera(&self, modo: &str) -> String {
        let modo = if [SIN_PREGUNTAR, ONLY_IF_RISKY].contains(&modo) { "default" } else { modo };
        self.modos.iter().find(|suyo| mismo_modo(suyo, modo)).cloned().unwrap_or_else(|| modo.into())
    }
}

/// Los modos que kiri sabe nombrar.
const NUESTROS: [&str; 3] = ["default", "acceptEdits", "plan"];

fn mismo_modo(uno: &str, otro: &str) -> bool {
    let letras = |modo: &str| modo.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect::<String>();
    letras(uno) == letras(otro)
}

/// Un modo suyo, con el nombre de kiri si es de los que conoce.
fn a_nuestra_manera(suyo: &str) -> String {
    NUESTROS.into_iter().find(|modo| mismo_modo(modo, suyo)).unwrap_or(suyo).into()
}

impl Acp {
    pub fn nueva(carpeta: &str, retoma: Option<String>) -> Self {
        Self {
            carpeta: carpeta.into(),
            retoma,
            loads: false,
            sesion: None,
            numero: 0,
            esperas: HashMap::new(),
            esperan: VecDeque::new(),
            cambio: None,
            puesto: vec![],
            pendientes: vec![],
            herramientas: HashMap::new(),
            elegibles: Elegibles::default(),
            memory: None,
            in_company: false,
            behind: vec![],
            left_some: false,
            open_by_itself: vec![],
            away: None,
            refused: HashMap::new(),
            to_tell: vec![],
            asks_all: false,
            let_through: HashSet::new(),
            started: HashSet::new(),
            sounded: false,
            again: HashMap::new(),
            helpers: vec![],
            of_this_turn: HashSet::new(),
        }
    }

    fn hears(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>) {
        match linea.get("method").and_then(Value::as_str) {
            None => self.contesta(linea),
            Some("session/update") => (self.novedad(&linea["params"]["update"]), vec![]),
            Some("session/request_permission") => self.asks(linea),
            Some(OF_A_HELPER) => (self.helper(&linea["params"]), vec![]),
            Some(_) if linea.get("id").is_some() => {
                let no = json!({"jsonrpc": "2.0", "id": linea["id"],
                    "error": {"code": -32601, "message": "kiri does not do this"}});
                (vec![], vec![no])
            }
            Some(_) => (vec![], vec![]),
        }
    }

    /// OpenCode passes on the number the model gives a call, and some models begin again in each turn. So as a call
    /// begins, what was noted of its number is dropped; and while `/away` holds it, a number used before stands for a
    /// name of its own, or the chat would take the call for the step of the one before. The line, with that name.
    fn tells_apart<'a>(&mut self, linea: &'a Value) -> Cow<'a, Value> {
        let at = match linea["method"].as_str() {
            Some("session/request_permission") => "/params/toolCall/toolCallId",
            Some("session/update" | OF_A_HELPER) => "/params/update/toolCallId",
            _ => return Cow::Borrowed(linea),
        };
        let Some(number) = linea.pointer(at).and_then(Value::as_str) else { return Cow::Borrowed(linea) };
        if linea["params"]["update"]["sessionUpdate"] == "tool_call" {
            let used = self.again.contains_key(number) || self.herramientas.contains_key(number);
            if used && self.holds() {
                self.again.insert(number.into(), format!("{number}~{}", uuid::Uuid::new_v4().simple()));
            } else {
                self.again.remove(number);
            }
            let name = self.again.get(number).map_or(number, String::as_str);
            self.started.remove(name);
            self.let_through.remove(name);
            self.refused.remove(name);
        }
        let Some(name) = self.again.get(number) else { return Cow::Borrowed(linea) };
        let mut renamed = linea.clone();
        if let Some(number) = renamed.pointer_mut(at) {
            *number = json!(name);
        }
        Cow::Owned(renamed)
    }

    /// What is still running, if any of it has ended.
    fn some_ended(&mut self) -> Option<Suceso> {
        let before = self.behind.len();
        self.behind.retain(Behind::runs);
        (self.behind.len() < before).then(|| self.left_behind())
    }

    /// When something it left running ends, OpenCode goes on without a turn: it writes and uses tools.
    fn goes_on_by_itself(&mut self, update: &Value) -> Option<Suceso> {
        if !self.left_some || self.esperas.values().any(|waits| matches!(waits, Espera::Sesion | Espera::Turno)) {
            self.open_by_itself.clear();
            return None;
        }
        let what = texto(update, "sessionUpdate");
        if !matches!(what, "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update") {
            return None;
        }
        if what.starts_with("tool_call") {
            let tool = texto(update, "toolCallId");
            // The end of one from the turn before is no new work.
            if what == "tool_call_update" && !self.open_by_itself.iter().any(|open| open == tool) {
                return None;
            }
            self.open_by_itself.retain(|open| open != tool);
            if !matches!(texto(update, "status"), "completed" | "failed") {
                self.open_by_itself.push(tool.into());
            }
        }
        Some(Suceso::ByItself(!self.open_by_itself.is_empty()))
    }

    fn left_behind(&self) -> Suceso {
        Suceso::DeFondo(self.behind.iter().map(|one| one.what.clone()).collect())
    }

    pub fn with_memory(self, memory: Option<Tools>) -> Self {
        Self { memory, ..self }
    }

    /// Its program may serve other chats too (`shared.rs`): only OpenCode's does.
    pub fn in_company(self) -> Self {
        Self { in_company: true, ..self }
    }

    /// What it asks to run is judged by those limits while there are any, and what they refuse is answered no.
    /// `asks_all`: it has been opened to ask about everything.
    pub fn held_to(self, limits: away::Shared, asks_all: bool) -> Self {
        Self { away: Some(limits), asks_all, ..self }
    }

    /// How a helper stands, and what it does.
    fn helper(&mut self, said: &Value) -> Vec<Suceso> {
        let child = texto(said, "childSessionId");
        match texto(said, "type") {
            "status" => self.stands(child, said),
            "update" => self.does(child, &said["update"]),
            _ => vec![],
        }
    }

    /// `created` or `running`, a helper is at work, until it has `completed`, been `interrupted` or `failed`.
    fn stands(&mut self, child: &str, said: &Value) -> Vec<Suceso> {
        let (status, parent) = (texto(said, "status"), texto(said, "parentSessionId"));
        let now = self.sesion.as_deref() == Some(parent) || self.of_this_turn.contains(parent);
        if status == "created" && now && self.in_a_turn() {
            self.of_this_turn.insert(child.into());
        }
        let at = self.helpers.iter().position(|(one, _)| one == child);
        match (status, at) {
            ("created" | "running", None) => {
                let does = Some(texto(said, "title")).filter(|does| !does.is_empty()).map(String::from);
                self.helpers.push((child.into(), does.unwrap_or_else(|| t!("chat.a_helper").into_owned())));
                // What it does once this one ends, it does by itself.
                self.left_some = true;
            }
            ("completed" | "interrupted" | "failed", Some(at)) => _ = self.helpers.remove(at),
            _ => return vec![],
        }
        vec![self.at_work()]
    }

    /// With the turn on what a helper does is shown; after it, it is only watched. Not held, only what would be sent
    /// without asking how helpers stand is taken: what those of the turn that is on do.
    fn does(&mut self, child: &str, update: &Value) -> Vec<Suceso> {
        if self.in_a_turn() && (self.asks_all || self.of_this_turn.contains(child)) {
            return self.novedad(update);
        }
        if !self.asks_all || !matches!(texto(update, "sessionUpdate"), "tool_call" | "tool_call_update") {
            return vec![];
        }
        self.junta(update);
        self.ran_unasked(update).into_iter().collect()
    }

    fn in_a_turn(&self) -> bool {
        self.esperas.values().any(|waits| *waits == Espera::Turno)
    }

    fn at_work(&self) -> Suceso {
        Suceso::Helpers(self.helpers.iter().map(|(_, does)| does.clone()).collect())
    }

    /// The limits of an engine are not lifted while a helper of its is still at work under them.
    fn holds_a_helper(&self) -> bool {
        self.asks_all && !self.helpers.is_empty()
    }

    /// Whether what it asks is judged.
    fn holds(&self) -> bool {
        self.holds_a_helper() || self.away.as_ref().is_some_and(away::Shared::is_set)
    }

    /// Opened to ask about everything, a tool that runs without kiri's yes cannot be held: said once, with what it ran.
    fn ran_unasked(&mut self, update: &Value) -> Option<Suceso> {
        let watched = self.asks_all && !self.sounded && self.away.as_ref().is_some_and(away::Shared::is_set);
        let id = texto(update, "toolCallId");
        if !watched || texto(update, "sessionUpdate") != "tool_call_update" || self.let_through.contains(id) {
            return None;
        }
        let call = self.herramientas.get(id)?;
        let tool = texto(call, "name");
        let ran = match texto(update, "status") {
            "completed" => true,
            // A command is said to be under way as it is called, before it asks, and again once it has started.
            "in_progress" => tool == "shell" && !self.started.insert(id.into()),
            _ => false,
        };
        if !ran || away::runs_without_asking(tool, &call["rawInput"], update) {
            return None;
        }
        self.sounded = true;
        Some(Suceso::RanUnasked(what_ran(tool, &call["rawInput"])))
    }

    /// A request to run something. One `/away` does not let through is answered here, and nobody is asked.
    fn asks(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>) {
        let call = &linea["params"]["toolCall"];
        let why = self.away.as_ref().and_then(|limits| match self.holds_a_helper() {
            true => limits.still_refuses_request(call, &self.carpeta),
            false => limits.refuses_request(call, &self.carpeta),
        });
        let mut events = self.permiso(linea);
        let Some(why) = why else { return (events, vec![]) };
        let Some(Suceso::Permiso(permit)) = events.pop() else { return (events, vec![]) };
        self.refused.extend(permit.paso.clone().map(|step| (step, why)));
        if !self.to_tell.contains(&why) {
            self.to_tell.push(why);
        }
        let reject = permit.opciones.iter().find(|one| one.clase == ClaseOpcion::Negar).map(|one| one.id.clone());
        (events, vec![self.answered(&linea["id"], reject)])
    }

    /// The answer to a request: that option of it, or none.
    fn answered(&mut self, id: &Value, chosen: Option<String>) -> Value {
        self.pendientes.retain(|waiting| waiting != id);
        let outcome = match chosen {
            Some(option) => json!({"outcome": "selected", "optionId": option}),
            None => json!({"outcome": "cancelled"}),
        };
        json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
    }

    /// Of a step `/away` refused, why it did not run, in place of what the program says.
    fn saying_why(&self, mut events: Vec<Suceso>) -> Vec<Suceso> {
        for event in &mut events {
            if let Suceso::Resultado { id, texto, error: true } = event
                && let Some(why) = self.refused.get(id)
            {
                *texto = not_in_away(*why).into();
            }
        }
        events
    }

    fn pide(&mut self, metodo: &str, datos: Value, espera: Espera) -> Value {
        self.numero += 1;
        self.esperas.insert(self.numero, espera);
        json!({"jsonrpc": "2.0", "id": self.numero, "method": metodo, "params": datos})
    }

    fn cambia(&mut self, metodo: &str, datos: Value, queda: Suceso) -> Vec<Value> {
        let pide = self.pide(metodo, datos, Espera::Cambio(queda));
        self.cambio = Some(self.numero);
        vec![pide]
    }

    /// Lo que se ha pedido sale en orden, y detrás de un cambio no sale nada hasta que conteste: de él depende
    /// cuánto se puede pensar, y un mensaje lo contestaría el modelo de antes.
    fn suelta(&mut self) -> Vec<Value> {
        let mut salen = vec![];
        while self.abierta() && self.cambio.is_none() {
            let Some(orden) = self.esperan.pop_front() else { break };
            salen.extend(self.en_su_lengua(orden));
        }
        salen
    }

    fn contesta(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>) {
        let id = linea["id"].as_u64();
        let espera = id.and_then(|id| self.esperas.remove(&id));
        // Puede llegar cuando ya no se le esperaba: lo que dice vale igual.
        self.cambio = self.cambio.filter(|cambio| Some(*cambio) != id);
        if let Some(error) = linea.get("error") {
            return self.dice_que_no(espera, error_en_claro(error));
        }
        let resultado = &linea["result"];
        match espera {
            Some(Espera::Saludo) => {
                let sabe_retomar = resultado["agentCapabilities"]["loadSession"] == true;
                self.loads = sabe_retomar;
                let carpeta = self.carpeta.clone();
                let servers = self.memory.as_ref().map_or_else(|| json!([]), Tools::for_the_rest);
                let servers = crate::motor::harness::HarnessConfig::from_saved().merge_acp_servers(servers);
                let pedido = match self.retoma.clone().filter(|_| sabe_retomar) {
                    Some(sesion) => {
                        self.sesion = Some(sesion.clone());
                        self.pide(
                            "session/load",
                            json!({"sessionId": sesion, "cwd": carpeta, "mcpServers": servers}),
                            Espera::Sesion,
                        )
                    }
                    None => self.pide(
                        "session/new",
                        json!({"cwd": carpeta, "mcpServers": servers}),
                        Espera::Sesion,
                    ),
                };
                (vec![], vec![pedido])
            }
            Some(Espera::Sesion) => {
                let nueva = resultado["sessionId"].as_str();
                if let Some(sesion) = nueva {
                    self.sesion = Some(sesion.into());
                }
                let (modelos, mut puesto) = self.apunta_elegibles(resultado);
                if self.esperan.iter().any(|orden| matches!(orden, Orden::Modo(_))) {
                    // Se abre con el suyo, pero la persona ya ha elegido otro.
                    puesto.retain(|suceso| !matches!(suceso, Suceso::Modo(_)));
                }
                // Una nueva se abre sin haberle pedido nada: eso va después.
                let de_siempre = nueva.and_then(|_| lo_que_dice(&puesto));
                let mut sucesos = vec![Suceso::Lista(Capacidades { modelos, de_siempre, ..Default::default() })];
                sucesos.extend(self.sesion.clone().map(Suceso::Sesion));
                sucesos.extend(puesto);
                (sucesos, self.suelta())
            }
            Some(Espera::Turno) => {
                let error = match texto(resultado, "stopReason") {
                    "refusal" => Some(t!("engine.refused").into_owned()),
                    "max_tokens" => Some(t!("engine.max_tokens").into_owned()),
                    "max_turn_requests" => Some(t!("engine.max_turns").into_owned()),
                    _ => None,
                };
                (vec![Suceso::FinTexto, Suceso::FinTurno { error }], vec![])
            }
            Some(Espera::Closes(child)) => {
                // Closed, it is not at work, whether or not how it stands is ever said.
                let before = self.helpers.len();
                self.helpers.retain(|(one, _)| *one != child);
                ((self.helpers.len() < before).then(|| self.at_work()).into_iter().collect(), vec![])
            }
            Some(Espera::Cambio(queda)) => {
                let mut sucesos = self.como_ha_quedado(resultado);
                if sucesos.is_empty() {
                    sucesos = self.pone(queda);
                }
                (sucesos, self.suelta())
            }
            None => (vec![], vec![]),
        }
    }

    fn dice_que_no(&mut self, a: Option<Espera>, dicho: String) -> (Vec<Suceso>, Vec<Value>) {
        match a {
            Some(Espera::Turno) => (vec![Suceso::FinTurno { error: Some(dicho) }], vec![]),
            Some(Espera::Saludo | Espera::Sesion) => (vec![Suceso::Cerrado(Some(dicho))], vec![]),
            Some(Espera::Cambio(pedido)) => {
                if matches!(pedido, Suceso::Modelo(_)) {
                    // Lo que iba a pensar se había elegido para ese.
                    let suyo = |orden: &&Orden| matches!(orden, Orden::Esfuerzo(_));
                    self.esperan.drain(..self.esperan.iter().take_while(suyo).count());
                }
                // Sigue con lo que llevaba.
                let mut sucesos = vec![Suceso::Aviso(dicho), Suceso::Rechaza(Box::new(pedido))];
                sucesos.extend(self.puesto.clone());
                (sucesos, self.suelta())
            }
            Some(Espera::Closes(_)) | None => (vec![Suceso::Aviso(dicho)], vec![]),
        }
    }

    /// Al cambiar algo lo cuenta todo otra vez: con otro modelo puede no pensar lo mismo.
    fn como_ha_quedado(&mut self, datos: &Value) -> Vec<Suceso> {
        let (modelos, mut sucesos) = self.apunta_elegibles(datos);
        if !modelos.is_empty() {
            sucesos.push(Suceso::Lista(Capacidades { modelos, ..Default::default() }));
        }
        sucesos
    }

    /// Ha cambiado una cosa sola.
    fn pone(&mut self, una: Suceso) -> Vec<Suceso> {
        self.puesto.retain(|otra| discriminant(otra) != discriminant(&una));
        self.puesto.push(una.clone());
        vec![una]
    }

    /// Qué modelos tiene y con qué va. Vienen de una lista de opciones o, en programas más viejos, sueltos.
    fn apunta_elegibles(&mut self, datos: &Value) -> (Vec<Modelo>, Vec<Suceso>) {
        let (mut modelos, mut niveles, mut piensa, mut puesto) = (vec![], vec![], None, vec![]);
        let opciones = datos["configOptions"].as_array();
        if opciones.is_some() {
            // Las cuenta todas cada vez: si falta cuánto piensa, con este modelo no se elige.
            self.elegibles.esfuerzo = None;
        }
        for opcion in opciones.into_iter().flatten() {
            let id = texto(opcion, "id").to_string();
            let actual = texto(opcion, "currentValue");
            match texto(opcion, "category") {
                "model" => {
                    self.elegibles.modelo = Some(id);
                    modelos = opciones_planas(&opcion["options"]);
                    puesto.push(Suceso::Modelo(actual.into()));
                }
                "mode" => {
                    self.elegibles.modo = Some(id);
                    self.elegibles.modos = opciones_planas(&opcion["options"]).into_iter().map(|modo| modo.valor).collect();
                    puesto.push(Suceso::Modo(a_nuestra_manera(actual)));
                }
                "thought_level" => {
                    self.elegibles.esfuerzo = Some(id);
                    niveles = opciones_planas(&opcion["options"]).into_iter().map(|nivel| nivel.valor).collect();
                    piensa = Some(actual.to_string());
                }
                _ => {}
            }
        }
        if opciones.is_some() {
            puesto.push(Suceso::Esfuerzo(piensa));
        }
        if modelos.is_empty() {
            modelos = datos["models"]["availableModels"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| Modelo {
                    valor: texto(m, "modelId").into(),
                    nombre: texto(m, "name").into(),
                    detalle: texto(m, "description").into(),
                    ..Default::default()
                })
                .collect();
            if let Some(actual) = datos["models"]["currentModelId"].as_str() {
                puesto.push(Suceso::Modelo(actual.into()));
            }
        }
        // Lo que se puede pensar no lo dice modelo a modelo, sino para el que está puesto.
        let en_uso = puesto.iter().find_map(|una| if let Suceso::Modelo(valor) = una { Some(valor) } else { None });
        for modelo in &mut modelos {
            modelo.sin_abrir = Some(&modelo.valor) != en_uso;
            if !modelo.sin_abrir {
                modelo.esfuerzos = niveles.clone();
            }
        }
        for una in &puesto {
            self.pone(una.clone());
        }
        (modelos, puesto)
    }

    fn novedad(&mut self, novedad: &Value) -> Vec<Suceso> {
        if texto(novedad, "sessionUpdate") == "usage_update" {
            return lleno(novedad).into_iter().collect();
        }
        // Al retomar, vuelve a contar toda la conversación: eso ya está en pantalla.
        if self.esperas.values().any(|e| *e == Espera::Sesion) {
            return vec![];
        }
        match texto(novedad, "sessionUpdate") {
            "agent_message_chunk" => vec![Suceso::Texto(texto(&novedad["content"], "text").into())],
            "agent_thought_chunk" => {
                vec![Suceso::Pensando(texto(&novedad["content"], "text").into())]
            }
            "tool_call" => {
                let mut sucesos = vec![Suceso::FinTexto];
                sucesos.extend(self.junta(novedad).2);
                sucesos.extend(resultado(novedad));
                sucesos
            }
            "tool_call_update" => {
                let (_, input, shown) = self.junta(novedad);
                let mut sucesos: Vec<Suceso> = shown.into_iter().collect();
                sucesos.extend(self.saying_why(resultado(novedad)));
                sucesos.extend(self.ran_unasked(novedad));
                self.left_some |= Behind::said(novedad).is_some();
                if let Some(one) = Behind::from_result(novedad, texto(&input, "command"))
                    && !self.behind.iter().any(|known| (known.pid, known.born) == (one.pid, one.born))
                {
                    self.behind.push(one);
                    sucesos.push(self.left_behind());
                }
                sucesos
            }
            "plan" => {
                let pasos: Vec<Value> = novedad["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|p| json!({"content": p["content"], "status": p["status"]}))
                    .collect();
                vec![Suceso::Herramienta {
                    id: "plan".into(),
                    nombre: "TodoWrite".into(),
                    entrada: json!({"todos": pasos}),
                }]
            }
            "available_commands_update" => {
                let ordenes = novedad["availableCommands"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| OrdenDeIa {
                        nombre: texto(c, "name").into(),
                        detalle: texto(c, "description").into(),
                        pide: texto(&c["input"], "hint").into(),
                        ..Default::default()
                    })
                    .collect();
                vec![Suceso::Lista(Capacidades { ordenes, ..Default::default() })]
            }
            "current_mode_update" => self.pone(Suceso::Modo(a_nuestra_manera(texto(novedad, "currentModeId")))),
            "config_option_update" => self.como_ha_quedado(novedad),
            "notice" => vec![Suceso::Aviso(texto(novedad, "title").into())],
            _ => vec![],
        }
    }

    /// Junta lo que va diciendo de una herramienta: cada aviso trae solo lo que ha cambiado, y el
    /// permiso muchas veces solo un título. Si con eso cambia lo que se enseña, sale otra vez.
    fn junta(&mut self, llamada: &Value) -> (String, Value, Option<Suceso>) {
        let id = texto(llamada, "toolCallId").to_string();
        if id.is_empty() {
            let (nombre, entrada) = traduce(llamada);
            return (nombre, entrada, None);
        }
        let antes = self.herramientas.get(&id).map(traduce);
        let junto = self.herramientas.entry(id.clone()).or_insert_with(|| json!({}));
        for clave in ["name", "title", "kind", "rawInput", "locations", "content"] {
            let nuevo = &llamada[clave];
            // Lo que va escribiendo no se guarda, ni borra los cambios de archivos que ya había dicho.
            if !nuevo.is_null() && (clave != "content" || diferencias(nuevo).next().is_some()) {
                junto[clave] = nuevo.clone();
            }
        }
        let (nombre, entrada) = traduce(junto);
        let sale = (antes.as_ref() != Some(&(nombre.clone(), entrada.clone())))
            .then(|| Suceso::Herramienta { id, nombre: nombre.clone(), entrada: entrada.clone() });
        (nombre, entrada, sale)
    }

    fn permiso(&mut self, linea: &Value) -> Vec<Suceso> {
        self.pendientes.push(linea["id"].clone());
        let llamada = &linea["params"]["toolCall"];
        let anunciada = self.herramientas.contains_key(texto(llamada, "toolCallId"));
        let (herramienta, entrada, sale) = self.junta(llamada);
        let opciones = linea["params"]["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| {
                // A nameless one gets the usual English words, which the card shows in the person's language.
                let (clase, de_serie) = match texto(o, "kind") {
                    "allow_once" => (ClaseOpcion::Permitir, "allow"),
                    "reject_once" => (ClaseOpcion::Negar, "no"),
                    "reject_always" => (ClaseOpcion::NegarSiempre, "reject always"),
                    // Si es de una clase que no se conoce, que no salga nunca por un atajo.
                    _ => (ClaseOpcion::PermitirSiempre, "always allow"),
                };
                let nombre = Some(texto(o, "name")).filter(|n| !n.is_empty()).unwrap_or(de_serie);
                OpcionPermiso::nueva(texto(o, "optionId"), nombre, clase)
            })
            .collect();
        let mut rutas = vec![texto(&entrada, "file_path")];
        rutas.extend(entrada["archivos"].as_array().into_iter().flatten().map(|a| texto(a, "ruta")));
        let sale_fuera = rutas.iter().any(|ruta| !ruta.is_empty() && cae_fuera(ruta, &self.carpeta));
        let permiso = Suceso::Permiso(Permiso {
            paso: Some(texto(llamada, "toolCallId").to_string()).filter(|paso| !paso.is_empty()),
            id: linea["id"].to_string(),
            herramienta,
            de: None,
            avisos: if sale_fuera { vec![fuera()] } else { vec![] },
            entrada,
            opciones,
            clase: ClasePermiso::Accion,
            delicado: false,
            held: false,
            para_contestar: Value::Null,
        });
        // La que nunca se anunció no se cuenta aparte: puede que solo exista para preguntar.
        sale.filter(|_| anunciada).into_iter().chain([permiso]).collect()
    }
}

impl Lengua for Acp {
    fn abierta(&self) -> bool {
        self.sesion.is_some() && !self.esperas.values().any(|e| matches!(e, Espera::Saludo | Espera::Sesion))
    }

    fn resumes(&self) -> bool {
        self.loads
    }

    /// One held for `/away` has a process to itself. So has one without memory, which could be left with another's.
    fn shares(&self) -> Option<Wants> {
        let chat = self.memory.as_ref()?.args.clone();
        (self.in_company && !self.asks_all).then(|| Wants { chat, takes_up: self.retoma.clone() })
    }

    fn saludo(&mut self) -> Vec<Value> {
        let mut datos = json!({
            "protocolVersion": 1,
            // Leer y escribir lo hace ella por su cuenta: aquí no se promete lo que no se hace.
            "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
            "clientInfo": {"name": "kiri", "title": "kiri", "version": env!("CARGO_PKG_VERSION")},
        });
        // Only OpenCode is given limits, and only so does it say how its helpers stand, which go on after a turn.
        if self.away.is_some() {
            datos["clientCapabilities"]["_meta"] = json!({ASKS_FOR_HELPERS: true});
        }
        vec![self.pide("initialize", datos, Espera::Saludo)]
    }

    fn oye(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>) {
        let linea = &*self.tells_apart(linea);
        // Before anything else: at the end of a turn it decides whether the chat can be refreshed.
        let ended = self.some_ended();
        // What a helper does is not this one going on by itself.
        let update = if linea["method"] == OF_A_HELPER { &Value::Null } else { &linea["params"]["update"] };
        let by_itself = self.goes_on_by_itself(update);
        let (events, asks) = self.hears(linea);
        (ended.into_iter().chain(by_itself).chain(events).collect(), asks)
    }

    fn dice(&mut self, orden: Orden) -> Vec<Value> {
        match orden {
            Orden::Mensaje { .. } | Orden::Resume | Orden::Modelo(_) | Orden::Esfuerzo(_) | Orden::Modo(_) => {
                self.esperan.push_back(orden);
                self.suelta()
            }
            // A un permiso se le contesta en el acto, y parar no espera a nada.
            _ => self.en_su_lengua(orden),
        }
    }

    fn paciencia(&self) -> Option<Duration> {
        self.cambio.map(|_| PACIENCIA)
    }

    fn se_cansa(&mut self) -> (Vec<Suceso>, Vec<Value>) {
        let esperaban = std::mem::take(&mut self.esperan);
        let salen = esperaban.into_iter().flat_map(|orden| self.en_su_lengua(orden)).collect();
        self.cambio = None;
        (self.puesto.clone(), salen)
    }
}

impl Acp {
    fn en_su_lengua(&mut self, orden: Orden) -> Vec<Value> {
        let Some(sesion) = self.sesion.clone().filter(|_| self.abierta()) else { return vec![] };
        match orden {
            Orden::Mensaje { texto, imagenes } => {
                let mut partes: Vec<Value> = imagenes
                    .iter()
                    .map(|i| json!({"type": "image", "mimeType": i.tipo, "data": i.base64}))
                    .collect();
                // Before what is sent, why what was refused did not run. An order goes alone.
                if !texto.starts_with('/') {
                    let told = self.to_tell.drain(..).map(|why| json!({"type": "text", "text": not_in_away(why)}));
                    partes.extend(told);
                }
                if !texto.is_empty() {
                    partes.push(json!({"type": "text", "text": texto}));
                }
                let datos = json!({"sessionId": sesion, "prompt": partes});
                self.of_this_turn.clear();
                vec![self.pide("session/prompt", datos, Espera::Turno)]
            }
            Orden::Responder { permiso, respuesta } => {
                let id: Value = serde_json::from_str(&permiso.id).unwrap_or(Value::Null);
                let elegida = match respuesta {
                    Respuesta::Opcion(opcion) => Some(opcion),
                    _ => permiso
                        .opciones
                        .iter()
                        .find(|o| o.clase == ClaseOpcion::Negar)
                        .map(|o| o.id.clone()),
                };
                let lets = permiso.opciones.iter().any(|one| {
                    Some(&one.id) == elegida.as_ref()
                        && matches!(one.clase, ClaseOpcion::Permitir | ClaseOpcion::PermitirSiempre)
                });
                if lets {
                    self.let_through.extend(permiso.paso.clone());
                }
                vec![self.answered(&id, elegida)]
            }
            Orden::Interrumpir => {
                let mut salen = self.adelanta_el_mensaje();
                salen.extend(std::mem::take(&mut self.pendientes).into_iter().map(|id| {
                    json!({"jsonrpc": "2.0", "id": id,
                        "result": {"outcome": {"outcome": "cancelled"}}})
                }));
                salen.push(json!({"jsonrpc": "2.0", "method": "session/cancel",
                    "params": {"sessionId": sesion}}));
                salen
            }
            // El protocolo no cuenta si algo se queda de fondo, ni deja escribir a mitad de un turno.
            // It has no way to be asked, so they are closed: OpenCode sees that they have ended. A helper is stopped by
            // closing its session, as stopping the turn does not reach it.
            Orden::PararFondo => {
                self.behind.iter().filter(|one| one.runs()).for_each(|one| sistema::closes_with_its_own(one.pid, one.born));
                let helpers: Vec<String> = self.helpers.iter().map(|(child, _)| child.clone()).collect();
                let closes = |child: String| self.pide("session/close", json!({"sessionId": child}), Espera::Closes(child));
                helpers.into_iter().map(closes).collect()
            }
            Orden::ParaUno(_) | Orden::Movil(_) | Orden::Conexiones(_) | Orden::AMitad { .. } | Orden::Retira(_) => vec![],
            Orden::Resume => self.en_su_lengua(Orden::Mensaje { texto: RESUME.into(), imagenes: vec![] }),
            Orden::Modelo(modelo) => {
                let (metodo, datos) = match &self.elegibles.modelo {
                    Some(id) => (
                        "session/set_config_option",
                        json!({"sessionId": sesion, "configId": id, "value": modelo}),
                    ),
                    None => {
                        ("session/set_model", json!({"sessionId": sesion, "modelId": modelo}))
                    }
                };
                self.cambia(metodo, datos, Suceso::Modelo(modelo))
            }
            Orden::Esfuerzo(nivel) => {
                let Some(id) = self.elegibles.esfuerzo.clone() else { return vec![] };
                let datos = json!({"sessionId": sesion, "configId": id, "value": nivel});
                self.cambia("session/set_config_option", datos, Suceso::Esfuerzo(Some(nivel)))
            }
            Orden::Modo(modo) => {
                let suyo = self.elegibles.a_su_manera(&modo);
                let (metodo, datos) = match &self.elegibles.modo {
                    Some(id) => (
                        "session/set_config_option",
                        json!({"sessionId": sesion, "configId": id, "value": suyo}),
                    ),
                    None => ("session/set_mode", json!({"sessionId": sesion, "modeId": suyo})),
                };
                self.cambia(metodo, datos, Suceso::Modo(a_nuestra_manera(&suyo)))
            }
        }
    }

    /// Un mensaje que espera a un cambio sale ya: si no, se pondría con él después de haberle dicho que pare.
    fn adelanta_el_mensaje(&mut self) -> Vec<Value> {
        let es_mensaje = |orden: &Orden| matches!(orden, Orden::Mensaje { .. } | Orden::Resume);
        let mensaje = self.esperan.iter().position(es_mensaje).and_then(|ix| self.esperan.remove(ix));
        mensaje.map(|mensaje| self.en_su_lengua(mensaje)).unwrap_or_default()
    }
}

/// Lo que lleva y lo que le cabe. Si al llenarse resume ella sola, la lengua común no lo dice.
fn lleno(novedad: &Value) -> Option<Suceso> {
    Lleno::nuevo(novedad["used"].as_u64()?, novedad["size"].as_u64()?, false).map(Suceso::Lleno)
}

/// Con qué modelo ha dicho que está y cuánto piensa.
fn lo_que_dice(sucesos: &[Suceso]) -> Option<DeSiempre> {
    let modelo = sucesos.iter().find_map(|suceso| if let Suceso::Modelo(m) = suceso { Some(m.clone()) } else { None });
    let esfuerzo = sucesos.iter().find_map(|suceso| if let Suceso::Esfuerzo(n) = suceso { n.clone() } else { None });
    Some(DeSiempre { modelo: modelo?, esfuerzo })
}

/// Las opciones pueden venir sueltas o por grupos.
fn opciones_planas(opciones: &Value) -> Vec<Modelo> {
    opciones
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|o| match o["options"].as_array() {
            Some(grupo) => grupo.clone(),
            None => vec![o.clone()],
        })
        .map(|o| Modelo {
            valor: texto(&o, "value").into(),
            nombre: texto(&o, "name").into(),
            detalle: texto(&o, "description").into(),
            ..Default::default()
        })
        .collect()
}

fn error_en_claro(error: &Value) -> String {
    let dicho = texto(error, "message");
    if error["code"] == -32000 || dicho.contains("uthenticat") {
        return super::FALTA_ENTRAR.into();
    }
    let detalle = match &error["data"] {
        Value::String(detalle) => detalle.clone(),
        otro => texto(otro, "details").to_string(),
    };
    [dicho, &detalle].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(": ")
}

/// Los cambios de archivos que trae el contenido de una herramienta.
fn diferencias(contenido: &Value) -> impl Iterator<Item = &Value> {
    contenido.as_array().into_iter().flatten().filter(|c| texto(c, "type") == "diff")
}

/// Le pone el nombre de siempre al dato principal, si no lo trae ya: lo que tenga con otro nombre, o el título.
fn pon(entrada: &mut Value, clave: &str, otros: &[&str], si_no: &str) {
    if entrada[clave].is_string() {
        return;
    }
    let suyo = otros.iter().find(|otro| entrada[**otro].is_string());
    let valor = suyo.and_then(|otro| entrada.as_object_mut()?.remove(*otro));
    entrada[clave] = valor.unwrap_or_else(|| json!(si_no));
}

/// Los archivos que cambia de sitio un «patch» de OpenCode, que solo lo dice ahí.
fn los_que_mueve(parche: &str) -> Value {
    let (mut de, mut movidos) = (None, vec![]);
    for linea in parche.lines() {
        if let Some(ruta) = linea.strip_prefix("*** Update File: ") {
            de = Some(ruta.trim());
        } else if let (Some(a), Some(de)) = (linea.strip_prefix("*** Move to: "), de) {
            movidos.push(json!({"de": de, "a": a.trim()}));
        }
    }
    json!(movidos)
}

/// Pasa sus herramientas a los nombres que ya sabe contar `herramienta.rs`, sin perder nada de lo
/// que trae: lo que aquí no se entienda, la tarjeta del permiso lo enseña tal cual.
fn traduce(llamada: &Value) -> (String, Value) {
    let titulo = texto(llamada, "title");
    let archivos: Vec<Value> = diferencias(&llamada["content"])
        .map(|diff| {
            let clase = if diff["oldText"].is_null() { "nuevo" } else { "cambia" };
            json!({"ruta": diff["path"], "clase": clase, "antes": diff["oldText"], "ahora": diff["newText"],
                "parche": diff["newText"]})
        })
        .collect();
    let sitios: Vec<&str> =
        llamada["locations"].as_array().into_iter().flatten().map(|l| texto(l, "path")).filter(|p| !p.is_empty()).collect();
    if let Some(primero) = archivos.first() {
        let mut entrada = json!({"file_path": primero["ruta"], "archivos": archivos});
        // Al mover un archivo, el cambio solo dice el sitio nuevo: el de antes está aquí.
        if sitios.len() > archivos.len() {
            entrada["sitios"] = json!(sitios);
            entrada["movidos"] = los_que_mueve(texto(&llamada["rawInput"], "patchText"));
        }
        return ("Edit".into(), entrada);
    }
    let mut entrada = match &llamada["rawInput"] {
        Value::Null => json!({}),
        suelta if !suelta.is_object() => json!({"entrada": suelta}),
        entera => entera.clone(),
    };
    const RUTAS: [&str; 5] = ["path", "filePath", "filepath", "absolute_path", "file"];
    let sitio = sitios.first().copied().unwrap_or(titulo);
    let nombre = match texto(llamada, "kind") {
        "read" => {
            pon(&mut entrada, "file_path", &RUTAS, sitio);
            "Read"
        }
        "edit" => {
            pon(&mut entrada, "file_path", &RUTAS, sitio);
            if sitios.len() > 1 {
                entrada["sitios"] = json!(sitios);
            }
            // Con los nombres de siempre se ve qué va a cambiar antes de que cuente cómo ha quedado.
            for (suyo, el_de_siempre) in [("oldString", "old_string"), ("newString", "new_string"), ("replaceAll", "replace_all")] {
                if let Some(valor) = entrada.as_object_mut().and_then(|entrada| entrada.remove(suyo)) {
                    entrada[el_de_siempre] = valor;
                }
            }
            if entrada["content"].is_string() && entrada["old_string"].is_null() { "Write" } else { "Edit" }
        }
        "delete" if !sitios.is_empty() => {
            entrada["archivos"] = sitios.iter().map(|ruta| json!({"ruta": ruta, "clase": "borra"})).collect();
            entrada["file_path"] = json!(sitios[0]);
            "Edit"
        }
        "execute" => {
            if let Value::Array(partes) = &entrada["command"] {
                let partes = partes.iter().map(|parte| match parte.as_str() {
                    Some(parte) if parte.contains(char::is_whitespace) => format!("\"{parte}\""),
                    Some(parte) => parte.to_string(),
                    None => parte.to_string(),
                });
                entrada["command"] = json!(partes.collect::<Vec<_>>().join(" "));
            }
            let dicha = ["command", "cmd"].iter().any(|clave| entrada[*clave].is_string());
            pon(&mut entrada, "command", &["cmd"], titulo);
            // Con la orden a la vista, el título es su explicación.
            if dicha && entrada["description"].is_null() && !titulo.is_empty() && entrada["command"] != titulo {
                entrada["description"] = json!(titulo);
            }
            "Bash"
        }
        "search" => {
            pon(&mut entrada, "pattern", &["query", "regex"], titulo);
            "Grep"
        }
        "fetch" => {
            pon(&mut entrada, "url", &["uri"], titulo);
            "WebFetch"
        }
        _ => titulo,
    };
    (nombre.to_string(), entrada)
}

/// What a call ran, short: its command, or its tool and file.
fn what_ran(tool: &str, input: &Value) -> String {
    let path = input["path"].as_str().or(input["filePath"].as_str());
    let what = match (input["command"].as_str(), path) {
        (Some(command), _) => command.lines().next().unwrap_or_default().to_string(),
        (None, Some(path)) => format!("{tool} {path}"),
        (None, None) => tool.to_string(),
    };
    recorta(&a_la_vista(&what), 100)
}

/// How it ended, and the images it answered with.
fn resultado(novedad: &Value) -> Vec<Suceso> {
    let estado = texto(novedad, "status");
    if !matches!(estado, "completed" | "failed") {
        return vec![];
    }
    let trozos: Vec<&str> = novedad["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| texto(c, "type") == "content")
        .map(|c| texto(&c["content"], "text"))
        .filter(|t| !t.is_empty())
        .collect();
    let id = texto(novedad, "toolCallId");
    let parts = novedad["content"].as_array().into_iter().flatten().map(|c| &c["content"]);
    let parts = parts.filter(|part| texto(part, "type") == "image");
    let images = parts.filter_map(|part| Picture::from_base64(texto(part, "data")));
    let result = Suceso::Resultado { id: id.into(), texto: trozos.join("\n"), error: estado == "failed" };
    [result].into_iter().chain(with_images(id, images)).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::motor::DeQuien;
    use crate::motor::herramienta::{self, Como};

    /// Una IA de mentira ya saludada y con la sesión abierta.
    fn lista() -> Acp {
        let mut acp = Acp::nueva("C:\\x", None);
        acp.saludo();
        let (_, pide) = acp.oye(&json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}));
        assert_eq!(pide[0]["method"], "session/new");
        acp.oye(&json!({"id":2,"result":{"sessionId":"s1"}}));
        acp
    }

    /// As OpenCode 2.6.7 says it (heard on 2026-12-30).
    #[test]
    fn a_command_left_running_is_told_until_it_ends() {
        let opens = || {
            let mut order = crate::motor::orden_sin_ventana("ping".as_ref());
            order.args(["-n", "60", "127.0.0.1"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
            order.spawn().unwrap()
        };
        let update = |id: &str, said: Value| {
            let mut update = json!({"sessionUpdate":"tool_call_update","toolCallId":id,"kind":"execute"});
            update.as_object_mut().unwrap().extend(said.as_object().unwrap().clone());
            json!({"method":"session/update","params":{"update":update}})
        };
        let result = |status: &str, about: &str, pid: u32| {
            json!({"status":status,"rawOutput":{"metadata":{"status":about,"truncated":false,"shellID":"sh_1","pid":pid}}})
        };
        let told = |events: &[Suceso]| events.iter().find_map(|event| if let Suceso::DeFondo(what) = event { Some(what.clone()) } else { None });
        let (mut watches, mut serves) = (opens(), opens());
        let mut acp = lista();
        acp.oye(&update("c1", json!({"status":"in_progress","rawInput":{"command":"watch the batch","background":true}})));
        // One that is waited for, and one that has already ended, leave nothing behind.
        assert_eq!(told(&acp.oye(&update("c0", result("in_progress", "running", watches.id()))).0), None);
        assert_eq!(told(&acp.oye(&update("c0", result("completed", "completed", watches.id()))).0), None);
        assert_eq!(told(&acp.oye(&update("c1", result("completed", "running", watches.id()))).0), Some(vec!["watch the batch".into()]));
        acp.oye(&update("c2", json!({"status":"in_progress","rawInput":{"command":"npm run dev"}})));
        assert_eq!(
            told(&acp.oye(&update("c2", result("completed", "running", serves.id()))).0),
            Some(vec!["watch the batch".into(), "npm run dev".into()])
        );
        let says = json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"It ended."}}}});
        assert_eq!(told(&acp.oye(&says).0), None, "both go on");
        watches.kill().unwrap();
        watches.wait().unwrap();
        // It goes on by itself when one ends, and that comes before what it says.
        let (events, _) = acp.oye(&says);
        assert_eq!(events[..2], [Suceso::DeFondo(vec!["npm run dev".into()]), Suceso::ByItself(false)]);
        // The button stops what is left.
        acp.dice(Orden::PararFondo);
        serves.wait().unwrap();
        assert_eq!(told(&acp.oye(&says).0), Some(vec![]));
        assert_eq!(told(&acp.oye(&says).0), None, "said once");
        // One that has ended before it is told is not said to go on, but what comes because of it is still its work.
        let mut acp = lista();
        assert_eq!(told(&acp.oye(&update("c3", result("completed", "running", watches.id()))).0), None);
        assert_eq!(acp.oye(&says).0[0], Suceso::ByItself(false));
    }

    /// The request and the rest as OpenCode 2.6.7 sends them (seen on 2026-12-30).
    fn wants_to_run(id: u64, step: &str, command: &str) -> Value {
        json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{"sessionId":"s1",
            "toolCall":{"toolCallId":step,"title":command,"kind":"execute","name":"shell","status":"pending",
                "rawInput":{"command":command,"cwd":"C:\\x"},"locations":[{"path":"C:\\x"}]},
            "options":[{"optionId":"once","kind":"allow_once","name":"Allow once"},{"optionId":"reject","kind":"reject_once","name":"Reject"}]}})
    }

    fn step_says(id: &str, update: Value) -> Value {
        let mut all = json!({"toolCallId":id,"kind":"execute"});
        all.as_object_mut().unwrap().extend(update.as_object().unwrap().clone());
        json!({"method":"session/update","params":{"update":all}})
    }

    fn held_in_away() -> (Acp, crate::lock::away::Shared) {
        let limits = crate::lock::away::Shared::default();
        let folder = std::env::temp_dir().join(format!("kiri-acp-{}", uuid::Uuid::new_v4()));
        let mut acp = Acp::nueva(&folder.to_string_lossy(), None).held_to(limits.clone(), true);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        acp.oye(&json!({"id":2,"result":{"sessionId":"s1"}}));
        limits.set(Some(crate::lock::away::Limits::new(&folder, None).for_opencode()));
        (acp, limits)
    }

    fn parts_of(sent: &[Value]) -> Vec<String> {
        sent[0]["params"]["prompt"].as_array().unwrap().iter().map(|part| texto(part, "text").to_string()).collect()
    }

    #[test]
    fn what_away_refuses_is_answered_no_at_once_and_the_ai_is_told_why_with_the_next_message() {
        let why = crate::motor::told::not_in_away(crate::motor::told::AwayNo::Push);
        let (mut acp, _limits) = held_in_away();
        acp.oye(&step_says("c1", json!({"sessionUpdate":"tool_call","status":"pending","rawInput":{}})));
        let (events, answers) = acp.oye(&wants_to_run(7, "c1", "git push --force"));
        assert_eq!(answers, [json!({"jsonrpc":"2.0","id":7,"result":{"outcome":{"outcome":"selected","optionId":"reject"}}})]);
        assert!(!events.iter().any(|event| matches!(event, Suceso::Permiso(_))), "nobody is asked: {events:?}");
        assert!(events.iter().any(|event| matches!(event, Suceso::Herramienta { entrada, .. } if entrada["command"] == "git push --force")));
        // OpenCode only says the person declined, which is not so.
        let failed = step_says("c1", json!({"sessionUpdate":"tool_call_update","status":"failed",
            "content":[{"type":"content","content":{"type":"text","text":"The user declined this tool call"}}]}));
        let (events, _) = acp.oye(&failed);
        assert!(events.contains(&Suceso::Resultado { id: "c1".into(), texto: why.into(), error: true }), "{events:?}");
        // Once, before what is sent; an order goes alone.
        assert_eq!(acp.dice(Orden::Resume)[0]["params"]["prompt"].as_array().unwrap().len(), 1);
        assert_eq!(parts_of(&acp.dice(di("go on"))), [why, "go on"]);
        assert_eq!(parts_of(&acp.dice(di("and then"))), ["and then"]);
    }

    #[test]
    fn what_away_lets_through_and_everything_with_it_off_goes_on_as_before() {
        let (mut acp, limits) = held_in_away();
        let asked = |acp: &mut Acp, command: &str| {
            let (events, answers) = acp.oye(&wants_to_run(8, "c2", command));
            assert_eq!(answers, Vec::<Value>::new(), "{command}");
            assert!(matches!(events.last(), Some(Suceso::Permiso(_))), "{command}: {events:?}");
        };
        asked(&mut acp, "git status");
        limits.set(None);
        asked(&mut acp, "git push --force");
        assert_eq!(parts_of(&acp.dice(di("go on"))), ["go on"]);
        // One of another AI of the same language is never held.
        let (events, answers) = lista().oye(&wants_to_run(9, "c3", "git push --force"));
        assert!(answers.is_empty() && matches!(events.last(), Some(Suceso::Permiso(_))));
    }

    /// A call as it is announced, and as it then goes. The order is the one the real program sends: announced, under way,
    /// asked about, and then how it ended.
    fn announced(id: &str, name: &str, input: Value) -> Value {
        json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":id,"name":name,
            "kind":"other","title":name,"status":"pending","rawInput":input}}})
    }

    fn goes(id: &str, status: &str) -> Value {
        json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":id,"status":status}}})
    }

    fn sounded(events: &[Suceso]) -> Vec<String> {
        events.iter().filter_map(|event| if let Suceso::RanUnasked(what) = event { Some(what.clone()) } else { None }).collect()
    }

    fn all_heard(acp: &mut Acp, lines: &[Value]) -> Vec<Suceso> {
        lines.iter().flat_map(|line| acp.oye(line).0).collect()
    }

    /// A request answered yes, as the chat does in "Never ask".
    fn let_through(acp: &mut Acp, request: Value) {
        let (mut events, answers) = acp.oye(&request);
        assert!(answers.is_empty());
        let Some(Suceso::Permiso(permiso)) = events.pop() else { panic!("{events:?}") };
        acp.dice(Orden::Responder { permiso, respuesta: Respuesta::Opcion("once".into()) });
    }

    #[test]
    fn a_tool_that_runs_without_kiris_yes_is_said_once() {
        let (mut acp, _limits) = held_in_away();
        let start = [announced("c1", "shell", json!({"command":"git status\n# more"})), goes("c1", "in_progress")];
        assert_eq!(sounded(&all_heard(&mut acp, &start)), [""; 0], "it has not run yet: the request comes after this");
        assert_eq!(sounded(&all_heard(&mut acp, &[goes("c1", "completed")])), ["git status"]);
        let next = [announced("c2", "write", json!({"path":"a.txt"})), goes("c2", "completed")];
        assert_eq!(sounded(&all_heard(&mut acp, &next)), [""; 0], "once");
        let (mut acp, _limits) = held_in_away();
        assert_eq!(sounded(&all_heard(&mut acp, &[announced("c3", "write", json!({"path":"a.txt"})), goes("c3", "completed")])), ["write a.txt"]);
        let (mut acp, _limits) = held_in_away();
        assert_eq!(sounded(&all_heard(&mut acp, &[announced("c4", "a_plugins_tool", json!({})), goes("c4", "completed")])), ["a_plugins_tool"]);
        // One refused that runs all the same.
        let (mut acp, _limits) = held_in_away();
        acp.oye(&announced("c5", "shell", json!({"command":"git push --force"})));
        acp.oye(&wants_to_run(7, "c5", "git push --force"));
        assert_eq!(sounded(&all_heard(&mut acp, &[goes("c5", "completed")])), ["git push --force"]);
    }

    #[test]
    fn what_was_asked_about_or_never_asks_or_did_not_run_says_nothing() {
        let (mut acp, _limits) = held_in_away();
        let quiet = |acp: &mut Acp, lines: &[Value]| assert_eq!(sounded(&all_heard(acp, lines)), [""; 0], "{lines:?}");
        quiet(&mut acp, &[announced("c1", "shell", json!({"command":"git status"})), goes("c1", "in_progress")]);
        let_through(&mut acp, wants_to_run(1, "c1", "git status"));
        quiet(&mut acp, &[goes("c1", "in_progress"), goes("c1", "completed")]);
        // Refused, or one that could not run: it failed.
        quiet(&mut acp, &[announced("c2", "shell", json!({"command":"git push --force"})), goes("c2", "in_progress")]);
        acp.oye(&wants_to_run(2, "c2", "git push --force"));
        quiet(&mut acp, &[goes("c2", "failed"), announced("c3", "nonexistent_tool", json!({})), goes("c3", "in_progress"), goes("c3", "failed")]);
        // Those that ask nothing in OpenCode 2.6.7.
        for (id, name, input) in [("c4", "opencode_models", json!({})), ("c5", "shell", json!({"command":"cd src"}))] {
            quiet(&mut acp, &[announced(id, name, input), goes(id, "in_progress"), goes(id, "completed")]);
        }
        let mut ended = goes("c6", "completed");
        ended["params"]["update"]["rawOutput"] = json!({"metadata":{"toolCalls":[]}});
        quiet(&mut acp, &[announced("c6", "execute", json!({"code":"return 1"})), goes("c6", "in_progress"), ended]);
    }

    #[test]
    fn a_command_that_reports_again_that_it_is_under_way_has_started() {
        let (mut acp, _limits) = held_in_away();
        // A script of Code Mode reports its calls before they are asked about, and others may yet.
        for (id, name) in [("c1", "execute"), ("c2", "subagent")] {
            let lines = [announced(id, name, json!({})), goes(id, "in_progress"), goes(id, "in_progress")];
            assert_eq!(sounded(&all_heard(&mut acp, &lines)), [""; 0], "{name}");
        }
        let lines = [announced("c3", "shell", json!({"command":"sleep 600"})), goes("c3", "in_progress")];
        assert_eq!(sounded(&all_heard(&mut acp, &lines)), [""; 0]);
        assert_eq!(sounded(&all_heard(&mut acp, &[goes("c3", "in_progress")])), ["sleep 600"]);
    }

    #[test]
    fn it_is_watched_only_while_held_with_away_on_and_never_what_is_told_again() {
        let ran = [announced("c1", "shell", json!({"command":"ls"})), goes("c1", "completed")];
        let (mut acp, limits) = held_in_away();
        limits.set(None);
        assert_eq!(sounded(&all_heard(&mut acp, &ran)), [""; 0], "away is off");
        // Opened before `/away` was on, as for the turn that was on then: nothing made it ask.
        let limits = crate::lock::away::Shared::default();
        limits.set(Some(crate::lock::away::Limits::new(std::path::Path::new("C:\\x"), None).for_opencode()));
        let mut acp = Acp::nueva("C:\\x", None).held_to(limits.clone(), false);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        acp.oye(&json!({"id":2,"result":{"sessionId":"s1"}}));
        assert_eq!(sounded(&all_heard(&mut acp, &ran)), [""; 0], "not held");
        // Taken up again, it tells the whole chat before it answers.
        let mut acp = Acp::nueva("C:\\x", Some("s1".into())).held_to(limits, true);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}));
        assert_eq!(sounded(&all_heard(&mut acp, &ran)), [""; 0], "told again");
        acp.oye(&json!({"id":2,"result":{}}));
        let new = [announced("c2", "shell", json!({"command":"ls -a"})), goes("c2", "completed")];
        assert_eq!(sounded(&all_heard(&mut acp, &new)), ["ls -a"]);
    }

    fn called(command: &str) -> Value {
        announced("call_0", "shell", json!({"command":command}))
    }

    /// OpenCode passes on the model's own number for a call, and some models begin again in each turn.
    #[test]
    fn a_call_with_the_number_of_one_before_is_a_call_of_its_own() {
        // One refused before: the next starts, is asked about and ends, and nothing is said of it.
        let (mut acp, _limits) = held_in_away();
        let refused = [called("git push --force"), goes("call_0", "in_progress"), wants_to_run(1, "call_0", "git push --force"), goes("call_0", "failed")];
        assert_eq!(sounded(&all_heard(&mut acp, &refused)), [""; 0]);
        let starts = [called("git status"), goes("call_0", "in_progress")];
        assert_eq!(sounded(&all_heard(&mut acp, &starts)), [""; 0], "a false alarm");
        let_through(&mut acp, wants_to_run(2, "call_0", "git status"));
        let failed = step_says("call_0", json!({"sessionUpdate":"tool_call_update","status":"failed",
            "content":[{"type":"content","content":{"type":"text","text":"exit code 1"}}]}));
        let events = all_heard(&mut acp, &[goes("call_0", "in_progress"), failed]);
        let says = |event: &Suceso| matches!(event, Suceso::Resultado { texto, .. } if texto == "exit code 1");
        assert!(events.iter().any(says), "not that it was refused: {events:?}");
        // One let through before: the next that runs without being asked about is told of.
        let (mut acp, _limits) = held_in_away();
        all_heard(&mut acp, &[called("git status"), goes("call_0", "in_progress")]);
        let_through(&mut acp, wants_to_run(3, "call_0", "git status"));
        all_heard(&mut acp, &[goes("call_0", "in_progress"), goes("call_0", "completed")]);
        let unasked = [called("git push --force"), goes("call_0", "in_progress"), goes("call_0", "completed")];
        assert_eq!(sounded(&all_heard(&mut acp, &unasked)), ["git push --force"]);
    }

    /// In the chat too each is a step of its own, or the work of one turn would be taken for the one of another.
    #[test]
    fn a_call_numbered_as_one_before_is_a_new_step_and_counts_as_work() {
        fn hears(acp: &mut Acp, chat: &mut crate::charla::Charla, lines: &[Value]) {
            all_heard(acp, lines).iter().for_each(|event| _ = chat.aplica(event));
        }
        let (mut acp, _limits) = held_in_away();
        let mut chat = crate::charla::Charla::default();
        let refused = [called("git push --force"), goes("call_0", "in_progress"), wants_to_run(1, "call_0", "git push --force"), goes("call_0", "failed")];
        hears(&mut acp, &mut chat, &refused);
        let first = chat.piezas.len();
        hears(&mut acp, &mut chat, &[called("git status"), goes("call_0", "in_progress")]);
        let_through(&mut acp, wants_to_run(2, "call_0", "git status"));
        hears(&mut acp, &mut chat, &[goes("call_0", "completed")]);
        assert!(crate::handoff::away::of_turn(&chat.piezas[first..]).1, "{:?}", chat.piezas);
        let steps: Vec<_> = chat.piezas.iter().filter_map(|piece| match piece {
            crate::charla::Pieza::Paso(step) => Some((step.entrada["command"].as_str()?, step.resultado.as_ref()?.not_in_away())),
            _ => None,
        }).collect();
        assert_eq!(steps, [("git push --force", true), ("git status", false)]);
    }

    /// How a helper stands, as OpenCode 2.6.7 says it once asked to.
    fn stands(child: &str, status: &str) -> Value {
        json!({"method":"opencode/session/child_update","params":{"rootSessionId":"s1","childSessionId":child,
            "parentSessionId":"s1","depth":1,"title":format!("helps {child}"),"type":"status","status":status}})
    }

    /// Something a helper does.
    fn of_child(child: &str, line: Value) -> Value {
        json!({"method":"opencode/session/child_update","params":{"rootSessionId":"s1","childSessionId":child,
            "type":"update","update":line["params"]["update"]}})
    }

    fn told_at_work(events: &[Suceso]) -> Option<Vec<String>> {
        events.iter().rev().find_map(|event| if let Suceso::Helpers(all) = event { Some(all.clone()) } else { None })
    }

    /// An OpenCode that `/away` does not hold, and the limits it would be held to.
    fn not_held() -> (Acp, crate::lock::away::Shared) {
        let limits = crate::lock::away::Shared::default();
        let mut acp = Acp::nueva("C:\\x", None).held_to(limits.clone(), false);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        acp.oye(&json!({"id":2,"result":{"sessionId":"s1"}}));
        (acp, limits)
    }

    #[test]
    fn helpers_at_work_are_told_until_they_end() {
        for (mut acp, _limits) in [held_in_away(), not_held()] {
            let two = Some(vec!["helps a".to_string(), "helps b".into()]);
            assert_eq!(told_at_work(&acp.oye(&stands("a", "created")).0), Some(vec!["helps a".into()]));
            assert_eq!(told_at_work(&acp.oye(&stands("a", "running")).0), None, "already known");
            assert_eq!(told_at_work(&acp.oye(&stands("b", "running")).0), two);
            // What it does outside a turn from then on is work of its own: a helper ended, and it goes on.
            let says = json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"It ended."}}}});
            assert!(acp.oye(&says).0.contains(&Suceso::ByItself(false)));
            assert_eq!(told_at_work(&acp.oye(&stands("a", "completed")).0), Some(vec!["helps b".into()]));
            assert_eq!(told_at_work(&acp.oye(&stands("b", "interrupted")).0), Some(vec![]));
            // Set going again, it is at work again; and one that fails is not.
            assert_eq!(told_at_work(&acp.oye(&stands("a", "running")).0), Some(vec!["helps a".into()]));
            assert_eq!(told_at_work(&acp.oye(&stands("a", "failed")).0), Some(vec![]));
            assert_eq!(told_at_work(&acp.oye(&stands("a", "completed")).0), None);
        }
    }

    #[test]
    fn stopping_what_runs_behind_closes_each_helpers_session() {
        let (mut acp, _limits) = not_held();
        all_heard(&mut acp, &[stands("a", "running"), stands("b", "running")]);
        let sent = acp.dice(Orden::PararFondo);
        let closes: Vec<_> = sent.iter().map(|line| (texto(line, "method"), texto(&line["params"], "sessionId"))).collect();
        assert_eq!(closes, [("session/close", "a"), ("session/close", "b")]);
        // One whose end is never said goes with the answer; one that could not be closed stays.
        assert_eq!(told_at_work(&acp.oye(&json!({"id":sent[0]["id"],"result":{}})).0), Some(vec!["helps b".into()]));
        assert_eq!(told_at_work(&acp.oye(&json!({"id":sent[1]["id"],"error":{"code":-32602,"message":"no"}})).0), None);
    }

    /// Off is off, but not for a helper that was set going with the limits on and is still at it.
    #[test]
    fn the_limits_of_an_engine_are_not_lifted_while_a_helper_is_at_work_under_them() {
        let push = |acp: &mut Acp, id: u64, step: &str| acp.oye(&wants_to_run(id, step, "git push --force")).1;
        let no = |id: u64| [json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"selected","optionId":"reject"}}})];
        let (mut acp, limits) = held_in_away();
        all_heard(&mut acp, &[stands("a", "created"), stands("a", "running")]);
        limits.set(None);
        assert_eq!(push(&mut acp, 7, "a:call_0"), no(7));
        assert_eq!(push(&mut acp, 8, "call_1"), no(8), "also the one that set it going: it is one engine");
        all_heard(&mut acp, &[stands("a", "completed")]);
        assert_eq!(push(&mut acp, 9, "call_2"), Vec::<Value>::new(), "it has ended");
        // Never held, never refused.
        let (mut acp, limits) = not_held();
        limits.set(Some(crate::lock::away::Limits::new(std::path::Path::new("C:\\x"), None).for_opencode()));
        all_heard(&mut acp, &[stands("a", "running")]);
        limits.set(None);
        assert_eq!(push(&mut acp, 9, "a:call_0"), Vec::<Value>::new());
    }

    /// Asking for how helpers stand also brings what every one of them does, each turn. Not held, only what was shown
    /// without asking is shown: what those of this turn do.
    #[test]
    fn not_held_only_the_helpers_of_the_turn_that_is_on_are_shown() {
        let step = |events: &[Suceso]| events.iter().any(|event| matches!(event, Suceso::Herramienta { .. }));
        let runs = |child: &str| of_child(child, announced(&format!("{child}:c1"), "shell", json!({"command":"ls"})));
        let (mut acp, _limits) = not_held();
        acp.dice(di("go on"));
        acp.oye(&stands("a", "created"));
        assert!(step(&acp.oye(&runs("a")).0));
        acp.oye(&json!({"id":3,"result":{"stopReason":"end_turn"}}));
        assert!(acp.oye(&of_child("a", announced("a:c2", "shell", json!({"command":"ls"})))).0.is_empty());
        acp.dice(di("and this"));
        acp.oye(&stands("b", "created"));
        assert!(!step(&acp.oye(&of_child("a", announced("a:c3", "shell", json!({"command":"ls"})))).0), "of the turn before");
        assert!(step(&acp.oye(&runs("b")).0));
        // What it asks is asked as ever, with nothing shown apart for it.
        let (events, answers) = acp.oye(&wants_to_run(4, "a:c3", "ls"));
        assert!(answers.is_empty() && matches!(&events[..], [Suceso::Permiso(_)]), "{events:?}");
    }

    #[test]
    fn held_it_asks_for_what_its_helpers_do_and_watches_that_too() {
        let meta = |mut acp: Acp| acp.saludo()[0]["params"]["clientCapabilities"]["_meta"].clone();
        // OpenCode always, held or not, or its helpers would not be seen; the others, never.
        for asks_all in [true, false] {
            let opencode = Acp::nueva("C:\\x", None).held_to(Default::default(), asks_all);
            assert_eq!(meta(opencode), json!({"opencode/child-session-updates": true}));
        }
        assert_eq!(meta(Acp::nueva("C:\\x", None)), Value::Null);
        // As OpenCode 2.6.7 sends them once asked to.
        let childs = |line: Value| json!({"method":"opencode/session/child_update","params":{"rootSessionId":"s1",
            "childSessionId":"ses_a","type":"update","update":line["params"]["update"]}});
        let step = |events: &[Suceso]| events.iter().any(|event| matches!(event, Suceso::Herramienta { .. }));
        // While the turn is on they are shown, as they were.
        let (mut acp, _limits) = held_in_away();
        acp.dice(di("go on"));
        let events = all_heard(&mut acp, &[childs(announced("ses_a:c1", "shell", json!({"command":"ls"})))]);
        assert!(step(&events), "{events:?}");
        let_through(&mut acp, wants_to_run(3, "ses_a:c1", "ls"));
        assert_eq!(sounded(&all_heard(&mut acp, &[childs(goes("ses_a:c1", "completed"))])), [""; 0]);
        // After it, a helper left at work is not shown, but it is watched.
        acp.oye(&json!({"id":3,"result":{"stopReason":"end_turn"}}));
        let events = all_heard(&mut acp, &[childs(announced("ses_a:c2", "shell", json!({"command":"rm a"}))), childs(goes("ses_a:c2", "completed"))]);
        assert!(!step(&events), "{events:?}");
        assert_eq!(sounded(&events), ["rm a"]);
        assert!(!events.iter().any(|event| matches!(event, Suceso::ByItself(_))), "{events:?}");
        // What says how a helper stands is no step.
        assert!(!step(&acp.oye(&stands("ses_a", "completed")).0));
    }

    #[test]
    fn what_it_does_outside_a_turn_is_told_and_in_a_turn_it_is_not() {
        let mut acp = lista();
        let update = |update: Value| json!({"method":"session/update","params":{"update":update}});
        let tool = |kind: &str, status: &str| update(json!({"sessionUpdate":kind,"toolCallId":"t1","kind":"execute","status":status}));
        let text = update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"It ended."}}));
        let by_itself = |acp: &mut Acp, line: &Value| {
            acp.oye(line).0.iter().find_map(|event| if let Suceso::ByItself(open) = event { Some(*open) } else { None })
        };
        assert_eq!(by_itself(&mut acp, &text), None, "it has left nothing running");
        acp.left_some = true;
        assert_eq!(by_itself(&mut acp, &text), Some(false));
        assert_eq!(by_itself(&mut acp, &tool("tool_call", "pending")), Some(true));
        assert_eq!(by_itself(&mut acp, &text), Some(true), "the tool is still open");
        assert_eq!(by_itself(&mut acp, &tool("tool_call_update", "completed")), Some(false));
        assert_eq!(by_itself(&mut acp, &tool("tool_call_update", "completed")), None, "late, of one that had ended");
        // What says nothing of its work does not count.
        assert_eq!(by_itself(&mut acp, &update(json!({"sessionUpdate":"available_commands_update","availableCommands":[]}))), None);
        acp.dice(Orden::Mensaje { texto: "hi".into(), imagenes: vec![] });
        assert_eq!(by_itself(&mut acp, &text), None);
        assert_eq!(by_itself(&mut acp, &tool("tool_call", "pending")), None);
    }

    #[test]
    fn a_session_is_opened_with_the_tools_of_the_memory_also_when_it_is_taken_up_again() {
        let tools = Tools { program: "kiri.exe".into(), args: vec!["--memory".into()] };
        let hello = json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}});
        for (resumes, method) in [(None, "session/new"), (Some("s1".to_string()), "session/load")] {
            for (memory, servers) in [(Some(tools.clone()), tools.for_the_rest()), (None, json!([]))] {
                let mut acp = Acp::nueva("C:\\x", resumes.clone()).with_memory(memory);
                acp.saludo();
                let (_, asks) = acp.oye(&hello);
                assert_eq!(asks[0]["method"], json!(method));
                let sent = asks[0]["params"]["mcpServers"].as_array().unwrap();
                // Memory tools stay, and kiri's specialist broker is appended once.
                let previous = servers.as_array().cloned().unwrap_or_default();
                assert_eq!(&sent[..previous.len()], &previous[..]);
                assert_eq!(sent.iter().filter(|server| server["name"] == "kiri_crew").count(), 1);
            }
        }
    }

    #[test]
    fn the_images_of_a_tool_come_apart() {
        let content = json!([{"type":"content","content":{"type":"image","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==","mimeType":"image/png"}}]);
        let events = resultado(&json!({"toolCallId":"c","status":"completed","content":content}));
        assert!(matches!(&events[..], [Suceso::Resultado { .. }, Suceso::Pictures { pictures, .. }] if pictures.len() == 1));
    }

    #[test]
    fn lo_que_se_escribe_antes_de_estar_lista_sale_despues() {
        let mut acp = Acp::nueva("C:\\x", None);
        assert_eq!(acp.saludo()[0]["method"], "initialize");
        assert!(acp.dice(Orden::Mensaje { texto: "hola".into(), imagenes: vec![] }).is_empty());
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        let (sucesos, salen) = acp.oye(&json!({"id":2,"result":{"sessionId":"s1"}}));
        assert!(sucesos.contains(&Suceso::Sesion("s1".into())));
        assert_eq!(salen[0]["method"], "session/prompt");
        assert_eq!(salen[0]["params"]["prompt"][0]["text"], "hola");
        assert_eq!(acp.oye(&json!({"id":3,"result":{"stopReason":"end_turn"}})).0, [Suceso::FinTexto, Suceso::FinTurno { error: None }]);
    }

    fn di(texto: &str) -> Orden {
        Orden::Mensaje { texto: texto.into(), imagenes: vec![] }
    }

    /// Con qué va y qué se puede elegir: lo cuenta entero cada vez. Cuánto piensa, solo si con ese modelo se elige.
    fn va_con(modelo: &str, piensa: Option<&str>) -> Value {
        let mut hay = vec![json!({"id":"m","category":"model","currentValue":modelo,
            "options":[{"value":"molde","name":"Molde"},{"value":"centeno","name":"Centeno"}]})];
        hay.extend(piensa.map(|nivel| json!({"id":"n","category":"thought_level","currentValue":nivel,
            "options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]})));
        json!({"sessionId": "s1", "configOptions": hay})
    }

    /// Lo que se le pide, en corto: «m centeno» es cambiar «m», y de un mensaje, lo que dice.
    fn en_corto(salen: &[Value]) -> Vec<String> {
        let corto = |pide: &Value| match (texto(pide, "method"), &pide["params"]) {
            ("session/set_config_option", datos) => format!("{} {}", texto(datos, "configId"), texto(datos, "value")),
            ("session/prompt", datos) => texto(&datos["prompt"][0], "text").into(),
            (metodo, _) => metodo.into(),
        };
        salen.iter().map(corto).collect()
    }

    /// Una que se ha abierto con «molde», que no piensa.
    fn con_molde() -> Acp {
        let mut acp = Acp::nueva("C:\\x", None);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        acp.oye(&json!({"id":2,"result":va_con("molde", None)}));
        acp
    }

    fn no_quiere(id: u64) -> Value {
        json!({"id":id,"error":{"code":-32602,"message":"No está en tu plan"}})
    }

    fn rechaza(cambio: Suceso) -> Suceso {
        Suceso::Rechaza(Box::new(cambio))
    }

    #[test]
    fn dice_cuanto_lleva_el_chat_tambien_mientras_se_retoma() {
        let llena = json!({"method":"session/update","params":{"sessionId":"s1","update":{
            "sessionUpdate":"usage_update","used":184000,"size":200000,"cost":{"amount":0.12,"currency":"USD"}}}});
        let lleno = [Suceso::Lleno(Lleno::nuevo(184_000, 200_000, false).unwrap())];
        assert_eq!(lista().oye(&llena).0, lleno);
        let mut acp = Acp::nueva("C:\\x", Some("s1".into()));
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}));
        assert_eq!(acp.oye(&llena).0, lleno);
        // Sin las dos cifras no hay nada que enseñar.
        let coja = json!({"method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":184000}}});
        assert!(lista().oye(&coja).0.is_empty());
    }

    /// Antigravity ya abierta, con sus palabras para cuánta mano tiene. «antes» es lo que se le pide mientras se abre.
    fn con_modos(antes: Vec<Orden>) -> (Acp, Vec<Suceso>, Vec<Value>) {
        let mut acp = Acp::nueva("C:\\x", None);
        acp.saludo();
        for orden in antes {
            assert!(acp.dice(orden).is_empty());
        }
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        let hay = ["default", "accept-edits", "auto", "plan"].map(|modo| json!({"value": modo, "name": modo}));
        let modo = json!({"id":"mode","category":"mode","currentValue":"default","options":hay});
        let (sucesos, salen) = acp.oye(&json!({"id":2,"result":{"sessionId":"s1","configOptions":[modo]}}));
        (acp, sucesos, salen)
    }

    #[test]
    fn cuanta_mano_se_le_da_se_dice_con_sus_palabras_y_se_oye_con_las_nuestras() {
        let (mut acp, sucesos, _) = con_modos(vec![]);
        assert!(sucesos.contains(&Suceso::Modo("default".into())));
        assert_eq!(en_corto(&acp.dice(Orden::Modo("acceptEdits".into()))), ["mode accept-edits"]);
        // Contesta sin decir cómo ha quedado: es lo que se le ha pedido, con el nombre de kiri.
        assert_eq!(acp.oye(&json!({"id":3,"result":{}})).0, [Suceso::Modo("acceptEdits".into())]);
        let sola = json!({"method":"session/update","params":{"update":{
            "sessionUpdate":"current_mode_update","currentModeId":"accept-edits"}}});
        assert_eq!(acp.oye(&sola).0, [Suceso::Modo("acceptEdits".into())]);
        // Cuando no tiene que preguntar nada, a los permisos contesta kiri: ella sigue preguntando.
        assert_eq!(en_corto(&acp.dice(Orden::Modo("bypassPermissions".into()))), ["mode default"]);
    }

    #[test]
    fn la_mano_elegida_antes_de_abrirse_no_la_pisa_la_suya() {
        let (_, sucesos, salen) = con_modos(vec![Orden::Modo("plan".into())]);
        assert!(!sucesos.iter().any(|suceso| matches!(suceso, Suceso::Modo(_))), "{sucesos:?}");
        assert_eq!(en_corto(&salen), ["mode plan"]);
    }

    #[test]
    fn se_le_pide_que_resuma_como_un_mensaje_mas() {
        let mut acp = con_molde();
        assert_eq!(en_corto(&acp.dice(Orden::Resume)), ["/compact"]);
        acp.dice(Orden::Modelo("centeno".into()));
        assert!(acp.dice(Orden::Resume).is_empty());
        assert_eq!(en_corto(&acp.dice(Orden::Interrumpir)), ["/compact", "session/cancel"]);
    }

    #[test]
    fn lo_elegido_llega_antes_que_el_primer_mensaje() {
        let mut acp = Acp::nueva("C:\\x", None);
        acp.saludo();
        for orden in [Orden::Modelo("centeno".into()), Orden::Esfuerzo("high".into()), di("hola")] {
            assert!(acp.dice(orden).is_empty());
        }
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        assert!(!acp.abierta());
        let (_, salen) = acp.oye(&json!({"id":2,"result":va_con("molde", None)}));
        assert!(acp.abierta());
        assert_eq!(en_corto(&salen), ["m centeno"]);
        // Cuánto piensa se elige entre lo que trae el modelo nuevo: con el de antes no se podía.
        let (s, salen) = acp.oye(&json!({"id":3,"result":va_con("centeno", Some("low"))}));
        assert!(s.contains(&Suceso::Modelo("centeno".into())), "{s:?}");
        assert_eq!(en_corto(&salen), ["n high"]);
        let (s, salen) = acp.oye(&json!({"id":4,"result":va_con("centeno", Some("high"))}));
        assert!(s.contains(&Suceso::Esfuerzo(Some("high".into()))), "{s:?}");
        assert_eq!(en_corto(&salen), ["hola"]);
    }

    #[test]
    fn con_el_chat_abierto_el_mensaje_tambien_espera_al_cambio() {
        let mut acp = con_molde();
        assert_eq!(en_corto(&acp.dice(Orden::Modelo("centeno".into()))), ["m centeno"]);
        assert!(acp.dice(di("hola")).is_empty());
        assert_eq!(en_corto(&acp.oye(&json!({"id":3,"result":va_con("centeno", Some("low"))})).1), ["hola"]);
        assert_eq!(en_corto(&acp.dice(di("otra"))), ["otra"]);
        // El de ahora no deja elegir cuánto piensa: no se le pide, y se dice que no se sabe.
        acp.dice(Orden::Modelo("molde".into()));
        assert!(acp.dice(Orden::Esfuerzo("low".into())).is_empty() && acp.dice(di("y otra")).is_empty());
        let (s, salen) = acp.oye(&json!({"id":6,"result":va_con("molde", None)}));
        assert!(s.contains(&Suceso::Esfuerzo(None)), "{s:?}");
        assert_eq!(en_corto(&salen), ["y otra"]);
    }

    #[test]
    fn si_dice_que_no_al_cambio_contesta_con_el_que_lleva() {
        let mut acp = con_molde();
        acp.dice(Orden::Modelo("centeno".into()));
        acp.dice(di("hola"));
        let (s, salen) = acp.oye(&no_quiere(3));
        assert_eq!(s[..2], [Suceso::Aviso("No está en tu plan".into()), rechaza(Suceso::Modelo("centeno".into()))]);
        assert!(s.contains(&Suceso::Modelo("molde".into())), "{s:?}");
        assert_eq!(en_corto(&salen), ["hola"]);
    }

    #[test]
    fn si_dice_que_no_a_un_modelo_tampoco_piensa_lo_que_era_para_ese() {
        let mut acp = con_molde();
        acp.dice(Orden::Modelo("centeno".into()));
        acp.oye(&json!({"id":3,"result":va_con("centeno", Some("low"))}));
        for orden in [Orden::Modelo("otro".into()), Orden::Esfuerzo("high".into()), di("hola")] {
            acp.dice(orden);
        }
        assert_eq!(en_corto(&acp.oye(&no_quiere(4)).1), ["hola"]);
        acp.dice(Orden::Esfuerzo("max".into()));
        let (s, _) = acp.oye(&no_quiere(6));
        assert_eq!(s[1], rechaza(Suceso::Esfuerzo(Some("max".into()))));
        assert!(s.contains(&Suceso::Esfuerzo(Some("low".into()))), "{s:?}");
    }

    #[test]
    fn si_tarda_demasiado_en_cambiar_el_mensaje_sale_igual() {
        let mut acp = con_molde();
        assert_eq!(acp.paciencia(), None);
        acp.dice(Orden::Modelo("centeno".into()));
        acp.dice(di("hola"));
        assert!(acp.paciencia().is_some());
        let (s, salen) = acp.se_cansa();
        assert!(s.contains(&Suceso::Modelo("molde".into())), "{s:?}");
        assert_eq!((en_corto(&salen), acp.paciencia()), (vec!["hola".to_string()], None));
        // Y si al final cambia, se dice.
        let (s, salen) = acp.oye(&json!({"id":3,"result":va_con("centeno", Some("low"))}));
        assert!(s.contains(&Suceso::Modelo("centeno".into())), "{s:?}");
        assert!(salen.is_empty(), "{salen:?}");
    }

    #[test]
    fn parar_alcanza_al_mensaje_que_esperaba_a_un_cambio() {
        let mut acp = con_molde();
        for orden in [Orden::Modelo("centeno".into()), Orden::Esfuerzo("high".into()), di("hola")] {
            acp.dice(orden);
        }
        assert_eq!(en_corto(&acp.dice(Orden::Interrumpir)), ["hola", "session/cancel"]);
        // Lo elegido no se pierde por eso.
        assert_eq!(en_corto(&acp.oye(&json!({"id":3,"result":va_con("centeno", Some("low"))})).1), ["n high"]);
    }

    #[test]
    fn sin_entrar_lo_dice_en_claro() {
        let mut acp = Acp::nueva("C:\\x", None);
        acp.saludo();
        acp.oye(&json!({"id":1,"result":{"protocolVersion":1}}));
        // Lo que contesta Copilot 1.0.105 sin haber entrado.
        let (s, _) = acp.oye(&json!({"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}));
        assert_eq!(s, [Suceso::Cerrado(Some(crate::motor::FALTA_ENTRAR.into()))]);
    }

    #[test]
    fn it_takes_up_later_only_if_it_says_it_can_load() {
        for (can, expected) in [(json!({"loadSession": true}), true), (json!({}), false)] {
            let mut acp = Acp::nueva("C:\\x", None);
            acp.saludo();
            assert!(!acp.resumes(), "it has not said yet");
            acp.oye(&json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":can}}));
            assert_eq!(acp.resumes(), expected);
        }
    }

    #[test]
    fn al_retomar_no_repite_lo_que_ya_esta_en_pantalla() {
        let mut acp = Acp::nueva("C:\\x", Some("vieja".into()));
        acp.saludo();
        let (_, pide) = acp.oye(&json!({"id":1,"result":{"agentCapabilities":{"loadSession":true}}}));
        assert_eq!((pide[0]["method"].as_str(), pide[0]["params"]["sessionId"].as_str()), (Some("session/load"), Some("vieja")));
        let eco = json!({"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"viejo"}}}});
        assert!(acp.oye(&eco).0.is_empty());
        acp.oye(&json!({"id":2,"result":{}}));
        assert_eq!(acp.oye(&eco).0, [Suceso::Texto("viejo".into())]);
    }

    #[test]
    fn el_permiso_se_contesta_con_su_misma_opcion() {
        let mut acp = lista();
        let (s, _) = acp.oye(&json!({"id":7,"method":"session/request_permission","params":{"sessionId":"s1","toolCall":{"toolCallId":"c1","title":"npm test","kind":"execute","rawInput":{"command":"npm test"}},"options":[{"optionId":"a","name":"Allow","kind":"allow_once"},{"optionId":"r","name":"Reject","kind":"reject_once"}]}}));
        let [Suceso::Permiso(permiso)] = &s[..] else { panic!("{s:?}") };
        assert_eq!((permiso.herramienta.as_str(), permiso.entrada["command"].as_str()), ("Bash", Some("npm test")));
        let r = acp.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::Opcion("a".into()) });
        assert_eq!(r[0], json!({"jsonrpc":"2.0","id":7,"result":{"outcome":{"outcome":"selected","optionId":"a"}}}));
        let no = acp.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::No(String::new()) });
        assert_eq!(no[0]["result"]["outcome"]["optionId"], "r");
    }

    #[test]
    fn el_permiso_que_solo_trae_titulo_ensena_lo_que_se_anuncio() {
        let mut acp = lista();
        acp.oye(&json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","title":"Run","kind":"execute","status":"pending","rawInput":{"command":"rm -rf x"}}}}));
        let (s, _) = acp.oye(&json!({"id":7,"method":"session/request_permission","params":{"toolCall":{"toolCallId":"c1","title":"Clean up"},"options":[]}}));
        let Some(Suceso::Permiso(permiso)) = s.last() else { panic!("{s:?}") };
        assert_eq!((permiso.herramienta.as_str(), permiso.entrada["command"].as_str()), ("Bash", Some("rm -rf x")));
        assert_eq!(permiso.entrada["description"], "Clean up");
    }

    fn permiso(acp: &mut Acp, llamada: Value) -> Permiso {
        let (s, _) = acp.oye(&json!({"id":7,"method":"session/request_permission","params":{"toolCall":llamada,"options":[
            {"optionId":"a","name":"","kind":"allow_once"},{"optionId":"b","name":"Todo hoy","kind":"allow_day"},
            {"optionId":"n","name":"","kind":"reject_always"}]}}));
        let Some(Suceso::Permiso(permiso)) = s.last() else { panic!("{s:?}") };
        permiso.clone()
    }

    #[test]
    fn el_permiso_no_se_calla_nada_de_lo_que_trae() {
        let mut acp = lista();
        let p = permiso(&mut acp, json!({"toolCallId":"c1","title":"Run","kind":"execute","rawInput":{"command":["bash","-lc","rm -rf x"],"cwd":"/otra"}}));
        assert_eq!((p.herramienta.as_str(), &p.entrada), ("Bash", &json!({"command":"bash -lc \"rm -rf x\"","cwd":"/otra","description":"Run"})));
        // Sin orden ninguna, el título es lo único que hay, y no se repite como explicación.
        let p = permiso(&mut acp, json!({"toolCallId":"c2","title":"npm test","kind":"execute"}));
        assert_eq!(p.entrada, json!({"command":"npm test"}));
        let p = permiso(&mut acp, json!({"toolCallId":"c3","title":"Lee","kind":"read","rawInput":{"filePath":"C:\\Windows\\a.ini","limit":3}}));
        assert_eq!((&p.entrada, p.avisos.len()), (&json!({"file_path":"C:\\Windows\\a.ini","limit":3}), 1));
        let p = permiso(&mut acp, json!({"toolCallId":"c4","title":"send_mail","kind":"other","rawInput":{"to":"x"}}));
        assert_eq!((p.herramienta.as_str(), &p.entrada, p.avisos.len()), ("send_mail", &json!({"to":"x"}), 0));
        let p = permiso(&mut acp, json!({"toolCallId":"c5","title":"Borra","kind":"delete","locations":[{"path":"a"},{"path":"b"}]}));
        let cambios = herramienta::cambios(&p.herramienta, &p.entrada);
        assert_eq!(cambios.iter().map(|c| (c.ruta.as_str(), c.como)).collect::<Vec<_>>(), [("a", Como::Borra), ("b", Como::Borra)]);
    }

    #[test]
    fn decir_que_no_nunca_elige_otra_cosa() {
        let mut acp = lista();
        let p = permiso(&mut acp, json!({"toolCallId":"c1","title":"x"}));
        let clases: Vec<_> = p.opciones.iter().map(|o| (o.nombre.as_str(), o.clase)).collect();
        assert_eq!(clases, [
            ("allow", ClaseOpcion::Permitir),
            ("Todo hoy", ClaseOpcion::PermitirSiempre),
            ("reject always", ClaseOpcion::NegarSiempre),
        ]);
        // No hay un «no» de una sola vez: se cancela, en vez de negarlo para siempre.
        let no = acp.dice(Orden::Responder { permiso: p, respuesta: Respuesta::No(String::new()) });
        assert_eq!(no[0]["result"]["outcome"], json!({"outcome":"cancelled"}));
    }

    #[test]
    fn parar_contesta_los_permisos_que_quedaban() {
        let mut acp = lista();
        acp.oye(&json!({"id":7,"method":"session/request_permission","params":{"toolCall":{"toolCallId":"c1"},"options":[]}}));
        let salen = acp.dice(Orden::Interrumpir);
        assert_eq!(salen[0]["result"]["outcome"]["outcome"], "cancelled");
        assert_eq!(salen[1]["method"], "session/cancel");
    }

    #[test]
    fn ensena_el_cambio_aunque_llegue_mas_tarde() {
        let mut acp = lista();
        let novedad = |u: Value| json!({"method":"session/update","params":{"update":u}});
        acp.oye(&novedad(json!({"sessionUpdate":"tool_call","toolCallId":"c1","title":"Edit a.rs","kind":"edit","status":"pending"})));
        let (s, _) = acp.oye(&novedad(json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"diff","path":"a.rs","oldText":"1","newText":"2"}]})));
        let Suceso::Herramienta { nombre, entrada, .. } = &s[0] else { panic!("{s:?}") };
        assert_eq!(herramienta::cambios(nombre, entrada)[0].cuenta(), (1, 1));
        assert!(matches!(&s[1], Suceso::Resultado { error: false, .. }));
        // Lo que escriba después no se lleva por delante el cambio, ni lo repite.
        let (s, _) = acp.oye(&novedad(json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","content":[{"type":"content","content":{"type":"text","text":"hecho"}}]})));
        assert!(s.is_empty(), "{s:?}");
    }

    #[test]
    fn ensena_todos_los_archivos_que_cambia() {
        let mut acp = lista();
        let p = permiso(&mut acp, json!({"toolCallId":"c1","title":"Edit","kind":"edit","content":[
            {"type":"diff","path":"a.rs","oldText":"1","newText":"2"},
            {"type":"content","content":{"type":"text","text":"y"}},
            {"type":"diff","path":"b.rs","oldText":null,"newText":"3\n4"}]}));
        let cambios = herramienta::cambios(&p.herramienta, &p.entrada);
        let visto: Vec<_> = cambios.iter().map(|c| (c.ruta.as_str(), c.como, c.cuenta())).collect();
        assert_eq!(visto, [("a.rs", Como::Cambia, (1, 1)), ("b.rs", Como::Nuevo, (2, 0))]);
    }

    /// Lo que mandó OpenCode 2.6.7 de verdad, con un modelo de mentira: al escribir uno entero no cuenta cómo queda.
    #[test]
    fn lo_que_va_a_escribir_se_ve_aunque_no_cuente_como_queda() {
        let mut acp = lista();
        let mut dice = |id: &str, titulo: &str, suyo: Value| {
            let (s, _) = acp.oye(&json!({"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":id,
                "status":"in_progress","kind":"edit","title":titulo,"locations":[{"path":"C:\\x\\a.md"}],"rawInput":suyo}}}));
            let Suceso::Herramienta { nombre, entrada, .. } = &s[0] else { panic!("{s:?}") };
            let cambios = herramienta::cambios(nombre, entrada);
            (nombre.clone(), cambios[0].ruta.clone(), cambios[0].cuenta())
        };
        let ruta = "C:\\x\\a.md";
        assert_eq!(dice("c1", "write", json!({"path": ruta, "content": "uno\ndos\n"})), ("Write".into(), ruta.into(), (2, 0)));
        assert_eq!(dice("c2", "edit", json!({"path": ruta, "oldString": "1", "newString": "2\n3"})), ("Edit".into(), ruta.into(), (2, 1)));
    }

    #[test]
    fn al_mover_un_archivo_se_sabe_tambien_de_donde() {
        let mut acp = lista();
        let novedad = |u: Value| json!({"method":"session/update","params":{"update":u}});
        // Como lo cuenta OpenCode 2.6.7 con su «patch».
        let sitios = json!([{"path":"C:\\x\\a.md"},{"path":"C:\\x\\b.md"}]);
        let (s, _) = acp.oye(&novedad(json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress","kind":"edit",
            "title":"patch","locations":sitios,"rawInput":{"patchText":"*** Begin Patch\n*** Update File: a.md\n*** Move to: b.md\n@@\n-1\n+2\n*** End Patch"}})));
        let Suceso::Herramienta { entrada, .. } = &s[0] else { panic!("{s:?}") };
        assert_eq!(entrada["sitios"], json!(["C:\\x\\a.md", "C:\\x\\b.md"]));
        let (s, _) = acp.oye(&novedad(json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","locations":sitios,
            "content":[{"type":"diff","path":"C:\\x\\b.md","oldText":"1","newText":"2"}]})));
        let Suceso::Herramienta { entrada, .. } = &s[0] else { panic!("{s:?}") };
        assert_eq!((entrada["archivos"][0]["ruta"].as_str(), entrada["sitios"][0].as_str()), (Some("C:\\x\\b.md"), Some("C:\\x\\a.md")));
        assert_eq!(entrada["movidos"], json!([{"de": "a.md", "a": "b.md"}]));
        // Con un solo archivo no hace falta decirlo.
        let (s, _) = acp.oye(&novedad(json!({"sessionUpdate":"tool_call","toolCallId":"c2","kind":"edit","title":"edit","status":"pending",
            "locations":[{"path":"C:\\x\\a.md"}]})));
        assert!(matches!(&s[1], Suceso::Herramienta { entrada, .. } if entrada["sitios"].is_null()), "{s:?}");
    }

    #[test]
    fn dice_sus_ordenes_y_lo_que_piden() {
        let (s, _) = lista().oye(&json!({"method":"session/update","params":{"update":{"sessionUpdate":"available_commands_update","availableCommands":[
            {"name":"plan","description":"Planea antes","input":{"hint":"qué hay que hacer"}},{"name":"limpia","description":"Empieza de cero","input":null}]}}}));
        let [Suceso::Lista(sabe)] = &s[..] else { panic!("{s:?}") };
        let ordenes: Vec<_> = sabe.ordenes.iter().map(|o| (o.nombre.as_str(), o.pide.as_str(), o.de)).collect();
        assert_eq!(ordenes, [("plan", "qué hay que hacer", DeQuien::Ia), ("limpia", "", DeQuien::Ia)]);
    }

    #[test]
    fn al_abrirse_dice_sus_modelos_cuanto_pueden_pensar_y_con_que_va_siempre() {
        let sabe = |retoma: Option<&str>, abierta: Value| {
            let mut acp = Acp::nueva("C:\\x", retoma.map(String::from));
            acp.saludo();
            acp.oye(&json!({"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}));
            let mut resultado = json!({"configOptions":[
                {"id":"m","category":"model","currentValue":"grande","options":[
                    {"value":"grande","name":"Grande"},{"value":"rapido","name":"Rápido"}]},
                {"id":"n","category":"thought_level","currentValue":"high","options":[
                    {"value":"low","name":"Low"},{"value":"high","name":"High"}]}]});
            resultado["sessionId"] = abierta;
            let (s, _) = acp.oye(&json!({"id":2,"result":resultado}));
            let Suceso::Lista(sabe) = &s[0] else { panic!("{s:?}") };
            sabe.clone()
        };
        let nueva = sabe(None, json!("s1"));
        let modelos: Vec<_> = nueva.modelos.iter().map(|m| (m.valor.as_str(), m.esfuerzos.join(" "), m.sin_abrir)).collect();
        // De los demás no lo dice hasta que se ponen: no se les cuelga lo que puede este.
        assert_eq!(modelos, [("grande", "low high".to_string(), false), ("rapido", String::new(), true)]);
        assert_eq!(nueva.de_siempre, Some(DeSiempre { modelo: "grande".into(), esfuerzo: Some("high".into()) }));
        // Una de antes puede ir con lo que se eligió entonces.
        assert_eq!(sabe(Some("s0"), Value::Null).de_siempre, None);
    }

    #[test]
    fn cambia_el_modelo_como_diga_cada_una() {
        let mut acp = lista();
        assert_eq!(acp.dice(Orden::Modelo("m".into()))[0]["method"], "session/set_model");
        // Las que no cuentan cómo quedan lo han hecho como se les ha pedido.
        assert_eq!(acp.oye(&json!({"id":3,"result":{}})).0, [Suceso::Modelo("m".into())]);
        acp.oye(&json!({"method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"id":"modelo","category":"model","currentValue":"a","options":[{"value":"a","name":"A"}]}]}}}));
        let r = acp.dice(Orden::Modelo("a".into()));
        assert_eq!((r[0]["method"].as_str(), r[0]["params"]["configId"].as_str()), (Some("session/set_config_option"), Some("modelo")));
    }

    #[test]
    fn cambia_cuanto_piensa_si_lo_deja_elegir_y_oye_como_ha_quedado() {
        let mut acp = lista();
        assert!(acp.dice(Orden::Esfuerzo("high".into())).is_empty(), "no ha dicho que se pueda");
        let opciones = |nivel: &str| json!([{"id":"nivel","category":"thought_level","currentValue":nivel,
            "options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]);
        let dice = json!({"sessionUpdate":"config_option_update","configOptions":opciones("low")});
        acp.oye(&json!({"method":"session/update","params":{"update":dice}}));
        let r = acp.dice(Orden::Esfuerzo("high".into()));
        let pide = (r[0]["params"]["configId"].as_str(), r[0]["params"]["value"].as_str());
        assert_eq!(pide, (Some("nivel"), Some("high")));
        let (s, _) = acp.oye(&json!({"id":r[0]["id"],"result":{"configOptions":opciones("high")}}));
        assert_eq!(s, [Suceso::Esfuerzo(Some("high".into()))]);
    }

    #[test]
    fn an_auto_of_its_own_is_not_taken_for_claudes() {
        // Theirs may ask nothing: Claude's "Ask only if risky" is asking first here.
        let theirs = Elegibles { modos: vec!["default".into(), "auto".into()], ..Default::default() };
        assert_eq!(theirs.a_su_manera("auto"), "default");
    }
}
