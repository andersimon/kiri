//! The focus view on screen: whether each piece is in sight, the line its turn folds into, and what has to be measured again.

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::super::Conversacion;
use super::turns::{Doing, FocusView, Turn};
use crate::charla::Pieza;
use crate::piezas::Pulsable as _;
use crate::tema::ConTintes as _;

/// What the focus view says of one piece.
pub(in super::super) struct InTurn {
    /// Its turn, if its line goes on top of this piece.
    pub line: Option<Turn>,
    /// Folded away, in a turn that has not been opened.
    pub hidden: bool,
    /// In a turn that has not been opened: nothing of it is grouped.
    pub folded: bool,
}

impl Conversacion {
    /// The focus view is for what was said. What an agent does inside, opened by itself, is seen whole.
    fn in_focus_view(&self, cx: &App) -> bool {
        self.se_ve_lo_hablado() && FocusView::is_on(cx)
    }

    /// Nothing when the focus view is off.
    pub(in super::super) fn in_turn(&self, ix: usize, cx: &App) -> Option<InTurn> {
        if !self.in_focus_view(cx) {
            return None;
        }
        let pieces = &self.la_charla().piezas;
        let turn = Turn::of(pieces, ix);
        let folded = !self.turns.has(&turn);
        let hidden = folded && turn.folds(pieces, ix);
        let line = (turn.line_on(pieces) == Some(ix)).then_some(turn);
        Some(InTurn { line, hidden, folded })
    }

    /// The last piece before that one that is in sight, and whether the line of its turn lies between the two.
    pub(in super::super) fn shown_before(&self, ix: usize) -> (Option<&Pieza>, bool) {
        let pieces = &self.la_charla().piezas;
        let mut turn = Turn::of(pieces, ix);
        let line = turn.line_on(pieces);
        // Going back, each turn is worked out once: a long one has hundreds of folded rows.
        let before = (0..ix).rev().find(|&at| {
            if !turn.pieces.contains(&at) {
                turn = Turn::of(pieces, at);
            }
            pieces[at].se_ve() && (self.turns.has(&turn) || !turn.folds(pieces, at))
        });
        let under_line = line.is_some_and(|line| line < ix && before.is_none_or(|before| before <= line));
        (before.map(|at| &pieces[at]), under_line)
    }

    fn measure_turn(&self, turn: &Turn, cx: &mut Context<Self>) {
        self.lista.update(cx, |lista, cx| {
            lista.remeasure_items(turn.pieces.clone(), cx);
        });
    }

    /// Something has arrived or ended: the answer in sight may be another one now, or the line may be new.
    pub(in super::super) fn measure_last_turns(&self, cx: &mut Context<Self>) {
        // Also while an agent is being looked at: what was said is measured again for when it is back.
        if !FocusView::is_on(cx) || self.charla.piezas.is_empty() {
            return;
        }
        let pieces = &self.charla.piezas;
        let last = Turn::of(pieces, pieces.len() - 1);
        // The one before too: a new message has just closed it.
        let from = last.pieces.start.checked_sub(1).map_or(0, |before| Turn::of(pieces, before).pieces.start);
        let to = pieces.len();
        self.lista.update(cx, |lista, cx| {
            lista.remeasure_items(from..to, cx);
        });
    }

    /// A piece has changed. Thinking that ends with nothing to read moves its turn's line.
    pub(in super::super) fn measure_changed_turn(&self, ix: usize, cx: &mut Context<Self>) {
        if FocusView::is_on(cx) && matches!(self.charla.piezas.get(ix), Some(Pieza::Pensado { .. })) {
            self.measure_turn(&Turn::of(&self.charla.piezas, ix), cx);
        }
    }

    /// Every row may be of another height: the focus view has been switched, or pieces have come in above.
    pub(in super::super) fn measure_all(&mut self, cx: &mut Context<Self>) {
        self.lista.update(cx, |lista, cx| {
            let all = 0..lista.item_count();
            lista.remeasure_items(all, cx);
        });
        cx.notify();
    }

    /// Going to something that is folded opens its turn.
    pub(in super::super) fn unfold_for(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !FocusView::is_on(cx) {
            return;
        }
        let turn = Turn::of(&self.charla.piezas, ix);
        if turn.folds(&self.charla.piezas, ix) && self.turns.open(&turn) {
            self.measure_turn(&turn, cx);
        }
    }

    /// Opens or folds it with its line staying where it is: a chat that follows its end would jump away from it.
    fn toggle_turn(&mut self, turn: &Turn, cx: &mut Context<Self>) {
        let Some(line) = turn.line_on(&self.charla.piezas) else { return };
        let top = self.lista.read(cx).logical_scroll_top();
        let top = if top.item_ix > line { ListOffset { item_ix: line, offset_in_item: px(0.) } } else { top };
        self.turns.toggle(turn);
        self.measure_turn(turn, cx);
        self.lista.update(cx, |list, cx| {
            list.scroll_to_offset(top, cx);
        });
        cx.notify();
    }

    /// The one quiet line a turn folds into. A click opens the turn whole, and another one folds it.
    pub(in super::super) fn turn_line(&self, turn: Turn, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let pieces = &self.la_charla().piezas;
        let summary = turn.summary(pieces);
        let now = turn.pieces.end == pieces.len() && self.sigue_lo_que_se_ve();
        let open = self.turns.has(&turn);
        let steps = match summary.steps {
            0 => None,
            1 => Some(t!("focus.one_step")),
            count => Some(t!("focus.steps", count = count)),
        };
        let files = match summary.files {
            0 => None,
            1 => Some(t!("focus.one_file")),
            count => Some(t!("focus.files", count = count)),
        };
        let much: Vec<String> = [steps, files].into_iter().flatten().map(Into::into).collect();
        let much = much.join(" · ");
        // Under way the words are what it is doing, and how much it has done goes behind, fainter.
        let (said, behind) = if now {
            let doing = turn.doing(pieces);
            let time = self.turn_step_time().filter(|_| matches!(doing, Doing::Step(_)));
            let much = [time, Some(much).filter(|much| !much.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let doing = match doing {
                Doing::Step(step) => step,
                Doing::Thinking => t!("chat.thinking").into_owned(),
                Doing::Writing => t!("focus.writing").into_owned(),
                Doing::Working => t!("focus.working").into_owned(),
            };
            (doing, much)
        } else if much.is_empty() {
            (t!("focus.notes").into_owned(), much)
        } else {
            (much, String::new())
        };
        let id = turn.pieces.start;
        div()
            .id(("turn", id))
            .pulsable(if open { t!("focus.fold", said = said) } else { t!("focus.open", said = said) })
            .aria_expanded(open)
            .h_flex()
            .gap_2()
            .h(px(28.))
            .mx(px(-8.))
            .px_2()
            .rounded(px(7.))
            .text_sm()
            .cursor_pointer()
            .hover(|row| row.bg(t.roce()))
            .child(self.dibujo(IconName::Layers, now, cx))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(if now { t.lana() } else { t.lana_media() })
                    .child(self.marcado.llano(said, cx).con_mano(true)),
            )
            .when(!behind.is_empty(), |row| {
                row.child(div().flex_none().text_color(t.lana_tenue()).child(self.marcado.llano(behind, cx).con_mano(true)))
            })
            .when(summary.failed > 0, |row| {
                let said = match summary.failed {
                    1 => t!("step.one_failed"),
                    count => t!("step.some_failed", count = count),
                };
                row.child(div().flex_none().text_color(t.grana()).child(said))
            })
            .child(self.flecha(open, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.marcado.ha_arrastrado() {
                    this.toggle_turn(&turn, cx);
                }
            }))
            .into_any_element()
    }
}
