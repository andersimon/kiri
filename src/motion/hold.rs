//! A button that has to be held down, for what cannot be undone. Pressing it starts a timer; the timer is what says yes,
//! and letting go, leaving the button, losing the keyboard or losing the window throws the timer away. So a click, or
//! anything shorter than the whole time, says nothing.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::piezas::Pulsable as _;
use crate::tema::ConTintes as _;

/// How long it has to be held.
const WHOLE: Duration = Duration::from_millis(900);

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// One time of holding it.
struct Attempt {
    began: Instant,
    /// It began with the window in front, so the window has to stay there.
    needs_front: bool,
    /// Dropping it stops it.
    _timer: Task<()>,
}

impl Attempt {
    fn stands(needs_front: bool, focused: bool, in_front: bool) -> bool {
        focused && (in_front || !needs_front)
    }
}

fn part_of(held: Duration) -> f32 {
    (held.as_secs_f32() / WHOLE.as_secs_f32()).min(1.)
}

struct Holding {
    focus: FocusHandle,
    attempt: Option<Attempt>,
}

impl Holding {
    fn start(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        // A key that repeats, or the mouse while a key holds it, does not begin again.
        if self.attempt.is_some() {
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(WHOLE).await;
            this.update_in(cx, |this, window, cx| {
                let Some(attempt) = this.attempt.take() else { return };
                cx.notify();
                if Attempt::stands(attempt.needs_front, this.focus.is_focused(window), window.is_window_active()) {
                    window.defer(cx, move |window, cx| then(window, cx));
                }
            })
            .ok();
        });
        self.attempt = Some(Attempt { began: Instant::now(), needs_front: window.is_window_active(), _timer: timer });
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.attempt.take().is_some() {
            cx.notify();
        }
    }
}

#[derive(IntoElement)]
pub struct Hold {
    id: ElementId,
    label: SharedString,
    then: Then,
}

impl Hold {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, then: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), label: label.into(), then: Rc::new(then) }
    }
}

impl RenderOnce for Hold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, label, then } = self;
        let t = cx.t();
        let holding = window.use_keyed_state(id.clone(), cx, |_, cx| Holding { focus: cx.focus_handle().tab_stop(true), attempt: None });
        let focus = holding.read(cx).focus.clone();
        let (focused, in_front) = (focus.is_focused(window), window.is_window_active());
        let done = match &holding.read(cx).attempt {
            Some(attempt) if Attempt::stands(attempt.needs_front, focused, in_front) => Some(part_of(attempt.began.elapsed())),
            Some(_) => {
                holding.update(cx, |holding, _| holding.attempt = None);
                None
            }
            None => None,
        };
        if done.is_some() {
            window.request_animation_frame();
        }

        let start = {
            let holding = holding.clone();
            move |window: &mut Window, cx: &mut App| holding.update(cx, |holding, cx| holding.start(then.clone(), window, cx))
        };
        let stop = move |cx: &mut App| holding.update(cx, |holding, cx| holding.stop(cx));
        let (by_mouse, by_key) = (start.clone(), start);
        let (up, up_out, left, key_up) = (stop.clone(), stop.clone(), stop.clone(), stop);
        // Under the words, a bar along the bottom that gets to the end when it counts.
        let bar = done.map(|done| div().absolute().left_0().bottom_0().h(px(3.)).w(relative(done)).bg(t.accent()));
        div()
            .id(id)
            .pulsable(label.clone())
            .track_focus(&focus)
            .relative()
            .overflow_hidden()
            .flex_none()
            .flex()
            .items_center()
            .h_6()
            .px_2p5()
            .rounded(px(7.))
            .border_1()
            .border_color(t.accent_ink())
            .text_sm()
            .text_color(t.ink())
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|style| style.bg(t.selected()))
            .when(done.is_some(), |button| button.bg(t.selected()))
            .focus_visible(|style| style.border_2())
            .child(label)
            .children(bar)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                // What is around it can be selected, and would take the keyboard away from it.
                cx.stop_propagation();
                window.focus(&focus, cx);
                by_mouse(window, cx);
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| up(cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| up_out(cx))
            .on_hover(move |inside, _, cx| {
                if !inside {
                    left(cx);
                }
            })
            .on_key_down(move |event, window, cx| {
                let holds = ["enter", "space"].contains(&event.keystroke.key.as_str()) && !event.keystroke.modifiers.modified();
                if holds {
                    cx.stop_propagation();
                }
                if holds && !event.is_held {
                    by_key(window, cx);
                }
            })
            .on_key_up(move |_, _, cx| key_up(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Attempt, Duration, WHOLE, part_of};

    #[test]
    fn it_is_full_only_when_the_whole_time_has_gone_by() {
        assert_eq!(WHOLE, Duration::from_millis(900));
        assert_eq!(part_of(Duration::ZERO), 0.);
        assert!((part_of(Duration::from_millis(450)) - 0.5).abs() < 0.01);
        assert!(part_of(Duration::from_millis(899)) < 1.);
        assert_eq!(part_of(Duration::from_secs(5)), 1.);
    }

    #[test]
    fn it_does_not_stand_without_the_keyboard_nor_if_the_window_goes_behind() {
        assert!(Attempt::stands(true, true, true));
        assert!(!Attempt::stands(true, false, true) && !Attempt::stands(true, true, false));
        // One that began with the window behind does not mind it staying there.
        assert!(Attempt::stands(false, true, false) && !Attempt::stands(false, false, false));
    }
}
