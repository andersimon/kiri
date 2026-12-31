//! `/away` on the screen: turning it on and off, what it hears of the chat, the clock that sends and the line above the
//! box. What is decided is in `handoff/away.rs`. With it on, only the clock here sends anything by itself: what would
//! otherwise carry the work on (`midway`, `limit`) leaves it to it, so that one message goes for each turn that ends.

mod files;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::away_limits::AwayLimits;
use super::volver::{Volver, juntas};
use super::{AvisoHilo, Conversacion, Recado, SIN_PREGUNTAR, nota};
use crate::charla::Pieza;
use crate::guardado;
use crate::handoff::after_restart::{Order, RESTARTED, still_cut};
use crate::handoff::at_work::{self, AwayLeft, Book};
use crate::handoff::away::{self, Away, Counted, Ended, Off, Says};
use crate::handoff::away_files::{self, FirstCopy, Record};
use crate::hilo::Estado;
use crate::lock::away::{Scope, can_hold_in};
use crate::motor::{Respuesta, Suceso};
use crate::piezas::{ahora, duracion};
use crate::sistema::Despierto;
use crate::tema::ConTintes as _;

const FAST: bool = cfg!(feature = "manejo");
/// How often the chat is looked at. Something is sent when it has been free two times in a row: an AI whose helpers have
/// just finished goes on by itself a moment later.
const LOOKS: Duration = Duration::from_secs(if FAST { 1 } else { 5 });
/// How long a permission or a question waits for the person before it is answered no.
const ANSWERS_AFTER: Duration = Duration::from_secs(if FAST { 4 } else { 120 });

#[derive(Default)]
pub(super) struct AwayMode {
    /// What it is not let to do while it is on.
    pub(super) limits: AwayLimits,
    on: Option<On>,
    /// The last thing the person wrote here that asks for something, and whether it had images: the goal, if it is turned
    /// on halfway.
    said: Option<(String, bool)>,
    /// What was kept of the files before it started, to go back to them.
    pub(super) kept: Option<Record>,
    /// The line that offers it has been put away, until kiri is opened again or something new is kept.
    pub(super) hidden: bool,
    /// The run, by when it was, whose lines it shows; with none such, the latest one.
    picked: u64,
    /// What was written and did not go, on its way back to the box.
    unsent: Vec<Recado>,
}

struct On {
    away: Away,
    /// The file in kiri's own folder where the goal is, whole.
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
    /// When anything was last heard from its engine, or said to it.
    heard: Instant,
    /// Whether commands or helpers were running when last looked, and when the last of them was seen to have ended.
    was_running: bool,
    over_at: Option<Instant>,
    /// The permissions and questions that wait, and since when.
    asked: Vec<(String, Instant)>,
    /// kiri has stopped the turn that is on, for spending usage credits.
    spent_credits: bool,
    /// When it was last looked at, what it goes with was, or might be, paid for each use.
    seen_paid: bool,
    /// It came back on by itself after kiri went away, and nothing has been sent since.
    resuming: bool,
    /// What there was of the repository as it started, and what of it is saved: what it may change besides the project.
    pub(in crate::conversacion) scope: Scope,
    /// The files kept before it starts, and what waits for that to be sent.
    copy: FirstCopy<files::Held>,
    /// What is taking them, and what ends its git when this is let go of.
    taking: Option<(files::CutsGit, Task<()>)>,
    _awake: Despierto,
    _looks: Task<()>,
}

/// How a turn ended, as the chat knows it.
pub(super) struct Ending {
    pub failed: bool,
    pub signed_out: bool,
    /// The plan's limit refused it, or kiri stopped it for spending credits.
    pub refused: bool,
}

impl On {
    /// The goal is put in kiri's own folder, for a session that does not have it: its own file may be gone by then. It is
    /// also what is taken up after kiri goes away, so it is written whole or not at all, and there is never an older
    /// run's there.
    fn keep(&mut self, thread: u64) {
        let file = at_work::goal_file(&guardado::sitio(), thread);
        let written = self.away.goal().is_some_and(|goal| {
            let halfway = file.with_extension("new");
            let folder = file.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok());
            folder && std::fs::write(&halfway, goal).and_then(|()| std::fs::rename(&halfway, &file)).is_ok()
        });
        if !written {
            std::fs::remove_file(&file).ok();
        }
        self.kept = written.then_some(file);
    }
}

impl AwayMode {
    /// As a chat is opened: what was kept of its files is still there to go back to.
    pub fn opened(thread: u64) -> Self {
        Self { kept: away_files::read(&guardado::sitio(), thread), ..Self::default() }
    }

    /// The files are being taken: nothing goes to its AI meanwhile.
    pub fn is_taking(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.copy.is_taking())
    }

    /// What was written and has not gone, apart from what is in line.
    pub fn not_sent(&self) -> impl Iterator<Item = &Recado> {
        let waiting = self.on.iter().flat_map(|on| on.copy.held().map(|one| &one.message));
        waiting.chain(&self.unsent)
    }

    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    /// On and with something to do: it says by itself what comes next.
    pub fn goes_on(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.away.goal().is_some())
    }

    /// Its engine has said something.
    pub fn heard(&mut self) {
        if let Some(on) = &mut self.on {
            on.heard = Instant::now();
        }
    }

    /// What it is working to get done.
    pub fn goal(&self) -> Option<&str> {
        self.on.as_ref()?.away.goal()
    }

    pub fn spent_credits(&self) -> bool {
        self.on.as_ref().is_some_and(|on| on.spent_credits)
    }

    /// What is written down of it, to take it up after kiri goes away.
    pub fn left(&self) -> Option<AwayLeft> {
        let on = self.on.as_ref()?;
        let scope = Some(on.scope.clone());
        Some(AwayLeft { goal: on.away.goal().is_some(), counted: on.away.counted(), scope })
    }

    /// What it may change of the repository, while it is on.
    pub fn scope(&self) -> Scope {
        self.on.as_ref().map(|on| on.scope.clone()).unwrap_or_default()
    }

    /// Those folders are saved. The worktrees of before that stay closed to it, to be said.
    pub(super) fn keeps(&mut self, folders: &[PathBuf], project: &Path) -> Vec<PathBuf> {
        let Some(on) = &mut self.on else { return vec![] };
        on.scope.keeps(folders);
        on.scope.left_out(project)
    }

    /// The person is in front: what comes next is no longer kiri going on by itself.
    pub fn not_resuming(&mut self) {
        if let Some(on) = &mut self.on {
            on.resuming = false;
        }
    }
}

impl Conversacion {
    /// `/away`, with what was typed behind it.
    pub(super) fn away_command(&mut self, typed: &str, cx: &mut Context<Self>) {
        self.the_person_is_here(cx);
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

    /// With a key, or anything else that is or may be paid for each thing, nothing is left to go on by itself. What has
    /// not been said yet is let through: a new chat with Claude or Codex says it on answering, and the clock looks again.
    pub(super) fn is_paid_per_use(&self, cx: &App) -> bool {
        self.hilo.clave_de.is_some() || self.por_uso(cx).is_some() || self.may_cost(cx)
    }

    /// Looked at again when the mode changes: what now holds the AI would not in a folder on a network or in WSL.
    pub(super) fn away_checks_folder(&mut self, cx: &mut Context<Self>) {
        if self.away.is_on() && self.away_would_hold() && !can_hold_in(&self.hilo.proyecto) {
            self.away_off(t!("away.unholdable").into_owned(), cx);
        }
    }

    fn away_on(&mut self, cx: &mut Context<Self>) {
        if self.away.is_on() {
            return self.say_of_away(t!("away.already").into_owned(), cx);
        }
        if self.is_paid_per_use(cx) {
            return self.say_of_away(t!("away.keys").into_owned(), cx);
        }
        if self.away_would_hold() && !can_hold_in(&self.hilo.proyecto) {
            return self.say_of_away(t!("away.unholdable").into_owned(), cx);
        }
        let halfway = self.is_halfway();
        let mut away = Away::default();
        if let Some((text, images)) = self.away.said.as_ref().filter(|_| halfway) {
            away.person_writes(text, *images);
        }
        let said = if away.goal().is_some() { t!("away.on_halfway") } else { t!("away.on") };
        let scope = Scope::at_start(&self.hilo.proyecto);
        self.turns_away_on(away, scope, halfway, cx);
        self.says_what_away_does(said.into_owned(), cx);
        // Halfway through, what it was asked for has gone already: the files are taken at once, as they are now.
        if halfway {
            self.away_keeps_files(false, cx);
        }
    }

    /// `/away` as it was before kiri went away. The clock tells it to go on, as any other time.
    pub(super) fn away_resumes(&mut self, goal: String, counted: Counted, scope: Option<Scope>, cx: &mut Context<Self>) {
        // What there was when it started, not now: none of that is to pass for made since.
        let scope = scope.unwrap_or_else(|| Scope::at_start(&self.hilo.proyecto));
        self.turns_away_on(Away::resumed(goal, counted, ahora()), scope, false, cx);
        if let Some(on) = &mut self.away.on {
            on.resuming = true;
        }
        self.says_what_away_does(t!("cut_off.resumed").into_owned(), cx);
    }

    /// The run, with its clock.
    fn turns_away_on(&mut self, away: Away, scope: Scope, halfway: bool, cx: &mut Context<Self>) {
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
            heard: Instant::now(),
            was_running: false,
            over_at: None,
            asked: vec![],
            spent_credits: false,
            seen_paid: false,
            resuming: false,
            scope,
            copy: FirstCopy::Not,
            taking: None,
            _awake: Despierto::nuevo(),
            _looks: looks,
        };
        on.keep(self.hilo.id);
        self.away.on = Some(on);
    }

    /// What the chat says as `/away` comes on, and it is written down.
    fn says_what_away_does(&mut self, said: String, cx: &mut Context<Self>) {
        self.say_of_away(said, cx);
        if self.hilo.modo != SIN_PREGUNTAR {
            self.say_of_away(t!("away.asks").into_owned(), cx);
        }
        self.away_limits_start(cx);
        self.notes_where_it_stands(cx);
        if cx.try_global::<Book>().is_some_and(Book::opens_at_sign_in) {
            self.say_of_away(t!("away.at_sign_in").into_owned(), cx);
        }
        cx.emit(AvisoHilo::Cambia);
    }

    /// Whether what it was asked for is under way. A command left running, as a server, is no turn under way.
    pub fn is_halfway(&self) -> bool {
        let helped = self.agentes.en_corto().is_some() || !self.helpers.is_empty();
        self.trabaja() || self.limit.waits() || self.refresh.midway.stopped() || helped
    }

    /// Goes off, and says why. What only `/away` would have waited for goes with it.
    pub(super) fn away_off(&mut self, why: String, cx: &mut Context<Self>) {
        let Some(mut on) = self.away.on.take() else { return };
        if on.resuming {
            self.asks_instead_of_going_on(cx);
        }
        let was_taking = on.copy.is_taking();
        self.away.limits.end();
        self.limit.away_off(ahora());
        self.say_of_away(why, cx);
        // Said, or what is refused from now on would not be understood.
        if !self.helpers.is_empty() && self.motor.as_ref().is_some_and(|motor| motor.away_held) {
            let said = t!("away.helper_held", ai = self.hilo.ia.nombre()).into_owned();
            self.say_of_away(said, cx);
        }
        // Turned off while the files were being taken: what waited for that does not go by itself.
        self.away_gives_back(on.copy.unmade(), cx);
        // A turn that ended meanwhile left it shown as at work, for what waited was to go next.
        if was_taking && !self.trabaja() && self.estado == Estado::Trabaja {
            self.pasa_a(Estado::Quieta, cx);
        }
        self.notes_where_it_stands(cx);
        cx.emit(AvisoHilo::Cambia);
    }

    /// The person stops it, or changes the chat under it: nothing more is sent by itself, whoever was going to send it.
    pub(super) fn away_stopped_by_person(&mut self, cx: &mut Context<Self>) {
        // Also before it has come back on after a crash.
        self.drops_what_waits(cx);
        if self.away.is_on() {
            self.away.not_resuming();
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
            self.away_limits_follow();
        }
    }

    /// A message goes: in front of it, what `/away` has to tell its AI. An order goes alone, and that waits for the next.
    pub(super) fn away_in_front(&mut self, text: String) -> String {
        let (ia, said) = (self.hilo.ia, self.charla.piezas.len());
        let Some(on) = &mut self.away.on else { return text };
        on.away.dropped();
        (on.turn_from, on.was_free, on.spent_credits, on.heard) = (said, false, false, Instant::now());
        match on.note.take_if(|_| !text.starts_with('/')) {
            Some((note, tells)) => {
                on.telling |= tells;
                format!("{}\n\n{text}", nota::by_itself(&note, ia))
            }
            None => text,
        }
    }

    /// What the person wrote and was waiting goes, if its AI opens; if not, it stays first in line.
    pub(super) fn sends_waiting(&mut self, cx: &mut Context<Self>) {
        if self.opens_to_send(cx)
            && let Some(waiting) = self.cola.pop_front()
        {
            self.manda(waiting, cx);
        }
    }

    /// Its AI is opened before anything is taken to send it: if it cannot be, nothing is lost on the way.
    fn opens_to_send(&mut self, cx: &mut Context<Self>) -> bool {
        self.suelta_si_paga_de_otra_manera(cx);
        self.drop_if_locked_otherwise();
        let opens = self.arranca(cx);
        if !opens {
            self.away_could_not_send(cx);
        }
        opens
    }

    /// Its AI could not even be opened: that is a failure as any other, and is tried again.
    pub(super) fn away_could_not_send(&mut self, cx: &mut Context<Self>) {
        if self.away.goes_on() {
            self.away_turn_ended(Ending { failed: true, signed_out: false, refused: false }, cx);
            self.notes_where_it_stands(cx);
            self.pasa_a(Estado::Quieta, cx);
        }
    }

    /// A turn has ended, whole: what comes next is decided.
    pub(super) fn away_turn_ended(&mut self, ending: Ending, cx: &mut Context<Self>) {
        let (waits, halfway) = (self.limit.waits(), self.refresh.midway.stopped());
        let busy = self.has_behind() || self.agentes.trabajando() > 0;
        let Some(on) = &mut self.away.on else { return };
        if std::mem::take(&mut on.telling) && !ending.failed {
            on.told = self.hilo.sesion.clone();
        }
        let from = std::mem::replace(&mut on.turn_from, self.charla.piezas.len());
        (on.turn_ended, on.was_running) = (Instant::now(), busy);
        let spent = std::mem::take(&mut on.spent_credits);
        if on.away.goal().is_none() {
            return;
        }
        let (answer, tools) = away::of_turn(self.charla.piezas.get(from..).unwrap_or_default());
        let ended = match ending {
            Ending { signed_out: true, .. } => Ended::SignedOut,
            Ending { refused: true, failed, .. } if failed || spent => match (waits, spent) {
                (true, _) => Ended::Cut,
                (false, true) => Ended::Spent,
                (false, false) => Ended::Blind,
            },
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
            Off::Credits => t!("away.credits_off"),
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
        let paid = self.is_paid_per_use(cx);
        let seen = self.away.on.as_mut().is_some_and(|on| std::mem::replace(&mut on.seen_paid, paid));
        if paid {
            // As it opens, an engine says its usual model before the one chosen: only what the next look finds too counts.
            if !seen {
                return true;
            }
            // With a key just chosen, the turn that is on ends as it began, on the plan. One that costs is stopped.
            let costs = self.open_one_may_cost(cx) && (self.trabaja() || self.has_behind());
            if costs {
                // What waits in line would be paid too: it stays there for the person. As in `away_ran_unasked`, before
                // the turn is stopped, or its end would send it.
                self.limit.no_longer();
                self.no_carrying_on();
                self.line_waits = true;
                self.away_off(t!("away.paid_stopped").into_owned(), cx);
                self.para_lo_de_fondo(cx);
                self.stops_turn(cx);
            } else {
                self.away_off(t!("away.paid").into_owned(), cx);
            }
            if !self.trabaja() {
                self.pasa_a(Estado::Lista, cx);
            }
            return false;
        }
        self.away_answers_what_waits(cx);
        if self.away_is_stuck() {
            // Closed, its turn ends: a failure like any other, and the next message opens a new one.
            self.suelta_el_motor();
            self.pasa(Suceso::Cerrado(Some(t!("away.silent").into_owned())), cx);
            return true;
        }
        let running = self.has_behind() || self.agentes.trabajando() > 0;
        let working = self.trabaja();
        if let Some(on) = &mut self.away.on
            && std::mem::replace(&mut on.was_running, running)
            && !running
            && !working
        {
            on.over_at = Some(Instant::now());
        }
        let free = self.away_is_free(cx);
        // Where reading a file outside the project may be asked about, and nobody is there to say yes.
        let asks = self.hilo.modo != SIN_PREGUNTAR;
        let Some(on) = &mut self.away.on else { return false };
        if !(std::mem::replace(&mut on.was_free, free) && free) || on.away.goal().is_none() {
            return true;
        }
        // Also for what waits in line: after a failure, not before its time.
        if on.away.due(ahora()).is_none() {
            return true;
        }
        // The first thing sent after kiri went away: only where nothing is paid for, and counted before it goes.
        if on.resuming {
            if !self.may_be_told_alone(cx) {
                self.away_off(t!("away.not_plan").into_owned(), cx);
                return false;
            }
            if !self.counts_going_on(cx) {
                self.away_off(t!("away.not_counted").into_owned(), cx);
                return false;
            }
            self.away.not_resuming();
        }
        let Some(on) = &mut self.away.on else { return false };
        if on.away.take_fresh() {
            // As clearing it: a session that is itself broken would fail until the person is back.
            self.empieza_de_nuevo(cx);
        }
        if !self.opens_to_send(cx) {
            return true;
        }
        let Some(on) = &mut self.away.on else { return false };
        let retell = on.told.is_none() || on.told != self.hilo.sesion;
        // What the person wrote and is still waiting, after something went wrong, goes before anything of kiri's.
        if !self.cola.is_empty() {
            if retell && on.note.is_none() {
                on.note = Some((on.away.note(Says::GoOn, true, on.kept.as_deref(), asks), true));
            }
            self.sends_waiting(cx);
            return true;
        }
        let Some(says) = on.away.due(ahora()) else { return true };
        let mut note = on.away.note(says, retell, on.kept.as_deref(), asks);
        let left = [(&self.de_fondo, away::STILL_RUNNING), (&self.helpers, away::STILL_HELPING)];
        for (_, still) in left.into_iter().filter(|(left, _)| !left.is_empty()) {
            note = format!("{note}\n\n{still}");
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

    /// Whether its engine has said nothing for too long, with a turn under way.
    fn away_is_stuck(&self) -> bool {
        let Some(on) = self.away.on.as_ref().filter(|_| self.trabaja()) else { return false };
        let turn = self.charla.piezas.get(on.turn_from..).unwrap_or_default();
        let tool_open = turn.iter().any(|piece| matches!(piece, Pieza::Paso(step) if step.resultado.is_none()));
        away::is_stuck(on.heard.elapsed(), tool_open, !self.permisos.is_empty())
    }

    /// Nothing of the chat's is going, or about to, and nothing stands in the way of telling it something.
    fn away_is_free(&self, cx: &App) -> bool {
        let Some(on) = &self.away.on else { return false };
        let running = self.has_behind() || self.agentes.trabajando() > 0;
        let since_over = on.over_at.map(|at| at.elapsed());
        let in_the_way = [
            on.copy.is_taking(),
            self.trabaja(),
            self.refresh.is_under_way(),
            self.refresh.midway.stopped(),
            self.limit.waits(),
            !self.de_camino.vacio(),
            self.refresh.works_by_itself(),
            !self.permisos.is_empty(),
            away::waits_for_behind(running, on.turn_ended.elapsed(), since_over),
            self.de_mudanza,
            // The person is looking at going back.
            !matches!(self.volver, Volver::Nada | Volver::Dice { .. }),
            self.waits_for_files(cx),
            self.la_estan_cambiando(cx),
            // Followed from the phone it is this same engine: only one open in another program is not to be written to.
            self.abierta_en.is_some(),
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

    /// kiri has been opened again with nobody in front, and was asked to take this up. A chat that was working carries on
    /// also where it is paid for each use: the person had chosen that key and asked for that work. A goal of `/away`, which
    /// goes on by itself for hours, never starts there.
    pub fn picks_up(&mut self, order: Order, cx: &mut Context<Self>) {
        self.forgets_what_was_written(cx);
        if matches!(order, Order::Paid) || !matches!(order, Order::CarryOn(_)) && self.is_paid_per_use(cx) {
            return self.say_of_away(t!("restart.paid").into_owned(), cx);
        }
        if matches!(order, Order::CarryOn(written) if !still_cut(self.hilo.cuando, written)) {
            return;
        }
        if matches!(order, Order::NoGoal) {
            return self.say_of_away(t!("restart.no_goal").into_owned(), cx);
        }
        // One that carries on does it in its session, so nobody else may have that open.
        if self.cargando || self.no_se_toca(cx) || matches!(order, Order::CarryOn(_)) && self.la_tiene_otro(cx) {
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
            Order::CarryOn(_) => {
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
            // Said so that what was written is not taken for lost: it shows nowhere else meanwhile.
            _ if on.copy.held().next().is_some() => t!("away.line_saving_held"),
            _ if on.copy.is_taking() => t!("away.line_saving"),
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
        Some(row.text_color(cx.t().ink()).child(said).child(stop).into_any_element())
    }
}
