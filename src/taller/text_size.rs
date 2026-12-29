//! "Text size": a small panel where it is set in one go, with a slider, seeing it change behind. The panel is measured in
//! pixels, not in letters, so that it does not move under the mouse while the text grows.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable as _, FocusTrapElement as _, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Taller;
use crate::tema::ConTintes as _;

const SMALLEST: f32 = 12.;
const LARGEST: f32 = 20.;
pub(super) const NORMAL: f32 = 15.;

/// A whole size, between the smallest and the largest.
pub(super) fn within_limits(size: f32) -> f32 {
    size.round().clamp(SMALLEST, LARGEST)
}

pub(super) struct TextSize {
    slider: Entity<SliderState>,
    pub(super) focus: FocusHandle,
    _hears: Subscription,
}

impl Taller {
    pub(super) fn open_text_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = self.memoria.letra;
        let slider = cx.new(|_| SliderState::new().min(SMALLEST).max(LARGEST).step(1.).default_value(size));
        let _hears = cx.subscribe_in(&slider, window, |this, _, event, window, cx| match event {
            SliderEvent::Change(value) => this.set_text_size(value.end(), window, cx),
            // Saved once it settles, not on every pixel of the drag.
            SliderEvent::Release(_) => this.guarda(cx),
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.text_size = Some(TextSize { slider, focus, _hears });
        cx.notify();
    }

    pub(super) fn close_text_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_size.take().is_some() {
            self.guarda(cx);
            self.vuelve(window, cx);
        }
    }

    /// Changes it on screen. Saving it is up to the caller.
    fn set_text_size(&mut self, size: f32, window: &mut Window, cx: &mut Context<Self>) {
        let size = within_limits(size);
        if size == self.memoria.letra {
            return;
        }
        self.memoria.letra = size;
        self.pon_tema(window, cx);
        if let Some(panel) = &self.text_size {
            panel.slider.update(cx, |slider, cx| slider.set_value(size, window, cx));
        }
        cx.notify();
    }

    /// A step with a key, or straight back to normal.
    pub(super) fn text_size_to(&mut self, size: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text_size(size, window, cx);
        self.guarda(cx);
    }

    fn key_on_text_size(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let size = self.memoria.letra;
        let size = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "left" | "down" => size - 1.,
            "right" | "up" => size + 1.,
            "home" => SMALLEST,
            "end" => LARGEST,
            _ => return,
        };
        cx.stop_propagation();
        self.text_size_to(size, window, cx);
    }

    pub(super) fn text_size_panel(&self, cx: &mut Context<Self>) -> Option<Deferred> {
        let panel = self.text_size.as_ref()?;
        let t = cx.t();
        let size = self.memoria.letra;
        // Fixed heights: what is in a row grows, the row does not.
        let row = || div().h_flex().flex_none().h(px(34.));
        let sheet = div()
            .id("text-size")
            .v_flex()
            .mx_auto()
            .mt(px(72.))
            .w(px(340.))
            .px(px(18.))
            .py(px(10.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.hebra_fuerte())
            .bg(t.realce())
            .shadow_lg()
            .track_focus(&panel.focus)
            .on_key_down(cx.listener(Self::key_on_text_size))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("text_size.title")))
                    .child(div().text_color(t.lana_media()).child(format!("{size}"))),
            )
            .child(row().child(Slider::new(&panel.slider).accessibility_label(t!("text_size.title"))))
            .child(
                row().justify_end().child(
                    Button::new("normal-text-size")
                        .ghost()
                        .small()
                        .label(t!("text_size.normal"))
                        .disabled(size == NORMAL)
                        .on_click(cx.listener(|this, _, window, cx| this.text_size_to(NORMAL, window, cx))),
                ),
            )
            .focus_trap("text-size", &panel.focus);
        // Nothing darkens behind: that is where the size is judged.
        let veil = div()
            .id("text-size-veil")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                // The click that closes it is not one on what is behind.
                window.prevent_default();
                this.close_text_size(window, cx);
            }))
            .child(sheet);
        Some(deferred(veil).with_priority(1))
    }
}

#[cfg(test)]
mod tests {
    use super::{NORMAL, within_limits};

    #[test]
    fn the_text_size_stays_within_its_limits() {
        assert_eq!([3., 12., 14.6, NORMAL, 20., 99.].map(within_limits), [12., 12., 15., 15., 20., 20.]);
    }
}
