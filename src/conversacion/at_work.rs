//! `handoff/at_work.rs` on the screen: writing down where a chat stands as it changes, what it takes up after kiri went
//! away, and the line above the box that asks whether it carries on. Nothing here sends anything but that button and,
//! through the clock of `away.rs`, a chat whose `/away` goes on.

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::volver::{Volver, juntas};
use super::{AvisoHilo, Conversacion, Recado};
use crate::charla::Pieza;
use crate::claves::{Claves, Cobro};
use crate::guardado;
use crate::handoff::after_restart::RESTARTED;
use crate::handoff::at_work::{self, Book, Facts, Left, Next, Offer, Why};
use crate::listas::Listas;
use crate::piezas::{ahora, boton};
use crate::sistema;
use crate::tema::ConTintes as _;

/// Changes what is written of a chat. Whether the disk says it now.
fn written(chat: u64, how: impl FnOnce(&mut Left), cx: &mut App) -> bool {
    cx.has_global::<Book>() && cx.update_global::<Book, _>(|book, _| book.change(chat, how))
}

/// The chat takes up what was written of it, if it was still to.
fn taken(chat: u64, cx: &mut App) -> Option<Left> {
    cx.has_global::<Book>().then(|| cx.update_global::<Book, _>(|book, _| book.take(chat))).flatten()
}

impl Conversacion {
    /// Writes down where it stands now. It only ever says that a turn is on: that it is over is said by who ends it.
    pub(super) fn notes_where_it_stands(&mut self, cx: &mut Context<Self>) {
        self.notes(self.is_at_work(), |_| {}, cx);
    }

    /// Something is about to be sent to its AI: it is written first, so that dying with it is not forgotten.
    pub(super) fn notes_a_turn(&mut self, cx: &mut Context<Self>) {
        self.stopped_by_the_person = false;
        self.notes(true, |_| {}, cx);
    }

    /// A turn is on, or its helpers are still at it.
    fn is_at_work(&self) -> bool {
        self.trabaja() || self.agentes.en_corto().is_some()
    }

    /// One writing with what `first` changes too. Not while it still has to take up what was written before.
    fn notes(&mut self, working: bool, first: impl FnOnce(&mut Left), cx: &mut Context<Self>) {
        let chat = self.hilo.id;
        if cx.try_global::<Book>().is_none_or(|book| book.waits(chat)) {
            return;
        }
        let (used, away, limit) = (self.hilo.cuando, self.away.left(), self.limit.until());
        let how = |left: &mut Left| {
            first(left);
            left.used = used;
            if working {
                (left.turn, left.offer) = (true, None);
            }
            (left.away, left.limit) = (away, limit);
        };
        written(chat, how, cx);
    }

    /// A turn is over, and whether it ended well, or its engine closed with it halfway.
    pub(super) fn notes_the_turn_over(&mut self, well: bool, closed: bool, cx: &mut Context<Self>) {
        let stopped = std::mem::take(&mut self.stopped_by_the_person);
        // Cut and not ended: its engine has gone halfway, Windows is closing everything, or kiri is about to tell it to
        // carry on after a refresh.
        let cut = !stopped && (closed || sistema::is_shutting_down()) || self.refresh.midway.stopped();
        let over = |left: &mut Left| {
            if well {
                left.tries = 0;
            }
            left.turn &= cut;
        };
        // One writing: a message in line goes as this turn ends, and is not to be left unwritten for a moment.
        self.notes(self.is_at_work(), over, cx);
    }

    /// The person writes, or says something of `/away`: the button goes, and so does what was about to go on by itself.
    pub(super) fn the_person_is_here(&mut self, cx: &mut Context<Self>) {
        self.away.not_resuming();
        self.line_waits = false;
        let waited = taken(self.hilo.id, cx);
        let drops = waited.is_some();
        let here = |left: &mut Left| {
            left.offer = None;
            if drops {
                (left.turn, left.away, left.limit) = (false, None, None);
            }
        };
        written(self.hilo.id, here, cx);
        // Said, or they would think it is still on.
        if waited.is_some_and(|left| left.away.is_some()) {
            self.nueva_pieza(Pieza::Aviso(t!("away.off").into_owned()), cx);
        }
    }

    /// What was written of it and still waits to be taken up is not to be: it is taken off and forgotten. As when
    /// `after-restart.json` names it, which is told what that says and nothing else.
    pub(super) fn forgets_what_was_written(&mut self, cx: &mut Context<Self>) -> Option<Left> {
        let left = taken(self.hilo.id, cx)?;
        cx.update_global::<Book, _>(|book, _| book.forget(self.hilo.id));
        Some(left)
    }

    /// The person has stopped it, cleared it, gone back in it or moved it while what was written of it waited: none of
    /// that is taken up afterwards.
    pub(super) fn drops_what_waits(&mut self, cx: &mut Context<Self>) {
        // Said, or they would think it is still on.
        if self.forgets_what_was_written(cx).is_some_and(|left| left.away.is_some()) {
            self.nueva_pieza(Pieza::Aviso(t!("away.off").into_owned()), cx);
        }
    }

    /// `/away` was going on by itself and does not after all: the person is asked instead.
    pub(super) fn asks_instead_of_going_on(&mut self, cx: &mut Context<Self>) {
        written(self.hilo.id, |left| left.offers(Offer { why: Why::Cut, away: true }), cx);
    }

    /// It is about to go on by itself: that is counted on the disk before anything is sent, so that a crash it causes
    /// does not forget it. Whether it could be.
    pub(super) fn counts_going_on(&mut self, cx: &mut Context<Self>) -> bool {
        self.notes_where_it_stands(cx);
        written(self.hilo.id, |left| left.tries = left.tries.saturating_add(1), cx)
    }

    /// Who is charged for what is asked of it, as far as kiri knows now.
    fn billed(&self, cx: &App) -> Cobro {
        let said = Listas::de(self.hilo.ia, &self.hilo.proyecto, cx).unwrap_or_default();
        Claves::cobro(self.hilo.ia, self.hilo.clave_de.as_deref(), self.hilo.modelo.as_deref(), &said, cx)
    }

    /// Looked at again just before the first thing goes by itself, when what its AI said last time has been read.
    pub(super) fn may_be_told_alone(&self, cx: &App) -> bool {
        !self.is_paid_per_use(cx) && at_work::may_go_on_alone(self.billed(cx))
    }

    /// kiri went away with this chat's `/away` on, and it goes on by itself, unless something has changed meanwhile: how
    /// it is paid is looked at now, not taken from what was written.
    pub fn takes_up_what_was_cut(&mut self, cx: &mut Context<Self>) {
        let chat = self.hilo.id;
        // A limit wait written to the chat before a restart still carries on once the reset has come.
        if let Some(until) = self.hilo.limit_resume
            && !self.hilo.limit_resume_sent
            && !self.limit.waits()
            && !self.is_paid_per_use(cx)
            && self.hilo.ia.conversa()
        {
            self.waits_until(until, cx);
            cx.emit(AvisoHilo::Cambia);
            cx.notify();
        }
        let Some(left) = taken(chat, cx) else { return };
        let goal = at_work::goal_of(&guardado::sitio(), chat);
        // Not yet said by its AI is looked at when it is about to be told: by then it has been read.
        let paid = self.is_paid_per_use(cx) || self.billed(cx).puede_costar();
        let facts = Facts { paid, goal_there: goal.is_some(), now: ahora(), ..Facts::default() };
        match at_work::next(&left, facts) {
            Next::Nothing => {
                written(chat, |left| *left = Left::default(), cx);
            }
            Next::Offer(offer) => {
                written(chat, |left| left.offers(offer), cx);
            }
            Next::GoOn { until } => {
                let (Some(goal), Some(away)) = (goal, left.away) else { return };
                if self.cargando || self.no_se_toca(cx) || self.la_tiene_otro(cx) {
                    written(chat, |left| left.offers(Offer { why: Why::Cut, away: true }), cx);
                } else {
                    if let Some(until) = until {
                        self.waits_until(until, cx);
                    }
                    self.away_resumes(goal, away.counted, away.scope, cx);
                    self.tells_it_was_cut();
                    // Before anything goes, also now.
                    self.away_keeps_files(true, cx);
                    self.notes_where_it_stands(cx);
                }
            }
        }
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// What goes in front of its next message, for the AI alone.
    fn tells_it_was_cut(&mut self) {
        if !self.hilo.mudado.as_deref().is_some_and(|said| said.contains(RESTARTED)) {
            self.hilo.mudado = juntas([self.hilo.mudado.take(), Some(RESTARTED.into())]);
        }
    }

    /// "Carry on".
    fn carries_on_after_cut(&mut self, cx: &mut Context<Self>) {
        let chat = self.hilo.id;
        if cx.try_global::<Book>().and_then(|book| book.offer(chat)).is_none() {
            return;
        }
        if self.cargando || self.no_se_toca(cx) || self.la_tiene_otro(cx) {
            self.nueva_pieza(Pieza::Aviso(t!("cut_off.busy").into_owned()), cx);
            return cx.notify();
        }
        // In one writing, and before it goes: dead before that, it is offered again, and it cannot be pressed twice.
        let used = self.hilo.cuando;
        written(chat, |left| (left.used, left.turn, left.offer) = (used, true, None), cx);
        self.limit.person_writes_chat(&mut self.hilo);
        self.tells_it_was_cut();
        self.manda(Recado { texto: t!("handoff.carry_on").into_owned(), adjuntos: vec![] }, cx);
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// There is nothing to carry on with: the person has said so, or has cleared the chat.
    pub(super) fn puts_the_offer_away(&mut self, cx: &mut Context<Self>) {
        self.drops_what_waits(cx);
        written(self.hilo.id, |left| (left.turn, left.offer) = (false, None), cx);
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// Something of it is under way or waits, so that closing kiri would cut it: a turn, a question, helpers or commands
    /// left running, `/away` or the wait for the plan's limit, a refresh of the context, files being moved.
    pub fn is_under_way(&self) -> bool {
        self.ocupada()
            || self.waits_for_a_reset()
            || self.agentes.en_corto().is_some()
            || self.refresh.is_under_way()
            || self.refresh.midway.stopped()
            || self.de_mudanza
    }

    /// Whether its files are going back, from a message or from before a refresh, or that is being undone. Closing would
    /// leave them half way, with no way to undo it. A copy's changes on their way are not this: that has its own question.
    pub fn is_putting_files_back(&self) -> bool {
        self.de_mudanza && matches!(self.volver, Volver::EnEllo(_))
    }

    pub fn is_away(&self) -> bool {
        self.away.is_on()
    }

    /// The person is closing kiri, and has been told what that cuts: that gets the button next time, and what it does not
    /// cut was not under way. `/away` still waiting for its goal has nothing to carry on with.
    pub fn is_left_by_the_person(&mut self, cx: &mut Context<Self>) {
        let cuts = self.ocupada()
            || self.agentes.en_corto().is_some()
            || self.away.goes_on()
            || self.limit.waits()
            || self.refresh.midway.stopped();
        if cx.try_global::<Book>().is_some_and(|book| !book.waits(self.hilo.id)) {
            let used = self.hilo.cuando;
            written(self.hilo.id, |left| (left.used, left.turn) = (used, cuts), cx);
        }
    }

    /// Above the box, on a chat that was cut off and waits to be told.
    pub(super) fn cut_off_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = cx.try_global::<Book>()?.offer(self.hilo.id)?;
        let card = !matches!(self.volver, Volver::Nada | Volver::Dice { .. });
        if self.trabaja() || self.away.is_on() || !self.permisos.is_empty() || card {
            return None;
        }
        let mut said = match offer.why {
            Why::Cut => t!("cut_off.line"),
            Why::TooOften => t!("cut_off.too_often"),
            Why::NoGoal => t!("cut_off.no_goal"),
        }
        .into_owned();
        if offer.away {
            said = format!("{said} {}", t!("cut_off.away_off"));
        }
        match self.billed(cx) {
            Cobro::PorUso => said = format!("{said} {}", t!("cut_off.paid")),
            Cobro::PuedeCobrar => said = format!("{said} {}", t!("cut_off.may_pay")),
            _ => {}
        }
        let carry_on = Button::new("carry-on-after-cut")
            .outline()
            .xsmall()
            .label(t!("cut_off.carry_on"))
            .on_click(cx.listener(|this, _, _, cx| this.carries_on_after_cut(cx)));
        let put_away = boton("put-cut-away", IconName::X, t!("cut_off.put_away"))
            .xsmall()
            .on_click(cx.listener(|this, _, _, cx| this.puts_the_offer_away(cx)));
        let row = div().h_flex().flex_wrap().w_full().max_w(ANCHO).mx_auto().min_h(px(28.)).gap_2().pb_1().text_sm();
        // It can be long, and a column narrow: it breaks in lines, and the buttons stay in sight.
        let said = div().min_w_0().child(said);
        Some(row.text_color(cx.t().ink()).child(said).child(carry_on).child(put_away).into_any_element())
    }
}
