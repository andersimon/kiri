//! La conversación vista y manejada desde el móvil: qué hay en ella y qué se le puede pedir, sin cuadro, sin foco y sin nada
//! de la pantalla.
//!
//! Aquí se decide lo que desde lejos no se puede. La página lo dice antes para que no sorprenda, pero no es ella quien manda.

use std::borrow::Cow;

use gpui_kit::*;
use rust_i18n::t;

use super::permiso::en_el_boton;
use super::vista::{Cuerpo, Fila, Vista};
use super::{Conversacion, Recado, SIN_PREGUNTAR};
use crate::charla::Pieza;
use crate::enlace::habla::{self, Cabecera, Elegido, Linea};
use crate::enlace::{linea, secretos, signo};
use crate::hilo::Estado;
use crate::ias::Ia;
use crate::motor::herramienta::{Signo, recorta};
use crate::motor::{ClaseOpcion, ClasePermiso, Permiso, Pregunta, Respuesta};

/// Más que esto no se lee en un móvil, y no se dice que sí a lo que no se ha leído.
const LINEAS: usize = 1_500;
const LETRAS: usize = 60_000;

fn delicado() -> Cow<'static, str> {
    t!("phone_chat.sensitive")
}

fn de_claves() -> Cow<'static, str> {
    t!("phone_chat.keys_file")
}

fn largo() -> Cow<'static, str> {
    t!("phone_chat.too_long")
}

fn sin_una_vez() -> Cow<'static, str> {
    t!("phone_chat.only_always")
}

fn ya_no() -> String {
    t!("phone_chat.answered").into_owned()
}

pub fn nombre_del_estado(estado: Estado) -> &'static str {
    match estado {
        Estado::Duerme => "duerme",
        Estado::Quieta => "quieta",
        Estado::Trabaja => "trabaja",
        Estado::Espera => "espera",
        Estado::Lista => "lista",
        Estado::Fallo => "fallo",
    }
}

/// Por qué a eso no se le puede decir que sí desde el móvil. `cabe`, si se le enseña entero.
fn solo_en_el_ordenador(permiso: &Permiso, cabe: bool) -> Option<Cow<'static, str>> {
    if permiso.delicado {
        Some(delicado())
    } else if secretos::toca_un_env(&permiso.entrada) {
        Some(de_claves())
    } else if matches!(permiso.clase, ClasePermiso::Preguntas(_)) {
        None
    } else if !cabe {
        Some(largo())
    } else if !permiso.opciones.iter().any(|opcion| opcion.clase == ClaseOpcion::Permitir) {
        Some(sin_una_vez())
    } else {
        None
    }
}

fn cabe(permiso: &Permiso, vista: Option<&Vista>) -> bool {
    if let ClasePermiso::Plan(plan) = &permiso.clase {
        return plan.len() <= LETRAS;
    }
    match vista.map(|vista| &vista.cuerpo) {
        Some(Cuerpo::Lineas(lineas)) => lineas.filas.len() <= LINEAS && lineas.texto.len() <= LETRAS,
        Some(Cuerpo::Texto(texto)) => texto.len() <= LETRAS,
        Some(Cuerpo::Nada) | None => true,
    }
}

fn para_ver(ia: &str, permiso: &Permiso, vista: Option<&Vista>, quedan: usize, oye_el_porque: bool) -> habla::Permiso {
    let es_plan = matches!(permiso.clase, ClasePermiso::Plan(_));
    let boton = |clase, si_no: &str| {
        let suya = permiso.opciones.iter().find(|opcion| opcion.clase == clase);
        suya.map_or_else(|| si_no.to_string(), |opcion| recorta(&en_el_boton(opcion, es_plan, ia).0, 60))
    };
    let solo_aqui = solo_en_el_ordenador(permiso, cabe(permiso, vista));
    let mut sale = habla::Permiso {
        id: permiso.id.clone(),
        titulo: t!("card.wants_change_one", ai = ia).into_owned(),
        mirando: permiso.clase == ClasePermiso::Accion && vista.is_none(),
        explica: vec![],
        avisos: vec![],
        archivo: None,
        lineas: vec![],
        texto: String::new(),
        cortado: false,
        plan: None,
        preguntas: vec![],
        solo_en_el_ordenador: solo_aqui,
        si: boton(ClaseOpcion::Permitir, &t!("permission.allow")),
        no: boton(ClaseOpcion::Negar, &t!("permission.deny")),
        oye_el_porque,
        quedan,
    };
    match (&permiso.clase, vista) {
        (ClasePermiso::Preguntas(preguntas), _) => {
            sale.titulo = if preguntas.len() == 1 { t!("card.one_question") } else { t!("card.questions") }.into_owned();
            sale.preguntas = preguntas.iter().map(una_pregunta).collect();
        }
        (ClasePermiso::Plan(plan), _) => {
            sale.titulo = t!("card.plan", ai = ia).into_owned();
            sale.cortado = plan.len() > LETRAS;
            sale.plan = Some(secretos::tapa(&recorta(plan, LETRAS)));
        }
        (ClasePermiso::Accion, Some(vista)) => {
            sale.titulo = vista.titulo.clone();
            sale.explica = vista.explica.iter().map(|dicho| secretos::tapa(dicho)).collect();
            sale.avisos = vista.avisos.iter().map(|dicho| secretos::tapa(dicho)).collect();
            sale.archivo = vista.archivo.as_ref().map(|archivo| match &archivo.dicho {
                Some(dicho) => format!("{} · {dicho}", archivo.ruta),
                None => archivo.ruta.clone(),
            });
            // A file with keys isn't sent. A sensitive one says so instead, and is shown.
            if permiso.delicado || !secretos::toca_un_env(&permiso.entrada) {
                match &vista.cuerpo {
                    Cuerpo::Nada => {}
                    Cuerpo::Texto(texto) => sale.texto = secretos::tapa(&recorta(texto, LETRAS)),
                    Cuerpo::Lineas(lineas) => sale.lineas = lineas.filas.iter().take(LINEAS).map(una_fila).collect(),
                }
                sale.cortado = !cabe(permiso, Some(vista));
            }
        }
        (ClasePermiso::Accion, None) => {}
    }
    sale
}

fn una_pregunta(pregunta: &Pregunta) -> habla::Pregunta {
    let opcion = |una: &crate::motor::Opcion| habla::Opcion { nombre: una.nombre.clone(), detalle: una.detalle.clone() };
    habla::Pregunta {
        texto: pregunta.texto.clone(),
        varias: pregunta.varias,
        opciones: pregunta.opciones.iter().map(opcion).collect(),
    }
}

fn una_fila(fila: &Fila) -> Linea {
    match fila {
        Fila::Archivo(archivo) => Linea { signo: '@', texto: archivo.ruta.clone() },
        Fila::Linea(de, texto) if *de == Signo::Salto => Linea { signo: signo(*de), texto: texto.to_string() },
        Fila::Linea(de, texto) => linea(*de, texto),
    }
}

/// Lo elegido, en las palabras que espera la IA. Nada, si falta alguna.
fn en_palabras(preguntas: &[Pregunta], elegidas: &[Elegido]) -> Option<Vec<String>> {
    (preguntas.len() == elegidas.len()).then_some(())?;
    preguntas
        .iter()
        .zip(elegidas)
        .map(|(pregunta, suyo)| {
            let mut cuales = suyo.opciones.clone();
            cuales.sort_unstable();
            cuales.dedup();
            let valores: Vec<&str> = cuales.iter().filter_map(|n| pregunta.opciones.get(*n)).map(|una| una.valor.as_str()).collect();
            match valores.as_slice() {
                [] => Some(suyo.escrito.trim().to_string()).filter(|escrito| !escrito.is_empty()),
                [uno] => Some((*uno).to_string()),
                varios => pregunta.varias.then(|| varios.join(", ")),
            }
        })
        .collect()
}

impl Conversacion {
    pub fn piezas(&self) -> &[Pieza] {
        &self.charla.piezas
    }

    pub fn cabecera_para_fuera(&self, titulo: String, carpeta: String, cx: &App) -> Cabecera {
        let ia = self.hilo.ia.nombre();
        let estado = self.por_fuera();
        let sin_leer = self.de_camino.recados().chain(&self.cola).chain(self.away.not_sent());
        let permiso = self.permisos.front().map(|permiso| {
            para_ver(ia, permiso, self.borrador.vista.as_ref(), self.permisos.len() - 1, self.hilo.ia == Ia::Claude)
        });
        Cabecera {
            titulo,
            ia: ia.into(),
            carpeta,
            estado: nombre_del_estado(estado),
            dicho: self.en_corto(),
            trabaja: self.trabaja(),
            cargando: self.cargando,
            no_pregunta: self.hilo.modo == SIN_PREGUNTAR,
            por_uso: self.por_uso(cx).is_some(),
            cola: sin_leer.map(|recado| secretos::tapa(&recorta(&recado.texto, 400))).collect(),
            no_se_puede: self.no_se_le_escribe(cx),
            permiso,
        }
    }

    fn no_se_le_escribe(&self, cx: &App) -> Option<String> {
        if self.waits_for_files(cx) {
            return Some(t!("handoff.back.restoring").into_owned());
        }
        if self.de_mudanza {
            return Some(t!("phone_chat.changing_folder").into_owned());
        }
        self.abierta_en.as_ref().map(|programa| t!("mobile.open_elsewhere", program = programa).into_owned())
    }

    /// Lo mismo que mandarlo desde el cuadro, que se queda como estaba: puede haber algo a medio escribir.
    pub fn le_escriben(&mut self, texto: &str, ya: bool, cx: &mut Context<Self>) -> Result<(), String> {
        if let Some(own) = crate::own_commands::Own::typed(texto) {
            self.run_own(own, cx);
            return Ok(());
        }
        self.la_tiene_otro(cx);
        if let Some(porque) = self.no_se_le_escribe(cx) {
            return Err(porque);
        }
        self.entrega(Recado { texto: texto.trim().into(), adjuntos: vec![] }, ya, cx);
        Ok(())
    }

    /// Una vez, y solo a lo que se puede decidir desde lejos.
    pub fn le_permiten(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let permiso = self.permisos.front().filter(|permiso| permiso.id == id).ok_or_else(ya_no)?;
        let vista = self.borrador.vista.as_ref();
        if let Some(porque) = solo_en_el_ordenador(permiso, cabe(permiso, vista)) {
            return Err(porque.into_owned());
        }
        if permiso.clase == ClasePermiso::Accion && vista.is_none() {
            return Err(t!("phone_chat.still_looking").into_owned());
        }
        let si = permiso.opciones.iter().find(|opcion| opcion.clase == ClaseOpcion::Permitir).map(|opcion| opcion.id.clone());
        self.contestan(Respuesta::Opcion(si.ok_or_else(|| sin_una_vez().into_owned())?), cx);
        Ok(())
    }

    pub fn le_niegan(&mut self, id: &str, porque: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.permisos.front().filter(|permiso| permiso.id == id).ok_or_else(ya_no)?;
        self.contestan(Respuesta::No(porque.trim().into()), cx);
        Ok(())
    }

    pub fn le_responden(&mut self, id: &str, elegidas: &[Elegido], cx: &mut Context<Self>) -> Result<(), String> {
        let permiso = self.permisos.front().filter(|permiso| permiso.id == id).ok_or_else(ya_no)?;
        let ClasePermiso::Preguntas(preguntas) = &permiso.clase else { return Err(ya_no()) };
        let respuestas = en_palabras(preguntas, elegidas).ok_or_else(|| t!("phone_chat.missing_answer").into_owned())?;
        self.contestan(Respuesta::Respuestas(respuestas), cx);
        Ok(())
    }

    /// Como `contesta`, pero sin quitarle el teclado a quien esté escribiendo en el ordenador.
    fn contestan(&mut self, respuesta: Respuesta, cx: &mut Context<Self>) {
        if let Some(permiso) = self.permisos.pop_front() {
            self.responde(permiso, respuesta, cx);
        }
        self.siguiente_permiso(cx);
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use serde_json::{Value, json};

    use super::{LETRAS, Vista, de_claves, delicado, en_palabras, largo, para_ver, sin_una_vez};
    use crate::enlace::habla::{self, Elegido};
    use crate::motor::{ClaseOpcion, ClasePermiso, Opcion, OpcionPermiso, Permiso, Pregunta};

    fn permiso(herramienta: &str, entrada: Value, delicado: bool) -> Permiso {
        Permiso {
            paso: None,
            id: "p1".into(),
            herramienta: herramienta.into(),
            entrada,
            opciones: vec![
                OpcionPermiso::nueva("todo", "Always allow", ClaseOpcion::PermitirSiempre),
                OpcionPermiso::nueva("si", "Allow", ClaseOpcion::Permitir),
                OpcionPermiso::nueva("no", "No", ClaseOpcion::Negar),
            ],
            clase: ClasePermiso::Accion,
            de: None,
            avisos: vec![],
            delicado,
            held: false,
            para_contestar: Value::Null,
        }
    }

    fn se_ve(permiso: &Permiso) -> habla::Permiso {
        let vista = Vista::de("Claude", permiso, &[], Path::new("C:/pan"));
        para_ver("Claude", permiso, Some(&vista), 0, true)
    }

    #[test]
    fn a_lo_normal_se_puede_decir_que_si_una_vez() {
        let sale = se_ve(&permiso("Bash", json!({"command": "npm test", "description": "Pasa las pruebas"}), false));
        assert_eq!(sale.solo_en_el_ordenador, None);
        assert_eq!((sale.titulo.as_str(), sale.texto.as_str()), ("Claude wants to run this", "npm test"));
        assert_eq!((sale.si.as_str(), sale.no.as_str()), ("Allow", "No"));
        // El «siempre» no llega ni a enseñarse.
        assert!(!serde_json::to_string(&sale).unwrap().to_lowercase().contains("always"));
    }

    #[test]
    fn a_lo_delicado_y_a_un_env_no() {
        assert_eq!(se_ve(&permiso("Bash", json!({"command": "rm -rf horno"}), true)).solo_en_el_ordenador, Some(delicado()));
        let sale = se_ve(&permiso("Write", json!({"file_path": "C:/pan/.env", "content": "HORNO=caliente"}), false));
        assert_eq!(sale.solo_en_el_ordenador, Some(de_claves()));
        assert!(!serde_json::to_string(&sale).unwrap().contains("caliente"));
    }

    #[test]
    fn a_lo_que_no_se_ve_entero_no() {
        let larga = "echo pan\n".repeat(LETRAS);
        let sale = se_ve(&permiso("Bash", json!({"command": larga}), false));
        assert_eq!((sale.solo_en_el_ordenador, sale.cortado), (Some(largo()), true));
        let mirando = para_ver("Claude", &permiso("Edit", json!({}), false), None, 2, true);
        assert!(mirando.mirando && mirando.quedan == 2);
    }

    #[test]
    fn si_solo_hay_un_siempre_no() {
        let mut solo = permiso("Bash", json!({"command": "ls"}), false);
        solo.opciones.remove(1);
        assert_eq!(se_ve(&solo).solo_en_el_ordenador, Some(sin_una_vez()));
    }

    #[test]
    fn las_preguntas_se_contestan_con_lo_que_hay_o_a_mano() {
        let opcion = |nombre: &str| Opcion { valor: nombre.to_lowercase(), nombre: nombre.into(), detalle: String::new() };
        let pregunta = |varias| Pregunta { texto: "¿Cuál?".into(), opciones: vec![opcion("Pan"), opcion("Bollo")], varias };
        let elige = |opciones: &[usize], escrito: &str| Elegido { opciones: opciones.to_vec(), escrito: escrito.into() };
        let dos = [pregunta(false), pregunta(true)];
        let dice = |una, otra| en_palabras(&dos, &[una, otra]);
        assert_eq!(dice(elige(&[0], ""), elige(&[1, 0, 1], "")), Some(vec!["pan".into(), "pan, bollo".into()]));
        assert_eq!(dice(elige(&[], " tarta "), elige(&[1], "")), Some(vec!["tarta".into(), "bollo".into()]));
        assert_eq!(dice(elige(&[], " "), elige(&[1], "")), None, "falta una");
        assert_eq!(dice(elige(&[0, 1], ""), elige(&[1], "")), None, "dos donde va una");
        assert_eq!(dice(elige(&[9], ""), elige(&[1], "")), None, "una que no hay");
        assert_eq!(en_palabras(&dos, &[elige(&[0], "")]), None);
    }
}
