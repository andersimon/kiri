//! Lo que se le pone y se le quita al programa de una IA según con qué se paga.
//!
//! Lo normal es la suscripción, y para eso hay que quitar: con una clave en el entorno, Claude Code deja el plan y
//! cobra por uso sin decirlo. Una clave se le da solo al programa que la usa, y no va en sus argumentos: esos los ve
//! cualquiera en el Administrador de tareas.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::Puesto;
use super::clave::Clave;
use super::conocidos::Suya;
use super::lista::Suyo;

/// Con una de estas, Claude Code cobra por uso.
const LAS_DE_CLAUDE: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];
/// Lo que lo lleva a otro sitio o le cambia los modelos. Suelto no cobra a nadie.
const A_OTRO_SITIO: [&str; 8] = [
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
];
/// Donde Codex busca la clave. Se la inventa kiri, para no pisar ninguna de la persona.
const LA_DE_CODEX: &str = "KIRI_CLAVE";
/// The room OpenCode leaves every Claude that has more (2.6.7), so that it spends less.
pub const CAP: u64 = 432_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entorno {
    /// Al imprimirlo, tapadas.
    pub claves: Vec<(String, Clave)>,
    pub pon: Vec<(String, String)>,
    pub quita: Vec<&'static str>,
}

impl Entorno {
    pub fn viste(&self, orden: &mut Command) {
        for una in &self.quita {
            orden.env_remove(una);
        }
        orden.envs(self.pon.iter().map(|(nombre, valor)| (nombre, valor)));
        orden.envs(self.claves.iter().map(|(nombre, clave)| (nombre, clave.entera())));
    }
}

/// Si en las variables de Windows de la persona hay algo con ese nombre.
pub fn en_windows(variable: &str) -> bool {
    std::env::var_os(variable).is_some_and(|valor| !valor.is_empty())
}

/// La que Claude Code usaría por su cuenta, si la persona tiene alguna en Windows.
pub fn la_de_windows(hay: impl Fn(&str) -> bool) -> Option<&'static str> {
    // Si están las dos, gana la segunda.
    LAS_DE_CLAUDE.into_iter().rev().find(|una| hay(una))
}

/// Claude Code con el plan de la persona, aunque en Windows haya una clave puesta.
pub fn claude_de_siempre(hay: impl Fn(&str) -> bool) -> Entorno {
    if la_de_windows(&hay).is_none() {
        return Entorno::default();
    }
    // Si esa clave era para otro sitio, sin ella no hay que ir allí: se le mandaría la cuenta de Claude.
    let sobra = if hay(A_OTRO_SITIO[0]) { &A_OTRO_SITIO[..] } else { &[] };
    Entorno { quita: LAS_DE_CLAUDE.iter().chain(sobra).copied().collect(), ..Entorno::default() }
}

/// Claude Code con la clave de un proveedor. `modelo` es con el que se abre.
pub fn claude_con(suya: &Suya, clave: Option<Clave>, modelo: Option<&str>) -> Entorno {
    let mut este = Entorno { quita: LAS_DE_CLAUDE.into_iter().chain(A_OTRO_SITIO).collect(), ..Entorno::default() };
    // Que no gane la que haya en sus ajustes, y que lo que ejecute no pueda leer esta.
    este.pon.push(("CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST".into(), "1".into()));
    if suya.direccion.is_empty() {
        este.claves.extend(clave.map(|clave| (LAS_DE_CLAUDE[0].into(), clave)));
        return este;
    }
    este.pon.push(("ANTHROPIC_BASE_URL".into(), suya.direccion.into()));
    // Claude Code starts the system prompt with a billing line that changes with each chat's first message. Away from
    // Anthropic nobody reads it, and it keeps one chat from finding what another left in the provider's cache.
    este.pon.push(("CLAUDE_CODE_ATTRIBUTION_HEADER".into(), "0".into()));
    // Vacía a propósito: es lo que piden ellos para que no use la de Anthropic.
    este.pon.push((LAS_DE_CLAUDE[0].into(), String::new()));
    // Uno en este ordenador no mira la clave, pero Claude Code no llama a nadie sin una.
    let clave = clave.or_else(|| Clave::nueva("ninguna"));
    este.claves.extend(clave.map(|clave| (LAS_DE_CLAUDE[1].into(), clave)));
    let modelo = modelo.unwrap_or(suya.modelo);
    let rapido = if suya.rapido.is_empty() { modelo } else { suya.rapido };
    if !modelo.is_empty() {
        // Sus agentes y lo pequeño que hace por detrás piden «sonnet» o «haiku», y allí no hay nada que se llame así.
        for cual in ["OPUS", "SONNET", "FABLE", "HAIKU"] {
            let va = if cual == "HAIKU" { rapido } else { modelo };
            este.pon.push((format!("ANTHROPIC_DEFAULT_{cual}_MODEL"), va.into()));
        }
    }
    este
}

/// Codex con la clave de un proveedor: el entorno, y lo que va delante de sus argumentos.
pub fn codex_con(id: &str, suya: &Suya, clave: Option<Clave>) -> (Entorno, Vec<String>) {
    let mut ajustes = vec![
        "model_provider='kiri'".to_string(),
        format!("model_providers.kiri.name='{id}'"),
        format!("model_providers.kiri.base_url='{}'", suya.direccion),
        "model_providers.kiri.wire_api='responses'".into(),
        // Que las órdenes que ejecute no vean ninguna clave.
        "shell_environment_policy.ignore_default_excludes=false".into(),
    ];
    if clave.is_some() {
        ajustes.push(format!("model_providers.kiri.env_key='{LA_DE_CODEX}'"));
    }
    // Codex keeps in each conversation the name of the provider it started with, and will not take it up again without
    // one of that name. Those started when the program was called Lup say "lup".
    let lups: Vec<String> = ajustes.iter().filter_map(|one| Some(format!("model_providers.lup.{}", one.strip_prefix("model_providers.kiri.")?))).collect();
    ajustes.extend(lups);
    let claves = clave.map(|clave| (LA_DE_CODEX.into(), clave)).into_iter().collect();
    (Entorno { claves, ..Entorno::default() }, ajustes.into_iter().flat_map(|uno| ["-c".into(), uno]).collect())
}

/// Donde OpenCode encuentra la clave de los que no conoce.
fn variable_de_uno_a_mano(id: &str) -> String {
    let letra = |letra: char| if letra.is_ascii_alphanumeric() { letra.to_ascii_uppercase() } else { '_' };
    format!("KIRI_CLAVE_{}", id.chars().map(letra).collect::<String>())
}

/// OpenCode con todos los que haya puestos: el modelo de cualquiera se puede elegir a mitad de un hilo. A los de su
/// catálogo los conecta con encontrar su variable; los demás hay que contárselos. `ya_tiene` es lo que la persona le
/// diga por la misma puerta, para no pisárselo.
///
/// `room` is the real room of the models that are to have it whole.
pub fn opencode_con(puestos: Vec<(&Puesto, Option<Clave>)>, ya_tiene: Option<String>, room: Room) -> Entorno {
    let mut este = Entorno::default();
    let mut suyos = BTreeMap::new();
    for (puesto, clave) in puestos {
        let proveedor = &puesto.proveedor;
        if let (Some(variable), false) = (proveedor.variable(), proveedor.es_a_mano()) {
            este.claves.extend(clave.map(|clave| (variable.into(), clave)));
            continue;
        }
        let Some(direccion) = proveedor.direccion() else { continue };
        let escritos = proveedor.modelos.iter().map(|id| (id.clone(), id.clone()));
        let traidos = puesto.modelos.iter().map(|uno: &Suyo| (uno.id.clone(), uno.nombre.clone()));
        // By name, not as they happened to arrive: `serde_json` keeps the order things are put in (GPUI turns that on).
        let by_id: BTreeMap<String, String> = traidos.chain(escritos).collect();
        let modelos: Map<String, Value> = by_id.into_iter().map(|(id, nombre)| (id, json!({"name": nombre}))).collect();
        let mut uno = json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": proveedor.nombre,
            "options": {"baseURL": direccion.entera()},
            "models": modelos,
        });
        if let Some(clave) = clave {
            let variable = variable_de_uno_a_mano(&proveedor.id);
            uno["env"] = json!([variable]);
            este.claves.push((variable, clave));
        }
        suyos.insert(proveedor.id.clone(), uno);
    }
    if !(suyos.is_empty() && room.is_empty())
        && let Some(entero) = junta(ya_tiene, suyos.into_iter().collect(), room)
    {
        este.pon.push(("OPENCODE_CONFIG_CONTENT".into(), entero));
    }
    este
}

/// `None` si lo que ya había no se entiende: mejor quedarse sin los de kiri que tirar lo de la persona.
fn junta(ya_tiene: Option<String>, suyos: Map<String, Value>, room: Room) -> Option<String> {
    let mut entero: Value = match ya_tiene.filter(|dice| !dice.trim().is_empty()) {
        Some(dice) => serde_json::from_str(&dice).ok()?,
        None => json!({}),
    };
    let sitio = entero.as_object_mut()?.entry("provider").or_insert_with(|| json!({}));
    let sitio = sitio.as_object_mut()?;
    sitio.extend(suyos);
    // Only that is added to what there is of each model, and a limit of the person's stays.
    for ((provider, model), limit) in room {
        let mut place = Some(&mut *sitio);
        for step in [provider.as_str(), "models", model.as_str()] {
            place = place.and_then(|place| place.entry(step).or_insert_with(|| json!({})).as_object_mut());
        }
        if let Some(place) = place {
            place.entry("limit").or_insert(limit);
        }
    }
    Some(entero.to_string())
}

/// By provider and model, what OpenCode's catalogue says it holds.
pub type Room = BTreeMap<(String, String), Value>;

/// Where OpenCode keeps the catalogue it has downloaded.
pub fn catalogue() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let cache = set("XDG_CACHE_HOME").or_else(|| Some(set("USERPROFILE")?.join(".cache")))?;
    Some(cache.join("opencode").join("models.json"))
}

/// The real room of every Claude of those providers that OpenCode cuts. Without a catalogue, or with one that is not
/// understood, none: it stays as OpenCode has it.
pub fn whole_room(catalogue: &Path, providers: &[&str]) -> Room {
    #[derive(Deserialize)]
    struct Provider {
        #[serde(default)]
        models: HashMap<String, Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        family: Option<String>,
        #[serde(default)]
        limit: Value,
    }
    let read = std::fs::read(catalogue).ok();
    let Some(mut all) = read.and_then(|read| serde_json::from_slice::<HashMap<String, Provider>>(&read).ok()) else {
        return Room::new();
    };
    let cut = |model: &Model| {
        let claude = model.family.as_deref().is_some_and(|family| family.starts_with("claude"));
        claude && model.limit["context"].as_u64().is_some_and(|room| room > CAP)
    };
    let theirs = providers.iter().filter_map(|id| Some((*id, all.remove(*id)?.models)));
    let models = theirs.flat_map(|(id, models)| models.into_iter().map(move |(model, about)| ((id.to_string(), model), about)));
    models.filter(|(_, about)| cut(about)).map(|(which, about)| (which, about.limit)).collect()
}

#[cfg(test)]
mod pruebas {
    use std::sync::Arc;

    use super::*;
    use crate::claves::conocidos::conocido;
    use crate::claves::direccion::Direccion;
    use crate::claves::proveedor::Proveedor;

    fn clave() -> Option<Clave> {
        Clave::nueva("inventada-0000")
    }

    fn pone<'a>(este: &'a Entorno, cual: &str) -> Option<&'a str> {
        let claves = este.claves.iter().map(|(nombre, clave)| (nombre, clave.entera()));
        este.pon.iter().map(|(nombre, valor)| (nombre, valor.as_str())).chain(claves).find(|(nombre, _)| *nombre == cual).map(|(_, v)| v)
    }

    #[test]
    fn con_la_suscripcion_no_se_cuela_una_clave_de_windows() {
        assert_eq!(claude_de_siempre(|_| false), Entorno::default());
        let quita = claude_de_siempre(|una| una == "ANTHROPIC_API_KEY").quita;
        assert_eq!(quita, ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]);
        // Con la dirección de otro también puesta, sin quitarla se le mandaría la cuenta de Claude.
        let quita = claude_de_siempre(|una| matches!(una, "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_BASE_URL")).quita;
        assert!(quita.contains(&"ANTHROPIC_BASE_URL") && quita.contains(&"ANTHROPIC_MODEL"));
        // Una dirección sola es cosa suya.
        assert_eq!(claude_de_siempre(|una| una == "ANTHROPIC_BASE_URL"), Entorno::default());
        assert_eq!(la_de_windows(|_| true), Some("ANTHROPIC_AUTH_TOKEN"));
    }

    #[test]
    fn claude_con_la_clave_de_otro_va_a_su_sitio_y_con_sus_modelos() {
        let suya = conocido("deepseek").unwrap().claude.unwrap();
        let este = claude_con(&suya, clave(), None);
        assert_eq!(pone(&este, "ANTHROPIC_BASE_URL"), Some("https://api.deepseek.com/anthropic"));
        assert_eq!((pone(&este, "ANTHROPIC_AUTH_TOKEN"), pone(&este, "ANTHROPIC_API_KEY")), (Some("inventada-0000"), Some("")));
        assert_eq!(pone(&este, "ANTHROPIC_DEFAULT_SONNET_MODEL"), Some("deepseek-flash[1m]"));
        assert_eq!(pone(&este, "ANTHROPIC_DEFAULT_HAIKU_MODEL"), Some("deepseek-flash"));
        assert_eq!(pone(&claude_con(&suya, clave(), Some("deepseek-pro")), "ANTHROPIC_DEFAULT_OPUS_MODEL"), Some("deepseek-pro"));
        // Lo que tuviera la persona para otro sitio no va a este.
        assert!(este.quita.contains(&"ANTHROPIC_CUSTOM_HEADERS"));
        // Sin esto, una clave en los ajustes de Claude ganaría a esta.
        assert_eq!(pone(&este, "CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST"), Some("1"));
    }

    #[test]
    fn claude_con_la_de_anthropic_se_queda_donde_estaba() {
        let este = claude_con(&conocido("anthropic").unwrap().claude.unwrap(), clave(), Some("opus"));
        assert_eq!(pone(&este, "ANTHROPIC_API_KEY"), Some("inventada-0000"));
        assert_eq!((pone(&este, "ANTHROPIC_BASE_URL"), pone(&este, "ANTHROPIC_AUTH_TOKEN")), (None, None));
        assert!(este.quita.contains(&"ANTHROPIC_BASE_URL"));
    }

    #[test]
    fn the_attribution_line_is_left_out_only_at_somebody_elses_address() {
        const HEADER: &str = "CLAUDE_CODE_ATTRIBUTION_HEADER";
        for id in ["deepseek", "openrouter", "ollama"] {
            let suya = conocido(id).unwrap().claude.unwrap();
            assert_eq!(pone(&claude_con(&suya, clave(), None), HEADER), Some("0"), "{id}");
        }
        // With the person's own account, or their Anthropic key, nothing changes.
        let anthropic = conocido("anthropic").unwrap().claude.unwrap();
        assert_eq!(pone(&claude_con(&anthropic, clave(), None), HEADER), None);
        for has_key in [false, true] {
            let own = claude_de_siempre(|_| has_key);
            assert!(own.pon.is_empty() && !own.quita.contains(&HEADER));
        }
    }

    /// What goes before the first message has to be the same bytes every time, or the provider reads it all again.
    #[test]
    fn what_a_program_is_sent_comes_out_in_the_same_order_every_time() {
        let typed = |name: &str| Proveedor::a_mano(name, &Direccion::de("http://127.0.0.1:9000/v1").unwrap(), vec![]);
        let one = |id: &str, models: &[&str]| Puesto {
            proveedor: conocido(id).map_or_else(|| typed(id), Into::into),
            tapada: None,
            modelos: Arc::new(models.iter().map(|model| Suyo::llamado(model)).collect()),
        };
        let (a, b) = (one("ollama", &["one", "two"]), one("Mine", &["three"]));
        let (a_again, b_again) = (one("ollama", &["two", "one"]), one("Mine", &["three"]));
        let told = |list| opencode_con(list, None, Room::new()).pon;
        assert_eq!(told(vec![(&a, None), (&b, None)]), told(vec![(&b_again, None), (&a_again, None)]));
        let suya = conocido("deepseek").unwrap().claude.unwrap();
        assert_eq!(claude_con(&suya, clave(), None), claude_con(&suya, clave(), None));
    }

    #[test]
    fn la_clave_no_va_en_los_argumentos_de_codex() {
        let suya = conocido("openrouter").unwrap().codex.unwrap();
        let (este, delante) = codex_con("openrouter", &suya, clave());
        assert_eq!(pone(&este, "KIRI_CLAVE"), Some("inventada-0000"));
        let dicho = delante.join(" ");
        assert!(dicho.contains("model_providers.kiri.base_url='https://openrouter.ai/api/v1'"), "{dicho}");
        assert!(dicho.contains("env_key='KIRI_CLAVE'") && !dicho.contains("inventada"), "{dicho}");
        // A conversation started in Lup names its provider "lup": it is there under that name too, and is not the chosen one.
        for also in ["model_providers.lup.name=", "model_providers.lup.base_url='https://openrouter.ai/api/v1'",
            "model_providers.lup.wire_api='responses'", "model_providers.lup.env_key='KIRI_CLAVE'", "model_provider='kiri'"] {
            assert!(dicho.contains(also), "{also}: {dicho}");
        }
        // A lo de casa no hace falta decirle dónde está.
        assert!(!codex_con("ollama", &suya, None).1.join(" ").contains("env_key"));
    }

    #[test]
    fn a_opencode_le_llegan_todos_y_los_de_a_mano_explicados() {
        let a_mano = Proveedor::a_mano("Mi casa", &Direccion::de("http://127.0.0.1:9000/v1").unwrap(), vec!["pan".into()]);
        let ollama = Puesto { proveedor: conocido("ollama").unwrap().into(), tapada: None, modelos: Arc::new(vec![Suyo::llamado("gemma")]) };
        let dice = opencode_con(vec![(&ollama, None)], None, Room::new());
        let dice: Value = serde_json::from_str(pone(&dice, "OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
        // Lo de casa no lleva variable, y su catálogo no lo conoce.
        assert_eq!(dice["provider"]["ollama"]["options"]["baseURL"], "http://127.0.0.1:11434/v1");
        assert_eq!(dice["provider"]["ollama"]["models"], json!({"gemma": {"name": "gemma"}}));

        let puesto = |proveedor| Puesto { proveedor, tapada: None, modelos: Arc::new(vec![Suyo::llamado("hogaza")]) };
        let (uno, otro) = (puesto(conocido("groq").unwrap().into()), puesto(a_mano));
        let ya_tenia = Some(r#"{"model":"groq/x","provider":{"suyo":{}}}"#.to_string());
        let este = opencode_con(vec![(&uno, clave()), (&otro, clave())], ya_tenia, Room::new());
        assert_eq!((pone(&este, "GROQ_API_KEY"), pone(&este, "KIRI_CLAVE_MIO_MI_CASA")), (Some("inventada-0000"), Some("inventada-0000")));
        let dice = pone(&este, "OPENCODE_CONFIG_CONTENT").unwrap();
        assert!(!dice.contains("inventada"), "la clave no va ahí escrita: {dice}");
        let dice: Value = serde_json::from_str(dice).unwrap();
        assert_eq!((&dice["model"], &dice["provider"]["suyo"]), (&json!("groq/x"), &json!({})), "lo que ya tenía sigue");
        let suyo = &dice["provider"]["mio-mi-casa"];
        assert_eq!(suyo["options"]["baseURL"], "http://127.0.0.1:9000/v1");
        assert_eq!(suyo["models"], json!({"hogaza": {"name": "hogaza"}, "pan": {"name": "pan"}}));
        assert_eq!(suyo["env"], json!(["KIRI_CLAVE_MIO_MI_CASA"]));
        // Si lo que tenía no se entiende, no se toca.
        assert!(opencode_con(vec![(&otro, None)], Some("{no".into()), Room::new()).pon.is_empty());
        assert_eq!(opencode_con(vec![(&uno, clave())], None, Room::new()).pon, []);
    }

    #[test]
    fn claude_gets_its_whole_room_in_opencode_without_losing_what_the_person_has_set() {
        let folder = crate::repo::pruebas::Carpeta::nueva("whole-room");
        let file = folder.join("models.json");
        let claude = |room: u64| json!({"family": "claude-opus", "limit": {"context": room, "output": 128_000}});
        let catalogue = json!({
            "anthropic": {"models": {"big": claude(1_000_000), "set": claude(1_000_000), "small": claude(200_000)}},
            "openai": {"models": {"other": {"family": "gpt", "limit": {"context": 1_000_000}}, "bare": {}}},
            "elsewhere": {"models": {"big": claude(1_000_000)}},
        });
        std::fs::write(&file, catalogue.to_string()).unwrap();
        // Only the providers there are, only Claude, and only what OpenCode cuts.
        let room = whole_room(&file, &["anthropic", "openai", "unknown"]);
        assert_eq!(room.keys().map(|(_, model)| model.as_str()).collect::<Vec<_>>(), ["big", "set"]);
        let mine = r#"{"provider":{"anthropic":{"options":{"timeout":9},"models":{"set":{"name":"Mine","limit":{"context":600000}}}}}}"#;
        let told = opencode_con(vec![], Some(mine.into()), room.clone());
        let told: Value = serde_json::from_str(pone(&told, "OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
        let anthropic = &told["provider"]["anthropic"];
        assert_eq!(anthropic["models"]["big"], json!({"limit": {"context": 1_000_000, "output": 128_000}}));
        assert_eq!(anthropic["models"]["set"], json!({"name": "Mine", "limit": {"context": 600_000}}));
        assert_eq!(anthropic["options"]["timeout"], 9);
        // What is not understood is left alone, and without a catalogue nothing is said.
        let odd = opencode_con(vec![], Some(r#"{"provider":{"anthropic":7}}"#.into()), room);
        assert_eq!(pone(&odd, "OPENCODE_CONFIG_CONTENT"), Some(r#"{"provider":{"anthropic":7}}"#));
        std::fs::write(&file, "not json").unwrap();
        assert!(whole_room(&file, &["anthropic"]).is_empty() && whole_room(&folder.join("none"), &["anthropic"]).is_empty());
        assert_eq!(opencode_con(vec![], None, Room::new()).pon, []);
    }

    #[test]
    fn al_imprimirlo_no_se_lee_ninguna_clave() {
        let este = claude_con(&conocido("groq").and(conocido("zai")).unwrap().claude.unwrap(), clave(), None);
        assert!(!format!("{este:?}").contains("inventada"), "{este:?}");
    }

    #[test]
    fn viste_a_un_programa_de_verdad() {
        let este = Entorno {
            claves: vec![("KIRI_UNA".into(), clave().unwrap())],
            pon: vec![("KIRI_OTRA".into(), "si".into())],
            quita: vec!["PATHEXT"],
        };
        let mut orden = crate::motor::orden_sin_ventana("cmd".as_ref());
        este.viste(orden.args(["/c", "echo %KIRI_UNA% %KIRI_OTRA% %PATHEXT%"]));
        let dicho = String::from_utf8_lossy(&orden.output().unwrap().stdout).trim().to_string();
        assert!(dicho.starts_with("inventada-0000 si"), "{dicho}");
        assert_eq!(std::env::var_os("KIRI_UNA"), None, "lo de kiri no cambia, y sus terminales tampoco la ven");
    }
}
