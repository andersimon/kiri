//! The breath of a light while an AI works: from dim to full and back, slowly. There is one for all, in the moving layer,
//! so that the hairline of the emblem in the rail and on the start screen go together and nothing still is painted again.
//! It goes on only while something asks for it (`clock`).

use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::*;

use super::{SeMueve, WORKING, clock};

/// How long from dim to dim, in seconds.
const PERIOD: f32 = 3.6;
/// The least of the light there is.
const DIM: f32 = 0.25;

/// Where in its breath it is, from 0 to 1.
#[derive(Default)]
struct Breath(f32);

impl SeMueve for Breath {
    fn pasa(&mut self, segundos: f32) -> Duration {
        self.0 = (self.0 + segundos / PERIOD).fract();
        WORKING
    }
}

/// How strong the light is there: it leaves and reaches both ends slowly.
fn strength(phase: f32) -> f32 {
    DIM + (1. - DIM) * (1. - (phase * TAU).cos()) / 2.
}

#[derive(Default)]
struct TheBreath(Option<Entity<Breath>>);

impl Global for TheBreath {}

fn the_breath(cx: &mut App) -> Entity<Breath> {
    if let Some(breath) = &cx.default_global::<TheBreath>().0 {
        return breath.clone();
    }
    let breath = cx.new(|_| Breath::default());
    cx.set_global(TheBreath(Some(breath.clone())));
    breath
}

/// Called while what is still is placed: from then on `paint` is called on top of it at each step, with how strong the
/// light is. Not for when Windows asks for less motion: whoever calls paints it still then.
pub fn over(paint: impl Fn(f32, &mut Window, &mut App) + 'static, window: &Window, cx: &mut App) {
    let breath = the_breath(cx);
    let paint = move |breath: &mut Breath, window: &mut Window, cx: &mut Context<Breath>| paint(strength(breath.0), window, cx);
    clock::pon(&breath, paint, window, cx);
}

/// How strong it is right now, for what stops breathing and gives way to something else.
pub fn now(cx: &mut App) -> f32 {
    let breath = the_breath(cx);
    strength(breath.read(cx).0)
}
