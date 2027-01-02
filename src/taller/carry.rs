//! What is carried with the mouse, a chat of the list or a panel by its header, to one side of another panel.

use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{Puesto, Taller};
use crate::chassis;
use crate::guardado::HiloGuardado;
use crate::tema::ConTintes as _;

/// Whether a chat's limit wait still has to be taken up after a restart: a reset is pending and no carry-on
/// has gone yet. A paid key, or a carry-on already sent, never resumes by itself.
pub fn pending_limit_resume(chat: &HiloGuardado) -> Option<u64> {
    chat.limit_resume.filter(|until| {
        !chat.limit_resume_sent && chat.clave_de.is_none() && *until > 0 && chat.ia.conversa()
    })
}

#[derive(Clone, Copy)]
pub(super) enum Carried {
    /// A chat of the list. If it is on the table, its panel is what moves.
    Chat(u64),
    /// A panel, by its header.
    Panel(u64),
}

/// Where in a panel it would land.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    /// All of it: the panel that is choosing is filled.
    Whole,
}

/// What would happen on dropping now, which is also what is tinted.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Landing {
    pane: u64,
    side: Side,
    /// What is tinted, in the window.
    area: Bounds<Pixels>,
}

/// The name that goes with the mouse.
pub(super) struct Label {
    name: SharedString,
    /// Where in what was taken hold of the mouse was: what is painted starts there.
    at: Point<Pixels>,
}

impl Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        div().pl(self.at.x + px(12.)).pt(self.at.y + px(8.)).child(
            div()
                .max_w(px(240.))
                .px_3()
                .py_2()
                .rounded(px(8.))
                .bg(t.selected())
                .border_1()
                .border_color(t.line_strong())
                .font_family(cx.theme().font_family.clone())
                .text_color(t.ink())
                .child(div().truncate().child(self.name.clone())),
        )
    }
}

/// For `on_drag`: what shows under the mouse while it carries.
pub(super) fn label(name: String) -> impl Fn(&Carried, Point<Pixels>, &mut Window, &mut App) -> Entity<Label> + 'static {
    move |_, at, _, cx| cx.new(|_| Label { name: name.clone().into(), at })
}

impl Taller {
    /// `Esc` lets go of it, and nothing else hears that one.
    pub(super) fn esc_lets_go(cx: &mut Context<Self>) -> Subscription {
        let este = cx.entity().downgrade();
        cx.intercept_keystrokes(move |stroke, window, cx| {
            if stroke.keystroke.key == "escape" && cx.stop_active_drag(window) {
                este.update(cx, |_, cx| cx.notify()).ok();
                cx.stop_propagation();
            }
        })
    }

    /// Every panel hears every move of the mouse while something is carried, wherever the mouse is: only the one it is
    /// over answers, and only a change is painted again.
    pub(super) fn carried_over(&mut self, pane: u64, moved: &DragMoveEvent<Carried>, cx: &mut Context<Self>) {
        let at = moved.event.position;
        // A table that runs sideways has panels that go on beyond what is seen of it.
        let table = self.corre.bounds();
        // Half the gap around a panel is still that panel: crossing from one to the next, there is no dead strip.
        let over = moved.bounds.dilate(chassis::HALF_GAP).contains(&at) && table.contains(&at);
        let side = over.then(|| self.side_for(*moved.drag(cx), pane, at.x >= moved.bounds.center().x)).flatten();
        let landing = side.map(|side| {
            let mut area = moved.bounds;
            if side != Side::Whole {
                area.size.width /= 2.;
            }
            if side == Side::Right {
                area.origin.x += area.size.width;
            }
            Landing { pane, side, area: area.intersect(&table) }
        });
        if landing != self.landing && (landing.is_some() || self.landing.is_some_and(|before| before.pane == pane)) {
            self.landing = landing;
            cx.notify();
        }
    }

    /// The panel it already is, if it is on the table.
    fn panel_of(&self, carried: Carried) -> Option<u64> {
        match carried {
            Carried::Panel(panel) => Some(panel),
            Carried::Chat(chat) => self.hueco_de(chat),
        }
    }

    /// Where it would go over that panel. `None`: dropping there would change nothing.
    fn side_for(&self, carried: Carried, pane: u64, right: bool) -> Option<Side> {
        let side = if right { Side::Right } else { Side::Left };
        let choosing = self.chooser() == Some(pane);
        match self.panel_of(carried) {
            Some(from) if choosing => (from != pane).then_some(Side::Whole),
            Some(from) => self.mesa.can_carry(from, pane, right).then_some(side),
            None => Some(if choosing { Side::Whole } else { side }),
        }
    }

    pub(super) fn drop_carried(&mut self, carried: Carried, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Landing { pane, side, .. }) = self.landing.take() else { return };
        let (columns, panels) = (self.mesa.columnas().len(), self.mesa.cuantos());
        let landed = match (self.panel_of(carried), carried) {
            (Some(from), _) if side == Side::Whole => {
                let gone = self.mesa.carry_into(from, pane);
                gone.map(|_| from)
            }
            (Some(from), _) => self.mesa.carry_beside(from, pane, side == Side::Right).then_some(from),
            (None, Carried::Chat(chat)) if side == Side::Whole => {
                self.mesa.activa(pane);
                return self.abre_hilo(chat, false, window, cx);
            }
            (None, Carried::Chat(chat)) if self.despierta(chat, window, cx) => {
                self.mesa.put_beside(Puesto::Hilo(chat), pane, side == Side::Right)
            }
            (None, _) => None,
        };
        let Some(landed) = landed else { return };
        // Only a chat brought from the list is new on the table: a panel that moves does so at once.
        if self.mesa.cuantos() > panels {
            self.coming.insert(landed);
        }
        if self.mesa.columnas().len() != columns {
            self.iguala(cx);
        }
        self.enfoca(landed, window, cx);
        self.guarda(cx);
    }

    /// The half where it would land, over everything in the table. With nothing carried there is nothing.
    pub(super) fn landing_tint(&mut self, cx: &mut Context<Self>) -> Option<Deferred> {
        if !cx.has_active_drag() {
            self.landing = None;
        }
        let Landing { side, area, .. } = self.landing?;
        let t = cx.t();
        let said = match side {
            Side::Left => t!("panel.put_left"),
            Side::Right => t!("panel.put_right"),
            Side::Whole => t!("panel.put_here"),
        };
        let tint = div()
            .size_full()
            .v_flex()
            .items_center()
            .justify_center()
            // Above the middle, which is where the mouse tends to be with the name it carries under it.
            .pb(px(96.))
            // Inside the plate's corners, along the same curve.
            .rounded(px(6.))
            .border_2()
            .border_color(t.accent())
            .bg(t.accent().opacity(0.22))
            // On a ground of their own: what is under the tint is often text.
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded(px(7.))
                    .bg(t.base())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.ink())
                    .child(said.into_owned()),
            );
        let sized = div().w(area.size.width).h(area.size.height).p(px(4.)).child(tint);
        Some(deferred(anchored().position(area.origin).child(sized)))
    }
}
