//! La lista única: los modelos de todas las IA de este ordenador juntos, por quién los hace, y de cada uno por dónde va
//! y cómo se paga.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use rust_i18n::t;

use super::{AvisoSelector, Cuenta, Fila, Grupo, para_que, puntuadas};
use crate::claves::{Cobro, trae_los_suyos};
use crate::cuentas::Paso;
use crate::guardado::Gusto;
use crate::ias::Ia;
use crate::logos;
use crate::modelos::{self, Uso};
use crate::motor::{Capacidades, Modelo};

/// Los que se ven de cada casa sin pedir más. Those that go with your key are counted apart.
const A_LA_VISTA: usize = 5;

/// The one provider whose key Claude Code can use for the very models of the account.
pub(super) const ANTHROPIC: &str = "anthropic";

/// Los que corren aquí van juntos, los sirva el programa que los sirva. Which group it is, not what it is called.
const HERE: &str = "here";

/// Lo dice el nombre de Ollama. Sus modelos de aquí ya van aparte, y de los que quedan sería mentira.
fn sin_decir_donde(quien: &str) -> &str {
    quien.trim_end_matches(", en tu ordenador")
}

/// Una IA de este ordenador, con lo que se sabe de ella.
pub(super) struct Fuente {
    pub uso: Uso,
    pub sabe: Arc<Capacidades>,
    /// De quién son sus modelos, si va con la clave de otro.
    pub con_la_de: Option<String>,
    pub cuenta: Cuenta,
    pub route: Route,
}

/// Which of the ways of an AI a source is. By default, the only one: the way it goes now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Route {
    /// Offered next to the way it goes now: nothing of it is marked.
    pub beside: bool,
    /// Claude Code with your Anthropic key.
    pub own_key: bool,
}

/// The ways the single list offers an AI. With your Anthropic key ready, Claude is there twice, with the account and
/// with the key, in that order.
pub(super) fn routes(uso: &Uso, key_ready: bool) -> Vec<(Uso, Route)> {
    let gusto = &uso.gusto;
    if gusto.ia != Ia::Claude || !key_ready {
        return vec![(uso.clone(), Route::default())];
    }
    // The models are the same, so the model and how much it thinks stay. Another provider's model is not one of these.
    let other = |clave_de: Option<&str>| {
        let base = if trae_los_suyos(gusto.clave_de.as_deref()) { Gusto::de_serie(gusto.ia) } else { gusto.clone() };
        Uso::sin_empezar(Gusto { clave_de: clave_de.map(Into::into), ..base })
    };
    let (now, beside) = (Route::default(), Route { beside: true, own_key: false });
    match gusto.clave_de.as_deref() {
        Some(ANTHROPIC) => vec![(other(None), beside), (uso.clone(), Route { own_key: true, ..now })],
        _ => vec![(uso.clone(), now), (other(Some(ANTHROPIC)), Route { own_key: true, ..beside })],
    }
}

impl Fuente {
    fn ia(&self) -> Ia {
        self.uso.gusto.ia
    }
}

/// Lo que se está haciendo con la lista.
#[derive(Clone, Copy)]
pub(super) struct Mira<'a> {
    /// A cuál se le cambia el modelo. Sin ninguna, lo que se elija se añade a las que ya hay.
    pub cambia: Option<Ia>,
    pub elegidas: &'a [Ia],
    pub pide: &'a str,
    /// Las casas de las que se han pedido todos.
    pub abiertas: &'a HashSet<String>,
    /// De quién se ven solo los modelos, lo sirva quien lo sirva.
    pub solo: Option<logos::Casa>,
}

impl Mira<'_> {
    /// Por ahora va uno de cada programa: de los que ya llevan el suyo en otro botón no se ofrece nada.
    fn ofrece(&self, ia: Ia) -> bool {
        self.cambia == Some(ia) || !self.elegidas.contains(&ia)
    }
}

struct Uno {
    fila: Fila,
    antiguo: bool,
    own_key: bool,
}

#[derive(Default)]
struct Casa {
    nombre: String,
    unos: Vec<Uno>,
    /// Lo que no es un modelo, detrás de ellos.
    ademas: Vec<Fila>,
    notas: Vec<String>,
}

/// Cómo se llama quien da los modelos de una IA. Copilot da los de otros, y se entra con la cuenta de GitHub.
fn casa_de(ia: Ia) -> &'static str {
    match ia {
        Ia::Copilot => "GitHub Copilot",
        Ia::OpenCode => "OpenCode",
        Ia::KiriAgent => "Kiri Agent",
        _ => ia.ficha().de,
    }
}

/// En qué casa va un modelo de OpenCode y cómo se llama. Los de las grandes, con los que da el programa de cada una.
fn de_opencode(modelo: &Modelo) -> (String, String) {
    let (quien, cual) = modelos::quien_y_cual(Ia::OpenCode, &modelo.nombre);
    let id = modelo.valor.split_once('/').map_or("", |(id, _)| id);
    let quien = match id {
        "anthropic" => casa_de(Ia::Claude),
        "openai" => casa_de(Ia::Codex),
        "google" => casa_de(Ia::Gemini),
        "xai" => casa_de(Ia::Grok),
        "github-copilot" => casa_de(Ia::Copilot),
        "" => quien.unwrap_or(casa_de(Ia::OpenCode)),
        id => quien.unwrap_or(id),
    };
    (sin_decir_donde(quien).into(), cual.into())
}

/// Todos los que se pueden elegir, casa por casa: delante, la del que se lleva; al final, los de este ordenador.
/// Buscando, delante la que mejor case. `cobro` dice cómo se paga uno.
pub(super) fn casas(fuentes: &[Fuente], mira: &Mira, cobro: impl Fn(&Fuente, Option<&str>) -> Cobro) -> Vec<Grupo> {
    let mut casas = juntadas(fuentes, mira, &cobro);
    let lleva_el_marcado = |casa: &Casa| casa.unos.iter().any(|uno| uno.fila.renglon.marcado == Some(true));
    casas.sort_by_key(|casa| (!lleva_el_marcado(casa), casa.nombre == HERE));
    let mut vistas: Vec<(i32, Grupo)> = casas.into_iter().filter_map(|casa| a_la_vista(casa, mira)).collect();
    if !mira.pide.is_empty() {
        vistas.sort_by_key(|(puntos, _)| Reverse(*puntos));
        never_a_paid_one_first(&mut vistas);
    }
    vistas.into_iter().map(|(_, grupo)| grupo).collect()
}

/// Searching, one you pay for does not go first when one of the account matches too: that one's house comes up, with
/// the account's ahead in it.
fn never_a_paid_one_first(groups: &mut [(i32, Grupo)]) {
    let first_is_paid = groups.first().and_then(|group| group.1.filas.first()).is_some_and(|row| row.paid);
    let accounts = groups.iter().position(|group| group.1.filas.iter().any(|row| row.account));
    if let Some(at) = accounts.filter(|_| first_is_paid) {
        groups[..=at].rotate_right(1);
        groups[0].1.filas.sort_by_key(|row| (!row.account, row.paid));
    }
}

/// Cada casa con todo lo suyo, antes de decidir qué se ve.
fn juntadas(fuentes: &[Fuente], mira: &Mira, cobro: &impl Fn(&Fuente, Option<&str>) -> Cobro) -> Vec<Casa> {
    let mut casas: Vec<Casa> = vec![];
    let mut las_que_van: Vec<&Fuente> = fuentes.iter().filter(|fuente| mira.ofrece(fuente.ia())).collect();
    // OpenCode lleva los de muchos: con los de una casa que ya está, los suyos van detrás.
    las_que_van.sort_by_key(|fuente| fuente.ia() == Ia::OpenCode);
    let with_own_key = las_que_van.iter().any(|fuente| fuente.route.own_key);
    // The AIs whose account has not said its models yet: what it has cannot be put ahead of what is paid for.
    let unsaid = |fuente: &&Fuente| fuente.uso.gusto.clave_de.is_none() && fuente.sabe.modelos.is_empty();
    let unsaid: Vec<Ia> = fuentes.iter().filter(unsaid).map(Fuente::ia).collect();
    for fuente in las_que_van {
        pon_los_de(fuente, mira, cobro, with_own_key, &unsaid, &mut casas);
    }
    casas
}

/// De quién hay modelos y cuántos, contando los que no están a la vista. Siempre en el mismo orden, para que no bailen
/// mientras van llegando.
pub(super) fn de_quienes(fuentes: &[Fuente], mira: &Mira, cobro: impl Fn(&Fuente, Option<&str>) -> Cobro) -> Vec<(logos::Casa, usize)> {
    let mut cuantos = BTreeMap::new();
    for uno in juntadas(fuentes, mira, &cobro).iter().flat_map(|casa| &casa.unos) {
        if let Some(quien) = uno.fila.casa {
            *cuantos.entry(quien).or_insert(0) += 1;
        }
    }
    cuantos.into_iter().collect()
}

/// Por qué faltan los de algunas, si faltan.
pub(super) fn no_salen(mira: &Mira) -> Option<String> {
    let faltan: Vec<&str> = mira.elegidas.iter().filter(|ia| !mira.ofrece(**ia)).map(|ia| ia.nombre()).collect();
    let (ultima, otras) = faltan.split_last()?;
    let names: Vec<String> = otras.iter().chain([ultima]).map(|name| name.to_string()).collect();
    let quienes = crate::i18n::and(&names, &crate::i18n::current());
    Some(t!("selector.not_listed", names = quienes).into_owned())
}

fn la_casa<'a>(casas: &'a mut Vec<Casa>, nombre: &str) -> &'a mut Casa {
    let sitio = casas.iter().position(|casa| casa.nombre == nombre).unwrap_or_else(|| {
        casas.push(Casa { nombre: nombre.into(), ..Default::default() });
        casas.len() - 1
    });
    &mut casas[sitio]
}

/// Añade a cada casa lo que da esta IA. `with_own_key`: Claude's are also there with your Anthropic key. `unsaid`:
/// the AIs whose account has not said its models.
fn pon_los_de(
    fuente: &Fuente,
    mira: &Mira,
    cobro: &impl Fn(&Fuente, Option<&str>) -> Cobro,
    with_own_key: bool,
    unsaid: &[Ia],
    casas: &mut Vec<Casa>,
) {
    let (ia, nombre, sabe) = (fuente.ia(), fuente.ia().nombre(), &fuente.sabe);
    let suya = fuente.con_la_de.as_deref().map_or_else(|| casa_de(ia), sin_decir_donde);
    let (marcado, es_la_que_cambia) = (fuente.uso.marcado(sabe), mira.cambia == Some(ia));
    let mut pon = |quien: &str, cual: &str, icono: IconName, detalle: String, valor: Option<String>, antiguo: bool, paga: Cobro| {
        let marcada = es_la_que_cambia && !fuente.route.beside && marcado == valor;
        let es = valor.clone().or_else(|| modelos::cual_es_el_de_siempre(sabe));
        // Quien lo hace no es siempre quien lo sirve: un Gemini por OpenRouter es de Google.
        let de_otro = fuente.con_la_de.is_some();
        let hace = logos::Casa::de_un_renglon(ia, es.as_deref(), cual, de_otro);
        let pide = AvisoSelector::Modelo(fuente.uso.con_modelo(valor, sabe));
        let fila = Fila::nueva(icono, cual.to_string(), detalle, Some(pide)).marcada(marcada).con_valor(paga.dicho()).que_es(es);
        let mut fila = fila.hecho_por(hace);
        let own_key = fuente.route.own_key;
        let with_account = fuente.uso.gusto.clave_de.is_none();
        fila.account = with_account && matches!(paga, Cobro::Cuenta | Cobro::NoSeSabe);
        fila.paid = paga.puede_costar();
        // Of the same AI, or made by the same house: it may be the very model the account has.
        fila.waits = fila.paid && unsaid.iter().any(|unsaid| *unsaid == ia || casa_de(*unsaid) == quien);
        la_casa(casas, if paga == Cobro::EnCasa { HERE } else { quien }).unos.push(Uno { fila, antiguo, own_key });
    };
    // "With Claude", and with your key, that too: it is what tells the two rows of a model apart.
    let route = |is_default: bool| match (fuente.route.own_key, is_default) {
        (false, true) => t!("model.default_with", ai = nombre),
        (false, false) => t!("model.with", ai = nombre),
        (true, true) => t!("model.default_with_key", ai = nombre, name = suya),
        (true, false) => t!("model.with_key", ai = nombre, name = suya),
    };

    let sin_saber = sabe.modelos.is_empty();
    let suyo = modelos::el_de_siempre(sabe);
    // Sin haber entrado y sin saber qué tiene, lo que toca es entrar.
    if suyo.is_none() && ((es_la_que_cambia && !fuente.route.beside) || !(sin_saber && fuente.cuenta.falta_entrar)) {
        let detalle = match fuente.route.own_key {
            true => route(true).into_owned(),
            false => modelos::lo_de_siempre(sabe).unwrap_or_else(|| t!("model.default_unknown", ai = nombre).into_owned()),
        };
        let cual = sabe.de_siempre.as_ref().map(|suyo| suyo.modelo.as_str());
        pon(suya, &modelos::el_de_siempre_de(ia), IconName::Pin, detalle, None, false, cobro(fuente, cual));
    }
    // Claude llama «default» al que recomienda hoy, que ya está en la lista con su nombre.
    let otros = sabe.modelos.iter().filter(|modelo| modelo.valor != "default" && Some(*modelo) != suyo);
    let mut hay_gratis = None;
    for modelo in suyo.into_iter().chain(otros) {
        let es_el_de_siempre = Some(modelo) == suyo;
        let (quien, cual) = match (ia, &fuente.con_la_de) {
            (Ia::OpenCode, None) => de_opencode(modelo),
            _ => (suya.to_string(), modelo.nombre.clone()),
        };
        let (icono, para) = para_que(&modelo.detalle);
        let va = route(es_el_de_siempre);
        let detalle = match para.is_empty() {
            true => va.into_owned(),
            false => t!("model.route_purpose", route = va, purpose = para).into_owned(),
        };
        let icono = if es_el_de_siempre { IconName::Pin } else { icono };
        let paga = cobro(fuente, Some(&modelo.valor));
        if paga == Cobro::Gratis {
            hay_gratis = Some(quien.clone());
        }
        let valor = (!es_el_de_siempre).then(|| modelo.valor.clone());
        // Claude's run best with Claude Code: with your key there, OpenCode's wait behind "more".
        let behind = with_own_key && ia == Ia::OpenCode && modelo.valor.split_once('/').is_some_and(|(id, _)| id == ANTHROPIC);
        pon(&quien, &cual, icono, detalle, valor, behind || (modelo.antiguo && !es_el_de_siempre), paga);
    }
    if let Some(quien) = hay_gratis {
        la_casa(casas, &quien).notas.push(t!("selector.free_note").into_owned());
    }
    // Signing in, updating and asking are about the program and its account: the other way says them.
    if fuente.route.own_key {
        return;
    }

    if fuente.cuenta.falta_entrar {
        let pide = AvisoSelector::Conecta(Some(ia), Some(Paso::Entra));
        let name = t!("selector.sign_in_to", ai = nombre);
        let fila = Fila::nueva(IconName::Bot, name, t!("selector.sign_in_detail"), Some(pide));
        la_casa(casas, suya).ademas.push(fila.con_valor(t!("start.sign_in")));
    } else if fuente.cuenta.nueva && es_la_que_cambia {
        let pide = AvisoSelector::Conecta(Some(ia), Some(Paso::PonAlDia));
        let name = t!("selector.newer", ai = nombre);
        let fila = Fila::nueva(IconName::Download, name, t!("selector.newer_detail"), Some(pide));
        la_casa(casas, suya).ademas.push(fila.con_valor(t!("selector.update")));
    }
    let se_ofrece_preguntar = sin_saber && fuente.cuenta.por_preguntar && !fuente.cuenta.falta_entrar && !fuente.cuenta.preguntando;
    if se_ofrece_preguntar {
        let (nombre, pide) = (t!("selector.see_models", ai = nombre), AvisoSelector::Pregunta(ia));
        let detail = t!("selector.see_models_detail");
        la_casa(casas, suya).ademas.push(Fila::nueva(IconName::Ellipsis, nombre, detail, Some(pide)));
    }
    let nota = match (sin_saber, ia) {
        (true, _) if fuente.cuenta.falta_entrar || se_ofrece_preguntar => None,
        (true, _) if fuente.cuenta.preguntando => Some(t!("selector.asking", ai = nombre).into_owned()),
        (true, _) => Some(t!("selector.no_models_yet", ai = nombre).into_owned()),
        (false, Ia::Antigravity) => Some(t!("selector.google_decides_for", ai = nombre).into_owned()),
        (false, _) => None,
    };
    if let Some(nota) = nota {
        la_casa(casas, suya).notas.push(nota);
    }
}

/// Lo que se ve de una casa y cuánto casa con lo que se busca. `None` si nada.
fn a_la_vista(casa: Casa, mira: &Mira) -> Option<(i32, Grupo)> {
    let Casa { nombre: id, unos, ademas, notas } = casa;
    let brand = (id != HERE).then(|| id.clone());
    let nombre = brand.clone().unwrap_or_else(|| t!("selector.here").into_owned());
    if let Some(quien) = mira.solo {
        // Todos los suyos, sin esconder ninguno, y nada más.
        let filas: Vec<Fila> = unos.into_iter().map(|uno| uno.fila).filter(|fila| fila.casa == Some(quien)).collect();
        let nota = (!notas.is_empty()).then(|| notas.join(" "));
        return (!filas.is_empty()).then_some((0, Grupo { id, nombre, brand, filas, nota }));
    }
    if !mira.pide.is_empty() {
        let filas = unos.into_iter().map(|uno| uno.fila).chain(ademas).collect();
        let casan = puntuadas(filas, mira.pide, &nombre);
        let mejor = casan.first()?.0;
        let filas = casan.into_iter().map(|(_, fila)| fila).collect();
        return Some((mejor, Grupo { id, nombre, brand, filas, nota: None }));
    }
    let (todos, mut shown, mut faltan) = (mira.abiertas.contains(&id), [0; 2], 0);
    let mut filas: Vec<Fila> = vec![];
    for Uno { fila, antiguo, own_key } in unos {
        let van = &mut shown[usize::from(own_key)];
        let cabe = !antiguo && *van < A_LA_VISTA;
        if todos || cabe || fila.renglon.marcado == Some(true) {
            *van += 1;
            filas.push(fila);
        } else {
            faltan += 1;
        }
    }
    if faltan > 0 {
        let dicho = if id == HERE { t!("selector.more_here") } else { t!("selector.more_from", name = nombre) };
        let mas = Fila::nueva(IconName::Ellipsis, dicho, t!("selector.searchable"), None);
        filas.push(mas.con_valor(faltan.to_string()));
    }
    filas.extend(ademas);
    let nota = (!notas.is_empty()).then(|| notas.join(" "));
    (!filas.is_empty()).then_some((0, Grupo { id, nombre, brand, filas, nota }))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::guardado::Gusto;
    use crate::motor::DeSiempre;
    use crate::selector::pruebas::se_ve;
    use crate::selector::{Senas, con_sus_senas, el_de_salida, por_cual_va};

    /// El nombre del renglón por el que se va.
    fn va_por(vistos: &[Grupo], en: &Senas, buscando: bool) -> Option<String> {
        por_cual_va(vistos, Some(en), buscando).map(|en| con_sus_senas(vistos).nth(en).unwrap().1.renglon.nombre.to_string())
    }

    fn el_que_se_llama(vistos: &[Grupo], nombre: &str) -> Senas {
        con_sus_senas(vistos).find(|(_, fila)| fila.renglon.nombre == nombre).unwrap().0
    }

    fn modelo(valor: &str, nombre: &str) -> Modelo {
        Modelo { valor: valor.into(), nombre: nombre.into(), ..Default::default() }
    }

    fn fuente(ia: Ia, de_siempre: &str, modelos: &[(&str, &str)]) -> Fuente {
        let sabe = Capacidades {
            modelos: modelos.iter().map(|(valor, nombre)| modelo(valor, nombre)).collect(),
            de_siempre: (!de_siempre.is_empty()).then(|| DeSiempre { modelo: de_siempre.into(), esfuerzo: None }),
            ..Default::default()
        };
        let (uso, cuenta) = (Uso::sin_empezar(Gusto::de_serie(ia)), Cuenta::default());
        Fuente { uso, sabe: Arc::new(sabe), con_la_de: None, cuenta, route: Route::default() }
    }

    fn con(fuente: Fuente, modelo: &str) -> Fuente {
        let gusto = Gusto { modelo: Some(modelo.into()), ..fuente.uso.gusto.clone() };
        Fuente { uso: Uso::sin_empezar(gusto), ..fuente }
    }

    fn claude() -> Fuente {
        fuente(Ia::Claude, "opus", &[("default", "Default"), ("opus", "Opus 5.6"), ("haiku", "Haiku 5.5")])
    }

    fn codex() -> Fuente {
        fuente(Ia::Codex, "gpt-6", &[("gpt-6", "GPT 6"), ("gpt-6-mini", "GPT 6 Mini")])
    }

    /// Unos con el nombre como lo da OpenCode de verdad, y otro como lo dan los de mentira.
    fn opencode() -> Fuente {
        fuente(Ia::OpenCode, "opencode/big-pickle", &[
            ("opencode/big-pickle", "OpenCode Zen / Big Pickle"),
            ("deepseek/deepseek-flash", "DeepSeek/DeepSeek V4.1 Flash"),
            ("anthropic/claude-opus-5-6", "Anthropic / Claude Opus 5.6"),
            ("openrouter/z-ai/glm-5", "OpenRouter / Z.ai: GLM 5"),
            ("ollama/qwen3", "Ollama / Qwen 3"),
        ])
    }

    fn paga(fuente: &Fuente, modelo: Option<&str>) -> Cobro {
        match modelo.and_then(|modelo| modelo.split_once('/')) {
            _ if fuente.uso.gusto.clave_de.is_some() => Cobro::PorUso,
            Some(("opencode", _)) => Cobro::Gratis,
            Some(("ollama", cual)) if cual.ends_with("cloud") => Cobro::PuedeCobrar,
            Some(("ollama", _)) => Cobro::EnCasa,
            Some(_) => Cobro::PorUso,
            None if fuente.sabe.modelos.is_empty() => Cobro::NoSeSabe,
            None => Cobro::Cuenta,
        }
    }

    fn mira<'a>(cambia: Option<Ia>, elegidas: &'a [Ia], pide: &'a str, abiertas: &'a HashSet<String>) -> Mira<'a> {
        Mira { cambia, elegidas, pide, abiertas, solo: None }
    }

    /// Cambiando el de esa, que es la única elegida.
    fn cambiando(ia: Ia, fuentes: &[Fuente], pide: &str) -> Vec<Grupo> {
        casas(fuentes, &mira(Some(ia), &[ia], pide, &HashSet::new()), paga)
    }

    #[test]
    fn salen_todos_juntos_por_quien_los_hace_y_con_como_se_paga() {
        let vistos = cambiando(Ia::Claude, &[claude(), codex(), opencode()], "");
        assert_eq!(se_ve(&vistos), [
            "Anthropic: Opus 5.6* (Your account), Haiku 5.5 (Your account), Claude Opus 5.6 (Pay per use)",
            "OpenAI: GPT 6 (Your account), GPT 6 Mini (Your account)",
            "OpenCode Zen: Big Pickle (Free)",
            "DeepSeek: DeepSeek V4.1 Flash (Pay per use)",
            "OpenRouter: Z.ai: GLM 5 (Pay per use)",
            "On your computer: Qwen 3",
        ]);
        // Por dónde va cada uno: el mismo modelo puede ir con el plan o con una clave.
        let detalles: Vec<&str> = vistos[0].filas.iter().map(|fila| fila.renglon.detalle.as_ref()).collect();
        assert_eq!(detalles, ["Default with Claude", "With Claude", "With OpenCode"]);
        assert!(vistos[2].nota.as_deref().unwrap().contains("to improve"), "de los gratis se dice lo que cuestan");
    }

    #[test]
    fn elegir_uno_dice_con_que_ia_va() {
        let vistos = cambiando(Ia::Claude, &[claude(), opencode()], "deepseek");
        let Some(AvisoSelector::Modelo(gusto)) = &vistos[0].filas[0].pide else { panic!() };
        assert_eq!((gusto.ia, gusto.modelo.as_deref()), (Ia::OpenCode, Some("deepseek/deepseek-flash")));
        // El de siempre de otra no se le pide por su nombre: si mañana es otro, será el otro.
        let vistos = cambiando(Ia::Claude, &[claude(), codex()], "gpt 6");
        assert_eq!(vistos[0].filas[0].pide, Some(AvisoSelector::Modelo(Gusto::de_serie(Ia::Codex))));
    }

    #[test]
    fn delante_va_la_casa_del_que_se_lleva() {
        let vistos = cambiando(Ia::OpenCode, &[claude(), codex(), con(opencode(), "deepseek/deepseek-flash")], "");
        let nombres: Vec<&str> = vistos.iter().map(|grupo| grupo.nombre.as_str()).collect();
        assert_eq!(nombres, ["DeepSeek", "Anthropic", "OpenAI", "OpenCode Zen", "OpenRouter", "On your computer"]);
        assert_eq!(se_ve(&vistos)[0], "DeepSeek: DeepSeek V4.1 Flash* (Pay per use)");
        // Lo elegido en las que no se están cambiando no se marca: aquí solo se cambia una.
        let marcados = vistos.iter().flat_map(|grupo| &grupo.filas).filter(|fila| fila.renglon.marcado == Some(true)).count();
        assert_eq!(marcados, 1);
    }

    #[test]
    fn se_busca_por_el_modelo_por_quien_lo_hace_y_por_el_programa() {
        let fuentes = [claude(), codex(), opencode()];
        let busca = |pide| se_ve(&cambiando(Ia::Claude, &fuentes, pide));
        assert_eq!(busca("opus"), ["Anthropic: Opus 5.6* (Your account), Claude Opus 5.6 (Pay per use)"]);
        assert_eq!(busca("openai"), ["OpenAI: GPT 6 (Your account), GPT 6 Mini (Your account)"]);
        assert_eq!(busca("codex"), ["OpenAI: GPT 6 (Your account), GPT 6 Mini (Your account)"]);
        // De quién y cuál, en cualquier orden.
        assert_eq!(busca("glm openrouter"), ["OpenRouter: Z.ai: GLM 5 (Pay per use)"]);
        // Delante va la casa del que mejor casa, y no la del que se lleva.
        assert_eq!(busca("flash")[0], "DeepSeek: DeepSeek V4.1 Flash (Pay per use)");
        assert!(busca("no está").is_empty());
    }

    #[test]
    fn de_cada_casa_se_ven_unos_pocos_y_los_demas_se_piden_casa_por_casa() {
        let muchos: Vec<(String, String)> = (0..9).map(|n| (format!("openrouter/m{n}"), format!("OpenRouter / M{n}"))).collect();
        let muchos: Vec<(&str, &str)> = muchos.iter().map(|(valor, nombre)| (valor.as_str(), nombre.as_str())).collect();
        let fuentes = [claude(), con(fuente(Ia::OpenCode, "", &muchos), "openrouter/m8")];
        let de = |abiertas: &HashSet<String>| {
            let vistos = casas(&fuentes, &mira(Some(Ia::OpenCode), &[Ia::OpenCode], "", abiertas), paga);
            se_ve(&vistos).into_iter().find(|linea| linea.starts_with("OpenRouter")).unwrap().replace(" (Pay per use)", "")
        };
        // El que se lleva no se esconde.
        assert_eq!(de(&HashSet::new()), "OpenRouter: M0, M1, M2, M3, M4, M8*, More from OpenRouter (3)");
        assert_eq!(de(&HashSet::from(["Anthropic".into()])), de(&HashSet::new()));
        assert_eq!(de(&HashSet::from(["OpenRouter".into()])), "OpenRouter: M0, M1, M2, M3, M4, M5, M6, M7, M8*");
        assert_eq!(se_ve(&cambiando(Ia::Claude, &fuentes, "m7")), ["OpenRouter: M7 (Pay per use)"], "buscando salen todos");
        let de_aqui: Vec<(String, String)> = (0..7).map(|n| (format!("ollama/m{n}"), format!("Ollama / m{n}"))).collect();
        let de_aqui: Vec<(&str, &str)> = de_aqui.iter().map(|(valor, nombre)| (valor.as_str(), nombre.as_str())).collect();
        let vistos = se_ve(&cambiando(Ia::Claude, &[claude(), fuente(Ia::OpenCode, "ollama/m0", &de_aqui)], ""));
        assert_eq!(vistos[1], "On your computer: m0, m1, m2, m3, m4, More on your computer (2)");
        // Los de antes no se ven aunque quepan.
        let mut con_viejo = claude();
        Arc::make_mut(&mut con_viejo.sabe).modelos.push(Modelo { antiguo: true, ..modelo("claude-opus-5", "Opus 5") });
        let vistos = cambiando(Ia::Claude, &[con_viejo], "");
        assert_eq!(se_ve(&vistos), ["Anthropic: Opus 5.6* (Your account), Haiku 5.5 (Your account), More from Anthropic (1)"]);
        assert_eq!(vistos[0].filas[2].pide, None);
    }

    #[test]
    fn de_la_que_aun_no_ha_dicho_nada_se_puede_elegir_el_suyo() {
        let nada = |ia, cuenta| Fuente { cuenta, ..fuente(ia, "", &[]) };
        let vistos = cambiando(Ia::Claude, &[claude(), nada(Ia::Codex, Cuenta { preguntando: true, ..Default::default() })], "");
        assert_eq!(se_ve(&vistos)[1], "OpenAI: Codex, default", "cómo se paga aún no lo ha dicho");
        assert_eq!(vistos[1].nota.as_deref(), Some("Asking Codex which models it has…"));
        assert_eq!(cambiando(Ia::Claude, &[nada(Ia::Codex, Cuenta::default())], "")[0].nota.as_deref(), Some("Codex hasn't said which models it has yet."));
        // Sin haber entrado, lo que toca es entrar.
        let fuera = Cuenta { falta_entrar: true, preguntando: true, ..Default::default() };
        let vistos = cambiando(Ia::Claude, &[claude(), nada(Ia::Codex, fuera)], "");
        assert_eq!((se_ve(&vistos)[1].as_str(), &vistos[1].nota), ("OpenAI: Sign in to Codex (Sign in)", &None));
        assert_eq!(vistos[1].filas[0].pide, Some(AvisoSelector::Conecta(Some(Ia::Codex), Some(Paso::Entra))));
        // La que se lleva sale marcada aunque falte entrar.
        assert_eq!(se_ve(&cambiando(Ia::Codex, &[nada(Ia::Codex, fuera)], ""))[0], "OpenAI: Codex, default*, Sign in to Codex (Sign in)");
        // Si no se sabe si se ha entrado, no se le pregunta sin permiso: se ofrece.
        let sin_preguntar = Cuenta { por_preguntar: true, ..Default::default() };
        let vistos = cambiando(Ia::Claude, &[claude(), nada(Ia::Copilot, sin_preguntar)], "");
        assert_eq!((se_ve(&vistos)[1].as_str(), &vistos[1].nota), ("GitHub Copilot: Copilot, default, See Copilot models", &None));
        assert_eq!(vistos[1].filas[1].pide, Some(AvisoSelector::Pregunta(Ia::Copilot)));
        // Preguntándole ya, o si ya los ha dicho, no.
        let vistos = cambiando(Ia::Claude, &[nada(Ia::Copilot, Cuenta { preguntando: true, ..sin_preguntar })], "");
        assert_eq!(se_ve(&vistos), ["GitHub Copilot: Copilot, default"]);
        let vistos = cambiando(Ia::Claude, &[Fuente { cuenta: sin_preguntar, ..codex() }], "");
        assert_eq!(se_ve(&vistos), ["OpenAI: GPT 6 (Your account), GPT 6 Mini (Your account)"]);
    }

    #[test]
    fn el_renglon_por_el_que_se_va_es_el_mismo_aunque_lleguen_otros_por_encima() {
        let nada = |ia| fuente(ia, "", &[]);
        let antes = cambiando(Ia::Claude, &[claude(), nada(Ia::Codex), opencode()], "");
        let despues = cambiando(Ia::Claude, &[claude(), codex(), opencode()], "");
        let deepseek = el_que_se_llama(&antes, "DeepSeek V4.1 Flash");
        let puesto = |vistos: &[Grupo]| por_cual_va(vistos, Some(&deepseek), false).unwrap();
        assert_eq!(puesto(&despues), puesto(&antes) + 1, "Codex ha dicho uno más");
        assert_eq!(va_por(&despues, &deepseek, false).as_deref(), Some("DeepSeek V4.1 Flash"));
        // El suyo de siempre es el mismo antes y después de decir cuál es.
        let el_de_codex = el_que_se_llama(&antes, "Codex, default");
        assert_eq!(va_por(&despues, &el_de_codex, false).as_deref(), Some("GPT 6"));
        // Y uno cualquiera lo sigue siendo aunque resulte ser el de siempre, o deje de serlo.
        let con_otro = |de_siempre: &str| {
            let mut otro = opencode();
            Arc::make_mut(&mut otro.sabe).de_siempre = (!de_siempre.is_empty()).then(|| DeSiempre { modelo: de_siempre.into(), esfuerzo: None });
            cambiando(Ia::Claude, &[claude(), otro], "")
        };
        for (uno, otro) in [("", "deepseek/deepseek-flash"), ("deepseek/deepseek-flash", "opencode/big-pickle")] {
            let deepseek = el_que_se_llama(&con_otro(uno), "DeepSeek V4.1 Flash");
            assert_eq!(va_por(&con_otro(otro), &deepseek, false).as_deref(), Some("DeepSeek V4.1 Flash"));
        }
        // Si ya no está, Intro no elige ninguno en su lugar.
        for buscando in [true, false] {
            assert_eq!(va_por(&cambiando(Ia::Claude, &[claude(), codex()], ""), &deepseek, buscando), None);
        }
    }

    #[test]
    fn buscando_se_queda_en_el_que_salio_primero_aunque_llegue_otro_que_case_mejor() {
        let mini = fuente(Ia::Codex, "", &[("gpt-6-flash-mini", "GPT 6 Flash Mini")]);
        let antes = cambiando(Ia::Claude, &[claude(), mini], "flash");
        let elegido = el_de_salida(&antes, true, true).unwrap();
        let mini = fuente(Ia::Codex, "", &[("gpt-6-flash-mini", "GPT 6 Flash Mini")]);
        let grok = fuente(Ia::Grok, "", &[("flash", "Flash")]);
        let despues = cambiando(Ia::Claude, &[claude(), mini, grok], "flash");
        assert_eq!(despues[0].filas[0].renglon.nombre, "Flash");
        assert_eq!(va_por(&despues, &elegido, true).as_deref(), Some("GPT 6 Flash Mini"));
        // Lo que se ofrece cuando no hay ninguno no se queda: en cuanto llega uno, va delante.
        let nadie = [super::super::si_no_esta(false, vec![super::super::usar_tu_clave()], None)];
        assert_eq!(el_de_salida(&nadie, true, true), None);
    }

    #[test]
    fn sin_haberse_movido_intro_elige_el_que_se_veia_aunque_se_vaya_a_otro_sitio() {
        let anadiendo = |fuentes: &[Fuente]| casas(fuentes, &mira(None, &[Ia::Claude], "", &HashSet::new()), paga);
        let con_el_de_casa = || {
            let mut suyo = opencode();
            Arc::make_mut(&mut suyo.sabe).de_siempre = Some(DeSiempre { modelo: "ollama/qwen3".into(), esfuerzo: None });
            suyo
        };
        let (antes, despues) = (anadiendo(&[fuente(Ia::OpenCode, "", &[])]), anadiendo(&[con_el_de_casa()]));
        assert_eq!(se_ve(&antes), ["OpenCode: OpenCode, default"]);
        assert_eq!(se_ve(&despues).last().unwrap(), "On your computer: Qwen 3", "el suyo se ha ido al final");
        let en = el_de_salida(&antes, false, false);
        let va = por_cual_va(&despues, en.as_ref(), false).map(|en| con_sus_senas(&despues).nth(en).unwrap().1.renglon.nombre.to_string());
        assert_eq!(va.as_deref(), Some("Qwen 3"));
        // Cambiando uno se empieza en el que se lleva. Si aún no ha llegado, se espera, y al llegar se va a él.
        let en_deepseek = || con(opencode(), "deepseek/deepseek-flash");
        let ya = cambiando(Ia::OpenCode, &[claude(), en_deepseek()], "");
        assert_eq!(va_por(&ya, &el_de_salida(&ya, false, true).unwrap(), false).as_deref(), Some("DeepSeek V4.1 Flash"));
        let sin_llegar = cambiando(Ia::OpenCode, &[claude(), con(fuente(Ia::OpenCode, "", &[]), "deepseek/deepseek-flash")], "");
        assert_eq!(el_de_salida(&sin_llegar, false, true), None);
    }

    #[test]
    fn de_ollama_los_que_no_corren_aqui_no_se_dicen_de_este_ordenador() {
        let fuentes = [claude(), fuente(Ia::OpenCode, "", &[
            ("ollama/qwen3", "Ollama, en tu ordenador / qwen3"),
            ("ollama/glm-5:cloud", "Ollama, en tu ordenador / glm-5:cloud"),
        ])];
        let vistos = se_ve(&cambiando(Ia::Claude, &fuentes, ""));
        assert!(vistos.contains(&"Ollama: glm-5:cloud (May cost money)".to_string()), "{vistos:?}");
        assert_eq!(vistos.last().unwrap(), "On your computer: qwen3");
    }

    #[test]
    fn que_hay_una_version_nueva_solo_se_dice_de_la_que_se_cambia() {
        let nueva = |una: Fuente| Fuente { cuenta: Cuenta { nueva: true, ..Default::default() }, ..una };
        let vistos = cambiando(Ia::Claude, &[nueva(claude()), nueva(codex())], "");
        assert!(se_ve(&vistos)[0].ends_with("There's a newer Claude (Update)"));
        assert!(!se_ve(&vistos)[1].contains("newer"));
    }

    #[test]
    fn con_la_clave_de_otro_sus_modelos_van_en_la_casa_de_ese_otro() {
        let mut con_clave = fuente(Ia::Claude, "~sonnet", &[("~sonnet", "Claude Sonnet (el último)"), ("z-ai/glm", "GLM 5")]);
        con_clave.uso.gusto.clave_de = Some("openrouter".into());
        con_clave.con_la_de = Some("OpenRouter".into());
        let vistos = cambiando(Ia::Claude, &[con_clave], "");
        assert_eq!(se_ve(&vistos), ["OpenRouter: Claude Sonnet (el último)* (Pay per use), GLM 5 (Pay per use)"]);
    }

    #[test]
    fn a_la_izquierda_sale_quien_hace_los_modelos_y_cuantos() {
        let (fuentes, abiertas) = ([claude(), codex(), opencode()], HashSet::new());
        let todos = mira(Some(Ia::Claude), &[Ia::Claude], "", &abiertas);
        use logos::Casa::{Alibaba, Anthropic, DeepSeek, OpenAi, Otra, Zai};
        assert_eq!(de_quienes(&fuentes, &todos, paga), [(Anthropic, 3), (OpenAi, 2), (DeepSeek, 1), (Alibaba, 1), (Zai, 1), (Otra, 1)]);
        // Se cuentan también los que no están a la vista.
        let muchos: Vec<(String, String)> = (0..9).map(|n| (format!("openrouter/google/gemini-{n}"), format!("OpenRouter / Gemini {n}"))).collect();
        let muchos: Vec<(&str, &str)> = muchos.iter().map(|(valor, nombre)| (valor.as_str(), nombre.as_str())).collect();
        let de_google = [fuente(Ia::OpenCode, "", &muchos)];
        let anade = mira(None, &[], "", &abiertas);
        assert!(de_quienes(&de_google, &anade, paga).contains(&(logos::Casa::Google, 9)));
    }

    #[test]
    fn mirando_una_marca_salen_todos_los_suyos_los_sirva_quien_los_sirva() {
        let mut con_viejo = claude();
        Arc::make_mut(&mut con_viejo.sabe).modelos.push(Modelo { antiguo: true, ..modelo("claude-opus-5", "Opus 5") });
        let fuentes = [con_viejo, codex(), opencode()];
        let abiertas = HashSet::new();
        let de = |solo| {
            let mira = Mira { solo: Some(solo), ..mira(Some(Ia::Claude), &[Ia::Claude], "", &abiertas) };
            se_ve(&casas(&fuentes, &mira, paga))
        };
        // Con los de antes, y sin lo que no es un modelo.
        assert_eq!(de(logos::Casa::Anthropic), ["Anthropic: Opus 5.6* (Your account), Haiku 5.5 (Your account), Opus 5 (Your account), Claude Opus 5.6 (Pay per use)"]);
        assert_eq!(de(logos::Casa::Zai), ["OpenRouter: Z.ai: GLM 5 (Pay per use)"]);
        assert_eq!(de(logos::Casa::Alibaba), ["On your computer: Qwen 3"]);
        assert!(de(logos::Casa::Meta).is_empty());
    }

    /// Claude as `las_fuentes` gives it with a ready Anthropic key: by each of its ways.
    fn with_your_key(source: Fuente) -> Vec<Fuente> {
        let one = |(uso, route): (Uso, Route)| Fuente {
            uso,
            route,
            sabe: source.sabe.clone(),
            con_la_de: None,
            cuenta: source.cuenta,
        };
        routes(&source.uso, true).into_iter().map(one).collect()
    }

    fn paying(source: Fuente, clave_de: &str, modelo: Option<&str>) -> Fuente {
        let gusto = Gusto { clave_de: Some(clave_de.into()), modelo: modelo.map(Into::into), ..source.uso.gusto.clone() };
        Fuente { uso: Uso::sin_empezar(gusto), ..source }
    }

    /// What choosing each row of the first group asks for: with which AI, which model and whose key.
    fn asks_for(vistos: &[Grupo]) -> Vec<(Ia, Option<String>, Option<String>)> {
        let asked = |fila: &Fila| match &fila.pide {
            Some(AvisoSelector::Modelo(gusto)) => Some((gusto.ia, gusto.modelo.clone(), gusto.clave_de.clone())),
            _ => None,
        };
        vistos[0].filas.iter().filter_map(asked).collect()
    }

    /// The row Enter would choose while searching, as it reads.
    fn enter_chooses(vistos: &[Grupo]) -> Option<String> {
        let at = por_cual_va(vistos, el_de_salida(vistos, true, true).as_ref(), true)?;
        let (_, fila) = con_sus_senas(vistos).nth(at)?;
        Some(format!("{} {}", fila.renglon.nombre, fila.renglon.valor))
    }

    #[test]
    fn enter_never_starts_on_one_you_pay_for_while_the_account_has_not_said_its_models() {
        // Claude has not said them in this folder; your key's are known all the same.
        let mut fuentes = with_your_key(fuente(Ia::Claude, "", &[]));
        fuentes[1].sabe = claude().sabe;
        let vistos = cambiando(Ia::Claude, &fuentes, "opus");
        assert_eq!(se_ve(&vistos), ["Anthropic: Opus 5.6 (Pay per use)"]);
        assert_eq!(enter_chooses(&vistos), None);
        // Nor on OpenCode's, which runs the same model and is paid too.
        fuentes.push(opencode());
        assert_eq!(enter_chooses(&cambiando(Ia::Claude, &fuentes, "opus")), None);
        // Once it says them, the account's.
        fuentes[0].sabe = claude().sabe;
        assert_eq!(enter_chooses(&cambiando(Ia::Claude, &fuentes, "opus")).as_deref(), Some("Opus 5.6 Your account"));
        // Of an AI that has no other way of being paid, nothing changes.
        let vistos = cambiando(Ia::Claude, &[claude(), opencode()], "deepseek");
        assert_eq!(enter_chooses(&vistos).as_deref(), Some("DeepSeek V4.1 Flash Pay per use"));
    }

    #[test]
    fn one_you_pay_for_is_not_put_first_when_one_of_the_account_matches_too() {
        let mut fuentes = with_your_key(claude());
        fuentes.push(opencode());
        // The paid one carries both words in its name; the account's only in what is said of it.
        let vistos = cambiando(Ia::Claude, &fuentes, "claude opus");
        assert_eq!(enter_chooses(&vistos).as_deref(), Some("Opus 5.6 Your account"));
        assert!(se_ve(&vistos)[0].starts_with("Anthropic: Opus 5.6* (Your account), "), "{:?}", se_ve(&vistos));
        // With nothing of the account that matches, the paid one is first, as before.
        assert_eq!(enter_chooses(&cambiando(Ia::Claude, &fuentes, "glm")).as_deref(), Some("Z.ai: GLM 5 Pay per use"));
    }

    fn details(grupo: &Grupo) -> Vec<&str> {
        grupo.filas.iter().map(|fila| fila.renglon.detalle.as_ref()).collect()
    }

    #[test]
    fn with_your_anthropic_key_claude_runs_with_it_too_and_opencode_waits_behind() {
        let mut fuentes = with_your_key(claude());
        fuentes.push(opencode());
        let vistos = cambiando(Ia::Claude, &fuentes, "");
        assert_eq!(se_ve(&vistos)[0], "Anthropic: Opus 5.6* (Your account), Haiku 5.5 (Your account), \
                                       Opus 5.6 (Pay per use), Haiku 5.5 (Pay per use), More from Anthropic (1)");
        assert_eq!(details(&vistos[0])[..4], [
            "Default with Claude",
            "With Claude",
            "Default with Claude, your Anthropic key",
            "With Claude, your Anthropic key",
        ]);
        // The account's never pay with the key, and the key's always say it.
        let (ia, haiku, clave) = (Ia::Claude, Some("haiku".to_string()), Some("anthropic".to_string()));
        assert_eq!(asks_for(&vistos), [(ia, None, None), (ia, haiku.clone(), None), (ia, None, clave.clone()), (ia, haiku, clave)]);
        // Searching, or asking for the rest, OpenCode's are still there.
        assert_eq!(se_ve(&cambiando(Ia::Claude, &fuentes, "opus")), [
            "Anthropic: Opus 5.6* (Your account), Opus 5.6 (Pay per use), Claude Opus 5.6 (Pay per use)",
        ]);
        let abiertas = HashSet::from(["Anthropic".to_string()]);
        let todos = casas(&fuentes, &mira(Some(Ia::Claude), &[Ia::Claude], "", &abiertas), paga);
        assert!(se_ve(&todos)[0].ends_with("Haiku 5.5 (Pay per use), Claude Opus 5.6 (Pay per use)"));
        // And one of OpenCode's already chosen does not change by itself, nor is it hidden.
        let mut fuentes = with_your_key(claude());
        fuentes.push(con(opencode(), "anthropic/claude-opus-5-6"));
        assert!(se_ve(&cambiando(Ia::OpenCode, &fuentes, ""))[0].ends_with("Haiku 5.5 (Pay per use), Claude Opus 5.6* (Pay per use)"));
    }

    #[test]
    fn the_mark_is_on_the_account_row_or_the_key_row_which_are_two() {
        let vistos = cambiando(Ia::Claude, &with_your_key(paying(claude(), "anthropic", Some("haiku"))), "");
        assert_eq!(se_ve(&vistos), [
            "Anthropic: Opus 5.6 (Your account), Haiku 5.5 (Your account), Opus 5.6 (Pay per use), Haiku 5.5* (Pay per use)",
        ]);
        // With the keyboard each one is its own: going down does not get stuck on the account's.
        for en in 0..4 {
            let senas = con_sus_senas(&vistos).nth(en).unwrap().0;
            assert_eq!(por_cual_va(&vistos, Some(&senas), false), Some(en));
        }
        // The key's default is marked too, and not the account's.
        let vistos = cambiando(Ia::Claude, &with_your_key(paying(claude(), "anthropic", None)), "");
        assert!(se_ve(&vistos)[0].contains("Opus 5.6 (Your account), Haiku 5.5 (Your account), Opus 5.6* (Pay per use)"));
    }

    #[test]
    fn signed_out_of_claude_the_key_rows_are_still_there() {
        let fuera = Cuenta { falta_entrar: true, ..Default::default() };
        let signed_out = |uso: Uso, route: Route| {
            let by_key = uso.gusto.clave_de.is_some();
            let source = if by_key { claude() } else { fuente(Ia::Claude, "", &[]) };
            Fuente { uso, route, cuenta: if by_key { Cuenta::default() } else { fuera }, ..source }
        };
        let of = |uso: &Uso| routes(uso, true).into_iter().map(|(uso, route)| signed_out(uso, route)).collect::<Vec<_>>();
        let cuenta = claude().uso;
        assert_eq!(se_ve(&cambiando(Ia::Codex, &of(&cuenta), "")), [
            "Anthropic: Opus 5.6 (Pay per use), Haiku 5.5 (Pay per use), Sign in to Claude (Sign in)",
        ]);
        // Going with the key, there is no account row to mark instead of it.
        let clave = paying(claude(), "anthropic", None).uso;
        assert_eq!(se_ve(&cambiando(Ia::Claude, &of(&clave), "")), [
            "Anthropic: Opus 5.6* (Pay per use), Haiku 5.5 (Pay per use), Sign in to Claude (Sign in)",
        ]);
    }

    #[test]
    fn with_another_key_chosen_anthropics_is_offered_too() {
        let mut fuentes = with_your_key(paying(claude(), "openrouter", Some("z-ai/glm")));
        assert_eq!(fuentes.iter().map(|source| source.uso.gusto.clave_de.as_deref()).collect::<Vec<_>>(), [
            Some("openrouter"),
            Some("anthropic"),
        ]);
        // Another provider's model is not asked of Anthropic.
        assert_eq!(fuentes.remove(1).uso.gusto.modelo, None);
        // And the others have only their own way, with a key or without.
        assert_eq!(routes(&codex().uso, true), [(codex().uso, Route::default())]);
        assert_eq!(routes(&claude().uso, false), [(claude().uso, Route::default())]);
    }

    #[test]
    fn the_key_rows_are_not_hidden_because_the_account_already_has_many() {
        let many = [("opus", "Opus 5.6"), ("sonnet", "Sonnet 5.6"), ("haiku", "Haiku 5.5"), ("fable", "Fable 5.5"), ("mythos", "Mythos 5.5")];
        let vistos = cambiando(Ia::Claude, &with_your_key(fuente(Ia::Claude, "opus", &many)), "");
        assert_eq!(vistos[0].filas.len(), 10, "{:?}", se_ve(&vistos));
    }

    #[test]
    fn para_anadir_no_salen_los_de_las_que_ya_estan_y_se_dice() {
        let (fuentes, abiertas) = ([claude(), codex(), opencode()], HashSet::new());
        let anade = mira(None, &[Ia::Claude, Ia::Codex], "", &abiertas);
        let vistos = casas(&fuentes, &anade, paga);
        // Los de Claude por OpenCode sí: van con otro programa.
        assert!(se_ve(&vistos).contains(&"Anthropic: Claude Opus 5.6 (Pay per use)".to_string()));
        assert!(!se_ve(&vistos).iter().any(|linea| linea.starts_with("OpenAI")));
        assert!(no_salen(&anade).unwrap().starts_with("Models that run with Claude and Codex aren't listed"));
        // Con una sola, cambiarla no quita nada.
        assert_eq!(no_salen(&mira(Some(Ia::Claude), &[Ia::Claude], "", &abiertas)), None);
        assert!(no_salen(&mira(Some(Ia::Claude), &[Ia::Claude, Ia::Codex], "", &abiertas)).unwrap().contains("with Codex aren't"));
    }
}
