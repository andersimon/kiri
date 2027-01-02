//! The crew as a chat sees it. In the chat that asks: the handoff, the card of each, and the results waiting to go with the
//! person's next message. In a role's chat: its job in front of its first message, and its limits when it asks for a
//! permission.
//!
//! A role's turn can be halfway when its engine says it is over (a limit, a context refresh, helpers). The handoff then
//! stays owed until there is nothing left to wait for (`comes_to`).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::away_limits::can_guard_opencode;
use super::redactar::{modo_para, se_le_dice_el_modo};
use super::{AvisoHilo, Conversacion, Recado};
use crate::charla::Pieza;
use crate::copias::port;
use crate::crew::{Profile, Role, guard, route, tell, typed};
use crate::guardado::Gusto;
use crate::hilo::{Estado, glifo};
use crate::ias::Ia;
use crate::motor::herramienta::{self, Clase};
use crate::motor::{ClaseOpcion, Permiso, Respuesta};
use crate::piezas::ruta_corta;
use crate::tema::ConTintes as _;

/// Whether `decepticon mcp serve` is opted into `host.docker.internal:KIRI_PORT` only.
#[derive(Clone, Copy, Default)]
pub struct DecepticonDockerHost(pub bool);

impl Global for DecepticonDockerHost {}

/// What a chat tells kiri about its crew.
pub enum CrewNote {
    /// The person has handed work to a role.
    Ask(Box<Ask>),
    /// A role's turn is over, and whether it ended well.
    Turn { well: bool, stopped: bool },
    /// A failed handoff still holds what was written: put it back in the box.
    GiveBack(u64),
    /// Show that role's chat.
    Open(u64),
    /// Show it, ready to take back its last turn.
    Undo(u64),
}

#[derive(Clone)]
pub struct Ask {
    /// Its card in the chat that asks.
    pub card: u64,
    pub role: Role,
    pub words: String,
    pub adjuntos: Vec<super::redactar::Adjunto>,
}

#[derive(Clone, PartialEq)]
pub enum CardState {
    Queued,
    Working,
    Waits,
    Done { summary: String, touched: Vec<String>, changed: bool },
    Failed,
    Stopped,
    Closed,
    /// Its AI cannot be made to ask before it acts, so a role that changes nothing did not start on it.
    Unguarded,
}

impl CardState {
    fn failed(&self) -> bool {
        matches!(self, Self::Failed | Self::Unguarded)
    }

    fn over(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Stopped | Self::Closed) || self.failed()
    }
}

pub struct Card {
    pub id: u64,
    pub role: Role,
    pub profile: Profile,
    words: String,
    /// The role's chat, once it has one.
    pub chat: Option<u64>,
    /// The model it goes with, as it reads.
    pub model: String,
    pub paid: bool,
    pub state: CardState,
    /// What the person sent, until it has done its work or is back in the box.
    asked: Option<Recado>,
}

#[derive(Default)]
pub struct Cards {
    cards: Vec<Card>,
    last: u64,
    /// The mode last heard that a role was told to leave.
    pub put_back: Option<String>,
    /// In a role's chat, a turn that is over for its engine and not for kiri.
    pub owed: Option<Owed>,
}

#[derive(Clone, Copy)]
pub struct Owed {
    pub well: bool,
    pub stopped: bool,
    /// It waits to go on: for a limit, or for a context refresh.
    pub waits: bool,
}

/// How an owed turn ends, once it can: a wait that is over with nothing having gone on is a failure.
fn comes_to(owed: Owed, halfway: bool) -> Option<(bool, bool)> {
    (!halfway).then_some((owed.well && !owed.waits, owed.stopped))
}

/// Whether a role that changes nothing is told to ask again, having heard that its AI is in `heard`: only an AI that is
/// told modes, and once for each mode, or two names for one would go back and forth for ever.
pub(super) fn puts_back(ia: Ia, heard: &str, sent: &mut Option<String>) -> bool {
    if matches!(heard, "default" | "plan") || !se_le_dice_el_modo(ia) || sent.as_deref() == Some(heard) {
        return false;
    }
    *sent = Some(heard.into());
    true
}

/// Whether a role can be kept to its job with that AI. OpenCode asks only when it is opened to.
pub fn guards(role: Role, ia: Ia) -> bool {
    role == Role::Code || ia != Ia::OpenCode || can_guard_opencode()
}

impl Conversacion {
    /// A message that starts with `@role` goes to the role and not to this chat's AI. Without one, the role picked in
    /// the composer is used, or in Auto the message is classified and handed to the matching role. Gives back what is this
    /// chat's own.
    pub(super) fn hands_off(&mut self, recado: Recado, cx: &mut Context<Self>) -> Option<Recado> {
        // A role does not ask roles: nobody sets another going but the person, from their own chat.
        let caller = self.hilo.crew.is_none();
        let skip_auto = std::mem::replace(&mut self.skip_auto_route, false);
        let found = typed::typed(&recado.texto).filter(|_| caller);
        let (role, words) = match found {
            Some((role, words)) => (role, words.to_string()),
            None if caller && !skip_auto && !self.away.is_on() => {
                let Some(role) = route::pick(self.hilo.route, &recado.texto) else { return Some(recado) };
                (role, recado.texto.clone())
            }
            None => return Some(recado),
        };
        let empty = words.is_empty() && role != Role::Review;
        let words = match words.as_str() {
            "" if role == Role::Review => tell::REVIEW_BY_ITSELF.to_string(),
            words => tell::escape(words),
        };
        self.crew.last += 1;
        let card = self.crew.last;
        self.crew.cards.push(Card {
            id: card,
            role,
            profile: Profile::General,
            words: words.clone(),
            chat: None,
            model: String::new(),
            paid: false,
            state: if empty { CardState::Failed } else { CardState::Queued },
            asked: Some(recado.clone()),
        });
        if empty {
            let said = t!("crew.say_what", sign = role.sign()).into_owned();
            self.nueva_pieza(Pieza::Aviso(said), cx);
            cx.emit(AvisoHilo::Crew(CrewNote::GiveBack(card)));
        } else {
            cx.emit(AvisoHilo::Crew(CrewNote::Ask(Box::new(Ask { card, role, words, adjuntos: recado.adjuntos }))));
        }
        cx.notify();
        None
    }

    /// This chat is one of several started with the same message: keep that first one in the chats themselves.
    pub fn skip_auto_route_once(&mut self) {
        self.skip_auto_route = true;
    }

    /// Whether that card is still there: one that waits can be taken away, and then nothing starts.
    pub fn crew_wants(&self, card: u64) -> bool {
        self.crew.cards.iter().any(|one| one.id == card)
    }

    pub fn crew_card(&mut self, card: u64, change: impl FnOnce(&mut Card), cx: &mut Context<Self>) {
        if let Some(card) = self.crew.cards.iter_mut().find(|one| one.id == card) {
            change(card);
            cx.notify();
        }
    }

    /// What a failed handoff was given goes back to the box, if nothing is written there. Or else its card keeps it.
    pub fn crew_gives_back(&mut self, card: u64, window: &mut Window, cx: &mut Context<Self>) {
        let free = self.adjuntos.is_empty() && self.entrada.read(cx).value().is_empty();
        let Some(at) = self.crew.cards.iter().position(|one| one.id == card).filter(|_| free) else { return };
        let Some(asked) = self.crew.cards[at].asked.take() else { return };
        // With no words there was nothing to show on a card.
        if self.crew.cards[at].words.is_empty() {
            self.crew.cards.remove(at);
        }
        self.deja_escrito(asked, window, cx);
    }

    fn crew_again(&mut self, card: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.crew.cards.iter().position(|one| one.id == card) else { return };
        let Some(asked) = self.crew.cards[at].asked.take() else { return };
        let nothing_said = self.crew.cards[at].words.is_empty();
        self.crew.cards.remove(at);
        if nothing_said {
            // Added to what is being written, so that nothing of either is lost.
            self.adjuntos.extend(asked.adjuntos);
            self.entrada.update(cx, |input, cx| input.insert(asked.texto, window, cx));
        } else {
            self.hands_off(asked, cx);
        }
        cx.notify();
    }

    /// A role's turn is over for its engine. If it is halfway all the same, the handoff waits for what is left.
    pub(super) fn crew_turn_ends(&mut self, well: bool, stopped: bool, cx: &mut Context<Self>) {
        self.crew.put_back = None;
        self.crew.owed = None;
        if self.hilo.crew.is_none() {
            return;
        }
        if !self.is_halfway() {
            cx.emit(AvisoHilo::Crew(CrewNote::Turn { well, stopped }));
        } else if self.agentes.en_corto().is_none() {
            // With agents out it goes on by itself, and that turn says how it ends.
            let waits = self.limit.waits() || self.refresh.midway.stopped();
            self.crew.owed = Some(Owed { well, stopped, waits });
        }
    }

    /// Looked at after every change: nothing says by itself that a wait has been cancelled.
    pub(super) fn crew_settles(&mut self, cx: &mut Context<Self>) {
        let Some(owed) = self.crew.owed else { return };
        let halfway = self.is_halfway() || self.away.goes_on() || !self.cola.is_empty();
        if let Some((well, stopped)) = comes_to(owed, halfway) {
            self.crew.owed = None;
            cx.emit(AvisoHilo::Crew(CrewNote::Turn { well, stopped }));
        }
    }

    /// The person writes in a role's chat that was waiting to go on: what was asked of it has not been done.
    pub(super) fn crew_wait_over(&mut self, cx: &mut Context<Self>) {
        if self.crew.owed.is_some_and(|owed| owed.waits) && !self.trabaja() {
            self.crew.owed = None;
            cx.emit(AvisoHilo::Crew(CrewNote::Turn { well: false, stopped: false }));
        }
    }

    /// Nothing of this role's goes on: it is about to lose its limits.
    pub fn crew_stops(&mut self, cx: &mut Context<Self>) {
        if !self.is_halfway() {
            return;
        }
        self.line_waits = true;
        self.para(cx);
        self.limit.no_longer();
        self.refresh.midway.cancel();
        // Closed, not only told to stop: it could ask for one thing more before it heard.
        let working = self.trabaja();
        self.suelta_el_motor();
        if working {
            self.acaba(None, true, cx);
        }
        cx.notify();
    }

    /// A role has ended well: what it answered waits for the person's next message. Nothing is sent now.
    pub fn crew_brings(&mut self, result: String, cx: &mut Context<Self>) {
        self.hilo.crew_results.push(result);
        cx.emit(AvisoHilo::Cambia);
    }

    /// The person writes: what is over leaves the screen, and what waits goes with what they wrote.
    pub(super) fn crew_person_writes(&mut self) {
        self.nota.crew_goes = true;
        self.crew.cards.retain(|card| {
            let holds = card.state.failed() && card.asked.is_some();
            !card.state.over() || holds || matches!(card.state, CardState::Done { changed: true, .. })
        });
    }

    /// Before a role's chat is given work: its model, its mode, and in front of the message its job or what has changed
    /// of it. Nothing it was opened with is touched.
    /// The folder its caller is locked to holds for it too.
    pub fn crew_readies(&mut self, gusto: &Gusto, mode: &str, profile: Profile, lock: Option<String>, cx: &mut Context<Self>) {
        let Some(mut hang) = self.hilo.crew.clone() else { return };
        self.hilo.lock = lock.or(self.hilo.lock.take());
        if (&self.hilo.modelo, &self.hilo.esfuerzo, &self.hilo.clave_de) != (&gusto.modelo, &gusto.esfuerzo, &gusto.clave_de) {
            self.pon_modelo(gusto, cx);
        }
        let mode = modo_para(self.hilo.ia, mode);
        if self.hilo.modo != mode {
            self.pon_modo(mode, cx);
        }
        let fresh = self.hilo.mensajes == 0 || super::cleared(&self.charla.piezas);
        let told = (hang.job_told && !fresh).then_some(hang.told);
        // One whose first turn never ended still has its job waiting.
        let waits = self.hilo.mudado.as_deref().is_some_and(|note| note.contains("<kiri_role "));
        let ported = port::of(&self.hilo.proyecto).is_some();
        let same_config = hang.config_told && hang.told_model == gusto.modelo && hang.told_effort == gusto.esfuerzo;
        let block = if told.is_some() && told != Some(profile) {
            Some(tell::update_block(hang.role, profile, ported))
        } else if told.is_some() && !same_config && !waits {
            Some(tell::config_block(hang.role, profile, ported, gusto.modelo.as_deref(), gusto.esfuerzo.as_deref()))
        } else {
            tell::briefing(hang.role, profile, ported, told, waits)
        };
        (hang.told, hang.job_told) = (profile, true);
        (hang.config_told, hang.told_model, hang.told_effort) = (true, gusto.modelo.clone(), gusto.esfuerzo.clone());
        self.hilo.crew = Some(hang);
        self.hilo.mudado = super::volver::juntas([self.hilo.mudado.take(), block]);
        cx.emit(AvisoHilo::Cambia);
    }

    /// The work, as the message of a role's chat. Returns whether it is under way or in line.
    pub fn crew_takes(&mut self, ask: &Ask, cx: &mut Context<Self>) -> bool {
        self.crew_readies_to_take(cx);
        self.encarga(Recado { texto: ask.words.clone(), adjuntos: ask.adjuntos.clone() }, cx);
        self.trabaja() || !self.cola.is_empty() || self.held
    }

    fn crew_readies_to_take(&mut self, cx: &mut Context<Self>) {
        self.the_person_is_here(cx);
        self.limit.person_writes();
    }

    /// The model this chat goes with, as it reads.
    pub fn crew_model(&self, cx: &App) -> String {
        self.uso().nombre(&self.sabe(cx)).unwrap_or_else(|| self.hilo.ia.nombre().to_string())
    }

    /// The role of this chat, when it is kept from changing files.
    pub(super) fn crew_reads_only(&self) -> bool {
        self.hilo.crew.as_ref().is_some_and(|hang| hang.role != Role::Code)
    }

    /// The limits of its role, before anyone else is asked. What is left is the person's to answer, never answered here
    /// with a yes. Nothing of a read-only role can be allowed for good.
    pub(super) fn crew_guards(&mut self, mut permiso: Permiso, cx: &mut Context<Self>) -> Option<Permiso> {
        let Some(hang) = self.hilo.crew.clone() else { return Some(permiso) };
        let port = port::of(&self.hilo.proyecto);
        let docker_host = cx.try_global::<DecepticonDockerHost>().is_some_and(|flag| flag.0);
        if let Some(no) = guard::judge_with_docker(hang.role, hang.told, port, docker_host, &permiso.herramienta, &permiso.entrada) {
            let what = herramienta::describe(&permiso.herramienta, &permiso.entrada);
            let said = t!("crew.said_no", what = format!("{} {}", what.verbo, what.objeto), why = t!(no.key())).into_owned();
            self.responde(permiso, Respuesta::Refused(no.sentence(hang.role)), cx);
            self.nueva_pieza(Pieza::Aviso(said), cx);
            return None;
        }
        if hang.role != Role::Code {
            permiso.opciones.retain(|option| option.clase != ClaseOpcion::PermitirSiempre);
        }
        Some(permiso)
    }

    /// The last answer of the turn that has just ended, and the files its steps changed.
    pub fn crew_answer(&self) -> (String, Vec<String>) {
        let from = self.charla.piezas.iter().rposition(|piece| matches!(piece, Pieza::Persona { .. })).map_or(0, |at| at + 1);
        let turn = &self.charla.piezas[from..];
        let answer = turn.iter().rev().find_map(|piece| match piece {
            Pieza::Respuesta { texto, .. } if !texto.trim().is_empty() => Some(texto.clone()),
            _ => None,
        });
        let mut touched: Vec<String> = vec![];
        for piece in turn {
            let Pieza::Paso(step) = piece else { continue };
            let edits = herramienta::describe(&step.nombre, &step.entrada).clase == Clase::Edicion;
            if !edits || step.resultado.as_ref().is_none_or(|end| end.error) {
                continue;
            }
            for change in herramienta::cambios(&step.nombre, &step.entrada) {
                let path = ruta_corta(&change.ruta, &self.hilo.proyecto);
                if !path.is_empty() && !touched.contains(&path) {
                    touched.push(path);
                }
            }
        }
        (answer.unwrap_or_default(), touched)
    }

    /// Opens what takes back the last turn: the person still has to say yes there.
    pub fn crew_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.charla.piezas.iter().rposition(|piece| matches!(piece, Pieza::Persona { .. }));
        if let Some(ix) = last {
            self.quiere_volver(ix, false, window, cx);
        }
    }

    /// One line for each thing handed to a role, above the box.
    pub(super) fn crew_cards(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.crew.cards.is_empty() {
            return None;
        }
        let t = cx.t();
        let mut rows = div().v_flex().gap(px(6.)).w_full().max_w(ANCHO).mx_auto().mb(px(8.));
        for card in &self.crew.cards {
            let (state, word) = match &card.state {
                CardState::Queued => (Estado::Quieta, t!("crew.queued")),
                CardState::Working => (Estado::Trabaja, t!("crew.working")),
                CardState::Waits => (Estado::Espera, t!("crew.waits")),
                CardState::Done { changed: false, .. } => (Estado::Lista, t!("crew.done")),
                CardState::Done { changed: true, .. } => (Estado::Fallo, t!("crew.changed_files")),
                CardState::Failed => (Estado::Fallo, t!("crew.failed")),
                CardState::Stopped => (Estado::Quieta, t!("crew.stopped")),
                CardState::Closed => (Estado::Quieta, t!("crew.closed")),
                CardState::Unguarded => (Estado::Fallo, t!("crew.failed")),
            };
            let color = match &card.state {
                CardState::Working => t.live(),
                CardState::Done { changed: false, .. } => t.good(),
                _ => state.color(&t),
            };
            let mut name = card.role.sign();
            if card.role == Role::Review && card.profile != Profile::General {
                name = format!("{name} · {}", t!(format!("crew.profile.{}", card.profile.name())));
            }
            let paid = card.paid.then(|| t!("crew.paid"));
            let (id, chat) = (card.id, card.chat);
            let open = chat.map(|chat| {
                Button::new(("crew-open", id)).ghost().xsmall().label(t!("crew.open")).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(AvisoHilo::Crew(CrewNote::Open(chat)));
                }))
            });
            let undo = chat.filter(|_| matches!(card.state, CardState::Done { changed: true, .. })).map(|chat| {
                Button::new(("crew-undo", id)).ghost().xsmall().label(t!("crew.undo")).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(AvisoHilo::Crew(CrewNote::Undo(chat)));
                }))
            });
            let close = (card.state.over() || card.state == CardState::Queued).then(|| {
                Button::new(("crew-hide", id))
                    .ghost()
                    .xsmall()
                    .label("×")
                    .accessibility_label(t!("crew.hide"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.crew.cards.retain(|card| card.id != id);
                        cx.notify();
                    }))
            });
            let again = (card.state.failed() && card.asked.is_some()).then(|| {
                Button::new(("crew-again", id))
                    .ghost()
                    .xsmall()
                    .label(t!("crew.again"))
                    .on_click(cx.listener(move |this, _, window, cx| this.crew_again(id, window, cx)))
            });
            let why = (card.state == CardState::Unguarded).then(|| t!("crew.unguarded"));
            // It only starts with this chat at rest, so a turn here now is one the person has started since.
            let writing = card.role == Role::Code && matches!(card.state, CardState::Working | CardState::Waits);
            let writing = (writing && self.trabaja()).then(|| t!("crew.writing", sign = card.role.sign()));
            let (summary, touched) = match &card.state {
                CardState::Done { summary, touched, .. } => (Some(summary.clone()), touched.join(", ")),
                _ => (None, String::new()),
            };
            let head = div()
                .h_flex()
                .gap_2()
                .child(glifo(state, color, cx))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(div().flex_none().text_color(t.ink_muted()).child(card.model.clone()))
                .children(paid.map(|paid| div().flex_none().text_color(t.waits()).child(paid)))
                .child(div().flex_1().min_w_0().truncate().text_color(t.ink_muted()).child(card.words.clone()))
                .child(div().flex_none().text_color(color).child(word))
                .children(open)
                .children(undo)
                .children(again)
                .children(close);
            rows = rows.child(
                div()
                    .v_flex()
                    .gap(px(4.))
                    .px(px(12.))
                    .py(px(7.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if card.state == CardState::Waits { t.waits() } else { t.line() })
                    .bg(t.card())
                    .text_sm()
                    .child(head)
                    .children(why.map(|why| div().text_color(t.ink_soft()).child(why)))
                    .children(writing.map(|writing| div().text_color(t.waits()).child(writing)))
                    .when_some(summary, |card, summary| {
                        // Said on one line of a card, without the marks of its formatting.
                        let plain = tell::summary(&summary).replace("**", "").replace('`', "");
                        card.child(div().max_h(px(66.)).overflow_hidden().text_color(t.ink_soft()).child(plain))
                    })
                    .when(!touched.is_empty(), |card| {
                        card.child(div().truncate().text_xs().text_color(t.ink_muted()).child(touched))
                    }),
            );
        }
        Some(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::{Owed, comes_to, puts_back};
    use crate::ias::Ia;

    #[test]
    fn a_role_is_told_to_ask_again_once_and_never_where_modes_have_other_names() {
        let mut sent = None;
        assert!(!puts_back(Ia::OpenCode, "build", &mut sent));
        assert!(!puts_back(Ia::Claude, "default", &mut sent));
        assert!(puts_back(Ia::Claude, "acceptEdits", &mut sent));
        assert!(!puts_back(Ia::Claude, "acceptEdits", &mut sent));
    }

    #[test]
    fn a_wait_that_ends_with_nothing_going_on_is_a_failure() {
        let waited = Owed { well: true, stopped: false, waits: true };
        assert_eq!(comes_to(waited, true), None);
        assert_eq!(comes_to(waited, false), Some((false, false)));
        assert_eq!(comes_to(Owed { waits: false, ..waited }, false), Some((true, false)));
    }
}
