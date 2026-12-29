//! "Cache 93%", beside the ring: how much of the last turn came out of the provider's cache. See `motor::cache`.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use crate::tema::ConTintes as _;

impl Conversacion {
    /// Nothing, for an AI that does not tell, and in the first turn of a session.
    pub(super) fn cache_readout(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let turn = self.cache.shown?;
        let (read, t) = (turn.read, cx.t());
        let exact = |tokens| crate::piezas::con_miles(tokens, &crate::i18n::current());
        let mut explained = t!("cache.tokens", cached = exact(read.cached), fresh = exact(read.written + read.fresh)).into_owned();
        if let Some(same) = turn.same_tools {
            let line = if same { t!("cache.same_tools") } else { t!("cache.other_tools") };
            explained = format!("{explained}\n{line}");
        }
        const LINE: Rems = rems(0.875 * 1.25);
        let said = SharedString::from(t!("cache.rate", percent = t!("usage.percent", value = read.percent())).into_owned());
        // With no room for it whole, it drops to a second line, which is not seen.
        let fits = div().flex().flex_wrap().content_start().min_w_0().h(LINE).overflow_hidden()
            .child(div().h(LINE).w(px(1.)))
            .child(div().flex_none().whitespace_nowrap().child(said));
        let button = Button::new("cache")
            .ghost()
            .small()
            .flex_initial()
            .min_w_0()
            .accessibility_label(explained.replace('\n', ". "))
            .child(fits.text_color(if read.is_low() { t.azul_letra() } else { t.lana_tenue() }))
            .tooltip(explained);
        // It gives way before the ring, the mode and the model.
        let mut place = div().flex().min_w_0().child(button);
        place.style().flex_shrink = Some(100_000.);
        Some(place)
    }
}
