//! La rama, debajo de todo: cómo va con lo de fuera, y su hoja para subirla, traer lo que falte o crear otra.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::comprobaciones::{self, Como, Una};
use super::subir::{self, Cortado, EnCurso, Rama};
use super::tocar::Dicho;
use super::{AvisoCambios, Cambios, Hoja};
use crate::piezas::{Pulsable as _, Rato, nota, rato};
use crate::tema::ConTintes as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hace {
    Sube,
    Pregunta,
    Baja,
    Crea,
}

/// Lo que se sabe de la rama y lo que se está haciendo con ella.
pub struct Subida {
    /// Aún no ha contestado git la primera vez.
    mirando: bool,
    rama: Rama,
    comprobaciones: Option<Vec<Una>>,
    nueva: Entity<InputState>,
    haciendo: Option<(Hace, EnCurso)>,
    /// Cómo ha ido lo último, en su hoja.
    dicho: Option<Dicho>,
    _oye: Subscription,
}

impl Subida {
    pub fn nueva(window: &mut Window, cx: &mut Context<Cambios>) -> Self {
        let nueva = cx.new(|cx| InputState::new(window, cx).placeholder(t!("push.new_name")));
        let _oye = cx.subscribe_in(&nueva, window, |este, _, suceso: &InputEvent, window, cx| match suceso {
            InputEvent::PressEnter { .. } => este.crea_la_rama(window, cx),
            _ => cx.notify(),
        });
        Self { mirando: true, rama: Rama::default(), comprobaciones: None, nueva, haciendo: None, dicho: None, _oye }
    }
}

/// «3 sin subir y 2 sin bajar».
fn como_va(rama: &Rama) -> String {
    let Some(destino) = &rama.destino else { return t!("push.only_here").into_owned() };
    if destino.es_nueva {
        return t!("push.not_there_yet", remote = destino.remoto).into_owned();
    }
    match (rama.sin_subir, rama.sin_bajar) {
        (0, 0) => t!("push.up_to_date"),
        (sube, 0) => t!("push.to_push", count = sube),
        (0, baja) => t!("push.to_pull", count = baja),
        (sube, baja) => t!("push.to_push_and_pull", push = sube, pull = baja),
    }
    .into_owned()
}

fn guardados(cuantos: usize) -> String {
    if cuantos == 1 { t!("push.one_commit") } else { t!("push.commits", count = cuantos) }.into_owned()
}

/// What is said when something done with the branch ends.
fn como_ha_ido(hecho: anyhow::Result<String>) -> Dicho {
    match hecho {
        Ok(dicho) => Dicho::bien(dicho),
        // Pararlo no es un fallo.
        Err(error) if error.is::<Cortado>() => Dicho::bien(error.to_string()),
        Err(error) => Dicho::mal(error),
    }
}

/// How long ago what is there was looked at.
fn mirado_dicho(cuando: u64) -> String {
    match rato(cuando) {
        Rato::Now => t!("push.checked_now"),
        Rato::Yesterday => t!("push.checked_yesterday"),
        Rato::Before(time) => t!("push.checked", time = time),
    }
    .into_owned()
}

/// La principal no se le pide a nadie que la junte: es con la que se juntan las demás.
fn es_la_principal(rama: &str) -> bool {
    ["main", "master", "trunk", "develop"].contains(&rama)
}

impl Cambios {
    pub(super) fn mira_la_rama(&mut self, cx: &mut Context<Self>) {
        let raiz = self.foto.raiz.clone();
        let mira = cx.background_spawn(async move { subir::mira(&raiz) });
        cx.spawn(async move |este, cx| {
            let rama = mira.await;
            este.update(cx, |este, cx| {
                (este.subida.rama, este.subida.mirando) = (rama, false);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn mira_las_comprobaciones(&mut self, cx: &mut Context<Self>) {
        let (raiz, rama) = (self.foto.raiz.clone(), self.subida.rama.clone());
        let mira = cx.background_spawn(async move { comprobaciones::mira(&raiz, &rama) });
        cx.spawn(async move |este, cx| {
            let todas = mira.await;
            este.update(cx, |este, cx| {
                este.subida.comprobaciones = todas;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn abre_la_rama(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.subida.dicho = None;
        self.abre_la_hoja(Hoja::Rama, window, cx);
        self.mira_la_rama(cx);
        self.mira_las_comprobaciones(cx);
    }

    /// Algo con la rama, fuera de la pantalla. Al acabar se dice cómo ha ido y se vuelve a mirar todo.
    fn con_la_rama(
        &mut self,
        que: Hace,
        haz: impl FnOnce(&std::path::Path, &EnCurso) -> anyhow::Result<String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.subida.haciendo.is_some() {
            return;
        }
        let (raiz, en_curso) = (self.foto.raiz.clone(), EnCurso::default());
        self.subida.haciendo = Some((que, en_curso.clone()));
        self.subida.dicho = None;
        let hace = cx.background_spawn(async move { haz(&raiz, &en_curso) });
        cx.spawn(async move |este, cx| {
            let hecho = hace.await;
            este.update(cx, |este, cx| {
                este.subida.haciendo = None;
                este.subida.dicho = Some(como_ha_ido(hecho));
                este.mira_la_rama(cx);
                este.mira_las_comprobaciones(cx);
                cx.emit(AvisoCambios::Guardado);
                este.repasa(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn sube(&mut self, cx: &mut Context<Self>) {
        // La que se está viendo, con el guardado hasta el que se ha dicho que se sube.
        let rama = self.subida.rama.clone();
        let Some(destino) = rama.destino.clone() else { return };
        let haz = move |raiz: &std::path::Path, en_curso: &EnCurso| {
            subir::sube(raiz, &rama, en_curso)?;
            Ok(t!("push.pushed", site = destino.en_corto(), branch = destino.rama).into_owned())
        };
        self.con_la_rama(Hace::Sube, haz, cx);
    }

    fn pregunta_alli(&mut self, cx: &mut Context<Self>) {
        let Some(destino) = self.subida.rama.destino.clone() else { return };
        self.con_la_rama(
            Hace::Pregunta,
            move |raiz, en_curso| {
                subir::pregunta(raiz, &destino, en_curso)?;
                Ok(String::new())
            },
            cx,
        );
    }

    fn baja(&mut self, cx: &mut Context<Self>) {
        let (Some(destino), cuantos) = (self.subida.rama.destino.clone(), self.subida.rama.sin_bajar) else { return };
        self.con_la_rama(
            Hace::Baja,
            move |raiz, _| {
                subir::baja(raiz, &destino)?;
                Ok(t!("push.pulled", commits = guardados(cuantos)).into_owned())
            },
            cx,
        );
    }

    fn crea_la_rama(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let escrito = self.subida.nueva.read(cx).value().to_string();
        if subir::nombre_de_rama(&escrito).is_empty() {
            return;
        }
        self.subida.nueva.update(cx, |nueva, cx| nueva.set_value("", window, cx));
        let haz = move |raiz: &std::path::Path, _: &EnCurso| {
            subir::crea(raiz, &escrito).map(|nombre| t!("push.on_branch", name = nombre).into_owned())
        };
        self.con_la_rama(Hace::Crea, haz, cx);
    }

    // -----------------------------------------------------------------------------------------
    // La franja de abajo

    pub(super) fn la_rama(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let rama = &self.subida.rama;
        let franja = div().h_flex().flex_none().gap_2().px_2().h(px(40.)).border_t_1().border_color(t.hebra()).text_sm();
        if self.subida.mirando {
            return franja;
        }
        let nombre = rama.nombre.clone().unwrap_or_else(|| t!("push.no_branch_name").into_owned());
        let por_subir = rama.ultimo.is_some() && rama.destino.as_ref().is_some_and(|destino| destino.es_nueva || rama.sin_subir > 0);
        franja
            .child(
                Button::new("la-rama")
                    .ghost()
                    .small()
                    .min_w_0()
                    .accessibility_label(t!("push.branch_state", name = nombre, state = como_va(rama)))
                    .icon(Icon::new(IconName::GitBranch))
                    .child(div().min_w_0().truncate().child(nombre))
                    .child(div().flex_none().text_xs().text_color(t.lana_tenue()).child(como_va(rama)))
                    .on_click(cx.listener(|este, _, window, cx| este.abre_la_rama(window, cx))),
            )
            .child(div().flex_1())
            .when(por_subir, |fila| {
                fila.child(
                    Button::new("subir")
                        .outline()
                        .small()
                        .label(t!("push.push_ellipsis"))
                        .tooltip(t!("push.see_first"))
                        .on_click(cx.listener(|este, _, window, cx| este.abre_la_rama(window, cx))),
                )
            })
    }

    // -----------------------------------------------------------------------------------------
    // Su hoja

    pub(super) fn la_hoja_de_la_rama(&self, cx: &mut Context<Self>) -> (String, AnyElement, Option<AnyElement>) {
        let rama = &self.subida.rama;
        let titulo = rama.nombre.as_ref().map_or_else(|| t!("push.no_branch_name"), |nombre| t!("push.branch", name = nombre)).into_owned();
        let ocupada = self.subida.haciendo.is_some();
        let dentro = div()
            .v_flex()
            .gap_4()
            .child(self.adonde_va(cx))
            .children(self.lo_que_se_sube(cx))
            .children(self.como_van_las_comprobaciones(cx))
            .child(self.otra_rama(ocupada, cx));
        (titulo, dentro.into_any_element(), self.botones_de_la_rama(cx).map(IntoElement::into_any_element))
    }

    fn adonde_va(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let rama = &self.subida.rama;
        let fila = div().v_flex().gap_1();
        let Some(destino) = &rama.destino else {
            let dicho = match rama.nombre {
                Some(_) => t!("push.no_remote"),
                None => t!("push.detached"),
            };
            return fila.text_color(t.lana_media()).child(dicho);
        };
        let mirado = rama.mirado.and_then(|cuando| cuando.duration_since(std::time::UNIX_EPOCH).ok());
        let mirado = mirado.map(|cuando| mirado_dicho(cuando.as_secs()));
        let pregunta = self.subida.haciendo.as_ref().is_some_and(|(que, _)| *que == Hace::Pregunta);
        fila.child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_x_1p5()
                .child(div().text_color(t.lana_tenue()).child(t!("push.goes_to")))
                // Si es una carpeta puede ser larga, y hay que poder leerla entera.
                .child(div().max_w_full().font_weight(FontWeight::SEMIBOLD).child(destino.en_corto()))
                .child(div().text_color(t.lana_tenue()).child(t!("push.branch_word")))
                .child(div().max_w_full().font_weight(FontWeight::SEMIBOLD).child(destino.rama.clone())),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_x_2()
                .text_color(t.lana_tenue())
                .children(mirado)
                .child(
                    Button::new("pregunta-alli")
                        .link()
                        .xsmall()
                        .label(if pregunta { t!("push.asking") } else { t!("push.ask_now") })
                        .on_click(cx.listener(|este, _, _, cx| este.pregunta_alli(cx))),
                ),
        )
    }

    fn lo_que_se_sube(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = cx.t();
        let rama = &self.subida.rama;
        let destino = rama.destino.as_ref()?;
        let dicen = rama.dicen.iter().map(|dice| {
            div()
                .flex()
                .gap_2()
                .child(div().flex_none().text_color(t.lana_tenue()).child("·"))
                .child(div().min_w_0().truncate().child(dice.clone()))
        });
        let mas = rama.sin_subir.saturating_sub(rama.dicen.len());
        let titulo = match (rama.sin_subir, destino.es_nueva) {
            (0, true) => t!("push.new_empty"),
            (cuantos, true) => t!("push.new_with", commits = guardados(cuantos)),
            (0, false) => t!("push.nothing"),
            (1, false) => t!("push.goes_one", commits = guardados(1)),
            (cuantos, false) => t!("push.goes_many", commits = guardados(cuantos)),
        }
        .into_owned();
        let sin_guardar = if rama.sin_subir > 0 { self.foto.tocados.len() } else { 0 };
        let faltan = (sin_guardar > 0).then(|| t!("push.left_out", files = super::archivos(sin_guardar)).into_owned());
        let alli = (rama.sin_bajar > 0).then(|| {
            let (commits, one) = (guardados(rama.sin_bajar), rama.sin_bajar == 1);
            match rama.sin_subir {
                0 if one => t!("push.there_one", commits = commits),
                0 => t!("push.there", commits = commits),
                _ if one => t!("push.refused_one", commits = commits),
                _ => t!("push.refused", commits = commits),
            }
            .into_owned()
        });
        Some(
            div()
                .v_flex()
                .gap_1()
                .child(titulo)
                .children(dicen)
                .children((mas > 0).then(|| div().text_color(t.lana_tenue()).child(t!("push.and_more", count = mas))))
                .children(alli.map(|alli| div().pt_1().text_color(t.lana_media()).child(alli)))
                .children(faltan.map(|faltan| div().pt_1().text_color(t.lana_tenue()).child(faltan))),
        )
    }

    fn como_van_las_comprobaciones(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = cx.t();
        let todas = self.subida.comprobaciones.as_ref()?;
        let una = |(ix, una): (usize, &Una)| {
            let (icono, color) = match una.como {
                Como::Falla => (IconName::X, t.grana()),
                Como::EnMarcha => (IconName::CircleDot, t.lana()),
                Como::Bien => (IconName::Check, t.lana_media()),
                Como::Nada => (IconName::Circle, t.lana_tenue()),
            };
            let pagina = una.pagina.clone();
            div()
                .id(("comprobacion", ix))
                .h_flex()
                .gap_2()
                .text_color(color)
                .child(Icon::new(icono).xsmall())
                .child(div().min_w_0().truncate().child(una.nombre.clone()))
                .when(!pagina.is_empty(), |fila| {
                    fila.pulsable(t!("push.open_check", name = una.nombre))
                        .cursor_pointer()
                        .hover(|fila| fila.underline())
                        .on_click(move |_, _, cx| abre_en_el_navegador(&pagina, cx))
                })
        };
        Some(
            div()
                .v_flex()
                .gap_1()
                .child(t!("push.checks", summary = comprobaciones::en_corto(todas)))
                .children(todas.iter().take(12).enumerate().map(una)),
        )
    }

    fn otra_rama(&self, ocupada: bool, cx: &mut Context<Self>) -> Div {
        let escrito = self.subida.nueva.read(cx).value();
        let quedaria = subir::nombre_de_rama(&escrito);
        let distinto = !quedaria.is_empty() && quedaria != escrito.trim();
        div()
            .v_flex()
            .gap_1()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.subida.nueva).small()))
                    .child(
                        Button::new("crea-la-rama")
                            .outline()
                            .small()
                            .label(t!("push.create"))
                            .disabled(quedaria.is_empty() || ocupada)
                            .on_click(cx.listener(|este, _, window, cx| este.crea_la_rama(window, cx))),
                    ),
            )
            .children(distinto.then(|| nota(t!("push.will_be_called", name = quedaria), cx)))
    }

    fn botones_de_la_rama(&self, cx: &mut Context<Self>) -> Option<Div> {
        let t = cx.t();
        let (rama, haciendo) = (&self.subida.rama, self.subida.haciendo.as_ref());
        let dicho = self.subida.dicho.as_ref().filter(|dicho| !dicho.texto.is_empty()).map(|dicho| {
            let color = if dicho.ha_fallado { t.grana() } else { t.lana() };
            div().w_full().text_color(color).child(dicho.texto.clone())
        });
        let fila = div().h_flex().flex_wrap().justify_end().gap_2();
        if let Some((que, en_curso)) = haciendo {
            let (dice, se_para) = match que {
                Hace::Sube => (t!("push.pushing"), true),
                Hace::Pregunta => (t!("push.asking"), true),
                Hace::Baja => (t!("push.pulling"), false),
                Hace::Crea => (t!("push.creating"), false),
            };
            let en_curso = en_curso.clone();
            let espera = t!("push.may_ask");
            return Some(
                fila.child(div().flex_1().child(dice).children((*que == Hace::Sube).then(|| nota(espera, cx)))).children(
                    se_para.then(|| Button::new("para-de-subir").outline().small().label(t!("push.stop")).on_click(move |_, _, _| en_curso.corta())),
                ),
            );
        }
        let destino = rama.destino.as_ref();
        // Con algo allí que aquí no está, git no deja: ya se ha dicho arriba.
        let hay = destino.is_some_and(|destino| destino.es_nueva || rama.sin_subir > 0);
        let por_subir = rama.ultimo.is_some() && hay && rama.sin_bajar == 0;
        let por_bajar = rama.sin_bajar > 0 && rama.sin_subir == 0;
        let pagina = destino.filter(|destino| !destino.es_nueva && !es_la_principal(&destino.rama)).and_then(|d| d.para_juntar());
        if dicho.is_none() && !por_subir && !por_bajar && pagina.is_none() {
            return None;
        }
        Some(
            fila.children(dicho)
                .children(pagina.map(|pagina| {
                    Button::new("pide-que-lo-junten")
                        .outline()
                        .small()
                        .label(t!("push.ask_merge"))
                        .tooltip(t!("push.ask_merge_tip"))
                        .on_click(move |_, _, cx| abre_en_el_navegador(&pagina, cx))
                }))
                .when(por_bajar, |fila| {
                    fila.child(
                        Button::new("baja")
                            .primary()
                            .small()
                            .label(t!("push.pull", commits = guardados(rama.sin_bajar)))
                            .on_click(cx.listener(|este, _, _, cx| este.baja(cx))),
                    )
                })
                .when(por_subir, |fila| {
                    let nombre = if rama.sin_subir > 0 {
                        t!("push.push", commits = guardados(rama.sin_subir))
                    } else {
                        t!("push.push_branch")
                    };
                    fila.child(
                        Button::new("sube").primary().small().label(nombre).on_click(cx.listener(|este, _, _, cx| este.sube(cx))),
                    )
                }),
        )
    }
}

/// En las pruebas, la dirección va a un archivo: el navegador es de quien está usando el ordenador.
fn abre_en_el_navegador(pagina: &str, cx: &mut App) {
    if cfg!(feature = "manejo") {
        std::fs::write(crate::guardado::sitio().join("abierto.txt"), pagina).ok();
    } else {
        cx.open_url(pagina);
    }
}

#[cfg(test)]
mod pruebas {
    use super::{Cortado, Rama, como_ha_ido, como_va, es_la_principal, mirado_dicho};
    use crate::cambios::subir::Destino;

    #[test]
    fn stopping_it_is_not_a_failure() {
        let stopped = como_ha_ido(Err(Cortado.into()));
        assert_eq!((stopped.texto.as_str(), stopped.ha_fallado), ("You stopped it.", false));
        assert!(como_ha_ido(Err(anyhow::anyhow!("something else"))).ha_fallado);
        assert!(!como_ha_ido(Ok("done".into())).ha_fallado);
    }

    #[test]
    fn when_it_was_looked_at_is_said_by_how_long_ago() {
        let after = |seconds| mirado_dicho(crate::piezas::ahora() - seconds);
        assert_eq!(
            [after(5), after(300), after(7_200), after(90_000), after(300_000)],
            ["Checked just now.", "Checked 5 min ago.", "Checked 2 h ago.", "Checked yesterday.", "Checked 3 days ago."]
        );
    }

    #[test]
    fn se_dice_en_corto_como_va_con_lo_de_fuera() {
        let destino = |es_nueva| {
            Some(Destino { remoto: "origin".into(), rama: "main".into(), direccion: "https://a.b/c/d".into(), es_nueva })
        };
        let con = |destino, sin_subir, sin_bajar| como_va(&Rama { destino, sin_subir, sin_bajar, ..Rama::default() });
        assert_eq!(con(None, 0, 0), "only on this computer");
        assert_eq!(con(destino(true), 3, 0), "not on origin yet");
        assert_eq!(con(destino(false), 0, 0), "up to date");
        assert_eq!(con(destino(false), 3, 0), "3 to push");
        assert_eq!(con(destino(false), 3, 2), "3 to push and 2 to pull");
        assert!(es_la_principal("main") && !es_la_principal("arreglo"));
    }
}
