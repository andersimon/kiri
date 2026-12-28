//! The still diagram of a task: one card per step, joined by threads, with who does it and a hand where it will stop
//! for the person. How many go in each row is up to `flows/layout.rs`.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{TestSupportExt as _, *};
use rust_i18n::t;

use super::flows::pressable;
use super::{Lanzador, cobro_de};
use crate::efectos::{Curva, Trazo};
use crate::flows::{Step, TAIL, THREAD, Task, fits_arrow, layout};
use crate::logos::Casa;
use crate::modelos::{Uso, quien_y_cual};
use crate::selector::colgador;
use crate::tema::{ConTintes as _, Tintes};

/// What the thread going down to the next row takes.
const DROP: f32 = 36.;
const THICK: f32 = 1.4;
const MARK: f32 = 20.;
/// How round the corners of the thread between rows are.
const TURN: f32 = 14.;
/// How long each side of the open end of a thread is.
const TIP: f32 = 4.5;

impl Lanzador {
    /// As many rows as needed to fit in `width`, with the cards centred. `spare` is the room outside it on each side.
    pub(super) fn diagram(
        &self,
        task: Task,
        width: f32,
        spare: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = cx.t();
        let (steps, way) = (task.steps(), self.way());
        let laid = layout(steps.len(), width, spare, scale);
        let mut rows: Vec<AnyElement> = vec![];
        for (row, some) in steps.chunks(laid.per_row).enumerate() {
            let first = row * laid.per_row;
            if row > 0 {
                let (from, to) = (laid.center(laid.per_row - 1), laid.center(0));
                rows.push(drop_thread(first - 1, from, to, steps[first - 1].stops(way), t).into_any_element());
            }
            let mut pieces: Vec<AnyElement> = vec![];
            for (column, step) in some.iter().enumerate() {
                let n = first + column;
                pieces.push(self.step_card(step, laid.card, fits_arrow(laid.card, scale), cx));
                // To the next one, if it is alongside; after the very last, just enough for its mark.
                if column + 1 < some.len() {
                    pieces.push(thread(n, THREAD, step.stops(way), true, t).into_any_element());
                } else if n + 1 == steps.len() {
                    pieces.push(thread(n, TAIL, step.stops(way), false, t).into_any_element());
                }
            }
            rows.push(div().flex().flex_row().children(pieces).into_any_element());
        }
        div().v_flex().w(px(laid.width())).mx_auto().children(rows)
    }

    /// What that step does and with what. Pressing it changes the model.
    fn step_card(&self, step: &'static Step, width: f32, arrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let name = step.name();
        let pick = self.step_pick(step, cx);
        let open = self.open_step == Some(step.key);
        let anchor = self.selector.as_ref().filter(|_| open).and_then(|(selector, _)| {
            let selector = selector.read(cx);
            selector.percha(selector.cual())
        });
        let mut model = t!("start.choose_model").into_owned();
        let (mut level, mut maker, mut charge) = (None, None, None);
        if let Some(pick) = &pick {
            let knows = self.knows_for(pick, cx);
            let used = Uso::sin_empezar(pick.clone());
            model = used.nombre(&knows).map_or_else(
                || t!("flows.default_of", ai = pick.ia.nombre()).into_owned(),
                |name| quien_y_cual(pick.ia, &name).1.to_string(),
            );
            level = used.nivel(&knows);
            let goes_with = used.va(&knows).map(|(model, _)| model).or(pick.modelo.clone());
            maker = Some(Casa::de(pick.ia, goes_with.as_deref()));
            let paid = cobro_de(pick, self.proyecto.as_deref(), cx);
            charge = paid.puede_costar().then(|| paid.dicho());
        }
        let with = [Some(model.as_str()), level, charge.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(", ");
        let said = t!("flows.change_model", step = name, with = with).into_owned();
        let foot = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .text_sm()
            .children(maker.map(|maker| maker.logo(14., t.de_marca(maker, t.lana()))))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .flex_1()
                    .min_w_0()
                    .gap_x_1()
                    .child(div().min_w_0().text_color(t.lana_media()).child(model))
                    .children(level.map(|level| div().text_color(t.lana_tenue()).child(level))),
            )
            .when(arrow, |foot| foot.child(Icon::new(IconName::ChevronDown).size(px(12.)).text_color(t.lana_tenue())));
        // Above the model, so that the models of a row stay in line.
        let tag = charge.map(|charge| {
            div()
                .px_1p5()
                .rounded(px(5.))
                .border_1()
                .border_color(t.hebra_fuerte())
                .text_xs()
                .text_color(t.lana_media())
                .child(charge.into_owned())
        });
        let card = pressable(SharedString::from(step.key), said)
            .aria_expanded(open)
            .v_flex()
            .size_full()
            .gap_1()
            .p(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(if open { t.lana_media() } else { t.hebra() })
            .bg(t.hondo())
            .hover(|card| card.bg(t.roce()).border_color(t.hebra_fuerte()))
            .focus_visible(|card| card.border_color(t.lana()))
            .child(Icon::new(step.icon).size(px(18.)).text_color(t.lana_media()))
            .child(div().pt_1().text_size(rems(1.3)).line_height(rems(1.6)).font_weight(FontWeight::SEMIBOLD).child(name))
            .child(div().text_sm().line_height(rems(1.2)).text_color(t.lana_tenue()).child(step.does()))
            .child(div().v_flex().items_start().gap_1().mt_auto().pt_2().children(tag).child(foot.w_full()))
            .on_click(cx.listener(move |this, _, window, cx| this.open_step(step.key, window, cx)))
            .test_support();
        // All the cards in a row are as tall as each other.
        colgador(anchor, card).flex().flex_col().flex_none().w(px(width)).into_any_element()
    }
}

/// The hand where it will stop. Blue: in Lup, blue means it is your turn.
fn mark(n: usize, t: Tintes) -> impl IntoElement {
    div()
        .id(("stop", n))
        .role(Role::Image)
        .aria_label(t!("flows.your_turn").into_owned())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(MARK))
        .rounded_full()
        .bg(t.pano())
        .border_1()
        .border_color(t.azul())
        .child(Icon::new(IconName::Hand).size(px(13.)).text_color(t.azul_letra()))
        .tooltip(|window, cx| Tooltip::new(t!("flows.your_turn").into_owned()).build(window, cx))
        .test_support()
}

/// The thread leaving a card to its right, halfway down.
fn thread(n: usize, length: f32, stop: bool, tipped: bool, t: Tintes) -> Div {
    let paint = move |zone: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
        let middle = f32::from(zone.size.height) / 2.;
        let end = if tipped || !stop { length } else { length / 2. };
        draw(&[point(0., middle), point(end, middle)], zone.origin, t, window);
        if tipped {
            draw_tip(point(length, middle), point(1., 0.), zone.origin, t, window);
        }
    };
    div()
        .relative()
        .flex_none()
        .w(px(length))
        .child(canvas(|_, _, _| {}, paint).absolute().size_full())
        .when(stop, |gap| gap.child(div().absolute().inset_0().flex().items_center().justify_center().child(mark(n, t))))
}

/// From the last card of a row to the first of the next one.
fn drop_thread(n: usize, from: f32, to: f32, stop: bool, t: Tintes) -> Div {
    let middle = DROP / 2.;
    let paint = move |zone: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
        // Down, across and down again, with round corners: the two points by each corner keep the curve tight to it.
        // Right below, as in a single column, it is a straight line.
        let turn = TURN.min((from - to) / 4.);
        let elbow = [
            point(from, 0.),
            point(from, middle),
            point(from - 2. * turn, middle),
            point(to + 2. * turn, middle),
            point(to, middle),
            point(to, DROP),
        ];
        let straight = [point(from, 0.), point(to, DROP)];
        draw(if from - to < 1. { &straight[..] } else { &elbow[..] }, zone.origin, t, window);
        draw_tip(point(to, DROP), point(0., 1.), zone.origin, t, window);
    };
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(DROP))
        .child(canvas(|_, _, _| {}, paint).absolute().size_full())
        .when(stop, |gap| {
            let place = div().absolute().left(px((from + to) / 2. - MARK / 2.)).top(px(middle - MARK / 2.));
            gap.child(place.child(mark(n, t)))
        })
}

/// A still thread, like the ones in the agents' diagram.
fn draw(points: &[Point<f32>], origin: Point<Pixels>, t: Tintes, window: &mut Window) {
    let mut stroke = Trazo::nuevo();
    stroke.tira(&Curva::junto_a(points).en(origin), |_| THICK);
    stroke.pinta(t.hebra_fuerte(), window);
}

/// Its open end, pointing where it goes.
fn draw_tip(end: Point<f32>, toward: Point<f32>, origin: Point<Pixels>, t: Tintes, window: &mut Window) {
    let sideways = point(-toward.y, toward.x);
    let at = |back: f32, side: f32| {
        let x = end.x - toward.x * back + sideways.x * side;
        let y = end.y - toward.y * back + sideways.y * side;
        origin + point(px(x), px(y))
    };
    let mut path = PathBuilder::stroke(px(THICK + 0.1));
    path.move_to(at(TIP, -TIP));
    path.line_to(at(0.5, 0.));
    path.line_to(at(TIP, TIP));
    if let Ok(path) = path.build() {
        window.paint_path(path, t.hebra_fuerte());
    }
}
