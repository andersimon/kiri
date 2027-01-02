//! La lengua de Claude Code cuando se le lleva desde fuera (`--output-format stream-json`).
//!
//! Comprobado con la versión 2.1.358: las pruebas de abajo usan líneas suyas, recortadas.

use crate::kept::Picture;
use crate::lock::{Lock, Verdict, away};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rust_i18n::t;
use serde_json::{Value, json};

use super::{
    Agente, Aparte, Capacidades, ClaseOpcion, ClasePermiso, DICHO_QUE_NO, DeQuien, DeSiempre, Encargo, Final, Imagen,
    Lengua, Limite, Modelo, Movil, ONLY_IF_RISKY, Opcion, OpcionPermiso, Orden, OrdenDeIa, Permiso, Pregunta, RESUME,
    Respuesta, Retoma, Suceso, YA_NO_ESTA, conexiones, en_llano, permisos_claude, texto, textos,
};
use super::asks_first::ASKS_FIRST;
use super::conexiones::CONEXION;
use super::told::{SAID_YES, WORDS_ONLY};
use crate::agentes::donde_escribe;
use crate::historial::dicho_por_la_persona;
use crate::lleno::Lleno;

/// Lo que apunta como dicho por la persona cuando se le para.
const PARADO: &str = "[Request interrupted";

/// Cómo empieza el número de cuando se le pregunta cómo está puesto, para reconocer su respuesta.
const COMO: &str = "kiri-como";
/// Y el de cuando se le pregunta cuánto lleva lleno el chat.
const CUANTO: &str = "kiri-cuanto";
/// Y los de cuando se le pide que se pueda seguir desde el móvil, o que deje de poderse.
const MOVIL: &str = "kiri-movil";
const SIN_MOVIL: &str = "kiri-sin-movil";
/// Y los de cuando se retira algo que se le ha escrito.
const RETIRA: &str = "kiri-retira";
/// The name Claude calls back with when kiri has asked to hear its tools before they run.
const GUARD: &str = "kiri-guard";
/// How many seconds Claude waits for the hook of a lock: the person may be away. If it runs out, the tool does not run.
const WAITS: u32 = 86_400;
/// Where the card kiri shows for a hook keeps the number of the call it is about.
pub const HOOKED: &str = "kiri_hook";

/// What kiri holds Claude to beyond its mode. It is asked for on saying hello, so it holds in every mode, also in
/// "Never ask", and for its helpers.
#[derive(Clone, Default, Debug, PartialEq)]
pub enum Guard {
    #[default]
    Nothing,
    /// It may answer, but use no tool.
    NoTools,
    /// It may change files only inside one folder.
    Inside(Lock),
    /// What `/away` does not let it do, and the folder lock if there is one. Shared with the chat: once `/away` is off it
    /// lets everything through.
    Away(away::Shared, Option<Lock>),
}

impl Guard {
    /// The folder lock in it, if there is one.
    fn lock(&self) -> Option<&Lock> {
        match self {
            Guard::Inside(lock) => Some(lock),
            Guard::Away(_, lock) => lock.as_ref(),
            Guard::Nothing | Guard::NoTools => None,
        }
    }
}

fn rules_on() -> Value {
    let both = ["Bash", "PowerShell"].iter();
    let rules: Vec<String> =
        both.flat_map(|shell| ASKS_FIRST.iter().map(move |command| format!("{shell}({command})"))).collect();
    json!({"subtype": "apply_flag_settings", "settings": {"permissions": {"ask": rules}}})
}

/// kiri sets no other permissions this way, so this leaves the person's own as they were.
fn rules_off() -> Value {
    json!({"subtype": "apply_flag_settings", "settings": {"permissions": null}})
}

fn set_mode(mode: &str) -> Value {
    json!({"subtype": "set_permission_mode", "mode": mode})
}

/// Where "Ask only if risky" stands. Claude is told to go into `auto` only once it has said it holds the rules, and they
/// come off only once it has said it is out. Each step keeps the number of the request it is waiting for.
#[derive(Default)]
enum Risky {
    #[default]
    Off,
    /// The rules are on their way.
    Rules(String),
    /// It has them, and has been told to go into `auto`.
    Entering(String),
    On,
    /// It has been told to go into another mode.
    Leaving(String),
}

#[derive(Default)]
pub struct Claude {
    /// Ya ha dicho algo: a partir de ahí atiende a lo que se le pida.
    ha_hablado: bool,
    pedidos: u32,
    /// Mensajes que ya han llegado trozo a trozo: su copia entera no se repite.
    a_trozos: HashSet<String>,
    interrumpido: bool,
    /// When the limit that refuses it resets, as it said last.
    refused_until: Option<i64>,
    /// Lo que tiene en marcha por detrás: su número y su frase.
    de_fondo: Vec<DeFondo>,
    elegido: bool,
    de_siempre: Option<DeSiempre>,
    /// Los cambios a los que aún no ha contestado, y cómo quedaría con cada uno.
    cambios: HashMap<String, Suceso>,
    /// A cuántos se espera, y lo que se le ha mandado mientras tanto.
    cambiando: usize,
    esperan: Vec<Value>,
    /// Cuánto le cabe a este chat, y si al llenarse lo resume ella. No se sabe hasta que lo dice.
    cabe: Option<(u64, bool)>,
    /// Lo que se le ha mandado desde aquí. Repite todo lo que le llega: lo que no esté, viene del móvil.
    mios: HashSet<String>,
    /// De eso, lo que se le ha escrito mientras trabajaba y aún no ha leído.
    a_mitad: HashSet<String>,
    /// Acaba de resumir: lo siguiente que meta por su cuenta es el resumen.
    ha_resumido: bool,
    /// Dónde se sigue desde el móvil, y cuál de las veces que se ha encendido es.
    enlace: Option<(String, u64)>,
    /// Whether it is asked to suggest the next message after each turn.
    suggests: bool,
    /// The chat is in "Ask only if risky" before Claude is even open.
    starts_risky: bool,
    risky: Risky,
    /// The steps into and out of it that are still to be answered: what is written waits for them.
    steps: HashSet<String>,
    guard: Guard,
    /// The calls the lock asked about, by their number: whatever reason Claude then gives, the person answers them.
    asked: HashSet<String>,
}

pub fn argumentos(
    retoma: Option<Retoma>,
    modelo: Option<&str>,
    esfuerzo: Option<&str>,
    modo: &str,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--include-partial-messages",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        // Never opened in `auto`: it goes there once it has the rules (`in_mode`).
        if modo == ONLY_IF_RISKY { "default" } else { modo },
        // No le deja hacer nada más: es para que luego, a mitad del chat, se le pueda decir que no pregunte.
        "--allow-dangerously-skip-permissions",
        // Repite lo que se le escribe: así se ve también lo que llega desde el móvil.
        "--replay-user-messages",
    ]
    .map(String::from)
    .to_vec();
    if let Some(modelo) = modelo {
        args.extend(["--model".into(), modelo.into()]);
    }
    if let Some(esfuerzo) = esfuerzo {
        args.extend(["--effort".into(), esfuerzo.into()]);
    }
    if let Some(Retoma { sesion, hasta }) = retoma {
        args.extend(["--resume".into(), sesion.into()]);
        if let Some(hasta) = hasta {
            // En otra aparte: la de antes se queda entera, con lo que vino después.
            args.extend(["--resume-session-at".into(), hasta.into(), "--fork-session".into()]);
        }
    }
    args
}

impl Claude {
    /// `elegido` es que se le ha pedido un modelo o cuánto piensa, o que sigue una conversación de antes: con lo
    /// que se abra no es lo suyo de siempre.
    pub fn nueva(elegido: bool) -> Self {
        Self { elegido, ..Default::default() }
    }

    pub fn suggesting(self, suggests: bool) -> Self {
        Self { suggests, ..self }
    }

    pub fn guarded(self, guard: Guard) -> Self {
        Self { guard, ..self }
    }

    /// The mode the chat is in. `argumentos` opens it with all but "Ask only if risky", which is set once it is open.
    pub fn in_mode(self, mode: &str) -> Self {
        Self { starts_risky: mode == ONLY_IF_RISKY, ..self }
    }

    /// A step into or out of "Ask only if risky": the request, and its number.
    fn step(&mut self, request: Value) -> (String, Value) {
        let line = self.control(request);
        let id = texto(&line, "request_id").to_string();
        self.cambiando += 1;
        self.steps.insert(id.clone());
        (id, line)
    }

    /// The rules first. The mode follows when Claude says it has them.
    fn enter_risky(&mut self) -> Value {
        let (id, line) = self.step(rules_on());
        self.risky = Risky::Rules(id);
        line
    }

    /// The mode first. The rules come off when Claude says it has changed.
    fn leave_risky(&mut self, mode: &str) -> Value {
        let (id, line) = self.step(set_mode(mode));
        self.risky = Risky::Leaving(id);
        line
    }

    fn change_mode(&mut self, mode: &str) -> Vec<Value> {
        if mode == ONLY_IF_RISKY {
            return vec![self.enter_risky()];
        }
        if matches!(self.risky, Risky::Off) {
            return vec![self.control(set_mode(mode))];
        }
        // After a plan Claude goes back to the mode it was in before it. From `auto` that would be `auto` again, by then
        // without the rules.
        let first = (mode == "plan").then(|| self.control(set_mode("default")));
        first.into_iter().chain([self.leave_risky(mode)]).collect()
    }

    /// Claude's answer to one of those steps. One that a later change has overtaken moves nothing.
    fn stepped(&mut self, id: &str, answer: &Value) -> (Vec<Suceso>, Vec<Value>) {
        let refused = texto(answer, "subtype") == "error";
        let (mut events, mut lines) = (vec![], vec![]);
        match std::mem::take(&mut self.risky) {
            Risky::Rules(asked) | Risky::Entering(asked) if asked == id && refused => {
                // It can't be in `auto` here: it goes to asking about everything.
                events = vec![no_risky(), Suceso::Modo("default".into())];
                lines.push(self.leave_risky("default"));
            }
            Risky::Rules(asked) if asked == id => {
                let (next, line) = self.step(set_mode(ONLY_IF_RISKY));
                self.risky = Risky::Entering(next);
                lines.push(line);
            }
            Risky::Entering(asked) if asked == id => self.risky = Risky::On,
            Risky::Leaving(asked) if asked == id && refused => {
                // Still in `auto`: the rules stay.
                self.risky = Risky::On;
                events = vec![Suceso::Aviso(texto(answer, "error").into()), Suceso::Modo(ONLY_IF_RISKY.into())];
            }
            Risky::Leaving(asked) if asked == id => lines.push(self.control(rules_off())),
            other => self.risky = other,
        }
        lines.extend(self.ha_cambiado());
        (events, lines)
    }

    /// The mode Claude says it is in.
    fn reports(&mut self, mode: &str) -> (Vec<Suceso>, Vec<Value>) {
        let says = Suceso::Modo(mode.into());
        match self.risky {
            // While it is being moved, what it says is old news.
            Risky::Rules(_) | Risky::Entering(_) | Risky::Leaving(_) => (vec![], vec![]),
            // There without being told to, as from the phone: the rules go on at once.
            Risky::Off if mode == ONLY_IF_RISKY => (vec![says], vec![self.enter_risky()]),
            // Out without being told to, as on changing to a model that lacks it. From a plan it comes back.
            Risky::On if mode != ONLY_IF_RISKY && mode != "plan" => {
                self.risky = Risky::Off;
                let told = (mode == "default").then(no_risky);
                (told.into_iter().chain([says]).collect(), vec![self.control(rules_off())])
            }
            _ => (vec![says], vec![]),
        }
    }

    fn control(&mut self, pedido: Value) -> Value {
        self.pide("kiri", pedido)
    }

    fn pide(&mut self, que: &str, pedido: Value) -> Value {
        self.pedidos += 1;
        json!({"type": "control_request", "request_id": format!("{que}-{}", self.pedidos), "request": pedido})
    }

    /// Con qué modelo está y cuánto piensa. Se le pregunta porque puede no ser lo que se le ha pedido.
    fn como_esta(&mut self) -> Value {
        self.pide(COMO, json!({"subtype": "get_settings"}))
    }

    /// Cuánto lleva lleno el chat y cuánto le cabe. Contesta sin gastar nada, también antes de hablar.
    fn cuanto_lleva(&mut self) -> Value {
        self.pide(CUANTO, json!({"subtype": "get_context_usage"}))
    }

    /// Lo que contesta. Lo que cabe no es lo que dice al acabar un turno: ahí cuenta lo que da de sí el modelo, y
    /// ella resume bastante antes.
    fn mide(&mut self, dicho: &Value) -> Vec<Suceso> {
        let cabe = dicho["autoWindowAhead"].as_u64().or(dicho["maxTokens"].as_u64()).unwrap_or_default();
        self.cabe = Some((cabe, dicho["isAutoCompactEnabled"] == true));
        // Si ya ha hablado, la misma cuenta que mientras habla: si no, bajaría un poco al acabar.
        let lleva = ocupa(&dicho["apiUsage"]).or(dicho["totalTokens"].as_u64());
        lleva.and_then(|lleva| self.lleno(lleva)).into_iter().collect()
    }

    fn lleno(&self, lleva: u64) -> Option<Suceso> {
        let (cabe, se_resume) = self.cabe?;
        Lleno::nuevo(lleva, cabe, se_resume).map(Suceso::Lleno)
    }

    /// Otro modelo, o pensar más o menos.
    fn cambia(&mut self, pedido: Value, queda: Suceso) -> Vec<Value> {
        self.cambiando += 1;
        self.elegido = true;
        let pide = self.control(pedido);
        self.cambios.insert(texto(&pide, "request_id").into(), queda);
        vec![pide]
    }

    /// No lo hace en orden: hasta que no contesta al cambio, a cómo está puesto diría lo de antes, y un mensaje lo
    /// contestaría el otro modelo.
    fn ha_cambiado(&mut self) -> Vec<Value> {
        self.cambiando = self.cambiando.saturating_sub(1);
        if self.cambiando > 0 { vec![] } else { self.sigue() }
    }

    /// Se mira cómo ha quedado y sale lo que esperaba.
    fn sigue(&mut self) -> Vec<Value> {
        let mut manda = vec![self.como_esta(), self.cuanto_lleva()];
        manda.append(&mut self.esperan);
        manda
    }

    /// Lo que contesta a encender lo del móvil.
    fn del_movil(&mut self, respuesta: &Value) -> Movil {
        let dicho = &respuesta["response"];
        if texto(respuesta, "subtype") == "error" {
            return Movil::Falla(sin_movil_porque(texto(respuesta, "error")));
        }
        let enlace = texto(dicho, "session_url");
        if !enlace.starts_with("https://") {
            return Movil::Falla(t!("engine.no_phone_link").into_owned());
        }
        self.enlace = Some((enlace.into(), dicho["bridge_epoch"].as_u64().unwrap_or_default()));
        Movil::Puesto(enlace.into())
    }

    /// Algo le ha pasado a la conexión con el móvil.
    fn va_el_movil(&mut self, linea: &Value) -> Option<Movil> {
        let (enlace, vez) = self.enlace.clone()?;
        if linea["bridge_epoch"].as_u64().is_some_and(|suya| suya != vez) {
            return None;
        }
        let queda = match texto(linea, "state") {
            "policy_disabled" => Movil::Falla(t!("engine.phone_disabled").into_owned()),
            "failed" if texto(linea, "failure_kind") == "ended_elsewhere" => Movil::Apagado,
            "failed" => return Some(Movil::Cortado),
            "connected" if linea["recovered"] == true => return Some(Movil::Puesto(enlace)),
            _ => return None,
        };
        self.enlace = None;
        Some(queda)
    }

    /// Lo que repite de lo que le han escrito. Solo se cuenta lo que no ha salido de aquí.
    fn repetido(&mut self, linea: &Value) -> Vec<Suceso> {
        let de_una_persona = texto(&linea["origin"], "kind") == "human" && linea["isSynthetic"] != true;
        let (numero, mio) = (texto(linea, "uuid"), self.mios.remove(texto(linea, "uuid")));
        if self.a_mitad.remove(numero) {
            return vec![Suceso::Leido(numero.into())];
        }
        if mio {
            return vec![Suceso::Numero(numero.into())];
        }
        let (texto, imagenes) = dicho_por_la_persona(&linea["message"]["content"]);
        if !de_una_persona || (texto.is_empty() && imagenes == 0) {
            return vec![];
        }
        vec![Suceso::Persona { texto, imagenes }, Suceso::Numero(numero.into())]
    }

    /// Cómo va algo que se le ha escrito. Lo cuenta de todo: solo hace falta de lo que se le escribe mientras trabaja.
    fn va_lo_escrito(&mut self, numero: &str, como: &str) -> Vec<Suceso> {
        let suceso: fn(String) -> Suceso = match como {
            "started" | "completed" => Suceso::Leido,
            "cancelled" => Suceso::Devuelto,
            _ => return vec![],
        };
        if self.a_mitad.remove(numero) { vec![suceso(numero.into())] } else { vec![] }
    }

    fn contestado(&mut self, respuesta: &Value) -> Vec<Suceso> {
        let dicho = &respuesta["response"];
        if dicho["cancelled"] == true {
            return self.va_lo_escrito(texto(dicho, "message_uuid"), "cancelled");
        }
        if texto(respuesta, "request_id").starts_with(MOVIL) {
            return vec![Suceso::Movil(self.del_movil(respuesta))];
        }
        if texto(respuesta, "request_id").starts_with(CONEXION) {
            return conexiones::contesta(respuesta).map(Suceso::Conexiones).into_iter().collect();
        }
        if texto(respuesta, "subtype") == "error" {
            // Una versión que no sabe decir cómo está no ha fallado en nada que se le haya pedido. Lo del móvil ya se
            // dio por apagado al pedirlo. Y lo que no sabe retirar, lo lee.
            let calla = [COMO, CUANTO, SIN_MOVIL, RETIRA].iter().any(|que| texto(respuesta, "request_id").starts_with(que));
            return if calla { vec![] } else { vec![Suceso::Aviso(texto(respuesta, "error").into())] };
        }
        if dicho["models"].is_array() {
            return vec![Suceso::Lista(Capacidades { de_siempre: self.de_siempre.take(), ..capacidades(dicho) })];
        }
        if dicho["maxTokens"].is_u64() {
            return self.mide(dicho);
        }
        // Ahí vienen todos los ajustes de la persona: solo se miran estos dos.
        let puesto = &dicho["applied"];
        let Some(modelo) = puesto["model"].as_str() else { return vec![] };
        let esfuerzo = puesto["effort"].as_str().map(String::from);
        if !self.elegido {
            self.de_siempre = Some(DeSiempre { modelo: modelo.into(), esfuerzo: esfuerzo.clone() });
        }
        vec![Suceso::Modelo(modelo.into()), Suceso::Esfuerzo(esfuerzo)]
    }

    fn mensaje_entero(&self, linea: &Value) -> Vec<Suceso> {
        let mensaje = &linea["message"];
        // Lo que cuenta de un fallo lo repite al acabar el turno, y es entonces cuando se enseña.
        let ya_visto = self.a_trozos.contains(texto(mensaje, "id")) || linea["is_api_error_message"] == true;
        if let Some(suyo) = whose(linea) {
            return de_un_agente(suyo, mensaje);
        }
        let mut sucesos = Vec::new();
        if linea["error"] == "rate_limit" {
            sucesos.push(Suceso::Refused(self.refused_until));
        }
        for bloque in mensaje["content"].as_array().into_iter().flatten() {
            match texto(bloque, "type") {
                "tool_use" => sucesos.push(Suceso::Herramienta {
                    id: texto(bloque, "id").into(),
                    nombre: texto(bloque, "name").into(),
                    entrada: bloque["input"].clone(),
                }),
                "text" if !ya_visto => {
                    sucesos.push(Suceso::Texto(texto(bloque, "text").into()));
                    sucesos.push(Suceso::FinTexto);
                }
                _ => {}
            }
        }
        sucesos
    }

    fn trozo(&mut self, linea: &Value) -> Vec<Suceso> {
        if !linea["parent_tool_use_id"].is_null() {
            return vec![];
        }
        let evento = &linea["event"];
        match texto(evento, "type") {
            "message_start" => {
                self.a_trozos.insert(texto(&evento["message"], "id").into());
                // Al acabar algo de fondo sigue ella sola, sin que nadie le escriba.
                let lleno = ocupa(&evento["message"]["usage"]).and_then(|lleva| self.lleno(lleva));
                let read = super::cache::from_claude(&evento["message"]["usage"]).map(Suceso::Cache);
                [Suceso::Empieza].into_iter().chain(lleno).chain(read).collect()
            }
            "message_delta" => {
                let output = evento["usage"]["output_tokens"].as_u64().map(super::Suceso::Output);
                ocupa(&evento["usage"]).and_then(|lleva| self.lleno(lleva)).into_iter().chain(output).collect()
            }
            "content_block_start" if texto(&evento["content_block"], "type") == "thinking" => {
                vec![Suceso::Pensando(String::new())]
            }
            "content_block_delta" => {
                let delta = &evento["delta"];
                match texto(delta, "type") {
                    "text_delta" => vec![Suceso::Texto(texto(delta, "text").into())],
                    "thinking_delta" => vec![Suceso::Pensando(texto(delta, "thinking").into())],
                    _ => vec![],
                }
            }
            "content_block_stop" => vec![Suceso::FinTexto],
            _ => vec![],
        }
    }

    /// What Claude asks the person. `held` is the locked folder, if the lock is what asks.
    fn permiso(linea: &Value, held: Option<&str>) -> Suceso {
        let mut pedido = linea["request"].clone();
        let mut said_first = vec![];
        if let Some(folder) = held {
            // The reason the lock gave Claude is said to the person in their words. A reason of its own stays.
            if pedido["decision_reason_type"] == "hook"
                && let Some(fields) = pedido.as_object_mut()
            {
                fields.remove("decision_reason");
            }
            said_first.push(t!("lock.warn", folder = folder).into_owned());
        }
        let pedido = &pedido;
        let entrada = pedido["input"].clone();
        let nombre = texto(pedido, "tool_name");
        let clase = match nombre {
            "AskUserQuestion" => ClasePermiso::Preguntas(preguntas(&entrada)),
            "ExitPlanMode" => ClasePermiso::Plan(texto(&entrada, "plan").into()),
            _ => ClasePermiso::Accion,
        };
        let mut opciones = vec![OpcionPermiso::nueva("si", &t!("permission.allow"), ClaseOpcion::Permitir)];
        let delicado = clase == ClasePermiso::Accion && permisos_claude::es_delicado(pedido);
        // Lo delicado se decide cada vez.
        // "Always" would not stop the lock from asking.
        let vetado = delicado || held.is_some() || pedido["suppress_always_allow_rule"] == true || pedido["managed_rules_only"] == true;
        if let (ClasePermiso::Accion, false) = (&clase, vetado)
            && let Some((nombre, detalle)) = permisos_claude::siempre(&pedido["permission_suggestions"])
        {
            opciones.push(OpcionPermiso { detalle, ..OpcionPermiso::nueva("siempre", &nombre, ClaseOpcion::PermitirSiempre) });
        }
        opciones.push(OpcionPermiso::nueva("no", &t!("permission.deny"), ClaseOpcion::Negar));
        Suceso::Permiso(Permiso {
            paso: None,
            id: texto(linea, "request_id").into(),
            herramienta: nombre.into(),
            entrada,
            opciones,
            de: pedido["agent_id"].as_str().map(Into::into),
            avisos: said_first.into_iter().chain(permisos_claude::avisos(pedido)).collect(),
            delicado,
            held: held.is_some(),
            clase,
            // Hacen falta tal cual para contestar «siempre».
            para_contestar: pedido["permission_suggestions"].clone(),
        })
    }

    /// Algo de lo que hacía de fondo ha acabado. Lo de los ayudantes de sus ayudantes no se cuenta, ni que uno suyo haya
    /// acabado bien: eso ya se ve en su fila.
    fn acaba_de_fondo(&self, linea: &Value) -> Vec<Suceso> {
        let id = texto(linea, "task_id");
        let Some(DeFondo { frase, es_agente, .. }) = self.de_fondo.iter().find(|una| una.id == id) else { return vec![] };
        let como = match texto(linea, "status") {
            "failed" => t!("engine.background_failed"),
            _ if *es_agente => return vec![],
            "completed" => t!("engine.background_done"),
            _ => t!("engine.background_stopped"),
        };
        vec![Suceso::Aviso(if frase.is_empty() { format!("{como}.") } else { format!("{como}: {frase}") })]
    }
}

/// Lo que ocupa una respuesta suya: lo que ha leído, sacado o no de lo que tenía guardado, y lo que ha escrito.
pub fn ocupa(gasto: &Value) -> Option<u64> {
    let partes = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"];
    Some(partes.iter().filter_map(|parte| gasto[parte].as_u64()).sum()).filter(|todo| *todo > 0)
}

/// Algo que tiene en marcha por detrás: una orden o un agente.
struct DeFondo {
    id: String,
    frase: String,
    es_agente: bool,
}

/// Lo que dice que tiene en marcha por detrás, menos lo suyo de siempre, que no es un encargo.
fn tareas_de_fondo(linea: &Value) -> Vec<DeFondo> {
    linea["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tarea| tarea["ambient"] != true)
        .map(|tarea| DeFondo {
            id: texto(tarea, "task_id").into(),
            frase: texto(tarea, "description").into(),
            es_agente: texto(tarea, "task_type") == "local_agent",
        })
        .collect()
}

fn aparte(id: &str, que: Aparte) -> Suceso {
    Suceso::Aparte { id: id.into(), que }
}

fn hace(id: &str, suceso: Suceso) -> Suceso {
    aparte(id, Aparte::Hace(Box::new(suceso)))
}

/// Para que guarde cómo estaba cada archivo antes de tocarlo, como hace en el terminal: es lo que deja volver atrás.
pub const CON_PUNTOS: (&str, &str) = ("CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING", "1");

/// Named account profiles of Claude Code, each under kiri's own settings folder with its own `CLAUDE_CONFIG_DIR`.
pub const ACCOUNTS_DIR: &str = "claude-accounts";
/// The standard account, the one in `~/.claude`.
pub const DEFAULT_ACCOUNT: &str = "default";

/// Whether an account name means the standard `~/.claude` profile.
pub fn is_default_account(account: Option<&str>) -> bool {
    matches!(account.map(str::trim), None | Some("") | Some(DEFAULT_ACCOUNT))
}

/// Folder-safe slug for a named account.
fn account_slug(name: &str) -> Option<String> {
    let slug: String = name.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    (!slug.is_empty()).then_some(slug)
}



/// The `CLAUDE_CONFIG_DIR` of a named account, or `None` for the standard one. Never a file outside kiri's folder.
pub fn account_config_dir(account: &str) -> Option<std::path::PathBuf> {
    if is_default_account(Some(account)) {
        return None;
    }
    Some(crate::guardado::sitio().join(ACCOUNTS_DIR).join(account_slug(account)?))
}

/// Lo que se le pone al abrirlo. Los pasos que le quedan, en los modelos nuevos, no se los apunta si no se le pide.
pub fn entorno(con_pasos: bool) -> Vec<(&'static str, &'static str)> {
    [CON_PUNTOS].into_iter().chain(con_pasos.then_some(("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1"))).collect()
}

/// What `init` says it has, turn by turn. Of the connections only the names: how each one is doing changes by itself.
fn tool_list(linea: &Value) -> Option<Suceso> {
    let tools = linea["tools"].as_array()?.iter().filter_map(Value::as_str).map(String::from);
    let servers = linea["mcp_servers"].as_array().into_iter().flatten().map(|server| format!("mcp:{}", texto(server, "name")));
    Some(Suceso::Tools(tools.chain(servers).collect()))
}

/// Un mensaje de un agente. Su texto llega siempre entero, no a trozos.
fn de_un_agente(suyo: &str, mensaje: &Value) -> Vec<Suceso> {
    let modelo = mensaje["model"].as_str().map(|modelo| aparte(suyo, Aparte::Modelo(modelo.into())));
    let mut sucesos: Vec<Suceso> = modelo.into_iter().collect();
    for bloque in mensaje["content"].as_array().into_iter().flatten() {
        let dicho = texto(bloque, "text");
        match texto(bloque, "type") {
            "tool_use" => sucesos.push(hace(suyo, Suceso::Herramienta {
                id: texto(bloque, "id").into(),
                nombre: texto(bloque, "name").into(),
                entrada: bloque["input"].clone(),
            })),
            "thinking" => sucesos.push(hace(suyo, Suceso::Pensando(texto(bloque, "thinking").into()))),
            "text" if !dicho.trim().is_empty() => {
                sucesos.push(hace(suyo, Suceso::Texto(dicho.into())));
                sucesos.push(hace(suyo, Suceso::FinTexto));
            }
            _ => {}
        }
    }
    sucesos
}

/// A skill that runs apart. Claude marks it like its own housekeeping (`ambient`), but it is named after the command.
fn skill_apart(linea: &Value, name: &str) -> bool {
    linea["ambient"] == true && texto(linea, name).starts_with('/')
}

/// Under which id a helper is kept: the step it was asked with. A skill typed by the person has none: its own number.
fn helper_id<'a>(linea: &'a Value, name: &str) -> Option<&'a str> {
    linea["tool_use_id"].as_str().or_else(|| linea["task_id"].as_str().filter(|_| skill_apart(linea, name)))
}

/// Whose line this is, if a helper's. Those of a typed skill say its name, the same in two runs: their number tells them apart.
fn whose(linea: &Value) -> Option<&str> {
    let parent = linea["parent_tool_use_id"].as_str()?;
    if parent.starts_with("forked-command-") {
        return Some(linea["agent_id"].as_str().unwrap_or(parent));
    }
    Some(parent)
}

/// Pone en marcha un agente, o una orden que se queda de fondo. Las que no se quedan son un paso como los demás.
fn empieza_aparte(linea: &Value) -> Option<Suceso> {
    let (id, tipo) = (helper_id(linea, "description")?, linea["subagent_type"].as_str());
    let de_fondo = linea["is_backgrounded"] != false;
    let housekeeping = linea["ambient"] == true && !skill_apart(linea, "description");
    if housekeeping || (tipo.is_none() && !de_fondo) {
        return None;
    }
    Some(aparte(id, Aparte::Empieza(Encargo {
        tarea: texto(linea, "description").into(),
        tipo: tipo.map(Into::into),
        encargo: texto(linea, "prompt").into(),
        para: linea["task_id"].as_str().map(Into::into),
        de_fondo,
    })))
}

fn lo_gastado(linea: &Value) -> Option<Suceso> {
    Some(aparte(linea["tool_use_id"].as_str()?, Aparte::Gasta(linea["usage"]["total_tokens"].as_u64()?)))
}

fn acaba_aparte(linea: &Value) -> Vec<Suceso> {
    let Some(id) = helper_id(linea, "summary") else { return vec![] };
    let como = match texto(linea, "status") {
        "completed" => Final::Bien,
        "failed" => Final::Mal,
        _ => Final::Parado,
    };
    let acaba = aparte(id, Aparte::Acaba { como, dice: texto(linea, "summary").into() });
    lo_gastado(linea).into_iter().chain([acaba]).collect()
}

/// Lo que le contesta una herramienta que pone algo en marcha es para ella, en inglés y con sus números. A la persona se
/// le da lo que ha dicho el agente o, si sigue, nada.
fn en_claro(dicho: String, mas: &Value) -> String {
    if dicho.starts_with("Async agent launched") {
        String::new()
    } else if dicho.starts_with("Command running in background") {
        t!("tool.still_running").into_owned()
    } else if mas["agentId"].is_string() && mas["content"].is_array() {
        texto_de_resultado(&mas["content"])
    } else {
        dicho
    }
}

impl Lengua for Claude {
    fn abierta(&self) -> bool {
        self.ha_hablado
    }

    fn saludo(&mut self) -> Vec<Value> {
        // Contesta en orden: al decir lo que sabe hacer ya se sabe con qué modelo.
        let mut hello = json!({"subtype": "initialize"});
        if self.suggests {
            hello["promptSuggestions"] = true.into();
        }
        if self.guard != Guard::Nothing {
            // No matcher: every tool.
            let mut heard = json!({"hookCallbackIds": [GUARD]});
            // If kiri cannot answer, the tool waits: it never runs unjudged.
            if matches!(self.guard, Guard::Inside(_) | Guard::Away(..)) {
                heard["timeout"] = WAITS.into();
            }
            hello["hooks"] = json!({"PreToolUse": [heard]});
        }
        let mut lines = vec![self.como_esta(), self.control(hello), self.cuanto_lleva()];
        if std::mem::take(&mut self.starts_risky) {
            lines.push(self.enter_risky());
        }
        lines
    }

    fn oye(&mut self, linea: &Value) -> (Vec<Suceso>, Vec<Value>) {
        self.ha_hablado = true;
        let sucesos = match (texto(linea, "type"), texto(linea, "subtype")) {
            ("control_response", _) => {
                let respuesta = &linea["response"];
                let id = texto(respuesta, "request_id");
                if self.steps.remove(id) {
                    return self.stepped(id, respuesta);
                }
                let mut sucesos = self.contestado(respuesta);
                let Some(cambio) = self.cambios.remove(texto(respuesta, "request_id")) else {
                    return (sucesos, vec![]);
                };
                if texto(respuesta, "subtype") == "error" {
                    sucesos.push(Suceso::Rechaza(Box::new(cambio)));
                }
                return (sucesos, self.ha_cambiado());
            }
            ("control_request", _) => match texto(&linea["request"], "subtype") {
                "can_use_tool" if self.guard == Guard::NoTools => {
                    let no = json!({"behavior": "deny", "message": WORDS_ONLY});
                    return (vec![], vec![answered(linea, no)]);
                }
                "can_use_tool" => {
                    let asked = self.asked.contains(texto(&linea["request"], "tool_use_id"));
                    let held = self.guard.lock().filter(|_| asked).map(Lock::folder);
                    vec![Self::permiso(linea, held)]
                }
                // A tool about to run. One that was not asked for gets the answer for what kiri does not know.
                "hook_callback" if self.guard != Guard::Nothing && texto(&linea["request"], "callback_id") == GUARD => {
                    return self.heard(linea);
                }
                // Algo que esta versión no sabe hacer: se le dice, para que no se quede esperando.
                otro => {
                    let no = json!({"type": "control_response", "response": {
                        "subtype": "error", "request_id": linea["request_id"],
                        "error": format!("kiri does not know how to do \"{otro}\"")}});
                    return (vec![], vec![no]);
                }
            },
            ("control_cancel_request", _) => {
                vec![Suceso::PermisoRetirado(texto(linea, "request_id").into())]
            }
            ("system", "init") => {
                let mut sucesos = vec![
                    Suceso::Sesion(texto(linea, "session_id").into()),
                    Suceso::Modelo(texto(linea, "model").into()),
                ];
                let (modo, mut manda) = self.reports(texto(linea, "permissionMode"));
                sucesos.extend(modo);
                sucesos.extend(tool_list(linea));
                // Recién abierta aún puede no saber desde cuándo resume, y cree que le cabe más.
                manda.push(self.cuanto_lleva());
                return (sucesos, manda);
            }
            ("system", "status") if linea["permissionMode"].is_string() => {
                return self.reports(texto(linea, "permissionMode"));
            }
            ("system", "compact_boundary") => {
                self.ha_resumido = true;
                vec![Suceso::Resumido(String::new())]
            }
            ("conversation_reset", _) => vec![Suceso::DeNuevo],
            ("prompt_suggestion", _) => vec![Suceso::Suggestion(texto(linea, "suggestion").into())],
            ("system", "background_tasks_changed") => {
                self.de_fondo = tareas_de_fondo(linea);
                vec![Suceso::DeFondo(self.de_fondo.iter().map(|una| una.frase.clone()).collect())]
            }
            ("system", "task_started") => empieza_aparte(linea).into_iter().collect(),
            ("system", "task_progress") => lo_gastado(linea).into_iter().collect(),
            ("system", "task_notification") => acaba_aparte(linea).into_iter().chain(self.acaba_de_fondo(linea)).collect(),
            ("stream_event", _) => self.trozo(linea),
            ("assistant", _) => self.mensaje_entero(linea),
            ("command_lifecycle", _) => self.va_lo_escrito(texto(linea, "command_uuid"), texto(linea, "state")),
            ("system", "bridge_state") => self.va_el_movil(linea).map(Suceso::Movil).into_iter().collect(),
            ("user", _) if linea["isReplay"] == true => self.repetido(linea),
            ("user", _) if linea["parent_tool_use_id"].is_string() => {
                let suyo = whose(linea).unwrap_or_default();
                resultados(linea).into_iter().map(|suceso| hace(suyo, suceso)).collect()
            }
            ("user", _) if linea["isSynthetic"] == true && std::mem::take(&mut self.ha_resumido) => {
                vec![Suceso::Resumido(dicho_por_la_persona(&linea["message"]["content"]).0)]
            }
            ("user", _) => {
                // Lo dice justo antes de acabar, también si lo han parado desde el móvil.
                self.interrumpido |= dicho_por_la_persona(&linea["message"]["content"]).0.starts_with(PARADO);
                resultados(linea)
            }
            ("rate_limit_event", _) => {
                let info = &linea["rate_limit_info"];
                self.refused_until = info["resetsAt"].as_i64().filter(|_| info["status"] == "rejected");
                let limites = limites(info);
                let credits = (info["isUsingOverage"] == true || info["overageInUse"] == true).then_some(Suceso::Credits);
                (!limites.is_empty()).then_some(Suceso::Limites(limites)).into_iter().chain(credits).collect()
            }
            ("result", subtipo) => {
                self.a_trozos.clear();
                // Lo ha parado la persona, o lo ha dejado para contestar a algo que no podía esperar.
                let lo_deja = texto(linea, "terminal_reason").starts_with("aborted");
                let cortado = std::mem::take(&mut self.interrumpido) || lo_deja;
                let mal = linea["is_error"].as_bool().unwrap_or(subtipo != "success");
                let error = (mal && !cortado).then(|| motivo(linea, subtipo));
                return (vec![Suceso::FinTurno { error }], vec![self.cuanto_lleva()]);
            }
            _ => vec![],
        };
        (sucesos, vec![])
    }

    fn dice(&mut self, orden: Orden) -> Vec<Value> {
        let espera = match &orden {
            // How it is set does not wait behind a message: the steps of "Ask only if risky" would never be answered
            // there, and an older mode would land after a newer one.
            Orden::Modelo(_) | Orden::Esfuerzo(_) | Orden::Modo(_) => false,
            Orden::Mensaje { .. } | Orden::AMitad { .. } | Orden::Resume => self.cambiando > 0,
            // Lo que se pide después de un mensaje va después.
            _ => !self.esperan.is_empty(),
        };
        let lineas = self.en_su_lengua(orden);
        if espera {
            self.esperan.extend(lineas);
            return vec![];
        }
        lineas
    }

    fn paciencia(&self) -> Option<Duration> {
        (self.cambiando > 0).then_some(super::PACIENCIA)
    }

    fn se_cansa(&mut self) -> (Vec<Suceso>, Vec<Value>) {
        self.cambiando = 0;
        (vec![], self.sigue())
    }
}

impl Claude {
    /// A tool about to run: it is answered by what it is held to, or left waiting while the person is asked.
    fn heard(&mut self, line: &Value) -> (Vec<Suceso>, Vec<Value>) {
        let call = &line["request"]["input"];
        let (tool, input, cwd) = (texto(call, "tool_name"), &call["tool_input"], texto(call, "cwd"));
        let judged = match &self.guard {
            Guard::Nothing => Verdict::GoOn,
            Guard::NoTools => Verdict::Refuse(WORDS_ONLY.into()),
            Guard::Inside(lock) => lock.judge(tool, input, cwd),
            // The stricter answer of the two: what `/away` refuses is not asked about.
            Guard::Away(away, lock) => match away.judge(tool, input, cwd) {
                Verdict::GoOn => lock.as_ref().map_or(Verdict::GoOn, |lock| lock.judge(tool, input, cwd)),
                refused => refused,
            },
        };
        let answer = match judged {
            Verdict::GoOn => json!({}),
            Verdict::Refuse(why) => verdict("deny", &why),
            Verdict::Ask(why) => {
                let number = texto(call, "tool_use_id");
                self.asked.insert(number.into());
                // Only in these two does Claude ask the person whenever a hook says to. In the others, for the files it
                // holds as sensitive (`.git`, `.claude`, `.bashrc`), it runs the command and asks nobody (2.1.358): so
                // kiri asks, and the hook waits for the answer.
                if !matches!(texto(call, "permission_mode"), "default" | "acceptEdits") {
                    let request = json!({"tool_name": call["tool_name"], "input": call["tool_input"],
                        "agent_id": call["agent_id"], "tool_use_id": number});
                    let asks = json!({"request_id": line["request_id"], "request": request});
                    let mut card = Self::permiso(&asks, self.guard.lock().map(Lock::folder));
                    if let Suceso::Permiso(card) = &mut card {
                        card.para_contestar = json!({HOOKED: number});
                    }
                    return (vec![card], vec![]);
                }
                verdict("ask", &why)
            }
        };
        (vec![], vec![answered(line, answer)])
    }

    /// The person's answer to a card of kiri's, given to the hook that waits for it.
    fn decided(&mut self, card: &Permiso, answer: Respuesta) -> Value {
        let line = json!({"request_id": card.id});
        match answer {
            Respuesta::Opcion(option) if option == "si" => {
                // Asked and allowed: a rule that asks about it again is not the lock asking.
                self.asked.remove(texto(&card.para_contestar, HOOKED));
                answered(&line, verdict("allow", SAID_YES))
            }
            Respuesta::No(why) if !why.is_empty() => answered(&line, verdict("deny", &format!("{DICHO_QUE_NO} {why}"))),
            Respuesta::Refused(why) => answered(&line, verdict("deny", &why)),
            _ => answered(&line, verdict("deny", DICHO_QUE_NO)),
        }
    }

    /// Un mensaje de aquí, con su número: al leerlo, lo repite con el mismo.
    fn escrito(&mut self, numero: String, texto: &str, imagenes: &[Imagen]) -> Value {
        let imagen = |imagen: &Imagen| {
            json!({"type": "image", "source": {"type": "base64", "media_type": imagen.tipo, "data": imagen.base64}})
        };
        let letra = (!texto.is_empty()).then(|| json!({"type": "text", "text": texto}));
        let contenido: Vec<Value> = imagenes.iter().map(imagen).chain(letra).collect();
        self.mios.insert(numero.clone());
        json!({"type": "user", "parent_tool_use_id": null, "session_id": "", "uuid": numero,
            "message": {"role": "user", "content": contenido}})
    }

    fn en_su_lengua(&mut self, orden: Orden) -> Vec<Value> {
        match orden {
            Orden::Mensaje { texto, imagenes } => {
                self.interrumpido = false;
                vec![self.escrito(uuid::Uuid::new_v4().to_string(), &texto, &imagenes)]
            }
            Orden::AMitad { id, texto, imagenes, ya } => {
                self.a_mitad.insert(id.clone());
                let mut linea = self.escrito(id, &texto, &imagenes);
                linea["priority"] = json!(if ya { "now" } else { "next" });
                vec![linea]
            }
            Orden::Retira(id) => {
                vec![self.pide(RETIRA, json!({"subtype": "cancel_async_message", "message_uuid": id}))]
            }
            Orden::Responder { permiso, respuesta } if permiso.para_contestar[HOOKED].is_string() => {
                vec![self.decided(&permiso, respuesta)]
            }
            Orden::Responder { permiso, respuesta } => {
                let entrada = &permiso.entrada;
                let respuesta = match (respuesta, &permiso.clase) {
                    (Respuesta::Opcion(id), _) if id == "si" => {
                        json!({"behavior": "allow", "updatedInput": entrada})
                    }
                    (Respuesta::Opcion(id), _) if id == "siempre" => {
                        json!({"behavior": "allow", "updatedInput": entrada,
                            "updatedPermissions": permiso.para_contestar})
                    }
                    (Respuesta::Respuestas(dichas), ClasePermiso::Preguntas(preguntas)) => {
                        let respuestas: serde_json::Map<String, Value> = preguntas
                            .iter()
                            .zip(dichas)
                            .map(|(pregunta, dicha)| (pregunta.texto.clone(), Value::String(dicha)))
                            .collect();
                        let mut entrada = entrada.clone();
                        entrada["answers"] = Value::Object(respuestas);
                        json!({"behavior": "allow", "updatedInput": entrada})
                    }
                    (Respuesta::Refused(why), _) => json!({"behavior": "deny", "message": why}),
                    (Respuesta::No(porque), _) if !porque.is_empty() => {
                        json!({"behavior": "deny", "message": format!("{DICHO_QUE_NO} {porque}")})
                    }
                    _ => json!({"behavior": "deny", "message": DICHO_QUE_NO}),
                };
                vec![json!({"type": "control_response", "response": {
                    "subtype": "success", "request_id": permiso.id, "response": respuesta}})]
            }
            Orden::Interrumpir => {
                self.interrumpido = true;
                vec![self.control(json!({"subtype": "interrupt"}))]
            }
            Orden::PararFondo => {
                let ids: Vec<String> = self.de_fondo.iter().map(|una| una.id.clone()).collect();
                ids.iter().map(|id| self.control(json!({"subtype": "stop_task", "task_id": id}))).collect()
            }
            Orden::ParaUno(id) => vec![self.control(json!({"subtype": "stop_task", "task_id": id}))],
            Orden::Resume => self.en_su_lengua(Orden::Mensaje { texto: RESUME.into(), imagenes: vec![] }),
            Orden::Modelo(modelo) => {
                self.cambia(json!({"subtype": "set_model", "model": modelo}), Suceso::Modelo(modelo))
            }
            Orden::Esfuerzo(nivel) => {
                let pedido = json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": nivel}});
                self.cambia(pedido, Suceso::Esfuerzo(Some(nivel)))
            }
            Orden::Modo(modo) => self.change_mode(&modo),
            Orden::Movil(Some(nombre)) => {
                vec![self.pide(MOVIL, json!({"subtype": "remote_control", "enabled": true, "name": nombre}))]
            }
            Orden::Movil(None) => {
                self.enlace = None;
                vec![self.pide(SIN_MOVIL, json!({"subtype": "remote_control", "enabled": false}))]
            }
            Orden::Conexiones(que) => vec![self.pide(CONEXION, que.en_su_lengua())],
        }
    }
}

/// The answer to something Claude asked for.
fn answered(line: &Value, response: Value) -> Value {
    json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": line["request_id"], "response": response}})
}

/// What a tool about to run is told: `deny` or `ask`, and why.
fn verdict(decision: &str, reason: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": decision,
        "permissionDecisionReason": reason}})
}

fn no_risky() -> Suceso {
    Suceso::Aviso(t!("engine.no_risky").into_owned())
}

/// Por qué no se puede seguir en el móvil, si es de lo que se sabe decir en claro.
fn sin_movil_porque(dicho: &str) -> String {
    if dicho.contains("subscription") {
        t!("engine.phone_plan").into_owned()
    } else if dicho.contains("organization's policy") {
        t!("engine.phone_org").into_owned()
    } else {
        dicho.into()
    }
}

fn motivo(linea: &Value, subtipo: &str) -> String {
    let dicho = texto(linea, "result");
    if !dicho.is_empty() {
        return dicho.into();
    }
    let errores: Vec<&str> = linea["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    // Lo segundo, si se vuelve a un mensaje que ya no está en su archivo.
    const YA_NO: [&str; 2] = ["No conversation found with session ID", "No message found with message.uuid of"];
    if errores.iter().any(|error| YA_NO.iter().any(|ya_no| error.starts_with(ya_no))) {
        YA_NO_ESTA.into()
    } else if errores.is_empty() {
        t!("engine.ended_with_error", kind = subtipo).into_owned()
    } else {
        errores.join("\n")
    }
}

/// Si se va a pagar por uso, con una clave que la persona tenga puesta en los ajustes de Claude. Lo dice al saludar, antes
/// de gastar nada. De la cuenta no se mira nada más.
fn cobra(cuenta: &Value) -> Option<bool> {
    let (clave, con_que) = (texto(cuenta, "apiKeySource"), texto(cuenta, "tokenSource"));
    let con_clave = !matches!(clave, "" | "none" | "oauth") || con_que.starts_with("ANTHROPIC_AUTH_TOKEN") || con_que == "apiKeyHelper";
    // En una nube de empresa tampoco se paga con el plan.
    let en_una_nube = !matches!(texto(cuenta, "apiProvider"), "" | "firstParty");
    if con_clave || en_una_nube {
        return Some(true);
    }
    let con_el_plan = !matches!(con_que, "" | "none") || !texto(cuenta, "subscriptionType").is_empty();
    con_el_plan.then_some(false)
}

fn capacidades(respuesta: &Value) -> Capacidades {
    let lista = |clave: &str| respuesta[clave].as_array().map_or(&[][..], Vec::as_slice).iter();
    Capacidades {
        modelos: lista("models")
            .map(|m| Modelo {
                valor: texto(m, "value").into(),
                nombre: texto(m, "displayName").into(),
                detalle: texto(m, "description").into(),
                esfuerzos: textos(&m["supportedEffortLevels"]),
                antiguo: m["overflow"] == true,
                sin_abrir: false,
            })
            .collect(),
        ordenes: lista("commands").filter(|c| se_ensena(c)).map(orden).collect(),
        agentes: agentes(lista("agents")),
        de_siempre: None,
        cobra: cobra(&respuesta["account"]),
    }
}

/// Así llama Claude a un ayudante que se nombra en un mensaje: «@agent-panadero». En kiri se escribe sin eso.
pub const AGENTE: &str = "agent-";

/// Lo escrito, con los ayudantes nombrados como los entiende Claude.
pub fn con_sus_agentes(texto: &str, agentes: &[Agente]) -> String {
    let mut dicho = texto.to_string();
    // De atrás adelante: así lo que se mete no mueve lo que falta por mirar.
    for (arroba, _) in texto.rmatch_indices('@') {
        if nombrado_en(texto, arroba).is_some_and(|nombre| agentes.iter().any(|uno| uno.nombre == nombre)) {
            dicho.insert_str(arroba + 1, AGENTE);
        }
    }
    dicho
}

/// Al revés, para leer lo que quedó guardado.
pub fn como_se_escribe(texto: &str) -> String {
    let mut dicho = texto.to_string();
    for (arroba, _) in texto.rmatch_indices('@') {
        let suyo = nombrado_en(texto, arroba).and_then(|nombre| nombre.strip_prefix(AGENTE));
        if suyo.is_some_and(|nombre| !nombre.is_empty()) {
            dicho.replace_range(arroba + 1..arroba + 1 + AGENTE.len(), "");
        }
    }
    dicho
}

/// A quién se nombra con esa arroba, si no es la de un correo ni la de un archivo.
fn nombrado_en(texto: &str, arroba: usize) -> Option<&str> {
    let pegada = texto[..arroba].chars().next_back().is_some_and(char::is_alphanumeric);
    let detras = &texto[arroba + 1..];
    let acaba = detras.find(|letra: char| !letra.is_alphanumeric() && !"-_:".contains(letra));
    let nombre = detras[..acaba.unwrap_or(detras.len())].trim_end_matches(':');
    let mut sigue = detras[nombre.len()..].chars();
    let es_archivo = match sigue.next() {
        Some('/' | '\\') => true,
        Some('.') => sigue.next().is_some_and(char::is_alphanumeric),
        _ => false,
    };
    (!pegada && !nombre.is_empty() && !es_archivo).then_some(nombre)
}

/// Primero los de la persona y los del proyecto. Los que trae Claude, detrás y contados en claro.
fn agentes<'a>(todos: impl Iterator<Item = &'a Value>) -> Vec<Agente> {
    let (mut suyos, mut de_claude) = (vec![], vec![]);
    let locale = crate::i18n::current();
    for agente in todos {
        let (nombre, detalle) = (texto(agente, "name"), texto(agente, "description"));
        match en_llano::ayudante(nombre, detalle, &locale) {
            // El que vale para todo se llama como él y hace lo que ya hace él.
            Some(_) if nombre == "claude" => {}
            Some(detalle) => de_claude.push(Agente { nombre: nombre.into(), detalle }),
            None => suyos.push(Agente { nombre: nombre.into(), detalle: detalle.into() }),
        }
    }
    suyos.append(&mut de_claude);
    suyos
}

/// Algunas son para sus programas y no para una persona, y otras ya solo dicen que se han quitado. El modelo y
/// cuánto piensa se eligen en la lista de kiri; escritas a mano, le llegan igual.
fn se_ensena(orden: &Value) -> bool {
    let (nombre, detalle) = (texto(orden, "name"), texto(orden, "description"));
    let suya = nombre.starts_with("__") || nombre == "workflow-launch-exec";
    let de_kiri = orden["builtin"] == true && ["model", "effort"].contains(&nombre);
    !suya && !de_kiri && !detalle.starts_with("(removed)") && !detalle.starts_with("Renamed to ")
}

fn orden(c: &Value) -> OrdenDeIa {
    let larga = texto(c, "description");
    // Al final dice de quién es, y eso ya se cuenta aparte.
    let entera = larga.strip_suffix(texto(c, "descriptionEnding")).unwrap_or(larga);
    let corta = Some(texto(c, "menuDescription")).filter(|corta| !corta.is_empty());
    let nombre = texto(c, "name");
    let otros = textos(&c["aliases"]);
    // Las que vienen de la cuenta pueden ser de Anthropic o de la persona.
    let de_anthropic = |nombre: &str| nombre.starts_with("anthropic-skills:");
    let de_claude = c["builtin"] == true || de_anthropic(nombre) || otros.iter().any(|otro| de_anthropic(otro));
    let de = match texto(c, "source") {
        "project" => DeQuien::Proyecto,
        "" => DeQuien::Ia,
        _ if de_claude => DeQuien::Ia,
        _ => DeQuien::Tuya,
    };
    let pide = texto(c, "argumentHint");
    let locale = crate::i18n::current();
    let en_llano = match de {
        DeQuien::Ia => en_llano::orden(nombre, &locale),
        _ => en_llano::habilidad(nombre, entera, &locale).map(|detalle| (detalle, pide.to_string())),
    };
    let (detalle, pide) = en_llano.unwrap_or((corta.unwrap_or(entera).trim().into(), pide.into()));
    OrdenDeIa { nombre: nombre.into(), detalle, pide, otros, de }
}

fn preguntas(entrada: &Value) -> Vec<Pregunta> {
    entrada["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Pregunta {
            texto: texto(p, "question").into(),
            varias: p["multiSelect"].as_bool().unwrap_or(false),
            opciones: p["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| Opcion {
                    valor: texto(o, "label").into(),
                    nombre: texto(o, "label").into(),
                    detalle: texto(o, "description").into(),
                })
                .collect(),
        })
        .collect()
}

fn limites(info: &Value) -> Vec<Limite> {
    [("five_hour", "5 horas", 5 * 3_600), ("seven_day", "Semana", 7 * 86_400)]
        .iter()
        .filter_map(|(clave, nombre, dura)| {
            let ventana = &info["unifiedWindows"][clave];
            Some(Limite {
                nombre,
                usado: ventana["utilization"].as_f64()? as f32,
                renueva: ventana["resetsAt"].as_i64().unwrap_or(0),
                dura: *dura,
            })
        })
        .collect()
}

/// El texto de un resultado: a veces es una frase y a veces una lista de bloques.
pub fn texto_de_resultado(contenido: &Value) -> String {
    match contenido {
        Value::String(texto) => texto.clone(),
        Value::Array(bloques) => bloques
            .iter()
            .map(|b| match texto(b, "type") {
                "text" => Cow::from(texto(b, "text")),
                "image" => t!("tool.image"),
                _ => Cow::from(""),
            })
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn resultados(linea: &Value) -> Vec<Suceso> {
    linea["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| texto(b, "type") == "tool_result")
        .flat_map(|b| {
            let (id, dicho) = (texto(b, "tool_use_id"), texto_de_resultado(&b["content"]));
            let escribe = donde_escribe(&dicho).map(|donde| aparte(id, Aparte::Escribe(donde)));
            let images = b["content"].as_array().into_iter().flatten().filter(|part| texto(part, "type") == "image");
            let images = images.filter_map(|part| Picture::from_base64(texto(&part["source"], "data")));
            let pictures = crate::motor::with_images(id, images);
            let result = Suceso::Resultado {
                id: id.into(),
                texto: en_claro(dicho, &linea["tool_use_result"]),
                error: b["is_error"].as_bool().unwrap_or(false),
            };
            escribe.into_iter().chain([result]).chain(pictures)
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::motor::Imagen;
    use crate::motor::told::{AwayNo, not_in_away};

    fn oye(claude: &mut Claude, linea: Value) -> Vec<Suceso> {
        claude.oye(&linea).0
    }

    #[test]
    fn se_sabe_si_se_va_a_pagar_por_uso_antes_de_mandar_nada() {
        // Como lo cuenta la 2.1.356 al saludar.
        assert_eq!(cobra(&json!({"tokenSource": "claude.ai", "subscriptionType": "max", "apiProvider": "firstParty"})), Some(false));
        assert_eq!(cobra(&json!({"tokenSource": "none", "apiKeySource": "ANTHROPIC_API_KEY", "apiProvider": "firstParty"})), Some(true));
        assert_eq!(cobra(&json!({"tokenSource": "ANTHROPIC_AUTH_TOKEN", "apiKeySource": "none", "apiProvider": "firstParty"})), Some(true));
        assert_eq!(cobra(&json!({"tokenSource": "none", "apiKeySource": "apiKeyHelper"})), Some(true));
        assert_eq!(cobra(&json!({"apiProvider": "bedrock"})), Some(true));
        // La 2.1.358, con el plan, ya solo dice cuál es; con una clave no lo nombra, aunque se haya entrado.
        assert_eq!(cobra(&json!({"subscriptionType": "Claude Max", "apiProvider": "firstParty"})), Some(false));
        assert_eq!(cobra(&json!({"tokenSource": "claude.ai", "apiKeySource": "ANTHROPIC_API_KEY", "apiProvider": "firstParty"})), Some(true));
        assert_eq!(cobra(&json!({"tokenSource": "ANTHROPIC_AUTH_TOKEN", "apiProvider": "firstParty"})), Some(true));
        // Sin haber entrado, o si no lo dice, no se sabe.
        for no_se_sabe in [json!({"tokenSource": "none", "apiProvider": "firstParty"}), Value::Null] {
            assert_eq!(cobra(&no_se_sabe), None);
        }
    }

    #[test]
    fn the_next_message_is_only_asked_for_when_wanted() {
        let hello = |claude: &mut Claude| claude.saludo()[1]["request"].clone();
        assert_eq!(hello(&mut Claude::default()), json!({"subtype": "initialize"}));
        let mut claude = Claude::default().suggesting(true);
        assert_eq!(hello(&mut claude), json!({"subtype": "initialize", "promptSuggestions": true}));
        // As the real one sends it, a moment after the result.
        let line = json!({"type":"prompt_suggestion","suggestion":"more options","uuid":"u","session_id":"s"});
        assert_eq!(oye(&mut claude, line), [Suceso::Suggestion("more options".into())]);
    }

    #[test]
    fn with_nothing_to_hold_it_to_the_hello_is_the_same_as_ever() {
        // Byte for byte: whoever never uses a guard must not be able to tell it is there.
        let hello = |claude: Claude| {
            let mut claude = claude;
            claude.saludo()[1].to_string()
        };
        let plain = r#"{"type":"control_request","request_id":"kiri-2","request":{"subtype":"initialize"}}"#;
        assert_eq!(hello(Claude::default()), plain);
        assert_eq!(hello(Claude::default().guarded(Guard::Nothing)), plain);
    }

    /// As the 2.1.358 asks before a tool runs, with other ids and paths.
    fn about_to(callback: &str, tool: &str, input: Value) -> Value {
        json!({"type":"control_request","request_id":"r-1","request":{"subtype":"hook_callback","callback_id":callback,
            "input":{"session_id":"s","transcript_path":"C:\\Users\\ana\\.claude\\projects\\C--shop\\s.jsonl",
                "cwd":"C:\\shop","permission_mode":"bypassPermissions","hook_event_name":"PreToolUse","tool_name":tool,
                "tool_input":input,"tool_use_id":"toolu_1"},"tool_use_id":"toolu_1"}})
    }

    #[test]
    fn with_no_tools_every_one_is_heard_and_refused() {
        let mut claude = Claude::default().guarded(Guard::NoTools);
        assert_eq!(claude.saludo()[1]["request"],
            json!({"subtype":"initialize","hooks":{"PreToolUse":[{"hookCallbackIds":["kiri-guard"]}]}}));
        for tool in ["Read", "Edit", "Bash", "mcp__files__write_file"] {
            let (events, lines) = claude.oye(&about_to("kiri-guard", tool, json!({})));
            assert!(events.is_empty() && lines.len() == 1, "{events:?} {lines:?}");
            assert_eq!(lines[0]["response"]["subtype"], "success");
            assert_eq!(lines[0]["response"]["request_id"], "r-1");
            let said = &lines[0]["response"]["response"]["hookSpecificOutput"];
            assert_eq!((said["hookEventName"].as_str(), said["permissionDecision"].as_str()), (Some("PreToolUse"), Some("deny")));
            assert!(!said["permissionDecisionReason"].as_str().unwrap().is_empty());
        }
        // One that is asked for all the same is refused, without showing a card.
        let line = json!({"type":"control_request","request_id":"r-2","request":{"subtype":"can_use_tool",
            "tool_name":"Bash","input":{"command":"ls"}}});
        let (events, lines) = claude.oye(&line);
        assert_eq!(events, []);
        assert_eq!(lines[0]["response"]["request_id"], "r-2");
        assert_eq!(lines[0]["response"]["response"]["behavior"], "deny");
    }

    /// Locked to `src/studio` of a project that is not there: nothing is read or written.
    fn locked() -> Claude {
        let project = std::path::Path::new(r"C:\kiri-no-such-shop");
        Claude::default().guarded(Guard::Inside(Lock::kept(project, "src/studio")))
    }

    fn in_the_shop(tool: &str, input: Value) -> Value {
        let mut line = about_to("kiri-guard", tool, input);
        line["request"]["input"]["cwd"] = json!(r"C:\kiri-no-such-shop");
        // Where a hook that says to ask is enough.
        line["request"]["input"]["permission_mode"] = json!("default");
        line
    }

    #[test]
    fn locked_to_a_folder_each_tool_is_judged_before_it_runs() {
        let mut claude = locked();
        assert_eq!(claude.saludo()[1]["request"],
            json!({"subtype":"initialize","hooks":{"PreToolUse":[{"hookCallbackIds":["kiri-guard"],"timeout":86400}]}}));
        let mut told = |line: Value| {
            let (events, lines) = claude.oye(&line);
            assert_eq!(events, []);
            assert_eq!((lines[0]["response"]["subtype"].as_str(), lines[0]["response"]["request_id"].as_str()), (Some("success"), Some("r-1")));
            lines[0]["response"]["response"].clone()
        };
        let edit = |path: &str| in_the_shop("Edit", json!({"file_path":path,"old_string":"a","new_string":"b","replace_all":false}));
        assert_eq!(told(edit(r"C:\kiri-no-such-shop\src\studio\y.txt")), json!({}));
        let outside = told(edit(r"C:\kiri-no-such-shop\other\x.txt"))["hookSpecificOutput"].clone();
        assert_eq!((outside["hookEventName"].as_str(), outside["permissionDecision"].as_str()), (Some("PreToolUse"), Some("deny")));
        assert!(outside["permissionDecisionReason"].as_str().unwrap().contains("\"src/studio\""));
        let command = told(in_the_shop("Bash", json!({"command":"echo hi > made.txt"})));
        assert_eq!(command["hookSpecificOutput"]["permissionDecision"], "ask");
        assert_eq!(told(in_the_shop("Bash", json!({"command":"ls"}))), json!({}));
        // A helper's call comes the same way.
        let mut helpers = edit(r"C:\kiri-no-such-shop\other\x2.txt");
        helpers["request"]["input"]["agent_id"] = json!("a1");
        assert_eq!(told(helpers)["hookSpecificOutput"]["permissionDecision"], "deny");
    }

    #[test]
    fn where_an_ask_could_reach_nobody_kiri_asks_and_the_hook_waits() {
        for mode in ["bypassPermissions", "auto", "plan", "dontAsk", ""] {
            let mut claude = locked();
            let mut line = in_the_shop("Bash", json!({"command":"echo x > .git/config"}));
            line["request"]["input"]["permission_mode"] = json!(mode);
            let (events, lines) = claude.oye(&line);
            assert!(lines.is_empty(), "{mode}: {lines:?}");
            let [Suceso::Permiso(card)] = &events[..] else { panic!("{events:?}") };
            assert!(card.held && card.herramienta == "Bash", "{mode}");
            assert_eq!((card.id.as_str(), card.entrada["command"].as_str()), ("r-1", Some("echo x > .git/config")));
            assert_eq!(card.avisos, ["This could change files outside src/studio."]);
            assert_eq!(card.opciones.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["si", "no"]);
            let answers = [
                (Respuesta::Opcion("si".into()), "allow"),
                (Respuesta::No(String::new()), "deny"),
                (Respuesta::No("not there".into()), "deny"),
            ];
            for (answer, decision) in answers {
                let said = claude.dice(Orden::Responder { permiso: card.clone(), respuesta: answer });
                assert_eq!(said[0]["response"]["request_id"], "r-1");
                let said = &said[0]["response"]["response"]["hookSpecificOutput"];
                assert_eq!((said["hookEventName"].as_str(), said["permissionDecision"].as_str()), (Some("PreToolUse"), Some(decision)));
            }
            // If Claude stops waiting, the card goes.
            let gone = json!({"type":"control_cancel_request","request_id":"r-1"});
            assert_eq!(oye(&mut claude, gone), [Suceso::PermisoRetirado("r-1".into())]);
        }
    }

    #[test]
    fn what_the_lock_asks_is_for_the_person_to_answer_in_their_words() {
        let asked = |claude: &mut Claude, kind: &str| {
            claude.oye(&in_the_shop("Bash", json!({"command":"echo hi > made.txt"})));
            let ls = json!([{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"echo"}],"behavior":"allow","destination":"localSettings"}]);
            let line = json!({"type":"control_request","request_id":"r-3","request":{"subtype":"can_use_tool",
                "tool_name":"Bash","input":{"command":"echo hi > made.txt"},"permission_suggestions":ls,
                "decision_reason":"This command could change files outside.","decision_reason_type":kind,"tool_use_id":"toolu_1"}});
            let sucesos = oye(claude, line);
            let [Suceso::Permiso(permiso)] = &sucesos[..] else { panic!("{sucesos:?}") };
            permiso.clone()
        };
        let held = asked(&mut locked(), "hook");
        assert!(held.held);
        assert_eq!(held.avisos, ["This could change files outside src/studio."]);
        assert_eq!(held.opciones.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["si", "no"]);
        // It is told by the number of the call: a rule of the person's own, or a sensitive file, names another reason.
        for kind in ["rule", "safetyCheck"] {
            let card = asked(&mut locked(), kind);
            assert!(card.held && card.avisos.len() > 1, "{kind}: {:?}", card.avisos);
        }
        // What the lock did not ask about is as ever, and so is what a hook asks in a chat that is not locked.
        let mut claude = locked();
        let line = json!({"type":"control_request","request_id":"r-4","request":{"subtype":"can_use_tool",
            "tool_name":"Bash","input":{"command":"ls"},"decision_reason_type":"hook","tool_use_id":"toolu_9"}});
        assert!(matches!(&oye(&mut claude, line)[..], [Suceso::Permiso(card)] if !card.held));
        let free = asked(&mut Claude::default(), "hook");
        assert!(!free.held && free.opciones.len() == 3);
        assert_eq!(free.avisos, ["Claude Code warns: This command could change files outside."]);
    }

    /// `/away` on, on a project that is not there, and the folder lock too if asked: nothing is read or written.
    fn away(lock: Option<&str>) -> (Claude, away::Shared) {
        let project = std::path::Path::new(r"C:\kiri-no-such-shop");
        let shared = away::Shared::default();
        shared.set(Some(away::Limits::new(project, None)));
        let lock = lock.map(|folder| Lock::kept(project, folder));
        (Claude::default().guarded(Guard::Away(shared.clone(), lock)), shared)
    }

    /// A call of a tool in that project, in "Never ask", and what kiri answers the hook.
    fn in_never_ask(claude: &mut Claude, tool: &str, input: Value) -> (Vec<Suceso>, Vec<Value>) {
        let mut line = in_the_shop(tool, input);
        line["request"]["input"]["permission_mode"] = json!("bypassPermissions");
        claude.oye(&line)
    }

    #[track_caller]
    fn answered_by_the_hook(claude: &mut Claude, tool: &str, input: Value) -> Value {
        let (events, lines) = in_never_ask(claude, tool, input);
        assert_eq!(events, [], "nobody is asked");
        assert_eq!(lines[0]["response"]["request_id"], "r-1");
        lines[0]["response"]["response"].clone()
    }

    #[track_caller]
    fn denied(claude: &mut Claude, tool: &str, input: Value) -> String {
        let said = answered_by_the_hook(claude, tool, input)["hookSpecificOutput"].clone();
        assert_eq!((said["hookEventName"].as_str(), said["permissionDecision"].as_str()), (Some("PreToolUse"), Some("deny")));
        said["permissionDecisionReason"].as_str().unwrap().to_string()
    }

    #[test]
    fn with_away_on_it_is_refused_at_once_also_in_never_ask() {
        let (mut claude, _) = away(None);
        assert_eq!(claude.saludo()[1]["request"],
            json!({"subtype":"initialize","hooks":{"PreToolUse":[{"hookCallbackIds":["kiri-guard"],"timeout":86400}]}}));
        for (tool, input, why) in [
            ("Bash", json!({"command":"git push --force"}), AwayNo::Push),
            ("PowerShell", json!({"command":"git push origin --delete old"}), AwayNo::Push),
            ("Read", json!({"file_path":r"C:\kiri-no-such-shop\.env"}), AwayNo::Secret),
            ("Bash", json!({"command":"rm -rf .git"}), AwayNo::NoWayBack),
            ("Edit", json!({"file_path":r"C:\kiri-no-such-elsewhere\x.txt"}), AwayNo::Outside),
        ] {
            assert_eq!(denied(&mut claude, tool, input), not_in_away(why), "{tool} {why:?}");
        }
        assert_eq!(answered_by_the_hook(&mut claude, "Bash", json!({"command":"git push -u origin x"})), json!({}));
        assert_eq!(answered_by_the_hook(&mut claude, "Read", json!({"file_path":r"C:\kiri-no-such-shop\src\main.rs"})), json!({}));
        // A helper's call comes the same way.
        let mut helpers = in_the_shop("Bash", json!({"command":"git push -f"}));
        helpers["request"]["input"]["agent_id"] = json!("a1");
        let (_, lines) = claude.oye(&helpers);
        assert_eq!(lines[0]["response"]["response"]["hookSpecificOutput"]["permissionDecision"], "deny");
    }

    #[test]
    fn with_away_and_the_folder_lock_the_stricter_answer_wins() {
        let (mut claude, _) = away(Some("src/studio"));
        // What only the lock holds it to: it refuses as ever.
        let inside_the_project = json!({"file_path":r"C:\kiri-no-such-shop\other\x.txt"});
        assert!(denied(&mut claude, "Edit", inside_the_project).contains("\"src/studio\""));
        // What `/away` refuses is not asked about, though the lock would ask.
        let both = json!({"command":"echo x > ../kiri-no-such-elsewhere/x"});
        assert_eq!(denied(&mut claude, "Bash", both), not_in_away(AwayNo::Outside));
        // And what only the lock doubts is asked about, as ever.
        let (events, lines) = in_never_ask(&mut claude, "Bash", json!({"command":"echo x > made.txt"}));
        assert!(lines.is_empty(), "{lines:?}");
        let [Suceso::Permiso(card)] = &events[..] else { panic!("{events:?}") };
        assert!(card.held);
        assert_eq!(card.avisos, ["This could change files outside src/studio."]);
        // Also when Claude is the one that asks about it again.
        let call = json!({"type":"control_request","request_id":"r-3","request":{"subtype":"can_use_tool",
            "tool_name":"Bash","input":{"command":"echo x > made.txt"},"tool_use_id":"toolu_1"}});
        assert!(matches!(&oye(&mut claude, call)[..], [Suceso::Permiso(card)] if card.held));
    }

    #[test]
    fn with_away_off_again_the_hook_that_stays_lets_everything_through() {
        let (mut claude, shared) = away(Some("src/studio"));
        shared.set(None);
        assert_eq!(answered_by_the_hook(&mut claude, "Bash", json!({"command":"git push --force"})), json!({}));
        // The lock that came with it goes on holding.
        let outside = json!({"file_path":r"C:\kiri-no-such-shop\other\x.txt"});
        assert!(denied(&mut claude, "Edit", outside).contains("\"src/studio\""));
    }

    #[test]
    fn a_call_back_kiri_did_not_ask_for_is_answered_as_one_it_does_not_know() {
        let unknown = |mut claude: Claude, callback: &str| {
            let (events, lines) = claude.oye(&about_to(callback, "Edit", json!({})));
            assert_eq!(events, []);
            assert_eq!(lines, [json!({"type":"control_response","response":{"subtype":"error","request_id":"r-1",
                "error":"kiri does not know how to do \"hook_callback\""}})]);
        };
        unknown(Claude::default(), "kiri-guard");
        unknown(Claude::default().guarded(Guard::NoTools), "someone-elses");
    }

    #[test]
    fn el_texto_que_llega_a_trozos_no_se_repite_con_el_mensaje_entero() {
        let mut c = Claude::default();
        oye(&mut c, json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m1"}}}));
        let trozo = oye(&mut c, json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"listo"}}}));
        assert_eq!(trozo, [Suceso::Texto("listo".into())]);
        let entero = oye(&mut c, json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","content":[{"type":"text","text":"listo"}]}}));
        assert_eq!(entero, []);
    }

    #[test]
    fn un_mensaje_que_no_ha_venido_a_trozos_si_se_ensena() {
        let entero = oye(&mut Claude::default(), json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m2","content":[{"type":"text","text":"Sin saldo"}]}}));
        assert_eq!(entero, [Suceso::Texto("Sin saldo".into()), Suceso::FinTexto]);
    }

    #[test]
    fn un_fallo_no_se_lee_dos_veces() {
        // Recortado de lo que cuenta la 2.1.356 sin haber entrado.
        let dicho = "Not logged in · Please run /login";
        let mut c = Claude::default();
        let entero = json!({"type":"assistant","parent_tool_use_id":null,"error":"authentication_failed","is_api_error_message":true,"message":{"id":"m3","content":[{"type":"text","text":dicho}]}});
        assert_eq!(oye(&mut c, entero), []);
        let fin = json!({"type":"result","subtype":"success","is_error":true,"result":dicho});
        assert_eq!(oye(&mut c, fin), [Suceso::FinTurno { error: Some(dicho.into()) }]);
    }

    #[test]
    fn pide_permiso_y_se_contesta_con_lo_mismo_que_pedia() {
        let mut c = Claude::default();
        let entrada = json!({"file_path":"C:\\x\\hola.txt","content":"hola\n"});
        let sucesos = oye(&mut c, json!({"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":entrada,"permission_suggestions":[{"type":"setMode","mode":"acceptEdits","destination":"session"}],"tool_use_id":"t1"}}));
        let [Suceso::Permiso(permiso)] = &sucesos[..] else { panic!("{sucesos:?}") };
        assert_eq!(permiso.opciones.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["si", "siempre", "no"]);

        let si = c.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::Opcion("si".into()) });
        assert_eq!(si[0]["response"]["request_id"], "r1");
        assert_eq!(si[0]["response"]["response"], json!({"behavior":"allow","updatedInput":entrada}));

        let siempre = c.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::Opcion("siempre".into()) });
        assert_eq!(siempre[0]["response"]["response"]["updatedPermissions"][0]["mode"], "acceptEdits");

        let no = c.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::No("Mejor en otra carpeta".into()) });
        assert_eq!(no[0]["response"]["response"], json!({"behavior":"deny","message":"The person said no. Mejor en otra carpeta"}));
    }

    #[test]
    fn lo_que_no_ofrece_para_siempre_no_se_pone() {
        let botones = |pedido: Value| {
            let mut linea = json!({"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"x"}}});
            linea["request"].as_object_mut().unwrap().extend(pedido.as_object().unwrap().clone());
            let sucesos = oye(&mut Claude::default(), linea);
            let [Suceso::Permiso(permiso)] = &sucesos[..] else { panic!("{sucesos:?}") };
            (permiso.opciones.iter().map(|o| o.id.clone()).collect::<Vec<_>>(), permiso.delicado)
        };
        let ls = json!([{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"localSettings"}]);
        assert_eq!(botones(json!({"permission_suggestions":ls})), (vec!["si".into(), "siempre".into(), "no".into()], false));
        assert_eq!(botones(json!({"permission_suggestions":[]})), (vec!["si".into(), "no".into()], false));
        let vetado = json!({"permission_suggestions":ls,"suppress_always_allow_rule":true});
        assert_eq!(botones(vetado), (vec!["si".into(), "no".into()], false));
        let delicado = json!({"permission_suggestions":ls,"default_to_no":true});
        assert_eq!(botones(delicado), (vec!["si".into(), "no".into()], true));
    }

    #[test]
    fn cuenta_lo_que_sigue_de_fondo_y_avisa_al_acabar() {
        let mut c = Claude::default();
        let tarea = json!({"task_id":"b2my1yzs5","task_type":"local_bash","description":"Sleep 12 seconds then print hecho"});
        let s = oye(&mut c, json!({"type":"system","subtype":"background_tasks_changed","tasks":[tarea,{"task_id":"z","ambient":true,"description":"suyo"}]}));
        assert_eq!(s, [Suceso::DeFondo(vec!["Sleep 12 seconds then print hecho".into()])]);
        // El turno acaba y la tarea sigue: se puede parar.
        assert_eq!(oye(&mut c, json!({"type":"result","subtype":"success","is_error":false})), [Suceso::FinTurno { error: None }]);
        let para = c.dice(Orden::PararFondo);
        assert_eq!((para.len(), para[0]["request"].clone()), (1, json!({"subtype":"stop_task","task_id":"b2my1yzs5"})));
        // La de un ayudante de su ayudante no es suya.
        assert_eq!(oye(&mut c, json!({"type":"system","subtype":"task_notification","task_id":"otra","status":"completed","owned_by_subagent":true})), []);
        let s = oye(&mut c, json!({"type":"system","subtype":"task_notification","task_id":"b2my1yzs5","status":"completed","summary":"Background command completed (exit code 0)"}));
        assert_eq!(s, [Suceso::Aviso("Something it was doing in the background finished: Sleep 12 seconds then print hecho".into())]);
        assert_eq!(oye(&mut c, json!({"type":"system","subtype":"background_tasks_changed","tasks":[]})), [Suceso::DeFondo(vec![])]);
        // Y sigue ella sola, sin que nadie le escriba. Lo de sus ayudantes no cuenta como empezar.
        let empieza = |padre: Value| json!({"type":"stream_event","parent_tool_use_id":padre,"event":{"type":"message_start","message":{"id":"m9"}}});
        assert_eq!(oye(&mut c, empieza(json!("t1"))), []);
        assert_eq!(oye(&mut c, empieza(Value::Null)), [Suceso::Empieza]);
    }

    #[test]
    fn a_skill_typed_by_the_person_that_runs_apart_is_seen_as_a_helper() {
        let mut c = Claude::default();
        let started = oye(&mut c, json!({"type":"system","subtype":"task_started","task_id":"a71","description":"/noisy","subagent_type":"general-purpose",
            "is_backgrounded":false,"task_type":"local_agent","prompt":"List the files","ambient":true}));
        let [Suceso::Aparte { id, que: Aparte::Empieza(job) }] = &started[..] else { panic!("{started:?}") };
        assert_eq!((id.as_str(), job.tarea.as_str(), job.de_fondo), ("a71", "/noisy", false));
        let ended = oye(&mut c, json!({"type":"system","subtype":"task_notification","task_id":"a71","status":"completed","summary":"/noisy","ambient":true}));
        assert!(matches!(&ended[..], [Suceso::Aparte { id, que: Aparte::Acaba { como: Final::Bien, .. } }] if id == "a71"), "{ended:?}");
        // Its steps come after the end, under the skill's name and its own number.
        let step = oye(&mut c, json!({"type":"assistant","parent_tool_use_id":"forked-command-noisy","agent_id":"a71",
            "message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}]}}));
        assert!(matches!(&step[..], [Suceso::Aparte { id, que: Aparte::Hace(_) }] if id == "a71"), "{step:?}");
        let result = oye(&mut c, json!({"type":"user","parent_tool_use_id":"forked-command-noisy","agent_id":"a71",
            "message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"SKILL.md","is_error":false}]}}));
        assert!(matches!(&result[..], [Suceso::Aparte { id, .. }] if id == "a71"), "{result:?}");
        // Its answer is the one the person reads.
        let answer = oye(&mut c, json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m2","model":"<synthetic>","content":[{"type":"text","text":"FOUND 1"}]}}));
        assert_eq!(answer, [Suceso::Texto("FOUND 1".into()), Suceso::FinTexto]);
    }

    #[test]
    fn a_skill_claude_runs_apart_goes_under_its_step_and_housekeeping_stays_out() {
        let mut c = Claude::default();
        let started = oye(&mut c, json!({"type":"system","subtype":"task_started","task_id":"a15","tool_use_id":"toolu_1","description":"/noisy",
            "subagent_type":"general-purpose","is_backgrounded":false,"prompt":"List","ambient":true}));
        assert!(matches!(&started[..], [Suceso::Aparte { id, .. }] if id == "toolu_1"), "{started:?}");
        let own = json!({"type":"system","subtype":"task_started","task_id":"z","description":"Housekeeping","subagent_type":"x","ambient":true});
        assert_eq!(oye(&mut c, own), []);
    }

    #[test]
    fn la_lista_de_pasos_solo_se_enciende_si_se_pide() {
        assert_eq!(entorno(false), [CON_PUNTOS]);
        assert_eq!(entorno(true), [CON_PUNTOS, ("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1")]);
    }

    #[test]
    fn de_un_agente_solo_se_avisa_en_el_chat_si_ha_fallado() {
        // Que acaba bien ya se ve en su fila, y ella misma lo cuenta después.
        let mut c = Claude::default();
        let tarea = |id: &str, tipo: &str| json!({"task_id":id,"task_type":tipo,"description":"Contar"});
        oye(&mut c, json!({"type":"system","subtype":"background_tasks_changed","tasks":[tarea("a", "local_agent"),tarea("b", "local_bash")]}));
        let avisos = |id: &str, como: &str| {
            let linea = json!({"type":"system","subtype":"task_notification","task_id":id,"status":como});
            c.acaba_de_fondo(&linea).len()
        };
        assert_eq!((avisos("a", "completed"), avisos("a", "stopped"), avisos("a", "failed")), (0, 0, 1));
        assert_eq!((avisos("b", "completed"), avisos("b", "stopped"), avisos("b", "failed")), (1, 1, 1));
    }

    #[test]
    fn las_preguntas_se_contestan_por_su_texto() {
        let mut c = Claude::default();
        let entrada = json!({"questions":[{"question":"¿Cuál?","header":"Estilo","multiSelect":false,"options":[{"label":"El 1","description":"tinta"},{"label":"El 2","description":"serie"}]}]});
        let sucesos = oye(&mut c, json!({"type":"control_request","request_id":"r2","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":entrada}}));
        let [Suceso::Permiso(permiso)] = &sucesos[..] else { panic!() };
        let ClasePermiso::Preguntas(preguntas) = &permiso.clase else { panic!() };
        assert_eq!(preguntas[0].opciones[1].nombre, "El 2");
        let r = c.dice(Orden::Responder { permiso: permiso.clone(), respuesta: Respuesta::Respuestas(vec!["El 2".into()]) });
        let r = &r[0]["response"]["response"];
        assert_eq!(r["behavior"], "allow");
        assert_eq!(r["updatedInput"]["answers"]["¿Cuál?"], "El 2");
        assert_eq!(r["updatedInput"]["questions"], entrada["questions"]);
    }

    #[test]
    fn el_plan_del_mes_sale_en_sus_dos_ventanas() {
        let refused = |c: &mut Claude, error: &str| {
            oye(c, json!({"type":"assistant","parent_tool_use_id":null,"error":error,"is_api_error_message":true,
                "message":{"id":"m9","model":"<synthetic>","content":[{"type":"text","text":"You've hit your 5-hour limit · resets 9:50pm"}]}}))
        };
        let mut c = Claude::default();
        oye(&mut c, json!({"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1_798_311_000,"rateLimitType":"five_hour"}}));
        assert_eq!(refused(&mut c, "rate_limit"), [Suceso::Refused(Some(1_798_311_000))]);
        assert_eq!(refused(&mut c, "authentication_failed"), []);
        let paid = json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","isUsingOverage":true}});
        assert_eq!(oye(&mut Claude::default(), paid), [Suceso::Credits]);
        // Of one that was let through, the hour is not when it can go on.
        oye(&mut c, json!({"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1_798_311_000}}));
        assert_eq!(refused(&mut c, "rate_limit"), [Suceso::Refused(None)]);
        let s = oye(&mut Claude::default(), json!({"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{"five_hour":{"utilization":0.17,"resetsAt":1798311000},"seven_day":{"utilization":0.55,"resetsAt":1798524000}}}}));
        let [Suceso::Limites(l)] = &s[..] else { panic!() };
        assert_eq!((l[0].nombre, l[1].nombre), ("5 horas", "Semana"));
        assert!((l[1].usado - 0.55).abs() < 1e-6);
        assert_eq!(oye(&mut Claude::default(), json!({"type":"rate_limit_event","rate_limit_info":{}})), []);
    }

    #[test]
    fn si_no_encuentra_la_conversacion_lo_dice_en_claro() {
        let perdida = json!({"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,
            "errors":["No conversation found with session ID: 11111111-2222-4333-8444-555555555555"]});
        let fin = |error: &str| [Suceso::FinTurno { error: Some(error.into()) }];
        assert_eq!(oye(&mut Claude::default(), perdida), fin(YA_NO_ESTA));
        let otra = json!({"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Se ha ido la luz"]});
        assert_eq!(oye(&mut Claude::default(), otra), fin("Se ha ido la luz"));
    }

    #[test]
    fn parar_no_se_cuenta_como_error() {
        let mut c = Claude::default();
        let fin = json!({"type":"result","subtype":"error_during_execution","is_error":true});
        assert!(matches!(&oye(&mut c, fin.clone())[..], [Suceso::FinTurno { error: Some(_) }]));
        c.dice(Orden::Interrumpir);
        assert_eq!(oye(&mut c, fin), [Suceso::FinTurno { error: None }]);
    }

    /// Encendido, como lo contesta: antes y después cuenta cómo va la conexión.
    fn con_el_movil(c: &mut Claude) -> String {
        let pide = c.dice(Orden::Movil(Some("La carta".into())));
        assert_eq!(pide[0]["request"], json!({"subtype":"remote_control","enabled":true,"name":"La carta"}));
        assert_eq!(oye(c, json!({"type":"system","subtype":"bridge_state","state":"ready"})), []);
        let url = "https://claude.ai/code/session_01";
        let si = oye(c, json!({"type":"control_response","response":{"subtype":"success","request_id":pide[0]["request_id"],
            "response":{"session_url":url,"connect_url":"https://claude.ai/code?environment=","environment_id":"",
                "bridge_epoch":1,"bridge_session_id":"cse_01","keeps_session_on_exit":false}}}));
        assert_eq!(si, [Suceso::Movil(Movil::Puesto(url.into()))]);
        assert_eq!(oye(c, json!({"type":"system","subtype":"bridge_state","state":"connected","bridge_epoch":1})), []);
        url.into()
    }

    #[test]
    fn dice_como_van_sus_conexiones() {
        use crate::motor::conexiones::{Pide, Situacion};
        let mut c = Claude::default();
        let pide = c.dice(Orden::Conexiones(Pide::Como));
        assert_eq!(pide[0]["request"], json!({"subtype":"mcp_status"}));
        let si = oye(&mut c, json!({"type":"control_response","response":{"subtype":"success","request_id":pide[0]["request_id"],
            "response":{"mcpServers":[{"name":"panes","status":"connected"}]}}}));
        let [Suceso::Conexiones(Ok(hay))] = &si[..] else { panic!("{si:?}") };
        assert_eq!((hay[0].nombre.as_str(), hay[0].como), ("panes", Situacion::Conectada));
        // Que no pueda volver a conectar no es un aviso en mitad del chat: se dice donde se ha pedido.
        let pide = c.dice(Orden::Conexiones(Pide::Reconecta("panes".into())));
        assert_eq!(pide[0]["request"], json!({"subtype":"mcp_reconnect","serverName":"panes"}));
        let no = json!({"type":"control_response","response":{"subtype":"error","request_id":pide[0]["request_id"],"error":"Connection closed"}});
        assert!(matches!(&oye(&mut c, no)[..], [Suceso::Conexiones(Err(_))]));
        let pide = c.dice(Orden::Conexiones(Pide::Enciende("panes".into(), false)));
        assert_eq!(pide[0]["request"], json!({"subtype":"mcp_toggle","serverName":"panes","enabled":false}));
        assert_eq!(oye(&mut c, json!({"type":"control_response","response":{"subtype":"success","request_id":pide[0]["request_id"]}})), []);
    }

    #[test]
    fn se_enciende_y_se_apaga_lo_de_seguirlo_en_el_movil() {
        let mut c = Claude::default();
        con_el_movil(&mut c);
        let pide = c.dice(Orden::Movil(None));
        assert_eq!(pide[0]["request"], json!({"subtype":"remote_control","enabled":false}));
        // Ya no hay nada que cortar.
        assert_eq!(oye(&mut c, json!({"type":"system","subtype":"bridge_state","state":"failed","bridge_epoch":1})), []);
        // Quien lo apaga ya lo sabe. Si mientras lo ha vuelto a encender, esto llega tarde.
        for como in ["success", "error"] {
            let no = json!({"type":"control_response","response":{"subtype":como,"request_id":pide[0]["request_id"]}});
            assert_eq!(oye(&mut c, no), []);
        }
    }

    #[test]
    fn si_no_se_puede_seguir_en_el_movil_dice_por_que() {
        let mut c = Claude::default();
        let numero = c.dice(Orden::Movil(Some(String::new())))[0]["request_id"].clone();
        for (dice, sale) in [
            ("Remote Control is only available with claude.ai subscriptions. Run /login", "You need a paid Claude plan"),
            ("Remote Control is disabled by your organization's policy.", "Your organization has this turned off."),
            ("Remote Control cannot start", "Remote Control cannot start"),
        ] {
            let no = json!({"type":"control_response","response":{"subtype":"error","request_id":numero,"error":dice}});
            let [Suceso::Movil(Movil::Falla(porque))] = &oye(&mut c, no)[..] else { panic!("{dice}") };
            assert!(porque.starts_with(sale), "{porque}");
        }
        let vacia = json!({"type":"control_response","response":{"subtype":"success","request_id":numero,"response":{}}});
        assert!(matches!(&oye(&mut c, vacia)[..], [Suceso::Movil(Movil::Falla(_))]));
    }

    #[test]
    fn si_se_corta_la_conexion_se_dice_y_al_volver_tambien() {
        let mut c = Claude::default();
        let url = con_el_movil(&mut c);
        let va = |estado: &str| json!({"type":"system","subtype":"bridge_state","state":estado,"bridge_epoch":1});
        assert_eq!(oye(&mut c, va("failed")), [Suceso::Movil(Movil::Cortado)]);
        let mut vuelve = va("connected");
        vuelve["recovered"] = json!(true);
        assert_eq!(oye(&mut c, vuelve), [Suceso::Movil(Movil::Puesto(url))]);
        // De una vez anterior no se hace caso.
        assert_eq!(oye(&mut c, json!({"type":"system","subtype":"bridge_state","state":"failed","bridge_epoch":0})), []);
        let mut fuera = va("failed");
        fuera["failure_kind"] = json!("ended_elsewhere");
        assert_eq!(oye(&mut c, fuera), [Suceso::Movil(Movil::Apagado)]);
        con_el_movil(&mut c);
        assert!(matches!(&oye(&mut c, va("policy_disabled"))[..], [Suceso::Movil(Movil::Falla(_))]));
    }

    #[test]
    fn lo_que_se_escribe_en_el_movil_sale_y_lo_de_aqui_no_se_repite() {
        let mut c = Claude::default();
        let mio = c.dice(Orden::Mensaje { texto: "hola".into(), imagenes: vec![] });
        let repite = |numero: &Value, dicho: Value| json!({"type":"user","message":{"role":"user","content":dicho},
            "session_id":"s","parent_tool_use_id":null,"uuid":numero,"timestamp":"2026-12-27T05:16:56.796Z","isReplay":true});
        // De lo de aquí solo interesa con qué número se lo ha apuntado.
        let suyo = Suceso::Numero(texto(&mio[0], "uuid").into());
        assert_eq!(oye(&mut c, repite(&mio[0]["uuid"], json!([{"type":"text","text":"hola"}]))), [suyo]);
        // Lo que mete el programa por su cuenta no lo ha escrito nadie.
        assert_eq!(oye(&mut c, repite(&json!("x1"), json!("<local-command-stdout>nada</local-command-stdout>"))), []);
        let mut suyo = repite(&json!("x2"), json!([{"type":"image","source":{}},{"type":"text","text":"y ahora esto"}]));
        suyo["origin"] = json!({"kind":"human"});
        let sale = [Suceso::Persona { texto: "y ahora esto".into(), imagenes: 1 }, Suceso::Numero("x2".into())];
        assert_eq!(oye(&mut c, suyo.clone()), sale);
        suyo["isSynthetic"] = json!(true);
        assert_eq!(oye(&mut c, suyo), []);
    }

    /// Las líneas son las de la 2.1.356.
    #[test]
    fn al_resumir_se_sabe_lo_que_recuerda() {
        let mut c = Claude::default();
        let raya = json!({"type":"system","subtype":"compact_boundary","session_id":"s","uuid":"r","compact_metadata":{"trigger":"manual"}});
        assert_eq!(oye(&mut c, raya), [Suceso::Resumido(String::new())]);
        let dicho = |dicho: &str| json!({"type":"user","message":{"role":"user","content":dicho},"session_id":"s",
            "parent_tool_use_id":null,"uuid":"r2","isReplay":false,"isSynthetic":true});
        assert_eq!(oye(&mut c, dicho("Se habló del pan.")), [Suceso::Resumido("Se habló del pan.".into())]);
        // Lo que meta después por su cuenta ya no es el resumen.
        assert_eq!(oye(&mut c, dicho("Otra cosa")), []);
    }

    const TARDE: &str = "22222222-2222-4222-8222-222222222222";

    fn a_mitad(ya: bool) -> (Claude, Vec<Value>) {
        let mut c = Claude::default();
        let salen = c.dice(Orden::AMitad { id: TARDE.into(), texto: "y esto".into(), imagenes: vec![], ya });
        (c, salen)
    }

    fn va(como: &str) -> Value {
        json!({"type":"command_lifecycle","command_uuid":TARDE,"state":como,"uuid":"u","session_id":"s"})
    }

    fn repetido() -> Value {
        json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"y esto"}]},"session_id":"s",
            "parent_tool_use_id":null,"uuid":TARDE,"timestamp":"2026-12-27T15:36:52.612Z","isReplay":true})
    }

    #[test]
    fn lo_que_se_escribe_mientras_trabaja_lo_lee_sin_parar() {
        // Con lo que contesta de verdad la 2.1.356: repite el mensaje justo cuando lo lee.
        let (mut c, salen) = a_mitad(false);
        assert_eq!((texto(&salen[0], "priority"), texto(&salen[0], "uuid")), ("next", TARDE));
        assert_eq!(salen[0]["message"]["content"], json!([{"type":"text","text":"y esto"}]));
        assert_eq!(oye(&mut c, va("queued")), []);
        assert_eq!(oye(&mut c, repetido()), [Suceso::Leido(TARDE.into())]);
        assert_eq!([oye(&mut c, va("started")), oye(&mut c, va("completed"))], [[], []]);
        // Si llega con la respuesta ya acabando, empieza otro turno con él, y lo dice al revés.
        let (mut c, _) = a_mitad(false);
        assert_eq!(oye(&mut c, va("started")), [Suceso::Leido(TARDE.into())]);
        assert_eq!(oye(&mut c, repetido()), [Suceso::Numero(TARDE.into())]);
        assert_eq!(texto(&a_mitad(true).1[0], "priority"), "now");
    }

    #[test]
    fn se_puede_retirar_mientras_no_lo_haya_leido() {
        let (mut c, _) = a_mitad(false);
        let pide = c.dice(Orden::Retira(TARDE.into()));
        assert_eq!(pide[0]["request"], json!({"subtype":"cancel_async_message","message_uuid":TARDE}));
        let contesta = |dicho: Value| json!({"type":"control_response","response":{"subtype":"success",
            "request_id":pide[0]["request_id"],"response":dicho}});
        let retirado = contesta(json!({"cancelled":true,"message_uuid":TARDE}));
        assert_eq!(oye(&mut c, va("cancelled")), [Suceso::Devuelto(TARDE.into())]);
        assert_eq!(oye(&mut c, retirado.clone()), []);
        // Una versión que solo contesta.
        assert_eq!(oye(&mut a_mitad(false).0, retirado), [Suceso::Devuelto(TARDE.into())]);
        // Ya lo ha leído, o no sabe retirarlo: no hay nada que decir.
        assert_eq!(oye(&mut a_mitad(false).0, contesta(json!({"cancelled":false}))), []);
        let no_sabe = json!({"type":"control_response","response":{"subtype":"error","request_id":pide[0]["request_id"],
            "error":"Unsupported control request subtype"}});
        assert_eq!(oye(&mut a_mitad(false).0, no_sabe), []);
        // Al parar un turno, lo que ya había leído también lo da por retirado.
        let (mut c, _) = a_mitad(false);
        oye(&mut c, repetido());
        assert_eq!(oye(&mut c, va("cancelled")), []);
    }

    #[test]
    fn dejar_lo_que_hace_para_contestar_ya_no_es_un_error() {
        let fin = |porque: &str| json!({"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":porque});
        assert_eq!(oye(&mut Claude::default(), fin("aborted_streaming")), [Suceso::FinTurno { error: None }]);
        assert!(matches!(&oye(&mut Claude::default(), fin("otra"))[..], [Suceso::FinTurno { error: Some(_) }]));
    }

    #[test]
    fn pararlo_desde_el_movil_tampoco_es_un_error() {
        let mut c = Claude::default();
        let parado = json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},
            "parent_tool_use_id":null,"uuid":"x"});
        assert_eq!(oye(&mut c, parado), []);
        let fin = json!({"type":"result","subtype":"error_during_execution","is_error":true});
        assert_eq!(oye(&mut c, fin), [Suceso::FinTurno { error: None }]);
    }

    #[test]
    fn lo_que_no_sabe_hacer_lo_contesta() {
        let (s, r) = Claude::default().oye(&json!({"type":"control_request","request_id":"r9","request":{"subtype":"algo_nuevo"}}));
        assert!(s.is_empty());
        assert_eq!(r[0]["response"]["subtype"], "error");
        assert_eq!(r[0]["response"]["request_id"], "r9");
    }

    /// Lo que cuenta la 2.1.356 de un agente, recortado.
    #[test]
    fn the_images_a_tool_answers_with_come_apart() {
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let content = json!([{"type":"text","text":"a shot"},
            {"type":"image","source":{"type":"base64","media_type":"image/png","data":png}},
            {"type":"image","source":{"type":"url","url":"http://x/a.png"}}]);
        let said = json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"s","content":content}]}});
        let events = oye(&mut Claude::default(), said);
        let [Suceso::Resultado { .. }, Suceso::Pictures { id, pictures }] = &events[..] else { panic!("{events:?}") };
        assert_eq!((id.as_str(), pictures.len()), ("s", 1));
    }

    #[test]
    fn de_un_agente_se_sabe_que_hace_con_que_modelo_y_como_acaba() {
        let mut c = Claude::default();
        let de = |que: Aparte| Suceso::Aparte { id: "t7".into(), que };
        let hace = |suceso: Suceso| de(Aparte::Hace(Box::new(suceso)));
        let s = oye(&mut c, json!({"type":"system","subtype":"task_started","task_id":"a6e2","tool_use_id":"t7","description":"Contar los archivos","subagent_type":"Explore","is_backgrounded":true,"spawn_depth":1,"task_type":"local_agent","prompt":"Cuenta cuántos hay"}));
        let encargo = Encargo { tarea: "Contar los archivos".into(), tipo: Some("Explore".into()), encargo: "Cuenta cuántos hay".into(), para: Some("a6e2".into()), de_fondo: true };
        assert_eq!(s, [de(Aparte::Empieza(encargo))]);
        let entrada = json!({"file_path":"C:/a/b.md"});
        let s = oye(&mut c, json!({"type":"assistant","parent_tool_use_id":"t7","agent_id":"a6e2","message":{"id":"m","model":"claude-haiku-5-5","content":[{"type":"thinking","thinking":""},{"type":"tool_use","id":"x","name":"Read","input":entrada}]}}));
        let lee = Suceso::Herramienta { id: "x".into(), nombre: "Read".into(), entrada };
        assert_eq!(s, [de(Aparte::Modelo("claude-haiku-5-5".into())), hace(Suceso::Pensando(String::new())), hace(lee)]);
        let s = oye(&mut c, json!({"type":"user","parent_tool_use_id":"t7","agent_id":"a6e2","message":{"role":"user","content":[{"tool_use_id":"x","type":"tool_result","content":"pan"}]}}));
        assert_eq!(s, [hace(Suceso::Resultado { id: "x".into(), texto: "pan".into(), error: false })]);
        let s = oye(&mut c, json!({"type":"system","subtype":"task_progress","task_id":"a6e2","tool_use_id":"t7","description":"Reading b.md","usage":{"total_tokens":20487,"tool_uses":1,"duration_ms":1590},"last_tool_name":"Read"}));
        assert_eq!(s, [de(Aparte::Gasta(20_487))]);
        let s = oye(&mut c, json!({"type":"assistant","parent_tool_use_id":"t7","message":{"id":"m2","model":"claude-haiku-5-5","content":[{"type":"text","text":"Hay tres"}]}}));
        assert_eq!(s[1..], [hace(Suceso::Texto("Hay tres".into())), hace(Suceso::FinTexto)]);
        let s = oye(&mut c, json!({"type":"system","subtype":"task_notification","task_id":"a6e2","tool_use_id":"t7","status":"completed","summary":"Hay tres","usage":{"total_tokens":22880,"tool_uses":6,"duration_ms":7330}}));
        assert_eq!(s, [de(Aparte::Gasta(22_880)), de(Aparte::Acaba { como: Final::Bien, dice: "Hay tres".into() })]);
    }

    #[test]
    fn se_puede_parar_uno_solo_y_se_sabe_que_se_ha_parado() {
        let mut c = Claude::default();
        assert_eq!(c.dice(Orden::ParaUno("afe1".into()))[0]["request"], json!({"subtype":"stop_task","task_id":"afe1"}));
        let s = oye(&mut c, json!({"type":"system","subtype":"task_notification","task_id":"afe1","tool_use_id":"t9","status":"stopped","summary":"Mirar todo despacio"}));
        assert_eq!(s, [Suceso::Aparte { id: "t9".into(), que: Aparte::Acaba { como: Final::Parado, dice: "Mirar todo despacio".into() } }]);
        // Al pararlo, a él le llega un mensaje como si lo hubiera cortado la persona: el turno de la principal sigue.
        oye(&mut c, json!({"type":"user","parent_tool_use_id":"t9","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}));
        assert!(!c.interrumpido);
    }

    #[test]
    fn una_orden_de_fondo_se_cuenta_aparte_y_la_que_no_lo_es_no() {
        let mut c = Claude::default();
        let orden = |de_fondo: bool| json!({"type":"system","subtype":"task_started","task_id":"b3","tool_use_id":"t8","description":"Esperar","is_backgrounded":de_fondo,"task_type":"local_bash"});
        assert_eq!(oye(&mut c, orden(false)), []);
        let encargo = Encargo { tarea: "Esperar".into(), tipo: None, encargo: String::new(), para: Some("b3".into()), de_fondo: true };
        assert_eq!(oye(&mut c, orden(true)), [Suceso::Aparte { id: "t8".into(), que: Aparte::Empieza(encargo) }]);
        // Lo que contesta es para ella: a la persona se le dice en claro, y se apunta dónde escribe.
        let s = oye(&mut c, json!({"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t8","content":"Command running in background with ID: b3. Output is being written to: C:\\T\\b3.output. You will be notified when it completes."}]}}));
        assert_eq!(s, [
            Suceso::Aparte { id: "t8".into(), que: Aparte::Escribe("C:\\T\\b3.output".into()) },
            Suceso::Resultado { id: "t8".into(), texto: "Still running in the background.".into(), error: false },
        ]);
    }

    #[test]
    fn lo_que_se_dicen_entre_ellos_no_se_le_ensena_a_la_persona() {
        let resultado = |dicho: Value, mas: Value| {
            let s = oye(&mut Claude::default(), json!({"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t7","content":[{"type":"text","text":dicho}]}]},"tool_use_result":mas}));
            let [Suceso::Resultado { texto, .. }] = &s[..] else { panic!("{s:?}") };
            texto.clone()
        };
        let lanzado = "Async agent launched successfully. (This tool result is internal metadata — never quote or paste any part of it)";
        assert_eq!(resultado(json!(lanzado), json!({"isAsync":true,"status":"async_launched"})), "");
        let vuelve = "[Subagent hand-back] The text below is the final report\nHay tres";
        assert_eq!(resultado(json!(vuelve), json!({"status":"completed","agentId":"a9","content":[{"type":"text","text":"Hay tres"}]})), "Hay tres");
        assert_eq!(resultado(json!("tal cual"), Value::Null), "tal cual");
    }

    #[test]
    fn las_imagenes_van_delante_del_texto() {
        let m = Claude::default().dice(Orden::Mensaje { texto: "mira".into(), imagenes: vec![Imagen { tipo: "image/png".into(), base64: "QQ==".into() }] });
        let c = &m[0]["message"]["content"];
        assert_eq!((texto(&c[0], "type"), texto(&c[1], "text")), ("image", "mira"));
    }

    #[test]
    fn dice_lo_que_sabe_hacer_y_de_quien_es_cada_orden() {
        // Recortado de lo que contesta la 2.1.358.
        let s = oye(&mut Claude::default(), json!({"type":"control_response","response":{"subtype":"success","response":{
            "commands":[
                {"name":"marketing-hoy","description":"La ronda de cada día (project)","argumentHint":"","source":"project","descriptionEnding":" (project)"},
                {"name":"taste-skill","description":"Webs con gusto (user)","argumentHint":"","aliases":["design-taste-frontend"],"source":"user","descriptionEnding":" (user)"},
                {"name":"writing-plans","description":"Use when you have a spec or requirements for a multi-step task (user)","argumentHint":"[spec]","source":"user","descriptionEnding":" (user)"},
                {"name":"ronda","description":"Tres pasos (dynamic workflow)","source":"workflow","descriptionEnding":" (dynamic workflow)"},
                {"name":"deep-research","description":"Deep research harness (dynamic workflow)","builtin":true,"source":"workflow","descriptionEnding":" (dynamic workflow)"},
                {"name":"recien-salida","description":"Something new","argumentHint":"[name]","builtin":true},
                {"name":"docx","description":"Use this skill whenever (claude.ai sync)","aliases":["anthropic-skills:docx"],"source":"synced","descriptionEnding":" (claude.ai sync)"},
                {"name":"compact","description":"Free up context by summarizing the conversation so far","argumentHint":"<optional custom summarization instructions>","builtin":true},
                {"name":"code-review","description":"Review the current diff, or a PR number","aliases":["review"],"builtin":true,"menuDescription":"Review the current diff or a PR for bugs"},
                {"name":"model","description":"Set the AI model","builtin":true},
                {"name":"effort","description":"De la persona, que se llama igual (user)","source":"user","descriptionEnding":" (user)"},
                {"name":"__remote-workflow","description":"Run it"},
                {"name":"workflow-launch-exec","description":"Execute it"},
                {"name":"agents","description":"(removed) Ask Claude to create/manage subagents"},
                {"name":"extra-usage","description":"Renamed to /usage-credits"}],
            "agents":[
                {"name":"claude","description":"Catch-all for any task that doesn't fit a more specific agent."},
                {"name":"Plan","description":"Software architect agent for designing","model":"inherit"},
                {"name":"panadero","description":"Sabe de pan"}],
            "models":[
                {"value":"opus","displayName":"Opus 5.6","description":"For complex work","supportsEffort":true,"supportedEffortLevels":["low","high","max"]},
                {"value":"claude-haiku-4-5-20251001","displayName":"Haiku 4.5","description":"Fastest","overflow":true}]}}}));
        let [Suceso::Lista(sabe)] = &s[..] else { panic!("{s:?}") };
        let ordenes: Vec<_> = sabe.ordenes.iter().map(|o| (o.nombre.as_str(), o.detalle.as_str(), o.de)).collect();
        assert_eq!(ordenes, [
            ("marketing-hoy", "La ronda de cada día", DeQuien::Proyecto),
            ("taste-skill", "Webs con gusto", DeQuien::Tuya),
            // Y las habilidades de otros que se conocen, también.
            ("writing-plans", "Writes the plan before starting", DeQuien::Tuya),
            ("ronda", "Tres pasos", DeQuien::Tuya),
            // Las suyas se cuentan en español; de las que aún no se conocen, lo que diga él.
            ("deep-research", "Researches the web and hands you a report with sources", DeQuien::Ia),
            ("recien-salida", "Something new", DeQuien::Ia),
            ("docx", "Reads, creates and changes Word documents", DeQuien::Ia),
            ("compact", "Sums up the conversation to make room", DeQuien::Ia),
            ("code-review", "Looks for bugs in what has changed", DeQuien::Ia),
            ("effort", "De la persona, que se llama igual", DeQuien::Tuya),
        ]);
        let pide = |ix: usize| sabe.ordenes[ix].pide.as_str();
        assert_eq!([pide(2), pide(5), pide(7)], ["[spec]", "[name]", "<how to sum it up>"]);
        assert_eq!(sabe.ordenes[8].otros, ["review"]);
        // Los de la persona, delante. El que se llama como él no sale: sería nombrarle dos veces.
        let agentes: Vec<_> = sabe.agentes.iter().map(|a| (a.nombre.as_str(), a.detalle.as_str())).collect();
        assert_eq!(agentes, [("panadero", "Sabe de pan"), ("Plan", "Works out how to do something before starting")]);
        let modelos: Vec<_> = sabe.modelos.iter().map(|m| (m.valor.as_str(), m.esfuerzos.len(), m.antiguo)).collect();
        assert_eq!(modelos, [("opus", 3, false), ("claude-haiku-4-5-20251001", 0, true)]);
    }

    #[test]
    fn a_un_ayudante_se_le_nombra_sin_mas_y_claude_lo_recibe_como_lo_entiende() {
        let uno = |nombre: &str| Agente { nombre: nombre.into(), detalle: String::new() };
        let suyos = ["panadero", "Plan", "horno:pan-de-molde"].map(uno);
        for (escrito, le_llega) in [
            ("@panadero haz pan", "@agent-panadero haz pan"),
            ("que @Plan lo piense y (@panadero) lo haga", "que @agent-Plan lo piense y (@agent-panadero) lo haga"),
            ("@horno:pan-de-molde: dos", "@agent-horno:pan-de-molde: dos"),
            ("Díselo a @panadero.", "Díselo a @agent-panadero."),
        ] {
            assert_eq!(con_sus_agentes(escrito, &suyos), le_llega);
            assert_eq!(como_se_escribe(le_llega), escrito);
        }
        // Lo que ya lo lleva, otro nombre, un correo, un archivo o una carpeta se quedan como están.
        for igual in ["@agent-panadero", "@panaderos", "ana@panadero", "@panadero.md", "@panadero/masa.rs", "@ solo", "@"] {
            assert_eq!(con_sus_agentes(igual, &suyos), igual);
        }
        for igual in ["@agent-smith.md", "@agent-lista/uno", "ana@agent-panadero", "@agent-", "@src/pan.rs"] {
            assert_eq!(como_se_escribe(igual), igual);
        }
    }

    #[test]
    fn a_mitad_de_un_chat_se_le_puede_decir_que_no_pregunte_mas() {
        // Si no se abre con esto, la 2.1.358 contesta que no al cambio y sigue preguntando.
        const DEJA_CAMBIAR: &str = "--allow-dangerously-skip-permissions";
        for modo in ["default", "plan", "bypassPermissions"] {
            let args = argumentos(None, None, None, modo);
            assert!(args.iter().any(|a| a == DEJA_CAMBIAR), "{args:?}");
            // Pero empieza con el que se ha elegido.
            assert!(args.windows(2).any(|dos| dos == ["--permission-mode", modo]), "{args:?}");
            assert!(!args.iter().any(|a| a == "--dangerously-skip-permissions"));
        }
    }

    #[test]
    fn el_modelo_y_cuanto_piensa_van_al_arrancar_solo_si_se_han_elegido() {
        let args = argumentos(None, Some("haiku"), Some("low"), "default");
        for par in [["--model", "haiku"], ["--effort", "low"]] {
            assert!(args.windows(2).any(|dos| dos == par), "{args:?}");
        }
        assert!(!argumentos(None, None, None, "default").iter().any(|a| a == "--model" || a == "--effort"));
    }

    #[test]
    fn al_volver_atras_sigue_en_otra_y_la_de_antes_no_se_toca() {
        let con = |hasta| argumentos(Some(Retoma { sesion: "s1", hasta }), None, None, "default");
        let detras = |args: Vec<String>| args.iter().skip_while(|uno| *uno != "--resume").cloned().collect::<Vec<_>>();
        assert_eq!(detras(con(None)), ["--resume", "s1"]);
        assert_eq!(detras(con(Some("m3"))), ["--resume", "s1", "--resume-session-at", "m3", "--fork-session"]);
        // Con lo que contesta de verdad la 2.1.356 si ese mensaje ya no está.
        let falla = json!({"type":"result","subtype":"error_during_execution","is_error":true,
            "errors":["No message found with message.uuid of: 00000000-0000-4000-8000-000000000000"]});
        assert_eq!(oye(&mut Claude::default(), falla), [Suceso::FinTurno { error: Some(YA_NO_ESTA.into()) }]);
    }

    /// Que sí a lo que se le ha pedido en esa línea, y lo que hay que decirle después.
    fn hecho(c: &mut Claude, linea: &Value) -> Vec<Value> {
        c.oye(&json!({"type":"control_response","response":{"subtype":"success","request_id":linea["request_id"]}})).1
    }

    #[test]
    fn en_marcha_se_cambian_y_al_contestar_se_mira_como_ha_quedado() {
        let mut c = Claude::default();
        let alto = json!({"subtype":"apply_flag_settings","settings":{"effortLevel":"high"}});
        for (orden, pide) in [
            (Orden::Modelo("haiku".into()), json!({"subtype":"set_model","model":"haiku"})),
            (Orden::Esfuerzo("high".into()), alto),
        ] {
            let salen = c.dice(orden);
            assert_eq!(salen.iter().map(|linea| &linea["request"]).collect::<Vec<_>>(), [&pide]);
            // Antes de que conteste diría todavía lo de antes.
            // Y con otro modelo puede no caber lo mismo.
            let mira: Vec<_> = hecho(&mut c, &salen[0]).iter().map(|linea| linea["request"].clone()).collect();
            assert_eq!(mira, [json!({"subtype":"get_settings"}), json!({"subtype":"get_context_usage"})]);
        }
    }

    #[test]
    fn un_mensaje_espera_a_que_haya_cambiado_de_modelo() {
        let mut c = Claude::default();
        let di = |texto: &str| Orden::Mensaje { texto: texto.into(), imagenes: vec![] };
        let clase = |lineas: &[Value]| -> Vec<String> {
            lineas.iter().map(|linea| [texto(linea, "type"), texto(&linea["request"], "subtype")].concat()).collect()
        };
        let modelo = c.dice(Orden::Modelo("haiku".into()));
        let piensa = c.dice(Orden::Esfuerzo("low".into()));
        // Lo que venga detrás del mensaje tampoco se le adelanta.
        assert!(c.dice(di("hola")).is_empty() && c.dice(Orden::Interrumpir).is_empty());
        assert!(hecho(&mut c, &modelo[0]).is_empty());
        let salen = clase(&hecho(&mut c, &piensa[0]));
        assert_eq!(salen, [
            "control_requestget_settings", "control_requestget_context_usage", "user", "control_requestinterrupt",
        ]);
        assert_eq!(clase(&c.dice(di("otra"))), ["user"]);
    }

    #[test]
    fn si_no_contesta_al_cambio_el_mensaje_sale_igual() {
        let mut c = Claude::default();
        assert_eq!(c.paciencia(), None);
        let modelo = c.dice(Orden::Modelo("haiku".into()));
        assert!(c.dice(Orden::Mensaje { texto: "hola".into(), imagenes: vec![] }).is_empty());
        assert!(c.paciencia().is_some());
        let salen = c.se_cansa().1;
        assert_eq!((texto(&salen[0]["request"], "subtype"), texto(&salen[2], "type")), ("get_settings", "user"));
        assert_eq!(c.paciencia(), None);
        // Si al final contesta, se vuelve a mirar cómo ha quedado, y nada más.
        let mira = hecho(&mut c, &modelo[0]);
        assert!(mira.iter().all(|linea| texto(linea, "type") == "control_request") && mira.len() == 2);
    }

    /// Lo que contesta la 2.1.358, recortado. En lo demás van todos los ajustes de la persona, y no se miran.
    fn esta_puesto(modelo: &str, esfuerzo: Value) -> Value {
        json!({"type":"control_response","response":{"subtype":"success","request_id":"kiri-1","response":{
            "effective":{"model":"opus"},"applied":{"model":modelo,"effort":esfuerzo,"ultracode":false}}}})
    }

    /// Lo que contesta la 2.1.358 a cuánto lleva, recortado: lo demás son listas de lo que tiene cargado.
    fn lleva(dicho: Value) -> Value {
        json!({"type":"control_response","response":{"subtype":"success","request_id":"kiri-cuanto-3","response":dicho}})
    }

    fn lleno(lleva: u64, cabe: u64) -> Suceso {
        Suceso::Lleno(Lleno::nuevo(lleva, cabe, true).unwrap())
    }

    #[test]
    fn dice_cuanto_lleva_el_chat_antes_de_hablar_y_mientras_habla() {
        let mut c = Claude::default();
        let empieza = |gasto: Value, padre: Value| json!({"type":"stream_event","parent_tool_use_id":padre,"event":{"type":"message_start","message":{"id":"m1","usage":gasto}}});
        let gasto = json!({"input_tokens":2,"cache_creation_input_tokens":566,"cache_read_input_tokens":35441,"output_tokens":1});
        // What the request read goes apart, for the cache readout.
        let read = Suceso::Cache(crate::motor::cache::Read { cached: 35441, written: 566, fresh: 2 });
        // Sin saber cuánto le cabe, no se inventa.
        assert_eq!(oye(&mut c, empieza(gasto.clone(), Value::Null)), [Suceso::Empieza, read.clone()]);
        // Vacío ya lleva algo: sus instrucciones y sus herramientas.
        let vacio = lleva(json!({"totalTokens":30574,"maxTokens":1000000,"autoWindowAhead":400000,"isAutoCompactEnabled":true,"apiUsage":null}));
        assert_eq!(oye(&mut c, vacio), [lleno(30_574, 400_000)]);
        assert_eq!(oye(&mut c, empieza(gasto.clone(), Value::Null)), [Suceso::Empieza, lleno(36_010, 400_000), read]);
        // Lo de sus ayudantes va aparte: tienen su propio sitio.
        assert_eq!(oye(&mut c, empieza(gasto, json!("t1"))), []);
        let acaba = json!({"input_tokens":2,"cache_creation_input_tokens":566,"cache_read_input_tokens":35441,"output_tokens":25});
        let s = oye(&mut c, json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":acaba}}));
        assert_eq!(s, [lleno(36_034, 400_000), Suceso::Output(25)]);
        // Al acabar se le pregunta otra vez, y le sale lo mismo.
        let (_, pide) = c.oye(&json!({"type":"result","subtype":"success","is_error":false,"modelUsage":{"claude-haiku-4-5":{"contextWindow":1000000}}}));
        assert_eq!(pide.iter().map(|linea| &linea["request"]).collect::<Vec<_>>(), [&json!({"subtype":"get_context_usage"})]);
        let fin = lleva(json!({"totalTokens":36009,"maxTokens":400000,"autoWindowAhead":400000,"isAutoCompactEnabled":true,"apiUsage":acaba}));
        assert_eq!(oye(&mut c, fin), [lleno(36_034, 400_000)]);
    }

    #[test]
    fn si_no_se_resume_sola_o_no_dice_desde_cuando_vale_todo_lo_que_le_cabe() {
        let dicho = json!({"totalTokens":20000,"maxTokens":200000,"isAutoCompactEnabled":false,"apiUsage":null});
        let s = oye(&mut Claude::default(), lleva(dicho));
        assert_eq!(s, [Suceso::Lleno(Lleno::nuevo(20_000, 200_000, false).unwrap())]);
    }

    #[test]
    fn dice_que_ha_empezado_de_nuevo_y_se_le_puede_pedir_que_resuma() {
        let mut c = Claude::default();
        assert_eq!(oye(&mut c, json!({"type":"conversation_reset","new_conversation_id":"s2","trigger":"clear"})), [Suceso::DeNuevo]);
        let salen = c.dice(Orden::Resume);
        assert_eq!((salen.len(), &salen[0]["message"]["content"][0]["text"]), (1, &json!("/compact")));
        // Con un cambio de modelo por contestar, espera como un mensaje.
        c.dice(Orden::Modelo("haiku".into()));
        assert!(c.dice(Orden::Resume).is_empty());
    }

    #[test]
    fn hasta_que_no_dice_algo_no_se_sabe_si_atiende() {
        let mut c = Claude::default();
        c.saludo();
        assert!(!c.abierta());
        oye(&mut c, esta_puesto("claude-opus-5-6", Value::Null));
        assert!(c.abierta());
    }

    #[test]
    fn dice_con_que_modelo_esta_y_cuanto_piensa_de_verdad() {
        let mut c = Claude::default();
        // Se le pidió «xhigh», que este modelo no tiene: se queda en el de debajo.
        assert_eq!(oye(&mut c, esta_puesto("claude-opus-4-6", json!("high"))), [
            Suceso::Modelo("claude-opus-4-6".into()), Suceso::Esfuerzo(Some("high".into())),
        ]);
        assert_eq!(oye(&mut c, esta_puesto("claude-haiku-4-5-20251001", Value::Null))[1], Suceso::Esfuerzo(None));
    }

    #[test]
    fn dice_con_que_va_siempre_si_se_abre_sin_elegirle_nada() {
        let sabe = |mut c: Claude| {
            oye(&mut c, esta_puesto("claude-opus-5-6", json!("xhigh")));
            let lista = json!({"subtype":"success","response":{"models":[]}});
            let s = oye(&mut c, json!({"type":"control_response","response":lista}));
            let [Suceso::Lista(sabe)] = &s[..] else { panic!("{s:?}") };
            sabe.de_siempre.clone()
        };
        let suyo = DeSiempre { modelo: "claude-opus-5-6".into(), esfuerzo: Some("xhigh".into()) };
        assert_eq!(sabe(Claude::nueva(false)), Some(suyo));
        assert_eq!(sabe(Claude::nueva(true)), None);
    }

    #[test]
    fn un_claude_que_no_sabe_decir_como_esta_puesto_no_molesta() {
        let mut c = Claude::default();
        let no = |id: &Value| {
            let error = json!({"subtype":"error","request_id":id,"error":"Unknown request"});
            json!({"type":"control_response","response":error})
        };
        let saludo = c.saludo();
        for que in ["get_settings", "get_context_usage"] {
            let pregunta = saludo.iter().find(|linea| linea["request"]["subtype"] == que).unwrap();
            assert_eq!(oye(&mut c, no(&pregunta["request_id"])), []);
        }
        // Pero si no quiere algo que se le ha pedido, se dice, y qué era.
        for (orden, cambio) in [
            (Orden::Modelo("claude-inventado-9".into()), Suceso::Modelo("claude-inventado-9".into())),
            (Orden::Esfuerzo("max".into()), Suceso::Esfuerzo(Some("max".into()))),
        ] {
            let salen = c.dice(orden);
            let dicho = [Suceso::Aviso("Unknown request".into()), Suceso::Rechaza(Box::new(cambio))];
            assert_eq!(oye(&mut c, no(&salen[0]["request_id"])), dicho);
        }
    }

    // "Ask only if risky": Claude's `auto` mode, never without the "ask" rules.

    /// The requests in those lines, and "user" for a message.
    fn requests(lines: &[Value]) -> Vec<Value> {
        lines.iter().map(|line| if line["type"] == "user" { json!("user") } else { line["request"].clone() }).collect()
    }

    fn mode(mode: &str) -> Value {
        json!({"subtype": "set_permission_mode", "mode": mode})
    }

    fn rules_off() -> Value {
        json!({"subtype": "apply_flag_settings", "settings": {"permissions": null}})
    }

    fn write(claude: &mut Claude) -> Vec<Value> {
        claude.dice(Orden::Mensaje { texto: "hello".into(), imagenes: vec![] })
    }

    /// Claude's answer to the request in that line: what there is to tell, and what goes back.
    fn answer(claude: &mut Claude, line: &Value, error: Option<&str>) -> (Vec<Suceso>, Vec<Value>) {
        let subtype = if error.is_some() { "error" } else { "success" };
        claude.oye(&json!({"type": "control_response", "response": {
            "subtype": subtype, "request_id": line["request_id"], "error": error}}))
    }

    fn says_it_is_in(claude: &mut Claude, mode: &str) -> (Vec<Suceso>, Vec<Value>) {
        claude.oye(&json!({"type": "system", "subtype": "status", "status": null, "permissionMode": mode}))
    }

    /// One that is already in `auto`, with its rules.
    fn in_auto() -> Claude {
        let mut claude = Claude::default();
        let rules = claude.dice(Orden::Modo("auto".into()));
        let into = answer(&mut claude, &rules[0], None).1;
        answer(&mut claude, &into[0], None);
        claude
    }

    fn is_the_rules(request: &Value) -> bool {
        request["subtype"] == "apply_flag_settings" && request["settings"]["permissions"]["ask"].is_array()
    }

    fn cant() -> Suceso {
        Suceso::Aviso("Claude can't use \"Ask only if risky\" here, so it asks first.".into())
    }

    #[test]
    fn the_rules_cover_deleting_and_pushing_in_both_shells() {
        let line = Claude::default().dice(Orden::Modo("auto".into()));
        let rules = textos(&line[0]["request"]["settings"]["permissions"]["ask"]);
        for tool in ["Bash", "PowerShell"] {
            for command in [
                "git push", "git push *", "git clean *", "git reset --hard", "git reset --hard *", "git branch -D *",
                "rm *", "rmdir *", "del *", "Remove-Item *", "gh pr merge *", "gh release *", "gh repo delete *",
                "npm publish", "npm publish *", "cargo publish", "cargo publish *",
            ] {
                assert!(rules.contains(&format!("{tool}({command})")), "{tool}({command})");
            }
        }
        assert!(rules.iter().all(|rule| rule.starts_with("Bash(") || rule.starts_with("PowerShell(")), "{rules:?}");
    }

    #[test]
    fn into_auto_the_rules_go_first_and_the_mode_once_claude_has_them() {
        let mut claude = Claude::default();
        let rules = claude.dice(Orden::Modo("auto".into()));
        assert!(rules.len() == 1 && is_the_rules(&rules[0]["request"]), "{rules:?}");
        // What is written meanwhile waits for both.
        assert!(write(&mut claude).is_empty() && claude.paciencia().is_some());
        let into = answer(&mut claude, &rules[0], None).1;
        assert_eq!(requests(&into), [mode("auto")]);
        let (events, out) = answer(&mut claude, &into[0], None);
        assert_eq!(events, []);
        assert_eq!(requests(&out).last(), Some(&json!("user")));
        assert_eq!(claude.paciencia(), None);
    }

    #[test]
    fn out_of_auto_the_mode_goes_first_and_the_rules_come_off_once_claude_is_out() {
        for to in ["default", "acceptEdits", "bypassPermissions"] {
            let mut claude = in_auto();
            let out = claude.dice(Orden::Modo(to.into()));
            assert_eq!(requests(&out), [mode(to)]);
            assert!(write(&mut claude).is_empty());
            let lines = answer(&mut claude, &out[0], None).1;
            let lines = requests(&lines);
            assert_eq!((&lines[0], lines.last()), (&rules_off(), Some(&json!("user"))));
            // And from there on, changing mode is what it always was.
            assert_eq!(requests(&claude.dice(Orden::Modo("plan".into()))), [mode("plan")]);
        }
    }

    #[test]
    fn from_auto_to_a_plan_it_goes_through_asking_first() {
        // After a plan Claude goes back to where it was: it must not be `auto`, by then without rules.
        let mut claude = in_auto();
        let out = claude.dice(Orden::Modo("plan".into()));
        assert_eq!(requests(&out), [mode("default"), mode("plan")]);
        assert!(answer(&mut claude, &out[0], None).1.is_empty());
        assert_eq!(requests(&answer(&mut claude, &out[1], None).1)[0], rules_off());
    }

    #[test]
    fn a_chat_already_in_auto_has_the_rules_from_the_first_message() {
        // Never opened in `auto` itself: the rules would not be there yet.
        let args = argumentos(Some(Retoma { sesion: "s1", hasta: None }), None, None, "auto");
        assert!(args.windows(2).any(|two| two == ["--permission-mode", "default"]), "{args:?}");
        assert!(!args.iter().any(|arg| arg == "auto"), "{args:?}");

        let mut claude = Claude::default().in_mode("auto");
        let hello = claude.saludo();
        let rules = hello.iter().find(|line| is_the_rules(&line["request"])).unwrap();
        assert!(!hello.iter().any(|line| line["request"]["subtype"] == "set_permission_mode"));
        assert!(write(&mut claude).is_empty());
        let into = answer(&mut claude, rules, None).1;
        assert_eq!(requests(&into), [mode("auto")]);
        assert_eq!(requests(&answer(&mut claude, &into[0], None).1).last(), Some(&json!("user")));
        // In any other mode there are no rules at all.
        for other in ["default", "acceptEdits", "plan", "bypassPermissions"] {
            let hello = Claude::default().in_mode(other).saludo();
            assert!(!hello.iter().any(|line| is_the_rules(&line["request"])), "{other}");
        }
    }

    #[test]
    fn how_much_it_thinks_is_changed_without_touching_the_rules() {
        let mut claude = in_auto();
        let effort = claude.dice(Orden::Esfuerzo("low".into()));
        assert_eq!(requests(&effort), [json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": "low"}})]);
        answer(&mut claude, &effort[0], None);
        // Still on: leaving takes them off.
        let out = claude.dice(Orden::Modo("default".into()));
        assert_eq!(requests(&answer(&mut claude, &out[0], None).1)[0], rules_off());
    }

    #[test]
    fn if_claude_says_no_to_auto_it_asks_first_and_says_so() {
        // As the 2.1.358 says it for a model without it.
        const NO: &str = "Cannot set permission mode to auto: auto mode unavailable for this model";
        let mut claude = Claude::default().in_mode("auto");
        let hello = claude.saludo();
        assert!(write(&mut claude).is_empty());
        let into = answer(&mut claude, hello.iter().find(|line| is_the_rules(&line["request"])).unwrap(), None).1;
        let (events, back) = answer(&mut claude, &into[0], Some(NO));
        assert_eq!(events, [cant(), Suceso::Modo("default".into())]);
        assert_eq!(requests(&back), [mode("default")]);
        let lines = requests(&answer(&mut claude, &back[0], None).1);
        assert_eq!((&lines[0], lines.last()), (&rules_off(), Some(&json!("user"))));
    }

    #[test]
    fn without_the_rules_it_is_never_told_to_go_into_auto() {
        let mut claude = Claude::default();
        let rules = claude.dice(Orden::Modo("auto".into()));
        let (events, back) = answer(&mut claude, &rules[0], Some("Unknown request"));
        assert_eq!(events, [cant(), Suceso::Modo("default".into())]);
        assert_eq!(requests(&back), [mode("default")]);
    }

    #[test]
    fn a_late_answer_does_not_take_off_rules_asked_for_again() {
        let mut claude = in_auto();
        let out = claude.dice(Orden::Modo("default".into()));
        let rules = claude.dice(Orden::Modo("auto".into()));
        assert!(!requests(&answer(&mut claude, &out[0], None).1).contains(&rules_off()));
        assert_eq!(requests(&answer(&mut claude, &rules[0], None).1), [mode("auto")]);
        // And the other way round: it was left before Claude had even said it was in.
        let mut claude = Claude::default();
        let rules = claude.dice(Orden::Modo("auto".into()));
        let out = claude.dice(Orden::Modo("acceptEdits".into()));
        assert!(answer(&mut claude, &rules[0], None).1.is_empty(), "it must not go into auto now");
        assert_eq!(requests(&answer(&mut claude, &out[0], None).1)[0], rules_off());
    }

    #[test]
    fn if_it_will_not_leave_auto_the_rules_stay() {
        let mut claude = in_auto();
        let out = claude.dice(Orden::Modo("acceptEdits".into()));
        let (events, lines) = answer(&mut claude, &out[0], Some("No"));
        assert_eq!(events, [Suceso::Aviso("No".into()), Suceso::Modo("auto".into())]);
        assert!(!requests(&lines).contains(&rules_off()));
    }

    #[test]
    fn when_claude_drops_auto_on_its_own_it_is_said() {
        // What it does on changing to a model without it.
        let mut claude = in_auto();
        let (events, lines) = says_it_is_in(&mut claude, "default");
        assert_eq!(events, [cant(), Suceso::Modo("default".into())]);
        assert_eq!(requests(&lines), [rules_off()]);
    }

    #[test]
    fn a_plan_of_its_own_keeps_the_rules_for_when_it_comes_back() {
        let mut claude = in_auto();
        assert_eq!(says_it_is_in(&mut claude, "plan"), (vec![Suceso::Modo("plan".into())], vec![]));
        assert_eq!(says_it_is_in(&mut claude, "auto"), (vec![Suceso::Modo("auto".into())], vec![]));
    }

    #[test]
    fn if_it_turns_up_in_auto_unasked_the_rules_go_on_at_once() {
        let mut claude = Claude::default();
        let (events, lines) = says_it_is_in(&mut claude, "auto");
        assert_eq!(events, [Suceso::Modo("auto".into())]);
        assert!(lines.len() == 1 && is_the_rules(&lines[0]["request"]), "{lines:?}");
    }

    #[test]
    fn a_change_of_mode_does_not_wait_behind_a_message() {
        for to in ["auto", "acceptEdits"] {
            let mut claude = Claude::default();
            claude.dice(Orden::Modelo("haiku".into()));
            assert!(write(&mut claude).is_empty());
            assert_eq!(claude.dice(Orden::Modo(to.into())).len(), 1, "{to}");
        }
    }

    #[test]
    fn what_it_says_while_it_is_being_moved_is_old_news() {
        let mut claude = Claude::default();
        let rules = claude.dice(Orden::Modo("auto".into()));
        assert_eq!(says_it_is_in(&mut claude, "default"), (vec![], vec![]));
        let into = answer(&mut claude, &rules[0], None).1;
        assert_eq!(says_it_is_in(&mut claude, "default"), (vec![], vec![]));
        answer(&mut claude, &into[0], None);
        claude.dice(Orden::Modo("acceptEdits".into()));
        assert_eq!(says_it_is_in(&mut claude, "auto"), (vec![], vec![]));
    }
}
