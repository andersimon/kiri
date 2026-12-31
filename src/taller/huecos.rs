//! La mesa por dentro: las columnas, la cabecera de cada hueco y lo que lleva.

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::carry::{Carried, label};
use super::pestanas::boton_de_guardar;
use super::{Puesto, Taller, Vivo};
use crate::capas;
use crate::chassis;
use crate::copias::Copias;
use crate::hilo::{Estado, glifo};
use crate::ias::Ia;
use crate::mesa::corre_hasta;
use crate::motion::{spring, working};
use crate::piezas::{boton, nombre_de, ruta_corta};
use crate::tema::ConTintes as _;

/// Lo mínimo para que en una columna se pueda leer y escribir.
const COLUMNA: f32 = 300.;
/// How much of an AI at work there is on its plate: of its hairline, and of the light at its top, which is gone by `LIT`.
const LIVE_LINE: f32 = 0.35;
const LIVE_LIGHT: f32 = 0.035;
const LIT: f32 = 120.;
/// How far below its place a panel that has just been added starts.
const RISE: f32 = 8.;

/// The narrowest a column of the table can be: its plate, with half a gap on each side.
fn narrowest_column() -> f32 {
    COLUMNA + f32::from(chassis::GAP)
}

/// What each column is given before it has been measured: its share of the table, and never less than the narrowest.
fn unmeasured(table: Pixels, columns: usize) -> Vec<Pixels> {
    vec![px(narrowest_column()).max(table / columns as f32); columns]
}

/// Where a column begins and ends in the table.
fn span(widths: &[Pixels], column: usize) -> (f32, f32) {
    let left = widths[..column].iter().fold(px(0.), |sum, width| sum + *width);
    (left.into(), (left + widths[column]).into())
}

/// The narrowest column the card of an update is put under.
const ROOM_FOR_A_CARD: f32 = 520.;

impl Taller {
    /// `shelf`: the card of an update, taken if it goes under the last column.
    pub(super) fn pinta_la_mesa(
        &mut self,
        shelf: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.corre_a_la_activa(window, cx);
        for columna in self.mesa.columnas() {
            if !self.altos.contains_key(&columna.id) {
                let altos = cx.new(|_| ResizableState::default());
                cx.observe(&altos, |_, _, cx| cx.notify()).detach();
                self.altos.insert(columna.id, altos);
            }
        }
        let solo = self.mesa.cuantos() == 1;
        let coming = std::mem::take(&mut self.coming);
        let mut columnas: Vec<AnyElement> = self
            .mesa
            .columnas()
            .iter()
            .map(|columna| {
                let huecos: Vec<AnyElement> = columna
                    .huecos
                    .iter()
                    .map(|hueco| self.hueco(hueco.id, &hueco.cosa, solo, coming.contains(&hueco.id), window, cx))
                    .collect();
                v_resizable(("columna", columna.id))
                    .with_handle_appearance(chassis::handle())
                    // El número de huecos va en la clave: al cambiar, se vuelven a repartir.
                    .with_state(&self.altos[&columna.id])
                    .children(huecos.into_iter().map(|hueco| {
                        let room = div().size_full().p(chassis::HALF_GAP).child(hueco);
                        resizable_panel().size_range(px(120.)..Pixels::MAX).child(room)
                    }))
                    .into_any_element()
            })
            .collect();
        let ancho = px(narrowest_column() * columnas.len() as f32);
        // Only the column under it gives up room. With the table running off to the side, that one may be out of sight;
        // and under a narrow one there is no room for the card's words.
        if ancho <= self.corre.bounds().size.width
            && self.lo_que_miden(cx).last().is_some_and(|width| *width >= px(ROOM_FOR_A_CARD))
            && let Some(last) = columnas.pop()
        {
            columnas.push(match shelf.take() {
                Some(card) => {
                    let above = div().flex_1().min_h_0().child(last);
                    div().v_flex().size_full().child(above).child(card).into_any_element()
                }
                None => last,
            });
        }
        let range = px(narrowest_column())..Pixels::MAX;
        let mesa = h_resizable("mesa")
            .with_handle_appearance(chassis::handle())
            .with_state(&self.anchos)
            .children(columnas.into_iter().map(|columna| resizable_panel().size_range(range.clone()).child(columna)));
        div()
            .id("mesa-entera")
            .size_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.corre)
            .on_drop(cx.listener(|este, carried: &Carried, window, cx| este.drop_carried(*carried, window, cx)))
            .child(div().size_full().min_w(ancho).child(mesa))
            .into_any_element()
    }

    /// Si la columna que se acaba de elegir ha quedado fuera, corre la mesa hasta ella. Con el ratón no hace
    /// falta (se ha tocado porque se veía) y movería el botón que se está pulsando.
    fn corre_a_la_activa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.a_la_vista {
            return;
        }
        let ancho = self.corre.bounds().size.width;
        if ancho <= px(0.) {
            // Aún no se ha pintado ninguna vez y no se sabe cuánto mide.
            return cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.a_la_vista = false;
        let Some(activo) = self.mesa.activo().map(|hueco| hueco.id) else { return };
        let Some(cual) = self.columna_de_un_hueco(activo) else { return };
        let (izquierda, derecha) = span(&self.lo_que_miden(cx), cual);
        let ahora = self.corre.offset();
        let queda = corre_hasta(ahora.x.into(), ancho.into(), izquierda, derecha);
        self.corre.set_offset(point(px(queda), ahora.y));
    }

    fn columna_de_un_hueco(&self, id: u64) -> Option<usize> {
        self.mesa.columnas().iter().position(|columna| columna.huecos.iter().any(|hueco| hueco.id == id))
    }

    /// El ancho de cada columna, con la mitad del hueco a cada lado. Hasta que se pintan, el que les toca.
    fn lo_que_miden(&self, cx: &App) -> Vec<Pixels> {
        let cuantas = self.mesa.columnas().len();
        let medidas = self.anchos.read(cx).sizes();
        if medidas.len() == cuantas {
            return medidas.to_vec();
        }
        unmeasured(self.corre.bounds().size.width, cuantas)
    }

    fn hueco(
        &self,
        id: u64,
        puesto: &Puesto,
        solo: bool,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = cx.t();
        let activo = self.mesa.activo().is_some_and(|hueco| hueco.id == id);
        let dentro = match puesto {
            Puesto::Lanzador(lanzador) => lanzador.clone().into_any_element(),
            Puesto::Archivos(pestanas, _) => pestanas.activa().clone().into_any_element(),
            Puesto::Cambios(_, cambios) => cambios.clone().into_any_element(),
            Puesto::Studio(_, studio) => studio.clone().into_any_element(),
            Puesto::Esquema(_, esquema) => esquema.clone().into_any_element(),
            Puesto::Choose(first) => self.choose_panel(id, first, cx),
            Puesto::Hilo(hilo) => match self.vivos.get(hilo) {
                Some(Vivo::Charla(charla)) => capas::pane(charla, window, cx),
                Some(Vivo::Terminal { ventana, .. }) => {
                    let acabado = ventana.read(cx).acabado;
                    div()
                        .v_flex()
                        .size_full()
                        .child(div().flex_1().min_h_0().child(ventana.clone()))
                        .when(acabado, |caja| caja.child(self.terminal_cerrado(*hilo, cx)))
                        .into_any_element()
                }
                None => Empty.into_any_element(),
            },
        };
        let arriba = match puesto {
            Puesto::Lanzador(_) if solo => None,
            Puesto::Archivos(pestanas, tira) if pestanas.varias() => {
                Some(self.fila_de_pestanas(id, pestanas, tira, activo && !solo, cx))
            }
            _ => Some(self.cabecera(id, puesto, activo, window, cx).into_any_element()),
        };
        // A new thread alone on the table is the start screen: it stands on the chassis, with no plate.
        let bare = arriba.is_none();
        // What is washed from side to side as it scrolls stops short of the plate's corners: it is cut square.
        let short = matches!(puesto, Puesto::Archivos(..) | Puesto::Cambios(..));
        let body = div().flex_1().min_h_0().when(short, |body| body.pb(px(6.))).child(dentro);
        let content = div().relative().v_flex().size_full();
        let inside = if bare {
            content.child(body).into_any_element()
        } else {
            // While its AI works, its hairline turns to the color of that, and a light of it comes from the top.
            let live = match puesto {
                Puesto::Hilo(hilo) => {
                    let working = self.estado(*hilo, cx) == Estado::Trabaja;
                    spring::toward(("live", *hilo), working, window, cx)
                }
                _ => 0.,
            };
            let quiet = if activo && !solo { t.line_strong() } else { t.line() };
            let border = chassis::mix(quiet, t.live().opacity(LIVE_LINE), live);
            // Painted first: behind the header and behind all that is read.
            let light = (live > 0.).then(|| {
                let from = linear_color_stop(t.live().opacity(LIVE_LIGHT * live), 0.);
                let to = linear_color_stop(t.live().opacity(0.), 1.);
                let light = div().absolute().top_0().left_0().right_0().h(px(LIT)).max_h(relative(1.));
                light.rounded_t(chassis::INSIDE).bg(linear_gradient(180., from, to))
            });
            chassis::plate(content.children(light).children(arriba).child(body), border, &t).into_any_element()
        };
        // One just added rises into its place as it appears. It is only moved, never resized: its text is laid out once.
        let arrived = spring::comes_in(("enter", id), new, window, cx);
        if arrived < 1. {
            // A chat kept painted from the last frame would keep how faint it was then.
            capas::all_again(cx);
        }
        div()
            .id(("hueco", id))
            .size_full()
            .when(arrived < 1., |plate| plate.relative().top(px(RISE * (1. - arrived))).opacity(arrived))
            .capture_any_mouse_down(cx.listener(move |este, _, window, cx| este.activa_hueco(id, window, cx)))
            .on_drag_move(cx.listener(move |este, moved: &DragMoveEvent<Carried>, _, cx| este.carried_over(id, moved, cx)))
            .child(inside)
            .into_any_element()
    }

    /// Sign, title, name of the AI, how it is going and how much came out of the cache. With no room the cache goes
    /// first, then the AI's name; the title is cut before the buttons are. It has no ground of its own.
    fn cabecera(
        &self,
        id: u64,
        puesto: &Puesto,
        activo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        /// The height of the one line of the header: what drops under it is not seen.
        const RENGLON: Rems = rems(1.75);
        let t = cx.t();
        let icono = |icono: IconName| Icon::new(icono).small().text_color(t.ink_muted()).into_any_element();
        // Lo que acompaña al título se quita si no caben los dos. Lo que hay que saber, no.
        let (dibujo, titulo, de_mas, importa) = match puesto {
            Puesto::Lanzador(_) => (icono(IconName::SquarePen), t!("panel.new_thread").into_owned(), None, None),
            Puesto::Choose(_) => (icono(IconName::Columns2), t!("panel.choose_title").into_owned(), None, None),
            Puesto::Archivos(pestanas, _) => {
                let archivo = pestanas.activa().read(cx);
                let ruta = &archivo.ruta;
                let copia = Copias::de(ruta, cx);
                let desde = copia.map(|copia| copia.carpeta()).or_else(|| self.memoria.proyecto.clone());
                let corta = desde.map(|desde| ruta_corta(&ruta.to_string_lossy(), &desde));
                let corta = corta.unwrap_or_else(|| ruta.display().to_string());
                let carpeta = corta.rsplit_once(['\\', '/']).map(|(carpeta, _)| carpeta.replace('\\', "/"));
                // Se llama igual que el de verdad: que no se confundan.
                let carpeta = copia.map(|copia| t!("panel.in_copy_of", ai = copia.de).into_owned()).or(carpeta);
                let sin_guardar = archivo.sin_guardar.then(|| (t!("panel.not_saved").into_owned(), t.ink_muted()));
                let carpeta = carpeta.filter(|_| sin_guardar.is_none());
                (icono(IconName::FileText), nombre_de(ruta), carpeta, sin_guardar)
            }
            Puesto::Cambios(proyecto, _) => (
                icono(IconName::GitCompareArrows),
                t!("panel.changes").into_owned(),
                Some(nombre_de(proyecto)),
                None,
            ),
            Puesto::Studio(proyecto, _) => {
                (icono(IconName::Clapperboard), t!("studio.title").into_owned(), Some(nombre_de(proyecto)), None)
            }
            Puesto::Esquema(hilo, _) => (icono(IconName::Workflow), t!("diagram.tab").into_owned(), Some(self.titulo(*hilo, cx)), None),
            Puesto::Hilo(hilo) => {
                let estado = self.estado(*hilo, cx);
                let ia = self.guardado(*hilo).map_or(Ia::Terminal, |hilo| hilo.ia);
                let titulo = self.titulo(*hilo, cx);
                let copia = self.guardado(*hilo).and_then(|hilo| Copias::de(&hilo.proyecto, cx));
                let en_copia = copia.map(|copia| match ia {
                    Ia::Terminal => t!("panel.in_copy_of", ai = copia.de).into_owned(),
                    _ => t!("panel.in_its_copy").into_owned(),
                });
                let ya_se_dice = titulo.contains(ia.nombre());
                let con_quien = match (ya_se_dice, en_copia) {
                    (true, en_copia) => en_copia,
                    (false, Some(en_copia)) => Some(format!("{}, {en_copia}", ia.nombre())),
                    (false, None) => Some(ia.nombre().to_string()),
                };
                (glifo(estado, estado.color(&t), cx).into_any_element(), titulo, con_quien, None)
            }
        };
        // Que trabaja en una copia hay que verlo: si hay sitio, antes se corta el título.
        let ancha = || self.columna_de_un_hueco(id).is_some_and(|cual| self.lo_que_miden(cx)[cual] >= px(560.));
        let suyo = if let Puesto::Hilo(hilo) = puesto { self.guardado(*hilo) } else { None };
        let en_copia = suyo.is_some_and(|hilo| Copias::de(&hilo.proyecto, cx).is_some());
        let (de_mas, que_se_vea) = if en_copia && ancha() { (None, de_mas) } else { (de_mas, None) };
        let chat = match puesto {
            Puesto::Hilo(hilo) => match self.vivos.get(hilo) {
                Some(Vivo::Charla(chat)) => Some(chat.read(cx)),
                _ => None,
            },
            _ => None,
        };
        let cache = chat.and_then(|chat| chat.cache_readout(cx));
        let hibernated = chat.is_some_and(|chat| chat.hibernated().is_some());
        let archivos = if let Puesto::Archivos(pestanas, _) = puesto { Some(pestanas) } else { None };
        let de_paso = archivos.filter(|pestanas| pestanas.todas()[0].de_paso).map(|pestanas| pestanas.activa().clone());
        // What the buttons of some threads take on top of the usual three, in text sizes: the width under which the
        // header counts as narrow grows with them.
        let mut extra = 0.;
        // Pressing a button of the header does not take hold of the panel.
        let buttons = div()
            .h_flex()
            .flex_none()
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(archivos.and_then(|pestanas| boton_de_guardar(id, pestanas.activa(), cx)))
            .when_some(if let Puesto::Hilo(hilo) = puesto { Some(*hilo) } else { None }, |fila, hilo| {
                let este = cx.entity().downgrade();
                let copia = self.guardado(hilo).and_then(|hilo| Self::copia_de(hilo, cx)).cloned();
                let cabe = self.columna_de_un_hueco(id).is_some_and(|cual| self.lo_que_miden(cx)[cual] >= px(480.));
                let conmutador = self.conmutador(id, hilo, cabe, cx);
                extra += if conmutador.is_some() { 5. } else { 0. };
                extra += if copia.is_some() { 7. } else { 0. };
                fila.children(conmutador)
                    .children(copia.map(|copia| {
                        let varias = Copias::del_encargo(copia.encargo, cx).len() > 1;
                        Button::new(("copia", id))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::GitCompareArrows))
                            .label(if varias { t!("panel.compare") } else { t!("panel.see_copy") })
                            .tooltip(if varias { t!("panel.compare_tip") } else { t!("panel.see_copy_tip") })
                            .on_click(cx.listener(move |este, _, window, cx| {
                                este.compara(copia.encargo, Some(&copia.raiz), window, cx);
                            }))
                    }))
                    .child(boton(("split", id), IconName::Columns2, t!("panel.split")).on_click(cx.listener(
                        move |este, _, window, cx| {
                            este.enfoca(id, window, cx);
                            este.split(window, cx);
                        },
                    )))
                    .child(boton(("mas", id), IconName::Ellipsis, t!("panel.more")).dropdown_menu_with_anchor(
                        Anchor::TopRight,
                        move |menu, _, cx| Self::menu_de_un_hilo(menu, este.clone(), hilo, cx),
                    ))
            })
            .child(
                boton(("cierra", id), IconName::X, t!("panel.close"))
                    .on_click(cx.listener(move |este, _, window, cx| este.cierra_hueco(id, window, cx))),
            );
        let narrow = self
            .columna_de_un_hueco(id)
            .is_some_and(|cual| self.lo_que_miden(cx)[cual] < window.rem_size() * (28. + extra));
        // Beside the title and the name: how a thread is going, or what has to be known of a file.
        let estado = match puesto {
            Puesto::Hilo(hilo) => self.state_pill(*hilo, hibernated, narrow, window, cx),
            _ => importa.map(|(texto, color)| div().flex_none().text_sm().text_color(color).child(texto).into_any_element()),
        };
        // What does not fit drops to the line below, which is not seen. The name goes under before the title is cut.
        let mut names = div()
            .flex()
            .flex_wrap()
            .items_center()
            .content_start()
            .gap_x_2()
            .min_w(rems(2.5))
            .h(RENGLON)
            .line_height(RENGLON)
            .overflow_hidden()
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .when(de_paso.is_some(), |titulo| titulo.italic())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if activo { t.ink() } else { t.ink_soft() })
                    .child(titulo.clone()),
            )
            .children(de_mas.map(|texto| div().max_w_full().truncate().text_sm().text_color(t.ink_muted()).child(texto)));
        // It gives way before the state does.
        names.style().flex_shrink = Some(1000.);
        let lead = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .max_w_full()
            .h(RENGLON)
            .child(names)
            .children(que_se_vea.map(|texto| div().flex_none().text_sm().text_color(t.ink_muted()).child(texto)))
            .children(estado);
        // The cache is the first to go: it drops under as soon as the rest does not leave it room.
        let info = div()
            .flex()
            .flex_wrap()
            .content_start()
            .gap_x_2()
            .min_w_0()
            .h(RENGLON)
            .overflow_hidden()
            .child(lead)
            .children(cache.map(|cache| div().flex().items_center().h(RENGLON).child(cache)));
        div()
            .id(("cabecera", id))
            .group("cabecera")
            .on_drag(Carried::Panel(id), label(titulo.clone()))
            .relative()
            .h_flex()
            .flex_none()
            .h(px(40.))
            .pl_4()
            .pr_2()
            .gap_2()
            .on_aux_click(cx.listener(move |este, clic: &ClickEvent, window, cx| {
                if clic.is_middle_click() {
                    este.cierra_hueco(id, window, cx);
                }
            }))
            .when_some(de_paso.clone(), |fila, archivo| {
                fila.on_click(cx.listener(move |este, clic: &ClickEvent, _, cx| {
                    if clic.click_count() > 1 {
                        este.se_queda(&archivo);
                        este.guarda(cx);
                    }
                }))
            })
            .child(div().h_flex().justify_center().w(px(22.)).flex_none().child(dibujo))
            .child(info)
            .child(div().flex_1())
            .child(buttons)
            // The one in use, with several: also while its AI works, when the plate's border says that instead.
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(match activo && self.mesa.cuantos() > 1 {
                true => t.line_strong(),
                false => t.line(),
            }))
    }

    /// How a thread is going, in a word or two beside its name: a pill while it works, waits for the person or
    /// hibernates, and plain words once it has finished or failed. It is never cut: in a narrow header the one that
    /// waits says it in a word, with the rest in its tooltip. Each new one fades in.
    fn state_pill(
        &self,
        hilo: u64,
        hibernated: bool,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = cx.t();
        let estado = self.estado(hilo, cx);
        // A question, a plan or a terminal that rang wait too, and ask for no permission.
        let permission =
            matches!(self.vivos.get(&hilo), Some(Vivo::Charla(chat)) if chat.read(cx).waits_for_permission());
        let palabra = match estado {
            Estado::Espera if permission => t!("status.permission").into_owned(),
            _ => self.palabra(hilo, cx),
        };
        let resting = hibernated && palabra.is_empty();
        let dicho = if resting { t!("status.hibernated").into_owned() } else { palabra };
        // It fades in as the kind of state changes, not as its words do: the number of agents goes up and down. Asked
        // also with nothing to say, so that the first word fades in too.
        let shown = spring::changed(("state", hilo), (estado, resting, permission), window, cx);
        if dicho.is_empty() {
            return None;
        }
        let short = narrow && estado == Estado::Espera;
        let said = if short { t!("status.waiting_short").into_owned() } else { dicho.clone() };
        let words = div().whitespace_nowrap().child(said);
        let outline = |color: Hsla| {
            div().h(px(24.)).flex().items_center().px_2().rounded(px(7.)).border_1().border_color(color).text_sm()
        };
        let pill = match estado {
            Estado::Trabaja => working::pill(words, cx).text_color(t.accent_ink()),
            Estado::Espera => outline(t.waits().opacity(0.45)).text_color(t.waits()).child(words),
            _ if resting => outline(t.line_strong()).text_color(t.ink_muted()).child(words),
            _ => div().text_sm().text_color(estado.color(&t)).child(words),
        };
        let pill = div().id(("state", hilo)).flex_none().opacity(shown).child(pill);
        let pill = pill.when(short, |pill| {
            pill.tooltip(move |window, cx| Tooltip::new(dicho.clone()).build(window, cx))
        });
        Some(pill.into_any_element())
    }

    /// Lo que se puede hacer con un hilo, igual desde su cabecera que desde la lista.
    pub(super) fn menu_de_un_hilo(menu: PopupMenu, este: WeakEntity<Self>, id: u64, cx: &App) -> PopupMenu {
        let Some(taller) = este.upgrade() else { return menu };
        // The panel it is in, and which ways it can be moved: a move that would do nothing is not offered.
        let pane = taller.read(cx).hueco_de(id);
        let [left, right] = [false, true].map(|right| pane.is_some_and(|pane| taller.read(cx).mesa.can_move(pane, right)));
        let haz = move |nombre: Cow<'static, str>, icono: IconName, que: fn(&mut Self, u64, &mut Window, &mut Context<Self>)| {
            let este = este.clone();
            PopupMenuItem::new(nombre).icon(Icon::new(icono)).on_click(move |_, window, cx| {
                este.update(cx, |este, cx| que(este, id, window, cx)).ok();
            })
        };
        let menu = menu
            .when(left, |menu| {
                menu.item(haz(t!("sidebar.move_left"), IconName::ArrowLeft, |este, id, window, cx| este.mueve_hilo(id, false, window, cx)))
            })
            .when(right, |menu| {
                menu.item(haz(t!("sidebar.move_right"), IconName::ArrowRight, |este, id, window, cx| este.mueve_hilo(id, true, window, cx)))
            })
            .when(pane.is_none(), |menu| {
                menu.item(haz(t!("sidebar.open_beside"), IconName::Columns2, |este, id, window, cx| este.abre_hilo(id, true, window, cx)))
            });
        menu.item(haz(t!("sidebar.rename"), IconName::PencilLine, |este, id, window, cx| este.empieza_a_renombrar(id, window, cx)))
            .separator()
            .item(haz(t!("sidebar.remove"), IconName::Trash, |este, id, window, cx| este.quita_hilo(id, window, cx)).danger())
    }

    fn mueve_hilo(&mut self, id: u64, a_la_derecha: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hueco) = self.hueco_de(id) {
            self.enfoca(hueco, window, cx);
            self.al_mover(a_la_derecha, cx);
        }
    }

    fn terminal_cerrado(&self, id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        div()
            .h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .h(px(48.))
            // It is at the foot of its plate.
            .rounded_b(chassis::INSIDE)
            .bg(t.card())
            .child(div().flex_1().text_sm().text_color(t.ink_soft()).child(t!("panel.terminal_closed")))
            .child(Button::new(("fuera", id)).small().ghost().label(t!("panel.remove_it")).on_click(
                cx.listener(move |este, _, window, cx| este.quita_hilo(id, window, cx)),
            ))
            .child(Button::new(("otra-vez", id)).primary().small().label(t!("panel.open_again")).on_click(cx.listener(
                move |este, _, window, cx| {
                    este.vivos.remove(&id);
                    if este.despierta(id, window, cx)
                        && let Some(hueco) = este.hueco_de(id)
                    {
                        este.enfoca(hueco, window, cx);
                    }
                },
            )))
    }
}

#[cfg(test)]
mod pruebas {
    use gpui_kit::px;

    use super::{corre_hasta, span, unmeasured};

    #[test]
    fn a_column_keeps_room_for_its_plate_and_the_table_runs_to_the_whole_of_it() {
        // Three in a table of 800: none under 300 of plate and 8 of gap, so it runs sideways.
        let widths = unmeasured(px(800.), 3);
        assert_eq!(widths, [px(308.); 3]);
        let (left, right) = span(&widths, 2);
        assert_eq!((left, right), (616., 924.));
        assert_eq!(corre_hasta(0., 800., left, right), -124.);
        // With room to spare they share it, and nothing runs.
        let wide = unmeasured(px(1200.), 3);
        assert_eq!(corre_hasta(0., 1200., span(&wide, 2).0, span(&wide, 2).1), 0.);
    }
}
