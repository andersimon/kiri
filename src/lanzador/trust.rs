//! The question for a folder whose git settings run programs: what they are, and whether to trust it. Until it is
//! answered nothing starts there: neither git nor any AI. What they are comes from `crate::trust`.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{AvisoLanzador, Lanzador};
use crate::listas::Listas;
use crate::tema::ConTintes as _;
use crate::trust;

/// How many are shown. The rest are counted.
const SHOWN: usize = 4;

impl Lanzador {
    pub(super) fn sees_what_it_runs(&self, cx: &mut Context<Self>) {
        let Some(folder) = self.proyecto.clone() else { return };
        let looks = cx.background_spawn({
            let folder = folder.clone();
            async move { trust::asks(&folder) }
        });
        cx.spawn(async move |this, cx| {
            let runs = looks.await;
            this.update(cx, |this, cx| {
                if this.proyecto.as_ref() == Some(&folder) {
                    this.runs = runs;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn trusts(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.proyecto.clone() else { return };
        trust::trust(&folder);
        self.runs.clear();
        // All that could not be known of it until now.
        self.lee_viejas(cx);
        for ia in self.quienes(cx) {
            Listas::pregunta(ia, &folder, cx);
        }
        cx.notify();
    }

    pub(super) fn asks_for_trust(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.proyecto.as_ref().filter(|_| !self.runs.is_empty())?;
        let t = cx.t();
        let line = |said: String| div().text_sm().line_height(rems(1.3)).text_color(t.lana_media()).child(said);
        let named = |said: String| div().text_sm().text_color(t.lana()).truncate().child(said);
        let more = self.runs.len().saturating_sub(SHOWN);
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .pt_1()
            .child(
                Button::new("other-folder")
                    .primary()
                    .small()
                    .label(t!("trust.other").into_owned())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AvisoLanzador::OtraCarpeta))),
            )
            .child(
                Button::new("trust-folder")
                    .outline()
                    .small()
                    .label(t!("trust.trust").into_owned())
                    .on_click(cx.listener(|this, _, _, cx| this.trusts(cx))),
            );
        let card = div()
            .v_flex()
            .gap_2()
            .p_4()
            .rounded(px(10.))
            .border_1()
            .border_color(t.hebra())
            .bg(t.hondo())
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("trust.title").into_owned()))
            .child(line(t!("trust.why").into_owned()))
            // In one line: it comes from the folder, and could be made to look like something else.
            .children(self.runs.iter().take(SHOWN).map(|one| {
                let what: String = one.what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
                named(format!("{}: {what}", one.setting))
            }))
            .children((more > 0).then(|| line(t!("trust.more", count = more).into_owned())))
            .child(buttons);
        Some(card.into_any_element())
    }
}
