//! What changes once and settles: a glow that comes or goes, a pill or the mascot turning into another. Only for short
//! changes: while one runs the whole view is painted again at every frame. What goes on moving is `clock` and
//! `capas.rs`.
//!
//! The spring is critically damped, so nothing bounces, and it is done in 280 ms. With animations off in Windows nothing
//! moves: both give at once where it ends. Both are asked while rendering, each thing with an id of its own:
//!
//! - `spring::toward("glow-3", working, window, cx)`: goes to 1 as `working` turns on and back to 0 as it turns off. How
//!   much of the glow to show.
//! - `spring::changed("pill-3", state, window, cx)`: goes from 0 to 1 each time `state` is another one. How much of the
//!   new one to show.
//!
//! What is seen for the first time is already there: opening kiri or a chat moves nothing. So is what comes back after a
//! time of not being drawn.

// Nothing asks for it yet: the redesign's next step does.
#![allow(dead_code)]

use std::time::{Duration, Instant};

use gpui_animation::MotionScalar;
use gpui_animation::transition::{Transition, spring::Spring};
use gpui_kit::*;

const LASTS: Duration = Duration::from_millis(280);
/// The damping is twice the root of the stiffness: the critical one.
const SPRING: Spring = Spring::new(900., 60.);

/// The spring, cut where it can no longer be seen to move.
struct Settle;

impl Transition for Settle {
    fn calculate(&self, part: f32) -> f32 {
        SPRING.sample_with_velocity(part * LASTS.as_secs_f32(), 0.).0
    }
}

pub fn toward(id: impl Into<ElementId>, on: bool, window: &mut Window, cx: &mut App) -> f32 {
    follow(id.into(), on, if on { 1. } else { 0. }, None, window, cx)
}

pub fn changed<K: PartialEq + 'static>(id: impl Into<ElementId>, key: K, window: &mut Window, cx: &mut App) -> f32 {
    follow(id.into(), key, 1., Some(0.), window, cx)
}

/// It rests at `end` while the key stays. With another key it goes there from `from`, or else from where it is.
fn follow<K: PartialEq + 'static>(
    id: ElementId,
    key: K,
    end: f32,
    from: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    if cx.reduce_motion() {
        return end;
    }
    let (value, moving) = window.with_global_id(id, |id, window| {
        window.with_element_state(id, |held: Option<(K, MotionScalar)>, _| {
            let now = Instant::now();
            let (value, moving) = match held {
                None => (MotionScalar::scalar(end), false),
                Some((before, mut value)) => {
                    let mut moving = value.advance(now);
                    if before != key {
                        match from {
                            Some(from) => value.start_from([from], [end], LASTS, Settle, now, false),
                            None => value.retarget([end], LASTS, Settle, now, false),
                        }
                        moving = value.is_running();
                    }
                    (value, moving)
                }
            };
            ((value.value(), moving), (key, value))
        })
    });
    if moving {
        window.request_animation_frame();
    }
    value
}
