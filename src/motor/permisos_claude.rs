//! Los permisos de Claude Code, en claro: qué se concede de verdad con «siempre» y de qué avisa.
//!
//! Lo que no se entiende no se ofrece: un botón que dé más de lo que dice es peor que no tenerlo.

use std::borrow::Cow;

use rust_i18n::t;
use serde_json::Value;

use super::herramienta::{a_la_vista, nombre_de_archivo, nombre_de_herramienta_en, recorta};
use super::{fuera, texto};

/// Una cosa que se concedería: en corto para el botón, y entera para quien quiera leerla.
struct Concede {
    corto: String,
    entero: String,
    /// Claude Code's own word for where it is granted.
    donde: &'static str,
}

/// El botón de «siempre» y su explicación, según lo que propone Claude Code.
pub fn siempre(sugerencias: &Value) -> Option<(String, String)> {
    let locale = crate::i18n::current();
    let mut todo: Vec<Concede> = vec![];
    for sugerencia in sugerencias.as_array()? {
        todo.extend(una(sugerencia, &locale)?);
    }
    let mut sitios: Vec<&'static str> = vec![];
    for concede in &todo {
        if !sitios.contains(&concede.donde) {
            sitios.push(concede.donde);
        }
    }
    let grupos: Vec<String> = sitios
        .iter()
        .map(|donde| {
            let suyos: Vec<&str> = todo.iter().filter(|c| c.donde == *donde).map(|c| c.corto.as_str()).collect();
            en_su_sitio(donde, &seguidos(&suyos, &locale), &locale)
        })
        .collect();
    let entero: Vec<String> = todo.iter().map(|c| format!("· {}", en_su_sitio(c.donde, &c.entero, &locale))).collect();
    (!todo.is_empty()).then(|| {
        let boton = t!("permission.always_this", locale = &locale, what = crate::i18n::and(&grupos, &locale));
        (boton.into_owned(), entero.join("\n"))
    })
}

fn en_su_sitio(donde: &str, que: &str, locale: &str) -> String {
    match donde {
        "session" => t!("permission.in.thread", locale = locale, what = que),
        "localSettings" => t!("permission.in.folder", locale = locale, what = que),
        "projectSettings" => t!("permission.in.shared", locale = locale, what = que),
        _ => t!("permission.in.everywhere", locale = locale, what = que),
    }
    .into_owned()
}

/// "a", "a and b" or "a, b and 3 more".
fn seguidos(cosas: &[&str], locale: &str) -> String {
    match cosas {
        [una, otra, _, ..] => {
            t!("permission.and_more", locale = locale, first = una, second = otra, count = cosas.len() - 2).into_owned()
        }
        _ => crate::i18n::and(&cosas.iter().map(|cosa| cosa.to_string()).collect::<Vec<_>>(), locale).into_owned(),
    }
}

fn quoted(text: &str, locale: &str) -> String {
    t!("permission.quoted", locale = locale, text = text).into_owned()
}

fn una(sugerencia: &Value, locale: &str) -> Option<Vec<Concede>> {
    let donde = match texto(sugerencia, "destination") {
        "session" => "session",
        "localSettings" => "localSettings",
        "projectSettings" => "projectSettings",
        "userSettings" => "userSettings",
        _ => return None,
    };
    let lista = |clave: &str| sugerencia[clave].as_array().filter(|lista| !lista.is_empty());
    let dos = |corto: Cow<str>, entero: Cow<str>| vec![(corto.into_owned(), entero.into_owned())];
    let pares: Vec<(String, String)> = match texto(sugerencia, "type") {
        "setMode" => match texto(sugerencia, "mode") {
            "acceptEdits" => dos(t!("permission.edits", locale = locale), t!("permission.edits_whole", locale = locale)),
            "bypassPermissions" => {
                dos(t!("permission.everything", locale = locale), t!("permission.everything_whole", locale = locale))
            }
            _ => return None,
        },
        "addRules" if texto(sugerencia, "behavior") == "allow" => {
            lista("rules")?.iter().map(|una| regla(una, locale)).collect::<Option<_>>()?
        }
        "addDirectories" => lista("directories")?
            .iter()
            .map(|carpeta| {
                let carpeta = a_la_vista(carpeta.as_str()?);
                let entra = |cual: &str| t!("permission.enter", locale = locale, what = quoted(cual, locale)).into_owned();
                Some((entra(&nombre_de_archivo(&carpeta)), entra(&carpeta)))
            })
            .collect::<Option<_>>()?,
        _ => return None,
    };
    Some(pares.into_iter().map(|(corto, entero)| Concede { corto, entero, donde }).collect())
}

/// Una regla escrita entera, como en sus ajustes: `Bash(npm test:*)`. Si no se entiende, tal cual.
pub fn en_llano(escrita: &str, locale: &str) -> String {
    let (herramienta, contenido) = match escrita.split_once('(').and_then(|(h, resto)| Some((h, resto.strip_suffix(')')?))) {
        // `Bash(*)` es lo mismo que `Bash`.
        Some((herramienta, "*")) => (herramienta, ""),
        Some(partes) => partes,
        None => (escrita, ""),
    };
    let entendida = regla(&serde_json::json!({"toolName": herramienta, "ruleContent": contenido}), locale);
    let Some((_, entera)) = entendida else { return escrita.to_string() };
    // «cambiar «/web/**»» es todo lo de esa carpeta.
    match contenido.strip_suffix("/**").map(|carpeta| carpeta.trim_start_matches("./")) {
        Some(carpeta) if !carpeta.is_empty() => {
            let suya = carpeta.strip_prefix('/').filter(|resto| !resto.starts_with('/')).unwrap_or(carpeta);
            entera.replace(&quoted(contenido, locale), &t!("permission.inside", locale = locale, what = quoted(suya, locale)))
        }
        _ => entera,
    }
}

/// Una regla de las suyas, como `Bash(npm test:*)` o `WebFetch(domain:example.com)`.
fn regla(regla: &Value, locale: &str) -> Option<(String, String)> {
    let herramienta = Some(texto(regla, "toolName")).filter(|h| !h.is_empty())?;
    let contenido = a_la_vista(texto(regla, "ruleContent"));
    let con = |que: &str| -> String {
        match herramienta {
            "Read" => t!("permission.rule.read", locale = locale, what = que),
            "Edit" | "MultiEdit" | "NotebookEdit" => t!("permission.rule.edit", locale = locale, what = que),
            "Write" => t!("permission.rule.write", locale = locale, what = que),
            "WebFetch" => t!("permission.rule.fetch", locale = locale, what = que),
            "WebSearch" => t!("permission.rule.search", locale = locale, what = que),
            "Skill" => t!("permission.rule.skill", locale = locale, what = que),
            "Task" | "Agent" => t!("permission.rule.hand_off", locale = locale, what = que),
            // A command says it all by itself.
            _ => que.into(),
        }
        .into_owned()
    };
    let sin_nada = match herramienta {
        "Bash" | "PowerShell" | "Monitor" => t!("permission.rule.any_command", locale = locale),
        "Read" => t!("permission.rule.read_any", locale = locale),
        "Edit" | "MultiEdit" | "NotebookEdit" => t!("permission.rule.edit_any", locale = locale),
        "Write" => t!("permission.rule.write_any", locale = locale),
        "WebFetch" => t!("permission.rule.fetch_any", locale = locale),
        "WebSearch" => t!("permission.rule.search_any", locale = locale),
        "Skill" => t!("permission.rule.skill_any", locale = locale),
        "Task" | "Agent" => t!("permission.rule.hand_off_any", locale = locale),
        _ => {
            let todo_lo_de = herramienta
                .strip_prefix("mcp__")
                .and_then(|h| h.strip_suffix("__*").or(Some(h).filter(|h| !h.contains("__"))));
            let que = match todo_lo_de {
                Some(sitio) => t!("permission.rule.all_from", locale = locale, site = sitio.replace('_', " ")),
                None => t!("permission.rule.use", locale = locale, what = nombre_de_herramienta_en(herramienta, locale)),
            };
            let que = if contenido.is_empty() { que.into_owned() } else { format!("{que} ({contenido})") };
            return Some((recorta(&que, 60), que));
        }
    };
    if contenido.is_empty() {
        return Some((sin_nada.clone().into_owned(), sin_nada.into_owned()));
    }
    let orden = matches!(herramienta, "Bash" | "PowerShell" | "Monitor");
    let frase = |tope: usize| {
        if let Some(sitio) = contenido.strip_prefix("domain:") {
            return con(&recorta(sitio, tope));
        }
        match contenido.strip_suffix(":*").or(contenido.strip_suffix(" *")) {
            Some(principio) if orden => {
                let empieza = quoted(&en_una(principio, tope), locale);
                t!("permission.rule.starting_with", locale = locale, what = empieza).into_owned()
            }
            _ => con(&quoted(&en_una(&contenido, tope), locale)),
        }
    };
    Some((frase(32), frase(usize::MAX)))
}

/// La primera línea, recortada; si había más, se nota.
fn en_una(texto: &str, tope: usize) -> String {
    if tope == usize::MAX {
        return texto.to_string();
    }
    let primera = texto.lines().next().unwrap_or_default();
    let corta = recorta(primera, tope);
    if corta == primera && primera.len() < texto.len() { format!("{corta}…") } else { corta }
}

/// Lo que hay que saber antes de decir que sí.
pub fn avisos(pedido: &Value) -> Vec<String> {
    let delicado = || t!("permission.warn.sensitive").into_owned();
    let mut avisos: Vec<String> = vec![];
    if let Some(sitio) = pedido["link_outside"]["landing"].as_str() {
        avisos.push(t!("permission.warn.link", target = sitio).into_owned());
    }
    match (texto(pedido, "protected_file"), texto(pedido, "decision_reason_type")) {
        ("claude_config", _) => avisos.push(t!("permission.warn.claude_config").into_owned()),
        ("", "safetyCheck") => avisos.push(delicado()),
        ("", "workingDir") => avisos.push(fuera()),
        ("", _) => {}
        _ => avisos.push(delicado()),
    }
    if pedido["no_sandbox"] == true {
        avisos.push(t!("tool.no_sandbox").into_owned());
    }
    for clave in ["decision_reason", "tool_warning", "command_reason"] {
        let dicho = texto(pedido, clave).trim();
        let aviso = match dicho {
            "A nested command in this command can't be checked before it runs" => t!("permission.warn.nested").into_owned(),
            "Path is outside allowed working directories" => fuera(),
            // Estas solo dicen que hay que preguntar, y ya se está preguntando.
            "" | "This command requires approval" => continue,
            _ if dicho.starts_with("Claude requested permissions to ") => continue,
            _ => t!("permission.warn.claude_says", what = dicho).into_owned(),
        };
        if !avisos.contains(&aviso) {
            avisos.push(aviso);
        }
    }
    avisos.iter().map(|aviso| a_la_vista(aviso)).collect()
}

/// De las que Claude Code tampoco da por buenas con un Intro.
pub fn es_delicado(pedido: &Value) -> bool {
    pedido["default_to_no"] == true
        || !texto(pedido, "protected_file").is_empty()
        || texto(pedido, "decision_reason_type") == "safetyCheck"
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::json;

    fn boton(sugerencias: Value) -> Option<String> {
        siempre(&sugerencias).map(|(nombre, _)| nombre)
    }

    fn reglas(donde: &str, reglas: &[(&str, &str)]) -> Value {
        let reglas: Vec<Value> = reglas
            .iter()
            .map(|(h, c)| if c.is_empty() { json!({"toolName":h}) } else { json!({"toolName":h,"ruleContent":c}) })
            .collect();
        json!([{"type":"addRules","rules":reglas,"behavior":"allow","destination":donde}])
    }

    #[test]
    fn el_boton_de_siempre_dice_lo_que_da() {
        // Las sugerencias que manda la 2.1.358 al escribir encima de un archivo, y al escribir fuera.
        let editar = json!({"type":"setMode","mode":"acceptEdits","destination":"session"});
        assert_eq!(boton(json!([editar])).unwrap(), "Always allow changing and deleting files in this thread");
        let fuera = json!([editar, {"type":"addDirectories","directories":["C:\\Users\\x\\Temp"],"destination":"session"}]);
        let (nombre, entero) = siempre(&fuera).unwrap();
        assert_eq!(nombre, "Always allow changing and deleting files and getting into \"Temp\" in this thread");
        assert!(entero.contains("getting into \"C:\\Users\\x\\Temp\" in this thread"), "{entero}");

        let una = |h, c| boton(reglas("localSettings", &[(h, c)])).unwrap();
        assert_eq!(una("Bash", "npm test:*"), "Always allow anything starting with \"npm test\" in this folder");
        assert_eq!(una("Bash", "npm run build"), "Always allow \"npm run build\" in this folder");
        assert_eq!(una("Bash", ""), "Always allow any command in this folder");
        assert_eq!(una("WebFetch", "domain:example.com"), "Always allow opening example.com in this folder");
        assert_eq!(una("mcp__supabase__run_sql", ""), "Always allow using run sql from supabase in this folder");
        assert_eq!(una("mcp__supabase", ""), "Always allow using everything from supabase in this folder");
        assert_eq!(una("Read", "src/**"), "Always allow reading \"src/**\" in this folder");
    }

    #[test]
    fn dice_hasta_donde_llega() {
        let una = |donde| boton(reglas(donde, &[("Bash", "ls")])).unwrap();
        assert_eq!(una("projectSettings"), "Always allow \"ls\" in this folder, also for whoever shares it");
        assert_eq!(una("userSettings"), "Always allow \"ls\" in all your folders");
        let dos = json!([
            {"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"ls"}],"behavior":"allow","destination":"localSettings"},
            {"type":"setMode","mode":"acceptEdits","destination":"session"},
        ]);
        assert_eq!(boton(dos).unwrap(), "Always allow \"ls\" in this folder and changing and deleting files in this thread");
    }

    #[test]
    fn lo_largo_se_recorta_y_entero_va_aparte() {
        let larga = "curl -s https://example.com/hola.txt -o hola.txt";
        let (nombre, entero) = siempre(&reglas("localSettings", &[("Bash", larga)])).unwrap();
        assert_eq!(nombre, "Always allow \"curl -s https://example.com/hola…\" in this folder");
        assert_eq!(entero, format!("· \"{larga}\" in this folder"));
        assert_eq!(boton(reglas("session", &[("Bash", "python -\nborra()")])).unwrap(), "Always allow \"python -…\" in this thread");
        let cuatro = reglas("session", &[("Bash", "a"), ("Bash", "b"), ("Bash", "c"), ("Bash", "d")]);
        assert_eq!(boton(cuatro).unwrap(), "Always allow \"a\", \"b\" and 2 more in this thread");
    }

    #[test]
    fn lo_que_no_se_entiende_no_se_ofrece() {
        let editar = json!({"type":"setMode","mode":"acceptEdits","destination":"session"});
        for no in [
            json!([]),
            Value::Null,
            json!([{"type":"setMode","mode":"dontAsk","destination":"session"}]),
            json!([{"type":"addRules","rules":[{"toolName":"Bash"}],"behavior":"deny","destination":"session"}]),
            json!([{"type":"addRules","rules":[],"behavior":"allow","destination":"session"}]),
            json!([{"type":"addRules","rules":[{"toolName":"Bash"}],"behavior":"allow","destination":"otro"}]),
            // Una que se entiende y otra que no: tampoco, porque se darían las dos.
            json!([editar, {"type":"algoNuevo","destination":"session"}]),
        ] {
            assert_eq!(boton(no.clone()), None, "{no}");
        }
    }

    #[test]
    fn avisa_de_lo_que_importa_y_calla_lo_que_no() {
        let dice = |pedido: Value| avisos(&pedido).join(" | ");
        // Tal como los manda la 2.1.358.
        assert_eq!(dice(json!({"decision_reason":"This command requires approval","decision_reason_type":"other"})), "");
        assert_eq!(
            dice(json!({"decision_reason":"Path is outside allowed working directories","decision_reason_type":"workingDir"})),
            "It's outside this project's folder."
        );
        assert_eq!(
            dice(json!({"decision_reason":"A nested command in this command can't be checked before it runs","decision_reason_type":"other"})),
            "There's another command inside that can't be checked before it runs."
        );
        let delicado = json!({"decision_reason":"Claude requested permissions to write to C:\\x\\.claude\\settings.json, but you haven't granted it yet.","decision_reason_type":"safetyCheck"});
        assert_eq!(dice(delicado.clone()), "It's a sensitive file: it changes how your programs work.");
        assert!(es_delicado(&delicado));
        assert!(!es_delicado(&json!({"decision_reason_type":"other"})));

        assert_eq!(
            dice(json!({"link_outside":{"path":"a","landing":"C:\\Windows"},"tool_warning":"Ojo\u{202e}"})),
            "It's a link to somewhere else: it really touches C:\\Windows | Claude Code warns: Ojo⟨U+202E⟩"
        );
    }

    #[test]
    fn una_regla_ya_guardada_se_dice_en_llano() {
        let dichas = |locale| {
            ["Bash(npm test:*)", "Bash(*)", "Edit(/web/**)", "Read(//c/fotos/**)", "Read(./.env)", "Una(cosa rara)"]
                .map(|una| en_llano(una, locale))
        };
        assert_eq!(dichas("en"), [
            "anything starting with \"npm test\"",
            "any command",
            "changing what's in \"web\"",
            "reading what's in \"//c/fotos\"",
            "reading \"./.env\"",
            "using Una (cosa rara)",
        ]);
        // Your setup is still in Spanish.
        assert_eq!(dichas("es"), [
            "lo que empiece por «npm test»",
            "cualquier orden",
            "cambiar lo que hay en «web»",
            "leer lo que hay en «//c/fotos»",
            "leer «./.env»",
            "usar Una (cosa rara)",
        ]);
    }
}
