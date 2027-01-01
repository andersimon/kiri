//! Un recado suelto a un modelo barato: se abre Claude sin nada de lo suyo, contesta y se cierra. No queda guardado
//! como conversación, no lee las instrucciones del proyecto ni puede tocar nada.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use rust_i18n::t;
use serde_json::Value;

use crate::claves::{Claves, Contestado};
use crate::motor::claude::ocupa;
use crate::motor::{orden_sin_ventana, texto};
use crate::sistema;

/// Suele tardar dos segundos.
const PACIENCIA: Duration = Duration::from_secs(45);

/// Lo manda y espera a que conteste. `programa` es el Claude de la persona, y `carpeta`, una vacía.
pub fn manda(
    programa: &Path,
    carpeta: &Path,
    modelo: &str,
    encargo: &str,
    dice: &str,
    quick: bool,
) -> Result<Contestado, String> {
    let no_va = |error: std::io::Error| t!("helper.claude_wont_open", why = error).into_owned();
    std::fs::create_dir_all(carpeta).map_err(no_va)?;
    let mut orden = orden_sin_ventana(programa);
    // Con el plan de la persona, aunque tenga una clave en Windows.
    Claves::solo_con_la_cuenta().viste(&mut orden);
    orden.args(argumentos(modelo, encargo, quick)).current_dir(carpeta);
    orden.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut hijo, atadura) = sistema::abre_atado(&mut orden).map_err(no_va)?;
    let (entrada, salida) = (hijo.stdin.take(), hijo.stdout.take());
    let (avisa, espera) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut dicho = vec![];
        salida.map(|mut salida| salida.read_to_end(&mut dicho));
        avisa.send(String::from_utf8_lossy(&dicho).into_owned()).ok();
    });
    // Al soltar la entrada sabe que ya está todo dicho.
    entrada.map(|mut entrada| entrada.write_all(dice.as_bytes()));
    let dicho = espera.recv_timeout(PACIENCIA);
    atadura.corta();
    hijo.wait().ok();
    entiende(&dicho.map_err(|_| t!("helper.claude_slow").into_owned())?)
}

/// Lo que se le pide va en una sola línea: el Claude que viene con npm se abre con un archivo de órdenes, y a esos
/// Windows no les deja pasar más de una.
fn argumentos(modelo: &str, encargo: &str, quick: bool) -> Vec<String> {
    let encargo = &encargo.split_whitespace().collect::<Vec<_>>().join(" ");
    ["-p", "--model", modelo, "--safe-mode", "--strict-mcp-config", "--tools", "", "--no-session-persistence"]
        .into_iter()
        .chain(["--output-format", "json", "--system-prompt", encargo])
        .chain(quick.then_some(["--effort", "low"]).into_iter().flatten())
        .map(String::from)
        .collect()
}

/// Runs one message through OpenCode's CLI, with the model the person configured there (for example a Vercel AI
/// Gateway Token Pass one). It writes nothing and saves no conversation of its own.
pub fn manda_opencode(programa: &Path, carpeta: &Path, modelo: &str, encargo: &str, dice: &str) -> Result<Contestado, String> {
    let no_va = |error: std::io::Error| t!("helper.opencode_wont_open", why = error).into_owned();
    std::fs::create_dir_all(carpeta).map_err(no_va)?;
    let mut orden = orden_sin_ventana(programa);
    orden.args(argumentos_opencode(modelo, encargo, dice)).current_dir(carpeta);
    orden.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let (mut hijo, atadura) = sistema::abre_atado(&mut orden).map_err(no_va)?;
    let salida = hijo.stdout.take();
    let (avisa, espera) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut dicho = vec![];
        salida.map(|mut salida| salida.read_to_end(&mut dicho));
        avisa.send(String::from_utf8_lossy(&dicho).into_owned()).ok();
    });
    let dicho = espera.recv_timeout(PACIENCIA);
    atadura.corta();
    hijo.wait().ok();
    entiende_opencode(&dicho.map_err(|_| t!("helper.opencode_slow").into_owned())?)
}

fn argumentos_opencode(modelo: &str, encargo: &str, dice: &str) -> Vec<String> {
    let encargo = encargo.split_whitespace().collect::<Vec<_>>().join(" ");
    let todo = format!("{encargo}\n\n{dice}");
    vec!["run".into(), "--format".into(), "json".into(), "--model".into(), modelo.into(), "--archived".into(), todo]
}

fn entiende_opencode(salida: &str) -> Result<Contestado, String> {
    let mut textos = vec![];
    let mut fichas = 0u64;
    let mut fallo = None;
    for linea in salida.lines().map(str::trim).filter(|linea| !linea.is_empty()) {
        let Ok(evento) = serde_json::from_str::<Value>(linea) else { continue };
        match texto(&evento, "type") {
            "text" => {
                let dicho = texto(&evento["part"], "text");
                let dicho = if dicho.is_empty() { texto(&evento, "text") } else { dicho };
                if !dicho.is_empty() {
                    textos.push(dicho.to_string());
                }
            }
            "error" => {
                let porque = [&evento["error"]["message"], &evento["message"], &evento["part"]["text"]]
                    .into_iter()
                    .find_map(Value::as_str)
                    .map(str::to_string);
                fallo = Some(porque.unwrap_or_else(|| t!("helper.opencode_failed").into_owned()));
            }
            _ => {}
        }
        if let Some(tokens) = evento["part"]["tokens"].as_object().or_else(|| evento["tokens"].as_object()) {
            let suma = ["total", "input", "output", "reasoning"]
                .into_iter()
                .filter_map(|key| tokens.get(key).and_then(Value::as_u64))
                .sum::<u64>();
            if suma > 0 {
                fichas = fichas.saturating_add(suma);
            }
        }
    }
    if let Some(porque) = fallo {
        return Err(porque);
    }
    let dicho = textos.join("\n").trim().to_string();
    if dicho.is_empty() {
        return Err(t!("helper.opencode_silent").into_owned());
    }
    // Token Pass and OpenCode accounts are not charged per use here, so no dollars are invented.
    Ok(Contestado { dicho, fichas, cuesta: None })
}

fn entiende(salida: &str) -> Result<Contestado, String> {
    let fin: Value = serde_json::from_str(salida.trim()).map_err(|_| t!("helper.claude_silent").into_owned())?;
    let dicho = texto(&fin, "result").to_string();
    if dicho.starts_with("Not logged in") {
        return Err(t!("helper.claude_sign_in").into_owned());
    }
    if fin["is_error"] != false {
        return Err(if dicho.is_empty() { t!("helper.claude_failed").into_owned() } else { dicho });
    }
    // Va con el plan de la persona: lo que costaría por uso no lo paga nadie.
    Ok(Contestado { dicho, fichas: ocupa(&fin["usage"]).unwrap_or_default(), cuesta: None })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn va_sin_nada_de_lo_suyo_y_no_se_guarda() {
        let van = argumentos("haiku", "Pon un título", false);
        assert!(!van.iter().any(|uno| uno == "--effort"));
        // Only tidying goes without thinking first, and the rest stays.
        let quick = argumentos("haiku", "Pon un título", true);
        assert_eq!(quick, [van.clone(), vec!["--effort".to_string(), "low".to_string()]].concat());
        for hace_falta in ["-p", "--safe-mode", "--strict-mcp-config", "--no-session-persistence"] {
            assert!(van.iter().any(|uno| uno == hace_falta), "{hace_falta}");
        }
        let detras = |de: &str| van.iter().position(|uno| uno == de).map(|ix| van[ix + 1].as_str());
        assert_eq!((detras("--model"), detras("--tools")), (Some("haiku"), Some("")));
        assert_eq!((detras("--system-prompt"), detras("--output-format")), (Some("Pon un título"), Some("json")));
        assert!(argumentos("haiku", "En verso.\nY corto", false).contains(&"En verso. Y corto".to_string()));
        // Con esto dejaría de ir con el plan de la persona y pediría una clave.
        assert!(!van.iter().any(|uno| uno == "--bare"));
    }

    #[test]
    fn opencode_gets_one_archived_run_with_the_chosen_model() {
        let args = argumentos_opencode("vercel/deepseek/deepseek-v4.1-flash-1214", "Make a title.", "hello");
        assert_eq!(args[..6], ["run", "--format", "json", "--model", "vercel/deepseek/deepseek-v4.1-flash-1214", "--archived"]);
        assert_eq!(args[6], "Make a title.\n\nhello");
    }

    #[test]
    fn opencode_json_events_are_read_and_errors_surface() {
        let bien = [
            r#"{"type":"step_start","part":{}}"#,
            r#"{"type":"text","part":{"type":"text","text":"Lateral lento"}}"#,
            r#"{"type":"step_finish","part":{"tokens":{"input":10,"output":3}}}"#,
        ]
        .join("\n");
        assert_eq!(entiende_opencode(&bien), Ok(Contestado { dicho: "Lateral lento".into(), fichas: 13, cuesta: None }));
        let mal = r#"{"type":"error","error":{"message":"model not found"}}"#;
        assert_eq!(entiende_opencode(mal), Err("model not found".into()));
        assert!(entiende_opencode("").is_err());
    }

    #[test]
    fn se_sabe_lo_que_dice_y_lo_que_ha_gastado() {
        // Recortado de lo que contesta la 2.1.356.
        let bien = r#"{"usage":{"input_tokens":2,"cache_creation_input_tokens":1052,"cache_read_input_tokens":0,"output_tokens":25},"is_error":false,"subtype":"success","result":"Lateral lento","type":"result"}"#;
        assert_eq!(entiende(bien), Ok(Contestado { dicho: "Lateral lento".into(), fichas: 1_079, cuesta: None }));
        let mal = r#"{"is_error":true,"subtype":"success","result":"Invalid API key · Please run /login","type":"result"}"#;
        assert_eq!(entiende(mal), Err("Invalid API key · Please run /login".into()));
        // Sin haber entrado, aunque haya una clave en Windows: con ella no paga nunca.
        let sin_entrar = r#"{"is_error":true,"subtype":"success","result":"Not logged in · Please run /login","type":"result"}"#;
        assert_eq!(entiende(sin_entrar), Err("Sign in to Claude with your account first, in \"Agents\".".into()));
        assert!(entiende("").is_err() && entiende("no es json").is_err());
    }
}
