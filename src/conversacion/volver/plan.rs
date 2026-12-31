//! Lo que va a pasar al volver a un mensaje, listo para enseñarlo, y lo que después hay que contarle a la IA: ella no
//! ve lo que se ha dejado de recordar, pero en el disco puede seguir estando.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use gpui_kit::{FocusHandle, Image, ImageFormat};
use rust_i18n::t;

use super::super::Adjunto;
use super::Que;
use super::commands::ByCommand;
use crate::charla::{Paso, Pieza};
use crate::guardado::HiloGuardado;
use crate::historial;
use crate::motor::herramienta::{Clase, describe};
use crate::piezas::ruta_corta;
use crate::volver::antes::{own_number, repeated};
use crate::volver::copia::Copia;
use crate::volver::diario::los_que_nombra;
use crate::volver::learned::same_files;
use crate::volver::programa::{AQuien, NoVuelve};
use crate::volver::punto::{self, Hecho, Punto, mismo};
use crate::volver::copia::behind_a_link;
use crate::volver::vuelve::{Archivo, Quien, Vuelto, los_de_kiri, que_volveria};
use crate::volver::{Corte, Tramo};

pub fn ya_no() -> String {
    t!("back.message_gone").into_owned()
}

fn sin_copias() -> String {
    t!("back.files.no_copies").into_owned()
}

fn sin_cambios() -> String {
    t!("back.files.unchanged").into_owned()
}

pub struct Plan {
    pub numero: String,
    pub texto: String,
    /// Cuántos mensajes de la persona dejan de estar.
    pub se_van: usize,
    /// En qué conversación está ese mensaje, por dónde se corta y las que hay antes.
    pub sesion: String,
    pub corte: Corte,
    pub antes: Vec<Tramo>,
    pub shown_from: Option<String>,
    pub imagenes: Vec<Adjunto>,
    pub archivos: Vec<Archivo>,
    /// Quién los devuelve. Sin nadie, no hay archivos que devolver, y se dice por qué.
    pub quien: Option<Quien>,
    pub sin_archivos: Option<String>,
    pub hecho: Hecho,
    /// La IA no sabe olvidar solo el final: empieza otra conversación, y lo de antes se le cuenta por escrito.
    pub se_le_cuenta: bool,
    /// De los que han cambiado después, los que la persona quiere que vuelvan igualmente.
    pub tambien: HashSet<PathBuf>,
    /// Lo que está desplegado: un archivo, o lo que no se deshace.
    pub abierto: Option<usize>,
    pub ve_lo_hecho: bool,
    pub foco: Option<FocusHandle>,
    pub desde: Option<Instant>,
    /// The note of what the attempt left learned, once the AI has written it: it goes under the message.
    pub learned: Option<String>,
    /// A line on the card about that note, and whether it says something failed.
    pub says: Option<(String, bool)>,
    /// What changed besides the AI's own edits, and what of it the person has ticked.
    pub commands: ByCommand,
}

impl Plan {
    /// Con lo hablado. Los archivos vienen después, si se sabe cómo estaban.
    pub fn sin_archivos(numero: String, texto: String, se_van: usize, corte: Corte, hilo: &HiloGuardado) -> Self {
        Self {
            numero,
            texto,
            se_van,
            sesion: hilo.sesion.clone().unwrap_or_default(),
            corte,
            antes: hilo.antes.clone(),
            shown_from: hilo.shown_from.clone(),
            imagenes: vec![],
            archivos: vec![],
            quien: None,
            sin_archivos: Some(t!("back.files.cannot", ai = hilo.ia.nombre()).into_owned()),
            hecho: Hecho::default(),
            se_le_cuenta: false,
            tambien: HashSet::new(),
            abierto: None,
            ve_lo_hecho: false,
            foco: None,
            desde: None,
            learned: None,
            says: None,
            commands: ByCommand::Looking,
        }
    }

    /// What the main button of the card puts back.
    pub fn primary(&self) -> Que {
        if self.brings_files_back() { Que::Todo } else { Que::Hablado }
    }

    /// Whether `now`, looked at again, would still do what the card showed.
    pub fn still_as_shown(&self, now: &Plan) -> bool {
        self.sesion == now.sesion && self.quien.is_some() == now.quien.is_some() && same_files(&self.archivos, &now.archivos)
    }

    /// Con lo que kiri ha ido apuntando. `piezas` es lo hablado desde ese mensaje: si ahí consta un archivo que en lo
    /// apuntado no está, es que no se pudo apuntar, y hay que decirlo.
    pub fn con_lo_apuntado(self, punto: Option<Punto>, copias: &Path, piezas: &[Pieza], proyecto: &Path) -> Self {
        let Some(punto) = punto else {
            return Self { sin_archivos: Some(t!("back.files.not_noted").into_owned()), ..self };
        };
        let mut hecho = punto.hecho;
        let (archivos, no) = los_de_kiri(&punto.archivos, &hecho.archivos, copias, proyecto);
        (hecho.linked, hecho.archivos) = no.into_iter().partition(|ruta| behind_a_link(ruta, proyecto));
        for ruta in los_que_ha_cambiado(piezas, proyecto) {
            let noted = punto.archivos.iter().map(|uno| &uno.ruta).chain(&hecho.archivos).chain(&hecho.linked);
            let consta = noted.into_iter().any(|otra| mismo(otra, &ruta));
            if !consta {
                hecho.archivos.push(ruta);
            }
        }
        let sin_archivos = match (archivos.is_empty(), punto.archivos.is_empty(), hecho.archivos.is_empty()) {
            (false, ..) => None,
            _ if !hecho.linked.is_empty() => Some(t!("back.files.linked").into_owned()),
            (_, _, false) => Some(t!("back.files.unknown").into_owned()),
            (_, false, _) => Some(t!("back.files.already").into_owned()),
            _ => Some(sin_cambios()),
        };
        Self { archivos, hecho, quien: Some(Quien::Kiri), sin_archivos, ..self }
    }

    /// Que ese vuelva también, o que se quede, con los otros sitios por los que ha pasado.
    pub fn cambia_de_idea(&mut self, ruta: &Path) {
        let con = self.archivos.iter().find(|archivo| archivo.ruta == ruta).map(|archivo| archivo.con.clone()).unwrap_or_default();
        let vuelve = !self.tambien.contains(ruta);
        let juntos = self.archivos.iter().map(|archivo| &archivo.ruta).filter(|otra| *otra == ruta || con.iter().any(|con| mismo(con, otra)));
        for uno in juntos.cloned().collect::<Vec<_>>() {
            if vuelve { self.tambien.insert(uno) } else { self.tambien.remove(&uno) };
        }
    }

    /// Los que no vuelven: alguien los ha cambiado después, y la persona no ha dicho que sí.
    pub fn se_quedan(&self) -> Vec<PathBuf> {
        let suyos = self.archivos.iter().filter(|archivo| archivo.otra_mano && !self.tambien.contains(&archivo.ruta));
        suyos.map(|archivo| archivo.ruta.clone()).collect()
    }

    pub fn cuantos_vuelven(&self) -> usize {
        self.archivos.len() - self.se_quedan().len()
    }

    /// Whether going back would write any file: one of the AI's, or one the person has ticked.
    pub fn brings_files_back(&self) -> bool {
        self.cuantos_vuelven() > 0 || !self.commands.files().is_empty()
    }

    /// Lo que la IA tiene que saber antes del mensaje siguiente. Nada, si lo que recuerda cuadra con lo que hay.
    pub fn nota(&self, que: Que, vuelto: &Vuelto, proyecto: &Path) -> Option<String> {
        const MIRA: &str = "Check how each file looks before changing it.";
        if que == Que::Archivos {
            let cuales = enumera(&vuelto.archivos, proyecto, 20);
            return (!cuales.is_empty()).then(|| {
                let message = super::short_line(&self.texto);
                let which = match message.is_empty() {
                    true => "an earlier message of theirs".to_string(),
                    false => format!("their message \"{message}\""),
                };
                format!(
                    "The person has put these files back to how they were before {which}: {cuales}. What you \
                     remember about them is no longer true. {MIRA}"
                )
            });
        }
        let suyos = self.archivos.iter().map(|archivo| &archivo.ruta).chain(&self.hecho.archivos).chain(&self.hecho.linked);
        let no_han_vuelto: Vec<PathBuf> = suyos.filter(|ruta| !vuelto.archivos.contains(ruta)).cloned().collect();
        let mut dice = vec![];
        // Those the person ticked, which were not among the AI's own.
        let ticked: Vec<PathBuf> = vuelto.archivos.iter().filter(|ruta| !self.archivos.iter().any(|one| one.ruta == **ruta)).cloned().collect();
        if !ticked.is_empty() {
            let which = enumera(&ticked, proyecto, 20);
            dice.push(format!("The person also put these back to how they were then: {which}."));
        }
        if !no_han_vuelto.is_empty() {
            dice.push(format!("These stay as they ended up afterwards: {}.", enumera(&no_han_vuelto, proyecto, 20)));
        } else if self.quien.is_none() {
            // Sin copias no se sabe cuáles eran.
            dice.push("The files did not go back: they stay as they ended up afterwards.".into());
        }
        if !self.hecho.solo_archivos() {
            dice.push(match ticked.is_empty() {
                true => "What was done with console commands, with agents or in other programs stays done.".into(),
                false => "Anything else done with console commands, with agents or in other programs stays done.".into(),
            });
        }
        (!dice.is_empty()).then(|| {
            format!("The person has gone back to this point of the conversation and you no longer see what came after it. {} {MIRA}", dice.join(" "))
        })
    }
}

/// Lo que se le dice a la IA de un hilo que sale de la mitad de otro.
pub const SIGUE_APARTE: &str = "This conversation carries on from another one from this point, and that one has carried \
     on its own way in the same folder. The files may not be as you remember them: check them before changing them.";

fn enumera(rutas: &[PathBuf], proyecto: &Path, tope: usize) -> String {
    let nombres: Vec<String> = rutas.iter().map(|ruta| ruta_corta(&ruta.to_string_lossy(), proyecto)).collect();
    match nombres.len() {
        0 => String::new(),
        1 => nombres[0].clone(),
        n if n > tope => format!("{} and {} more", nombres[..tope].join(", "), n - tope),
        n => format!("{} and {}", nombres[..n - 1].join(", "), nombres[n - 1]),
    }
}

/// Para una frase que se lee: "menu.md, bread.rs and 4 more".
pub fn nombres(rutas: &[PathBuf], proyecto: &Path) -> String {
    const TOPE: usize = 3;
    let corta = |ruta: &PathBuf| ruta_corta(&ruta.to_string_lossy(), proyecto);
    let mut dichos: Vec<String> = rutas.iter().take(TOPE).map(corta).collect();
    if rutas.len() > TOPE {
        dichos.push(t!("list.more", count = rutas.len() - TOPE).into_owned());
    }
    crate::i18n::and(&dichos, &crate::i18n::current()).into_owned()
}

/// Los que dice haber cambiado, y le ha salido bien.
fn los_que_ha_cambiado(piezas: &[Pieza], proyecto: &Path) -> Vec<PathBuf> {
    let suyos = piezas.iter().filter_map(|pieza| match pieza {
        Pieza::Paso(paso) if paso.resultado.as_ref().is_some_and(|fin| !fin.error) => Some(paso),
        _ => None,
    });
    let edita = suyos.filter(|paso| describe(&paso.nombre, &paso.entrada).clase == Clase::Edicion);
    // Alguna dice un título donde va el archivo: eso no está en el disco. De los que cuenta uno a uno no hay duda.
    let de_verdad = |paso: &Paso, ruta: &PathBuf| paso.entrada["archivos"].is_array() || ruta.is_file();
    edita.flat_map(|paso| los_que_nombra(&paso.entrada, proyecto).into_iter().filter(|ruta| de_verdad(paso, ruta))).collect()
}

/// En cuál de sus conversaciones está ese mensaje, las que hay antes de esa, y lo que apuntó Claude de él.
pub fn donde_esta(hilo: &HiloGuardado, numero: &str) -> Option<(String, Vec<Tramo>, Option<String>, Punto)> {
    // What one repeats of the one before is looked for there, where it is shown.
    let mira = |sesion: &str, shown_from: &Option<String>| {
        let path = historial::archivo_de(&hilo.proyecto, sesion)?;
        let punto = punto::lee(&path, numero).filter(|_| !repeated(&path, shown_from.as_deref(), numero))?;
        Some((shows_from(&path, shown_from.as_deref()), punto))
    };
    if let Some(sesion) = &hilo.sesion
        && let Some((shown_from, punto)) = mira(sesion, &hilo.shown_from)
    {
        return Some((sesion.clone(), hilo.antes.clone(), shown_from, punto));
    }
    hilo.antes.iter().enumerate().rev().find_map(|(ix, tramo)| {
        let (shown_from, punto) = mira(&tramo.sesion, &tramo.shown_from)?;
        Some((tramo.sesion.clone(), hilo.antes[..ix].to_vec(), shown_from, punto))
    })
}

/// From which message a conversation shows, by the number it has in it: what is cut from it will know it by that one.
pub fn shows_from(path: &Path, shown_from: Option<&str>) -> Option<String> {
    shown_from.map(|from| own_number(path, from).unwrap_or_else(|| from.into()))
}

/// Las que llevaba un mensaje, otra vez en el cuadro.
pub fn adjuntos(imagenes: &[(String, Vec<u8>)]) -> Vec<Adjunto> {
    let lista = imagenes.iter().filter_map(|(tipo, bytes)| {
        Adjunto::de_imagen(&Image::from_bytes(ImageFormat::from_mime_type(tipo)?, bytes.clone()))
    });
    lista.collect()
}

/// Lo mira todo sin tocar nada. Tarda lo que tarda Claude en abrirse: medio segundo.
pub fn piensa(hilo: &HiloGuardado, numero: &str, texto: String, se_van: usize, claude: PathBuf) -> Result<Plan, String> {
    let (sesion, antes, shown_from, punto) = donde_esta(hilo, numero).ok_or_else(ya_no)?;
    let corte = Corte { hasta: punto.hasta.clone(), antes_de: Some(numero.into()), resumio: punto.resumio.clone() };
    let mut plan = Plan {
        antes,
        shown_from,
        imagenes: adjuntos(&punto.imagenes),
        hecho: punto.hecho,
        sin_archivos: None,
        sesion: sesion.clone(),
        ..Plan::sin_archivos(numero.into(), texto, se_van, corte, hilo)
    };
    if hilo.sesion.as_ref() != Some(&sesion) {
        // Lo de después está en otra conversación: Claude solo devolvería lo que tocó en esta.
        plan.sin_archivos = Some(sin_copias());
        return Ok(plan);
    }
    let copias = historial::copias_de(&sesion).unwrap_or_default();
    let a_quien = AQuien { claude, proyecto: hilo.proyecto.clone(), sesion, numero: numero.into() };
    match que_volveria(&a_quien, &punto.archivos, &copias) {
        Ok((archivos, linked)) => {
            // Lo que cambió al volver otra vez, hace un momento, no lo ha cambiado nadie.
            let dejados: Vec<Copia> = hilo.vueltas.iter().rev().filter_map(|vuelta| Copia::abre(vuelta.copia.as_ref()?)).collect();
            plan.archivos = archivos;
            for archivo in &mut plan.archivos {
                archivo.otra_mano &= !dejados.iter().find_map(|copia| copia.sigue_igual(&archivo.ruta)).unwrap_or(false);
            }
            let why_none = || if linked.is_empty() { sin_cambios() } else { t!("back.files.linked").into_owned() };
            plan.sin_archivos = plan.archivos.is_empty().then(why_none);
            plan.hecho.linked = linked;
            plan.quien = Some(Quien::Claude(a_quien));
        }
        Err(NoVuelve::SinCopias) => plan.sin_archivos = Some(sin_copias()),
        Err(NoVuelve::Falla(porque)) => {
            plan.sin_archivos = Some(t!("back.files.not_looked", why = porque).into_owned());
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::*;

    fn plan() -> Plan {
        let hilo = json!({"id": 7, "ia": "Claude", "proyecto": "C:\\pan", "titulo": "Carta", "modo": "", "cuando": 0});
        let hilo = serde_json::from_value(hilo).unwrap();
        let mut plan = Plan::sin_archivos("m1".into(), "Haz pan".into(), 1, Corte::default(), &hilo);
        plan.archivos = ["a.md", "b.md"].map(|nombre| Archivo::de_mentira(&format!("C:\\pan\\{nombre}"), nombre == "b.md")).into();
        plan.quien = Some(Quien::Kiri);
        plan
    }

    fn vuelto(nombres: &[&str]) -> Vuelto {
        Vuelto { archivos: nombres.iter().map(|nombre| format!("C:\\pan\\{nombre}").into()).collect(), ..Vuelto::default() }
    }

    #[test]
    fn lo_que_ha_cambiado_la_persona_se_queda_si_no_dice_otra_cosa() {
        let mut plan = plan();
        assert_eq!((plan.se_quedan(), plan.cuantos_vuelven()), (vec![PathBuf::from("C:\\pan\\b.md")], 1));
        plan.tambien.insert("C:\\pan\\b.md".into());
        assert_eq!((plan.se_quedan(), plan.cuantos_vuelven()), (vec![], 2));
        // Los dos sitios de uno que se ha movido van juntos.
        plan.archivos.iter_mut().for_each(|archivo| archivo.otra_mano = true);
        plan.archivos[0].con = vec!["c:\\pan\\B.md".into()];
        plan.tambien.clear();
        plan.cambia_de_idea(Path::new("C:\\pan\\a.md"));
        assert_eq!(plan.cuantos_vuelven(), 2);
        plan.cambia_de_idea(Path::new("C:\\pan\\a.md"));
        assert_eq!(plan.cuantos_vuelven(), 0);
    }

    #[test]
    fn a_la_ia_se_le_cuenta_lo_que_no_cuadra_con_lo_que_recuerda() {
        let (mut plan, proyecto) = (plan(), Path::new("C:\\pan"));
        // Todo ha vuelto: no hay nada que contar.
        assert_eq!(plan.nota(Que::Todo, &vuelto(&["a.md", "b.md"]), proyecto), None);
        let nota = plan.nota(Que::Todo, &vuelto(&["a.md"]), proyecto).unwrap();
        assert!(nota.contains("These stay as they ended up afterwards: b.md."), "{nota}");
        let nota = plan.nota(Que::Hablado, &vuelto(&[]), proyecto).unwrap();
        assert!(nota.contains("afterwards: a.md and b.md."), "{nota}");
        let nota = plan.nota(Que::Archivos, &vuelto(&["a.md"]), proyecto).unwrap();
        assert!(nota.contains("before their message \"Haz pan\": a.md."), "{nota}");
        assert_eq!(plan.nota(Que::Archivos, &vuelto(&[]), proyecto), None);
        // One the person ticked among those a command changed: it is told too.
        let ticked = plan.nota(Que::Todo, &vuelto(&["a.md", "b.md", "made.lock"]), proyecto).unwrap();
        assert!(ticked.contains("also put these back to how they were then: made.lock."), "{ticked}");
        plan.hecho.ordenes.push("npm i".into());
        assert!(plan.nota(Que::Todo, &vuelto(&["a.md", "b.md"]), proyecto).unwrap().contains("console commands"));
        // Sin saber cuáles eran, se dice que ninguno ha vuelto.
        (plan.archivos, plan.quien) = (vec![], None);
        assert!(plan.nota(Que::Hablado, &vuelto(&[]), proyecto).unwrap().contains("The files did not go back"));
    }

    #[test]
    fn lo_que_no_se_pudo_apuntar_se_dice() {
        let casa = crate::volver::antes::pruebas::Casa::nueva("plan");
        let proyecto = casa.sitio();
        ["a.md", "no quiso.md"].iter().for_each(|nombre| std::fs::write(proyecto.join(nombre), "x").unwrap());
        let paso = |ruta: &str, error| {
            Pieza::Paso(crate::charla::Paso {
                id: ruta.into(),
                nombre: "Edit".into(),
                entrada: json!({"file_path": ruta}),
                resultado: Some(crate::charla::Fin { texto: String::new(), error }),
                ayudante: vec![],
                kept: vec![],
            })
        };
        let piezas = [paso("a.md", false), paso("no quiso.md", true), paso("Edita a.md", false)];
        let con = |punto| plan().con_lo_apuntado(punto, Path::new("no está"), &piezas, proyecto);
        let sin_nada = con(None);
        assert!(sin_nada.archivos.is_empty() || sin_nada.quien.is_some());
        assert_eq!(sin_nada.sin_archivos.as_deref(), Some("The files stay as they are: kiri didn't note how they were at that message."));
        // Hay algo apuntado de ese mensaje, pero no ese archivo.
        let coja = con(Some(Punto::default()));
        assert_eq!((coja.hecho.archivos.as_slice(), coja.sin_archivos.as_deref()), (&[proyecto.join("a.md")][..], Some("The files stay as they are: it isn't known how they were at that message.")));
        assert!(coja.nota(Que::Hablado, &vuelto(&[]), proyecto).unwrap().contains("These stay as they ended up afterwards: a.md."));
        let nada = plan().con_lo_apuntado(Some(Punto::default()), Path::new("no está"), &[], proyecto);
        assert_eq!(nada.sin_archivos.as_deref(), Some("It hasn't changed any file with its tools since that message."));
    }

    #[test]
    fn what_was_shown_still_goes_back_only_if_nothing_moved() {
        let changed = |change: fn(&mut Plan)| {
            let mut now = plan();
            change(&mut now);
            plan().still_as_shown(&now)
        };
        assert!(changed(|_| {}));
        // What the person chose on the card says nothing about the disk.
        assert!(changed(|now| now.tambien = ["C:\\pan\\b.md".into()].into()));
        assert!(!changed(|now| _ = now.archivos.pop()));
        assert!(!changed(|now| now.archivos[0].otra_mano = true));
        assert!(!changed(|now| now.quien = None));
        assert!(!changed(|now| now.sesion = "another".into()));
    }

    #[test]
    fn de_muchos_archivos_se_nombran_unos_pocos() {
        let rutas: Vec<PathBuf> = (1..=5).map(|n| format!("C:\\pan\\{n}.md").into()).collect();
        let dice = |cuantos: usize| nombres(&rutas[..cuantos], Path::new("C:\\pan"));
        assert_eq!([dice(1), dice(2), dice(5)], ["1.md", "1.md and 2.md", "1.md, 2.md, 3.md and 2 more"]);
    }
}
