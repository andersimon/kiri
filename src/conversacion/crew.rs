//! The crew as a chat sees it. In the chat that asks: the handoff, the card of each, and the results waiting to go with the
//! person's next message. In a role's chat: its job in front of its first message, and its limits when it asks for a
//! permission.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::piezas::ANCHO;
use super::redactar::modo_para;
use super::{AvisoHilo, Conversacion, Recado};
use crate::charla::Pieza;
use crate::copias::port;
use crate::crew::{Profile, Role, guard, tell, typed};
use crate::guardado::Gusto;
use crate::hilo::{Estado, glifo};
use crate::motor::herramienta::{self, Clase};
use crate::motor::{ClaseOpcion, Permiso, Respuesta};
use crate::piezas::ruta_corta;
use crate::tema::ConTintes as _;

/// What a chat tells kiri about its crew.
pub enum CrewNote {
    /// The person has handed work to a role.
    Ask(Box<Ask>),
    /// A role's turn is over, and whether it ended well.
    Turn { well: bool, stopped: bool },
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
}

impl CardState {
    fn over(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Failed | Self::Stopped | Self::Closed)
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
}

#[derive(Default)]
pub struct Cards {
    cards: Vec<Card>,
    last: u64,
}

impl Conversacion {
    /// A message that starts with `@role` goes to the role and not to this chat's AI. Gives back what is this chat's.
    pub(super) fn hands_off(&mut self, recado: Recado, cx: &mut Context<Self>) -> Option<Recado> {
        // A role does not ask roles: nobody sets another going but the person, from their own chat.
        let found = typed::typed(&recado.texto).filter(|_| self.hilo.crew.is_none());
        let Some((role, words)) = found else { return Some(recado) };
        let words = match words {
            "" if role == Role::Review => tell::REVIEW_BY_ITSELF.to_string(),
            "" => {
                let said = t!("crew.say_what", sign = role.sign()).into_owned();
                self.nueva_pieza(Pieza::Aviso(said), cx);
                return None;
            }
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
            state: CardState::Queued,
        });
        cx.emit(AvisoHilo::Crew(CrewNote::Ask(Box::new(Ask { card, role, words, adjuntos: recado.adjuntos }))));
        cx.notify();
        None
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

    /// A role has ended well: what it answered waits for the person's next message. Nothing is sent now.
    pub fn crew_brings(&mut self, result: String, cx: &mut Context<Self>) {
        self.hilo.crew_results.push(result);
        cx.emit(AvisoHilo::Cambia);
    }

    /// The person writes: what is over leaves the screen, and what waits goes with what they wrote.
    pub(super) fn crew_person_writes(&mut self) {
        self.nota.crew_goes = true;
        self.crew.cards.retain(|card| !card.state.over() || matches!(card.state, CardState::Done { changed: true, .. }));
    }

    /// Before a role's chat is given work: its model, its mode, and in front of the message its job or what has changed
    /// of it. Nothing it was opened with is touched.
    /// The folder its caller is locked to holds for it too.
    pub fn crew_readies(&mut self, gusto: &Gusto, mode: &str, profile: Profile, lock: Option<String>, cx: &mut Context<Self>) {
        let Some(mut hang) = self.hilo.crew else { return };
        self.hilo.lock = lock.or(self.hilo.lock.take());
        if (&self.hilo.modelo, &self.hilo.esfuerzo, &self.hilo.clave_de) != (&gusto.modelo, &gusto.esfuerzo, &gusto.clave_de) {
            self.pon_modelo(gusto, cx);
        }
        let mode = modo_para(self.hilo.ia, mode);
        if self.hilo.modo != mode {
            self.pon_modo(mode, cx);
        }
        let fresh = self.hilo.mensajes == 0 || super::cleared(&self.charla.piezas);
        let block = if fresh {
            // One whose first turn never ended still has its job waiting.
            let waits = self.hilo.mudado.as_deref().is_some_and(|note| note.contains("<kiri_role "));
            (!waits).then(|| tell::role_block(hang.role, profile))
        } else {
            (hang.told != profile).then(|| tell::update_block(hang.role, profile))
        };
        hang.told = profile;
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
        self.hilo.crew.is_some_and(|hang| hang.role != Role::Code)
    }

    /// The limits of its role, before anyone else is asked. What is left is the person's to answer, never answered here
    /// with a yes. Nothing of a read-only role can be allowed for good.
    pub(super) fn crew_guards(&mut self, mut permiso: Permiso, cx: &mut Context<Self>) -> Option<Permiso> {
        let Some(hang) = self.hilo.crew else { return Some(permiso) };
        let port = port::of(&self.hilo.proyecto);
        if let Some(no) = guard::judge(hang.role, hang.told, port, &permiso.herramienta, &permiso.entrada) {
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
