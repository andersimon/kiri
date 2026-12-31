//! How much a model thinks, chosen on a plain stepped track: a 2px line, a square notch for each level and a small
//! rectangular handle that is dragged along it. The arrows are read by the list it is in.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::modelos::Regla;
use crate::motion::frena;
use crate::piezas::Pulsable as _;
use crate::tema::ConTintes as _;

/// A level has been asked for, with its value.
pub struct Pide(pub &'static str);

/// How long the handle takes to get to its level.
const SNAP: Duration = Duration::from_millis(180);
/// The room the track takes, and the line with the name of the level.
const HEIGHT: f32 = 46.;
const NAME_LINE: f32 = 30.;
const THICK: f32 = 2.;
const NOTCH: f32 = 10.;
/// The notch of an end, while it says that there is no further to go.
const NOTCH_AT_END: f32 = 18.;
const HANDLE: (f32, f32) = (8., 18.);

/// Where the handle is, from 0, the first level, to 1, the last one.
#[derive(Debug, Default)]
struct Handle {
    steps: usize,
    from: f32,
    to: f32,
    /// Since when it has been on its way. `None` if it is there.
    since: Option<Instant>,
    /// Where the finger is, while it is held. It may be past an end.
    finger: Option<f32>,
}

impl Handle {
    /// Already at its level.
    fn at_step(steps: usize, step: usize) -> Self {
        let mut handle = Self { steps, ..Default::default() };
        (handle.from, handle.to) = (handle.part(step), handle.part(step));
        handle
    }

    fn part(&self, step: usize) -> f32 {
        step as f32 / self.steps.saturating_sub(1).max(1) as f32
    }

    /// The level that a place of the track is closest to.
    fn nearest(&self, part: f32) -> usize {
        (part.clamp(0., 1.) * self.steps.saturating_sub(1) as f32).round() as usize
    }

    fn at(&self, now: Instant) -> f32 {
        if let Some(finger) = self.finger {
            return finger.clamp(0., 1.);
        }
        let Some(since) = self.since else { return self.to };
        let part = now.duration_since(since).as_secs_f32() / SNAP.as_secs_f32();
        if part >= 1. { self.to } else { self.from + (self.to - self.from) * frena(part) }
    }

    fn moving(&self, now: Instant) -> bool {
        self.since.is_some_and(|since| now.duration_since(since) < SNAP)
    }

    /// Goes to a level from wherever it is. With less motion, at once.
    fn go(&mut self, step: usize, now: Instant, still: bool) {
        let to = self.part(step);
        if still {
            (self.to, self.since) = (to, None);
        } else if to != self.to {
            (self.from, self.to, self.since) = (self.at(now), to, Some(now));
        }
    }

    /// Lets go of it: it goes from under the finger to the closest level, which is the one said back.
    fn release(&mut self, now: Instant) -> Option<usize> {
        let finger = self.finger.take()?;
        let step = self.nearest(finger);
        (self.from, self.to, self.since) = (finger.clamp(0., 1.), self.part(step), Some(now));
        Some(step)
    }
}

pub struct Esfuerzo {
    regla: Regla,
    estrecha: bool,
    handle: Handle,
    /// What has been asked for and is not in the `Regla` yet.
    pedido: Option<usize>,
    /// Where the track is painted.
    zona: Rc<Cell<Bounds<Pixels>>>,
    /// The end an arrow has pushed against, the last one or the first, and when.
    bumped: Option<(bool, Instant)>,
}

impl EventEmitter<Pide> for Esfuerzo {}

impl Esfuerzo {
    pub fn nuevo() -> Self {
        let regla = Regla { modelo: String::new(), pasos: vec![], en: None, a_mano: false };
        Self { regla, estrecha: false, handle: Handle::default(), pedido: None, zona: Rc::default(), bumped: None }
    }

    /// What there is right now. Said each time the list it is in is painted.
    pub fn pon(&mut self, regla: Regla, estrecha: bool) {
        self.estrecha = estrecha;
        if self.regla == regla {
            return;
        }
        self.pedido = None;
        if self.regla.pasos != regla.pasos {
            // It is another model's: it comes out already in its place.
            self.handle = Handle::at_step(regla.pasos.len(), regla.en.unwrap_or(0));
        }
        self.regla = regla;
    }

    /// More, or less, has been asked for, and it is at the end already.
    pub fn topa(&mut self, hacia: isize, cx: &mut Context<Self>) {
        self.bumped = Some((hacia > 0, Instant::now()));
        cx.notify();
    }

    fn se_queda(&self) -> Option<usize> {
        self.pedido.or(self.regla.en)
    }

    /// The one that is read: while dragging, the one that would stay if it were let go now.
    fn se_lee(&self) -> Option<usize> {
        self.handle.finger.map(|finger| self.handle.nearest(finger)).or_else(|| self.se_queda())
    }

    /// Whether it is the person's choice, not the model's own.
    fn a_mano(&self) -> bool {
        self.pedido.is_some() || self.regla.a_mano || self.handle.finger.is_some()
    }

    fn pide(&mut self, paso: usize, cx: &mut Context<Self>) {
        if self.se_queda() != Some(paso) || (self.pedido.is_none() && !self.regla.a_mano) {
            self.pedido = Some(paso);
            cx.emit(Pide(self.regla.pasos[paso].valor));
        }
        cx.notify();
    }

    /// Where the mouse falls, from 0 to 1 between the first level and the last.
    fn parte_en(&self, x: Pixels) -> f32 {
        let zona = self.zona.get();
        let steps = self.regla.pasos.len().max(1) as f32;
        let cell = f32::from(zona.size.width) / steps;
        (f32::from(x - zona.left()) - cell / 2.) / (cell * (steps - 1.)).max(1.)
    }

    fn lleva(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.handle.finger = Some(self.parte_en(x));
        cx.notify();
    }

    fn suelta(&mut self, cx: &mut Context<Self>) {
        if let Some(step) = self.handle.release(Instant::now()) {
            self.pide(step, cx);
        }
    }

    /// The name of the level, big, and what it means.
    fn nombre(&self, cx: &App) -> impl IntoElement + use<> {
        let t = cx.t();
        let aqui = self.se_lee();
        let nombre: SharedString =
            aqui.map_or_else(|| t!("effort.not_set").into(), |paso| self.regla.pasos[paso].nombre.into());
        let a_mano = self.a_mano();
        let grande = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(rems(1.45))
            .line_height(px(NAME_LINE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if a_mano { t.accent_ink() } else { t.ink() })
            .child(nombre);
        let de_siempre = (!a_mano && aqui.is_some()).then(|| {
            div().flex_none().text_sm().text_color(t.ink_muted()).child(t!("effort.its_default").into_owned())
        });
        let explica = SharedString::from(match aqui {
            None => t!("effort.choose"),
            Some(paso) => t!(self.regla.pasos[paso].explica),
        });
        div()
            .v_flex()
            .child(div().h_flex().gap(px(12.)).child(grande).children(de_siempre))
            .child(div().truncate().text_sm().text_color(t.ink_muted()).child(explica))
    }

    /// The track and the names of its levels: it can be taken hold of anywhere.
    fn arrastra(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.t();
        let coge = cx.listener(|este, raton: &MouseDownEvent, window: &mut Window, cx| {
            // The keyboard stays where it was: if it left, the list would close.
            window.prevent_default();
            cx.stop_propagation();
            este.lleva(raton.position.x, cx);
        });
        let aqui = self.se_lee();
        let pasos: Vec<_> = (0..self.regla.pasos.len())
            .map(|paso| {
                let nivel = self.regla.pasos[paso];
                let es = aqui == Some(paso);
                div()
                    .id(("paso", paso))
                    .pulsable(nivel.nombre)
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .whitespace_nowrap()
                    .text_xs()
                    .line_height(rems(1.2))
                    .text_color(if es { t.ink() } else { t.ink_muted() })
                    .when(!es, |paso| paso.hover(|paso| paso.text_color(t.ink_soft())))
                    .child(nivel.corto)
                    .on_click(cx.listener(move |este, _, _, cx| este.pide(paso, cx)))
            })
            .collect();
        div()
            .id("arrastra")
            .v_flex()
            .when(self.estrecha, |zona| zona.mx(px(-8.)))
            .cursor(if self.handle.finger.is_some() { CursorStyle::ClosedHand } else { CursorStyle::PointingHand })
            .on_mouse_down(MouseButton::Left, coge)
            .child(canvas(|_, _, _| {}, self.pinta(cx)).h(px(HEIGHT)).w_full())
            .child(div().flex().children(pasos))
    }

    /// What is drawn, and who hears the mouse while the handle is held: it may leave this place, and kiri too.
    fn pinta(&self, cx: &mut Context<Self>) -> impl FnOnce(Bounds<Pixels>, (), &mut Window, &mut App) + 'static + use<> {
        let t = cx.t();
        let este = cx.entity().downgrade();
        let (zona, cogida) = (self.zona.clone(), self.handle.finger.is_some());
        // In the accent, what has been chosen; in ink, the model's own.
        let (color, rest) = (if self.a_mano() { t.accent() } else { t.ink() }, t.line_strong());
        let (steps, known) = (self.regla.pasos.len(), self.se_lee().is_some());
        let at = self.handle.at(Instant::now());
        let parts: Vec<f32> = (0..steps).map(|step| self.handle.part(step)).collect();
        let bumped = self.bumped.filter(|(_, when)| when.elapsed() < SNAP).map(|(last, _)| last);
        let bumped = bumped.filter(|_| !cx.reduce_motion());
        move |sitio, (), window, _| {
            zona.set(sitio);
            if cogida {
                let (moved, released) = (este.clone(), este.clone());
                window.on_mouse_event(move |raton: &MouseMoveEvent, fase, _, cx| {
                    if fase == DispatchPhase::Capture {
                        moved
                            .update(cx, |este, cx| {
                                // Let go outside the window, and nobody said so.
                                if raton.pressed_button.is_none() { este.suelta(cx) } else { este.lleva(raton.position.x, cx) }
                            })
                            .ok();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, fase, _, cx| {
                    if fase == DispatchPhase::Capture {
                        released.update(cx, |este, cx| este.suelta(cx)).ok();
                    }
                });
            }
            let cell = sitio.size.width / steps.max(1) as f32;
            let (first, long) = (sitio.left() + cell / 2., cell * steps.saturating_sub(1) as f32);
            let middle = sitio.center().y;
            let bar = |from: Pixels, width: Pixels| {
                Bounds::new(point(from, middle - px(THICK / 2.)), size(width, px(THICK)))
            };
            let block = |part: f32, width: f32, height: f32| {
                Bounds::centered_at(point(first + long * part, middle), size(px(width), px(height)))
            };
            window.paint_quad(fill(bar(first, long), rest));
            if known {
                window.paint_quad(fill(bar(first, long * at), color));
            }
            for (step, part) in parts.iter().enumerate() {
                let end = bumped.is_some_and(|last| step == if last { steps - 1 } else { 0 });
                let passed = known && *part <= at;
                let notch = block(*part, THICK, if end { NOTCH_AT_END } else { NOTCH });
                window.paint_quad(fill(notch, if passed { color } else { rest }));
            }
            if known {
                window.paint_quad(fill(block(at, HANDLE.0, HANDLE.1), color));
            }
        }
    }
}

impl Render for Esfuerzo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        self.handle.go(self.se_queda().unwrap_or(0), now, cx.reduce_motion());
        let bumping = self.bumped.is_some_and(|(_, when)| when.elapsed() < SNAP) && !cx.reduce_motion();
        if self.handle.moving(now) || bumping {
            window.request_animation_frame();
        }
        div().v_flex().w_full().child(self.nombre(cx)).child(self.arrastra(cx))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Handle, SNAP};

    #[test]
    fn the_handle_gets_to_its_level_without_going_past_it_and_stays() {
        let start = Instant::now();
        let mut handle = Handle::at_step(5, 0);
        handle.go(3, start, false);
        let places: Vec<f32> = (0..=20).map(|n| handle.at(start + SNAP * n / 20)).collect();
        assert!(places.windows(2).all(|pair| pair[0] <= pair[1]), "{places:?}");
        assert_eq!((places[0], places[20], handle.at(start + SNAP * 9)), (0., 0.75, 0.75));
        assert!(!handle.moving(start + SNAP));
    }

    #[test]
    fn held_it_goes_with_the_finger_and_let_go_it_goes_to_the_closest_level() {
        let start = Instant::now();
        let mut handle = Handle::at_step(5, 0);
        handle.finger = Some(0.6);
        assert_eq!(handle.at(start), 0.6);
        assert_eq!([0., 0.12, 0.13, 0.6, 0.9, 7.].map(|part| handle.nearest(part)), [0, 0, 1, 2, 4, 4]);
        assert_eq!(handle.release(start), Some(2));
        assert_eq!((handle.at(start), handle.at(start + SNAP)), (0.6, 0.5));
        assert_eq!(handle.release(start), None);
    }

    #[test]
    fn past_an_end_it_stops_at_the_end() {
        let start = Instant::now();
        let mut handle = Handle::at_step(5, 2);
        handle.finger = Some(1.3);
        assert_eq!(handle.at(start), 1.);
        assert_eq!(handle.release(start), Some(4));
        assert_eq!(handle.at(start), 1.);
        handle.finger = Some(-0.4);
        assert_eq!(handle.at(start), 0.);
    }

    #[test]
    fn sent_elsewhere_halfway_it_does_not_jump_and_with_less_motion_it_is_there_at_once() {
        let start = Instant::now();
        let halfway = start + Duration::from_millis(60);
        let mut handle = Handle::at_step(5, 0);
        handle.go(4, start, false);
        let was = handle.at(halfway);
        handle.go(1, halfway, false);
        assert_eq!(handle.at(halfway), was);
        handle.go(3, halfway, true);
        assert_eq!((handle.at(halfway), handle.moving(halfway)), (0.75, false));
    }
}
