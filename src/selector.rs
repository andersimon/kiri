//! La lista de lo que se elige con un botón: con qué IA se trabaja, con qué modelo, cuánta mano se le da y en qué
//! carpeta. Es la misma al empezar y en un chat.

mod dibujo;
mod unica;

use std::borrow::Cow;
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{
    Enter, Escape, IndentInline, Input, InputEvent, InputState, MoveDown, MoveLeft, MoveRight, MoveUp, OutdentInline,
};
use gpui_kit::component::{Icon, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::claves::{Claves, Cobro, Forma, Puesto, trae_los_suyos, unos_cuantos};
use crate::conversacion::{Modo, modo_con};
use crate::crew::Role;
use crate::cuentas::{Cuentas, Paso, Situacion};
use crate::esfuerzo::{self, Esfuerzo};
use crate::flotante::{Encaje, Junto, Renglon, cabecera, encaja, hoja, llano};
use crate::guardado::Gusto;
use crate::ias::{Ia, Instaladas};
use crate::listas::Listas;
use crate::logos;
use crate::modelos::{self, Regla, Uso, default_label};
use crate::motor::{Capacidades, Modelo};
use crate::piezas::{Pulsable as _, nombre_de, nota};
use crate::tema::ConTintes as _;
use unica::{Fuente, Mira};

/// Para qué se ha abierto.
#[derive(Debug, Clone, PartialEq)]
pub enum Para {
    /// Con qué modelo va un chat, y con qué otra IA se puede seguir.
    Modelo { uso: Uso, carpeta: PathBuf },
    /// Con qué modelo se empieza, entre los de todas las IA que haya. Se le cambia a una de las elegidas o, sin decir a
    /// cuál, se añade otra.
    Todos { usos: Vec<Uso>, cambia: Option<Ia>, elegidas: Vec<Ia>, carpeta: Option<PathBuf> },
    /// Cuánta mano se le da: el modo que tiene y los que hay.
    Modo { puesto: String, entre: &'static [Modo] },
    /// En qué carpeta trabaja: entre cuáles se elige y en cuál está.
    Carpeta { entre: Vec<PathBuf>, esta: Option<PathBuf> },
    /// Con quién se sigue, en un chat con esa: cualquiera de las demás.
    Otras(Ia),
    /// Auto or one of the crew's roles, for the next message.
    Rol { puesto: Option<Role> },
}

/// Qué lista es: cada una tiene su botón.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cual {
    Modelo(Ia),
    /// La de añadir otro.
    Quien,
    Modo,
    Carpeta,
    Otras,
    Rol,
}

/// La de cambiarle el modelo a una IA o, si no se dice a cuál, la de añadir otro.
impl From<Option<Ia>> for Cual {
    fn from(ia: Option<Ia>) -> Self {
        ia.map_or(Self::Quien, Self::Modelo)
    }
}

impl Para {
    fn cual(&self) -> Cual {
        match self {
            Para::Modelo { uso, .. } => Cual::Modelo(uso.gusto.ia),
            Para::Todos { cambia, .. } => (*cambia).into(),
            Para::Modo { .. } => Cual::Modo,
            Para::Carpeta { .. } => Cual::Carpeta,
            Para::Otras(_) => Cual::Otras,
            Para::Rol { .. } => Cual::Rol,
        }
    }

    /// Lo que se lee en el cuadro de buscar. En los modos no lo hay: son pocos y se ven de una vez.
    fn pista(&self) -> Option<SharedString> {
        let hint = match self {
            Para::Todos { .. } => t!("selector.search_all"),
            Para::Modelo { .. } => t!("selector.search_model"),
            Para::Otras(_) => t!("selector.search_ai"),
            Para::Carpeta { .. } => t!("selector.search_folder"),
            Para::Modo { .. } | Para::Rol { .. } => return None,
        };
        Some(hint.into())
    }
}

/// Lo que se le pide a quien la ha abierto.
#[derive(Debug, Clone, PartialEq)]
pub enum AvisoSelector {
    /// Ir con otro modelo.
    Modelo(Gusto),
    /// Pensar más o menos, con el mismo.
    Piensa(Gusto),
    /// Pagar con otra cosa: la cuenta de la persona o una clave.
    Paga(Gusto),
    /// Abrir «Claves y proveedores».
    Claves,
    /// Poner o quitar una IA.
    Marca(Ia),
    /// Abrir «Tus IA»: por una, y empezando ya algo con ella.
    Conecta(Option<Ia>, Option<Paso>),
    /// Abrir al lado otro hilo con esa IA.
    SigueCon(Ia),
    Modo(&'static str),
    /// Pick a crew role, or `None` for Auto.
    Rol(Option<Role>),
    Carpeta(PathBuf),
    OtraCarpeta,
    /// Preguntarle a esa qué modelos tiene. Lo hace la lista misma: a quien la ha abierto no le llega.
    Pregunta(Ia),
    Cierra,
}

/// Un renglón y lo que pide al elegirlo. «Más modelos» no pide nada: enseña los que faltan en su grupo.
struct Fila {
    renglon: Renglon,
    pide: Option<AvisoSelector>,
    /// Qué modelo es, si se sabe. El de siempre no se pide por su nombre, pero es uno.
    es: Option<String>,
    /// Quién lo hace, si el renglón es un modelo: lleva su logo.
    casa: Option<logos::Casa>,
    /// Choosing it may cost money.
    paid: bool,
    /// It goes with the person's account.
    account: bool,
    /// Enter never starts here while searching: it is paid for, and what the account has for the same is not known yet.
    waits: bool,
}

impl Fila {
    fn nueva(
        icono: IconName,
        nombre: impl Into<SharedString>,
        detalle: impl Into<SharedString>,
        pide: Option<AvisoSelector>,
    ) -> Self {
        let (nombre, detalle) = (nombre.into(), detalle.into());
        let renglon = Renglon { icono, nombre, letras: vec![], detalle, valor: "".into(), marcado: None };
        Self { renglon, pide, es: None, casa: None, paid: false, account: false, waits: false }
    }

    fn hecho_por(mut self, casa: logos::Casa) -> Self {
        self.casa = Some(casa);
        self
    }

    fn que_es(mut self, modelo: Option<String>) -> Self {
        self.es = modelo;
        self
    }

    fn marcada(mut self, si: bool) -> Self {
        self.renglon.marcado = Some(si);
        self
    }

    fn con_valor(mut self, valor: impl Into<SharedString>) -> Self {
        self.renglon.valor = valor.into();
        self
    }
}

struct Grupo {
    /// Which group it is, whatever it is called in each language.
    id: String,
    nombre: String,
    /// Whose logo goes beside its name, if it is someone's.
    brand: Option<String>,
    filas: Vec<Fila>,
    /// Lo que hay que saber de esos renglones, debajo.
    nota: Option<String>,
}

/// Qué renglón es, y no en qué puesto está: con la lista abierta van llegando los modelos de otras IA y los de debajo se
/// mueven. Por el puesto, Intro elegiría otro.
#[derive(Debug, Clone, PartialEq)]
enum Senas {
    /// Cuál se pide y cuál es. Sin lo que piensa, que cambia con la regla y el renglón sigue siendo el mismo. With
    /// whose key: the same model with the account is another row.
    Modelo { ia: Ia, clave_de: Option<String>, pide: Option<String>, es: Option<String> },
    Paga(Option<String>),
    /// El de «Más», de ese grupo.
    Mas(String),
    /// Con su grupo: «Claves» se ofrece en más de uno.
    Otro(String, AvisoSelector),
}

impl Senas {
    fn de(grupo: &str, fila: &Fila) -> Self {
        match &fila.pide {
            None => Self::Mas(grupo.into()),
            Some(AvisoSelector::Modelo(gusto)) => {
                Self::Modelo { ia: gusto.ia, clave_de: gusto.clave_de.clone(), pide: gusto.modelo.clone(), es: fila.es.clone() }
            }
            Some(AvisoSelector::Paga(gusto)) => Self::Paga(gusto.clave_de.clone()),
            Some(otro) => Self::Otro(grupo.into(), otro.clone()),
        }
    }

    /// Si `otras` son las del mismo renglón, aunque mientras tanto su IA haya dicho que ese es el de siempre o cuál es el
    /// de siempre, o su grupo haya cambiado de nombre.
    fn casi(&self, otras: &Self) -> bool {
        match (self, otras) {
            (
                Self::Modelo { ia, clave_de, pide, es },
                Self::Modelo { ia: otra, clave_de: clave_otro, pide: pide_otro, es: es_otro },
            ) => {
                let by_the_same_way = ia == otra && clave_de == clave_otro;
                by_the_same_way && if es.is_some() && es_otro.is_some() { es == es_otro } else { pide == pide_otro }
            }
            (Self::Otro(_, pide), Self::Otro(_, pide_otro)) => pide == pide_otro,
            _ => self == otras,
        }
    }
}

/// Todos los renglones, de arriba abajo, con sus señas.
fn con_sus_senas(grupos: &[Grupo]) -> impl Iterator<Item = (Senas, &Fila)> {
    grupos.iter().flat_map(|grupo| grupo.filas.iter().map(|fila| (Senas::de(&grupo.id, fila), fila)))
}

/// En qué puesto está ahora ese renglón.
fn donde_esta(grupos: &[Grupo], cual: &Senas) -> Option<usize> {
    let el_mismo = con_sus_senas(grupos).position(|(senas, _)| senas == *cual);
    el_mismo.or_else(|| con_sus_senas(grupos).position(|(senas, _)| senas.casi(cual)))
}

/// De cuál se sale: del marcado o, buscando, del primero.
/// Searching, never from one that `waits`: then from the first model that does not, or from none.
fn de_donde_sale(grupos: &[Grupo], buscando: bool) -> Option<usize> {
    // Lo que se viene a cambiar es el modelo, y no con qué se paga ni los programas de más abajo.
    let es_otra_cosa = |fila: &Fila| matches!(fila.pide, Some(AvisoSelector::Paga(_) | AvisoSelector::Marca(_)));
    let marcado = |(_, fila): (Senas, &Fila)| fila.renglon.marcado == Some(true) && !es_otra_cosa(fila);
    if buscando {
        let held = con_sus_senas(grupos).any(|(_, fila)| fila.waits);
        let starts = |fila: &Fila| !held || !fila.waits && matches!(fila.pide, Some(AvisoSelector::Modelo(_)));
        return con_sus_senas(grupos).position(|(_, fila)| starts(fila));
    }
    Some(con_sus_senas(grupos).position(marcado).unwrap_or(0))
}

/// Por cuál se va. Si el renglón en el que se estaba ya no está, por ninguno: Intro no puede elegir otro en su lugar.
fn por_cual_va(grupos: &[Grupo], en: Option<&Senas>, buscando: bool) -> Option<usize> {
    match en {
        Some(en) => donde_esta(grupos, en),
        None => de_donde_sale(grupos, buscando),
    }
}

/// En cuál se empieza, para seguir en él aunque luego lleguen otros por encima: el que se lleva o, buscando o añadiendo
/// uno más, el primero. Si el que se lleva aún no ha llegado, en ninguno: cuando llegue, se va a él. Lo que se ofrece
/// cuando no hay ningún modelo tampoco se queda: ahí sí se quiere el que llegue.
fn el_de_salida(grupos: &[Grupo], buscando: bool, lleva_uno: bool) -> Option<Senas> {
    let (senas, fila) = con_sus_senas(grupos).nth(de_donde_sale(grupos, buscando)?)?;
    let ya_ha_llegado = buscando || !lleva_uno || fila.renglon.marcado == Some(true);
    Some(senas).filter(|senas| ya_ha_llegado && matches!(senas, Senas::Modelo { .. }))
}

/// Lo que se ve con lo que se lleva escrito. `todos` enseña también los modelos de antes.
fn grupos(para: &Para, sabe: &Capacidades, hay: &[Ia], pide: &str, todos: bool) -> Vec<Grupo> {
    let grupo = |id: &str, nombre: &str, filas| {
        Grupo { id: id.into(), nombre: nombre.into(), brand: None, filas: casan(filas, pide), nota: None }
    };
    let las_demas = |ia| grupo("continue", &t!("selector.continue_with"), otras(ia, hay));
    let grupos = match para {
        Para::Modelo { uso, .. } => {
            let ia = uso.gusto.ia;
            let modelos = de_modelos(uso, sabe, todos || !pide.is_empty());
            let modelos = grupo("models", &t!("selector.models_of", name = ia.nombre()), modelos);
            let nota = sabe.modelos.is_empty().then(|| t!("selector.no_models_yet", ai = ia.nombre()).into_owned());
            vec![Grupo { brand: Some(ia.nombre().into()), nota, ..modelos }, las_demas(ia)]
        }
        // Los modelos van delante: los pone `los_de_todas`, que es quien los sabe.
        Para::Todos { cambia: Some(_), .. } => vec![],
        Para::Todos { elegidas, .. } => vec![
            grupo("programs", &t!("selector.programs"), las_que_hay(elegidas, hay)),
            grupo("connectable", &t!("selector.connectable"), las_que_faltan(hay)),
        ],
        Para::Modo { puesto, entre } => vec![grupo("mode", &t!("mode.how_much"), cuanta_mano(puesto, entre))],
        Para::Rol { puesto } => vec![grupo("role", &t!("crew.route.label"), los_papeles(*puesto))],
        Para::Carpeta { entre, esta } => {
            let mut carpetas = grupo("folders", &t!("selector.your_folders"), las_carpetas(entre, esta.as_deref()));
            // Sale aunque no case con lo escrito: es lo que se hace si la que se busca no está.
            carpetas.filas.push(otra_carpeta());
            vec![carpetas]
        }
        Para::Otras(ia) => vec![las_demas(*ia)],
    };
    grupos.into_iter().filter(|grupo| !grupo.filas.is_empty()).collect()
}

/// Lo que hay que saber de la cuenta y del programa de una IA para elegir su modelo.
#[derive(Debug, Clone, Copy, Default)]
struct Cuenta {
    /// Hay una versión más nueva: los modelos nuevos suelen llegar con ella.
    nueva: bool,
    falta_entrar: bool,
    /// Se le está preguntando ahora mismo.
    preguntando: bool,
    /// No se le ha preguntado, porque no se sabe si se ha entrado y eso podría abrir el navegador sin que nadie lo pida.
    por_preguntar: bool,
}

/// Añade a los modelos lo que haya que hacer para que salgan todos. Buscando, no: se busca un modelo.
fn con_su_cuenta(mut grupos: Vec<Grupo>, para: &Para, cuenta: Cuenta) -> Vec<Grupo> {
    let (Para::Modelo { uso, .. }, Some(suyos)) = (para, grupos.first_mut()) else { return grupos };
    let (ia, nombre) = (uso.gusto.ia, uso.gusto.ia.nombre());
    let sin_saber = suyos.nota.is_some();
    if cuenta.falta_entrar {
        let pide = AvisoSelector::Conecta(Some(ia), Some(Paso::Entra));
        let name = t!("selector.sign_in_to", ai = nombre);
        let fila = Fila::nueva(IconName::Bot, name, t!("selector.sign_in_detail"), Some(pide));
        suyos.filas.push(fila.con_valor(t!("start.sign_in")));
        suyos.nota = None;
    } else if cuenta.nueva {
        let pide = AvisoSelector::Conecta(Some(ia), Some(Paso::PonAlDia));
        let name = t!("selector.newer", ai = nombre);
        let fila = Fila::nueva(IconName::Download, name, t!("selector.newer_detail"), Some(pide));
        suyos.filas.push(fila.con_valor(t!("selector.update")));
    }
    if sin_saber && cuenta.preguntando && !cuenta.falta_entrar {
        suyos.nota = Some(t!("selector.asking", ai = nombre).into_owned());
    } else if !sin_saber && ia == Ia::Antigravity {
        suyos.nota = Some(t!("selector.google_decides").into_owned());
    }
    if let Some(otras) = grupos.get_mut(1) {
        otras.filas.push(conectar_otra());
    }
    grupos
}

fn conectar_otra() -> Fila {
    let pide = AvisoSelector::Conecta(None, None);
    Fila::nueva(IconName::Plus, t!("selector.connect_another"), t!("selector.connect_another_detail"), Some(pide))
}

fn poner_una_clave(nombre: impl Into<SharedString>, detalle: impl Into<SharedString>) -> Fila {
    Fila::nueva(IconName::Plus, nombre, detalle, Some(AvisoSelector::Claves))
}

fn usar_tu_clave() -> Fila {
    poner_una_clave(t!("selector.own_key"), t!("selector.own_key_detail"))
}

/// Con una clave no hace falta entrar en ninguna cuenta.
fn falta_entrar(uso: &Uso, cx: &App) -> bool {
    uso.gusto.clave_de.is_none() && Cuentas::como_esta(uso.gusto.ia, cx) == Situacion::FaltaEntrar
}

/// Si se le puede preguntar sin que lo pida nadie. No todas dicen si se ha entrado; si ya ha dicho sus modelos, es que sí.
fn se_le_puede_preguntar(uso: &Uso, carpeta: &Path, cx: &App) -> bool {
    let ia = uso.gusto.ia;
    uso.gusto.clave_de.is_some()
        || match Cuentas::como_esta(ia, cx) {
            Situacion::Lista => true,
            Situacion::NoSeSabe => !propias_de(ia, Some(carpeta), cx).modelos.is_empty(),
            _ => false,
        }
}

/// Lo que se hace si el que se busca no está. Sale siempre, aunque no case con lo escrito.
fn si_no_esta(hay_alguno: bool, filas: Vec<Fila>, nota: Option<String>) -> Grupo {
    let nombre = if hay_alguno { t!("selector.not_there") } else { t!("selector.nobody") };
    Grupo { id: "if-missing".into(), nombre: nombre.into(), brand: None, filas, nota }
}

/// Con qué se paga, delante de los modelos, si hay más de una manera. De quién son los modelos cambia con eso.
fn con_lo_que_se_paga(mut grupos: Vec<Grupo>, uso: &Uso, formas: Vec<Forma>) -> Vec<Grupo> {
    // Lo del día a día no cambia para quien no tiene ninguna clave: solo se dice dónde se pone.
    if formas.is_empty() {
        if let (Some(suyos), Ia::Claude | Ia::Codex | Ia::OpenCode | Ia::KiriAgent) = (grupos.first_mut(), uso.gusto.ia) {
            suyos.filas.push(usar_tu_clave());
        }
        return grupos;
    }
    let suya = |forma: &&Forma| forma.clave_de == uso.gusto.clave_de;
    if let (Some(forma), Some(suyos)) = (formas.iter().find(suya), grupos.first_mut())
        && trae_los_suyos(forma.clave_de.as_deref())
    {
        suyos.nombre = t!("selector.models_of", name = forma.who).into_owned();
        suyos.brand = Some(forma.who.clone());
    }
    let nombre = t!("selector.how_to_pay").into_owned();
    grupos.insert(0, Grupo { id: "payment".into(), nombre, brand: None, filas: de_pagar(uso, &formas), nota: None });
    grupos
}

/// Las maneras de pagar una IA, con la que lleva marcada.
fn de_pagar(uso: &Uso, formas: &[Forma]) -> Vec<Fila> {
    let ia = uso.gusto.ia;
    let filas = formas.iter().map(|forma| {
        let mismos = !trae_los_suyos(forma.clave_de.as_deref()) && !trae_los_suyos(uso.gusto.clave_de.as_deref());
        let gusto = Gusto { clave_de: forma.clave_de.clone(), ..if mismos { uso.gusto.clone() } else { Gusto::de_serie(ia) } };
        let icono = match &forma.clave_de {
            None => IconName::CircleUserRound,
            Some(_) if forma.cobra => IconName::KeyRound,
            Some(_) => IconName::Monitor,
        };
        let fila = Fila::nueva(icono, forma.nombre.clone(), forma.detalle.clone(), Some(AvisoSelector::Paga(gusto)));
        let paid = if forma.cobra { Cobro::PorUso.dicho() } else { "".into() };
        fila.marcada(forma.clave_de == uso.gusto.clave_de).con_valor(paid)
    });
    filas.chain([poner_una_clave(t!("selector.add_key"), "")]).collect()
}

/// El de siempre, los demás y, detrás de «Más modelos», los de antes. Si se usa uno de esos, ese también está.
fn de_modelos(uso: &Uso, sabe: &Capacidades, todos: bool) -> Vec<Fila> {
    let marcado = uso.marcado(sabe);
    let una = |icono, nombre: &str, detalle: &str, valor: Option<String>| {
        let marcada = marcado == valor;
        let es = valor.clone().or_else(|| modelos::cual_es_el_de_siempre(sabe));
        let de_otro = trae_los_suyos(uso.gusto.clave_de.as_deref());
        let casa = logos::Casa::de_un_renglon(uso.gusto.ia, es.as_deref(), nombre, de_otro);
        let pide = AvisoSelector::Modelo(uso.con_modelo(valor, sabe));
        Fila::nueva(icono, nombre.to_string(), detalle.to_string(), Some(pide)).marcada(marcada).que_es(es).hecho_por(casa)
    };
    let suyo = modelos::el_de_siempre(sabe);
    let (nombre, detalle) = con_que_nombre(suyo, uso.gusto.ia, sabe);
    let mut filas = vec![una(IconName::Pin, &nombre, &detalle, None)];
    // Claude llama «default» al que recomienda hoy, que ya está en la lista con su nombre.
    let otros = sabe.modelos.iter().filter(|modelo| modelo.valor != "default" && Some(*modelo) != suyo);
    let caben = unos_cuantos(otros.clone().filter(|modelo| !modelo.antiguo).map(|modelo| modelo.valor.as_str()));
    let mut caben_estos = caben.iter().flatten();
    let escondido = |modelo: &&Modelo| {
        let sobra = modelo.antiguo || caben_estos.next() == Some(&false);
        sobra && !todos && Some(&modelo.valor) != marcado.as_ref()
    };
    let (escondidos, a_la_vista): (Vec<_>, Vec<_>) = otros.partition(escondido);
    filas.extend(a_la_vista.into_iter().map(|modelo| {
        let (icono, para) = para_que(&modelo.detalle);
        una(icono, &modelo.nombre, &para, Some(modelo.valor.clone()))
    }));
    if !escondidos.is_empty() {
        let otros = caben.is_some() || trae_los_suyos(uso.gusto.clave_de.as_deref());
        let detalle = if otros { t!("selector.all_the_rest") } else { t!("selector.older") };
        let mas = Fila::nueva(IconName::Ellipsis, t!("selector.more_models"), detalle, None);
        filas.push(mas.con_valor(escondidos.len().to_string()));
    }
    filas
}

/// Cómo se llama el de siempre y qué se cuenta de él. Si está en la lista es uno más, y se dice cuál.
fn con_que_nombre(suyo: Option<&Modelo>, ia: Ia, sabe: &Capacidades) -> (String, String) {
    let Some(modelo) = suyo else {
        let detalle = modelos::lo_de_siempre(sabe);
        let sin_saber = || t!("model.default_unknown", ai = ia.nombre()).into_owned();
        return (default_label().into_owned(), detalle.unwrap_or_else(sin_saber));
    };
    let para = para_que(&modelo.detalle).1;
    let detalle = match para.is_empty() {
        true => default_label().into_owned(),
        false => t!("model.default_purpose", purpose = para).into_owned(),
    };
    (modelo.nombre.clone(), detalle)
}

/// Para qué es un modelo, con su dibujo. Claude lo cuenta en inglés; lo que no se conoce se deja como viene.
pub fn para_que(detalle: &str) -> (IconName, Cow<'_, str>) {
    let (icon, key) = match detalle {
        "For complex work and everyday tasks" => (IconName::Hammer, "model.purpose.complex"),
        "For your toughest challenges" => (IconName::Mountain, "model.purpose.hardest"),
        "Most efficient for simpler tasks" => (IconName::Feather, "model.purpose.simple"),
        "Fastest for quick answers" => (IconName::Zap, "model.purpose.quick"),
        other => return (IconName::Box, other.into()),
    };
    (icon, t!(key))
}

/// Las demás de este ordenador, para seguir con ellas en otro hilo.
fn otras(suya: Ia, hay: &[Ia]) -> Vec<Fila> {
    let una = |ia: &Ia| {
        let como = t!("selector.follow_detail");
        Fila::nueva(IconName::Columns2, ia.nombre(), como, Some(AvisoSelector::SigueCon(*ia)))
    };
    hay.iter().filter(|ia| **ia != suya).map(una).collect()
}

fn las_que_hay(elegidas: &[Ia], hay: &[Ia]) -> Vec<Fila> {
    let una = |(n, ia): (usize, &Ia)| {
        let detalle = ia.made_by(&crate::i18n::current());
        Fila::nueva(IconName::MessageSquare, ia.nombre(), detalle, Some(AvisoSelector::Marca(*ia)))
            .con_valor(format!("Alt {}", n + 1))
            .marcada(elegidas.contains(ia))
    };
    hay.iter().enumerate().map(una).collect()
}

fn las_que_faltan(hay: &[Ia]) -> Vec<Fila> {
    let una = |ia: Ia| {
        let locale = crate::i18n::current();
        let (by, account) = (ia.made_by(&locale), ia.account(&locale));
        let detalle = match ia.pide_node() {
            true => t!("selector.by_account_node", by = by, account = account),
            false => t!("selector.by_account", by = by, account = account),
        };
        let pide = AvisoSelector::Conecta(Some(ia), Some(Paso::Instala));
        Fila::nueva(IconName::Download, ia.nombre(), detalle, Some(pide)).con_valor(t!("selector.connect"))
    };
    Ia::TODAS.into_iter().filter(|ia| !matches!(ia, Ia::Terminal | Ia::Gemini) && !hay.contains(ia)).map(una).collect()
}

fn cuanta_mano(puesto: &str, entre: &'static [Modo]) -> Vec<Fila> {
    let puesto = modo_con(puesto).0;
    let filas = entre.iter().map(|(valor, nombre, detalle, icono)| {
        Fila::nueva(*icono, t!(*nombre), t!(*detalle), Some(AvisoSelector::Modo(valor))).marcada(*valor == puesto)
    });
    filas.collect()
}

fn los_papeles(puesto: Option<Role>) -> Vec<Fila> {
    let auto = Fila::nueva(
        IconName::Sparkles,
        t!("crew.route.auto"),
        t!("crew.route.auto_detail"),
        Some(AvisoSelector::Rol(None)),
    )
    .marcada(puesto.is_none());
    let roles = Role::ALL.into_iter().map(|role| {
        Fila::nueva(IconName::Bot, role.sign(), t!(role.does()), Some(AvisoSelector::Rol(Some(role)))).marcada(puesto == Some(role))
    });
    std::iter::once(auto).chain(roles).collect()
}

fn las_carpetas(entre: &[PathBuf], esta: Option<&Path>) -> Vec<Fila> {
    let una = |ruta: &PathBuf| {
        let pide = AvisoSelector::Carpeta(ruta.clone());
        let fila = Fila::nueva(IconName::Folder, nombre_de(ruta), ruta.display().to_string(), Some(pide));
        fila.marcada(esta == Some(ruta))
    };
    entre.iter().map(una).collect()
}

fn otra_carpeta() -> Fila {
    let pide = Some(AvisoSelector::OtraCarpeta);
    Fila::nueva(IconName::FolderPlus, t!("selector.other_folder"), t!("selector.other_folder_detail"), pide)
}

/// Las que casan con lo escrito, primero las que mejor.
fn casan(filas: Vec<Fila>, pide: &str) -> Vec<Fila> {
    if pide.is_empty() {
        return filas;
    }
    puntuadas(filas, pide, "").into_iter().map(|(_, fila)| fila).collect()
}

/// Lo mismo, con cuánto casa cada una. Las que no lo llevan en el nombre, sino en la explicación o en el del grupo, al
/// final: ahí tienen que estar todas las palabras.
fn puntuadas(filas: Vec<Fila>, pide: &str, grupo: &str) -> Vec<(i32, Fila)> {
    let al_final = || Encaje { puntos: i32::MIN, letras: vec![] };
    let palabras = llano(pide);
    let casa = |mut fila: Fila| {
        let explicado = || {
            let todo = llano(&format!("{grupo} {} {}", fila.renglon.nombre, fila.renglon.detalle));
            palabras.split_whitespace().all(|palabra| todo.contains(palabra)).then(al_final)
        };
        // Lo que se pierde por tener el nombre largo se devuelve: a igualdad manda el orden de la lista, que pone
        // antes los nuevos, y no «Opus 5» delante de «Opus 5.6».
        let largo = fila.renglon.nombre.chars().count() as i32;
        let por_su_nombre = encaja(pide, &fila.renglon.nombre).map(|encaje| Encaje { puntos: encaje.puntos + largo, ..encaje });
        let encaje = por_su_nombre.or_else(explicado)?;
        fila.renglon.letras = encaje.letras;
        Some((encaje.puntos, fila))
    };
    let mut casan: Vec<(i32, Fila)> = filas.into_iter().filter_map(casa).collect();
    casan.sort_by_key(|(puntos, _)| Reverse(*puntos));
    casan
}

/// Dónde está pintado el botón del que cuelga la lista, o el cuadro del que no se sale.
#[derive(Clone, Default)]
pub struct Percha(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Percha {
    pub fn sitio(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }
}

/// Un botón que abre la lista. Mientras está abierta se apunta dónde queda, para que vaya con él.
pub fn colgador(percha: Option<Percha>, boton: impl IntoElement) -> Div {
    div().relative().child(boton).when_some(percha, |caja, percha| {
        caja.on_prepaint(move |sitio, window, _| {
            if percha.0.replace(Some(sitio)) != Some(sitio) {
                window.request_animation_frame();
            }
        })
    })
}

pub struct Selector {
    para: Para,
    busca: Option<Entity<InputState>>,
    /// De quién es el teclado: del cuadro de buscar o, si no lo hay, de la hoja.
    foco: FocusHandle,
    /// Por qué renglón se va. `None` hasta que se mueve de donde sale.
    en: Option<Senas>,
    /// A las que ya se les ha preguntado por sus modelos: una vez cada una mientras está abierta.
    preguntadas: HashSet<Ia>,
    /// Los grupos de los que se ha pedido verlo todo.
    abiertas: HashSet<String>,
    percha: Percha,
    corre: ScrollHandle,
    /// De quién se ven solo los modelos. Sin nadie, de todos.
    solo: Option<logos::Casa>,
    /// Por dónde va la lista de marcas de la izquierda.
    lado: ScrollHandle,
    /// Lo ancha que puede ser la hoja donde sale: lo apunta quien la coloca.
    ancho_libre: Rc<Cell<Pixels>>,
    /// Lo más alto que han llegado a ser los renglones, si hay que guardarlo.
    alto: Pixels,
    /// Con qué ventana y con qué debajo se midió: con otra cosa, puede no caber.
    medido_con: (Size<Pixels>, Option<bool>),
    /// La regla de cuánto piensa.
    esfuerzo: Entity<Esfuerzo>,
    /// De cuáles se sabía, al abrirla, que hay una versión más nueva. Lo que se sepa después espera a la próxima: un
    /// renglón que llega solo empuja la regla justo cuando se va a tocar.
    nuevas: HashSet<Ia>,
    _oyen: Vec<Subscription>,
}

impl EventEmitter<AvisoSelector> for Selector {}

impl Focusable for Selector {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}

impl Selector {
    /// Con `pide` ya buscado.
    pub fn nuevo(para: Para, pide: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Cuentas::mira_si_hay_nuevas(cx);
        // Recién abierto kiri aún no se sabe qué IA hay, ni si se ha entrado, ni qué dijeron la última vez: según se sabe,
        // se les puede preguntar.
        let ya_se_sabe_mas = |este: &mut Self, cx: &mut Context<Self>| {
            este.pide_lo_que_falta(cx);
            if este.en.is_none() {
                este.se_coloca(cx);
            }
            cx.notify();
        };
        let mut oyen = vec![
            cx.observe_global::<Cuentas>(ya_se_sabe_mas),
            cx.observe_global::<Listas>(ya_se_sabe_mas),
            cx.observe_global::<Claves>(|_, cx| cx.notify()),
            cx.observe_global::<Instaladas>(ya_se_sabe_mas),
        ];
        let busca = para.pista().map(|pista| cx.new(|cx| InputState::new(window, cx).placeholder(pista)));
        if let Some(busca) = &busca {
            if !pide.is_empty() {
                busca.update(cx, |busca, cx| busca.insert(pide.to_string(), window, cx));
            }
            oyen.push(cx.subscribe(busca, |este, _, suceso: &InputEvent, cx| {
                if let InputEvent::Change = suceso {
                    // Lo que se busca se busca entre todos.
                    este.solo = al_escribir(este.solo, &este.escrito(cx));
                    este.se_coloca(cx);
                    este.corre.scroll_to_item(0);
                    cx.notify();
                }
            }));
        }
        let foco = busca.as_ref().map_or_else(|| cx.focus_handle(), |busca| busca.focus_handle(cx));
        foco.focus(window, cx);
        // El teclado se ha ido a otra parte.
        oyen.push(cx.on_blur(&foco, window, |_, _, cx| cx.emit(AvisoSelector::Cierra)));
        let (percha, corre) = (Percha::default(), ScrollHandle::new());
        let esfuerzo = cx.new(|_| Esfuerzo::nuevo());
        oyen.push(cx.subscribe(&esfuerzo, |este, _, esfuerzo::Pide(nivel), cx| este.pide_nivel(nivel, cx)));
        let mut este = Self {
            para,
            busca,
            foco,
            en: None,
            preguntadas: HashSet::new(),
            abiertas: HashSet::new(),
            percha,
            corre,
            solo: None,
            lado: ScrollHandle::new(),
            ancho_libre: Rc::default(),
            alto: px(0.),
            medido_con: Default::default(),
            esfuerzo,
            nuevas: Cuentas::con_version_nueva(cx),
            _oyen: oyen,
        };
        este.pide_lo_que_falta(cx);
        este.se_coloca(cx);
        este
    }

    fn se_coloca(&mut self, cx: &App) {
        let lleva_uno = !matches!(self.para, Para::Todos { cambia: None, .. });
        self.en = el_de_salida(&self.grupos(cx), self.buscando(cx), lleva_uno);
    }

    /// Los modelos, si aún no se saben.
    fn pide_lo_que_falta(&mut self, cx: &mut Context<Self>) {
        match &self.para {
            // En un chat ya lo dice ella sola.
            Para::Modelo { uso, carpeta } => Listas::pide(uso.gusto.ia, carpeta, false, cx),
            Para::Todos { usos, cambia, carpeta: Some(carpeta), .. } if Instaladas::se_sabe(cx) => {
                for uso in usos {
                    let ia = uso.gusto.ia;
                    if *cambia != Some(ia) && !se_le_puede_preguntar(uso, carpeta, cx) {
                        // Lo que dijera la última vez sí se trae: para eso no hace falta abrirla.
                        Listas::recuerda(ia, carpeta, cx);
                    } else if self.preguntadas.insert(ia) {
                        Listas::pide(ia, carpeta, true, cx);
                    }
                }
            }
            _ => {}
        }
    }

    /// Lo ha pedido la persona.
    fn pregunta(&mut self, ia: Ia, cx: &mut Context<Self>) {
        if let Para::Todos { carpeta: Some(carpeta), .. } = &self.para {
            self.preguntadas.insert(ia);
            Listas::pregunta(ia, carpeta, cx);
            // Su renglón se va: se sigue en el de la misma IA que está encima.
            self.en = Some(Senas::Modelo { ia, clave_de: None, pide: None, es: None });
        }
    }

    pub fn cual(&self) -> Cual {
        self.para.cual()
    }

    /// Dónde se cuelga, si ese botón es el suyo.
    pub fn percha(&self, de: Cual) -> Option<Percha> {
        (self.cual() == de).then(|| self.percha.clone())
    }

    /// La lista, con lo que haya elegido ahora mismo. `junto` dice por dónde sale, según dónde esté su botón. En el
    /// primer fotograma no sale: aún no se sabe.
    pub fn flota(
        este: &Entity<Self>,
        para: Para,
        junto: impl FnOnce(Bounds<Pixels>) -> Junto,
        cx: &mut App,
    ) -> Option<Deferred> {
        este.update(cx, |este, _| este.para = para);
        let yo = este.read(cx);
        let mut sale = junto(yo.percha.sitio()?).que_diga_el_ancho(yo.ancho_libre.clone());
        if matches!(yo.para, Para::Todos { .. }) {
            sale = sale.a_lo_ancho(dibujo::CON_LADO);
        }
        Some(deferred(sale.con(este.clone())))
    }

    fn sabe(&self, cx: &App) -> Arc<Capacidades> {
        match &self.para {
            Para::Modelo { uso, carpeta } => sabe_de(uso, Some(carpeta), cx),
            _ => Arc::default(),
        }
    }

    fn cuenta(&self, uso: &Uso, carpeta: Option<&Path>, cx: &App) -> Cuenta {
        let ia = uso.gusto.ia;
        Cuenta {
            nueva: self.nuevas.contains(&ia) && Cuentas::hay_nueva(ia, cx),
            falta_entrar: falta_entrar(uso, cx),
            preguntando: carpeta.is_some_and(|carpeta| Listas::preguntando(ia, carpeta, cx)),
            por_preguntar: carpeta.is_some() && !self.preguntadas.contains(&ia),
        }
    }

    /// Lo que se lleva escrito en el cuadro de buscar.
    fn escrito(&self, cx: &App) -> SharedString {
        self.busca.as_ref().map(|busca| busca.read(cx).value()).unwrap_or_default()
    }

    fn grupos(&self, cx: &App) -> Vec<Grupo> {
        let pide = self.escrito(cx);
        let todos = !self.abiertas.is_empty();
        let grupos = grupos(&self.para, &self.sabe(cx), &Instaladas::cuales(cx), pide.trim(), todos);
        match &self.para {
            Para::Modelo { uso, carpeta } if pide.trim().is_empty() => {
                let ia = uso.gusto.ia;
                let cuenta = self.cuenta(uso, Some(carpeta), cx);
                let propias = propias_de(ia, Some(carpeta), cx);
                con_lo_que_se_paga(con_su_cuenta(grupos, &self.para, cuenta), uso, Claves::formas(ia, &propias, cx))
            }
            Para::Todos { usos, cambia, elegidas, carpeta } => {
                let solo = al_escribir(self.solo, pide.trim());
                let mira = Mira { cambia: *cambia, elegidas, pide: pide.trim(), abiertas: &self.abiertas, solo };
                self.los_de_todas(usos, carpeta.as_deref(), &mira, grupos, cx)
            }
            _ => grupos,
        }
    }

    /// Lo que se sabe de cada IA de este ordenador, para la lista de todas.
    fn las_fuentes(&self, usos: &[Uso], carpeta: Option<&Path>, cx: &App) -> Vec<Fuente> {
        let fuente = |(uso, route): (Uso, unica::Route)| {
            let suya = uso.gusto.clave_de.as_deref().filter(|id| trae_los_suyos(Some(id)));
            Fuente {
                sabe: sabe_de(&uso, carpeta, cx),
                con_la_de: suya.and_then(|id| Claves::de(id, cx)).map(|puesto| puesto.proveedor.nombre.clone()),
                cuenta: self.cuenta(&uso, carpeta, cx),
                uso,
                route,
            }
        };
        let key_ready = Claves::de(unica::ANTHROPIC, cx).is_some_and(Puesto::listo);
        usos.iter().flat_map(|uso| unica::routes(uso, key_ready)).map(fuente).collect()
    }

    /// Las marcas de la izquierda, con cuántos modelos hay de cada una. `None` si no es la lista de todas.
    fn de_quienes(&self, cx: &App) -> Option<Vec<(logos::Casa, usize)>> {
        let Para::Todos { usos, cambia, elegidas, carpeta } = &self.para else { return None };
        let fuentes = self.las_fuentes(usos, carpeta.as_deref(), cx);
        let mira = Mira { cambia: *cambia, elegidas, pide: "", abiertas: &self.abiertas, solo: None };
        Some(unica::de_quienes(&fuentes, &mira, |fuente, modelo| cobro(fuente, modelo, cx)))
    }

    /// Ver solo los de esa marca o, sin ninguna, todos. Se sale del que se lleva, si está, o del primero.
    fn mira_solo(&mut self, casa: Option<logos::Casa>, window: &mut Window, cx: &mut Context<Self>) {
        self.solo = casa;
        if let Some(busca) = &self.busca
            && casa.is_some()
            && !self.escrito(cx).is_empty()
        {
            busca.update(cx, |busca, cx| busca.set_value("", window, cx));
        }
        let grupos = self.grupos(cx);
        self.en = de_donde_sale(&grupos, false).and_then(|at| con_sus_senas(&grupos).nth(at)).map(|(senas, _)| senas);
        self.corre.scroll_to_item(0);
        cx.notify();
    }

    /// Delante, los modelos de todas las que haya; detrás, `programas` y qué hacer si no está el que se busca. Mirando
    /// los de una marca, solo esos.
    fn los_de_todas(&self, usos: &[Uso], carpeta: Option<&Path>, mira: &Mira, programas: Vec<Grupo>, cx: &App) -> Vec<Grupo> {
        let fuentes = self.las_fuentes(usos, carpeta, cx);
        let mut grupos = unica::casas(&fuentes, mira, |fuente, modelo| cobro(fuente, modelo, cx));
        // Si de esa marca ya no queda ninguno, se ve todo.
        if mira.solo.is_some() {
            if !grupos.is_empty() {
                return grupos;
            }
            grupos = unica::casas(&fuentes, &Mira { solo: None, ..*mira }, |fuente, modelo| cobro(fuente, modelo, cx));
        }
        let la_que_cambia = usos.iter().find(|uso| Some(uso.gusto.ia) == mira.cambia).filter(|_| mira.pide.is_empty());
        let formas = la_que_cambia.map(|uso| (uso, Claves::formas(uso.gusto.ia, &propias_de(uso.gusto.ia, carpeta, cx), cx)));
        if let Some((uso, formas)) = formas.filter(|(_, formas)| !formas.is_empty()) {
            let nombre = t!("selector.how_to_pay_for", ai = uso.gusto.ia.nombre()).into_owned();
            // Lo primero es el modelo: esto va justo detrás de los de la casa del que se lleva.
            let paying = Grupo { id: "payment".into(), nombre, brand: None, filas: de_pagar(uso, &formas), nota: None };
            grupos.insert(1.min(grupos.len()), paying);
        }
        grupos.extend(programas);
        let mut que_hacer = vec![usar_tu_clave()];
        // Añadiendo otra, las que se pueden conectar ya salen una por una.
        if mira.cambia.is_some() || !mira.pide.is_empty() {
            que_hacer.push(conectar_otra());
        }
        grupos.push(si_no_esta(!grupos.is_empty(), que_hacer, unica::no_salen(mira)));
        grupos
    }

    /// De quién es la regla de cuánto piensa, y lo que se sabe de su IA.
    fn el_que_piensa(&self, cx: &App) -> Option<(&Uso, Arc<Capacidades>)> {
        match &self.para {
            Para::Modelo { uso, .. } => Some((uso, self.sabe(cx))),
            Para::Todos { usos, cambia, carpeta, .. } => {
                let uso = usos.iter().find(|uso| Some(uso.gusto.ia) == *cambia)?;
                Some((uso, sabe_de(uso, carpeta.as_deref(), cx)))
            }
            _ => None,
        }
    }

    fn regla(&self, cx: &App) -> Option<Regla> {
        let (uso, sabe) = self.el_que_piensa(cx)?;
        let regla = uso.regla(&sabe)?;
        Some(Regla { modelo: modelos::quien_y_cual(uso.gusto.ia, &regla.modelo).1.to_string(), ..regla })
    }

    fn elegido(&self, grupos: &[Grupo], cx: &App) -> Option<usize> {
        por_cual_va(grupos, self.en.as_ref(), self.buscando(cx))
    }

    fn buscando(&self, cx: &App) -> bool {
        !self.escrito(cx).is_empty()
    }

    fn mueve(&mut self, paso: isize, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let grupos = self.grupos(cx);
        let cuantos: usize = grupos.iter().map(|grupo| grupo.filas.len()).sum();
        if cuantos > 0 {
            // Si el suyo se ha ido, se vuelve a salir de donde siempre.
            let en = self.elegido(&grupos, cx).map(|en| (en as isize + paso).rem_euclid(cuantos as isize) as usize);
            // With none to start from, moving starts at the top: that is the person choosing.
            let en = en.or_else(|| de_donde_sale(&grupos, self.buscando(cx))).unwrap_or(0);
            self.en = con_sus_senas(&grupos).nth(en).map(|(senas, _)| senas);
            self.corre.scroll_to_item(entre_todo(&grupos, en));
            cx.notify();
        }
    }

    fn elige(&mut self, senas: Senas, cx: &mut Context<Self>) {
        let grupos = self.grupos(cx);
        let Some(en) = donde_esta(&grupos, &senas) else { return };
        let Some(pide) = con_sus_senas(&grupos).nth(en).map(|(_, fila)| fila.pide.clone()) else { return };
        self.en = Some(senas.clone());
        match pide {
            Some(AvisoSelector::Pregunta(ia)) => self.pregunta(ia, cx),
            Some(aviso) => cx.emit(aviso),
            None => {
                if let Senas::Mas(grupo) = senas {
                    self.abiertas.insert(grupo);
                }
                // Se sigue en el primero de los que salen en su sitio.
                self.en = con_sus_senas(&self.grupos(cx)).nth(en).map(|(senas, _)| senas);
            }
        }
        cx.notify();
    }

    fn elige_en_el_que_va(&mut self, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let grupos = self.grupos(cx);
        let en = self.elegido(&grupos, cx);
        if let Some(senas) = en.and_then(|en| Some(con_sus_senas(&grupos).nth(en)?.0)) {
            self.elige(senas, cx);
        }
    }

    /// Las flechas de los lados mueven la regla. Buscando, o si no la hay, son del cursor, como en cualquier texto.
    fn piensa(&mut self, paso: isize, cx: &mut Context<Self>) {
        if self.buscando(cx) {
            return;
        }
        let Some(regla) = self.regla(cx).filter(|regla| !regla.pasos.is_empty()) else { return };
        cx.stop_propagation();
        match regla.mueve(paso) {
            Some(nivel) => self.pide_nivel(nivel, cx),
            None => self.esfuerzo.update(cx, |esfuerzo, cx| esfuerzo.topa(paso, cx)),
        }
    }

    fn pide_nivel(&self, nivel: &str, cx: &mut Context<Self>) {
        if let Some((uso, _)) = self.el_que_piensa(cx) {
            cx.emit(AvisoSelector::Piensa(Gusto { esfuerzo: Some(nivel.into()), ..uso.gusto.clone() }));
        }
    }

    fn al_apretar(&mut self, tecla: &KeyDownEvent, cx: &mut Context<Self>) {
        // Donde un espacio no es parte de lo que se busca, marca, como en cualquier lista.
        let marca = matches!(self.para, Para::Modo { .. });
        if marca && tecla.keystroke.key == "space" && !tecla.keystroke.modifiers.modified() {
            cx.stop_propagation();
            if !tecla.is_held {
                self.elige_en_el_que_va(cx);
            }
        }
    }
}

/// Cómo se paga un modelo de la lista de todas.
fn cobro(fuente: &Fuente, modelo: Option<&str>, cx: &App) -> Cobro {
    let gusto = &fuente.uso.gusto;
    Claves::cobro(gusto.ia, gusto.clave_de.as_deref(), modelo, &fuente.sabe, cx)
}

/// Lo que se escribe se busca entre todos: con algo escrito no se mira solo una marca.
fn al_escribir(solo: Option<logos::Casa>, pide: &str) -> Option<logos::Casa> {
    solo.filter(|_| pide.is_empty())
}

fn propias_de(ia: Ia, carpeta: Option<&Path>, cx: &App) -> Arc<Capacidades> {
    if ia == Ia::KiriAgent {
        return Listas::kiri_agent(cx);
    }
    carpeta.and_then(|carpeta| Listas::de(ia, carpeta, cx)).unwrap_or_default()
}

/// Lo que sabe hacer esa IA ahí, yendo como va.
fn sabe_de(uso: &Uso, carpeta: Option<&Path>, cx: &App) -> Arc<Capacidades> {
    let ia = uso.gusto.ia;
    Claves::sabe(ia, uso.gusto.clave_de.as_deref(), propias_de(ia, carpeta, cx), cx)
}

/// Qué puesto ocupa un renglón entre todo lo que corre: también van los nombres de los grupos y sus notas.
fn entre_todo(grupos: &[Grupo], en: usize) -> usize {
    let (mut antes, mut quedan) = (0, en);
    for grupo in grupos {
        if quedan < grupo.filas.len() {
            // Del primero de todos se enseña también el nombre de su grupo.
            return if en == 0 { 0 } else { antes + 1 + quedan };
        }
        quedan -= grupo.filas.len();
        antes += 1 + grupo.filas.len() + grupo.nota.is_some() as usize;
    }
    antes
}

impl Render for Selector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (grupos, regla) = (self.grupos(cx), self.regla(cx));
        let con_que = (window.viewport_size(), regla.as_ref().map(|regla| regla.pasos.is_empty()));
        // Las marcas van a la izquierda si caben.
        let cabe_el_lado = self.ancho_libre.get() >= dibujo::CON_LADO;
        let quienes = self.de_quienes(cx).filter(|quienes| cabe_el_lado && quienes.len() > 1);
        let con_lado = quienes.is_some();
        // Con lado mide siempre lo mismo: al pasar de una marca a otra no se mueve nada.
        self.alto = if con_que == self.medido_con && !con_lado { self.alto_que_guarda() } else { px(0.) };
        self.medido_con = con_que;
        let regla = regla.map(|regla| self.pinta_regla(regla, cx));
        let busqueda = self.pinta_busqueda(con_lado, cx);
        let filas = self.pinta_filas(&grupos, cx).into_any_element();
        let cuerpo = match quienes {
            Some(quienes) => self.pinta_dos_partes(&quienes, filas, cx).into_any_element(),
            None => filas,
        };
        let max_alto = match self.para {
            // Con los de todas hay más que mirar.
            Para::Todos { .. } => 600.,
            Para::Modelo { .. } => 540.,
            _ => 470.,
        };
        hoja(cx)
            .id("selector")
            .map(|hoja| match con_lado {
                true => hoja.w(dibujo::ANCHO).max_w_full().h(dibujo::ALTO).max_h_full(),
                false => hoja.max_w(px(560.)).max_h(px(max_alto)),
            })
            // Sin cuadro de buscar, las teclas las recibe la hoja, que se hace pasar por uno: son las mismas.
            .when(self.busca.is_none(), |hoja| hoja.track_focus(&self.foco).key_context("Input"))
            .capture_action(cx.listener(|este, _: &MoveUp, _, cx| este.mueve(-1, cx)))
            .capture_action(cx.listener(|este, _: &MoveDown, _, cx| este.mueve(1, cx)))
            .capture_action(cx.listener(|este, _: &MoveLeft, _, cx| este.piensa(-1, cx)))
            .capture_action(cx.listener(|este, _: &MoveRight, _, cx| este.piensa(1, cx)))
            .capture_action(cx.listener(|este, _: &Enter, _, cx| este.elige_en_el_que_va(cx)))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| cierra(cx)))
            .capture_action(cx.listener(|_, _: &IndentInline, _, cx| cierra(cx)))
            .capture_action(cx.listener(|_, _: &OutdentInline, _, cx| cierra(cx)))
            .capture_key_down(cx.listener(|este, tecla, _, cx| este.al_apretar(tecla, cx)))
            .on_mouse_down_out(cx.listener(|este, raton: &MouseDownEvent, _, cx| {
                // Al botón que la abre le toca a él cerrarla: si no, el mismo toque la cerraría y la volvería a abrir.
                if !este.percha.sitio().is_some_and(|sitio| sitio.contains(&raton.position)) {
                    cx.emit(AvisoSelector::Cierra);
                }
            }))
            .children(busqueda)
            .child(cuerpo)
            .children(regla)
    }
}

fn cierra(cx: &mut Context<Selector>) {
    cx.stop_propagation();
    cx.emit(AvisoSelector::Cierra);
}

/// Lo que mete la hoja por cada lado: las rayas de arriba y de abajo llegan hasta el borde.
const MARGEN: Pixels = px(6.);

impl Selector {
    /// Al buscar salen menos renglones. Si la hoja va por encima de su botón y encogiera, se movería el sitio en el que
    /// se está escribiendo; por debajo no se mueve, y guardar la altura solo dejaría un hueco.
    fn alto_que_guarda(&self) -> Pixels {
        let filas = self.corre.bounds();
        let por_encima = self.percha.sitio().is_some_and(|boton| filas.bottom() <= boton.top());
        if por_encima { self.alto.max(filas.size.height) } else { px(0.) }
    }

    fn pinta_busqueda(&self, con_lado: bool, cx: &App) -> Option<impl IntoElement + use<>> {
        let (busca, t) = (self.busca.as_ref()?, cx.t());
        // Donde hay logos, la lupa cae encima de ellos y lo que se escribe, encima de los nombres.
        let (antes, entre) = match self.para {
            _ if con_lado => (16., 10.),
            Para::Todos { .. } | Para::Modelo { .. } => (dibujo::ANTES_DE_LA_LUPA, dibujo::TRAS_LA_LUPA),
            _ => (17., 10.),
        };
        let linea = div()
            .h_flex()
            .flex_none()
            .gap(px(entre))
            .h(px(if matches!(self.para, Para::Todos { .. } | Para::Modelo { .. }) { 44. } else { 36. }))
            .mx(-MARGEN)
            .mt(-MARGEN)
            .mb(px(if con_lado { 0. } else { 2. }))
            .pl(px(antes))
            .pr(px(10.))
            .border_b_1()
            .border_color(t.line())
            .child(Icon::new(IconName::Search).size(px(15.)).flex_none().text_color(t.ink_muted()))
            .child(Input::new(busca).appearance(false).px_0());
        Some(linea)
    }

    fn pinta_filas(&self, grupos: &[Grupo], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // Las listas de modelos llevan los logos; las demás se pintan como cualquier otra.
        let con_logos = matches!(self.para, Para::Todos { .. } | Para::Modelo { .. });
        let nota = |dicho: String, cx: &App| {
            let nota = div().flex_none().pr(px(11.)).text_color(cx.t().ink_muted()).child(dicho);
            match con_logos {
                true => nota.pl(px(dibujo::DONDE_VA_EL_NOMBRE)).py(px(6.)).text_size(rems(0.8)),
                false => nota.pl(px(11.)).py(px(8.)).text_sm(),
            }
        };
        let elegido = self.elegido(grupos, cx);
        let mut filas: Vec<AnyElement> = vec![];
        let mut en = 0;
        for grupo in grupos {
            let titulo = match con_logos {
                true => dibujo::titulo(&grupo.nombre, grupo.brand.as_deref(), cx),
                false => cabecera(grupo.nombre.clone(), cx),
            };
            filas.push(titulo.into_any_element());
            for fila in &grupo.filas {
                filas.push(self.pinta_fila(Senas::de(&grupo.id, fila), fila, Some(en) == elegido, cx));
                en += 1;
            }
            filas.extend(grupo.nota.clone().map(|dicho| nota(dicho, cx).into_any_element()));
        }
        let nada = grupos.is_empty().then(|| nota(t!("selector.nothing").into_owned(), cx));
        div()
            .id("filas")
            .v_flex()
            .flex_1()
            .min_w_0()
            .min_h(self.alto)
            .overflow_y_scroll()
            .track_scroll(&self.corre)
            .children(filas)
            .children(nada)
    }

    fn pinta_fila(&self, senas: Senas, fila: &Fila, elegida: bool, cx: &mut Context<Self>) -> AnyElement {
        let renglon = match fila.pide {
            _ if matches!(self.para, Para::Todos { .. } | Para::Modelo { .. }) => dibujo::renglon(fila, elegida, cx),
            // Lo que se le permite hay que leerlo entero antes de elegir.
            Some(AvisoSelector::Modo(_) | AvisoSelector::Rol(_)) => fila.renglon.pinta_explicado(elegida, cx),
            // Lo que distingue una ruta de otra es el final.
            Some(AvisoSelector::Carpeta(_)) => fila.renglon.pinta(elegida, cx).text_ellipsis_start(),
            _ => fila.renglon.pinta(elegida, cx),
        };
        let al_pasar = senas.clone();
        renglon
            // Por lo que es: si se mueve mientras se pulsa, soltar no elige el que haya quedado debajo del ratón.
            .id(SharedString::from(format!("{senas:?}")))
            .pulsable(fila.renglon.nombre.clone())
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |este, _, _, cx| {
                if este.en.as_ref() != Some(&al_pasar) {
                    este.en = Some(al_pasar.clone());
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |este, _, _, cx| este.elige(senas.clone(), cx)))
            .into_any_element()
    }

    /// Cuánto piensa, si con ese modelo se elige.
    fn pinta_regla(&self, regla: Regla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pie = div()
            .flex_none()
            .mx(-MARGEN)
            .mb(-MARGEN)
            .mt(px(3.))
            .px(px(17.))
            .pt(px(9.))
            .pb(px(10.))
            .border_t_1()
            .border_color(cx.t().line());
        if regla.pasos.is_empty() {
            return pie.child(nota(t!("effort.no_choice", model = regla.modelo).into_owned(), cx));
        }
        // En una columna estrecha los nombres no caben tan lejos de los bordes.
        let estrecha = self.corre.bounds().size.width < px(360.);
        self.esfuerzo.update(cx, |esfuerzo, _| esfuerzo.pon(regla, estrecha));
        pie.child(self.esfuerzo.clone())
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;

    use super::{
        AvisoSelector, Cuenta, Fila, Grupo, Para, al_escribir, con_lo_que_se_paga, con_su_cuenta, con_sus_senas,
        conectar_otra, entre_todo, grupos, logos, por_cual_va, usar_tu_clave,
    };
    use crate::claves::Forma;
    use crate::conversacion::modos;
    use crate::crew::Role;
    use crate::cuentas::Paso;
    use crate::guardado::Gusto;
    use crate::ias::Ia;
    use crate::modelos::Uso;
    use crate::motor::{Capacidades, DeSiempre, Modelo};

    fn sabe() -> Capacidades {
        let modelo = |valor: &str, nombre: &str, detalle: &str, antiguo| {
            let esfuerzos = vec!["low".into(), "high".into()];
            Modelo { valor: valor.into(), nombre: nombre.into(), detalle: detalle.into(), esfuerzos, antiguo, sin_abrir: false }
        };
        Capacidades {
            modelos: vec![
                modelo("default", "Default (recommended)", "Opus 5.6 · For complex work", false),
                modelo("opus", "Opus 5.6", "For complex work and everyday tasks", false),
                modelo("haiku", "Haiku 5.5", "Fastest for quick answers", false),
                modelo("claude-opus-5", "Opus 5", "For complex work and everyday tasks", true),
                modelo("claude-haiku-4-5", "Haiku 4.5", "Fastest for quick answers", true),
            ],
            de_siempre: Some(DeSiempre { modelo: "claude-opus-5-6".into(), esfuerzo: Some("high".into()) }),
            ..Default::default()
        }
    }

    fn con(modelo: Option<&str>) -> Para {
        let gusto = Gusto { ia: Ia::Claude, modelo: modelo.map(Into::into), esfuerzo: Some("high".into()), clave_de: None };
        Para::Modelo { uso: Uso::sin_empezar(gusto), carpeta: PathBuf::new() }
    }

    /// Cada grupo en una línea. Los marcados llevan un asterisco, y lo de la derecha va entre paréntesis.
    pub(super) fn se_ve(grupos: &[Grupo]) -> Vec<String> {
        let fila = |fila: &Fila| {
            let marca = if fila.renglon.marcado == Some(true) { "*" } else { "" };
            let valor = &fila.renglon.valor;
            let valor = if valor.is_empty() { String::new() } else { format!(" ({valor})") };
            format!("{}{marca}{valor}", fila.renglon.nombre)
        };
        let linea = |grupo: &Grupo| {
            format!("{}: {}", grupo.nombre, grupo.filas.iter().map(fila).collect::<Vec<_>>().join(", "))
        };
        grupos.iter().map(linea).collect()
    }

    fn modelos(modelo: Option<&str>, pide: &str, todos: bool) -> Vec<String> {
        se_ve(&grupos(&con(modelo), &sabe(), &[Ia::Claude], pide, todos))
    }

    /// Los modelos de Claude cuando el de siempre es ese otro.
    fn si_el_de_siempre_es(cual: &str) -> Vec<Grupo> {
        let de_siempre = Some(DeSiempre { modelo: cual.into(), esfuerzo: Some("high".into()) });
        grupos(&con(None), &Capacidades { de_siempre, ..sabe() }, &[Ia::Claude], "", false)
    }

    #[test]
    fn el_de_siempre_va_primero_con_su_nombre_y_los_de_antes_se_piden_aparte() {
        // Es el mismo renglón, y el marcado, tanto si no se ha elegido nada como si se ha elegido ese.
        for elegido in [None, Some("opus")] {
            assert_eq!(modelos(elegido, "", false), ["Claude models: Opus 5.6*, Haiku 5.5, More models (2)"]);
        }
        assert_eq!(modelos(None, "", true), ["Claude models: Opus 5.6*, Haiku 5.5, Opus 5, Haiku 4.5"]);
        // Uno de antes que se está usando no se esconde.
        assert_eq!(modelos(Some("claude-haiku-4-5"), "", false), [
            "Claude models: Opus 5.6, Haiku 5.5, Haiku 4.5*, More models (1)",
        ]);
        let vistos = si_el_de_siempre_es("claude-opus-5-6");
        assert_eq!(vistos[0].filas[0].renglon.detalle, "Default. For complex work and everyday tasks");
        assert_eq!(vistos[0].filas[1].renglon.detalle, "Fastest for quick answers");
    }

    #[test]
    fn el_de_siempre_puede_ser_de_los_de_antes_o_no_estar_en_la_lista() {
        let vistos = si_el_de_siempre_es("claude-haiku-4-5");
        assert_eq!(se_ve(&vistos), ["Claude models: Haiku 4.5*, Opus 5.6, Haiku 5.5, More models (1)"]);
        let vistos = si_el_de_siempre_es("claude-sonnet-5-6");
        assert_eq!(se_ve(&vistos), ["Claude models: Default*, Opus 5.6, Haiku 5.5, More models (2)"]);
        assert_eq!(vistos[0].filas[0].renglon.detalle, "Sonnet 5.6, thinks quite a bit");
    }

    #[test]
    fn se_busca_entre_todos_por_su_nombre_o_por_para_que_son() {
        // El nuevo, antes que el de nombre más corto.
        assert_eq!(modelos(None, "opus", false), ["Claude models: Opus 5.6*, Opus 5"]);
        assert_eq!(modelos(None, "default", false), ["Claude models: Opus 5.6*"]);
        assert_eq!(modelos(None, "fastest", false), ["Claude models: Haiku 5.5, Haiku 4.5"]);
        assert_eq!(modelos(None, "h4", false), ["Claude models: Haiku 4.5"]);
        assert!(modelos(None, "gemini", false).is_empty());
    }

    #[test]
    fn sin_saber_que_modelos_tiene_queda_el_de_siempre() {
        let vistos = grupos(&con(None), &Capacidades::default(), &[Ia::Claude], "", false);
        assert_eq!(se_ve(&vistos), ["Claude models: Default*"]);
        assert_eq!(vistos[0].filas[0].renglon.detalle, "Whatever Claude uses if you don't ask for another");
        assert_eq!(vistos[0].nota.as_deref(), Some("Claude hasn't said which models it has yet."));
    }

    #[test]
    fn en_un_chat_se_puede_seguir_con_las_demas_que_haya() {
        let hay = [Ia::Claude, Ia::Codex, Ia::Antigravity];
        let vistos = grupos(&con(None), &sabe(), &hay, "", false);
        assert_eq!(se_ve(&vistos)[1..], ["Continue with another AI: Codex, Antigravity"]);
        assert_eq!(vistos[1].filas[0].pide, Some(AvisoSelector::SigueCon(Ia::Codex)));
        assert_eq!(grupos(&con(None), &sabe(), &[Ia::Claude], "", false).len(), 1);
    }

    #[test]
    fn se_puede_bajar_por_todos_los_renglones_aunque_dos_pidan_lo_mismo() {
        let grupo = |id: &str, filas| Grupo { id: id.into(), nombre: id.into(), brand: None, filas, nota: None };
        let claves = |nombre: &str| grupo(nombre, vec![usar_tu_clave()]);
        let vistos = [claves("Con qué se paga Claude"), claves("Si no está")];
        for en in 0..2 {
            let senas = con_sus_senas(&vistos).nth(en).unwrap().0;
            assert_eq!(por_cual_va(&vistos, Some(&senas), false), Some(en));
        }
        // Con el grupo ya con otro nombre, sigue siendo el mismo renglón.
        let conectar = |nombre: &str| grupo(nombre, vec![usar_tu_clave(), conectar_otra()]);
        let senas = con_sus_senas(&[conectar("No hay ninguno que se llame así")]).nth(1).unwrap().0;
        assert_eq!(por_cual_va(&[conectar("Si no está")], Some(&senas), true), Some(1));
    }

    #[test]
    fn mover_la_regla_no_cambia_de_renglon() {
        let con_nivel = |nivel: &str| {
            let gusto = Gusto { modelo: Some("haiku".into()), esfuerzo: Some(nivel.into()), ..Gusto::de_serie(Ia::Claude) };
            grupos(&Para::Modelo { uso: Uso::sin_empezar(gusto), carpeta: PathBuf::new() }, &sabe(), &[], "", false)
        };
        let senas = con_sus_senas(&con_nivel("low")).nth(1).unwrap().0;
        assert_eq!(por_cual_va(&con_nivel("high"), Some(&senas), false), Some(1));
    }

    #[test]
    fn elegir_un_modelo_lleva_lo_que_piensa_y_volver_al_de_siempre_lo_quita() {
        let pide = |elegido, en: usize| match &grupos(&con(elegido), &sabe(), &[], "", false)[0].filas[en].pide {
            Some(AvisoSelector::Modelo(gusto)) => Some((gusto.modelo.clone(), gusto.esfuerzo.clone())),
            _ => None,
        };
        let (nada, bastante) = (None::<String>, Some("high".to_string()));
        assert_eq!(pide(Some("claude-haiku-4-5"), 1), Some((Some("haiku".into()), bastante.clone())));
        assert_eq!(pide(Some("claude-haiku-4-5"), 0), Some((None, nada)));
        // Con el que ya lleva no se vuelve de ninguna parte: subirle lo que piensa y dar a Intro no lo deshace.
        for elegido in [None, Some("opus")] {
            assert_eq!(pide(elegido, 0), Some((None, bastante.clone())));
        }
        assert_eq!(pide(None, 2), None);
    }

    #[test]
    fn si_hay_una_version_nueva_o_falta_entrar_se_arregla_desde_la_misma_lista() {
        let con_ella = |para: &Para, sabe: &Capacidades, cuenta| {
            con_su_cuenta(grupos(para, sabe, &[Ia::Claude, Ia::Codex], "", false), para, cuenta)
        };
        let (nada, para) = (Cuenta::default(), con(None));
        assert_eq!(se_ve(&con_ella(&para, &sabe(), nada))[0], se_ve(&grupos(&para, &sabe(), &[], "", false))[0]);

        let nueva = con_ella(&para, &sabe(), Cuenta { nueva: true, ..nada });
        let ultima = nueva[0].filas.last().unwrap();
        assert_eq!(ultima.renglon.nombre, "There's a newer Claude");
        assert_eq!(ultima.pide, Some(AvisoSelector::Conecta(Some(Ia::Claude), Some(Paso::PonAlDia))));

        // Sin haber entrado no dice sus modelos: lo que toca es entrar, no esperar.
        let fuera = con_ella(&para, &Capacidades::default(), Cuenta { nueva: true, falta_entrar: true, preguntando: true, ..nada });
        assert_eq!(se_ve(&fuera)[0], "Claude models: Default*, Sign in to Claude (Sign in)");
        assert_eq!(fuera[0].nota, None);
        let pregunta = con_ella(&para, &Capacidades::default(), Cuenta { preguntando: true, ..nada });
        assert_eq!(pregunta[0].nota.as_deref(), Some("Asking Claude which models it has…"));

        assert_eq!(se_ve(&con_ella(&para, &sabe(), nada))[1], "Continue with another AI: Codex, Connect another AI");
    }

    #[test]
    fn al_anadir_otra_los_programas_que_hay_van_aparte_de_los_que_faltan() {
        let hay = [Ia::Claude, Ia::Copilot];
        let anade = |elegidas| Para::Todos { usos: vec![], cambia: None, elegidas, carpeta: None };
        let vistos = grupos(&anade(vec![Ia::Copilot]), &Capacidades::default(), &hay, "", false);
        assert_eq!(se_ve(&vistos), [
            "Programs: Claude (Alt 1), Copilot* (Alt 2)",
            "You can connect: Codex (Connect), Kiri Agent (Connect), Antigravity (Connect), OpenCode (Connect), Grok (Connect)",
        ]);
        assert_eq!(vistos[0].filas[1].pide, Some(AvisoSelector::Marca(Ia::Copilot)));
        assert_eq!(vistos[1].filas[0].pide, Some(AvisoSelector::Conecta(Some(Ia::Codex), Some(Paso::Instala))));
        assert_eq!(vistos[1].filas[3].renglon.detalle, "Open source. No account: comes with free models. Needs Node.js");
        // Quien no sabe cómo se llama la de ChatGPT la encuentra igual.
        let vistos = grupos(&anade(vec![]), &Capacidades::default(), &hay, "chatgpt", false);
        assert_eq!(se_ve(&vistos), ["You can connect: Codex (Connect)"]);
    }

    #[test]
    fn de_cuanta_mano_se_le_da_se_marca_lo_mismo_que_dice_su_boton() {
        let de = |ia, puesto: &str| {
            let para = Para::Modo { puesto: puesto.into(), entre: modos(ia) };
            grupos(&para, &Capacidades::default(), &[], "", false)
        };
        let con = |puesto: &str| de(Ia::Claude, puesto);
        let vistos = con("plan");
        assert_eq!(se_ve(&vistos), [
            "How much it can do on its own: Ask first, Edit without asking, Ask only if risky, Plan only*, Never ask",
        ]);
        assert_eq!(vistos[0].filas[1].pide, Some(AvisoSelector::Modo("acceptEdits")));
        assert_eq!(vistos[0].filas[3].renglon.detalle, "Reads and suggests, without touching anything");
        // Uno que no se conoce, en el botón se lee como el primero.
        assert_eq!(con("otro")[0].filas[0].renglon.marcado, Some(true));
        // Las que solo saben preguntar: o se les contesta a mano, o lo hace kiri.
        let vistos = de(Ia::Copilot, "bypassPermissions");
        assert_eq!(se_ve(&vistos), ["How much it can do on its own: Ask first, Never ask*"]);
    }

    #[test]
    fn el_boton_de_papel_ofrece_auto_y_los_cinco_papeles() {
        let para = Para::Rol { puesto: None };
        let vistos = grupos(&para, &Capacidades::default(), &[], "", false);
        assert_eq!(se_ve(&vistos), ["Role: Auto*, @plan, @code, @web, @scout, @review"]);
        assert_eq!(vistos[0].filas[0].pide, Some(AvisoSelector::Rol(None)));
        assert_eq!(vistos[0].filas[2].pide, Some(AvisoSelector::Rol(Some(Role::Code))));
        let plan = grupos(&Para::Rol { puesto: Some(Role::Plan) }, &Capacidades::default(), &[], "", false);
        assert_eq!(se_ve(&plan)[0], "Role: Auto, @plan*, @code, @web, @scout, @review");
    }

    #[test]
    fn las_carpetas_se_buscan_por_su_ruta_y_siempre_se_puede_pedir_otra() {
        let entre = ["C:\\webs\\panaderia", "C:\\webs\\museo", "D:\\copias\\museo"].map(PathBuf::from);
        let para = Para::Carpeta { entre: entre.to_vec(), esta: Some(entre[1].clone()) };
        let busca = |pide| grupos(&para, &Capacidades::default(), &[], pide, false);
        assert_eq!(se_ve(&busca("")), ["Your folders: panaderia, museo*, museo, Another folder"]);
        assert_eq!(se_ve(&busca("museo")), ["Your folders: museo*, museo, Another folder"]);
        let vistos = busca("copias");
        assert_eq!(se_ve(&vistos), ["Your folders: museo, Another folder"]);
        assert_eq!(vistos[0].filas[0].renglon.detalle, "D:\\copias\\museo");
        assert_eq!(vistos[0].filas[0].pide, Some(AvisoSelector::Carpeta(entre[2].clone())));
        assert_eq!(vistos[0].filas[1].pide, Some(AvisoSelector::OtraCarpeta));
        assert_eq!(se_ve(&busca("no está")), ["Your folders: Another folder"]);
    }

    #[test]
    fn con_la_orden_de_las_ia_en_un_chat_solo_salen_las_demas() {
        let hay = [Ia::Claude, Ia::Codex, Ia::Copilot];
        let busca = |pide| se_ve(&grupos(&Para::Otras(Ia::Claude), &sabe(), &hay, pide, false));
        assert_eq!(busca(""), ["Continue with another AI: Codex, Copilot"]);
        assert_eq!(busca("cop"), ["Continue with another AI: Copilot"]);
        assert!(busca("opus").is_empty());
    }

    #[test]
    fn al_correr_la_lista_cuentan_los_nombres_de_los_grupos() {
        let hay = [Ia::Claude, Ia::Codex, Ia::Copilot];
        let vistos = grupos(&con(None), &sabe(), &hay, "", false);
        // Tres del primer grupo y dos del segundo.
        let puestos: Vec<usize> = (0..5).map(|en| entre_todo(&vistos, en)).collect();
        assert_eq!(puestos, [0, 2, 3, 5, 6]);
        // Uno, su nota y los otros dos.
        let vistos = grupos(&con(None), &Capacidades::default(), &hay, "", false);
        let puestos: Vec<usize> = (0..3).map(|en| entre_todo(&vistos, en)).collect();
        assert_eq!(puestos, [0, 4, 5]);
    }
    fn formas() -> Vec<Forma> {
        let una = |clave_de: Option<&str>, nombre: &str, cobra| Forma {
            clave_de: clave_de.map(Into::into),
            nombre: nombre.into(),
            who: nombre.trim_start_matches("Tu clave de ").into(),
            detalle: String::new(),
            cobra,
        };
        vec![
            una(None, "Tu suscripción", false),
            una(Some("anthropic"), "Tu clave de Anthropic", true),
            una(Some("openrouter"), "Tu clave de OpenRouter", true),
        ]
    }

    #[test]
    fn al_buscar_se_vuelve_a_mirar_entre_todas_las_marcas() {
        let solo = Some(logos::Casa::Google);
        assert_eq!(al_escribir(solo, ""), solo);
        assert_eq!(al_escribir(solo, "o"), None);
        assert_eq!(al_escribir(None, ""), None);
    }

    #[test]
    fn en_un_chat_cada_modelo_lleva_quien_lo_hace_y_lo_demas_no() {
        let vistos = grupos(&con(None), &sabe(), &[Ia::Claude, Ia::Codex], "", false);
        let casas: Vec<Option<logos::Casa>> = vistos.iter().flat_map(|grupo| &grupo.filas).map(|fila| fila.casa).collect();
        // Dos modelos, «Más modelos» y seguir con Codex.
        assert_eq!(casas, [Some(logos::Casa::Anthropic), Some(logos::Casa::Anthropic), None, None]);
    }

    #[test]
    fn delante_de_los_modelos_va_con_que_se_paga_si_hay_mas_de_una_manera() {
        let uso = Uso::sin_empezar(Gusto { clave_de: Some("openrouter".into()), ..Gusto::de_serie(Ia::Claude) });
        let vistos = con_lo_que_se_paga(grupos(&con(None), &sabe(), &[], "", false), &uso, formas());
        assert_eq!(se_ve(&vistos), [
            "How to pay: Tu suscripción, Tu clave de Anthropic (Pay per use), Tu clave de OpenRouter* (Pay per use), Add another key",
            "OpenRouter models: Opus 5.6*, Haiku 5.5, More models (2)",
        ]);
        let uso = Uso::sin_empezar(Gusto::de_serie(Ia::Claude));
        let vistos = con_lo_que_se_paga(grupos(&con(None), &sabe(), &[], "", false), &uso, vec![]);
        assert_eq!(se_ve(&vistos), ["Claude models: Opus 5.6*, Haiku 5.5, More models (2), Use your own key"]);
    }

    #[test]
    fn kiri_agent_picker_keeps_prefixed_slugs_marked_and_selectable() {
        let sabe = Capacidades {
            modelos: vec![
                Modelo {
                    valor: "deepseek/deepseek-v4.1-flash-1214".into(),
                    nombre: "DeepSeek V4.1 Flash".into(),
                    esfuerzos: vec!["none".into(), "low".into(), "high".into(), "max".into()],
                    ..Default::default()
                },
                Modelo {
                    valor: "ollama/qwen3:8b".into(),
                    nombre: "qwen3:8b".into(),
                    ..Default::default()
                },
                Modelo {
                    valor: "gemini/gemini-2.5-pro".into(),
                    nombre: "Gemini 2.5 Pro".into(),
                    esfuerzos: vec!["none".into(), "low".into(), "medium".into(), "high".into()],
                    ..Default::default()
                },
            ],
            de_siempre: Some(DeSiempre { modelo: "deepseek/deepseek-v4.1-flash-1214".into(), esfuerzo: Some("low".into()) }),
            ..Default::default()
        };
        let gusto = Gusto {
            ia: Ia::KiriAgent,
            modelo: Some("gemini/gemini-2.5-pro".into()),
            esfuerzo: Some("high".into()),
            clave_de: None,
        };
        // Full prefixed slug returned by Suceso::Modelo keeps the row marked and preserves effort.
        let uso = Uso { gusto, modelo: Some("gemini/gemini-2.5-pro".into()), esfuerzo: Some("high".into()) };
        let para = Para::Modelo { uso: uso.clone(), carpeta: PathBuf::new() };
        let vistos = grupos(&para, &sabe, &[Ia::KiriAgent], "", false);
        assert_eq!(se_ve(&vistos), ["Kiri Agent models: DeepSeek V4.1 Flash, qwen3:8b, Gemini 2.5 Pro*"]);
        assert_eq!(uso.nivel(&sabe), Some("High"));
        // Choosing the Ollama row emits the exact `ollama/` slug and drops unsupported effort.
        let Some(AvisoSelector::Modelo(picked)) = &vistos[0].filas[1].pide else { panic!("expected model choice") };
        assert_eq!(picked.modelo.as_deref(), Some("ollama/qwen3:8b"));
        assert_eq!(picked.esfuerzo, None);
    }

    #[test]
    fn el_modelo_solo_se_queda_si_con_eso_tambien_lo_hay() {
        let gusto = Gusto { modelo: Some("opus".into()), esfuerzo: Some("high".into()), ..Gusto::de_serie(Ia::Claude) };
        let vistos = con_lo_que_se_paga(vec![], &Uso::sin_empezar(gusto.clone()), formas());
        let pide = |n: usize| match &vistos[0].filas[n].pide {
            Some(AvisoSelector::Paga(gusto)) => gusto.clone(),
            otro => panic!("{otro:?}"),
        };
        assert_eq!(pide(1), Gusto { clave_de: Some("anthropic".into()), ..gusto });
        assert_eq!(pide(2), Gusto { clave_de: Some("openrouter".into()), ..Gusto::de_serie(Ia::Claude) });
    }
}
