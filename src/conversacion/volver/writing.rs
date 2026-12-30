//! "Go back with a note" on the screen: before anything goes back, a process beside the chat is asked what the attempt
//! left learned. While it writes nothing has changed, and whatever happens to the chat meanwhile drops it, which closes
//! that process. What it is asked and what is kept of it is in `crate::volver::learned`.

use std::time::Instant;

use gpui_kit::*;
use rust_i18n::t;

use super::super::{Conversacion, Opens};
use super::plan::{self, Plan, piensa};
use super::{RECIEN, Volver};
use crate::charla::Pieza;
use crate::ias::{Ia, Instaladas};
use crate::motor::Orden;
use crate::motor::herramienta::{primera_linea, recorta};
use crate::volver::learned::{self, Failed};

/// The card stays as it was while the note is written.
pub struct Writing {
    plan: Plan,
    since: Instant,
    /// Holds the process that writes it: dropped, that one is closed.
    task: Task<()>,
}

impl Writing {
    pub(super) fn plan_mut(&mut self) -> &mut Plan {
        &mut self.plan
    }
}

impl Conversacion {
    /// "Go back with a note". Written once, it is not asked for again: it goes on with the one there is.
    pub(super) fn goes_back_with_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Volver::Ensena(shown) = &self.volver else { return };
        if !learned::offered(&self.hilo, &shown.sesion) || self.la_tiene_otro(cx) {
            return;
        }
        let Some(mut plan) = self.takes_the_plan(cx) else { return };
        if plan.learned.is_some() {
            let what = plan.primary();
            return self.goes(plan, what, window, cx);
        }
        plan.says = None;
        let (motor, events) = match self.builds_engine(Opens::Aside, cx) {
            Some(Ok(opened)) => opened,
            Some(Err(why)) => {
                let why = self.dicho_ya(why);
                return self.shows_again(plan, t!("back.note_failed", why = why).into_owned(), true, cx);
            }
            None => return self.shows_again(plan, t!("chat.not_installed").into_owned(), true, cx),
        };
        let request = learned::request(&plan.texto, plan.cuantos_vuelven() > 0);
        motor.dice(Orden::Mensaje { texto: request, imagenes: vec![] });
        self.el_teclado_al_cuadro(window, cx);
        let agents = self.sabe(cx).agentes.clone();
        let timer = cx.background_executor().timer(learned::WAITS);
        let task = cx.spawn_in(window, async move |this, cx| {
            let late = async {
                timer.await;
            };
            let answer = learned::answer(&events, late, &agents).await;
            // It has said what it had to: it is closed before anything goes back.
            drop(motor);
            let Ok(Some(looks)) = this.update(cx, |this, cx| this.note_written(answer, cx)) else { return };
            let now = looks.await;
            this.update_in(cx, |this, window, cx| this.goes_on_if_unchanged(now, window, cx)).ok();
        });
        self.volver = Volver::Writes(Box::new(Writing { plan, since: Instant::now(), task }));
        cx.notify();
    }

    /// The note is there, or why not. With it, what would go back is looked at again, the way it was made: meanwhile the
    /// world can have changed. Nothing to look at is the end of it.
    fn note_written(&mut self, answer: Result<String, Failed>, cx: &mut Context<Self>) -> Option<Task<Result<Plan, String>>> {
        let Volver::Writes(writing) = &mut self.volver else { return None };
        let why = match answer {
            Ok(note) => {
                writing.plan.learned = Some(note);
                let (numero, text) = (writing.plan.numero.clone(), writing.plan.texto.clone());
                let message = self.charla.piezas.iter().position(
                    |piece| matches!(piece, Pieza::Persona { numero: Some(other), .. } if *other == numero),
                );
                let Some(ix) = message else {
                    self.stops_with(t!("back.message_left").into_owned(), cx);
                    return None;
                };
                let after = self.charla.piezas[ix..].iter();
                let gone = after.filter(|piece| matches!(piece, Pieza::Persona { .. })).count();
                let Some(claude) = Instaladas::de(Ia::Claude, cx) else {
                    self.stops_with(t!("chat.not_installed").into_owned(), cx);
                    return None;
                };
                let chat = self.hilo.clone();
                return Some(cx.background_spawn(async move { piensa(&chat, &numero, text, gone, claude.programa) }));
            }
            Err(Failed::Said(why)) => recorta(&primera_linea(&self.dicho_ya(why)), 200),
            Err(Failed::Closed) => t!("back.note_closed").into_owned(),
            Err(Failed::Late) => t!("back.note_late").into_owned(),
            Err(Failed::Empty) => t!("back.note_empty").into_owned(),
        };
        let plan = self.drops_the_writing()?;
        self.shows_again(plan, t!("back.note_failed", why = why).into_owned(), true, cx);
        None
    }

    /// Goes on by itself only if it would do what the card showed. If not, the card says so, with the note kept.
    fn goes_on_if_unchanged(&mut self, now: Result<Plan, String>, window: &mut Window, cx: &mut Context<Self>) {
        let now = match now {
            Ok(now) => now,
            // The message is not in what Claude keeps any more.
            Err(why) => return self.stops_with(why, cx),
        };
        let Some(plan) = self.drops_the_writing() else { return };
        if !plan.still_as_shown(&now) {
            let now = Plan { learned: plan.learned, foco: plan.foco, ..now };
            self.shows_again(now, t!("back.files_moved").into_owned(), false, cx);
            return self.looks_for_commands(cx);
        }
        if self.ocupada() || self.de_mudanza || self.waits_for_files(cx) || self.la_tiene_otro(cx) {
            return self.shows_again(plan, t!("back.busy").into_owned(), false, cx);
        }
        let what = plan.primary();
        self.goes(plan, what, window, cx);
    }

    /// "Go back without it": as if the main button had been pressed.
    pub(super) fn goes_back_without_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = matches!(&self.volver, Volver::Writes(writing) if writing.since.elapsed() >= RECIEN);
        if !read || self.ocupada() || self.de_mudanza || self.waits_for_files(cx) {
            return;
        }
        let Some(plan) = self.drops_the_writing() else { return };
        let what = plan.primary();
        self.volver = Volver::Ensena(Box::new(plan));
        self.vuelve(what, window, cx);
    }

    /// Takes the plan out of the writing. The task may be the one that is running: it is let finish, not cut.
    fn drops_the_writing(&mut self) -> Option<Plan> {
        match std::mem::take(&mut self.volver) {
            Volver::Writes(writing) => {
                writing.task.detach();
                Some(writing.plan)
            }
            other => {
                self.volver = other;
                None
            }
        }
    }

    /// The card again, with a line on why.
    fn shows_again(&mut self, plan: Plan, says: String, wrong: bool, cx: &mut Context<Self>) {
        let plan = Plan { says: Some((says, wrong)), desde: Some(Instant::now()), ..plan };
        self.volver = Volver::Ensena(Box::new(plan));
        cx.notify();
    }

    fn stops_with(&mut self, why: String, cx: &mut Context<Self>) {
        drop(self.drops_the_writing());
        self.falla_al_volver(why, cx);
    }

    /// Something is happening to the chat: the note that was being written is given up, and nothing has changed.
    pub fn stops_writing(&mut self, cx: &mut Context<Self>) {
        if matches!(self.volver, Volver::Writes(_)) {
            self.volver = Volver::Nada;
            cx.notify();
        }
    }
}

/// The message as it goes back into the box, with what was learned under it if there is a note.
pub(super) fn for_the_box(plan: &plan::Plan) -> String {
    match &plan.learned {
        Some(note) => learned::with_note(&plan.texto, &t!("back.learned"), note),
        None => plan.texto.clone(),
    }
}
