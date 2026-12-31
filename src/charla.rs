//! Una conversación, sin pantalla: qué piezas tiene y qué cambia con cada cosa que pasa.

use rust_i18n::t;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::handoff::Line;
use crate::historial::Pasado;
use crate::motor::herramienta::describe;
use crate::motor::told::{after_hook_name, refused_folder, refused_in_away};
use crate::motor::{Aparte, DICHO_QUE_NO, DICHO_QUE_NO_BEFORE, Suceso, VACIA, texto};
use crate::piezas::ahora;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Pieza {
    Persona {
        texto: String,
        imagenes: usize,
        /// Segundos desde 1970. Las charlas que guardó un kiri de antes no lo llevan.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cuando: Option<u64>,
        /// Con el que su IA la reconoce, para poder volver ahí: en Claude es el del mensaje, y en Codex, el del turno.
        /// No lo llevan los que se escriben con la IA trabajando: ahí no guarda ningún punto.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        numero: Option<String>,
        /// The names kiri keeps its images under (`kept`). Chats saved before have only how many there were.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept: Vec<String>,
    },
    Respuesta { texto: String, acabada: bool },
    Pensado { texto: String, acabado: bool },
    Paso(Paso),
    /// La lista de cosas por hacer de la IA. Siempre hay una sola, la última.
    Lista(Vec<(String, Hecho)>),
    Aviso(String),
    Error(String),
    /// De lo de arriba la IA ya no se acuerda.
    DeNuevo,
    /// From here on there is a fresh session behind the same chat, which knows what was above from a note.
    Refreshed(Line),
    /// De lo de arriba la IA solo recuerda un resumen: este, si lo ha dejado escrito.
    Resumido(String),
}

impl Pieza {
    /// Pensar sin contar qué piensa no deja nada que leer cuando acaba.
    pub fn se_ve(&self) -> bool {
        !matches!(self, Pieza::Pensado { texto, acabado: true } if texto.trim().is_empty())
    }

    /// Lo que hay por encima la IA ya no lo recuerda, o no entero.
    pub fn es_raya(&self) -> bool {
        matches!(self, Pieza::DeNuevo | Pieza::Resumido(_))
    }

    /// What is above was said to another session than what is below.
    pub fn is_new_session(&self) -> bool {
        matches!(self, Pieza::DeNuevo | Pieza::Refreshed(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hecho {
    Pendiente,
    EnMarcha,
    Hecho,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paso {
    pub id: String,
    pub nombre: String,
    pub entrada: Value,
    pub resultado: Option<Fin>,
    /// Lo que va haciendo el ayudante que ha lanzado este paso.
    pub ayudante: Vec<String>,
    /// The names kiri keeps the images it answered with under (`kept`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fin {
    pub texto: String,
    pub error: bool,
}

impl Fin {
    /// No lo ha hecho porque la persona no ha querido: no hay nada que arreglar.
    pub fn es_un_no(&self) -> bool {
        // The lock asks through a hook where Claude would ask nobody, and the no then comes back with its name.
        let dicho = after_hook_name(&self.texto);
        let refused = [DICHO_QUE_NO, DICHO_QUE_NO_BEFORE, crate::crew::KIRI_SAID_NO].iter().any(|no| dicho.starts_with(no));
        self.error && (refused || self.outside_lock().is_some() || self.not_in_away())
    }

    /// `/away` did not let it run: a no said beforehand too.
    pub fn not_in_away(&self) -> bool {
        self.error && refused_in_away(&self.texto)
    }

    /// The folder the chat is locked to, if the lock is why it did not run: the person's no, said beforehand.
    pub fn outside_lock(&self) -> Option<&str> {
        refused_folder(&self.texto).filter(|_| self.error)
    }
}

/// Qué hay que volver a pintar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toque {
    Nada,
    Nueva(usize),
    Cambia(usize),
}

#[derive(Debug, Default)]
pub struct Charla {
    pub piezas: Vec<Pieza>,
    /// Lo que Claude lleva apuntado, que lo cambia de uno en uno y por su número.
    apuntado: Vec<Apuntado>,
}

#[derive(Debug)]
struct Apuntado {
    /// El paso con el que lo apuntó: hasta que no le contestan no hay número.
    paso: String,
    numero: String,
    cosa: String,
    hecho: Hecho,
}

/// Por dónde va de su lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PorDonde {
    pub hechas: usize,
    pub todas: usize,
    /// La que tiene entre manos o, si no ha dicho cuál, la primera que le falta.
    pub ahora: Option<String>,
}

/// De un resultado larguísimo se guarda el principio y el final: en medio no mira nadie.
const TOPE_RESULTADO: usize = 24_000;

impl Charla {
    /// Con lo que se guardó de otra vez.
    pub fn con(piezas: Vec<Pieza>) -> Self {
        Self { piezas, ..Self::default() }
    }

    #[cfg(test)]
    pub fn de_antes(pasado: Vec<Pasado>) -> Self {
        let mut charla = Self::default();
        charla.sigue_con(pasado);
        charla.cierra();
        charla
    }

    /// Añade detrás algo que ya se habló.
    pub fn sigue_con(&mut self, pasado: Vec<Pasado>) {
        for p in pasado {
            match p {
                Pasado::Persona { texto, imagenes, pictures } => {
                    self.cierra();
                    let kept = pictures.into_iter().map(|picture| picture.name).collect();
                    self.nueva(Pieza::Persona { texto, imagenes, cuando: None, numero: None, kept });
                }
                Pasado::Suceso(suceso) => {
                    self.aplica(&suceso);
                }
            }
        }
    }

    /// Lo que la persona manda ahora.
    pub fn persona(&mut self, texto: String, imagenes: usize) -> Toque {
        self.cierra();
        // Con todo hecho, lo que se le pida ahora empieza otra lista.
        if self.apuntado.iter().all(|cosa| cosa.hecho == Hecho::Hecho) {
            self.apuntado.clear();
        }
        self.nueva(Pieza::Persona { texto, imagenes, cuando: Some(ahora()), numero: None, kept: vec![] })
    }

    /// Where the images of that message of the person are kept.
    pub fn keeps(&mut self, at: Toque, names: Vec<String>) {
        if let Toque::Nueva(ix) = at
            && let Some(Pieza::Persona { kept, .. }) = self.piezas.get_mut(ix)
        {
            *kept = names;
        }
    }

    fn nueva(&mut self, pieza: Pieza) -> Toque {
        self.piezas.push(pieza);
        Toque::Nueva(self.piezas.len() - 1)
    }

    /// Da por acabado lo que se estuviera escribiendo o haciendo.
    pub fn cierra(&mut self) {
        for pieza in self.piezas.iter_mut().rev() {
            match pieza {
                Pieza::Respuesta { acabada, .. } => *acabada = true,
                Pieza::Pensado { acabado, .. } => *acabado = true,
                Pieza::Paso(paso) if paso.resultado.is_none() => {
                    paso.resultado = Some(Fin { texto: String::new(), error: false });
                }
                Pieza::Persona { .. } => break,
                _ => {}
            }
        }
    }

    pub fn aplica(&mut self, suceso: &Suceso) -> Toque {
        match suceso {
            Suceso::Texto(trozo) => {
                self.deja_de_pensar();
                match self.piezas.last_mut() {
                    Some(Pieza::Respuesta { texto, acabada: false }) => {
                        texto.push_str(trozo);
                        Toque::Cambia(self.piezas.len() - 1)
                    }
                    _ if trozo.trim().is_empty() => Toque::Nada,
                    _ => self.nueva(Pieza::Respuesta {
                        texto: trozo.trim_start().to_string(),
                        acabada: false,
                    }),
                }
            }
            Suceso::FinTexto => {
                self.deja_de_pensar();
                match self.piezas.last_mut() {
                    Some(Pieza::Respuesta { acabada, .. }) => {
                        *acabada = true;
                        Toque::Cambia(self.piezas.len() - 1)
                    }
                    _ => Toque::Nada,
                }
            }
            Suceso::Pensando(trozo) => match self.piezas.last_mut() {
                Some(Pieza::Pensado { texto, acabado: false }) => {
                    texto.push_str(trozo);
                    Toque::Cambia(self.piezas.len() - 1)
                }
                _ => self.nueva(Pieza::Pensado { texto: trozo.clone(), acabado: false }),
            },
            Suceso::Herramienta { nombre, entrada, .. } if nombre == "TodoWrite" => {
                self.deja_de_pensar();
                self.lista(lista_de_cosas(entrada))
            }
            Suceso::Herramienta { id, nombre, entrada } if matches!(nombre.as_str(), "TaskCreate" | "TaskUpdate") => {
                self.deja_de_pensar();
                self.apunta(id, nombre, entrada)
            }
            Suceso::Herramienta { id, nombre, entrada } => {
                self.deja_de_pensar();
                // La misma herramienta puede anunciarse dos veces: la segunda trae más detalle.
                if let Some((ix, paso)) = self.paso(id) {
                    (paso.nombre, paso.entrada) = (nombre.clone(), entrada.clone());
                    return Toque::Cambia(ix);
                }
                self.nueva(Pieza::Paso(Paso {
                    id: id.clone(),
                    nombre: nombre.clone(),
                    entrada: entrada.clone(),
                    resultado: None,
                    ayudante: vec![],
                    kept: vec![],
                }))
            }
            Suceso::Pictures { id, pictures } => match self.paso(id) {
                Some((ix, paso)) => {
                    paso.kept = pictures.iter().map(|picture| picture.name.clone()).collect();
                    Toque::Cambia(ix)
                }
                None => Toque::Nada,
            },
            Suceso::Resultado { id, texto, error } => match self.paso(id) {
                Some((ix, paso)) => {
                    let texto = sin_colores(&acorta(texto));
                    paso.resultado = Some(Fin { texto, error: *error });
                    Toque::Cambia(ix)
                }
                None => {
                    if let Some(cosa) = self.apuntado.iter_mut().find(|cosa| cosa.paso == *id) {
                        cosa.numero = numero_de(texto).into();
                    }
                    Toque::Nada
                }
            },
            Suceso::Aparte { id, que: Aparte::Hace(suceso) } => match (&**suceso, self.paso(id)) {
                (Suceso::Herramienta { nombre, entrada, .. }, Some((ix, paso))) => {
                    paso.ayudante.push(describe(nombre, entrada).frase());
                    Toque::Cambia(ix)
                }
                _ => Toque::Nada,
            },
            Suceso::DeNuevo => {
                self.cierra();
                // Sin nada encima no hay de qué olvidarse.
                if matches!(self.piezas.last(), None | Some(Pieza::DeNuevo)) {
                    return Toque::Nada;
                }
                self.nueva(Pieza::DeNuevo)
            }
            Suceso::Refreshed(line) => {
                self.cierra();
                // The fresh session numbers its own tasks from the start.
                self.apuntado.clear();
                self.nueva(Pieza::Refreshed(line.clone()))
            }
            Suceso::Persona { texto, imagenes } => self.persona(texto.clone(), *imagenes),
            Suceso::Numero(suyo) => {
                let ultima = self.piezas.iter_mut().rev().find_map(|pieza| match pieza {
                    Pieza::Persona { numero, .. } => Some(numero),
                    _ => None,
                });
                if let Some(numero @ None) = ultima {
                    *numero = Some(suyo.clone());
                }
                Toque::Nada
            }
            Suceso::Resumido(resumen) => match self.piezas.last_mut() {
                // Primero dice que ha resumido y, detrás, en qué se ha quedado.
                Some(Pieza::Resumido(antes)) => {
                    if !resumen.is_empty() {
                        *antes = resumen.clone();
                    }
                    Toque::Cambia(self.piezas.len() - 1)
                }
                _ => {
                    self.cierra();
                    self.nueva(Pieza::Resumido(resumen.clone()))
                }
            },
            Suceso::Aviso(aviso) if !aviso.is_empty() => self.nueva(Pieza::Aviso(aviso.clone())),
            Suceso::FinTurno { error } | Suceso::Cerrado(error) => {
                self.cierra();
                match error {
                    Some(error) => self.nueva(Pieza::Error(error.clone())),
                    None => Toque::Nada,
                }
            }
            _ => Toque::Nada,
        }
    }

    /// Si desde la última vez que empezó de nuevo se le ha dicho algo. Pedirle que se olvide no cuenta.
    pub fn se_ha_hablado(&self) -> bool {
        let last = self.piezas.iter().rev().find(|pieza| match pieza {
            Pieza::Persona { texto, .. } => texto != VACIA,
            pieza => pieza.is_new_session(),
        });
        // Gone back to before a refresh, the session had been spoken to.
        matches!(last, Some(Pieza::Persona { .. }) | Some(Pieza::Refreshed(Line { back: Some(_), .. })))
    }

    fn deja_de_pensar(&mut self) {
        if let Some(Pieza::Pensado { acabado, .. }) = self.piezas.last_mut() {
            *acabado = true;
        }
    }

    fn lista(&mut self, cosas: Vec<(String, Hecho)>) -> Toque {
        // Se cambia la de este turno; la de un encargo anterior se queda donde estaba.
        let de_este_turno = self
            .piezas
            .iter()
            .rposition(|p| matches!(p, Pieza::Lista(_) | Pieza::Persona { .. }))
            .filter(|ix| matches!(self.piezas[*ix], Pieza::Lista(_)));
        match de_este_turno {
            Some(ix) => {
                self.piezas[ix] = Pieza::Lista(cosas);
                Toque::Cambia(ix)
            }
            None => self.nueva(Pieza::Lista(cosas)),
        }
    }

    /// Apunta una cosa o cambia una apuntada. Con lo que queda se hace la lista entera, como la que dan las demás.
    fn apunta(&mut self, id: &str, nombre: &str, entrada: &Value) -> Toque {
        let numero = texto(entrada, "taskId");
        if nombre == "TaskCreate" {
            let cosa = texto(entrada, "subject").to_string();
            self.apuntado.push(Apuntado { paso: id.into(), numero: String::new(), cosa, hecho: Hecho::Pendiente });
        } else if texto(entrada, "status") == "deleted" {
            self.apuntado.retain(|cosa| cosa.numero != numero);
        } else if let Some(cosa) = self.apuntado.iter_mut().find(|cosa| cosa.numero == numero) {
            cosa.hecho = como_va(texto(entrada, "status")).unwrap_or(cosa.hecho);
            if let Some(otra) = entrada["subject"].as_str() {
                cosa.cosa = otra.into();
            }
        } else {
            return Toque::Nada;
        }
        self.lista(self.apuntado.iter().map(|cosa| (cosa.cosa.clone(), cosa.hecho)).collect())
    }

    /// Por dónde va de la lista de lo que se le ha pedido ahora.
    pub fn por_donde_va(&self) -> Option<PorDonde> {
        let de_ahora = self.piezas.iter().rev().take_while(|pieza| !matches!(pieza, Pieza::Persona { .. }));
        let cosas = de_ahora.into_iter().find_map(|pieza| match pieza {
            Pieza::Lista(cosas) if !cosas.is_empty() => Some(cosas),
            _ => None,
        })?;
        let primera = |hecho| cosas.iter().find(|cosa| cosa.1 == hecho).map(|cosa| cosa.0.clone());
        Some(PorDonde {
            hechas: cosas.iter().filter(|cosa| cosa.1 == Hecho::Hecho).count(),
            todas: cosas.len(),
            ahora: primera(Hecho::EnMarcha).or_else(|| primera(Hecho::Pendiente)),
        })
    }

    fn paso(&mut self, id: &str) -> Option<(usize, &mut Paso)> {
        self.piezas.iter_mut().enumerate().rev().find_map(|(ix, pieza)| match pieza {
            Pieza::Paso(paso) if paso.id == id => Some((ix, paso)),
            _ => None,
        })
    }

    /// Lo último que dijo la IA, para la lista de hilos y para los avisos.
    pub fn ultima_frase(&self) -> Option<&str> {
        self.piezas.iter().rev().find_map(|p| match p {
            Pieza::Respuesta { texto, .. } => {
                texto.lines().rev().map(str::trim).find(|l| !l.is_empty())
            }
            _ => None,
        })
    }
}

fn lista_de_cosas(entrada: &Value) -> Vec<(String, Hecho)> {
    entrada["todos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|cosa| (texto(cosa, "content").to_string(), como_va(texto(cosa, "status")).unwrap_or(Hecho::Pendiente)))
        .collect()
}

fn como_va(dicho: &str) -> Option<Hecho> {
    match dicho {
        "completed" => Some(Hecho::Hecho),
        "in_progress" => Some(Hecho::EnMarcha),
        "pending" => Some(Hecho::Pendiente),
        _ => None,
    }
}

/// «Task #3 created successfully: Leer» → «3».
fn numero_de(dicho: &str) -> &str {
    let detras = dicho.split_once('#').map_or("", |(_, detras)| detras);
    &detras[..detras.find(|letra: char| !letra.is_ascii_digit()).unwrap_or(detras.len())]
}

fn acorta(texto: &str) -> String {
    let largo = texto.chars().count();
    if largo <= TOPE_RESULTADO {
        return texto.to_string();
    }
    let mitad = TOPE_RESULTADO / 2;
    let principio: String = texto.chars().take(mitad).collect();
    let final_: String = texto.chars().skip(largo - mitad).collect();
    format!("{principio}\n\n{}\n\n{final_}", t!("chat.left_out", count = largo - TOPE_RESULTADO))
}

/// Quita los códigos de color de los terminales: aquí saldrían como letras sueltas.
fn sin_colores(texto: &str) -> String {
    let mut limpio = String::with_capacity(texto.len());
    let mut letras = texto.chars().peekable();
    while let Some(letra) = letras.next() {
        if letra != '\u{1b}' {
            if letra != '\r' {
                limpio.push(letra);
            }
            continue;
        }
        match letras.next() {
            Some('[') => {
                for c in letras.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(c) = letras.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && letras.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    limpio
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn herramienta(id: &str, nombre: &str, entrada: Value) -> Suceso {
        Suceso::Herramienta { id: id.into(), nombre: nombre.into(), entrada }
    }

    #[test]
    fn a_fresh_session_has_not_been_spoken_to_and_one_gone_back_to_has() {
        let line = |back| Pieza::Refreshed(crate::handoff::Line { back, ..Default::default() });
        let said = Pieza::Persona { texto: "hello".into(), imagenes: 0, cuando: None, numero: None, kept: vec![] };
        let talked = |pieces: &[Pieza]| Charla::con(pieces.to_vec()).se_ha_hablado();
        assert!(!talked(&[said.clone(), line(None)]));
        assert!(talked(&[said.clone(), line(None), line(Some(true))]));
        assert!(!talked(&[said.clone(), line(Some(false)), Pieza::DeNuevo]));
        assert!(talked(&[line(None), said]));
    }

    #[test]
    fn a_chat_saved_before_still_opens() {
        let old = r#"[{"Persona":{"texto":"look","imagenes":2}},
            {"Paso":{"id":"a","nombre":"Read","entrada":{},"resultado":{"texto":"x","error":false},"ayudante":[]}}]"#;
        let pieces: Vec<Pieza> = serde_json::from_str(old).unwrap();
        assert!(matches!(&pieces[0], Pieza::Persona { imagenes: 2, kept, .. } if kept.is_empty()));
        assert!(matches!(&pieces[1], Pieza::Paso(paso) if paso.kept.is_empty()));
        // And with nothing kept it is written as before.
        let again = serde_json::to_string(&pieces).unwrap();
        assert!(!again.contains("kept"), "{again}");
    }

    #[test]
    fn junta_los_trozos_en_una_respuesta() {
        let mut c = Charla::default();
        c.persona("hola".into(), 0);
        assert_eq!(c.aplica(&Suceso::Pensando(String::new())), Toque::Nueva(1));
        assert_eq!(c.aplica(&Suceso::Texto("Bue".into())), Toque::Nueva(2));
        assert_eq!(c.aplica(&Suceso::Texto("nas".into())), Toque::Cambia(2));
        c.aplica(&Suceso::FinTexto);
        assert_eq!(c.aplica(&Suceso::Texto("Otra".into())), Toque::Nueva(3));
        assert_eq!(c.piezas[1], Pieza::Pensado { texto: String::new(), acabado: true });
        assert_eq!(c.piezas[2], Pieza::Respuesta { texto: "Buenas".into(), acabada: true });
        assert_eq!(c.ultima_frase(), Some("Otra"));
    }

    #[test]
    fn el_resultado_va_a_su_paso_aunque_lleguen_desordenados() {
        let mut c = Charla::default();
        c.aplica(&herramienta("a", "Read", json!({})));
        c.aplica(&herramienta("b", "Read", json!({})));
        let r = |id: &str, t: &str| Suceso::Resultado { id: id.into(), texto: t.into(), error: false };
        assert_eq!(c.aplica(&r("b", "dos")), Toque::Cambia(1));
        assert_eq!(c.aplica(&r("a", "\u{1b}[32muno\u{1b}[0m")), Toque::Cambia(0));
        assert_eq!(c.aplica(&r("z", "de nadie")), Toque::Nada);
        let Pieza::Paso(p) = &c.piezas[0] else { panic!() };
        assert_eq!(p.resultado.as_ref().unwrap().texto, "uno");
    }

    #[test]
    fn que_la_persona_diga_que_no_no_es_un_fallo() {
        let fin = |texto: &str, error| Fin { texto: texto.into(), error };
        assert!(fin(DICHO_QUE_NO, true).es_un_no());
        assert!(fin(&format!("PreToolUse:Write hook error: {DICHO_QUE_NO}"), true).es_un_no());
        assert!(fin(&format!("{DICHO_QUE_NO} Mejor en otra carpeta"), true).es_un_no());
        // Saved by an older kiri.
        assert!(fin("La persona ha dicho que no.", true).es_un_no());
        assert!(fin("La persona ha dicho que no. Mejor en otra carpeta", true).es_un_no());
        assert!(!fin("No existe el archivo", true).es_un_no());
        assert!(!fin(DICHO_QUE_NO, false).es_un_no());
        let away = fin("Not allowed in /away: forcing a push; go on without it.", true);
        assert!(away.es_un_no() && away.not_in_away());
    }

    #[test]
    fn la_lista_de_cosas_se_cambia_en_su_sitio() {
        let mut c = Charla::default();
        let lista = |s: &str| herramienta("x", "TodoWrite", json!({"todos":[{"content":"Probar","status":s}]}));
        c.persona("haz".into(), 0);
        assert_eq!(c.aplica(&lista("pending")), Toque::Nueva(1));
        c.aplica(&Suceso::Texto("voy".into()));
        assert_eq!(c.aplica(&lista("completed")), Toque::Cambia(1));
        assert_eq!(c.piezas[1], Pieza::Lista(vec![("Probar".into(), Hecho::Hecho)]));
        c.persona("y otra".into(), 0);
        assert_eq!(c.aplica(&lista("pending")), Toque::Nueva(4));
    }

    /// Como lo cuenta la 2.1.356: apunta las cosas de una en una, y el número lo da al contestar.
    #[test]
    fn lo_que_apunta_de_uno_en_uno_es_una_sola_lista() {
        let mut c = Charla::default();
        let crea = |id: &str, cosa: &str| herramienta(id, "TaskCreate", json!({"subject": cosa, "description": "x", "activeForm": "y"}));
        let va = |numero: &str, como: &str| herramienta("u", "TaskUpdate", json!({"taskId": numero, "status": como}));
        let creada = |id: &str, n: u8| Suceso::Resultado { id: id.into(), texto: format!("Task #{n} created successfully: x"), error: false };
        c.persona("haz".into(), 0);
        assert_eq!(c.por_donde_va(), None);
        assert_eq!(c.aplica(&crea("a", "Leer")), Toque::Nueva(1));
        assert_eq!(c.aplica(&crea("b", "Amasar")), Toque::Cambia(1));
        // Contesta en otro orden: cada número es del suyo.
        (c.aplica(&creada("b", 12)), c.aplica(&creada("a", 11)));
        c.aplica(&va("11", "completed"));
        c.aplica(&va("12", "in_progress"));
        assert_eq!(c.piezas[1..], [Pieza::Lista(vec![("Leer".into(), Hecho::Hecho), ("Amasar".into(), Hecho::EnMarcha)])]);
        assert_eq!(c.por_donde_va(), Some(PorDonde { hechas: 1, todas: 2, ahora: Some("Amasar".into()) }));
        // De una que no se conoce no se dice nada.
        assert_eq!(c.aplica(&va("99", "completed")), Toque::Nada);
        c.aplica(&va("11", "deleted"));
        c.aplica(&va("12", "completed"));
        assert_eq!(c.por_donde_va(), Some(PorDonde { hechas: 1, todas: 1, ahora: None }));
        c.persona("otra".into(), 0);
        c.aplica(&crea("c", "Hornear"));
        assert_eq!(c.piezas[3], Pieza::Lista(vec![("Hornear".into(), Hecho::Pendiente)]));
        assert_eq!(c.por_donde_va().unwrap().ahora.as_deref(), Some("Hornear"));
    }

    #[test]
    fn al_acabar_no_queda_nada_a_medias() {
        let mut c = Charla::default();
        c.aplica(&herramienta("a", "Bash", json!({})));
        c.aplica(&Suceso::Texto("a medias".into()));
        assert_eq!(c.aplica(&Suceso::FinTurno { error: Some("sin red".into()) }), Toque::Nueva(2));
        assert!(matches!(&c.piezas[0], Pieza::Paso(p) if p.resultado.is_some()));
        assert!(matches!(&c.piezas[1], Pieza::Respuesta { acabada: true, .. }));
    }

    #[test]
    fn al_empezar_de_nuevo_se_marca_desde_donde_y_una_sola_vez() {
        let mut c = Charla::default();
        assert_eq!((c.aplica(&Suceso::DeNuevo), c.se_ha_hablado()), (Toque::Nada, false));
        c.persona("hola".into(), 0);
        c.aplica(&Suceso::Texto("Buenas".into()));
        assert!(c.se_ha_hablado());
        assert_eq!((c.aplica(&Suceso::DeNuevo), c.aplica(&Suceso::DeNuevo)), (Toque::Nueva(2), Toque::Nada));
        assert!(matches!(&c.piezas[1..], [Pieza::Respuesta { acabada: true, .. }, Pieza::DeNuevo]));
        c.persona("/clear".into(), 0);
        assert!(!c.se_ha_hablado());
        c.persona("otra cosa".into(), 0);
        assert!(c.se_ha_hablado());
    }

    #[test]
    fn el_numero_es_del_ultimo_mensaje_y_no_se_cambia() {
        let numeros = |charla: &Charla| -> Vec<Option<String>> {
            let suyos = charla.piezas.iter().filter_map(|pieza| match pieza {
                Pieza::Persona { numero, .. } => Some(numero.clone()),
                _ => None,
            });
            suyos.collect()
        };
        let mut charla = Charla::default();
        assert_eq!(charla.aplica(&Suceso::Numero("de nadie".into())), Toque::Nada);
        charla.persona("uno".into(), 0);
        charla.aplica(&Suceso::Numero("n1".into()));
        charla.aplica(&Suceso::Texto("Voy.".into()));
        charla.persona("dos".into(), 0);
        assert_eq!(numeros(&charla), [Some("n1".into()), None]);
        for numero in ["n2", "otro"] {
            charla.aplica(&Suceso::Numero(numero.into()));
        }
        assert_eq!(numeros(&charla), [Some("n1".into()), Some("n2".into())]);
    }

    #[test]
    fn al_resumir_queda_una_raya_con_lo_que_recuerda() {
        let mut charla = Charla::default();
        charla.persona("uno".into(), 0);
        assert_eq!(charla.aplica(&Suceso::Resumido(String::new())), Toque::Nueva(1));
        assert_eq!(charla.aplica(&Suceso::Resumido("Se habló del pan".into())), Toque::Cambia(1));
        assert_eq!(charla.aplica(&Suceso::Resumido(String::new())), Toque::Cambia(1));
        assert_eq!(charla.piezas[1], Pieza::Resumido("Se habló del pan".into()));
        assert!(charla.piezas[1].es_raya() && !charla.piezas[0].es_raya());
    }

    #[test]
    fn un_resultado_enorme_se_acorta() {
        let largo = "ñ".repeat(TOPE_RESULTADO + 10);
        let corto = acorta(&largo);
        assert!(corto.contains("10 characters left out"));
        assert!(corto.chars().count() < TOPE_RESULTADO + 60);
    }
}
