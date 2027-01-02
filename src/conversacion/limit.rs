//! The plan's limit is reached halfway through some work: kiri waits until it resets and tells the AI to carry on, with
//! nobody in front. Only with a plan whose limit says when it resets: a key has none, and nothing is ever tried with one.
//! With `/away` on it waits however far that is, and as often as it takes; then it is `away` that says what comes next.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::refresh::Chosen;
use super::volver::juntas;
use super::{AvisoHilo, Conversacion, Recado};
use crate::charla::Pieza;
use crate::gasto::momento;
use crate::guardado::HiloGuardado;
use crate::handoff::midway::CUT_BY_THE_LIMIT;
use crate::hilo::Estado;
use crate::motor::Limite;
use crate::piezas::ahora;
use crate::sistema::{Despierto, de_aqui};
use crate::tema::ConTintes as _;
use crate::volver::Corte;

const FAST: bool = cfg!(feature = "manejo");
/// After the hour it says, for the clocks that do not agree.
const MARGIN: u64 = if FAST { 1 } else { 60 };
/// The longest it waits: the week's limit can be days away, and by then the person is back.
const LONGEST: u64 = 6 * 3_600;
/// How often the clock is looked at. A single long wait would be late if the computer has been asleep.
const LOOKS: Duration = Duration::from_secs(if FAST { 1 } else { 20 });
/// The times in a row that it is told to carry on and is refused again.
const TRIES: u8 = 3;
/// With `/away` on it goes on after those, with at least this long between one and the next.
const APART: u64 = if FAST { 4 } else { 900 };

/// When to carry on, in seconds since 1970. `refused` is when the limit that refused it resets, if the AI said it; if not,
/// it is worked out from the windows that are used up. With `away` on, however far that is.
fn until(refused: Option<i64>, windows: &[Limite], now: u64, away: bool) -> Option<u64> {
    let full = windows.iter().filter(|window| window.usado >= 0.99).map(|window| window.renueva).max();
    let resets = u64::try_from(refused.or(full)?).ok()?;
    // It may reset between the refusal and its being heard. Longer ago than that, it is not about this one.
    if resets + 5 * 60 < now || !away && resets > now + LONGEST {
        return None;
    }
    Some(resets.max(now) + MARGIN)
}

/// The conversation it was cut in: started afresh, gone back in, moved to another folder or gone on with, it is another
/// one, and there is nothing left there to carry on with.
#[derive(PartialEq)]
struct Same(usize, Option<String>, PathBuf, Option<Corte>);

/// Whether kiri may send the carry-on for this chat by itself: never with a paid key, and never twice.
pub(super) fn may_carry_on(paid: bool, chat: &HiloGuardado) -> bool {
    !paid && chat.clave_de.is_none() && !chat.limit_resume_sent
}

impl Same {
    fn of(chat: &HiloGuardado) -> Self {
        Self(chat.mensajes, chat.sesion.clone(), chat.proyecto.clone(), chat.corte.clone())
    }
}

#[derive(Default)]
pub(super) struct Limit {
    windows: Vec<Limite>,
    /// The turn that is on has been refused, and when that limit resets.
    refused: Option<Option<i64>>,
    wait: Option<Wait>,
    tries: u8,
    /// kiri has set it going again and the person has not written since: it does not spend credits on its own.
    alone: bool,
    /// It has been stopped for that: what is in line waits for the person too.
    holds: bool,
}

struct Wait {
    until: u64,
    at: Same,
    with: Chosen,
    /// Asleep, the computer would not carry on with anything.
    _awake: Despierto,
    _looks: Task<()>,
}

impl Limit {
    /// Each message brings only the windows it has touched.
    pub fn hears(&mut self, windows: &[Limite]) {
        for new in windows {
            self.windows.retain(|one| one.nombre != new.nombre);
            self.windows.push(new.clone());
        }
    }

    pub fn refuses(&mut self, resets: Option<i64>) {
        self.refused = Some(resets);
    }

    pub fn waits(&self) -> bool {
        self.wait.is_some()
    }

    /// Until when, if it waits.
    pub fn until(&self) -> Option<u64> {
        self.wait.as_ref().map(|wait| wait.until)
    }

    /// A message goes to it, or the person does not want it to: there is nothing to wait for.
    pub fn no_longer(&mut self) {
        (self.wait, self.refused) = (None, None);
    }

    /// Clears the persisted wait once the person has taken over or the turn went on without it.
    pub fn forget_pending(&mut self, chat: &mut HiloGuardado) {
        if chat.limit_resume.is_some() {
            chat.limit_resume = None;
        }
    }

    pub fn is_refused(&self) -> bool {
        self.refused.is_some()
    }

    /// kiri has stopped the turn for spending credits: it is waited for as a refusal that did not say when.
    pub fn stopped_for_credits(&mut self) {
        self.refused.get_or_insert(None);
    }

    /// `/away` has gone off: a wait that only it would have made goes with it.
    pub fn away_off(&mut self, now: u64) {
        let only_its = |wait: &Wait| wait.until > now + LONGEST + MARGIN || self.tries >= TRIES;
        if self.wait.as_ref().is_some_and(only_its) {
            self.no_longer();
        }
    }

    pub fn person_writes(&mut self) {
        self.no_longer();
        (self.tries, self.alone, self.holds) = (0, false, false);
    }

    /// The person wrote: the persisted wait is no longer pending either.
    pub fn person_writes_chat(&mut self, chat: &mut HiloGuardado) {
        self.person_writes();
        self.forget_pending(chat);
    }

    /// Whether a carry-on after the limit was already sent for this chat: never send it twice.
    pub fn already_sent(&self, chat: &HiloGuardado) -> bool {
        chat.limit_resume_sent && chat.limit_resume.is_none()
    }

    pub fn takes_hold(&mut self) -> bool {
        std::mem::take(&mut self.holds)
    }

    /// The turn has ended, well or not. Until when to wait, if it was because of the limit.
    fn turn_ends(&mut self, well: bool, now: u64, away: bool) -> Option<u64> {
        let refused = self.refused.take();
        if well {
            // Whatever it was waiting for, it has gone on without it.
            (self.tries, self.wait) = (0, None);
            return None;
        }
        let until = until(refused?, &self.windows, now, away)?;
        if self.tries < TRIES { Some(until) } else { away.then(|| until.max(now + APART)) }
    }
}

impl Conversacion {
    /// The turn has ended. If the plan's limit has cut it, it starts to wait.
    pub(super) fn waits_for_the_limit(&mut self, well: bool, cx: &mut Context<Self>) {
        let away = self.away.goes_on();
        let Some(until) = self.limit.turn_ends(well, ahora(), away) else { return };
        // With a key each try would be paid, and a paid key is never used to carry on alone.
        // With `/away` on, one followed elsewhere is waited for all the same.
        if self.hilo.clave_de.is_some() || self.is_paid_per_use(cx) || !away && self.is_followed_elsewhere() {
            return;
        }
        self.waits_until(until, cx);
    }

    /// It waits until then, as it did before kiri went away or after being refused.
    pub(super) fn waits_until(&mut self, until: u64, cx: &mut Context<Self>) {
        let looks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                let goes_on = this.update(cx, |this, cx| {
                    let goes_on = this.still_waits(until, cx);
                    this.notes_where_it_stands(cx);
                    goes_on
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        });
        self.limit.wait = Some(Wait { until, at: Same::of(&self.hilo), with: self.chosen(cx), _awake: Despierto::nuevo(), _looks: looks });
        // Persisted so a restart before the reset still carries on exactly once.
        self.hilo.limit_resume = Some(until);
        self.hilo.limit_resume_sent = false;
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    fn still_waits(&mut self, until: u64, cx: &mut Context<Self>) -> bool {
        if self.limit.wait.as_ref().is_none_or(|wait| wait.at != Same::of(&self.hilo)) {
            self.limit.no_longer();
            cx.notify();
            return false;
        }
        ahora() < until || self.limit_is_over(cx)
    }

    /// The hour has come. Whether it still has to wait, because something stands in the way.
    fn limit_is_over(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(wait) = &self.limit.wait else { return false };
        if self.trabaja() {
            self.limit.no_longer();
            return false;
        }
        // With `/away` on only the wait ends here: its clock says what comes next.
        if self.away.goes_on() {
            self.limit.tries = self.limit.tries.saturating_add(1);
            self.limit.no_longer();
            cx.notify();
            return false;
        }
        if self.is_followed_elsewhere() || wait.with != self.chosen(cx) {
            self.limit.no_longer();
            self.waits_to_be_told(t!("handoff.limit_waits_for_you").into_owned(), cx);
            return false;
        }
        // Never fall back to a paid API key, and never send the carry-on twice, also across restarts.
        if self.limit.already_sent(&self.hilo) || !may_carry_on(self.is_paid_per_use(cx), &self.hilo) {
            self.limit.no_longer();
            return false;
        }
        if self.is_kept_from_writing(cx) || !self.de_camino.vacio() {
            return true;
        }
        self.hilo.limit_resume_sent = true;
        self.hilo.limit_resume = None;
        cx.emit(AvisoHilo::Cambia);
        (self.limit.tries, self.limit.alone) = (self.limit.tries + 1, true);
        // What the person had written goes before, and it says what to do with the rest.
        // A command goes alone, and in its turn.
        let first = self.cola.pop_front_if(|waiting| !waiting.texto.starts_with('/'));
        let says = match first {
            Some(waiting) => {
                self.hilo.mudado = juntas([self.hilo.mudado.take(), Some(CUT_BY_THE_LIMIT.into())]);
                waiting
            }
            None => Recado { texto: t!("handoff.carry_on").into_owned(), adjuntos: vec![] },
        };
        self.manda(says, cx);
        false
    }

    /// Whether closing it now would lose the work that waits: for the reset, or because `/away` is on.
    pub fn waits_for_a_reset(&self) -> bool {
        self.limit.waits() || self.away.is_on()
    }

    /// It has begun to spend usage credits. If it goes on because the person wrote to it, that is theirs to decide. Set going
    /// by kiri, with nobody in front, it is stopped.
    pub(super) fn spends_credits(&mut self, cx: &mut Context<Self>) {
        // With `/away` on nobody is in front, whoever wrote last.
        if self.away.is_on() {
            return self.away_stops_for_credits(cx);
        }
        if self.limit.alone && self.trabaja() {
            (self.limit.alone, self.limit.holds) = (false, true);
            self.stops_turn(cx);
            self.para_lo_de_fondo(cx);
            self.nueva_pieza(Pieza::Aviso(t!("handoff.no_credits").into_owned()), cx);
        }
    }

    /// Above the box, while it waits: until when, and how not to.
    pub(super) fn limit_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let wait = self.limit.wait.as_ref().filter(|wait| wait.at == Same::of(&self.hilo))?;
        let when = momento(de_aqui(wait.until), de_aqui(ahora()));
        let stop = Button::new("no-carrying-on-after-limit")
            .ghost()
            .xsmall()
            .label(t!("chat.box.stop_word"))
            .tooltip(t!("handoff.no_carrying_on"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.away_stopped_by_person(cx);
                this.limit.no_longer();
                this.notes_where_it_stands(cx);
                this.pasa_a(Estado::Quieta, cx);
                cx.notify();
            }));
        let row = div().h_flex().flex_wrap().w_full().max_w(ANCHO).mx_auto().min_h(px(28.)).gap_2().pb_1().text_sm();
        let said = row.text_color(cx.t().ink()).child(t!("handoff.limit_waits", when = when)).child(stop);
        Some(said.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{APART, Limit, Limite, MARGIN, TRIES, may_carry_on, until};

    #[test]
    fn carry_on_never_uses_a_paid_key_and_is_sent_only_once() {
        let chat: crate::guardado::HiloGuardado = serde_json::from_value(serde_json::json!({
            "id": 1, "ia": "Claude", "proyecto": "C:\\\\pan", "sesion": null, "titulo": "",
            "modelo": null, "modo": "", "cuando": 1
        }))
        .unwrap();
        assert!(may_carry_on(false, &chat));
        // A paid key chosen for the thread, or any pay-per-use AI, never carries on by itself.
        assert!(!may_carry_on(true, &chat));
        let with_key = crate::guardado::HiloGuardado { clave_de: Some("anthropic".into()), ..chat.clone() };
        assert!(!may_carry_on(false, &with_key));
        // The one-shot guard survives restarts: once sent, never again.
        let sent = crate::guardado::HiloGuardado { limit_resume_sent: true, ..chat.clone() };
        assert!(!may_carry_on(false, &sent));
        // The pending wait is saved with the chat, so a restart before the reset still resumes.
        let waiting = crate::guardado::HiloGuardado { limit_resume: Some(9_000), ..chat };
        let again: crate::guardado::HiloGuardado = serde_json::from_str(&serde_json::to_string(&waiting).unwrap()).unwrap();
        assert_eq!(again.limit_resume, Some(9_000));
        assert!(!again.limit_resume_sent);
    }

    const NOW: u64 = 1_798_405_200;
    const H: u64 = 3_600;

    fn window(name: &'static str, used: f32, left: u64) -> Limite {
        Limite { nombre: name, usado: used, renueva: (NOW + left) as i64, dura: 5 * H }
    }

    #[test]
    fn it_waits_until_the_limit_that_refused_it_resets() {
        let said = |left: u64| Some((NOW + left) as i64);
        assert_eq!(until(said(2 * H), &[], NOW, false), Some(NOW + 2 * H + MARGIN));
        // What it said counts more than what the windows seem to say.
        assert_eq!(until(said(2 * H), &[window("5 horas", 1., H)], NOW, false), Some(NOW + 2 * H + MARGIN));
        assert_eq!(until(None, &[window("5 horas", 1., H), window("Semana", 0.6, 90 * H)], NOW, false), Some(NOW + H + MARGIN));
        // It has just reset.
        assert_eq!(until(Some(NOW as i64 - 30), &[], NOW, false), Some(NOW + MARGIN));
    }

    #[test]
    fn it_does_not_wait_for_days_nor_without_knowing_until_when() {
        assert_eq!(until(Some((NOW + 30 * H) as i64), &[window("5 horas", 1., H)], NOW, false), None);
        // With the week used up too, the five hours change nothing.
        assert_eq!(until(None, &[window("5 horas", 1., H), window("Semana", 1., 90 * H)], NOW, false), None);
        // As with a key, or a plan that says nothing.
        assert_eq!(until(None, &[], NOW, false), None);
        assert_eq!(until(None, &[window("5 horas", 0.7, H)], NOW, false), None);
        // Of an earlier one.
        assert_eq!(until(Some((NOW - 2 * H) as i64), &[], NOW, false), None);
        assert_eq!(until(Some(0), &[], NOW, false), None);
    }

    #[test]
    fn only_a_turn_cut_by_the_limit_waits_and_not_for_ever() {
        let mut limit = Limit::default();
        limit.hears(&[window("5 horas", 1., H)]);
        assert_eq!(limit.turn_ends(false, NOW, false), None, "it failed for something else");
        for _ in 0..TRIES {
            limit.refuses(None);
            assert!(limit.turn_ends(false, NOW, false).is_some());
            limit.tries += 1;
        }
        limit.refuses(None);
        assert_eq!(limit.turn_ends(false, NOW, false), None);
        // A turn that ends well, or the person, and it starts counting again.
        limit.turn_ends(true, NOW, false);
        limit.refuses(None);
        assert!(limit.turn_ends(false, NOW, false).is_some());
        // Refused halfway and in the end it went well: there is nothing to wait for.
        limit.refuses(None);
        assert_eq!(limit.turn_ends(true, NOW, false), None);
        assert_eq!(limit.turn_ends(false, NOW, false), None);
    }

    #[test]
    fn of_each_window_the_last_that_was_said_counts() {
        let mut limit = Limit::default();
        limit.hears(&[window("5 horas", 0.9, H), window("Semana", 0.5, 90 * H)]);
        limit.hears(&[window("5 horas", 1., 2 * H)]);
        assert_eq!(limit.windows.len(), 2);
        limit.refuses(None);
        assert_eq!(limit.turn_ends(false, NOW, false), Some(NOW + 2 * H + MARGIN));
    }

    #[test]
    fn with_away_on_it_waits_however_far_and_as_often_as_it_takes() {
        let week = window("Semana", 1., 90 * H);
        assert_eq!(until(None, std::slice::from_ref(&week), NOW, true), Some(NOW + 90 * H + MARGIN));
        assert_eq!(until(Some((NOW + 30 * H) as i64), &[], NOW, true), Some(NOW + 30 * H + MARGIN));
        // Still nothing to go by.
        assert_eq!(until(None, &[], NOW, true), None);
        assert_eq!(until(Some((NOW - 2 * H) as i64), &[], NOW, true), None);
        let mut limit = Limit::default();
        limit.hears(&[week]);
        limit.tries = TRIES;
        limit.refuses(None);
        assert_eq!(limit.turn_ends(false, NOW, true), Some(NOW + 90 * H + MARGIN));
        // After three in a row, a while between one and the next.
        limit.refuses(Some(NOW as i64));
        assert_eq!(limit.turn_ends(false, NOW, true), Some(NOW + APART));
        limit.tries = u8::MAX;
        limit.refuses(Some(NOW as i64));
        assert!(limit.turn_ends(false, NOW, true).is_some());
        // Stopped for spending credits, it goes by the windows.
        limit.stopped_for_credits();
        assert!(limit.is_refused());
        assert_eq!(limit.turn_ends(false, NOW, true), Some(NOW + 90 * H + MARGIN));
    }
}
