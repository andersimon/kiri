//! "What goes here?": the panel a split opens beside another, until a chat, or a new one, is chosen for it.

use std::cmp::Reverse;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{Escapa, Puesto, Taller};
use crate::copias::Copias;
use crate::guardado::HiloGuardado;
use crate::mesa::Donde;
use crate::tema::ConTintes as _;

impl Taller {
    /// The panel that is choosing, if there is one. There is never more than one.
    pub(super) fn chooser(&self) -> Option<u64> {
        self.mesa.busca(|puesto| matches!(puesto, Puesto::Choose(_)))
    }

    /// Whether that is the panel in use: a chat opened by any other way then fills it.
    pub(super) fn choosing(&self) -> bool {
        matches!(self.mesa.activo().map(|hueco| &hueco.cosa), Some(Puesto::Choose(_)))
    }

    /// Opens it in a column of its own, to the right of the panel in use. With one already open, goes to it.
    pub(super) fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(there) = self.chooser() {
            return self.enfoca(there, window, cx);
        }
        // Where the keyboard goes: its first row.
        let first = cx.focus_handle().tab_stop(true);
        self.pone(Puesto::Choose(first), Donde::AlLado, window, cx);
    }

    pub(super) fn choose_panel(&self, pane: u64, first: &FocusHandle, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let front = self.memoria.proyecto.as_deref();
        let mut chats: Vec<&HiloGuardado> =
            self.memoria.hilos.iter().filter(|hilo| self.hueco_de(hilo.id).is_none()).collect();
        // Those of the project in front first; of each, the latest first.
        chats.sort_by_key(|hilo| {
            (front != Some(Copias::proyecto_de(&hilo.proyecto, cx)), Reverse((hilo.cuando, hilo.id)))
        });
        let rows: Vec<Button> = chats
            .into_iter()
            .map(|hilo| {
                let id = hilo.id;
                let (title, who) = (self.titulo(id, cx), self.who(hilo, cx));
                row(("choose", id), title, Some(who), cx).on_click(cx.listener(move |este, _, window, cx| {
                    este.enfoca(pane, window, cx);
                    este.abre_hilo(id, false, window, cx);
                }))
            })
            .collect();
        let new = row("choose-new", t!("panel.new_chat").into_owned(), None, cx)
            .track_focus(first)
            .on_click(cx.listener(move |este, _, window, cx| {
                este.enfoca(pane, window, cx);
                este.hilo_nuevo(window, cx);
            }));
        div()
            .id(("chooser", pane))
            .size_full()
            .on_action(cx.listener(move |este, _: &Escapa, window, cx| este.quita_hueco(pane, window, cx)))
            .child(
                div().size_full().overflow_y_scrollbar().child(
                    div()
                        .v_flex()
                        .gap_2()
                        .p_6()
                        .max_w(px(480.))
                        .child(div().mb_1().text_color(t.lana()).child(t!("panel.what_goes_here").into_owned()))
                        .child(new)
                        .children(rows),
                ),
            )
            .into_any_element()
    }
}

/// One thing to choose: its name and, for a chat, its AI. A button, so that `Tab` and `Enter` reach it.
fn row(id: impl Into<ElementId>, name: String, who: Option<String>, cx: &App) -> Button {
    let t = cx.t();
    let said = who.as_ref().map_or_else(|| name.clone(), |who| format!("{name}, {who}"));
    Button::new(id).outline().small().w_full().h(px(38.)).flex_none().accessibility_label(said).child(
        div()
            .h_flex()
            .w_full()
            .gap_2()
            .px_1()
            .child(div().min_w_0().truncate().text_color(t.lana()).child(name))
            .children(who.map(|who| div().flex_none().text_xs().text_color(t.lana_tenue()).child(who))),
    )
}
