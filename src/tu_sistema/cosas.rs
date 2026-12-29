//! Lo que se les enseña a hacer a las IA: habilidades, órdenes, agentes, ganchos y scripts. Qué hay, qué hace cada uno
//! y cómo se empieza uno nuevo en el sitio que toca a cada IA.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use rust_i18n::t;

use super::escribe::{self, Pega};
use super::json::{self, Nodo};
use super::variables::parece_clave;
use super::{Donde, Sitios, toml};
use crate::ias::Ia;
use crate::motor::en_llano;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Clase {
    Habilidad,
    Orden,
    Agente,
    Gancho,
    Script,
}

impl Clase {
    pub const TODAS: [Clase; 5] = [Clase::Habilidad, Clase::Orden, Clase::Agente, Clase::Gancho, Clase::Script];

    pub fn varias(self) -> Cow<'static, str> {
        match self {
            Clase::Habilidad => t!("skills.many_skill"),
            Clase::Orden => t!("skills.many_command"),
            Clase::Agente => t!("skills.many_agent"),
            Clase::Gancho => t!("skills.many_hook"),
            Clase::Script => t!("skills.many_script"),
        }
    }

    /// Qué es, para quien no lo haya usado nunca.
    pub fn que_es(self) -> Cow<'static, str> {
        match self {
            Clase::Habilidad => t!("skills.what_skill"),
            Clase::Orden => t!("skills.what_command"),
            Clase::Agente => t!("skills.what_agent"),
            Clase::Gancho => t!("skills.what_hook"),
            Clase::Script => t!("skills.what_script"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cosa {
    pub clase: Clase,
    pub nombre: String,
    pub frase: String,
    pub ruta: PathBuf,
    /// Las que la leen.
    pub de: Vec<Ia>,
    /// What a skill does beyond being read.
    pub marks: Marks,
}

/// What Claude does with a skill that other AIs read as plain text. Worked out from the file: nothing is run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    /// `context: fork`.
    pub apart: bool,
    /// A command whose output goes into it before it is read.
    pub runs_first: bool,
    /// Only with these files.
    pub paths: Vec<String>,
}

impl Marks {
    pub fn any(&self) -> bool {
        self.apart || self.runs_first || !self.paths.is_empty()
    }

    fn of(text: &str) -> Self {
        let apart = header(text).is_some_and(|head| head.lines().any(|line| {
            line.split_once(':').is_some_and(|(key, value)| key == "context" && value.trim() == "fork")
        }));
        let runs_first = text.lines().any(|line| {
            let inline = line.match_indices("!`").any(|(at, _)| {
                let spaced = line[..at].chars().next_back().is_none_or(char::is_whitespace);
                spaced && line[at + 2..].find('`').is_some_and(|end| end > 0)
            });
            inline || line.trim_start().starts_with("```!")
        });
        Self { apart, runs_first, paths: paths(text) }
    }
}

/// What goes between the two `---` a file may start with.
fn header(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches('\u{feff}').strip_prefix("---")?;
    rest.split_once("\n---").map(|(head, _)| head)
}

/// Its `paths:`, on one line or as a list.
pub(super) fn paths(text: &str) -> Vec<String> {
    let Some(head) = header(text) else { return vec![] };
    let mut lines = head.lines().skip_while(|line| !line.starts_with("paths:"));
    let Some(first) = lines.next().and_then(|line| line.strip_prefix("paths:")) else { return vec![] };
    let clean = |one: &str| one.trim().trim_matches(['"', '\'']).to_string();
    let first = first.trim().trim_start_matches('[').trim_end_matches(']');
    let all: Vec<String> = if first.is_empty() {
        let listed = lines.map(str::trim).take_while(|line| line.starts_with('-'));
        listed.map(|line| clean(&line[1..])).collect()
    } else {
        // A comma between braces is part of one pattern.
        let mut depth = 0;
        let cut = |letter: char| {
            depth += i32::from(letter == '{') - i32::from(letter == '}');
            letter == ',' && depth == 0
        };
        clean(first).split(cut).map(clean).collect()
    };
    all.into_iter().filter(|one| !one.is_empty()).collect()
}

/// Una carpeta donde se buscan, con las IA que miran ahí.
type Carpeta = (PathBuf, &'static [Ia]);

/// Dónde busca cada IA lo de esa clase. De las que miran varias, la primera en la que sale es donde se le crea.
fn carpetas(clase: Clase, donde: Donde, sitios: &Sitios) -> Vec<Carpeta> {
    use Ia::*;
    let (casa, claude, gemini) = (&sitios.casa, &sitios.claude, &sitios.gemini);
    let en = |ruta: &str| sitios.proyecto.join(ruta);
    match (clase, donde) {
        (Clase::Habilidad, Donde::ParaTodo) => vec![
            (claude.join("skills"), &[Claude, OpenCode, Grok]),
            (casa.join(".agents/skills"), &[Codex, OpenCode, Copilot, Antigravity, Gemini]),
            (sitios.copilot.join("skills"), &[Copilot]),
            (gemini.join("config/skills"), &[Antigravity]),
            (gemini.join("skills"), &[Gemini, Antigravity]),
            (sitios.opencode.join("skills"), &[OpenCode]),
            (sitios.grok.join("skills"), &[Grok]),
        ],
        (Clase::Habilidad, Donde::Proyecto) => vec![
            (en(".claude/skills"), &[Claude, OpenCode, Copilot, Grok]),
            (en(".agents/skills"), &[Codex, OpenCode, Copilot, Antigravity, Gemini, Grok]),
            (en(".github/skills"), &[Copilot]),
            (en(".gemini/skills"), &[Gemini]),
            (en(".opencode/skills"), &[OpenCode]),
            (en(".grok/skills"), &[Grok]),
        ],
        (Clase::Orden, Donde::ParaTodo) => vec![
            (claude.join("commands"), &[Claude, Grok]),
            (sitios.opencode.join("commands"), &[OpenCode]),
            (gemini.join("commands"), &[Gemini]),
            (sitios.grok.join("commands"), &[Grok]),
            (sitios.codex.join("prompts"), &[Codex]),
        ],
        (Clase::Orden, Donde::Proyecto) => vec![
            (en(".claude/commands"), &[Claude, Copilot, Grok]),
            (en(".opencode/commands"), &[OpenCode]),
            (en(".gemini/commands"), &[Gemini]),
            (en(".grok/commands"), &[Grok]),
        ],
        (Clase::Agente, Donde::ParaTodo) => vec![
            (claude.join("agents"), &[Claude]),
            (sitios.codex.join("agents"), &[Codex]),
            (sitios.opencode.join("agents"), &[OpenCode]),
            (sitios.copilot.join("agents"), &[Copilot]),
            (gemini.join("agents"), &[Gemini]),
            (gemini.join("config/agents"), &[Antigravity]),
            (sitios.grok.join("agents"), &[Grok]),
        ],
        (Clase::Agente, Donde::Proyecto) => vec![
            (en(".claude/agents"), &[Claude, Copilot]),
            (en(".codex/agents"), &[Codex]),
            (en(".opencode/agents"), &[OpenCode]),
            (en(".github/agents"), &[Copilot]),
            (en(".gemini/agents"), &[Gemini]),
            (en(".agents/agents"), &[Antigravity]),
            (en(".grok/agents"), &[Grok]),
        ],
        (Clase::Gancho, Donde::ParaTodo) => vec![(claude.join("hooks"), &[Claude])],
        (Clase::Gancho, Donde::Proyecto) => vec![(en(".claude/hooks"), &[Claude])],
        (Clase::Script, Donde::ParaTodo) => vec![(casa.join("scripts"), &[])],
        (Clase::Script, Donde::Proyecto) => {
            ["scripts", "herramientas", "tools", "bin"].map(|una| (en(una), [].as_slice())).to_vec()
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Qué hay

const TOPE: usize = 300;

/// Lo que dice de sí misma: su descripción o, si no la tiene, su primera línea con algo.
fn se_presenta(texto: &str) -> String {
    let texto = texto.trim_start_matches('\u{feff}');
    let Some(cabecera) = texto.strip_prefix("---").and_then(|resto| resto.split_once("\n---")) else {
        return primera_linea(texto);
    };
    descripcion(cabecera.0)
        .unwrap_or_else(|| primera_linea(cabecera.1.split_once('\n').map_or("", |(_, cuerpo)| cuerpo)))
}

/// El `description:` de una cabecera, en una línea o en varias.
fn descripcion(cabecera: &str) -> Option<String> {
    let mut lineas = cabecera.lines().skip_while(|linea| !linea.starts_with("description:"));
    let dicha = lineas.next()?.strip_prefix("description:")?.trim();
    let entera = if dicha.is_empty() || dicha.starts_with(['>', '|']) {
        let suyas = lineas.take_while(|linea| linea.starts_with([' ', '\t']) || linea.trim().is_empty());
        suyas.map(str::trim).collect::<Vec<_>>().join(" ")
    } else {
        dicha.trim_matches(['"', '\'']).to_string()
    };
    Some(entera.trim().to_string()).filter(|dicha| !dicha.is_empty())
}

fn primera_linea(texto: &str) -> String {
    let limpia = |linea: &str| linea.trim().trim_start_matches(['#', '-', '*', '>', ' ']).trim().to_string();
    texto.lines().map(limpia).find(|linea| !linea.is_empty()).unwrap_or_default()
}

/// De un script, el comentario con el que empieza. Sin él, nada: una línea de código no explica qué hace.
fn comentario(texto: &str) -> String {
    let mut lineas = texto.trim_start_matches('\u{feff}').lines().map(str::trim);
    lineas
        .by_ref()
        .take(12)
        .filter(|linea| !linea.starts_with("#!") && !linea.to_lowercase().starts_with("@echo off"))
        .filter_map(|linea| {
            ["#", "//", "/*", "*", "--", "\"\"\"", "::", "<#", "REM ", "rem "]
                .iter()
                .find_map(|uno| linea.strip_prefix(uno))
        })
        .map(|dicho| dicho.trim_matches(['#', '/', '*', '-', '"', '!', '>', ' ']).to_string())
        .find(|dicho| dicho.chars().filter(|letra| letra.is_alphabetic()).count() > 3 && !dicho.starts_with("requires"))
        .unwrap_or_default()
}

fn acaba_en(ruta: &Path, fines: &[&str]) -> bool {
    ruta.extension().and_then(|fin| fin.to_str()).is_some_and(|fin| fines.contains(&fin.to_lowercase().as_str()))
}

const DE_SCRIPT: [&str; 13] = ["ps1", "sh", "cmd", "bat", "py", "js", "mjs", "cjs", "ts", "rb", "php", "lua", "pl"];

/// Los archivos de una carpeta, entrando en las de dentro.
pub(super) fn dentro_de(carpeta: &Path, hondo: usize, hay: &mut Vec<PathBuf>) {
    for uno in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        let ruta = uno.path();
        let nombre = uno.file_name();
        if hay.len() >= TOPE || nombre.to_string_lossy().starts_with('.') || nombre == "node_modules" {
            continue;
        }
        match ruta.is_dir() {
            true if hondo > 0 => dentro_de(&ruta, hondo - 1, hay),
            true => {}
            false => hay.push(ruta),
        }
    }
}

/// El nombre con el que se la llama, si ese archivo es una de esa clase.
fn se_llama(clase: Clase, carpeta: &Path, ruta: &Path) -> Option<String> {
    let desde = ruta.strip_prefix(carpeta).ok()?.to_string_lossy().replace('\\', "/");
    let sin_fin = |fin: &str| desde.strip_suffix(fin).map(String::from);
    match clase {
        Clase::Habilidad => sin_fin("/SKILL.md").or_else(|| sin_fin("/skill.md")),
        Clase::Orden => sin_fin(".md").or_else(|| sin_fin(".toml")),
        Clase::Agente => sin_fin("/agent.md")
            .or_else(|| sin_fin(".agent.md"))
            .or_else(|| sin_fin(".md"))
            .or_else(|| sin_fin(".toml")),
        Clase::Gancho | Clase::Script => acaba_en(ruta, &DE_SCRIPT).then_some(desde),
    }
}

fn lo_que_dice(clase: Clase, nombre: &str, ruta: &Path) -> String {
    // Con las primeras letras basta, y así una carpeta con cosas enormes no se nota.
    let texto = principio(ruta).unwrap_or_default();
    let suya = match clase {
        Clase::Gancho | Clase::Script => return comentario(&texto),
        _ if acaba_en(ruta, &["toml"]) => {
            let todo = toml::lee(&texto).ok();
            todo.and_then(|todo| todo.texto_en(&["description"]).map(String::from)).unwrap_or_default()
        }
        _ => se_presenta(&texto),
    };
    // Those that are known are said in the words of the language in use.
    let conocida = match clase {
        Clase::Habilidad => en_llano::habilidad(nombre, &suya, &crate::i18n::current()),
        Clase::Agente => en_llano::ayudante(nombre, &suya, &crate::i18n::current()),
        _ => None,
    };
    conocida.unwrap_or(suya)
}

fn principio(ruta: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut bruto = vec![];
    std::fs::File::open(ruta).ok()?.take(64_000).read_to_end(&mut bruto).ok()?;
    Some(String::from_utf8_lossy(&bruto).into_owned())
}

/// Lo que hay de esa clase para esas IA. Los scripts son de la persona, y salen siempre.
pub fn mira(clase: Clase, ias: &[Ia], donde: Donde, sitios: &Sitios) -> Vec<Cosa> {
    let mut hay: Vec<Cosa> = vec![];
    for (carpeta, suyas) in carpetas(clase, donde, sitios) {
        let de: Vec<Ia> = ias.iter().copied().filter(|ia| suyas.contains(ia)).collect();
        if de.is_empty() && clase != Clase::Script {
            continue;
        }
        let mut rutas = vec![];
        dentro_de(&carpeta, if clase == Clase::Script { 0 } else { 3 }, &mut rutas);
        rutas.sort();
        hay.extend(rutas.into_iter().filter_map(|ruta| {
            let nombre = se_llama(clase, &carpeta, &ruta)?;
            // The marks are Claude's: where it does not read, they say nothing.
            let marked = clase == Clase::Habilidad && de.contains(&Ia::Claude);
            let marks = marked.then(|| Marks::of(&principio(&ruta).unwrap_or_default())).unwrap_or_default();
            Some(Cosa { clase, frase: lo_que_dice(clase, &nombre, &ruta), nombre, ruta, de: de.clone(), marks })
        }));
    }
    if clase == Clase::Gancho {
        // Los que ya están puestos salen una vez: si lanzan un script de aquí, con lo que dice él.
        let mut puestos = ganchos_puestos(ias, donde, sitios);
        for (cosa, orden) in &mut puestos {
            if let Some(suyo) = hay.iter().find(|una| orden.contains(&crate::piezas::nombre_de(&una.ruta))) {
                let (what, path) = (con_punto(&suyo.frase), sitios.en_corto(&cosa.ruta));
                cosa.frase = t!("skills.placed_in", what = what, path = path).trim().into();
                cosa.ruta = suyo.ruta.clone();
            }
        }
        hay.retain(|una| !puestos.iter().any(|(_, orden)| orden.contains(&crate::piezas::nombre_de(&una.ruta))));
        hay.iter_mut().for_each(|una| una.frase = t!("skills.not_placed", what = una.frase).trim().into());
        hay.splice(0..0, puestos.into_iter().map(|(cosa, _)| cosa));
    }
    hay
}

fn con_punto(frase: &str) -> String {
    let acabada = frase.is_empty() || frase.ends_with(['.', '!', '?', '…']);
    if acabada { frase.into() } else { format!("{frase}.") }
}

fn cuando_salta(momento: &str) -> String {
    match momento {
        "PreToolUse" => t!("skills.before_tool"),
        "PostToolUse" => t!("skills.after_tool"),
        "PostToolUseFailure" => t!("skills.tool_failed"),
        "UserPromptSubmit" => t!("skills.prompt_sent"),
        "SessionStart" => t!("skills.session_start"),
        "SessionEnd" => t!("skills.session_end"),
        "Stop" => t!("skills.stop"),
        "SubagentStart" => t!("skills.helper_start"),
        "SubagentStop" => t!("skills.helper_stop"),
        "Notification" => t!("skills.notification"),
        "PreCompact" => t!("skills.before_compact"),
        "PostCompact" => t!("skills.after_compact"),
        "PermissionRequest" => t!("skills.permission"),
        otro => otro.into(),
    }
    .into_owned()
}

/// Los que están puestos de verdad en los ajustes de Claude, con su orden entera.
fn ganchos_puestos(ias: &[Ia], donde: Donde, sitios: &Sitios) -> Vec<(Cosa, String)> {
    if !ias.contains(&Ia::Claude) {
        return vec![];
    }
    let archivos = match donde {
        Donde::ParaTodo => vec![sitios.claude.join("settings.json")],
        Donde::Proyecto => {
            ["settings.json", "settings.local.json"].map(|uno| sitios.proyecto.join(".claude").join(uno)).to_vec()
        }
    };
    let mut hay = vec![];
    for ruta in archivos {
        let Some(todo) = escribe::lee(&ruta).ok().flatten().and_then(|texto| json::lee(&texto).ok()) else { continue };
        for momento in todo.en(&["hooks"]).map(Nodo::miembros).unwrap_or_default() {
            for grupo in momento.valor.lista() {
                let con = grupo.texto_en("matcher").filter(|con| !con.is_empty() && *con != "*");
                for suyo in grupo.en(&["hooks"]).map(Nodo::lista).unwrap_or_default() {
                    let lanza =
                        ["command", "prompt", "url"].iter().find_map(|clave| suyo.texto_en(clave)).unwrap_or_default();
                    let detras = suyo.en(&["args"]).map(Nodo::lista).unwrap_or_default();
                    let orden = std::iter::once(lanza)
                        .chain(detras.iter().filter_map(Nodo::texto))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let a_la_vista = |palabra| if parece_clave(palabra) { "…" } else { palabra };
                    let frase = orden.split(' ').map(a_la_vista).collect::<Vec<_>>().join(" ");
                    let cuando = cuando_salta(&momento.clave);
                    let nombre =
                        con.map_or_else(|| cuando.clone(), |con| format!("{cuando} ({})", con.replace('|', ", ")));
                    let cosa = Cosa { clase: Clase::Gancho, nombre, frase, ruta: ruta.clone(), de: vec![Ia::Claude], marks: Marks::default() };
                    hay.push((cosa, orden));
                }
            }
        }
    }
    hay
}

/// El archivo donde pone sus ganchos cada una de las demás, si ya tiene.
pub fn ganchos_de_otras(ias: &[Ia], donde: Donde, sitios: &Sitios) -> Vec<(Ia, PathBuf)> {
    let en = |ruta: &str| sitios.proyecto.join(ruta);
    let suyo = |ia: Ia| match (ia, donde) {
        (Ia::Codex, Donde::ParaTodo) => Some(sitios.codex.join("hooks.json")),
        (Ia::Codex, Donde::Proyecto) => Some(en(".codex/hooks.json")),
        (Ia::Antigravity, Donde::ParaTodo) => Some(sitios.gemini.join("config/hooks.json")),
        (Ia::Antigravity, Donde::Proyecto) => Some(en(".agents/hooks.json")),
        _ => None,
    };
    ias.iter().filter_map(|ia| Some((*ia, suyo(*ia).filter(|ruta| ruta.is_file())?))).collect()
}

// ---------------------------------------------------------------------------------------------
// Uno nuevo

/// Las que pueden tener una de esa clase. Codex y Antigravity no tienen órdenes: para eso usan habilidades.
pub fn quien_puede(clase: Clase, ias: &[Ia]) -> Vec<Ia> {
    let puede = |ia: &Ia| match clase {
        Clase::Habilidad | Clase::Agente => ia.conversa(),
        Clase::Orden => matches!(ia, Ia::Claude | Ia::OpenCode | Ia::Gemini | Ia::Grok),
        Clase::Gancho => *ia == Ia::Claude,
        Clase::Script => false,
    };
    ias.iter().copied().filter(puede).collect()
}

/// De lo que ha escrito la persona, un nombre que vale para todas: «Buscar clientes» es «buscar-clientes».
pub fn nombre_limpio(escrito: &str) -> String {
    let sin_tilde = |letra: char| match letra {
        'á' | 'à' | 'ä' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        normal if normal.is_ascii_alphanumeric() => normal,
        _ => '-',
    };
    let bruto: String = escrito.to_lowercase().chars().map(sin_tilde).collect();
    let limpio = bruto.split('-').filter(|parte| !parte.is_empty()).collect::<Vec<_>>().join("-");
    limpio.chars().take(60).collect::<String>().trim_end_matches('-').to_string()
}

/// Dónde va uno nuevo de esa clase. Sin IA es un script, que va a la carpeta que ya haya.
pub fn sitio(clase: Clase, ia: Option<Ia>, donde: Donde, sitios: &Sitios, nombre: &str) -> Option<PathBuf> {
    let todas = carpetas(clase, donde, sitios);
    let carpeta = match ia {
        Some(ia) => todas.into_iter().find(|(_, suyas)| suyas.contains(&ia))?.0,
        None => todas.iter().find(|(carpeta, _)| carpeta.is_dir()).or(todas.first())?.0.clone(),
    };
    Some(match (clase, ia) {
        (Clase::Habilidad, _) => carpeta.join(nombre).join("SKILL.md"),
        (Clase::Orden, Some(Ia::Gemini)) | (Clase::Agente, Some(Ia::Codex)) => carpeta.join(format!("{nombre}.toml")),
        // Copilot los busca en «.claude/agents» también, pero los suyos acaban de otra manera.
        (Clase::Agente, Some(Ia::Copilot)) => {
            let suya = if donde == Donde::Proyecto { sitios.proyecto.join(".github/agents") } else { carpeta };
            suya.join(format!("{nombre}.agent.md"))
        }
        (Clase::Orden | Clase::Agente, _) => carpeta.join(format!("{nombre}.md")),
        (Clase::Gancho | Clase::Script, _) => carpeta.join(format!("{nombre}.ps1")),
    })
}

pub fn plantilla(clase: Clase, ia: Option<Ia>, nombre: &str) -> String {
    match (clase, ia) {
        (Clase::Habilidad, _) => format!(
            "---\nname: {nombre}\ndescription: What it does and when to use it, in the words you would say. This is how the AI decides whether it needs it.\n---\n\n\
             # {nombre}\n\n1. First look at:\n2. Do:\n3. Check:\n\n## What not to do\n\n- \n"
        ),
        (Clase::Orden, Some(Ia::Gemini)) => {
            "description = \"What it does, in one sentence\"\n\nprompt = \"\"\"\nDo this with {{args}}:\n\n1. \n2. \n\"\"\"\n".into()
        }
        (Clase::Orden, _) => {
            "---\ndescription: What it does, in one sentence\n---\n\nDo this with $ARGUMENTS:\n\n1. \n2. \n".into()
        }
        (Clase::Agente, Some(Ia::Codex)) => format!(
            "name = \"{nombre}\"\ndescription = \"When to hand it work\"\n\ndeveloper_instructions = \"\"\"\n{}\"\"\"\n",
            DE_UN_AGENTE
        ),
        (Clase::Agente, Some(Ia::OpenCode)) => {
            format!("---\ndescription: When to hand it work\nmode: subagent\n---\n\n{DE_UN_AGENTE}")
        }
        (Clase::Agente, _) => format!("---\nname: {nombre}\ndescription: When to hand it work\n---\n\n{DE_UN_AGENTE}"),
        (Clase::Gancho, _) => GANCHO.into(),
        (Clase::Script, _) => "# What it does, in one sentence\n\nparam(\n    [string]$What = \"\"\n)\n\n$ErrorActionPreference = \"Stop\"\n\nWrite-Output \"Hello: $What\"\n".into(),
    }
}

const DE_UN_AGENTE: &str = "You take care of:\n\n- \n\nDo not change any file unless you are asked to.\nWhen you finish, say what you looked at, what you found and where.\n";

/// Un gancho que se pone solo sería una sorpresa: se crea y se explica cómo ponerlo.
const GANCHO: &str = r#"# What it does, in one sentence
#
# It is not set up yet. For Claude to run it after it changes a file, add this to SETTINGS_FILE:
#
#   "hooks": {
#     "PostToolUse": [
#       {
#         "matcher": "Edit|Write",
#         "hooks": [
#           {
#             "type": "command",
#             "command": "powershell.exe",
#             "args": ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "HOOK_FILE"]
#           }
#         ]
#       }
#     ]
#   }
#
# Claude passes it what it has done on its input, written as JSON.
# If it ends with 0, Claude goes on; with 2, it stops and reads what you wrote to the error output.

$Received = [Console]::In.ReadToEnd() | ConvertFrom-Json
$File = $Received.tool_input.file_path

exit 0
"#;

/// Lo crea, si no está, y dice dónde.
pub fn crea(clase: Clase, ia: Option<Ia>, donde: Donde, sitios: &Sitios, escrito: &str) -> Result<PathBuf, Pega> {
    let nombre = nombre_limpio(escrito);
    if nombre.is_empty() {
        return Err(Pega::Otra(t!("skills.name_missing").into_owned()));
    }
    let ruta = sitio(clase, ia, donde, sitios, &nombre).ok_or_else(|| Pega::Otra(t!("skills.ai_has_none").into_owned()))?;
    let mut dentro = plantilla(clase, ia, &nombre);
    if clase == Clase::Gancho {
        // La del proyecto se dice con su variable: vale en el ordenador de cualquiera.
        let (suya, ajustes) = match donde {
            Donde::Proyecto => {
                (format!("${{CLAUDE_PROJECT_DIR}}/.claude/hooks/{nombre}.ps1"), ".claude/settings.json".into())
            }
            Donde::ParaTodo => {
                (ruta.to_string_lossy().replace('\\', "/"), sitios.en_corto(&sitios.claude.join("settings.json")))
            }
        };
        dentro = dentro.replace("HOOK_FILE", &suya).replace("SETTINGS_FILE", &ajustes);
    }
    escribe::crea(&ruta, &dentro)?;
    Ok(ruta)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::repo::pruebas::{self, pon};

    const TODAS: [Ia; 7] = [Ia::Claude, Ia::Codex, Ia::Antigravity, Ia::Copilot, Ia::OpenCode, Ia::Grok, Ia::Gemini];

    fn casa(nombre: &str, archivos: &[(&str, &str)]) -> (pruebas::Carpeta, Sitios) {
        let base = pruebas::Carpeta::nueva(&format!("cosas-{nombre}"));
        archivos.iter().for_each(|(ruta, texto)| pon(&base, ruta, texto));
        let sitios = Sitios::de(&base, &base.join("obra"));
        (base, sitios)
    }

    fn dichas(clase: Clase, ias: &[Ia], sitios: &Sitios) -> Vec<(String, String)> {
        mira(clase, ias, Donde::Proyecto, sitios).into_iter().map(|una| (una.nombre, una.frase)).collect()
    }

    #[test]
    fn a_skill_is_marked_by_what_its_file_says() {
        let all = Marks::of("---\nname: x\ncontext: fork\npaths: src/api/**, \"*.{ts,tsx}\"\n---\nNow: !`git status`\n");
        assert_eq!(all, Marks { apart: true, runs_first: true, paths: vec!["src/api/**".into(), "*.{ts,tsx}".into()] });
        let listed = Marks::of("---\npaths:\n  - \"src/api/**\"\n  - docs/*\ndescription: x\n---\n```!\nls\n```\n");
        assert_eq!(listed, Marks { apart: false, runs_first: true, paths: vec!["src/api/**".into(), "docs/*".into()] });
        assert_eq!(paths("---\npaths: [\"a/**\", \"b\"]\n---\n"), ["a/**", "b"]);
        // In the middle of a word, or with nothing to run, it is only text. Without a header `context` says nothing.
        assert!(!Marks::of("Wow!`x` and `!` alone\ncontext: fork\n").any());
    }

    #[test]
    fn cada_cosa_dice_lo_que_hace() {
        let (_base, sitios) = casa(
            "dicen",
            &[
                (
                    "obra/.claude/skills/buscar-clientes/SKILL.md",
                    "---\r\nname: x\r\ndescription: \"Busca clientes por ciudad\"\r\n---\r\n# Otra\r\n",
                ),
                (
                    "obra/.claude/skills/larga/SKILL.md",
                    "---\ndescription: >\n  Una frase\n  en dos líneas\nlicense: MIT\n---\n",
                ),
                ("obra/.claude/skills/larga/notas.md", "no es una habilidad"),
                ("obra/.claude/commands/git/limpia.md", "# Limpia las ramas\nmás\n"),
                ("obra/.claude/agents/repasa.md", "---\nname: repasa\n---\n\nRepasa lo que le den.\n"),
                (
                    "obra/scripts/busca.ps1",
                    "#requires -Version 5\n# Busca en internet y guarda lo que encuentra\nparam()\n",
                ),
                ("obra/scripts/sin.py", "import os\n"),
                ("obra/scripts/leeme.txt", "no es un script"),
            ],
        );
        let dos = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            dichas(Clase::Habilidad, &TODAS, &sitios),
            [dos("buscar-clientes", "Busca clientes por ciudad"), dos("larga", "Una frase en dos líneas")]
        );
        assert_eq!(dichas(Clase::Orden, &TODAS, &sitios), [dos("git/limpia", "Limpia las ramas")]);
        assert_eq!(dichas(Clase::Agente, &TODAS, &sitios), [dos("repasa", "Repasa lo que le den.")]);
        assert_eq!(
            dichas(Clase::Script, &[], &sitios),
            [dos("busca.ps1", "Busca en internet y guarda lo que encuentra"), dos("sin.py", "")]
        );
        // Y de quién es: solo de las que miran ahí.
        assert_eq!(
            mira(Clase::Habilidad, &TODAS, Donde::Proyecto, &sitios)[0].de,
            [Ia::Claude, Ia::Copilot, Ia::OpenCode, Ia::Grok]
        );
        assert!(dichas(Clase::Habilidad, &[Ia::Codex], &sitios).is_empty());
    }

    #[test]
    fn los_ganchos_puestos_se_distinguen_de_los_que_no() {
        let (_base, sitios) = casa(
            "ganchos",
            &[
                (
                    "obra/.claude/settings.json",
                    r#"{"hooks":{"PostToolUse":[{"matcher":"Edit|Write","hooks":[{"type":"command","command":"powershell -File .claude/hooks/ordena.ps1"}]}]}}"#,
                ),
                ("obra/.claude/hooks/ordena.ps1", "# Ordena"),
                ("obra/.claude/hooks/otro.ps1", "# Avisa si falla"),
            ],
        );
        assert_eq!(
            dichas(Clase::Gancho, &[Ia::Claude], &sitios),
            [
                (
                    "After each action (Edit, Write)".to_string(),
                    "Ordena. Set in .claude/settings.json.".to_string()
                ),
                ("otro.ps1".into(), "Not set up. Avisa si falla".into()),
            ]
        );
    }

    #[test]
    fn un_gancho_se_pone_copiando_lo_que_dice_dentro() {
        for donde in [Donde::ParaTodo, Donde::Proyecto] {
            let (_base, sitios) = casa("poner-gancho", &[]);
            let ruta = crea(Clase::Gancho, Some(Ia::Claude), donde, &sitios, "Avisar").unwrap();
            assert!(mira(Clase::Gancho, &[Ia::Claude], donde, &sitios)[0].frase.starts_with("Not set up."));
            let dentro = std::fs::read_to_string(&ruta).unwrap();
            assert!(!dentro.contains("HOOK_FILE") && !dentro.contains("SETTINGS_FILE"), "{dentro}");
            let copiado: String = dentro.lines().filter_map(|linea| linea.strip_prefix("#   ")).collect();
            let carpeta =
                if donde == Donde::ParaTodo { sitios.claude.clone() } else { sitios.proyecto.join(".claude") };
            pon(&carpeta, "settings.json", &format!("{{{copiado}}}"));
            let hay = mira(Clase::Gancho, &[Ia::Claude], donde, &sitios);
            assert!(hay.len() == 1 && hay[0].ruta == ruta && hay[0].frase.contains("Set in"), "{hay:?}");
        }
    }

    #[test]
    fn uno_nuevo_va_a_su_sitio_y_luego_se_encuentra() {
        let (_base, sitios) = casa("nuevo", &[]);
        for donde in [Donde::ParaTodo, Donde::Proyecto] {
            for clase in [Clase::Habilidad, Clase::Orden, Clase::Agente, Clase::Gancho] {
                for ia in quien_puede(clase, &TODAS) {
                    let nombre = format!("Mi niña {}", ia.nombre());
                    let ruta = crea(clase, Some(ia), donde, &sitios, &nombre).unwrap();
                    let hay = mira(clase, &[ia], donde, &sitios);
                    let suya = hay.iter().find(|una| una.ruta == ruta);
                    assert!(
                        suya.is_some_and(|una| una.nombre.starts_with("mi-nina-") && !una.frase.is_empty()),
                        "{clase:?} {ia:?} {hay:?}"
                    );
                    assert!(crea(clase, Some(ia), donde, &sitios, &nombre).is_err());
                }
            }
        }
        assert_eq!(
            crea(Clase::Script, None, Donde::Proyecto, &sitios, "Buscar").unwrap(),
            sitios.proyecto.join("scripts").join("buscar.ps1")
        );
        assert!(crea(Clase::Orden, Some(Ia::Codex), Donde::Proyecto, &sitios, "x").is_err());
    }

    #[test]
    fn los_toml_que_se_crean_se_entienden() {
        for (clase, ia) in [(Clase::Orden, Ia::Gemini), (Clase::Agente, Ia::Codex)] {
            assert!(toml::lee(&plantilla(clase, Some(ia), "uno")).unwrap().texto_en(&["description"]).is_some());
        }
    }

    #[test]
    fn el_nombre_vale_para_todas() {
        for (escrito, limpio) in [
            ("Buscar clientes", "buscar-clientes"),
            ("  ¿Qué pasó? ", "que-paso"),
            ("a/../b", "a-b"),
            ("ñ", "n"),
            ("…", ""),
        ] {
            assert_eq!(nombre_limpio(escrito), limpio);
        }
        assert!(nombre_limpio(&"a".repeat(200)).len() <= 60);
    }
}
