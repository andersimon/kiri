//! The handoffs of the agent crew: each role has one chat per chat that asks it, made at the first one and used again. Here
//! that chat is found or made, given its work off the table, and what it answered is taken back to whoever asked.

use std::path::Path;
use std::time::Duration;

use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::cambios::Turnos;
use crate::conversacion::{Ask, CardState, Conversacion, CrewNote, guards};
use crate::crew::{Hang, Profile, Role, tell};
use crate::guardado::Gusto;
use crate::hilo::Estado;
use crate::ias::Instaladas;

/// A handoff under way, by the number of the role's chat.
pub(super) struct Pending {
    caller: u64,
    card: u64,
    role: Role,
    profile: Profile,
}

/// How often, and how many times, something not yet there is looked for.
const LOOKS: Duration = Duration::from_millis(200);
const TIMES: u32 = 300;

impl Taller {
    fn chat(&self, id: u64) -> Option<Entity<Conversacion>> {
        match self.vivos.get(&id) {
            Some(Vivo::Charla(chat)) => Some(chat.clone()),
            _ => None,
        }
    }

    pub(super) fn crew_note(&mut self, id: u64, note: &CrewNote, window: &mut Window, cx: &mut Context<Self>) {
        match note {
            CrewNote::Ask(ask) => {
                self.crew_waiting.push((id, (**ask).clone()));
                self.crew_next(window, cx);
            }
            CrewNote::Turn { well, stopped } => self.crew_turn(id, *well, *stopped, window, cx),
            CrewNote::GiveBack(card) => self.crew_gives_back(id, *card, window, cx),
            CrewNote::Open(chat) => self.abre_hilo(*chat, true, window, cx),
            CrewNote::Undo(chat) => {
                self.abre_hilo(*chat, true, window, cx);
                if let Some(chat) = self.chat(*chat) {
                    chat.update(cx, |chat, cx| chat.crew_undo(window, cx));
                }
            }
        }
    }

    /// Starts what can start. `@code` waits for the turn of whoever asked to end: two would be writing in one folder. A
    /// role already at work finishes that first.
    pub(super) fn crew_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = 0;
        while let Some((caller, ask)) = self.crew_waiting.get(at) {
            let halfway = |id: u64| self.chat(id).is_some_and(|chat| chat.read(cx).is_halfway());
            let at_work = ask.role == Role::Code && halfway(*caller);
            // Its chat may be at work on something the person asked of it by hand.
            let hung = |hang: &Hang| hang.of == *caller && hang.role == ask.role;
            let busy = self.crew_pending.values().any(|one| one.caller == *caller && one.role == ask.role)
                || self.memoria.hilos.iter().any(|hilo| hilo.crew.as_ref().is_some_and(hung) && halfway(hilo.id));
            if at_work || busy {
                at += 1;
                continue;
            }
            let (caller, ask) = self.crew_waiting.remove(at);
            self.crew_start(caller, ask, window, cx);
        }
    }

    fn crew_card_is(&self, caller: u64, card: u64, state: CardState, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat(caller) {
            chat.update(cx, |chat, cx| chat.crew_card(card, |card| card.state = state, cx));
        }
    }

    /// The role's chat is no longer this caller's: it stays as an ordinary chat.
    fn crew_unhangs(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(hilo) = self.guardado_mut(id) {
            hilo.crew = None;
        }
        if let Some(chat) = self.chat(id) {
            chat.update(cx, |chat, _| chat.hilo.crew = None);
        }
    }

    fn crew_start(&mut self, caller: u64, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.guardado(caller).cloned() else { return };
        let (role, card) = (ask.role, ask.card);
        if self.chat(caller).is_some_and(|chat| !chat.read(cx).crew_wants(card)) {
            return;
        }
        let own = Gusto {
            ia: asking.ia,
            modelo: asking.modelo.clone(),
            esfuerzo: asking.esfuerzo.clone(),
            clave_de: asking.clave_de.clone(),
        };
        let gusto = self.memoria.crew.gusto(role, own);
        let profile = self.memoria.crew.profile_of(role);
        if !guards(role, gusto.ia) {
            self.crew_card_is(caller, card, CardState::Unguarded, cx);
            return self.crew_gives_back(caller, card, window, cx);
        }
        let mode = if role == Role::Code { asking.modo.clone() } else { "default".to_string() };
        let had = self.memoria.hilos.iter().find(|hilo| hilo.crew.as_ref().is_some_and(|hang| hang.of == caller && hang.role == role));
        let had = had.map(|hilo| (hilo.id, hilo.ia == gusto.ia && hilo.proyecto == asking.proyecto));
        let id = match had {
            Some((id, true)) => id,
            other => {
                // Another AI, or another folder: another chat for the role.
                if let Some((old, _)) = other {
                    self.crew_unhangs(old, cx);
                }
                let id = self.apunta(gusto.clone(), asking.proyecto.clone(), mode.clone());
                if let Some(hilo) = self.guardado_mut(id) {
                    hilo.crew = Some(Hang {
                        of: caller,
                        role,
                        told: profile,
                        job_told: false,
                        config_told: false,
                        told_model: None,
                        told_effort: None,
                    });
                    (hilo.titulo, hilo.titulo_a_mano) = (role.sign(), true);
                }
                id
            }
        };
        self.crew_pending.insert(id, Pending { caller, card, role, profile });
        self.guarda(cx);
        if !gusto.ia.conversa() || !self.despierta(id, window, cx) {
            return self.crew_fails(id, window, cx);
        }
        let paid = gusto.clave_de.is_some();
        let lock = asking.lock.clone();
        let Some(chat) = self.chat(id) else { return };
        let model = chat.read(cx).crew_model(cx);
        if let Some(asking) = self.chat(caller) {
            asking.update(cx, |asking, cx| {
                asking.crew_card(card, |card| {
                    (card.chat, card.profile, card.model, card.paid) = (Some(id), profile, model, paid);
                    card.state = CardState::Working;
                }, cx);
            });
        }
        cx.spawn_in(window, async move |this, cx| {
            // Which AIs are on this computer is looked at apart, and so is what was said in the chat.
            for _ in 0..TIMES {
                let ready = chat.update(cx, |chat, cx| Instaladas::se_sabe(cx) && chat.is_ready_after_restart(cx));
                if ready {
                    break;
                }
                cx.background_executor().timer(LOOKS).await;
            }
            this.update_in(cx, |this, window, cx| {
                // Closed while it was getting ready.
                if !this.crew_pending.contains_key(&id) {
                    return;
                }
                let going = chat.update(cx, |chat, cx| {
                    chat.crew_readies(&gusto, &mode, profile, lock, cx);
                    chat.crew_takes(&ask, cx)
                });
                if !going {
                    this.crew_fails(id, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn crew_gives_back(&mut self, caller: u64, card: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat(caller) {
            chat.update(cx, |chat, cx| chat.crew_gives_back(card, window, cx));
        }
    }

    fn crew_fails(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(one) = self.crew_pending.remove(&id) else { return };
        self.crew_card_is(one.caller, one.card, CardState::Failed, cx);
        self.crew_gives_back(one.caller, one.card, window, cx);
        self.crew_next(window, cx);
    }

    /// A chat has passed from one state to another: a role's shows on its caller's card, and a caller that has finished its
    /// turn lets `@code` start.
    pub(super) fn crew_hears(&mut self, id: u64, estado: Estado, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(one) = self.crew_pending.get(&id) {
            let state = match estado {
                Estado::Espera => Some(CardState::Waits),
                Estado::Trabaja => Some(CardState::Working),
                _ => None,
            };
            if let Some(state) = state {
                self.crew_card_is(one.caller, one.card, state, cx);
            }
        }
        if !self.crew_waiting.is_empty() {
            self.crew_next(window, cx);
        }
    }

    fn crew_turn(&mut self, id: u64, well: bool, stopped: bool, window: &mut Window, cx: &mut Context<Self>) {
        // With nothing pending, the person wrote in the role's chat themselves.
        // Its turn was the person's: what waited for this chat to be free can start.
        let Some(one) = self.crew_pending.remove(&id) else { return self.crew_next(window, cx) };
        let Some(chat) = self.chat(id) else { return };
        if !well {
            let state = if stopped { CardState::Stopped } else { CardState::Failed };
            self.crew_card_is(one.caller, one.card, state, cx);
            if !stopped {
                self.crew_gives_back(one.caller, one.card, window, cx);
            }
            return self.crew_next(window, cx);
        }
        // With whoever asked at work too, what changed without a step of the role's saying so may be theirs.
        let alone = !self.chat(one.caller).is_some_and(|caller| caller.read(cx).trabaja());
        cx.spawn_in(window, async move |this, cx| {
            let mut changed = vec![];
            for _ in 0..50 {
                let Ok(turn) = this.read_with(cx, |_, cx| Turnos::del(id, cx).cloned()) else { return };
                let Some(turn) = turn else { break };
                if turn.listo {
                    changed = cx.background_spawn(async move { turn.changed(alone) }).await;
                    break;
                }
                cx.background_executor().timer(LOOKS).await;
            }
            this.update_in(cx, |this, window, cx| {
                let (answer, mut touched) = chat.read(cx).crew_answer();
                changed.retain(|path| !touched.iter().any(|one| Path::new(one) == Path::new(path)));
                touched.extend(changed);
                if let Some(caller) = this.chat(one.caller) {
                    let result = tell::result_block(one.role, one.profile, &touched, &answer);
                    let done = CardState::Done {
                        summary: if answer.is_empty() { t!("crew.no_answer").into_owned() } else { answer },
                        changed: one.role != Role::Code && !touched.is_empty(),
                        touched,
                    };
                    caller.update(cx, |caller, cx| {
                        caller.crew_brings(result, cx);
                        caller.crew_card(one.card, |card| card.state = done, cx);
                    });
                }
                this.crew_next(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A chat is closed for good. A role's says so on its card, and nothing goes to the caller; a caller's roles stay as
    /// ordinary chats.
    pub(super) fn crew_forgets(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(one) = self.crew_pending.remove(&id) {
            self.crew_card_is(one.caller, one.card, CardState::Closed, cx);
        }
        self.crew_waiting.retain(|(caller, _)| *caller != id);
        self.crew_pending.retain(|_, one| one.caller != id);
        let hung = self.memoria.hilos.iter().filter(|hilo| hilo.crew.as_ref().is_some_and(|hang| hang.of == id));
        for role in hung.map(|hilo| hilo.id).collect::<Vec<_>>() {
            // Its limits are about to come off: nothing of it goes on without them.
            if let Some(chat) = self.chat(role) {
                chat.update(cx, |chat, cx| chat.crew_stops(cx));
            }
            self.crew_unhangs(role, cx);
        }
    }
}
