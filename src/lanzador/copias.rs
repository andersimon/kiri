//! Si al empezar cada IA va en una copia del proyecto: lo que se dice debajo del cuadro, con su interruptor.

use std::path::{Path, PathBuf};

use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{AvisoLanzador, Lanzador};
use crate::copias::{self, Cabida};
use crate::piezas::peso_en;
use crate::taller::enumera_en;
use crate::tema::ConTintes as _;

/// Lo que se sabe y lo que se ha elegido.
#[derive(Default)]
pub struct AlEmpezar {
    /// La última vez que se empezó con varias se quitó: la próxima, viene quitado.
    pub sin_ellas: bool,
    /// Los proyectos en los que cada copia lleva sus claves.
    pub con_claves: Vec<PathBuf>,
    /// Lo elegido con una sola IA. Si no se dice nada, va en la carpeta de siempre.
    con_una: bool,
    /// Lo elegido con varias, si se ha tocado.
    con_varias: Option<bool>,
    /// De qué carpeta se ha mirado, y qué ha salido.
    mirada: Option<(PathBuf, Result<Cabida, String>)>,
    mirando: bool,
    /// Se ha pedido empezar antes de saber si se puede.
    espera: bool,
    va_por: Option<String>,
    fallo: Option<String>,
}

impl AlEmpezar {
    fn de(&self, carpeta: Option<&Path>) -> Option<&Result<Cabida, String>> {
        self.mirada.as_ref().filter(|(mirada, _)| Some(mirada.as_path()) == carpeta).map(|(_, cabida)| cabida)
    }

    /// Si van en copias, con lo elegido y lo que se sabe de esa carpeta.
    pub fn van(&self, cuantas: usize, carpeta: Option<&Path>) -> bool {
        let Some(Ok(cabida)) = self.de(carpeta) else { return false };
        cabida.caben(cuantas) && self.se_quiere(cuantas, cabida.holgadas(cuantas))
    }

    fn se_quiere(&self, cuantas: usize, holgadas: bool) -> bool {
        match cuantas {
            0 => false,
            1 => self.con_una,
            _ => self.con_varias.unwrap_or(!self.sin_ellas && holgadas),
        }
    }

    pub fn llevan_las_claves(&self, carpeta: &Path) -> bool {
        self.con_claves.iter().any(|una| una == carpeta)
    }

    /// Hay que esperar a saber si se puede: empezarlas juntas sin decirlo sería lo que no se ha pedido.
    pub fn hay_que_esperar(&mut self, cuantas: usize, carpeta: Option<&Path>) -> bool {
        self.espera = cuantas > 1 && self.de(carpeta).is_none() && self.se_quiere(cuantas, true);
        self.espera
    }

    /// Lo que se está haciendo antes de empezar, para el botón.
    pub fn en_ello(&self) -> Option<String> {
        self.va_por.clone().or_else(|| self.espera.then(|| t!("start.checking_folder").into_owned()))
    }
}

impl Lanzador {
    /// Tarda lo que tarde git: con miles de archivos, un par de segundos.
    pub(super) fn mira_si_hay_copias(&mut self, cx: &mut Context<Self>) {
        let Some(carpeta) = self.proyecto.clone() else { return };
        if self.copias.mirando {
            return;
        }
        self.copias.mirando = true;
        let mira = cx.background_spawn({
            let carpeta = carpeta.clone();
            async move { copias::se_puede(&carpeta) }
        });
        cx.spawn(async move |este, cx| {
            let cabida = mira.await;
            este.update(cx, |este, cx| {
                este.copias.mirando = false;
                if este.proyecto.as_ref() != Some(&carpeta) {
                    return este.mira_si_hay_copias(cx);
                }
                let no_hay = cabida.is_err();
                este.copias.mirada = Some((carpeta, cabida));
                // Si al final no van en copias aunque se pudiera, se para para que lo vea antes.
                let sigue = no_hay || este.copias.van(este.quienes(cx).len(), este.proyecto.as_deref());
                if std::mem::take(&mut este.copias.espera) && sigue {
                    let este = cx.entity();
                    cx.defer(move |cx| {
                        let cual = este.entity_id();
                        cx.with_window(cual, |window, cx| este.update(cx, |este, cx| este.empieza(window, cx)));
                    });
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Si no se podía, puede haber cambiado: se ha hecho sitio, o ahora hay git.
    pub(super) fn repasa_si_hay_copias(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.copias.de(self.proyecto.as_deref()), Some(Ok(_))) {
            self.mira_si_hay_copias(cx);
        }
    }

    pub fn va_por(&mut self, dice: String, cx: &mut Context<Self>) {
        self.copias.va_por = Some(dice);
        self.copias.fallo = None;
        cx.notify();
    }

    /// Las copias están y las IA en marcha: ya se puede vaciar el cuadro.
    pub fn ha_empezado(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.vacia(window, cx);
        // Hay menos sitio en el disco que antes.
        self.mira_si_hay_copias(cx);
    }

    pub(super) fn vacia(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.copias.va_por, self.copias.fallo, self.copias.con_una) = (None, None, false);
        self.adjuntos.clear();
        self.entrada.update(cx, |entrada, cx| entrada.set_value("", window, cx));
        self.preparador.update(cx, |preparador, cx| preparador.olvida(cx));
        self.vuelve_del_lobo(cx);
        self.vuelve_a_la_cuenta(cx);
        cx.notify();
    }

    pub fn no_ha_podido(&mut self, porque: String, cx: &mut Context<Self>) {
        self.copias.va_por = None;
        self.copias.fallo = Some(porque);
        cx.notify();
    }

    fn elige_copias(&mut self, si: bool, cx: &mut Context<Self>) {
        self.copias.fallo = None;
        if self.quienes(cx).len() > 1 {
            self.copias.con_varias = Some(si);
            self.copias.sin_ellas = !si;
            cx.emit(AvisoLanzador::Gustos);
        } else {
            self.copias.con_una = si;
        }
        cx.notify();
    }

    fn elige_claves(&mut self, si: bool, cx: &mut Context<Self>) {
        let Some(proyecto) = self.proyecto.clone() else { return };
        self.copias.con_claves.retain(|uno| *uno != proyecto);
        if si {
            self.copias.con_claves.push(proyecto);
        }
        cx.emit(AvisoLanzador::Gustos);
        cx.notify();
    }

    pub(super) fn las_copias(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = cx.t();
        let cuantas = self.quienes(cx).len();
        if cuantas == 0 || self.proyecto.is_none() {
            return None;
        }
        // Mientras se mira si se puede ya sale, sin dejarse pulsar: así no aparece luego empujando lo de abajo.
        let cabida = self.copias.de(self.proyecto.as_deref());
        let van = match cabida {
            Some(_) => self.copias.van(cuantas, self.proyecto.as_deref()),
            None => self.copias.se_quiere(cuantas, true),
        };
        let se_ofrece = cabida.is_none_or(|cabida| cabida.as_ref().is_ok_and(|cabida| cabida.caben(cuantas)));
        let nombre = if cuantas > 1 { t!("copies.each_own") } else { t!("copies.one") };
        let interruptor = se_ofrece.then(|| {
            Switch::new("en-copias")
                .small()
                .checked(van)
                .label(nombre.into_owned())
                .disabled(cabida.is_none() || self.copias.en_ello().is_some())
                .on_click(cx.listener(|este, si: &bool, _, cx| este.elige_copias(*si, cx)))
        });
        let las_llevan = self.proyecto.as_deref().is_some_and(|proyecto| self.copias.llevan_las_claves(proyecto));
        let suyas = cabida.and_then(|cabida| cabida.as_ref().ok()).map(|cabida| cabida.claves.as_slice());
        let claves = suyas.filter(|claves| van && !claves.is_empty()).map(|claves| {
            Switch::new("con-claves")
                .small()
                .checked(las_llevan)
                .label(t!("copies.with_keys", names = enumera_en(claves, &crate::i18n::current())).into_owned())
                .disabled(self.copias.en_ello().is_some())
                .on_click(cx.listener(|este, si: &bool, _, cx| este.elige_claves(*si, cx)))
        });
        let fallo = self.copias.fallo.as_ref().map(|porque| {
            div().text_color(t.grana()).child(t!("copies.not_started", why = porque).into_owned())
        });
        Some(
            div()
                .v_flex()
                .gap_1p5()
                .text_sm()
                .text_color(t.lana_tenue())
                .children(interruptor.map(|interruptor| div().h_flex().text_color(t.lana_media()).child(interruptor)))
                .children(claves.map(|claves| div().h_flex().text_color(t.lana_media()).child(claves)))
                .children(cabida.and_then(|cabida| explica(cuantas, van, las_llevan, cabida)).map(|dicho| div().child(dicho)))
                .children(fallo),
        )
    }
}

/// Lo que pasa con lo que está puesto, y por qué si no se puede elegir.
fn explica(cuantas: usize, van: bool, con_claves: bool, cabida: &Result<Cabida, String>) -> Option<String> {
    let varias = cuantas > 1;
    let locale = crate::i18n::current();
    let no_se_puede = |porque: &str| match varias {
        true => t!("copies.cannot_each", why = porque).into_owned(),
        false => t!("copies.cannot_here", why = porque).into_owned(),
    };
    let cabida = match cabida {
        Ok(cabida) => cabida,
        Err(porque) => return Some(no_se_puede(porque)),
    };
    let (size, free) = (peso_en(cabida.ocupa, &locale), peso_en(cabida.libre, &locale));
    if !cabida.caben(cuantas) {
        let porque = match varias {
            true => t!("copies.each_takes", size = size, free = free),
            false => t!("copies.takes", size = size, free = free),
        };
        return Some(no_se_puede(&porque));
    }
    let mut dicho = match (varias, van) {
        (true, true) => t!("copies.apart"),
        (false, true) => t!("copies.one_apart"),
        (true, false) => t!("copies.together"),
        (false, false) => return None,
    }
    .into_owned();
    let es_clave = |nombre: &&String| cabida.claves.iter().any(|ruta| ruta.rsplit('/').next() == Some(nombre));
    let sin: Vec<String> = cabida.sin.iter().filter(|nombre| !(con_claves && es_clave(nombre))).cloned().collect();
    if van && !sin.is_empty() {
        let names = enumera_en(&sin, &locale);
        let missing = match sin.len() {
            1 => t!("copies.missing_one", names = names),
            _ => t!("copies.missing_many", names = names),
        };
        dicho = format!("{dicho} {missing}");
    }
    if van && !cabida.vienen.is_empty() {
        let names = enumera_en(&cabida.vienen, &locale);
        let comes = match cabida.vienen.len() {
            1 => t!("copies.comes_one", names = names),
            _ => t!("copies.comes_many", names = names),
        };
        dicho = format!("{dicho} {comes}");
    }
    if !cabida.holgadas(cuantas) {
        dicho = format!("{dicho} {}", t!("copies.each_copy", size = size, free = free));
    }
    Some(dicho)
}

#[cfg(test)]
mod pruebas {
    use std::path::Path;

    use super::{AlEmpezar, explica};
    use crate::copias::Cabida;

    const GB: u64 = 1_000_000_000;

    fn con(ocupa: u64, libre: u64) -> AlEmpezar {
        let cabida = Cabida { ocupa, libre, sin: vec![".env".into(), "node_modules".into()], ..Default::default() };
        AlEmpezar { mirada: Some(("C:/pan".into(), Ok(cabida))), ..Default::default() }
    }

    fn van(copias: &AlEmpezar, cuantas: usize) -> bool {
        copias.van(cuantas, Some(Path::new("C:/pan")))
    }

    #[test]
    fn con_varias_viene_puesto_y_con_una_no() {
        let mut copias = con(GB / 100, 50 * GB);
        assert!(!van(&copias, 0) && !van(&copias, 1) && van(&copias, 2) && van(&copias, 3));
        copias.con_una = true;
        assert!(van(&copias, 1));
        // Si se quitó la última vez, viene quitado hasta que se vuelva a poner.
        copias.sin_ellas = true;
        assert!(!van(&copias, 2));
        copias.con_varias = Some(true);
        assert!(van(&copias, 2));
        // Y de otra carpeta no se sabe nada.
        assert!(!copias.van(2, Some(Path::new("C:/otra"))) && !copias.van(2, None));
    }

    #[test]
    fn si_se_llevan_medio_disco_no_viene_puesto_y_si_no_caben_no_se_puede() {
        let mut copias = con(3 * GB, 12 * GB);
        assert!(van(&copias, 2) && !van(&copias, 3));
        copias.con_varias = Some(true);
        assert!(van(&copias, 3) && !van(&copias, 4));
    }

    #[test]
    fn no_empieza_antes_de_saber_si_se_puede() {
        let carpeta = Some(Path::new("C:/pan"));
        let mut sin_mirar = AlEmpezar::default();
        assert!(sin_mirar.hay_que_esperar(2, carpeta) && sin_mirar.en_ello().is_some());
        assert!(!sin_mirar.hay_que_esperar(1, carpeta) && sin_mirar.en_ello().is_none());
        sin_mirar.sin_ellas = true;
        assert!(!sin_mirar.hay_que_esperar(2, carpeta));
        assert!(!con(GB, 50 * GB).hay_que_esperar(2, carpeta));
    }

    #[test]
    fn dice_lo_que_pasa_en_cada_caso() {
        let cabida = |ocupa, libre, sin: &[&str]| {
            Ok(Cabida { ocupa, libre, sin: sin.iter().map(ToString::to_string).collect(), ..Default::default() })
        };
        let pequena = cabida(GB / 100, 50 * GB, &[".env", "node_modules"]);
        let dice = |cuantas, van, cabida: &_| explica(cuantas, van, false, cabida).unwrap_or_default();
        assert_eq!(
            dice(3, true, &pequena),
            "They work at the same time, each on its own files. Your folder isn't touched until you keep one. The copy \
             won't have \".env\" and \"node_modules\": git doesn't track them."
        );
        assert_eq!(
            dice(1, true, &cabida(GB / 100, 50 * GB, &[".env"])),
            "Your folder isn't touched until you keep its changes. The copy won't have \".env\": git doesn't track it."
        );
        assert_eq!(dice(1, false, &pequena), "");
        assert_eq!(
            dice(3, false, &cabida(3_500_000_000, 12 * GB, &[])),
            "They all work in your folder at once: if two change the same file, they overwrite each other. Each copy \
             takes 3.5 GB and the disk has 12 GB left."
        );
        assert_eq!(
            dice(1, false, &Err("this folder doesn't use git".into())),
            "You can't work in a copy here, because this folder doesn't use git."
        );
        assert_eq!(
            dice(2, false, &cabida(8 * GB, 12 * GB, &[])),
            "They can't each get a copy, because each one takes 8.0 GB and the disk has 12 GB left. They all work in it \
             at once: better if only one changes files."
        );
    }

    #[test]
    fn dice_lo_que_llevan_las_copias_de_lo_que_git_no_sigue() {
        let nombres = |cuales: &[&str]| cuales.iter().map(ToString::to_string).collect::<Vec<_>>();
        let cabida = Ok(Cabida {
            ocupa: GB / 100,
            libre: 50 * GB,
            sin: nombres(&[".env", ".env.local", "node_modules"]),
            vienen: nombres(&["ajustes/mios.json"]),
            claves: nombres(&[".env", "web/.env.local"]),
        });
        let dice = |van, con_claves| explica(1, van, con_claves, &cabida).unwrap_or_default();
        assert_eq!(
            dice(true, true),
            "Your folder isn't touched until you keep its changes. The copy won't have \"node_modules\": git doesn't \
             track it. \"ajustes/mios.json\" does come along: it's listed in \".worktreeinclude\"."
        );
        assert!(dice(true, false).contains("won't have \".env\", \".env.local\" and \"node_modules\""), "{}", dice(true, false));
        assert_eq!(dice(false, true), "");
    }

    #[test]
    fn las_claves_se_recuerdan_en_cada_proyecto() {
        let copias = AlEmpezar { con_claves: vec!["C:/pan".into()], ..Default::default() };
        assert!(copias.llevan_las_claves(Path::new("C:/pan")) && !copias.llevan_las_claves(Path::new("C:/otra")));
    }
}
