//! What changes once and settles: a glow that comes or goes, a pill or the mascot turning into another. Only for short
//! changes: while one runs the whole view is painted again at every frame. What goes on moving is `clock` and
//! `capas.rs`.
//!
//! The spring is critically damped, so nothing bounces, and it is done in 280 ms. With animations off in Windows nothing
//! moves: all give at once where it ends. All are asked while rendering, each thing with an id of its own:
//!
//! - `spring::toward("glow-3", working, window, cx)`: goes to 1 as `working` turns on and back to 0 as it turns off. How
//!   much of the glow to show.
//! - `spring::changed("pill-3", state, window, cx)`: goes from 0 to 1 each time `state` is another one. How much of the
//!   new one to show.
//! - `spring::comes_in("panel-3", just_put, window, cx)`: goes from 0 to 1 once, for what has just come in. How much of
//!   it has arrived.
//!
//! What is seen for the first time is already there: opening kiri or a chat moves nothing. So is what comes back after a
//! time of not being drawn. The one exception is `comes_in` when it is told that the thing is new, which only the caller
//! knows.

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
    follow(id.into(), on, if on { 1. } else { 0. }, None, false, window, cx)
}

/// `new` only counts the first time it is asked for: afterwards it finishes what it began, whatever is said.
pub fn comes_in(id: impl Into<ElementId>, new: bool, window: &mut Window, cx: &mut App) -> f32 {
    follow(id.into(), (), 1., None, new, window, cx)
}

pub fn changed<K: PartialEq + 'static>(id: impl Into<ElementId>, key: K, window: &mut Window, cx: &mut App) -> f32 {
    follow(id.into(), key, 1., Some(0.), false, window, cx)
}

/// It rests at `end` while the key stays. With another key it goes there from `from`, or else from where it is.
fn follow<K: PartialEq + 'static>(
    id: ElementId,
    key: K,
    end: f32,
    from: Option<f32>,
    new: bool,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    if cx.reduce_motion() {
        return end;
    }
    let (value, moving) = window.with_global_id(id, |id, window| {
        window.with_element_state(id, |held: Option<(K, MotionScalar)>, _| {
            let (value, moving) = step(held, &key, end, from, new, Instant::now());
            ((value.value(), moving), (key, value))
        })
    });
    if moving {
        window.request_animation_frame();
    }
    value
}

/// One frame of it: what was held, brought up to `now`, and whether it still moves.
fn step<K: PartialEq>(
    held: Option<(K, MotionScalar)>,
    key: &K,
    end: f32,
    from: Option<f32>,
    new: bool,
    now: Instant,
) -> (MotionScalar, bool) {
    match held {
        None if new => {
            let mut value = MotionScalar::scalar(0.);
            // It starts counting at the next frame: the one that makes something new is heavy, and would eat its start.
            value.start_from([0.], [end], LASTS, Settle, now, true);
            (value, true)
        }
        None => (MotionScalar::scalar(end), false),
        Some((before, mut value)) => {
            let mut moving = value.advance(now);
            if before != *key {
                match from {
                    Some(from) => value.start_from([from], [end], LASTS, Settle, now, false),
                    None => value.retarget([end], LASTS, Settle, now, false),
                }
                moving = value.is_running();
            }
            (value, moving)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LASTS, step};

    #[test]
    fn what_has_just_come_in_starts_at_nothing_and_once_in_is_moving_no_more() {
        let start = Instant::now();
        let after = start + LASTS + Duration::from_millis(1);
        let (value, moving) = step(None, &(), 1., None, true, start);
        assert_eq!((value.value(), moving), (0., true));
        let (value, moving) = step(Some(((), value)), &(), 1., None, false, start);
        assert!(moving);
        let (value, moving) = step(Some(((), value)), &(), 1., None, false, after);
        assert_eq!((value.value(), moving), (1., false));
        let (value, moving) = step(Some(((), value)), &(), 1., None, false, after + LASTS);
        assert_eq!((value.value(), moving), (1., false));
        // What was there already is simply there.
        let (value, moving) = step(None, &(), 1., None, false, start);
        assert_eq!((value.value(), moving), (1., false));
    }
}
