//! The context refresh on the screen: when it starts, the wait while the fresh session opens and the swap, and what is
//! said about it. The session that is open is not let go until the new one is: if anything fails, the chat goes on as
//! it was, and it is tried again after the next turn.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;
use smol::channel::Receiver;

use super::piezas::ANCHO;
use super::volver::juntas;
use super::{AvisoHilo, Conversacion, Opens, Recado, Volver, nota};
use crate::charla::{Pieza, Toque};
use crate::claves::Claves;
use crate::copias::Copias;
use crate::guardado;
use crate::handoff::midway::{self, Midway};
use crate::handoff::prepare::{Job, Prepared, prepare};
use crate::handoff::when::{self, Moment, Setting, Since, What};
use crate::handoff::{Before, History, Line, note};
use crate::hilo::Estado;
use crate::ias::{Habla, Ia};
use crate::memory;
use crate::motor::{ClaseOpcion, Motor, Orden, Permiso, Respuesta, Suceso, lee_a_mitad};
use crate::piezas::boton;
use crate::tema::ConTintes as _;
use crate::volver::Tramo;

/// What a new session gets to open.
const OPENS_IN: Duration = Duration::from_secs(60);
/// How long an AI that goes on by itself is taken to be working after it was last heard: it does not say when it ends.
const GOES_ON: Duration = Duration::from_secs(20);

/// When something keeps it from being told to carry on, how long until it is looked at again.
const LOOKS_AGAIN: Duration = Duration::from_secs(3);

/// What the person had chosen, of what decides who does the work and what it costs.
pub(super) type Chosen = (Option<String>, Option<String>, Option<String>, Option<String>, String);

/// How the refresh stands while the chat is open.
#[derive(Default)]
pub(super) struct Refresh {
    /// The last turn ended well, and nothing has been sent since.
    ended_well: bool,
    /// The person stopped the turn that is on.
    stopped: bool,
    /// Something it had left running has ended in the turn that is on, and it may have more to do about it afterwards.
    ended_behind: bool,
    /// When it was last heard outside a turn, and whether a tool was open then.
    by_itself: Option<(Instant, bool)>,
    /// The session that is open was allowed something that a new one would not know.
    allowed: bool,
    under_way: Option<UnderWay>,
    /// What it has been asked in the middle of a long turn.
    pub midway: Midway,
    /// What was chosen when it was asked: with something else, it is the person who says whether to carry on.
    asked_with: Option<Chosen>,
    looks_again: Option<Task<()>>,
    /// Why it cannot be done has been said: by itself it is not said again until it works.
    told_why: bool,
}

struct UnderWay {
    by_hand: bool,
    _task: Task<()>,
}

/// What the chat was like when it started: if any of it changes meanwhile, the fresh session is thrown away.
#[derive(PartialEq)]
struct Stamp(usize, Option<String>, PathBuf, String, Option<String>, Option<String>, Option<String>, Option<String>);

impl Refresh {
    pub fn stop(&mut self) {
        self.under_way = None;
    }

    /// The session that was open is gone, and with it what it had been allowed. What it left is no turn of the next.
    pub fn session_gone(&mut self) {
        (self.allowed, self.ended_well, self.under_way) = (false, false, None);
        (self.ended_behind, self.by_itself) = (false, None);
        self.midway.session_gone();
    }

    /// It does something without a turn: nothing is refreshed under it, and what the last turn left no longer counts.
    pub fn goes_on_by_itself(&mut self, tool_open: bool) {
        self.begins();
        self.by_itself = Some((Instant::now(), tool_open));
    }

    pub fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }

    pub fn something_ended(&mut self) {
        self.ended_behind = true;
    }

    /// Whether something was allowed "always" that lasts only as long as the engine that is open.
    pub fn has_allowed_for_the_session(&self) -> bool {
        self.allowed
    }

    /// How the last turn ended is of the conversation, not of the engine: closed while idle, it opens again where it was.
    pub fn ended_well(&self) -> bool {
        self.ended_well
    }

    pub fn keeps_how_it_ended(&mut self, ended_well: bool) {
        self.ended_well = ended_well;
    }

    pub fn works_by_itself(&self) -> bool {
        self.by_itself.is_some_and(|(heard, tool_open)| tool_open || heard.elapsed() < GOES_ON)
    }

    /// A turn has ended. Whether it leaves the chat ready to be refreshed.
    fn ends(&mut self, well: bool) -> bool {
        let (stopped, ended_behind) = (std::mem::take(&mut self.stopped), std::mem::take(&mut self.ended_behind));
        self.by_itself = None;
        self.ended_well = well && !stopped && !ended_behind;
        well && !stopped
    }

    pub fn stopped_by_the_person(&mut self) {
        self.stopped = true;
    }

    /// Something is on: what the last turn left is no longer how things stand. That the person stopped it does hold: this
    /// may be heard late, from before it obeyed.
    pub fn begins(&mut self) {
        self.ended_well = false;
        self.stop();
    }

    /// A message goes to it, and with it another turn.
    pub fn is_told(&mut self) {
        self.stopped = false;
        self.midway.told_something_else();
    }
}

impl Conversacion {
    fn stamp(&self) -> Stamp {
        let hilo = &self.hilo;
        let settings = (hilo.modelo.clone(), hilo.esfuerzo.clone(), hilo.clave_de.clone());
        let (messages, session, project) = (hilo.mensajes, hilo.sesion.clone(), hilo.proyecto.clone());
        Stamp(messages, session, project, hilo.modo.clone(), settings.0, settings.1, settings.2, hilo.lock.clone())
    }

    /// Whether this AI can be refreshed: it says how full it is and can start another session. A chat that has gone
    /// back to a point has no session of its own until something is said from there.
    pub(super) fn refreshes(&self) -> bool {
        let says = self.hilo.lleno.is_some() && self.hilo.ia.ficha().habla != Habla::SoloTerminal;
        says && self.hilo.corte.is_none()
    }

    pub(super) fn moment(&self, cx: &App) -> Moment {
        Moment {
            can: self.refreshes(),
            fill: self.hilo.lleno.map(|fill| fill.tanto()),
            talked: self.charla.se_ha_hablado(),
            ended_well: self.refresh.ended_well,
            working: self.trabaja() || self.refresh.works_by_itself(),
            waiting: !self.cola.is_empty() || !self.de_camino.vacio(),
            asking: !self.permisos.is_empty(),
            background: !self.de_fondo.is_empty(),
            helpers: self.agentes.trabajando() > 0 || !self.helpers.is_empty(),
            // With the chat still being read, the note would be made of part of it.
            moving: self.de_mudanza
                || self.waits_for_files(cx)
                || self.cargando
                || !matches!(self.volver, Volver::Nada | Volver::Dice { .. })
                || self.la_estan_cambiando(cx),
            // In Claude's app on the phone it is that session that is followed.
            elsewhere: self.abierta_en.is_some() || self.sigue_en_el_movil(),
            on_request: self.refresh.midway.stopped(),
            since: self.hilo.handoff.since,
            dismissed: self.hilo.handoff.dismissed,
            away: self.away.is_on(),
        }
    }

    /// A turn has ended.
    /// Says whether it did well and the person did not stop it.
    pub(super) fn turn_ended(&mut self, well: bool) -> bool {
        let well = self.refresh.ends(well);
        if let Some(unread) = self.refresh.midway.turn_ends(well)
            && let Some(motor) = &self.motor
        {
            motor.dice(Orden::Retira(unread));
        }
        if well
            && let Some(since) = &mut self.hilo.handoff.since
        {
            since.turns += 1;
        }
        well
    }

    /// At the end of a turn that went well, and at no other moment.
    pub(super) fn maybe_refresh(&mut self, cx: &mut Context<Self>) {
        if self.refresh.under_way.is_none() && when::what(Setting::get(cx), &self.moment(cx)) == What::Refresh {
            self.start_refresh(false, cx);
        }
        self.carries_on(cx);
        cx.notify();
    }

    pub(super) fn chosen(&self, cx: &App) -> Chosen {
        let (hilo, key) = (&self.hilo, self.hilo.clave_de.as_deref());
        let given = Claves::huella(hilo.ia, key, cx);
        (hilo.modelo.clone(), hilo.esfuerzo.clone(), hilo.clave_de.clone(), hilo.lock.clone(), given)
    }

    /// It has just begun a step. From the limit on, if the turn is a long one, it is asked to stop at a good place, and
    /// reads it after that step. Never while it answers: that may be the end of the turn, and it would start another.
    pub(super) fn maybe_ask_to_stop(&mut self, cx: &mut Context<Self>) {
        let Some(fill) = self.hilo.lleno.map(|fill| fill.tanto()) else { return };
        let long = self.desde.is_some_and(|since| since.elapsed() >= midway::LONG);
        let reads = lee_a_mitad(self.hilo.ia) && !self.de_camino.entre_turnos && !self.refresh.stopped;
        // What it reads now is paid and allowed as what it is doing.
        let as_chosen = !self.paga_de_otra_manera(cx) && !self.locked_otherwise() && !self.la_estan_cambiando(cx);
        if !long || !reads || !as_chosen || !self.refresh.midway.may_ask(fill, self.away.is_on()) {
            return;
        }
        let Some(motor) = self.motor.as_ref().filter(|_| when::asks_midway(Setting::get(cx), &self.moment(cx))) else { return };
        let id = uuid::Uuid::new_v4().to_string();
        let texto = nota::by_itself(&midway::request(fill), self.hilo.ia);
        motor.dice(Orden::AMitad { id: id.clone(), texto, imagenes: vec![], ya: false });
        self.refresh.midway.asked(id, fill);
        self.refresh.asked_with = Some(self.chosen(cx));
        self.nueva_pieza(Pieza::Aviso(t!("handoff.asked_to_stop").into_owned()), cx);
    }

    /// If it stopped because it was asked to, it is told to carry on: in its fresh context, or in the one it had if in the
    /// end it was not refreshed, so that its work is never left there.
    ///
    /// If the person has chosen something else since, or follows it somewhere else, it is for them to say.
    fn carries_on(&mut self, cx: &mut Context<Self>) {
        // When either ends this is looked at again.
        if !self.refresh.midway.stopped() || self.trabaja() || self.refresh.under_way.is_some() {
            return;
        }
        // With `/away` on it is its clock that tells it, with whatever is chosen now.
        if self.away.goes_on() {
            self.refresh.midway.carries_on();
            return;
        }
        if self.is_followed_elsewhere() || self.refresh.asked_with.as_ref() != Some(&self.chosen(cx)) {
            self.refresh.midway.cancel();
            return self.waits_to_be_told(t!("handoff.waits_for_you").into_owned(), cx);
        }
        if self.is_kept_from_writing(cx) || !self.cola.is_empty() || !self.de_camino.vacio() {
            self.refresh.looks_again = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOOKS_AGAIN).await;
                this.update(cx, |this, cx| this.carries_on(cx)).ok();
            }));
        } else if self.refresh.midway.carries_on() {
            self.manda(Recado { texto: t!("handoff.carry_on").into_owned(), adjuntos: vec![] }, cx);
        }
    }

    /// It is open in another program, or on the phone: there it is the person who says.
    pub(super) fn is_followed_elsewhere(&self) -> bool {
        self.abierta_en.is_some() || self.sigue_en_el_movil()
    }

    /// Something has to end before Lup tells it anything by itself.
    pub(super) fn is_kept_from_writing(&self, cx: &App) -> bool {
        self.refresh.works_by_itself()
            || !self.permisos.is_empty()
            || self.agentes.trabajando() > 0
            || self.de_mudanza
            // The person is looking at going back.
            || !matches!(self.volver, Volver::Nada | Volver::Dice { .. })
            || self.waits_for_files(cx)
            || self.la_estan_cambiando(cx)
    }

    /// It stopped halfway because Lup asked it to, and Lup is not going to tell it to carry on: that is never left unsaid.
    pub(super) fn waits_to_be_told(&mut self, why: String, cx: &mut Context<Self>) {
        self.nueva_pieza(Pieza::Aviso(why), cx);
        self.pasa_a(Estado::Lista, cx);
    }

    /// The person stops it, or what they have written stops it: Lup will not tell it to carry on.
    pub(super) fn no_carrying_on(&mut self) {
        if let Some(unread) = self.refresh.midway.cancel()
            && let Some(motor) = &self.motor
        {
            motor.dice(Orden::Retira(unread));
        }
    }

    /// The person asks for it, from the ring, its panel or the line.
    pub(super) fn refresh_by_hand(&mut self, cx: &mut Context<Self>) {
        let can = when::goes_ahead(Setting::get(cx), &self.moment(cx), true);
        if self.refresh.under_way.is_some() || self.la_tiene_otro(cx) || !can {
            return;
        }
        self.start_refresh(true, cx);
    }

    /// Whether what is under way still goes ahead: neither the chat nor the choice has changed under it.
    fn still_goes_ahead(&self, stamp: &Stamp, cx: &App) -> bool {
        let Some(under_way) = &self.refresh.under_way else { return false };
        self.stamp() == *stamp && when::goes_ahead(Setting::get(cx), &self.moment(cx), under_way.by_hand)
    }

    fn start_refresh(&mut self, by_hand: bool, cx: &mut Context<Self>) {
        let claude = (self.hilo.ia == Ia::Claude).then(|| (self.hilo.antes.clone(), self.hilo.sesion.clone()));
        let job = Job {
            project: self.hilo.proyecto.clone(),
            thread: self.hilo.id,
            pieces: self.charla.piezas.clone(),
            claude,
            data: guardado::sitio(),
            ai: self.hilo.ia.nombre().into(),
        };
        let stamp = self.stamp();
        let prepares = cx.background_spawn(async move { prepare(job) });
        let task = cx.spawn(async move |this, cx| {
            let prepared = prepares.await;
            let Ok(Some((motor, events))) = this.update(cx, |this, cx| this.open_fresh(prepared.as_ref(), &stamp, cx)) else {
                return;
            };
            let Ok(prepared) = prepared else { return };
            let Ok(ready) = this.read_with(cx, |this, _| this.says_it_is_open()) else { return };
            let timer = cx.background_executor().timer(OPENS_IN);
            let mut held = vec![];
            let opens = smol::future::or(wait_for(&events, ready, &mut held), async {
                timer.await;
                Err(None)
            });
            let opened = opens.await;
            let swapped = this.update(cx, |this, cx| match opened {
                Ok(()) => this.swap(motor, prepared, held, &stamp, cx),
                Err(why) => {
                    this.refresh_failed(why.unwrap_or_else(|| t!("chat.closed_halfway").into_owned()), cx);
                    false
                }
            });
            if matches!(swapped, Ok(true)) {
                this.update(cx, |this, cx| this.carries_on(cx)).ok();
                Self::hear(this, events, cx).await;
            }
        });
        self.refresh.under_way = Some(UnderWay { by_hand, _task: task });
        cx.notify();
    }

    /// With the note ready, the fresh session is opened, the one before still in its place.
    fn open_fresh(
        &mut self,
        prepared: Result<&Prepared, &anyhow::Error>,
        stamp: &Stamp,
        cx: &mut Context<Self>,
    ) -> Option<(Motor, Receiver<Suceso>)> {
        if let Err(error) = prepared {
            self.refresh_failed(format!("{error:#}"), cx);
            return None;
        }
        if !self.still_goes_ahead(stamp, cx) {
            self.refresh.stop();
            self.carries_on(cx);
            cx.notify();
            return None;
        }
        match self.builds_engine(Opens::Fresh, cx)? {
            Ok(opened) => Some(opened),
            Err(why) => {
                self.refresh_failed(why, cx);
                None
            }
        }
    }

    /// What tells that a session is open: Claude says what it can do, and gives its number with the first message.
    fn says_it_is_open(&self) -> fn(&Suceso) -> bool {
        match self.hilo.ia.ficha().habla {
            Habla::Claude => |event| matches!(event, Suceso::Lista(_)),
            _ => |event| matches!(event, Suceso::Sesion(_)),
        }
    }

    /// The fresh one takes the place of the one before, and the chat stays as it was, with one line more.
    fn swap(&mut self, motor: Motor, prepared: Prepared, held: Vec<Suceso>, stamp: &Stamp, cx: &mut Context<Self>) -> bool {
        if !self.still_goes_ahead(stamp, cx) {
            self.refresh.stop();
            self.carries_on(cx);
            cx.notify();
            return false;
        }
        // This runs inside that very task, which goes on to hear the new session.
        let Some(under_way) = self.refresh.under_way.take() else { return false };
        let line = Line {
            n: prepared.n,
            before: self.hilo.lleno.map_or(0, |fill| fill.tanto()),
            after: None,
            checkpoint: prepared.checkpoint,
            allowed_lost: std::mem::take(&mut self.refresh.allowed),
            back: None,
        };
        let before = Before {
            n: line.n,
            session: self.hilo.sesion.clone(),
            cut: self.hilo.corte.clone(),
            fill: self.hilo.lleno,
            unread: self.hilo.mudado.clone(),
        };
        self.suggestion.forget();
        self.agentes.de_nuevo();
        self.enviado = Recado::default();
        self.ya_no_se_deshace(cx);
        // What is read again from Claude's files needs the line in its place.
        if self.hilo.ia == Ia::Claude {
            let cut = self.hilo.corte.take();
            if let Some(session) = self.hilo.sesion.take() {
                let until = cut.and_then(|cut| cut.antes_de);
                let part = Tramo { hasta: until, refreshed: Some(line.clone()), ..Tramo::entero(&session) };
                self.hilo.antes.push(Tramo { shown_from: self.hilo.shown_from.take(), ..part });
            }
        }
        (self.hilo.sesion, self.hilo.corte, self.hilo.lleno) = (None, None, None);
        let copy = Copias::de(&self.hilo.proyecto, cx).map(nota::al_empezar_en);
        self.hilo.mudado = juntas([copy, self.hilo.mudado.take(), Some(prepared.note)]);
        self.hilo.remind_of_lock();
        self.hilo.handoff = History { since: Some(Since::default()), back: Some(before), ..History::default() };
        // It renames a chat that has no name of Lup's from its own first message: nothing should change for the person.
        if self.hilo.ia == Ia::Claude && !self.hilo.titulo.is_empty() {
            self.hilo.titulado.get_or_insert(self.hilo.mensajes);
        }
        self.nueva_pieza(Pieza::Refreshed(line), cx);
        if let Some(entry) = prepared.entry {
            let project = self.hilo.proyecto.clone();
            cx.background_spawn(async move { memory::record(&project, &entry) }).detach();
        }
        self.empieza_otro_archivo();
        self.motor = Some(motor);
        self.rest.new_engine();
        self.abierta_con = self.hilo.clave_de.clone();
        self.abierta_lock = self.hilo.lock.clone();
        self.claves_dadas = Claves::huella(self.hilo.ia, self.hilo.clave_de.as_deref(), cx);
        self.se_resiste = false;
        self.refresh.told_why = false;
        self.refresh.ended_well = false;
        self.refresh.midway.fresh();
        self.escucha = under_way._task;
        self.medidor_al_dia(false);
        self.cache.forget();
        self.guarda(cx);
        for event in held {
            self.pasa(event, cx);
        }
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
        true
    }

    /// The first reading of the session that is open: the second number of its line, and where growing counts from.
    pub(super) fn first_reading(&mut self, fill: u8, cx: &mut Context<Self>) {
        let Some(since) = &mut self.hilo.handoff.since else { return };
        if since.first.is_some() {
            return;
        }
        since.first = Some(fill);
        let Some(n) = self.hilo.handoff.back.as_ref().map(|back| back.n) else { return };
        let waits = |line: &&mut Line| line.n == n && line.back.is_none() && line.after.is_none();
        for line in self.hilo.antes.iter_mut().filter_map(|part| part.refreshed.as_mut()).filter(waits) {
            line.after = Some(fill);
        }
        let said = self.charla.piezas.iter_mut().enumerate().rev().find_map(|(ix, piece)| match piece {
            Pieza::Refreshed(line) if waits(&line) => Some((ix, line)),
            _ => None,
        });
        if let Some((ix, line)) = said {
            line.after = Some(fill);
            self.repinta(Toque::Cambia(ix), cx);
            self.guarda(cx);
        }
        cx.emit(AvisoHilo::Cambia);
    }

    fn refresh_failed(&mut self, why: String, cx: &mut Context<Self>) {
        let by_hand = self.refresh.under_way.take().is_some_and(|under_way| under_way.by_hand);
        if by_hand || !std::mem::replace(&mut self.refresh.told_why, true) {
            self.nueva_pieza(Pieza::Aviso(t!("handoff.failed", why = why).into_owned()), cx);
            self.guarda(cx);
        }
        self.carries_on(cx);
        cx.notify();
    }

    /// Something has been allowed: with "always", for as long as its session lives.
    pub(super) fn notes_what_is_allowed(&mut self, permission: &Permiso, answer: &Respuesta) {
        let Respuesta::Opcion(id) = answer else { return };
        let always = permission.opciones.iter().any(|one| one.id == *id && one.clase == ClaseOpcion::PermitirSiempre);
        // Claude says where each thing goes: what it keeps in the project's settings stays, and a mode Lup remembers.
        let gone = self.hilo.ia != Ia::Claude
            || permission.para_contestar.as_array().is_some_and(|all| {
                all.iter().any(|one| one["destination"] == "session" && one["type"] != "setMode")
            });
        self.refresh.allowed |= always && gone;
    }

    /// The person does not want to hear of it until the chat has grown quite a bit more.
    fn not_now(&mut self, cx: &mut Context<Self>) {
        self.hilo.handoff.dismissed = self.hilo.lleno.map(|fill| fill.tanto());
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// Above the box: with "Ask me", the question, and while one asked for by hand or halfway through its work is under way,
    /// that it is.
    pub(super) fn refresh_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = cx.t();
        let row = || div().h_flex().flex_wrap().w_full().max_w(ANCHO).mx_auto().min_h(px(28.)).gap_2().pb_1().text_sm();
        if let Some(under_way) = &self.refresh.under_way {
            let halfway = self.refresh.midway.stopped();
            let stop = halfway.then(|| {
                Button::new("no-carrying-on").ghost().xsmall().label(t!("chat.box.stop_word")).tooltip(t!("handoff.no_carrying_on")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.away_stopped_by_person(cx);
                        this.no_carrying_on();
                        this.pasa_a(Estado::Lista, cx);
                        cx.notify();
                    }),
                )
            });
            let said = if halfway { t!("handoff.under_way_halfway") } else { t!("handoff.under_way") };
            let said = row().text_color(t.lana_tenue()).child(said).children(stop);
            return (under_way.by_hand || halfway).then(|| said.into_any_element());
        }
        let setting = Setting::get(cx);
        if when::what(setting, &self.moment(cx)) != What::Ask {
            return None;
        }
        let percent = t!("usage.percent", value = self.hilo.lleno?.tanto()).into_owned();
        let said = div().flex_1().min_w(px(240.)).text_color(t.lana()).child(t!("handoff.ask", percent = percent));
        let does = Button::new("refresh-from-line")
            .small()
            .primary()
            .label(t!("handoff.button"))
            .tooltip(t!("handoff.detail"))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_by_hand(cx)));
        let close = boton("refresh-not-now", IconName::X, t!("handoff.not_now"))
            .xsmall()
            .on_click(cx.listener(|this, _, _, cx| this.not_now(cx)));
        Some(row().child(said).child(does).child(close).into_any_element())
    }

    /// The word beside the ring, from the limit on: it refreshes in one click.
    pub(super) fn refresh_word(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.refresh.under_way.is_some() || !when::possible(Setting::get(cx), &self.moment(cx)) {
            return None;
        }
        let t = cx.t();
        let word = Button::new("refresh-word")
            .ghost()
            .small()
            .label(t!("handoff.word"))
            .text_color(t.azul_letra())
            .tooltip(t!("handoff.detail"))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_by_hand(cx)));
        Some(div().flex_none().child(word).into_any_element())
    }

    /// The line one refresh left in the chat, and what can be done with it.
    pub(super) fn refreshed_row(&self, ix: usize, line: &Line, cx: &mut Context<Self>) -> AnyElement {
        let n = line.n;
        let note = line.back.is_none().then(|| {
            Button::new(("see-note", ix))
                .ghost()
                .xsmall()
                .label(t!("handoff.see_note"))
                .on_click(cx.listener(move |this, _, _, cx| this.see_note(n, cx)))
        });
        let back = self.can_go_back(line).then(|| {
            Button::new(("go-back", ix))
                .ghost()
                .xsmall()
                .label(t!("handoff.back.button"))
                .on_click(cx.listener(move |this, _, _, cx| this.offers_going_back(n, cx)))
        });
        let said = div()
            .h_flex()
            .flex_wrap()
            .justify_center()
            .gap_x_2()
            .child(self.marcado.llano(line.text(), cx))
            .children(note)
            .children(back);
        let again = line.allowed_lost.then(|| {
            let t = cx.t();
            div().text_xs().text_center().text_color(t.lana_tenue()).child(t!("handoff.ask_again"))
        });
        div().v_flex().gap_1().child(super::antes::raya(said, cx)).children(again).into_any_element()
    }

    /// The note of that refresh, opened as any file of the project.
    fn see_note(&mut self, n: u32, cx: &mut Context<Self>) {
        let path = self.hilo.proyecto.join(note::folder(self.hilo.id, n)).join("note.md");
        if path.is_file() {
            cx.emit(AvisoHilo::Archivo(path, None));
        } else {
            // It went with the folder it was in: a copy of the project that has been taken away.
            self.nueva_pieza(Pieza::Aviso(t!("handoff.note_gone").into_owned()), cx);
        }
    }
}

/// Holds what the new session says until it says it is open. An error: why it did not, if it said.
async fn wait_for(
    events: &Receiver<Suceso>,
    ready: fn(&Suceso) -> bool,
    held: &mut Vec<Suceso>,
) -> Result<(), Option<String>> {
    loop {
        let Ok(event) = events.recv().await else { return Err(None) };
        match event {
            Suceso::Cerrado(why) => return Err(why),
            Suceso::FinTurno { error: Some(why) } => return Err(Some(why)),
            event => {
                let open = ready(&event);
                held.push(event);
                if open {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use smol::channel::unbounded;

    use super::wait_for;
    use crate::motor::Suceso;

    fn waited(events: Vec<Suceso>) -> (Result<(), Option<String>>, usize) {
        let (tells, hears) = unbounded();
        for event in events {
            tells.try_send(event).unwrap();
        }
        drop(tells);
        let ready = |event: &Suceso| matches!(event, Suceso::Sesion(_));
        let mut held = vec![];
        let opened = smol::block_on(wait_for(&hears, ready, &mut held));
        (opened, held.len())
    }

    #[test]
    fn nothing_is_refreshed_under_an_ai_that_goes_on_by_itself() {
        let mut refresh = super::Refresh::default();
        assert!(refresh.ends(true) && refresh.ended_well && !refresh.works_by_itself());
        refresh.goes_on_by_itself(false);
        assert!(!refresh.ended_well && refresh.works_by_itself());
        // With a tool open it can be silent for long; without one, it is over after a while.
        let long_ago = std::time::Instant::now().checked_sub(super::GOES_ON).unwrap();
        refresh.by_itself = Some((long_ago, true));
        assert!(refresh.works_by_itself());
        refresh.by_itself = Some((long_ago, false));
        assert!(!refresh.works_by_itself());
        // The next turn puts it right.
        assert!(refresh.ends(true) && refresh.ended_well);
        // What ends during a turn may bring more after it: that turn counts, and the refresh waits for the next.
        refresh.something_ended();
        assert!(refresh.ends(true) && !refresh.ended_well);
        assert!(refresh.ends(true) && refresh.ended_well);
        refresh.stopped_by_the_person();
        assert!(!refresh.ends(true) && !refresh.ended_well);
        // Something it said before obeying is heard afterwards.
        refresh.stopped_by_the_person();
        refresh.begins();
        assert!(!refresh.ends(true) && !refresh.ended_well);
        refresh.stopped_by_the_person();
        refresh.is_told();
        assert!(refresh.ends(true) && refresh.ended_well);
    }

    #[test]
    fn it_takes_its_place_only_once_it_says_it_is_open() {
        let open = Suceso::Sesion("new".into());
        // What it says before that is kept, to be heard in its place.
        assert_eq!(waited(vec![Suceso::Empieza, open.clone(), Suceso::Empieza]), (Ok(()), 2));
        let why = || Some("no such model".to_string());
        assert_eq!(waited(vec![Suceso::Cerrado(why()), open.clone()]).0, Err(why()));
        assert_eq!(waited(vec![Suceso::FinTurno { error: why() }, open]).0, Err(why()));
        assert_eq!(waited(vec![Suceso::Empieza]).0, Err(None));
    }
}
