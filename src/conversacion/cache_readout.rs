//! "Cache 93%", in the header of the chat's panel: how much of the last turn came out of the provider's cache. See
//! `motor::cache`.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use crate::tema::{ConTintes as _, FIJA};

impl Conversacion {
    /// Nothing, for an AI that does not tell, and in the first turn of a session.
    pub fn cache_readout(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let turn = self.cache.shown?;
        let (read, t) = (turn.read, cx.t());
        let exact = |tokens| crate::piezas::con_miles(tokens, &crate::i18n::current());
        let mut explained = t!("cache.tokens", cached = exact(read.cached), fresh = exact(read.written + read.fresh)).into_owned();
        if let Some(same) = turn.same_tools {
            let line = if same { t!("cache.same_tools") } else { t!("cache.other_tools") };
            explained = format!("{explained}\n{line}");
        }
        let said = SharedString::from(t!("cache.rate", percent = t!("usage.percent", value = read.percent())).into_owned());
        // In the font whose figures are all as wide: the header does not jump as they change.
        let words = div().whitespace_nowrap().font_family(FIJA).text_xs().child(said);
        let color = if read.is_low() { t.waits() } else { t.good() };
        let button = Button::new("cache")
            .ghost()
            .small()
            .accessibility_label(explained.replace('\n', ". "))
            .child(words.text_color(color))
            .tooltip(explained);
        // Pressing it does not take hold of the panel.
        Some(div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(button))
    }
}
