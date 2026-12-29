//! The wolf that looks over the typing box, on the start screen and in every chat. It has a face for each moment and goes
//! from one to the next without jumps; when nothing happens, only its ears are left showing.
//!
//! The shapes and the numbers of its face are those of `recursos/marca/wolf.mjs`, on the same grid of 64.

use std::f32::consts::PI;
use std::sync::Arc;

use gpui_kit::*;

use super::haz::azar;
use super::{acerca, suave};
use crate::marca;
use crate::tema::{ConTintes as _, Tintes};

/// Lo que tarda en cerrar el ojo y en volver a abrirlo, en segundos.
const CIERRA: f32 = 0.08;
const ABRE: f32 = 0.18;
/// A wink: how long it takes to shut, stays shut and takes to open, in seconds.
const WINK: [f32; 3] = [0.09, 0.22, 0.2];
/// While it thinks, how long it looks to one side and how long it takes to cross to the other.
const HOLD: f32 = 1.4;
const CROSS: f32 = 0.5;
/// The little jump past its place when it rises to ask: how far, as part of the drawing, and for how long.
const HOP: (f32, f32) = (0.02, 0.5);

/// How much of the drawing shows above the box in each case. The ears end at 0.35 of it and the eye at about 0.6.
const OUT_ASLEEP: f32 = 0.33;
const OUT_FAILED: f32 = 0.63;
const OUT_CALM: f32 = 0.66;
const OUT_WINK: f32 = 0.7;
const OUT_AWAKE: f32 = 0.72;

/// What the wolf is living through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Moment {
    Calm,
    /// Someone is typing.
    Attentive,
    /// The AI is working.
    Thinking,
    /// It waits for the person.
    Asking,
    Failed,
    Asleep,
}

/// `lift` and `tilt` move the brow, up and in degrees; `open` is how far above the middle of the iris the lid stops; `x`
/// and `y`, where it looks; `lids`, 1 open and 0 shut.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Face {
    lift: f32,
    tilt: f32,
    open: f32,
    x: f32,
    y: f32,
    lids: f32,
}

const CALM: Face = Face { lift: 0., tilt: 0., open: 0., x: 0., y: 0., lids: 1. };
const AWAKE: Face = Face { lift: 1.3, tilt: -6., open: 2.2, ..CALM };
const LEFT: Face = Face { lift: 0.3, open: 0.7, x: -1.2, ..CALM };
const RIGHT: Face = Face { lift: 0.3, open: 0.7, x: 1.6, ..CALM };
const WINKING: Face = Face { tilt: 2., lids: 0., ..CALM };
const FAILED: Face = Face { lift: -1.2, tilt: 5., open: -0.9, y: 0.5, ..CALM };

impl Face {
    /// Part of the way from this face to another: 0 is this one and 1 the other.
    fn mix(self, to: Face, part: f32) -> Face {
        let mix = |a: f32, b: f32| a + (b - a) * part;
        Face {
            lift: mix(self.lift, to.lift),
            tilt: mix(self.tilt, to.tilt),
            open: mix(self.open, to.open),
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
            lids: mix(self.lids, to.lids),
        }
    }

    /// Every number gets closer to the other face's. Says whether it is already there.
    fn approach(&mut self, to: Face, seconds: f32, takes: f32) -> bool {
        acerca(&mut self.lift, to.lift, seconds, takes)
            & acerca(&mut self.tilt, to.tilt, seconds, takes)
            & acerca(&mut self.open, to.open, seconds, takes)
            & acerca(&mut self.x, to.x, seconds, takes)
            & acerca(&mut self.y, to.y, seconds, takes)
            & acerca(&mut self.lids, to.lids, seconds, takes)
    }
}

/// Where it looks after thinking for a while: 0 is to the left and 1 to the right.
fn gaze(seconds: f32) -> f32 {
    let there = seconds % (2. * (HOLD + CROSS));
    if there < HOLD + CROSS { suave((there - HOLD) / CROSS) } else { 1. - suave((there - 2. * HOLD - CROSS) / CROSS) }
}

pub(super) struct Asomado {
    /// De aquí sale cada cuánto parpadea: en cada chat, a su aire.
    semilla: u64,
    moment: Moment,
    /// The face it has now, on its way to the one of the moment, and how much of it shows.
    face: Face,
    out: f32,
    parpadeos: u64,
    /// Lo que falta para el siguiente; mientras dura, por debajo de cero.
    falta: f32,
    /// Seconds it has been thinking, and into a wink or a jump if there is one.
    thinking: f32,
    winking: Option<f32>,
    hopping: Option<f32>,
    /// Its head without brow or eye, and whether it is the one of the dark theme. The first time it takes a moment to be
    /// there.
    cuerpo: Option<(bool, Arc<RenderImage>)>,
}

impl Asomado {
    pub fn nuevo(semilla: u64) -> Self {
        let mut este = Self {
            semilla,
            moment: Moment::Calm,
            face: CALM,
            out: OUT_CALM,
            parpadeos: 0,
            falta: 0.,
            thinking: 0.,
            winking: None,
            hopping: None,
            cuerpo: None,
        };
        este.falta = este.hasta_el_siguiente();
        este
    }

    /// Hay que llamarlo antes de pintarlo: trae el dibujo del tema que haya.
    pub fn prepara(&mut self, lado: f32, window: &mut Window, cx: &mut App) {
        let oscuro = cx.t().oscuro;
        if self.cuerpo.as_ref().is_none_or(|(de_noche, _)| *de_noche != oscuro) {
            self.cuerpo = marca::asomado(oscuro, lado).use_render_image(window, cx).map(|head| (oscuro, head));
        }
    }

    fn hasta_el_siguiente(&self) -> f32 {
        4. + 5. * azar(self.semilla, 100 + self.parpadeos)
    }

    pub fn pon(&mut self, moment: Moment) {
        if self.moment == moment {
            return;
        }
        match moment {
            Moment::Thinking => self.thinking = 0.,
            Moment::Asking => _ = self.hopping.get_or_insert(0.),
            _ => {}
        }
        self.moment = moment;
    }

    /// The AI has just finished.
    pub fn wink(&mut self) {
        self.winking.get_or_insert(0.);
        // No blink right on top of it; one that is already going on carries on.
        if self.falta > 0. {
            self.falta = self.falta.max(2.);
        }
    }

    /// The face of the moment and how much of the wolf has to show.
    fn quiere(&self) -> (Face, f32) {
        let (face, out) = match self.moment {
            Moment::Calm => (CALM, OUT_CALM),
            Moment::Attentive | Moment::Asking => (AWAKE, OUT_AWAKE),
            Moment::Thinking => (LEFT.mix(RIGHT, gaze(self.thinking)), OUT_CALM),
            Moment::Failed => (FAILED, OUT_FAILED),
            Moment::Asleep => (Face { lids: 0., ..CALM }, OUT_ASLEEP),
        };
        // It winks with its head a little higher.
        (face, if self.winking.is_some() { out.max(OUT_WINK) } else { out })
    }

    /// Sin moverse: a donde tenga que estar.
    pub fn de_golpe(&mut self) {
        (self.winking, self.hopping) = (None, None);
        if self.falta <= 0. {
            self.falta = self.hasta_el_siguiente();
        }
        (self.face, self.out) = self.quiere();
        // Without motion it does not look around.
        if self.moment == Moment::Thinking {
            self.face = CALM;
        }
    }

    /// Devuelve si se está moviendo.
    pub fn pasa(&mut self, segundos: f32) -> bool {
        if self.moment == Moment::Thinking {
            self.thinking += segundos;
        }
        self.winking = self.winking.map(|lleva| lleva + segundos).filter(|lleva| *lleva < WINK.iter().sum());
        self.hopping = self.hopping.map(|lleva| lleva + segundos).filter(|lleva| *lleva < HOP.1);
        let (face, out) = self.quiere();
        let tarda = if self.moment == Moment::Asleep { 0.6 } else { 0.08 };
        let quieto = self.face.approach(face, segundos, tarda) & acerca(&mut self.out, out, segundos, tarda);
        let busy = !quieto || self.winking.is_some() || self.hopping.is_some();
        if self.moment == Moment::Asleep {
            return busy;
        }
        // After a failure it blinks half as often.
        let pace = if self.moment == Moment::Failed && self.falta > 0. { 0.5 } else { 1. };
        self.falta -= segundos * pace;
        if self.falta < -(CIERRA + ABRE) {
            self.parpadeos += 1;
            self.falta = self.hasta_el_siguiente();
        }
        busy || self.falta < 0. || self.moment == Moment::Thinking
    }

    /// The face as it is seen: with the blink or the wink on top.
    fn shown(&self) -> Face {
        let lleva = (-self.falta).max(0.);
        let blink = if lleva < CIERRA { suave(lleva / CIERRA) } else { 1. - suave((lleva - CIERRA) / ABRE) };
        let [shut, held, open] = WINK;
        let wink = self.winking.map_or(0., |lleva| {
            if lleva < shut { suave(lleva / shut) } else { 1. - suave((lleva - shut - held) / open) }
        });
        let mut face = self.face.mix(Face { tilt: WINKING.tilt, ..self.face }, wink);
        face.lids *= 1. - blink.max(wink);
        face
    }

    /// How much of the wolf shows, with the jump.
    fn showing(&self) -> f32 {
        self.out + self.hopping.map_or(0., |lleva| HOP.0 * (PI * lleva / HOP.1).sin())
    }

    /// Lo pinta como si estuviera detrás del cuadro. `der` es hasta dónde llega por la derecha y `borde`, el de arriba
    /// del cuadro. `sube` es lo que ha subido ya la primera vez, de 0 a 1.
    pub fn pinta(&self, der: f32, borde: f32, lado: f32, sube: f32, t: &Tintes, window: &mut Window) {
        let Some((_, head)) = &self.cuerpo else { return };
        // En píxeles enteros, como lo pone Windows: si no, el ojo y la cara se separan medio píxel.
        let escala = window.scale_factor();
        let encaja = |valor: f32| (valor * escala).round() / escala;
        let esquina = point(encaja(der - lado), encaja(borde - lado * self.showing() * sube));
        let zona = Bounds { origin: esquina.map(px), size: size(px(lado), px(lado)) };
        // De ahí para abajo está detrás del cuadro.
        let asoma = Bounds::from_corners(zona.origin, point(zona.right(), px(encaja(borde))));
        let (face, ink) = (self.shown(), t.wolf_ink());
        let en = |(x, y): Punto| point(px(esquina.x + x * lado / 64.), px(esquina.y + y * lado / 64.));
        window.with_content_mask(Some(ContentMask { bounds: asoma }), |window| {
            // What passes behind does not show through it nor stick to it.
            for camino in [PathBuilder::fill(), PathBuilder::stroke(px(EDGE * lado / 64.))] {
                outline(camino, en, t.pano(), window);
            }
            for (part, shape) in eye(face) {
                let color = match part {
                    Part::Lid | Part::Pupil => black(),
                    Part::Iris => t.azul(),
                    Part::Shut => ink,
                };
                rellena(shape.into_iter().map(en), color, window);
            }
            // The head and the brow cover what sticks out of the eye.
            window.paint_image(zona, zona, Corners::default(), head.clone(), 0, false).ok();
            rellena(brow(face).into_iter().map(en), ink, window);
        });
    }
}

fn rellena(mut puntos: impl Iterator<Item = Point<Pixels>>, color: Hsla, window: &mut Window) {
    let Some(primero) = puntos.next() else { return };
    let mut camino = PathBuilder::fill();
    camino.move_to(primero);
    puntos.for_each(|punto| camino.line_to(punto));
    camino.close();
    if let Ok(camino) = camino.build() {
        window.paint_path(camino, color);
    }
}

/// The whole head with the forehead closed.
fn outline(mut camino: PathBuilder, en: impl Fn(Punto) -> Point<Pixels>, color: Hsla, window: &mut Window) {
    camino.move_to(en(EAR_TIP));
    for side in OUTLINE {
        match side {
            Side::Line(to) => camino.line_to(en(to)),
            Side::Curve(a, b, to) => camino.cubic_bezier_to(en(to), en(a), en(b)),
        }
    }
    camino.close();
    if let Ok(camino) = camino.build() {
        window.paint_path(camino, color);
    }
}

type Punto = (f32, f32);

enum Side {
    Line(Punto),
    Curve(Punto, Punto, Punto),
}
use Side::{Curve, Line};

/// How wide the edge around the head is, half of it outside.
const EDGE: f32 = 5.;
const EAR_TIP: Punto = (13.52, 1.28);
const OUTLINE: [Side; 24] = [
    Line((25.68, 14.96)),
    Line((38.32, 14.96)),
    Line((50.48, 1.28)),
    Curve((53.76, 7.84), (54.72, 17.04), (53.04, 25.2)),
    Line((59.28, 38.64)),
    Line((53.2, 37.2)),
    Line((56.24, 42.24)),
    Curve((52., 43.2), (47.76, 45.76), (44.56, 49.12)),
    Line((46.64, 43.04)),
    Line((42.96, 46.48)),
    Line((41.2, 56.)),
    Line((38.08, 59.04)),
    Line((35.76, 61.76)),
    Curve((33.44, 63.04), (30.56, 63.04), (28.24, 61.76)),
    Line((25.92, 59.04)),
    Line((22.8, 56.)),
    Line((21.04, 46.48)),
    Line((17.36, 43.04)),
    Line((19.44, 49.12)),
    Curve((16.24, 45.76), (12., 43.2), (7.76, 42.24)),
    Line((10.8, 37.2)),
    Line((4.72, 38.64)),
    Line((10.96, 25.2)),
    Curve((9.28, 17.04), (10.24, 7.84), (13.52, 1.28)),
];

const BROW: [Punto; 6] =
    [(17.28, 24.16), (30.56, 30.8), (28.64, 34.64), (15.12, 29.28), (13.04, 28.64), (15.04, 25.04)];
/// What the brow turns on.
const HINGE: Punto = (15.4, 26.8);
/// How steep the lid is when nothing moves.
const SLANT: f32 = 0.381;
/// The eye: its middle, the radius of iris and pupil, the thickness of the lid and the height of the line left when shut.
const EYE: Punto = (23.04, 34.);
const IRIS: f32 = 3.76;
const PUPIL: f32 = 1.6;
const LID: f32 = 1.9;
const SHUT: f32 = 0.7;

fn brow(face: Face) -> [Punto; 6] {
    let (sin, cos) = face.tilt.to_radians().sin_cos();
    BROW.map(|(x, y)| {
        let (dx, dy) = (x - HINGE.0, y - HINGE.1);
        (HINGE.0 + dx * cos - dy * sin, HINGE.1 + dx * sin + dy * cos - face.lift)
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Lid,
    Iris,
    Pupil,
    /// The line left when it is shut.
    Shut,
}

/// The shapes of the eye, in the order they are painted.
fn eye(face: Face) -> Vec<(Part, Vec<Punto>)> {
    let (sin, cos) = (SLANT.atan() + face.tilt.to_radians()).sin_cos();
    let (cx, cy) = (EYE.0 + face.x, EYE.1 + face.y);
    let turned = |u: f32, v: f32| (cx + u * cos - v * sin, cy + u * sin + v * cos);
    // `u` goes along the lid and `v` down from it. Shutting it squashes everything towards one line.
    let put = |u: f32, v: f32| turned(u, SHUT + (v - SHUT) * face.lids);
    // The part of a disc between two heights.
    let slice = |r: f32, from: f32, to: f32| -> Option<Vec<Punto>> {
        let (top, bottom) = (from.max(-r), to.min(r));
        if bottom - top < 0.05 {
            return None;
        }
        let (start, end) = ((top / r).asin(), (bottom / r).asin());
        let heights = (0..17).map(|k| r * (start + (end - start) * k as f32 / 16.).sin());
        let half = |v: f32| (r * r - v * v).max(0.).sqrt();
        let right = heights.clone().map(|v| put(half(v), v));
        Some(right.chain(heights.rev().map(|v| put(-half(v), v))).collect())
    };
    let mut shapes = vec![];
    if face.lids > 0.08 {
        let lid = -face.open;
        let parts = [
            (Part::Lid, slice(IRIS, lid - LID, lid + 0.02)),
            (Part::Iris, slice(IRIS, lid, 9.)),
            (Part::Pupil, slice(PUPIL, lid, 9.)),
        ];
        shapes.extend(parts.into_iter().filter_map(|(part, shape)| Some((part, shape?))));
    }
    let thick = (1. - face.lids / 0.35).max(0.) * 1.15;
    if thick > 0.05 {
        let wide = IRIS * 1.05;
        let at = |k: i32, side: f32| {
            let u = -1. + k as f32 / 6.;
            let v = SHUT + 1.1 * (1. - u * u) + side * thick / 2. * (1. - u * u * 0.92).sqrt();
            turned(u * wide, v)
        };
        let upper = (0..13).map(|k| at(k, -1.));
        shapes.push((Part::Shut, upper.chain((0..13).rev().map(|k| at(k, 1.))).collect()));
    }
    shapes
}

#[cfg(test)]
mod pruebas {
    use super::{
        AWAKE, Asomado, CALM, EYE, FAILED, Face, IRIS, LEFT, Moment, OUT_ASLEEP, OUT_AWAKE, OUT_CALM, OUT_FAILED, Part,
        RIGHT, SLANT, WINKING, eye,
    };

    /// Lets it live for a while, and says whether it still asked to move at the end.
    fn live(wolf: &mut Asomado, seconds: f32) -> bool {
        (0..(seconds / 0.02) as usize).fold(false, |_, _| wolf.pasa(0.02))
    }

    /// The seconds at which the eye shuts.
    fn shuts(wolf: &mut Asomado, seconds: f32) -> Vec<f32> {
        let mut before = 1.;
        let mut when = vec![];
        for step in 0..(seconds / 0.02) as usize {
            wolf.pasa(0.02);
            let lids = wolf.shown().lids;
            if lids < 0.05 && before >= 0.05 {
                when.push(step as f32 * 0.02);
            }
            before = lids;
        }
        when
    }

    #[test]
    fn it_blinks_every_four_to_nine_seconds_and_each_in_its_own_time() {
        let [one, other] = [7, 8].map(|seed| shuts(&mut Asomado::nuevo(seed), 60.));
        for pair in one.windows(2).chain(other.windows(2)) {
            assert!((4. ..=9.5).contains(&(pair[1] - pair[0])), "{pair:?}");
        }
        assert!(one.len() > 5 && one != other);
    }

    #[test]
    fn the_iris_stays_between_lid_and_rim_and_is_gone_when_shut() {
        for face in [CALM, AWAKE, LEFT, RIGHT, WINKING, FAILED] {
            let shapes = eye(face);
            let iris = shapes.iter().find(|(part, _)| *part == Part::Iris);
            assert_eq!(iris.is_some(), face.lids > 0., "{face:?}");
            let Some((_, rim)) = iris else { continue };
            // Back from the drawing to the eye's own axes.
            let (sin, cos) = (SLANT.atan() + face.tilt.to_radians()).sin_cos();
            for (x, y) in rim {
                let (dx, dy) = (x - EYE.0 - face.x, y - EYE.1 - face.y);
                let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
                assert!(v > -face.open - 0.01 && u.hypot(v) < IRIS + 0.01, "{face:?} {u} {v}");
            }
        }
    }

    #[test]
    fn each_moment_ends_in_its_face_and_stops_moving_except_thinking() {
        let mut wolf = Asomado::nuevo(1);
        for (moment, face, out) in [
            (Moment::Attentive, AWAKE, OUT_AWAKE),
            (Moment::Thinking, LEFT, OUT_CALM),
            (Moment::Asking, AWAKE, OUT_AWAKE),
            (Moment::Failed, FAILED, OUT_FAILED),
            (Moment::Asleep, Face { lids: 0., ..CALM }, OUT_ASLEEP),
            (Moment::Calm, CALM, OUT_CALM),
        ] {
            wolf.pon(moment);
            wolf.falta = 100.;
            let moving = live(&mut wolf, if moment == Moment::Asleep { 4. } else { 1. });
            assert_eq!((wolf.shown(), wolf.showing()), (face, out), "{moment:?}");
            assert_eq!(moving, moment == Moment::Thinking, "{moment:?}");
        }
    }

    #[test]
    fn it_winks_once() {
        let mut wolf = Asomado::nuevo(1);
        wolf.wink();
        assert_eq!(shuts(&mut wolf, 1.5).len(), 1);
        assert!(!wolf.pasa(0.02) && wolf.shown() == CALM);
    }

    #[test]
    fn asleep_it_neither_blinks_nor_asks_to_move() {
        let mut wolf = Asomado::nuevo(1);
        wolf.pon(Moment::Asleep);
        live(&mut wolf, 8.);
        assert!((0..800).all(|_| !wolf.pasa(0.02)));
    }
}
