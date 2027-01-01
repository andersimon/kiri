//! Volver a un mensaje de antes, y seguir desde uno en otro hilo. Antes de cambiar nada se enseña lo que va a pasar, y
//! después se puede deshacer mientras no se mande nada. Lo que lo hace, sin la pantalla, está en `crate::volver`.

mod apuntador;
mod commands;
mod plan;
pub(super) mod tarjeta;
mod writing;

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::ha_cambiado::HaCambiado;
use super::{Adjunto, AvisoHilo, Conversacion, Recado, nota, recupera};
use crate::charla::{Charla, Pieza};
use crate::copias::Copias;
use crate::guardado::{self, HiloGuardado};
use crate::handoff::busy::Restoring;
use crate::hilo::Estado;
use crate::ias::{Habla, Ia, Instaladas};
use crate::memory::{self, capture};
use crate::motor::herramienta::{primera_linea, recorta};
use crate::piezas::ahora;
use crate::tema::ConTintes as _;
use crate::{papelera, sistema};
use crate::volver::copia::{self, Copia, Deshecho, HABLADO};
use crate::volver::punto;
use crate::volver::vuelve::Vuelto;
use crate::volver::{Corte, TurnoDeAntes, turno_de_antes};

pub(super) use apuntador::Apuntador;
pub(super) use commands::TurnFiles;
use plan::{Plan, piensa};

/// Un clic o una tecla que llegan antes de esto no han podido leer la tarjeta.
pub(super) const RECIEN: Duration = Duration::from_millis(400);
/// Lo que se le cuenta por escrito a una IA que no sabe seguir una conversación a medias.
const TOPE_CONTADO: usize = 60_000;

#[derive(Default)]
pub(super) enum Volver {
    #[default]
    Nada,
    /// Se está mirando qué pasaría al volver a ese mensaje.
    Mirando(String),
    Ensena(Box<Plan>),
    /// The AI is writing what it learned, before anything goes back.
    Writes(Box<writing::Writing>),
    /// What going back to before a refresh would do.
    Back(Box<super::back::Offer>),
    /// Los archivos están yendo de un lado a otro: no se puede dejar a medias.
    EnEllo(String),
    Dice { que: String, mal: bool },
}

/// Qué vuelve atrás.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Que {
    Todo,
    Hablado,
    Archivos,
}

/// Otro hilo que sale de este, listo para ponerlo al lado. Lo hablado va aparte si no lo guarda Claude.
pub struct Aparte {
    pub hilo: HiloGuardado,
    pub hablado: Option<Vec<Pieza>>,
    pub recado: Recado,
}

/// Lo que se puede hacer desde un mensaje.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct SePuede {
    volver: bool,
    aparte: bool,
}

pub(super) fn grupo_de(ix: usize) -> SharedString {
    format!("dicho-{ix}").into()
}

/// Un mensaje, dicho en corto y sin partir palabras.
fn en_corto(texto: &str) -> String {
    let dicho = short_line(texto);
    match dicho.is_empty() {
        true => t!("back.your_message"),
        false => t!("permission.quoted", text = dicho),
    }
    .into_owned()
}

/// Its first line, cut between words.
fn short_line(texto: &str) -> String {
    let linea = primera_linea(texto);
    let mut dicho = recorta(&linea, 44);
    if dicho != linea
        && let Some((entero, _)) = dicho.trim_end_matches('…').rsplit_once(' ')
    {
        dicho = format!("{entero}…");
    }
    dicho
}

fn que_se_puede(ia: Ia, piezas: &[Pieza], ix: usize) -> SePuede {
    let Some(pieza) = piezas.get(ix) else { return SePuede::default() };
    // Entre un sitio y otro no se ha empezado de nuevo.
    let seguido = |hasta: usize| !piezas[ix..hasta].iter().any(Pieza::is_new_session);
    let de_ahora = seguido(piezas.len());
    match (ia.ficha().habla, pieza) {
        // Claude apunta esa orden detrás del resumen: volver a ella no sería volver a antes.
        (Habla::Claude, Pieza::Persona { texto, .. }) if texto.starts_with("/compact") => SePuede::default(),
        (Habla::Claude, Pieza::Persona { numero, .. }) => SePuede { volver: numero.is_some(), aparte: numero.is_some() },
        // Lo de antes de empezar de nuevo es de otro hilo suyo, que ya no se sabe cuál es.
        (Habla::Codex, Pieza::Persona { numero: Some(_), .. }) => {
            let sabe = de_ahora && turno_de_antes(piezas, ix) != TurnoDeAntes::NoSeSabe;
            SePuede { volver: sabe, aparte: sabe }
        }
        (Habla::Claude, Pieza::Respuesta { acabada: true, .. }) => SePuede {
            volver: false,
            aparte: match el_siguiente(piezas, ix) {
                Some((otro, numero)) => numero.is_some() && seguido(otro),
                None => de_ahora,
            },
        },
        (Habla::Codex, Pieza::Respuesta { acabada: true, .. }) => SePuede {
            volver: false,
            aparte: de_ahora
                && match el_siguiente(piezas, ix) {
                    Some((_, numero)) => numero.is_some(),
                    None => matches!(turno_de_antes(piezas, piezas.len()), TurnoDeAntes::Este(_)),
                },
        },
        // El número se lo pone kiri al mandarlo: los que no lo llevan son de un kiri que no apuntaba los archivos.
        (Habla::Comun(_), Pieza::Persona { numero, .. }) => SePuede { volver: numero.is_some(), aparte: true },
        (Habla::Comun(_), Pieza::Respuesta { acabada: true, .. }) => SePuede { volver: false, aparte: true },
        _ => SePuede::default(),
    }
}

/// El primer mensaje que empezó otro turno después de esa pieza, y su número.
fn el_siguiente(piezas: &[Pieza], ix: usize) -> Option<(usize, Option<String>)> {
    let detras = piezas.iter().enumerate().skip(ix + 1);
    let suyos = detras.filter_map(|(ix, pieza)| match pieza {
        Pieza::Persona { numero, .. } => Some((ix, numero.clone())),
        _ => None,
    });
    // Los que se escribieron a mitad son del mismo turno: se queda con él.
    let mut suyos = suyos.peekable();
    let primero = suyos.peek().cloned();
    suyos.find(|(_, numero)| numero.is_some()).or(primero)
}

impl Conversacion {
    fn se_puede(&self, ix: usize) -> SePuede {
        if self.se_ve_lo_hablado() { que_se_puede(self.hilo.ia, &self.charla.piezas, ix) } else { SePuede::default() }
    }

    /// Lo que sale sobre un mensaje de la persona al pasar por él, o al llegar con el tabulador.
    pub(super) fn que_hacer_con(&self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let puede = self.se_puede(ix);
        let Some(Pieza::Persona { texto, .. }) = self.charla.piezas.get(ix) else { return None };
        if !puede.volver && !puede.aparte {
            return None;
        }
        // To copy, the messages are drawn again off screen just to read them: asking the window for state there closes kiri.
        if self.marcado.leyendo() {
            return None;
        }
        let focos = window.use_keyed_state(("focos-de", ix), cx, |_, cx| [cx.focus_handle(), cx.focus_handle()]);
        let focos = focos.read(cx).clone();
        let con_el_teclado = focos.iter().any(|foco| foco.is_focused(window));
        let t = cx.t();
        // Hay uno en cada mensaje: a quien no ve la pantalla hay que decirle de cuál es.
        let suyo = en_corto(texto);
        let boton = |id: &'static str, icono, nombre: std::borrow::Cow<'static, str>, foco: &FocusHandle| {
            let dicho = format!("{nombre}: {suyo}");
            let boton = Button::new((id, ix)).ghost().xsmall().h_6().icon(Icon::new(icono)).label(nombre).track_focus(foco);
            boton.accessibility_label(dicho)
        };
        let volver = puede.volver.then(|| {
            boton("volver-aqui", IconName::Undo2, t!("back.here"), &focos[0])
                .tooltip(t!("back.here_tip"))
                .on_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                    este.quiere_volver(ix, clic.is_keyboard(), window, cx);
                }))
        });
        let aparte = puede.aparte.then(|| {
            boton("seguir-aparte", IconName::GitFork, t!("back.other_thread"), &focos[1])
                .tooltip(t!("back.other_thread_tip"))
                .on_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                    este.sigue_aparte(ix, clic.is_keyboard(), window, cx);
                }))
        });
        Some(
            div()
                .absolute()
                .top(px(-16.))
                .right(px(8.))
                .h_flex()
                .p(px(2.))
                .rounded(px(9.))
                .border_1()
                .border_color(t.line())
                .bg(t.base())
                .text_color(t.ink_muted())
                .when(!con_el_teclado, |caja| caja.opacity(0.).group_hover(grupo_de(ix), |caja| caja.opacity(1.)))
                .children(volver)
                .children(aparte),
        )
    }

    /// Lo mismo, en el menú del botón derecho.
    pub(super) fn al_menu(este: &WeakEntity<Self>, mut menu: PopupMenu, ix: usize, cx: &App) -> PopupMenu {
        let puede = este.read_with(cx, |este, _| este.se_puede(ix)).unwrap_or_default();
        let opcion = |nombre: std::borrow::Cow<'static, str>, icono, hace: fn(&mut Self, usize, bool, &mut Window, &mut Context<Self>)| {
            let este = este.clone();
            PopupMenuItem::new(nombre).icon(Icon::new(icono)).on_click(move |clic, window, cx| {
                este.update(cx, |este, cx| hace(este, ix, clic.is_keyboard(), window, cx)).ok();
            })
        };
        if puede.volver {
            menu = menu.item(opcion(t!("back.here"), IconName::Undo2, Self::quiere_volver));
        }
        if puede.aparte {
            menu = menu.item(opcion(t!("back.other_thread_from_here"), IconName::GitFork, Self::sigue_aparte));
        }
        if puede.volver || puede.aparte { menu.separator() } else { menu }
    }

    // -----------------------------------------------------------------------------------------
    // Volver aquí

    /// Mira qué pasaría y lo enseña. No cambia nada.
    pub(super) fn quiere_volver(&mut self, ix: usize, con_el_teclado: bool, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.volver, Volver::EnEllo(_)) || self.de_mudanza {
            return;
        }
        let Some(Pieza::Persona { texto, numero: Some(numero), .. }) = self.charla.piezas.get(ix).cloned() else { return };
        if self.ocupada() || self.waits_for_files(cx) {
            return self.dice_de_volver(t!("back.busy"), cx);
        }
        let se_van = self.charla.piezas[ix..].iter().filter(|pieza| matches!(pieza, Pieza::Persona { .. })).count();
        if self.lleva_diario() {
            // Codex sabe seguir desde un turno suyo. Las demás empiezan otra conversación.
            let (corte, se_le_cuenta) = match self.hilo.ia.ficha().habla {
                Habla::Codex => (corte_por_turnos(&self.charla.piezas, ix, numero.clone()), false),
                _ => (Some(Corte { antes_de: Some(numero.clone()), ..Corte::default() }), self.lo_que_se_le_cuenta(ix).is_some()),
            };
            let Some(corte) = corte else { return };
            let plan = Plan { se_le_cuenta, ..Plan::sin_archivos(numero, texto, se_van, corte, &self.hilo) };
            return self.mira_lo_apuntado(plan, ix, con_el_teclado, window, cx);
        }
        let Some(claude) = Instaladas::de(Ia::Claude, cx) else {
            return self.dice_de_volver(t!("chat.not_installed"), cx);
        };
        self.volver = Volver::Mirando(numero.clone());
        cx.notify();
        let (hilo, busca) = (self.hilo.clone(), numero.clone());
        let mira = cx.background_spawn(async move { piensa(&hilo, &busca, texto, se_van, claude.programa) });
        cx.spawn_in(window, async move |este, cx| {
            let plan = mira.await;
            este.update_in(cx, |este, window, cx| {
                // Si se ha cerrado, o se está mirando otro, esto ya no interesa.
                if !matches!(&este.volver, Volver::Mirando(cual) if *cual == numero) {
                    return;
                }
                match plan {
                    Ok(plan) => este.ensena_el_plan(plan, con_el_teclado, window, cx),
                    Err(porque) => este.falla_al_volver(porque, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Al plan le faltan los archivos: los sabe quien los va apuntando.
    fn mira_lo_apuntado(&mut self, plan: Plan, ix: usize, con_el_teclado: bool, window: &mut Window, cx: &mut Context<Self>) {
        let numero = plan.numero.clone();
        self.volver = Volver::Mirando(numero.clone());
        cx.notify();
        let (piezas, proyecto, busca) = (self.charla.piezas[ix..].to_vec(), self.hilo.proyecto.clone(), numero.clone());
        let (contesta, plan_hecho) = smol::channel::bounded(1);
        self.apuntador(cx).haz(move |diario| {
            let plan = plan.con_lo_apuntado(diario.punto(&busca), diario.carpeta(), &piezas, &proyecto);
            contesta.try_send(plan).ok();
        });
        cx.spawn_in(window, async move |este, cx| {
            let Ok(plan) = plan_hecho.recv().await else { return };
            este.update_in(cx, |este, window, cx| {
                if matches!(&este.volver, Volver::Mirando(cual) if *cual == numero) {
                    este.ensena_el_plan(plan, con_el_teclado, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn ensena_el_plan(&mut self, plan: Plan, con_el_teclado: bool, window: &mut Window, cx: &mut Context<Self>) {
        let foco = cx.focus_handle();
        // Con el siguiente tabulador se llega a lo que se puede elegir. Con el ratón, el teclado se queda donde estaba.
        if con_el_teclado && !self.entrada.focus_handle(cx).is_focused(window) {
            foco.focus(window, cx);
        }
        self.volver = Volver::Ensena(Box::new(Plan { foco: Some(foco), desde: Some(Instant::now()), ..plan }));
        self.looks_for_commands(cx);
        cx.notify();
    }

    fn dice_de_volver(&mut self, que: impl Into<String>, cx: &mut Context<Self>) {
        self.volver = Volver::Dice { que: que.into(), mal: false };
        cx.notify();
    }

    fn falla_al_volver(&mut self, porque: String, cx: &mut Context<Self>) {
        self.volver = Volver::Dice { que: porque, mal: true };
        cx.notify();
    }

    /// Quita lo que se esté enseñando. Devuelve si había algo que quitar.
    pub(super) fn cierra_lo_de_volver(&mut self, cx: &mut Context<Self>) -> bool {
        let habia = !matches!(self.volver, Volver::Nada | Volver::EnEllo(_));
        if habia {
            self.volver = Volver::Nada;
            cx.notify();
        }
        habia
    }

    /// Lo mismo cuando lo pide la persona: lo siguiente que escriba va al cuadro.
    pub(super) fn deja_lo_de_volver(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let habia = self.cierra_lo_de_volver(cx);
        if habia {
            self.el_teclado_al_cuadro(window, cx);
        }
        habia
    }

    /// El botón que se ha pulsado se va con lo que lo rodea: si el teclado se queda en él, no escribe en ningún sitio.
    fn el_teclado_al_cuadro(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.entrada.update(cx, |entrada, cx| entrada.focus(window, cx));
    }

    /// Ya ha visto lo que va a pasar y ha elegido.
    fn vuelve(&mut self, que: Que, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut plan) = self.takes_the_plan(cx) else { return };
        // A note kept on the card goes only with its own button.
        plan.learned = None;
        self.goes(plan, que, window, cx);
    }

    /// The plan of the card, if it has been there long enough to be read and nothing is in the way.
    fn takes_the_plan(&mut self, cx: &mut Context<Self>) -> Option<Plan> {
        let listo = matches!(&self.volver, Volver::Ensena(plan) if plan.desde.is_some_and(|desde| desde.elapsed() >= RECIEN));
        if !listo || self.ocupada() || self.de_mudanza || self.waits_for_files(cx) {
            return None;
        }
        match std::mem::take(&mut self.volver) {
            Volver::Ensena(plan) => Some(*plan),
            _ => None,
        }
    }

    fn goes(&mut self, plan: Plan, que: Que, window: &mut Window, cx: &mut Context<Self>) {
        // Ticked files are written over: not with another chat at work in that folder.
        let ticked = plan.commands.folders().filter(|_| que != Que::Hablado);
        if let Some((root, project)) = &ticked
            && self.stands_in_the_way(root, project, cx)
        {
            return;
        }
        // Going back is the person taking over.
        self.away_stopped_by_person(cx);
        self.el_teclado_al_cuadro(window, cx);
        self.suelta_el_motor();
        if que == Que::Hablado || (plan.archivos.is_empty() && ticked.is_none()) {
            return self.ha_vuelto(plan, que, Vuelto::default(), window, cx);
        }
        if !plan.archivos.is_empty() && plan.quien.is_none() {
            return;
        }
        let root = ticked.map(|(root, _)| root);
        if let Some(root) = &root {
            self.restoring = true;
            Restoring::starts(root, cx);
        }
        self.volver = Volver::EnEllo(t!("back.returning").into_owned());
        self.de_mudanza = true;
        cx.notify();
        let (id, handle) = (self.hilo.id, sistema::asa(window));
        let hace = cx.background_spawn(async move {
            let sitio = copia::sitio_para(&guardado::sitio(), id);
            let vuelto = commands::files_back(&plan, sitio, &|path, size| papelera::manda(path, size, handle));
            (plan, vuelto)
        });
        cx.spawn_in(window, async move |este, cx| {
            let (plan, vuelto) = hace.await;
            let told = este.update_in(cx, |este, window, cx| {
                este.de_mudanza = false;
                match vuelto {
                    Ok((vuelto, failed)) => {
                        este.ha_vuelto(plan, que, vuelto, window, cx);
                        if let Some(why) = failed {
                            este.falla_al_volver(why, cx);
                        }
                    }
                    Err(porque) => este.falla_al_volver(porque, cx),
                }
                if let Some(root) = &root {
                    este.restoring = false;
                    Restoring::ends(root, cx);
                }
            });
            // The chat was taken away meanwhile.
            if let (Err(_), Some(root)) = (told, &root) {
                cx.update(|_, cx| Restoring::ends(root, cx)).ok();
            }
        })
        .detach();
    }

    /// Los archivos ya están. Falta lo hablado, y apuntar cómo deshacerlo todo.
    fn ha_vuelto(&mut self, plan: Plan, que: Que, vuelto: Vuelto, window: &mut Window, cx: &mut Context<Self>) {
        let hablado = que != Que::Archivos;
        let mut vuelta = self.hilo.como_estaba(en_corto(&plan.texto));
        (vuelta.hablado, vuelta.archivos) = (hablado, vuelto.archivos.len());
        vuelta.copia = (!vuelto.archivos.is_empty()).then(|| vuelto.copia.clone());
        if hablado && self.hilo.ia != Ia::Claude {
            // De esto no hay más copia que la de kiri, y ahora se va a guardar recortado. Va con la de los archivos.
            let sitio = vuelta.copia.clone().unwrap_or_else(|| copia::sitio_para(&guardado::sitio(), self.hilo.id));
            if let Err(error) = guardado::escribe_json(&sitio.join(HABLADO), &self.charla.piezas) {
                // Los archivos ya han vuelto: sin poder deshacerlo luego, se dejan como estaban.
                let hecho = Copia::abre(&sitio).map(|copia| copia.deshace()).unwrap_or_default();
                let quedan: Vec<_> = hecho.no.into_iter().chain(hecho.tocados).collect();
                let archivos = match quedan.is_empty() {
                    true => String::new(),
                    false => {
                        let files = plan::nombres(&quedan, &self.hilo.proyecto);
                        format!(" {}", t!("back.these_did_return", files = files))
                    }
                };
                let porque = format!("{}{archivos} {error}", t!("back.not_saved"));
                self.falla_al_volver(porque, cx);
                return self.se_queda_quieta(cx);
            }
            vuelta.copia = Some(sitio);
        }
        self.hilo.vueltas.push(vuelta);
        if self.lleva_diario() && !vuelto.archivos.is_empty() {
            let copia = vuelto.copia.clone();
            // Only the AI's go into its journal: a ticked one is not an edit of its own.
            let theirs: Vec<_> = plan.archivos.iter().map(|file| file.ruta.clone()).collect();
            self.apuntador(cx).haz(move |diario| {
                if let Some(copia) = Copia::abre(&copia) {
                    diario.han_vuelto(copia.lo_vuelto().into_iter().filter(|one| theirs.contains(&one.0)).collect());
                }
            });
        }
        let nota = plan.nota(que, &vuelto, &self.hilo.proyecto);
        if hablado {
            let de_cero = plan.corte.hasta.is_none();
            let en_otra = self.hilo.sesion.as_ref() != Some(&plan.sesion);
            (self.hilo.sesion, self.hilo.antes, self.hilo.lleno) = (Some(plan.sesion.clone()), plan.antes.clone(), None);
            self.hilo.shown_from = plan.shown_from.clone().filter(|_| !de_cero);
            self.hilo.handoff = Default::default();
            self.hilo.corte = Some(plan.corte.clone());
            if de_cero {
                self.empieza_sin_saber_nada(cx);
            }
            self.recorta_lo_hablado(&plan.numero, en_otra, cx);
            if plan.se_le_cuenta {
                let contado = self.lo_que_se_le_cuenta(self.charla.piezas.len());
                self.hilo.mudado = juntas([self.hilo.mudado.take(), contado]);
            }
            self.pon_el_mensaje(&writing::for_the_box(&plan), plan.imagenes.clone(), window, cx);
            if let Some(note) = &plan.learned {
                let files: Vec<_> = plan.archivos.iter().map(|file| file.ruta.clone()).collect();
                let entry = capture::of_rewind(&plan.texto, note, &files, self.hilo.ia.nombre(), self.hilo.id);
                let project = self.hilo.proyecto.clone();
                cx.background_spawn(async move { memory::record(&project, &entry) }).detach();
            }
        }
        if let Some(nota) = nota {
            self.hilo.mudado = juntas([self.hilo.mudado.take(), Some(nota)]);
        }
        if hablado {
            self.hilo.remind_of_lock();
        }
        self.volver = if vuelto.no.is_empty() {
            Volver::Nada
        } else {
            let files = plan::nombres(&vuelto.no, &self.hilo.proyecto);
            Volver::Dice { que: t!("back.not_returned", files = files).into_owned(), mal: true }
        };
        self.enviado = Recado::default();
        self.se_queda_quieta(cx);
    }

    /// Los archivos pueden haber cambiado: quien los tenga abiertos tiene que enterarse, aunque ella ya no hiciera nada.
    pub(super) fn se_queda_quieta(&mut self, cx: &mut Context<Self>) {
        // Lo que contaba de su último turno ya no es lo que hay.
        self.ha_cambiado = HaCambiado::default();
        if self.estado == Estado::Quieta {
            cx.emit(AvisoHilo::Estado(Estado::Quieta));
        }
        self.pasa_a(Estado::Quieta, cx);
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// Lo que venía desde ese mensaje se deja de ver.
    fn recorta_lo_hablado(&mut self, numero: &str, en_otra: bool, cx: &mut Context<Self>) {
        self.agentes.de_nuevo();
        self.suggestion.forget();
        (self.desde, self.tardo) = (None, None);
        self.marcado.desmarca(cx);
        let suyo = |pieza: &Pieza| matches!(pieza, Pieza::Persona { numero: Some(otro), .. } if otro == numero);
        if let Some(ix) = self.charla.piezas.iter().rposition(suyo) {
            let quedan = self.charla.piezas[..ix].to_vec();
            self.pon_lo_hablado(quedan, cx);
        }
        // Lo que se ve es de la de antes: hay que saber por dónde va en su archivo.
        if en_otra {
            self.relee(cx);
        }
    }

    fn pon_lo_hablado(&mut self, piezas: Vec<Pieza>, cx: &mut Context<Self>) {
        let cuantas = piezas.len();
        self.charla = Charla::con(piezas);
        self.textos.clear();
        self.abiertas.retain(|ix| *ix < cuantas);
        self.turns.keep_before(cuantas);
        self.lista.update(cx, |lista, cx| {
            lista.reset(cuantas, cx);
            lista.scroll_to_end(cx);
        });
        self.guarda(cx);
    }

    /// El mensaje, en el cuadro para cambiarlo. Lo que ya hubiera escrito va detrás.
    fn pon_el_mensaje(&mut self, texto: &str, imagenes: Vec<Adjunto>, window: &mut Window, cx: &mut Context<Self>) {
        let habia = self.entrada.read(cx).value().to_string();
        let queda = if habia.trim().is_empty() { texto.to_string() } else { format!("{texto}\n\n{habia}") };
        self.adjuntos.splice(..0, imagenes);
        recupera(&queda, &self.entrada, window, cx);
        self.el_teclado_al_cuadro(window, cx);
        if let Some(vuelta) = self.hilo.vueltas.last_mut() {
            vuelta.cuadro = Some((queda, habia));
        }
    }

    /// Ya se le ha mandado algo: la conversación sigue por aquí.
    pub(super) fn ya_no_se_deshace(&mut self, cx: &mut Context<Self>) {
        self.cierra_lo_de_volver(cx);
        if !std::mem::take(&mut self.hilo.vueltas).is_empty() {
            cx.emit(AvisoHilo::Cambia);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Deshacer

    fn deshace_la_vuelta(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let free = !self.ocupada() && !self.de_mudanza && !self.away.is_taking() && !self.waits_for_files(cx);
        let Some(vuelta) = self.hilo.vueltas.last().cloned().filter(|_| free) else { return };
        self.el_teclado_al_cuadro(window, cx);
        self.suelta_el_motor();
        self.volver = Volver::EnEllo(t!("back.undoing").into_owned());
        self.de_mudanza = true;
        cx.notify();
        let deshace = cx.background_spawn(async move {
            let copia = vuelta.copia.as_deref();
            let hecho = copia.and_then(Copia::abre).map(|copia| copia.deshace()).unwrap_or_default();
            let hablado = copia.map(|sitio| guardado::mira_charla(&sitio.join(HABLADO)));
            // Si faltan las copias, hay que decirlo: los archivos se quedan como están.
            let falta = vuelta.archivos > 0 && hecho == Deshecho::default();
            (hecho, hablado.and_then(Result::ok), falta)
        });
        cx.spawn_in(window, async move |este, cx| {
            let (hecho, hablado, falta) = deshace.await;
            este.update_in(cx, |este, window, cx| este.ha_deshecho(hecho, hablado, falta, window, cx)).ok();
        })
        .detach();
    }

    fn ha_deshecho(
        &mut self,
        hecho: Deshecho,
        hablado: Option<Vec<Pieza>>,
        falta: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.de_mudanza = false;
        self.volver = Volver::Nada;
        let Some(vuelta) = self.hilo.deshaz() else { return };
        // What waited then may say something else of the lock than how it is now.
        self.hilo.remind_of_lock();
        if self.lleva_diario() && vuelta.archivos > 0 {
            self.apuntador(cx).haz(|diario| diario.deshecha());
        }
        if vuelta.hablado {
            match hablado {
                Some(piezas) if self.hilo.ia != Ia::Claude => self.pon_lo_hablado(piezas, cx),
                _ => self.relee(cx),
            }
            // Si no se ha tocado, el cuadro también queda como estaba.
            if let Some((puesto, habia)) = vuelta.cuadro
                && *self.entrada.read(cx).value() == *puesto
            {
                self.entrada.update(cx, |entrada, cx| entrada.set_value(habia, window, cx));
                self.adjuntos.clear();
            }
        }
        let nombres = |rutas: &[_]| plan::nombres(rutas, &self.hilo.proyecto);
        if falta {
            self.falla_al_volver(t!("back.copies_gone").into_owned(), cx);
        } else if !hecho.no.is_empty() {
            let que = t!("back.cannot_write", files = nombres(&hecho.no)).into_owned();
            self.falla_al_volver(que, cx);
        } else if !hecho.tocados.is_empty() {
            let que = t!("back.undone_except", files = nombres(&hecho.tocados));
            self.dice_de_volver(que, cx);
        }
        self.se_queda_quieta(cx);
    }

    // -----------------------------------------------------------------------------------------
    // Seguir desde aquí en otro hilo

    /// Desde un mensaje de la persona, con él en el cuadro por si lo quiere cambiar. Desde una respuesta, detrás de ella.
    fn sigue_aparte(&mut self, ix: usize, _: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (hasta, recado) = match self.charla.piezas.get(ix) {
            Some(Pieza::Persona { texto, .. }) => (Some(ix), Recado { texto: texto.clone(), adjuntos: vec![] }),
            Some(_) => (el_siguiente(&self.charla.piezas, ix).map(|(ix, _)| ix), Recado::default()),
            None => return,
        };
        if hasta.is_none() && self.trabaja() {
            return self.dice_de_volver(t!("back.still_answering"), cx);
        }
        let antes = &self.charla.piezas[..hasta.unwrap_or(self.charla.piezas.len())];
        let base = HiloGuardado {
            titulo: otra_via(&self.titulo()),
            // Con el de este no se sabría cuál es cuál: se queda con el suyo hasta que haya hablado más.
            titulado: Some(self.hilo.mensajes),
            titulo_a_mano: false,
            cuando: ahora(),
            borrador: String::new(),
            lleno: None,
            corte: None,
            vueltas: vec![],
            handoff: Default::default(),
            crew: None,
            crew_results: vec![],
            ..self.hilo.clone()
        };
        let numero = hasta.and_then(|ix| match &self.charla.piezas[ix] {
            Pieza::Persona { numero, .. } => numero.clone(),
            _ => None,
        });
        match self.hilo.ia.ficha().habla {
            Habla::Claude => return self.sigue_aparte_con_claude(base, numero, recado, window, cx),
            Habla::Codex => {
                let corte = match (hasta, numero) {
                    (Some(ix), Some(numero)) => corte_por_turnos(&self.charla.piezas, ix, numero),
                    // Todo lo hablado: hasta el último turno.
                    _ => match turno_de_antes(&self.charla.piezas, self.charla.piezas.len()) {
                        TurnoDeAntes::Este(turno) => Some(Corte { hasta: Some(turno), ..Corte::default() }),
                        _ => None,
                    },
                };
                let Some(corte) = corte else {
                    return self.dice_de_volver(t!("back.codex_unsure"), cx);
                };
                let mudado = lo_que_ha_de_saber(&corte, self.al_empezar(cx), base.mudado.clone());
                let mut hilo = HiloGuardado { corte: Some(corte), mudado, ..base };
                hilo.remind_of_lock();
                cx.emit(AvisoHilo::Aparte(Box::new(Aparte { hilo, hablado: Some(antes.to_vec()), recado })));
            }
            _ => {
                let contado = self.lo_que_se_le_cuenta(antes.len());
                let mut hablado = antes.to_vec();
                if contado.is_some() {
                    hablado.push(Pieza::Aviso(t!("back.from_the_middle", ai = self.hilo.ia.nombre()).into_owned()));
                }
                let aviso = contado.is_some().then(|| plan::SIGUE_APARTE.to_string());
                let mudado = juntas([self.al_empezar(cx), contado, aviso]);
                let mut hilo = HiloGuardado { sesion: None, mudado, ..base };
                hilo.remind_of_lock();
                cx.emit(AvisoHilo::Aparte(Box::new(Aparte { hilo, hablado: Some(hablado), recado })));
            }
        }
    }

    /// Lo hablado hasta ahí, por escrito. Lo de antes de empezar de nuevo ya no lo sabía.
    fn lo_que_se_le_cuenta(&self, hasta: usize) -> Option<String> {
        let antes = &self.charla.piezas[..hasta];
        let desde = antes.iter().rposition(|pieza| *pieza == Pieza::DeNuevo).map_or(0, |ix| ix + 1);
        lo_contado(&antes[desde..], self.hilo.ia.nombre())
    }

    fn al_empezar(&self, cx: &App) -> Option<String> {
        Copias::de(&self.hilo.proyecto, cx).map(nota::al_empezar_en)
    }

    fn sigue_aparte_con_claude(
        &mut self,
        base: HiloGuardado,
        numero: Option<String>,
        recado: Recado,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let al_empezar = self.al_empezar(cx);
        let busca = cx.background_spawn(async move {
            let (sesion, antes, shown_from, corte, imagenes) = match numero {
                Some(numero) => {
                    let (tramo, antes, shown_from, punto) = plan::donde_esta(&base, &numero)?;
                    let corte = Corte { hasta: punto.hasta, antes_de: Some(numero), resumio: punto.resumio };
                    (tramo, antes, shown_from, corte, plan::adjuntos(&punto.imagenes))
                }
                None => {
                    let sesion = base.sesion.clone()?;
                    let ruta = crate::historial::archivo_de(&base.proyecto, &sesion)?;
                    let (ultimo, resumio) = punto::el_ultimo(&ruta)?;
                    let corte = Corte { hasta: Some(ultimo), antes_de: None, resumio };
                    (sesion, base.antes.clone(), plan::shows_from(&ruta, base.shown_from.as_deref()), corte, vec![])
                }
            };
            let mudado = lo_que_ha_de_saber(&corte, al_empezar, base.mudado.clone());
            // Las imágenes solo vuelven con su mensaje.
            let adjuntos = if recado.texto.is_empty() { vec![] } else { imagenes };
            let mut hilo = HiloGuardado { sesion: Some(sesion), antes, shown_from, corte: Some(corte), mudado, ..base };
            hilo.remind_of_lock();
            Some(Aparte { hilo, hablado: None, recado: Recado { adjuntos, ..recado } })
        });
        cx.spawn_in(window, async move |este, cx| {
            let aparte = busca.await;
            este.update(cx, |este, cx| match aparte {
                Some(aparte) => cx.emit(AvisoHilo::Aparte(Box::new(aparte))),
                None => este.falla_al_volver(plan::ya_no(), cx),
            })
            .ok();
        })
        .detach();
    }
}

/// "Another way: the autumn menu". One that already was isn't said twice, also when an older kiri named it.
fn otra_via(titulo: &str) -> String {
    const OTRA: &str = "Otra vía: ";
    let ahora = t!("back.another_way", title = "");
    let pelado = titulo.trim_start_matches(OTRA).trim_start_matches(ahora.as_ref());
    t!("back.another_way", title = pelado).into_owned()
}

/// Codex recuerda por turnos enteros: hasta el de antes de ese mensaje.
fn corte_por_turnos(piezas: &[Pieza], ix: usize, numero: String) -> Option<Corte> {
    let hasta = match turno_de_antes(piezas, ix) {
        TurnoDeAntes::Ninguno => None,
        TurnoDeAntes::Este(turno) => Some(turno),
        TurnoDeAntes::NoSeSabe => return None,
    };
    Some(Corte { hasta, antes_de: Some(numero), resumio: None })
}

/// Varias cosas que contarle, una detrás de otra.
pub(super) fn juntas<const N: usize>(notas: [Option<String>; N]) -> Option<String> {
    let juntas = notas.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    (!juntas.is_empty()).then_some(juntas)
}

/// Lo que se le cuenta a la IA de un hilo que sale de otro: si no recuerda nada, lo de quien empieza.
fn lo_que_ha_de_saber(corte: &Corte, al_empezar: Option<String>, tenia: Option<String>) -> Option<String> {
    if corte.hasta.is_none() { al_empezar } else { juntas([tenia, Some(plan::SIGUE_APARTE.into())]) }
}

/// Lo hablado, por escrito. De lo larguísimo, el final.
fn lo_contado(piezas: &[Pieza], ia: &str) -> Option<String> {
    let todo = super::copiar::hablado(piezas, ia, "Person");
    if todo.is_empty() {
        return None;
    }
    let sobra = todo.chars().count().saturating_sub(TOPE_CONTADO);
    let cabe: String = todo.chars().skip(sobra).collect();
    let falta = if sobra > 0 { " This is only the end: the beginning does not fit." } else { "" };
    Some(format!(
        "This conversation carries on from another one the person already had with you. This is what you both said, \
         so you can carry on from there; do not repeat it or answer it.{falta}\n\n{cabe}"
    ))
}

#[cfg(test)]
mod pruebas {
    use super::{SePuede, TOPE_CONTADO, el_siguiente, en_corto, lo_contado, otra_via, que_se_puede};
    use crate::charla::Pieza;
    use crate::ias::Ia;

    fn persona(numero: Option<&str>) -> Pieza {
        Pieza::Persona { texto: "hola".into(), imagenes: 0, cuando: None, numero: numero.map(Into::into), kept: vec![] }
    }

    fn respuesta() -> Pieza {
        Pieza::Respuesta { texto: "Vale".into(), acabada: true }
    }

    #[test]
    fn solo_se_ofrece_lo_que_esa_ia_sabe_hacer() {
        let puede = |ia, piezas: &[Pieza], ix| {
            let SePuede { volver, aparte } = que_se_puede(ia, piezas, ix);
            (volver, aparte)
        };
        let charla = [persona(Some("1")), respuesta(), persona(None), respuesta(), persona(Some("2")), respuesta()];
        assert_eq!((0..6).map(|ix| puede(Ia::Claude, &charla, ix)).collect::<Vec<_>>(), [
            (true, true), (false, true),
            // Escrito con ella trabajando: ahí no hay punto al que volver.
            (false, false), (false, true),
            (true, true), (false, true),
        ]);
        assert_eq!(puede(Ia::Codex, &charla, 4), (true, true));
        // Con un kiri que no apuntaba los turnos, Codex no sabe por dónde cortar.
        assert_eq!(puede(Ia::Codex, &[persona(None), respuesta(), persona(Some("2"))], 2), (false, false));
        assert_eq!(puede(Ia::Codex, &[persona(Some("1")), Pieza::DeNuevo, persona(Some("2"))], 0), (false, false));
        // Las demás no saben olvidar el final, pero se les puede contar lo hablado. Volver, si kiri apuntó cómo estaba todo.
        assert_eq!(puede(Ia::Antigravity, &charla, 0), (true, true));
        assert_eq!(puede(Ia::OpenCode, &charla, 2), (false, true));
        assert_eq!(puede(Ia::OpenCode, &charla, 1), (false, true));
        assert_eq!(puede(Ia::Claude, &[Pieza::DeNuevo], 0), (false, false));
        let resume = Pieza::Persona { texto: "/compact".into(), imagenes: 0, cuando: None, numero: Some("3".into()), kept: vec![] };
        assert_eq!(puede(Ia::Claude, &[resume], 0), (false, false));
        // Desde lo último de antes de empezar de nuevo no se sigue: lo siguiente ya es de otra.
        assert_eq!(puede(Ia::Claude, &[respuesta(), Pieza::DeNuevo, persona(Some("2"))], 0), (false, false));
        assert_eq!(puede(Ia::Claude, &[respuesta(), Pieza::Resumido("".into()), persona(Some("2"))], 0), (false, true));
        assert_eq!(puede(Ia::Claude, &[Pieza::Respuesta { texto: "a medias".into(), acabada: false }], 0), (false, false));
    }

    #[test]
    fn lo_escrito_a_mitad_se_queda_con_su_turno() {
        let charla = [persona(Some("1")), respuesta(), persona(None), respuesta(), persona(Some("2"))];
        assert_eq!(el_siguiente(&charla, 1), Some((4, Some("2".into()))));
        assert_eq!(el_siguiente(&charla[..4], 1), Some((2, None)));
        assert_eq!(el_siguiente(&charla[..2], 1), None);
    }

    #[test]
    fn el_hilo_nuevo_no_se_llama_igual() {
        assert_eq!(otra_via("La carta"), "Another way: La carta");
        assert_eq!(otra_via(&otra_via("La carta")), "Another way: La carta");
        // One an older kiri named.
        assert_eq!(otra_via("Otra vía: La carta"), "Another way: La carta");
        assert_eq!((en_corto("Haz pan\ny más"), en_corto("  ")), ("\"Haz pan\"".into(), "your message".into()));
        let largo = "cambia el helado por el pan de calabaza y pon el horario";
        assert_eq!(en_corto(largo), "\"cambia el helado por el pan de calabaza y…\"");
    }

    #[test]
    fn a_quien_no_sabe_volver_se_le_cuenta_por_escrito() {
        let contado = lo_contado(&[persona(None), respuesta()], "Antigravity").unwrap();
        assert!(contado.ends_with("Person:\nhola\n\nAntigravity:\nVale"), "{contado}");
        assert!(!contado.contains("This is only the end"));
        let larga = Pieza::Respuesta { texto: "ñ".repeat(TOPE_CONTADO + 10), acabada: true };
        let contado = lo_contado(&[larga], "Antigravity").unwrap();
        assert!(contado.contains("This is only the end") && contado.chars().count() < TOPE_CONTADO + 400);
        assert_eq!(lo_contado(&[], "Antigravity"), None);
    }
}
