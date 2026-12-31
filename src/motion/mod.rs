//! The motion layer of kiri: what moves, and the smoke.
//!
//! Depth comes from still things, such as the chassis behind the plates (`chassis.rs`). The smoke (`smoke`) is only on the
//! seal of the start screen, on the working pill, on the 2px meters and on the hairline over the chat box. What changes
//! once settles with a short spring (`spring`); what goes on moving, the hairline and the breath of the emblem's edge
//! (`breath`) while an AI works, goes at the pace of a single clock (`clock`) and stops when it is not seen. Nothing moves if Windows asks for less motion. The numbers are those of `docs/brand/TOKENS.json`.

mod arc;
pub mod breath;
mod clock;
mod entrance;
mod hold;
mod qr;
pub mod smoke;
pub mod spring;
mod stroke;
mod track;
pub mod working;

use std::time::{Duration, Instant};

use gpui_kit::*;

pub use arc::{arco, corre_hasta};
pub use clock::{SeMueve, in_front, pon};
pub use entrance::Entrance;
pub use hold::Hold;
pub use qr::Codigo;
pub use stroke::{Curva, Fibra, Trazo};
pub use track::{Fill, tendida};

/// How often what moves calmly is painted: more often is not noticed and costs.
pub(crate) const EN_CALMA: Duration = Duration::from_millis(83);

/// And while an AI works, which is also how often what it writes is shown: both at once, so that the window is painted
/// once for the two.
pub(crate) const WORKING: Duration = Duration::from_millis(66);

/// How long something that arrives takes to settle.
const SETTLE: Duration = Duration::from_millis(320);

/// From 0 to 1 without jerks: it starts and arrives slowly.
pub(crate) fn suave(parte: f32) -> f32 {
    let parte = parte.clamp(0., 1.);
    parte * parte * (3. - 2. * parte)
}

/// From 0 to 1 arriving slowly.
pub(crate) fn frena(parte: f32) -> f32 {
    1. - (1. - parte.clamp(0., 1.)).powi(3)
}

/// How much is seen of what began to fade in then: from 0 to 1, once. Nothing yet if it has not begun. It asks for the
/// next frame while it lasts.
pub(crate) fn fade_in(since: Option<Instant>, window: &mut Window, cx: &App) -> f32 {
    let Some(since) = since else { return 0. };
    let part = since.elapsed().as_secs_f32() / SETTLE.as_secs_f32();
    if part >= 1. || cx.reduce_motion() {
        return 1.;
    }
    window.request_animation_frame();
    frena(part)
}
