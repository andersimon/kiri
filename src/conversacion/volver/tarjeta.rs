//! La tarjeta de volver atrás, encima del cuadro de escribir: qué archivos vuelven, cada uno con sus líneas, qué no se
//! puede deshacer y entre qué se elige. Y, después, la línea para deshacerlo.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::super::Conversacion;
use super::super::back::reason;
use super::super::copiar::TARJETA;
use super::super::piezas::ANCHO;
use super::commands::ByCommand;
use super::plan::Plan;
use super::{Que, Volver, en_corto};
use crate::handoff::back::{Change, Stays};
use crate::handoff::turns::{Row, What};
use crate::marcar::Zona;
use crate::motor::herramienta::Como;
use crate::piezas::{Pulsable as _, boton, cuenta, lineas, ruta_corta};
use crate::tema::{ConTintes as _, FIJA};
use crate::volver::{Vuelta, learned};
use crate::volver::punto::Hecho;
use crate::volver::vuelve::Archivo;

/// Lo que se va de lo hablado.
fn lo_que_se_quita(se_van: usize) -> String {
    match se_van {
        0 | 1 => t!("back.removes_one"),
        2 => t!("back.removes_two"),
        n => t!("back.removes_many", count = n - 1),
    }
    .into_owned()
}

/// Qué le pasa al archivo, si las líneas no lo dicen solas.
fn que_le_pasa(como: Como) -> Option<std::borrow::Cow<'static, str>> {
    match como {
        Como::Borra => Some(t!("back.file_deleted")),
        Como::Nuevo => Some(t!("back.file_returns")),
        Como::Reescribe => Some(t!("back.file_whole")),
        otro => otro.dicho(),
    }
}

/// «2 órdenes de consola y 1 agente».
fn lo_que_no_se_deshace(hecho: &Hecho) -> String {
    let ordenes = match hecho.ordenes.len() {
        1 => t!("back.commands_one"),
        count => t!("back.commands", count = count),
    };
    let agentes = match hecho.agentes.len() {
        1 => t!("back.agents_one"),
        count => t!("back.agents", count = count),
    };
    let fuera = match hecho.fuera.len() {
        1 => t!("back.outside_one"),
        count => t!("back.outside", count = count),
    };
    let archivos = match hecho.archivos.len() {
        1 => t!("back.unknown_one"),
        count => t!("back.unknown", count = count),
    };
    let linked = match hecho.linked.len() {
        1 => t!("back.linked_one"),
        count => t!("back.linked", count = count),
    };
    let cosas = [
        (hecho.ordenes.len(), ordenes),
        (hecho.agentes.len(), agentes),
        (hecho.fuera.len(), fuera),
        (hecho.archivos.len(), archivos),
        (hecho.linked.len(), linked),
    ];
    let dichas: Vec<String> = cosas.into_iter().filter(|cosa| cosa.0 > 0).map(|cosa| cosa.1.into_owned()).collect();
    crate::i18n::and(&dichas, &crate::i18n::current()).into_owned()
}

/// Cómo ha quedado después de volver.
fn como_ha_quedado(vuelta: &Vuelta) -> String {
    let message = &vuelta.mensaje;
    match (vuelta.hablado, vuelta.archivos) {
        (true, 0) => t!("back.went_unchanged", message = message),
        (true, 1) => t!("back.went_one", message = message),
        (true, count) => t!("back.went_many", message = message, count = count),
        (false, 1) => t!("back.only_files_one", message = message),
        (false, count) => t!("back.only_files_many", message = message, count = count),
    }
    .into_owned()
}

/// The most files named under one row.
const UNDER: usize = 20;

/// What a row does not say by its one name: where a file and a folder changed places, every file that ticking it
/// touches, those that go to the Recycle Bin first. Of very many, the first ones and how many more.
fn under(row: &Row) -> (&[(String, Change)], usize) {
    if row.what != What::Swapped {
        return (&[], 0);
    }
    let all = row.paths();
    let shown = all.len().min(UNDER);
    (&all[..shown], all.len() - shown)
}

pub(in crate::conversacion) fn caja(cx: &App) -> Div {
    let t = cx.t();
    div().v_flex().w_full().rounded(px(11.)).border_1().border_color(t.hebra()).bg(t.hondo()).text_sm()
}

/// Una sola línea, con sus botones a la derecha.
fn linea(icono: IconName, mal: bool, dicho: impl Into<SharedString>, botones: Vec<AnyElement>, cx: &App) -> Div {
    let t = cx.t();
    let color = if mal { t.grana() } else { t.lana_tenue() };
    caja(cx).child(
        div()
            .h_flex()
            .gap_2p5()
            .pl_3()
            .pr_1p5()
            .py(px(5.))
            .min_h(px(36.))
            .child(Icon::new(icono).small().text_color(color))
            .child(div().flex_1().min_w_0().line_height(rems(1.25)).child(dicho.into()))
            .children(botones),
    )
}

impl Conversacion {
    /// Lo que haya que enseñar de volver atrás. Nada, casi siempre.
    pub(in crate::conversacion) fn tarjeta_de_volver(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let cierra = |cx: &mut Context<Self>| {
            boton("cierra-volver", IconName::X, t!("tidy.close"))
                .xsmall()
                .on_click(cx.listener(|este, _, window, cx| {
                    este.deja_lo_de_volver(window, cx);
                }))
                .into_any_element()
        };
        let suyo = match &self.volver {
            Volver::Nada => None,
            Volver::Mirando(_) => {
                Some(linea(IconName::Undo2, false, t!("back.looking"), vec![cierra(cx)], cx).into_any_element())
            }
            Volver::EnEllo(dicho) => Some(linea(IconName::Undo2, false, dicho.clone(), vec![], cx).into_any_element()),
            Volver::Dice { que, mal } => {
                let icono = if *mal { IconName::CircleAlert } else { IconName::Info };
                Some(linea(icono, *mal, que.clone(), vec![cierra(cx)], cx).into_any_element())
            }
            Volver::Ensena(plan) => Some(self.lo_que_va_a_pasar(plan, cx)),
            Volver::Writes(_) => {
                let without = Button::new("go-back-without-note")
                    .xsmall()
                    .outline()
                    .label(t!("back.without_note"))
                    .on_click(cx.listener(|este, clic: &ClickEvent, window, cx| {
                        if clic.click_count() < 2 {
                            este.goes_back_without_note(window, cx);
                        }
                    }));
                let buttons = vec![without.into_any_element(), cierra(cx)];
                Some(linea(IconName::Undo2, false, t!("back.writing"), buttons, cx).into_any_element())
            }
            Volver::Back(offer) => Some(self.going_back_card(offer, self.lo_que_cabe(), cx)),
        };
        // Con la tarjeta delante, deshacer lo de antes solo confundiría.
        let deshace = self.hilo.vueltas.last().filter(|_| matches!(self.volver, Volver::Nada | Volver::Dice { .. }));
        let deshace = deshace.map(|vuelta| {
            let boton = Button::new("deshaz-volver")
                .xsmall()
                .outline()
                .label(t!("back.undo"))
                .tooltip(t!("back.undo_tip"))
                .disabled(self.ocupada())
                .on_click(cx.listener(|este, clic: &ClickEvent, window, cx| {
                    if clic.click_count() < 2 {
                        este.deshace_la_vuelta(window, cx);
                    }
                }));
            linea(IconName::Undo2, false, como_ha_quedado(vuelta), vec![boton.into_any_element()], cx)
        });
        if suyo.is_none() && deshace.is_none() {
            return None;
        }
        let sitio = div().v_flex().gap_1p5().w_full().max_w(ANCHO).mx_auto().pt_1().pb_2();
        Some(sitio.children(suyo).children(deshace).into_any_element())
    }

    /// Para que se siga viendo algo de la conversación.
    fn lo_que_cabe(&self) -> Pixels {
        self.hueco.map_or(px(320.), |hueco| (hueco.size.height * 0.42).clamp(px(120.), px(420.)))
    }

    fn lo_que_va_a_pasar(&self, plan: &Plan, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        self.marcado.pieza(TARJETA);
        let titulo = div()
            .h_flex()
            .gap_2p5()
            .pl_3()
            .pr_1p5()
            .pt(px(6.))
            .child(Icon::new(IconName::Undo2).small())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.marcado.llano(t!("back.title", message = en_corto(&plan.texto)).into_owned(), cx)),
            )
            .child(boton("cierra-volver", IconName::X, t!("back.dont_touch")).xsmall().on_click(cx.listener(
                |este, _, window, cx| {
                    este.deja_lo_de_volver(window, cx);
                },
            )));
        // Lo que se lee va bajo el título, y las filas que se abren, un poco más afuera: su dibujo queda en línea.
        let dentro = div()
            .id("lo-que-va-a-pasar")
            .v_flex()
            .gap_3()
            .max_h(self.lo_que_cabe())
            .overflow_y_scroll()
            .pl(px(33.))
            .pr_3()
            .pt_1()
            .pb_1()
            .line_height(rems(1.3))
            .child(div().text_color(t.lana_media()).child(self.marcado.llano(lo_que_se_quita(plan.se_van), cx)))
            .children(plan.se_le_cuenta.then(|| {
                let dicho = t!("back.new_conversation", ai = self.hilo.ia.nombre()).into_owned();
                div().text_color(t.lana_media()).child(self.marcado.llano(dicho, cx))
            }))
            .child(self.los_archivos(plan, cx))
            .child(self.by_command(plan, cx))
            .children((!plan.hecho.nada()).then(|| self.lo_ya_hecho(plan, cx)));
        let says = plan.says.as_ref().map(|(said, wrong)| {
            let color = if *wrong { t.grana() } else { t.lana_media() };
            div().pl(px(33.)).pr_3().pt_2().line_height(rems(1.3)).text_color(color).child(said.clone())
        });
        let tarjeta = caja(cx).child(titulo).child(dentro).children(says).child(self.entre_que_se_elige(plan, cx));
        let tarjeta = match &plan.foco {
            Some(foco) => tarjeta.track_focus(foco),
            None => tarjeta,
        };
        self.marcado.zona(Zona::Fija).w_full().child(tarjeta).into_any_element()
    }

    fn los_archivos(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        if plan.archivos.is_empty() {
            let porque = plan.sin_archivos.clone().unwrap_or_default();
            return div().text_color(t.lana_media()).child(self.marcado.llano(porque, cx));
        }
        let titulo = match plan.cuantos_vuelven() {
            0 => t!("back.all_changed"),
            1 => t!("back.one_returns"),
            n => t!("back.many_return", count = n),
        }
        .into_owned();
        div()
            .v_flex()
            .gap_0p5()
            .child(div().pb_0p5().font_weight(FontWeight::MEDIUM).child(titulo))
            .children(plan.archivos.iter().enumerate().map(|(ix, archivo)| self.un_archivo(ix, archivo, plan, cx)))
    }

    fn un_archivo(&self, ix: usize, archivo: &Archivo, plan: &Plan, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let ruta = ruta_corta(&archivo.cambio.ruta, &self.hilo.proyecto);
        let hay_lineas = !archivo.cambio.lineas.is_empty();
        let abierto = hay_lineas && plan.abierto == Some(ix);
        let vuelve = !archivo.otra_mano || plan.tambien.contains(&archivo.ruta);
        let renglon = div()
            .id(("vuelve", ix))
            .h_flex()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .min_h(px(26.))
            .ml(px(-22.))
            .pr_2()
            .rounded(px(6.))
            .child(
                div().w(px(16.)).flex_none().children(hay_lineas.then(|| {
                    let icono = if abierto { IconName::ChevronDown } else { IconName::ChevronRight };
                    Icon::new(icono).xsmall().text_color(t.lana_tenue())
                })),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(if vuelve { t.lana() } else { t.lana_tenue() })
                    .child(ruta.clone()),
            )
            .children(vuelve.then(|| cuenta(&archivo.cambio, cx)))
            .children(que_le_pasa(archivo.cambio.como).filter(|_| vuelve && !archivo.otra_mano).map(|dicho| {
                div().flex_none().text_color(t.lana_tenue()).child(dicho)
            }))
            .when(hay_lineas, |fila| {
                fila.pulsable(t!("back.see_changes", file = ruta))
                    .aria_expanded(abierto)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.roce()))
                    .on_click(cx.listener(move |este, _, _, cx| {
                        if let Volver::Ensena(plan) = &mut este.volver {
                            plan.abierto = (plan.abierto != Some(ix)).then_some(ix);
                            cx.notify();
                        }
                    }))
            });
        let suyo = archivo.ruta.clone();
        let otra_mano = archivo.otra_mano.then(|| {
            let el_otro = archivo.por.as_ref().map(|otro| ruta_corta(&otro.to_string_lossy(), &self.hilo.proyecto));
            let (dicho, nombre) = match (vuelve, el_otro) {
                (true, _) => (t!("back.returns_and_loses"), t!("back.leave_it")),
                (false, None) => (t!("back.changed_stays"), t!("back.bring_too")),
                (false, Some(otro)) => (t!("back.same_as", other = otro), t!("back.bring_both")),
            };
            div()
                .h_flex()
                .flex_wrap()
                .gap_x_2()
                .pb_1()
                .text_color(t.lana_tenue())
                .child(dicho)
                .child(Button::new(("tambien", ix)).xsmall().outline().label(nombre).on_click(cx.listener(
                    move |este, _, _, cx| {
                        if let Volver::Ensena(plan) = &mut este.volver {
                            plan.cambia_de_idea(&suyo);
                            cx.notify();
                        }
                    },
                )))
        });
        div()
            .v_flex()
            .child(div().h_flex().child(renglon))
            .children(otra_mano)
            .when(abierto, |caja| {
                caja.child(
                    div()
                        .id(("lineas-de", ix))
                        .mt_1()
                        .mb_2()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(t.hebra())
                        .overflow_x_scroll()
                        .child(lineas(&archivo.cambio, &self.marcado, cx)),
                )
            })
            .into_any_element()
    }

    /// What changed besides the AI's own edits, and what no checkpoint covers. Nothing of it goes back unless ticked.
    fn by_command(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        /// The most rows that are listed, and that can be ticked.
        const ROWS: usize = 200;
        /// The most files left out that are named.
        const NAMED: usize = 8;
        let t = cx.t();
        let (found, ticked) = match &plan.commands {
            ByCommand::Looking => return div().text_color(t.lana_tenue()).child(t!("back.commands_looking")),
            ByCommand::NotListed(why) => return div().text_color(t.lana_tenue()).child(why.clone()),
            ByCommand::Found(found, ticked) => (found, ticked),
        };
        let line = |text: String| div().text_color(t.lana_tenue()).child(self.marcado.llano(text, cx));
        let mut list = div().v_flex().gap_1();
        if found.rows.is_empty() {
            list = list.child(line(t!("back.commands_none").into_owned()));
        } else {
            let shown = found.rows.len().min(ROWS);
            let all = ticked.len() == shown;
            let toggle = if all { t!("back.commands_untick_all") } else { t!("back.commands_tick_all") };
            let toggle = Button::new("by-command-all").xsmall().ghost().label(toggle).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Volver::Ensena(plan) = &mut this.volver
                        && let ByCommand::Found(_, ticked) = &mut plan.commands
                    {
                        *ticked = if all { Default::default() } else { (0..shown).collect() };
                        cx.notify();
                    }
                },
            ));
            list = list.child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_x_2()
                    .child(div().font_weight(FontWeight::MEDIUM).child(match plan.quien {
                        Some(_) => t!("back.commands_head"),
                        // Not knowing which the AI edited, its own are here too.
                        None => t!("back.commands_head_unknown"),
                    }))
                    .child(toggle),
            );
            if found.head_moved {
                list = list.child(line(t!("handoff.back.head_moved").into_owned()));
            }
            let rows: Vec<Div> = found
                .rows
                .iter()
                .take(shown)
                .enumerate()
                .map(|(ix, row)| {
                    let what = match &row.what {
                        What::Changed => t!("back.commands_changed"),
                        What::Deleted => t!("back.commands_deleted"),
                        What::New => t!("back.commands_new"),
                        What::Renamed(old) => t!("back.commands_renamed", name = old),
                        What::Swapped => t!("back.commands_swapped"),
                    };
                    let since = row.since_the_turn.then(|| t!("back.commands_since"));
                    let what = [Some(what), since].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    let tick = Checkbox::new(("by-command", ix))
                        .label(row.path.clone())
                        .checked(ticked.contains(&ix))
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            if let Volver::Ensena(plan) = &mut this.volver
                                && let ByCommand::Found(_, ticked) = &mut plan.commands
                            {
                                if *on {
                                    ticked.insert(ix);
                                } else {
                                    ticked.remove(&ix);
                                }
                                cx.notify();
                            }
                        }));
                    let (named, more) = under(row);
                    let named = (!named.is_empty()).then(|| {
                        let each = named.iter().map(|(path, change)| {
                            let does = match change {
                                Change::Rewritten => t!("back.commands_changed"),
                                Change::Returns => t!("back.commands_deleted"),
                                Change::Recycled => t!("back.commands_new"),
                            };
                            div()
                                .h_flex()
                                .flex_wrap()
                                .justify_between()
                                .gap_x(px(12.))
                                .child(div().min_w_0().child(self.marcado.llano(path.clone(), cx)))
                                .child(div().child(does))
                        });
                        let rest = (more > 0).then(|| line(t!("list.more", count = more).into_owned()));
                        div().v_flex().pl(px(24.)).text_color(t.lana_tenue()).children(each).children(rest)
                    });
                    let head = div()
                        .h_flex()
                        .flex_wrap()
                        .justify_between()
                        .gap_x(px(12.))
                        .child(tick)
                        .child(div().text_color(t.lana_tenue()).child(what));
                    div().v_flex().child(head).children(named)
                })
                .collect();
            list = list.children(rows);
            if found.rows.len() > shown {
                list = list.child(line(t!("back.commands_more", count = found.rows.len() - shown).into_owned()));
            }
        }
        if !found.stays.is_empty() {
            list = list.child(line(t!("back.commands_stays").into_owned()));
            list = list.children(found.stays.iter().take(ROWS).map(|(path, why)| line(format!("{path}: {}", reason(*why)))));
        }
        list = list.child(line(t!("back.commands_not_covered").into_owned()));
        if !found.left.is_empty() {
            let named = found.left.iter().take(NAMED);
            let mut names: Vec<String> =
                named.map(|(path, why)| format!("{path} ({})", reason(Stays::NotInIt(*why)))).collect();
            if found.left.len() > NAMED {
                names.push(t!("list.more", count = found.left.len() - NAMED).into_owned());
            }
            list = list.child(line(t!("back.commands_left", files = names.join(", ")).into_owned()));
        }
        match found.ignored {
            0 => {}
            1 => list = list.child(line(t!("back.commands_ignored_one").into_owned())),
            count => list = list.child(line(t!("back.commands_ignored", count = count).into_owned())),
        }
        if found.outside > 0 {
            let outside = match found.outside {
                1 => t!("handoff.back.outside_one"),
                count => t!("handoff.back.outside", count = count),
            };
            list = list.child(line(outside.into_owned()));
        }
        list
    }

    /// Lo que se hizo por otro lado. Plegado, dice cuánto; abierto, qué.
    fn lo_ya_hecho(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let abierto = plan.ve_lo_hecho;
        let what = lo_que_no_se_deshace(&plan.hecho);
        // With files listed above that can be ticked, it is only what is besides them that cannot be undone.
        let listed = matches!(&plan.commands, ByCommand::Found(found, _) if !found.rows.is_empty());
        let dicho = match listed {
            true => t!("back.not_undone_besides", what = what),
            false => t!("back.not_undone", what = what),
        }
        .into_owned();
        let renglon = div()
            .id("lo-ya-hecho")
            .pulsable(dicho.clone())
            .aria_expanded(abierto)
            .h_flex()
            .gap_1p5()
            .min_h(px(26.))
            .ml(px(-22.))
            .pr_2()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(t.roce()))
            .child(div().w(px(16.)).flex_none().child(
                Icon::new(if abierto { IconName::ChevronDown } else { IconName::ChevronRight })
                    .xsmall()
                    .text_color(t.lana_tenue()),
            ))
            .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(dicho))
            .on_click(cx.listener(|este, _, _, cx| {
                if let Volver::Ensena(plan) = &mut este.volver {
                    plan.ve_lo_hecho = !plan.ve_lo_hecho;
                    cx.notify();
                }
            }));
        let de_maquina = |dicho: &String| {
            div().font_family(FIJA).text_size(rems(0.8)).child(self.marcado.llano(dicho.clone(), cx)).into_any_element()
        };
        let llano = |dicho: &String| div().child(self.marcado.llano(dicho.clone(), cx)).into_any_element();
        div().v_flex().child(renglon).when(abierto, |caja| {
            caja.child(
                div()
                    .v_flex()
                    .gap_1()
                    .pt_0p5()
                    .pb_1()
                    .text_color(t.lana_media())
                    .children(plan.hecho.ordenes.iter().map(de_maquina))
                    .children(plan.hecho.agentes.iter().chain(&plan.hecho.fuera).map(llano))
                    .children(plan.hecho.archivos.iter().chain(&plan.hecho.linked).map(|ruta| llano(&ruta_corta(&ruta.to_string_lossy(), &self.hilo.proyecto)))),
            )
        })
    }

    fn entre_que_se_elige(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let con_archivos = plan.brings_files_back();
        let ocupada = self.ocupada();
        let opcion = |boton: Button, que: Que, cx: &mut Context<Self>| {
            boton.small().disabled(ocupada).on_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                if clic.click_count() < 2 {
                    este.vuelve(que, window, cx);
                }
            }))
        };
        let botones: Vec<Button> = if con_archivos {
            vec![
                opcion(Button::new("vuelve-todo").primary().label(t!("back.everything")), Que::Todo, cx),
                opcion(Button::new("vuelve-lo-hablado").outline().label(t!("back.only_conversation")), Que::Hablado, cx),
                opcion(Button::new("vuelven-los-archivos").outline().label(t!("back.only_files")), Que::Archivos, cx),
            ]
        } else {
            vec![opcion(Button::new("vuelve-lo-hablado").primary().label(t!("back.go_back")), Que::Hablado, cx)]
        };
        let with_note = learned::offered(&self.hilo, &plan.sesion).then(|| {
            let button = Button::new("go-back-with-note").outline().label(t!("back.with_note")).small();
            button.tooltip(t!("back.with_note_tip")).disabled(ocupada).on_click(cx.listener(
                |este, clic: &ClickEvent, window, cx| {
                    if clic.click_count() < 2 {
                        este.goes_back_with_note(window, cx);
                    }
                },
            ))
        });
        let pista = div().text_xs().text_color(cx.t().lana_tenue()).child(t!("back.undo_hint"));
        let row = div().h_flex().flex_wrap().gap_2().pl(px(33.)).pr_3().pt_2().pb_3();
        row.children(botones).children(with_note).child(pista)
    }
}

#[cfg(test)]
mod pruebas {
    use std::collections::BTreeSet;
    use std::fs;
    use std::time::Duration;

    use super::{Hecho, Vuelta, What, como_ha_quedado, lo_que_no_se_deshace, lo_que_se_quita, under};
    use crate::handoff::back::Change;
    use crate::handoff::turns;
    use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

    #[test]
    fn every_file_that_ticking_a_swapped_row_touches_is_named_under_it() {
        let plenty = Duration::from_secs(60);
        let base = repo_de_usar_y_tirar("turn-card-swapped");
        pon(&base, "menu.md", "bread\n");
        pon(&base, "one", "a file\n");
        pon(&base, "many", "another file\n");
        guarda_todo(&base, "first");
        let data = Carpeta::nueva("turn-card-swapped-data");
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, plenty, None).unwrap().unwrap());
        pon(&base, "menu.md", "rye\n");
        fs::remove_file(base.join("one")).unwrap();
        for name in ["one/a.md", "one/b.md", "one/deep/c.md"] {
            pon(&base, name, name);
        }
        fs::remove_file(base.join("many")).unwrap();
        for n in 0..30 {
            pon(&base, &format!("many/{n:02}.md"), &format!("{n}\n"));
        }
        let found = turns::changed(&base, 7, &data, "m1", &[], plenty).unwrap().unwrap();
        let row = |path: &str| {
            let named = |row: &turns::Row| row.paths().iter().any(|one| one.0 == path);
            let ix = found.rows.iter().position(named).unwrap();
            (&found.rows[ix], found.files(&BTreeSet::from([ix])).len())
        };
        let (swapped, touched) = row("one");
        assert_eq!(swapped.what, What::Swapped);
        let (named, more) = under(swapped);
        let named: Vec<_> = named.iter().map(|(path, change)| (path.as_str(), *change)).collect();
        assert_eq!(named, [
            ("one/a.md", Change::Recycled), ("one/b.md", Change::Recycled), ("one/deep/c.md", Change::Recycled),
            ("one", Change::Returns),
        ]);
        assert_eq!((more, touched), (0, 4));
        // Of very many, the first ones, all of them going, and a count that leaves none out.
        let (swapped, touched) = row("many");
        let (named, more) = under(swapped);
        assert!(named.len() == 20 && named.iter().all(|one| one.1 == Change::Recycled), "{named:?}");
        assert_eq!((more, touched), (11, 31));
        // The other rows name their one file themselves.
        assert_eq!(under(row("menu.md").0), (&[][..], 0));
    }

    #[test]
    fn se_dice_lo_que_se_quita_y_lo_que_no_se_deshace() {
        assert!(lo_que_se_quita(1).starts_with("This message and what came after"));
        assert!(lo_que_se_quita(4).starts_with("This message and the next 3"));
        let mut hecho = Hecho { ordenes: vec!["a".into(), "b".into()], ..Hecho::default() };
        assert_eq!(lo_que_no_se_deshace(&hecho), "2 console commands");
        hecho.agentes.push("c".into());
        assert_eq!(lo_que_no_se_deshace(&hecho), "2 console commands and 1 agent");
        hecho.fuera.push("d".into());
        assert_eq!(lo_que_no_se_deshace(&hecho), "2 console commands, 1 agent and 1 thing in other programs");
        let hecho = Hecho { archivos: vec!["a.md".into()], ..Hecho::default() };
        assert_eq!(lo_que_no_se_deshace(&hecho), "1 file, because it isn't known how it was");
        let hecho = Hecho { linked: vec!["way/a.md".into(), "way/b.md".into()], ..Hecho::default() };
        assert_eq!(lo_que_no_se_deshace(&hecho), "2 files behind a link to another folder");
    }

    #[test]
    fn despues_se_dice_como_ha_quedado() {
        let hilo = serde_json::json!({"id": 7, "ia": "Claude", "proyecto": "C:\\pan", "titulo": "", "modo": "", "cuando": 0});
        let hilo: crate::guardado::HiloGuardado = serde_json::from_value(hilo).unwrap();
        let dice = |hablado, archivos| como_ha_quedado(&Vuelta { hablado, archivos, ..hilo.como_estaba("«Haz pan»".into()) });
        assert_eq!(dice(true, 0), "You went back to «Haz pan». The files haven't changed.");
        assert_eq!(dice(true, 3), "You went back to «Haz pan». 3 files are as they were then.");
        assert_eq!(dice(false, 1), "One file is as it was before «Haz pan». The conversation is unchanged.");
        assert_eq!(dice(false, 2), "2 files are as they were before «Haz pan». The conversation is unchanged.");
    }
}
