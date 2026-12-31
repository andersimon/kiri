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
/// If the window was stuck and the timer is heard later than this, nobody knows whether it was still held: it says nothing.
/// Windows covers a window that is stuck for five seconds with one of its own, and that one keeps the letting go.
const TOO_LATE: Duration = Duration::from_secs(3);
/// How long to wait for what Windows has not handed over yet.
const UNREAD: Duration = Duration::from_millis(10);

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq)]
enum With {
    Mouse,
    Key,
}

/// One time of holding it.
struct Attempt {
    began: Instant,
    with: With,
    /// The window has been seen in front, so it has to stay there. The click that brings it there is told before.
    seen_in_front: bool,
    /// Dropping it stops it.
    _timer: Task<()>,
}

impl Attempt {
    fn stands(seen_in_front: bool, focused: bool, in_front: bool) -> bool {
        focused && (in_front || !seen_in_front)
    }

    /// Typing hides the mouse, which is told as the mouse leaving: that does not stop a key.
    fn stops_if_the_mouse_leaves(&self) -> bool {
        self.with == With::Mouse
    }

    /// Whether it says yes at the end: only in front, except for the scripts, whose window is never there.
    fn grants(&self, focused: bool, in_front: bool) -> bool {
        Self::stands(self.seen_in_front, focused, in_front) && (in_front || cfg!(feature = "manejo")) && self.began.elapsed() < TOO_LATE
    }
}

/// Whether Windows has a window of kiri in front right now. gpui is told later, and after the window was busy that may
/// still be on its way: then whoever let go did it in another program, and kiri never hears of it.
fn kiri_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut whose = 0;
    // SAFETY: with no window in front it is null, which the second one answers with nothing written, and `whose` outlives it.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut whose) };
    whose == std::process::id()
}

/// Whether a key or a button of the mouse is still to be read. A timer is heard before them, so after the window was busy
/// the letting go may be there, waiting.
fn input_unread() -> bool {
    // SAFETY: it takes nothing, and only looks at the queue of the thread that asks, which here is the window's.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetInputState() != 0 }
}

fn part_of(held: Duration) -> f32 {
    (held.as_secs_f32() / WHOLE.as_secs_f32()).min(1.)
}

struct Holding {
    focus: FocusHandle,
    attempt: Option<Attempt>,
}

impl Holding {
    fn start(&mut self, with: With, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        // A key that repeats, or the mouse while a key holds it, does not begin again.
        if self.attempt.is_some() {
            return;
        }
        let timer = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(WHOLE).await;
            // Letting go drops this very task, wherever it is waiting.
            while cx.update(|_, _| input_unread()).unwrap_or(false) {
                cx.background_executor().timer(UNREAD).await;
            }
            this.update_in(cx, |this, window, cx| {
                let Some(attempt) = this.attempt.take() else { return };
                cx.notify();
                if attempt.grants(this.focus.is_focused(window), window.is_window_active() && kiri_in_front()) {
                    window.defer(cx, move |window, cx| then(window, cx));
                }
            })
            .ok();
        });
        self.attempt = Some(Attempt { began: Instant::now(), with, seen_in_front: window.is_window_active(), _timer: timer });
        cx.notify();
    }

    fn mouse_leaves(&mut self, cx: &mut Context<Self>) {
        if self.attempt.as_ref().is_some_and(Attempt::stops_if_the_mouse_leaves) {
            self.stop(cx);
        }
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
        let done = holding.update(cx, |holding, _| {
            holding.attempt.take_if(|attempt| !Attempt::stands(attempt.seen_in_front, focused, in_front));
            let attempt = holding.attempt.as_mut()?;
            attempt.seen_in_front |= in_front;
            Some(part_of(attempt.began.elapsed()))
        });
        if done.is_some() {
            window.request_animation_frame();
        }

        let start = {
            let holding = holding.clone();
            move |with, window: &mut Window, cx: &mut App| holding.update(cx, |holding, cx| holding.start(with, then.clone(), window, cx))
        };
        let left = {
            let holding = holding.clone();
            move |cx: &mut App| holding.update(cx, |holding, cx| holding.mouse_leaves(cx))
        };
        let stop = move |cx: &mut App| holding.update(cx, |holding, cx| holding.stop(cx));
        let (by_mouse, by_key) = (start.clone(), start);
        let (up, up_out, key_up) = (stop.clone(), stop.clone(), stop);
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
                by_mouse(With::Mouse, window, cx);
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
                    by_key(With::Key, window, cx);
                }
            })
            .on_key_up(move |_, _, cx| key_up(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Attempt, Duration, Instant, TOO_LATE, Task, WHOLE, With, part_of};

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
        // The click that brings the window in front is told before the window is.
        assert!(Attempt::stands(false, true, false) && !Attempt::stands(false, false, false));
    }

    fn attempt(with: With, ago: Duration) -> Attempt {
        Attempt { began: Instant::now() - ago, with, seen_in_front: false, _timer: Task::ready(()) }
    }

    #[test]
    fn it_grants_only_in_front_and_in_time() {
        let held = attempt(With::Mouse, WHOLE);
        assert!(held.grants(true, true) && !held.grants(false, true));
        // Never seen in front: only the scripts may.
        assert_eq!(held.grants(true, false), cfg!(feature = "manejo"));
        assert!(!attempt(With::Mouse, TOO_LATE).grants(true, true), "the window was stuck");
    }

    #[test]
    fn the_mouse_leaving_stops_the_mouse_and_not_a_key() {
        assert!(attempt(With::Mouse, WHOLE).stops_if_the_mouse_leaves());
        assert!(!attempt(With::Key, WHOLE).stops_if_the_mouse_leaves());
    }
}
