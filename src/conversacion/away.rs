//! `/away` on the screen: turning it on and off, what it hears of the chat, the clock that sends and the line above the
//! box. What is decided is in `handoff/away.rs`. With it on, only the clock here sends anything by itself: what would
//! otherwise carry the work on (`midway`, `limit`) leaves it to it, so that one message goes for each turn that ends.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::volver::{Volver, juntas};
use super::{AvisoHilo, Conversacion, Recado, SIN_PREGUNTAR, nota};
use crate::charla::Pieza;
use crate::guardado;
use crate::handoff::after_restart::{Order, RESTARTED};
use crate::handoff::away::{self, Away, Ended, Off, Says};
use crate::hilo::Estado;
use crate::motor::Respuesta;
use crate::piezas::{ahora, duracion};
use crate::sistema::Despierto;
use crate::tema::ConTintes as _;

const FAST: bool = cfg!(feature = "manejo");
/// How often the chat is looked at. Something is sent when it has been free two times in a row: an AI whose helpers have
/// just finished goes on by itself a moment later.
const LOOKS: Duration = Duration::from_secs(if FAST { 1 } else { 5 });
/// How long a permission or a question waits for the person before it is answered no.
const ANSWERS_AFTER: Duration = Duration::from_secs(if FAST { 4 } else { 120 });
/// Commands left running that have had nothing said about them for this long are not waited for any more.
const LONG_BACKGROUND: Duration = Duration::from_secs(if FAST { 8 } else { 1_800 });

#[derive(Default)]
pub(super) struct AwayMode {
    on: Option<On>,
    /// The last thing the person wrote here that asks for something, and whether it had images: the goal, if it is turned
    /// on halfway.
    said: Option<(String, bool)>,
}

struct On {
    away: Away,
    /// The file in Lup's own folder where the goal is, whole.
    kept: Option<PathBuf>,
    began: Instant,
    /// What goes in front of the next message, for the AI alone, and whether it gives the goal.
    note: Option<(String, bool)>,
    /// The session that has been given the goal, and whether the turn that is on is giving it.
    told: Option<String>,
    telling: bool,
    /// Where the turn that is on starts, in what is said.
    turn_from: usize,
    turn_ended: Instant,
    was_free: bool,
    /// The permissions and questions that wait, and since when.
    asked: Vec<(String, Instant)>,
    /// Lup has stopped the turn that is on, for spending usage credits.
    spent_credits: bool,
    _awake: Despierto,
    _looks: Task<()>,
}

/// How a turn ended, as the chat knows it.
pub(super) struct Ending {
    pub failed: bool,
    pub signed_out: bool,
    /// The plan's limit refused it, or Lup stopped it for spending credits.
    pub refused: bool,
}

impl On {
    /// The goal is put in Lup's own folder, for a session that does not have it: its own file may be gone by then.
    fn keep(&mut self, thread: u64) {
        let Some(goal) = self.away.goal() else { return };
        let folder = guardado::sitio().join("away");
        let file = folder.join(format!("{thread}.md"));
        let written = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, goal));
        self.kept = written.is_ok().then_some(file);
    }
}

impl AwayMode {
    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    /// On and with something to do: it says by itself what comes next.
    pub fn goes_on(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.away.goal().is_some())
    }

    pub fn spent_credits(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.spent_credits)
    }
}

impl Conversacion {
    /// `/away`, with what was typed behind it.
    pub(super) fn away_command(&mut self, typed: &str, cx: &mut Context<Self>) {
        match typed {
            "" => self.away_on(cx),
            "off" if self.away.is_on() => self.away_off(t!("away.off").into_owned(), cx),
            "off" => self.say_of_away(t!("away.not_on").into_owned(), cx),
            _ => self.say_of_away(t!("away.usage", typed = format!("/away {typed}")).into_owned(), cx),
        }
    }

    fn say_of_away(&mut self, said: String, cx: &mut Context<Self>) {
        self.nueva_pieza(Pieza::Aviso(said), cx);
        cx.notify();
    }

    /// With a key, or anything else that is paid for each thing, nothing is left to go on by itself.
    fn is_paid_per_use(&self, cx: &App) -> bool {
        self.hilo.clave_de.is_some() || self.por_uso(cx).is_some()
    }

    fn away_on(&mut self, cx: &mut Context<Self>) {
        if self.away.is_on() {
            return self.say_of_away(t!("away.already").into_owned(), cx);
        }
        if self.is_paid_per_use(cx) {
            return self.say_of_away(t!("away.keys").into_owned(), cx);
        }
        // A command left running, as a server, is no turn under way.
        let halfway = self.trabaja() || self.limit.waits() || self.refresh.midway.stopped() || self.agentes.en_corto().is_some();
        let mut away = Away::default();
        if let Some((text, images)) = self.away.said.as_ref().filter(|_| halfway) {
            away.person_writes(text, *images);
        }
        let last_said = self.charla.piezas.iter().rposition(|piece| matches!(piece, Pieza::Persona { .. }));
        let turn_from = last_said.filter(|_| halfway).map_or(self.charla.piezas.len(), |at| at + 1);
        let looks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                if !matches!(this.update(cx, |this, cx| this.away_looks(cx)), Ok(true)) {
                    return;
                }
            }
        });
        let said = if away.goal().is_some() { t!("away.on_halfway") } else { t!("away.on") };
        let mut on = On {
            away,
            kept: None,
            began: Instant::now(),
            note: None,
            told: None,
            telling: false,
            turn_from,
            turn_ended: Instant::now(),
            was_free: false,
            asked: vec![],
            spent_credits: false,
            _awake: Despierto::nuevo(),
            _looks: looks,
        };
        on.keep(self.hilo.id);
        self.away.on = Some(on);
        self.say_of_away(said.into_owned(), cx);
        if self.hilo.modo != SIN_PREGUNTAR {
            self.say_of_away(t!("away.asks").into_owned(), cx);
        }
        cx.emit(AvisoHilo::Cambia);
    }

    /// Goes off, and says why. What only `/away` would have waited for goes with it.
    fn away_off(&mut self, why: String, cx: &mut Context<Self>) {
        if self.away.on.take().is_none() {
            return;
        }
        self.limit.away_off(ahora());
        self.say_of_away(why, cx);
        cx.emit(AvisoHilo::Cambia);
    }

    /// The person stops it, or changes the chat under it: nothing more is sent by itself, whoever was going to send it.
    pub(super) fn away_stopped_by_person(&mut self, cx: &mut Context<Self>) {
        if self.away.is_on() {
            self.limit.no_longer();
            self.no_carrying_on();
            self.away_off(t!("away.off").into_owned(), cx);
        }
    }

    /// The person has written, from wherever: it is the goal if there is none yet. Empty, they have only set it going.
    pub(super) fn away_hears(&mut self, text: &str, images: bool) {
        if away::is_a_request(text, images) {
            self.away.said = Some((text.into(), images));
        }
        if let Some(on) = &mut self.away.on
            && on.away.person_writes(text, images)
        {
            on.keep(self.hilo.id);
            (on.note, on.told) = (Some((away::rules().into(), true)), None);
        }
    }

    /// A message goes: in front of it, what `/away` has to tell its AI. An order goes alone, and that waits for the next.
    pub(super) fn away_in_front(&mut self, text: String) -> String {
        let (ia, said) = (self.hilo.ia, self.charla.piezas.len());
        let Some(on) = &mut self.away.on else { return text };
        on.away.dropped();
        (on.turn_from, on.was_free, on.spent_credits) = (said, false, false);
        match on.note.take_if(|_| !text.starts_with('/')) {
            Some((note, tells)) => {
                on.telling |= tells;
                format!("{}\n\n{text}", nota::by_itself(&note, ia))
            }
            None => text,
        }
    }

    /// Its AI could not even be opened: that is a failure as any other, and is tried again.
    pub(super) fn away_could_not_send(&mut self, cx: &mut Context<Self>) {
        if self.away.goes_on() {
            self.away_turn_ended(Ending { failed: true, signed_out: false, refused: false }, cx);
            self.pasa_a(Estado::Quieta, cx);
        }
    }

    /// A turn has ended, whole: what comes next is decided.
    pub(super) fn away_turn_ended(&mut self, ending: Ending, cx: &mut Context<Self>) {
        let (waits, halfway) = (self.limit.waits(), self.refresh.midway.stopped());
        let busy = !self.de_fondo.is_empty() || self.agentes.trabajando() > 0;
        let Some(on) = &mut self.away.on else { return };
        if std::mem::take(&mut on.telling) && !ending.failed {
            on.told = self.hilo.sesion.clone();
        }
        let from = std::mem::replace(&mut on.turn_from, self.charla.piezas.len());
        on.turn_ended = Instant::now();
        let spent = std::mem::take(&mut on.spent_credits);
        if on.away.goal().is_none() {
            return;
        }
        let (answer, tools) = away::of_turn(self.charla.piezas.get(from..).unwrap_or_default());
        let ended = match ending {
            Ending { signed_out: true, .. } => Ended::SignedOut,
            Ending { refused: true, failed, .. } if failed || spent => if waits { Ended::Cut } else { Ended::Blind },
            Ending { failed: true, .. } => Ended::Failed,
            _ if halfway => Ended::Cut,
            _ => Ended::Well { answer, tools, busy },
        };
        let Some(off) = on.away.turn_ends(ended, ahora()) else { return };
        let why = match off {
            Off::Done => {
                let time = duracion(on.began.elapsed().as_secs());
                t!("away.done", time = time, rounds = on.away.rounds)
            }
            Off::Blocked => t!("away.blocked"),
            Off::Idle => t!("away.idle"),
            Off::Checks => t!("away.checks"),
            Off::SignedOut => t!("away.signed_out"),
        };
        self.away_off(why.into_owned(), cx);
    }

    /// It has begun to spend usage credits: the turn is stopped, and the plan's reset is waited for.
    pub(super) fn away_stops_for_credits(&mut self, cx: &mut Context<Self>) {
        if !self.trabaja() {
            // Helpers that go on after the turn spend them too.
            if self.agentes.en_corto().is_some() {
                self.para_lo_de_fondo(cx);
            }
            return;
        }
        let Some(on) = self.away.on.as_mut().filter(|on| !on.spent_credits) else { return };
        on.spent_credits = true;
        self.limit.stopped_for_credits();
        self.nueva_pieza(Pieza::Aviso(t!("away.credits").into_owned()), cx);
        self.para_lo_de_fondo(cx);
        self.stops_turn(cx);
    }

    /// The clock. Whether to go on looking.
    fn away_looks(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.away.is_on() {
            return false;
        }
        if self.is_paid_per_use(cx) {
            self.away_off(t!("away.paid").into_owned(), cx);
            self.pasa_a(Estado::Lista, cx);
            return false;
        }
        self.away_answers_what_waits(cx);
        let free = self.away_is_free(cx);
        // Where reading a file outside the project may be asked about, and nobody is there to say yes.
        let asks = self.hilo.modo != SIN_PREGUNTAR;
        let Some(on) = &mut self.away.on else { return false };
        if !(std::mem::replace(&mut on.was_free, free) && free) || on.away.goal().is_none() {
            return true;
        }
        let retell = on.told.is_none() || on.told != self.hilo.sesion;
        // What the person wrote and is still waiting, after something went wrong, goes before anything of Lup's.
        if let Some(waiting) = self.cola.pop_front() {
            if retell && on.note.is_none() {
                on.note = Some((on.away.note(Says::GoOn, true, on.kept.as_deref(), asks), true));
            }
            self.manda(waiting, cx);
            return true;
        }
        let Some(says) = on.away.due(ahora()) else { return true };
        let mut note = on.away.note(says, retell, on.kept.as_deref(), asks);
        if !self.de_fondo.is_empty() {
            note = format!("{note}\n\n{}", away::STILL_RUNNING);
        }
        on.note = Some((note, retell));
        on.away.sent(says);
        let texto = match says {
            Says::CarryOn => t!("away.carry_on"),
            Says::Check => t!("away.check"),
            Says::Unblock => t!("away.unblock"),
            Says::GoOn => t!("handoff.carry_on"),
        };
        self.manda(Recado { texto: texto.into_owned(), adjuntos: vec![] }, cx);
        true
    }

    /// Nothing of the chat's is going, or about to, and nothing stands in the way of telling it something.
    fn away_is_free(&self, cx: &App) -> bool {
        let Some(on) = &self.away.on else { return false };
        let commands = !self.de_fondo.is_empty() || self.agentes.trabajando() > 0;
        let in_the_way = [
            self.trabaja(),
            self.refresh.is_under_way(),
            self.refresh.midway.stopped(),
            self.limit.waits(),
            !self.de_camino.vacio(),
            self.refresh.works_by_itself(),
            !self.permisos.is_empty(),
            self.agentes.en_corto().is_some(),
            commands && on.turn_ended.elapsed() < LONG_BACKGROUND,
            self.de_mudanza,
            // The person is looking at going back.
            !matches!(self.volver, Volver::Nada | Volver::Dice { .. }),
            self.waits_for_files(cx),
            self.la_estan_cambiando(cx),
            self.is_followed_elsewhere(),
        ];
        !in_the_way.contains(&true)
    }

    /// What has waited for the person long enough is answered no, never yes: a lock is not opened either.
    fn away_answers_what_waits(&mut self, cx: &mut Context<Self>) {
        let Some(on) = &mut self.away.on else { return };
        on.asked.retain(|(id, _)| self.permisos.iter().any(|one| one.id == *id));
        for one in &self.permisos {
            if !on.asked.iter().any(|(id, _)| *id == one.id) {
                on.asked.push((one.id.clone(), Instant::now()));
            }
        }
        let late: Vec<String> =
            on.asked.iter().filter(|(_, since)| since.elapsed() >= ANSWERS_AFTER).map(|(id, _)| id.clone()).collect();
        if late.is_empty() {
            return;
        }
        let (refused, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.permisos).into_iter().partition(|one| late.contains(&one.id));
        self.permisos = rest.into();
        for permiso in refused {
            self.responde(permiso, Respuesta::No(away::REFUSAL.into()), cx);
        }
        self.siguiente_permiso(cx);
    }

    /// Whether what was said before is all there, and nobody else has it open: after a restart, both take a moment.
    pub fn is_ready_after_restart(&mut self, cx: &mut Context<Self>) -> bool {
        !self.cargando && !self.la_tiene_otro(cx)
    }

    /// Lup has been opened again with nobody in front, and was asked to take this up. Never where it is paid for each use.
    pub fn picks_up(&mut self, order: Order, cx: &mut Context<Self>) {
        if matches!(order, Order::Paid) || self.is_paid_per_use(cx) {
            return self.say_of_away(t!("restart.paid").into_owned(), cx);
        }
        if matches!(order, Order::NoGoal) {
            return self.say_of_away(t!("restart.no_goal").into_owned(), cx);
        }
        // One that carries on does it in its session, so nobody else may have that open.
        if self.cargando || self.no_se_toca(cx) || matches!(order, Order::CarryOn) && self.la_tiene_otro(cx) {
            return self.say_of_away(t!("restart.busy").into_owned(), cx);
        }
        match order {
            Order::Goal(goal) => {
                // As clearing it: a fresh session, with nothing of the one before but what is on screen.
                self.empieza_de_nuevo(cx);
                self.abierta_en = None;
                self.away_on(cx);
                if self.away.is_on() {
                    self.entrega(Recado { texto: goal, adjuntos: vec![] }, false, cx);
                }
            }
            Order::CarryOn => {
                self.hilo.mudado = juntas([self.hilo.mudado.take(), Some(RESTARTED.into())]);
                self.manda(Recado { texto: t!("handoff.carry_on").into_owned(), adjuntos: vec![] }, cx);
            }
            Order::NoGoal | Order::Paid | Order::Unknown => {}
        }
    }

    /// Above the box, while it is on.
    pub(super) fn away_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.away.on.as_ref()?;
        let said = match (on.away.goal().is_some(), on.away.rounds) {
            (false, _) => t!("away.line_waits"),
            (true, 0) => t!("away.line_start"),
            (true, 1) => t!("away.line_one"),
            (true, rounds) => t!("away.line", rounds = rounds),
        };
        let stop = Button::new("stop-away")
            .ghost()
            .xsmall()
            .label(t!("chat.box.stop_word"))
            .tooltip(t!("away.stop_tip"))
            .on_click(cx.listener(|this, _, _, cx| this.para(cx)));
        let row = div().h_flex().flex_wrap().w_full().max_w(ANCHO).mx_auto().min_h(px(28.)).gap_2().pb_1().text_sm();
        Some(row.text_color(cx.t().lana()).child(said).child(stop).into_any_element())
    }
}
