//! The files `/away` keeps before it starts, on the screen: taking them, what is written meanwhile, and the line that
//! offers to go back to them. What is kept, and the rule of the wait, are in `handoff/away_files.rs`; going back, in
//! `conversacion/back.rs`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{AvisoHilo, Conversacion, FAST, Recado, Volver};
use crate::conversacion::piezas::ANCHO;
use crate::conversacion::redactar::sin_mandar;
use crate::conversacion::replace_box;
use crate::guardado;
use crate::handoff::away_files::{self, FirstCopy, Taken};
use crate::handoff::folded;
use crate::handoff::named::{doubted_in, left_out_in, named_in};
use crate::hilo::Estado;
use crate::piezas::{ahora, boton, nombre_de};
use crate::sistema::de_aqui;
use crate::taller::enumera;
use crate::tema::ConTintes as _;

/// What waits for the files to be taken.
pub(super) struct Held {
    pub(super) message: Recado,
    /// It was to stop what the AI is doing.
    now: bool,
    /// It was first in line, and not just written.
    in_line: bool,
}

/// Set as it is let go of, with `/away` turned off or the chat closed: the git that is keeping its files ends, and
/// nothing waits for that.
pub(super) struct CutsGit(Arc<AtomicBool>);

impl Drop for CutsGit {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Conversacion {
    /// Takes the files of the run that is on, if it has a goal and they are not taken yet. What is sent meanwhile waits.
    /// With `again`, as when it goes on after being cut off, they are taken once more, and the way back to before it
    /// started stays.
    pub(in crate::conversacion) fn away_keeps_files(&mut self, again: bool, cx: &mut Context<Self>) {
        let halfway = self.is_halfway();
        // Also those the goal names: it may change them as it does the project.
        let named = self.away.goal().map(named_in).unwrap_or_default();
        let folders: Vec<_> = std::iter::once(self.hilo.proyecto.clone()).chain(named).collect();
        // And those of the repository it may change, each on its own: one that cannot be saved only closes itself.
        let mut others = self.away.scope().to_keep(&self.hilo.proyecto);
        let written = |folder: &PathBuf| folded(&folder.to_string_lossy());
        others.retain(|one| !folders.iter().any(|folder| written(folder) == written(one)));
        let thread = self.hilo.id;
        let Some(on) = &mut self.away.on else { return };
        if again && !on.copy.is_taking() {
            on.copy = FirstCopy::Not;
        }
        if on.away.goal().is_none() || !on.copy.begins() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cuts = CutsGit(stop.clone());
        let takes = cx.background_spawn(async move {
            // A script that drives the window can make the wait long enough to write or to stop during it.
            let slow = std::env::var("LUP_SLOW_COPY").ok().filter(|_| FAST).and_then(|time| time.parse().ok());
            slow.inspect(|time| std::thread::sleep(Duration::from_millis(*time)));
            away_files::take_with(&folders, &others, thread, away_files::BUDGET, Some(&stop))
        });
        let waits = cx.spawn(async move |this, cx| {
            let taken = takes.await;
            this.update(cx, |this, cx| this.away_has_taken(taken, again, halfway, cx)).ok();
        });
        on.taking = Some((cuts, waits));
        self.notes_where_it_stands(cx);
        cx.notify();
    }

    /// Before anything goes to its AI: given back, it goes now; if not, it waits for the files to be taken. `ya`: it
    /// was to stop what it is doing. `first`: it was ahead of what already waits.
    pub(in crate::conversacion) fn waits_for_the_copy(
        &mut self,
        recado: Recado,
        ya: bool,
        first: bool,
        cx: &mut Context<Self>,
    ) -> Option<Recado> {
        self.away_keeps_files(false, cx);
        let Some(on) = &mut self.away.on else { return Some(recado) };
        let through = on.copy.lets_through(Held { message: recado, now: ya, in_line: first }, first);
        if through.is_none() {
            // Saved with the chat, as what is written and not sent.
            cx.emit(AvisoHilo::Cambia);
            cx.notify();
        }
        through.map(|held| held.message)
    }

    /// The files are taken, or could not be.
    fn away_has_taken(&mut self, taken: anyhow::Result<Taken>, again: bool, halfway: bool, cx: &mut Context<Self>) {
        if !self.away.is_taking() {
            return;
        }
        // A key or a model chosen meanwhile: what waits would be paid for each use.
        if self.is_chosen_paid(cx) {
            return self.away_off(t!("away.paid").into_owned(), cx);
        }
        let (thread, project) = (self.hilo.id, self.hilo.proyecto.clone());
        let kept = taken.and_then(|taken| {
            let record = away_files::keep(&guardado::sitio(), thread, &project, taken.entries.clone(), again)?;
            Ok((taken, record))
        });
        let (taken, record) = match kept {
            Ok(kept) => kept,
            Err(error) => {
                self.away_off(t!("away.not_saved", why = format!("{error:#}")).into_owned(), cx);
                if !self.trabaja() {
                    self.pasa_a(Estado::Lista, cx);
                }
                return;
            }
        };
        (self.away.kept, self.away.hidden, self.away.picked) = (Some(record), false, 0);
        // Of the repository, what is saved may now be changed, and no more.
        let saved: Vec<PathBuf> = taken.entries.iter().map(|one| one.folder.clone()).collect();
        let left_out = self.away.keeps(&saved, &project);
        self.away_limits_follow();
        if !left_out.is_empty() && self.away_would_hold() && self.locked_to().is_none() {
            let folders: Vec<String> = left_out.iter().map(|one| one.display().to_string()).collect();
            self.say_of_away(t!("away.not_allowed", folders = enumera(&folders)).into_owned(), cx);
        }
        // What the goal says not to change is closed too, and that is said.
        let shut = self.away.goal().map(|goal| left_out_in(goal, &project)).unwrap_or_default();
        if !shut.is_empty() && self.away_would_hold() {
            let paths: Vec<String> = shut.iter().map(|one| one.display().to_string()).collect();
            self.say_of_away(t!("away.left_out", paths = enumera(&paths)).into_owned(), cx);
        }
        // And what it names and is not opened for a doubt, or it would find out halfway through the night.
        let mut doubted = self.away.goal().map(|goal| doubted_in(goal, &project)).unwrap_or_default();
        doubted.retain(|one| !saved.iter().any(|folder| one.starts_with(folder)));
        if !doubted.is_empty() && self.away_would_hold() && self.locked_to().is_none() {
            let paths: Vec<String> = doubted.iter().map(|one| one.display().to_string()).collect();
            self.say_of_away(t!("away.doubted", paths = enumera(&paths)).into_owned(), cx);
        }
        if taken.entries.is_empty() {
            self.say_of_away(t!("away.no_git").into_owned(), cx);
        } else {
            if !again {
                let said = if halfway { t!("away.saved_halfway") } else { t!("away.saved") };
                self.say_of_away(said.into_owned(), cx);
            }
            if !again && !taken.not_held.is_empty() {
                let names = away_files::by_name(&taken.not_held);
                self.say_of_away(t!("away.not_held", names = names).into_owned(), cx);
            }
            if !taken.passed_over.is_empty() {
                let folders: Vec<String> = taken.passed_over.iter().map(|one| one.display().to_string()).collect();
                self.say_of_away(t!("away.passed_over", folders = folders.join(", ")).into_owned(), cx);
            }
        }
        let Some(on) = &mut self.away.on else { return };
        let waited = on.copy.made();
        // What was in line is first in it again, and goes before anything written since. Only then is the line set
        // going from here: after a failed turn it waits for its time.
        let from_line = waited.iter().any(|held| held.in_line);
        let new = self.back_in_line(waited);
        if from_line
            && !self.trabaja()
            && !self.la_estan_cambiando(cx)
            && let Some(first) = self.cola.pop_front()
        {
            self.manda(first, cx);
        }
        for held in new {
            self.delivers(held.message, held.now, cx);
        }
        self.notes_where_it_stands(cx);
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// Puts what had been taken from the line back at the front of it, in its order, and returns the rest.
    fn back_in_line(&mut self, waited: VecDeque<Held>) -> Vec<Held> {
        let (line, new): (Vec<_>, Vec<_>) = waited.into_iter().partition(|held| held.in_line);
        // Each was held ahead of those before it, so the one taken first is the last to go back in front.
        for held in line {
            self.cola.push_front(held.message);
        }
        new
    }

    /// What was written and is not going to be sent is on its way back to the box, and that is said. What was in line
    /// is in line again.
    pub(super) fn away_gives_back(&mut self, waited: VecDeque<Held>, cx: &mut Context<Self>) {
        let new = self.back_in_line(waited);
        if !new.is_empty() {
            self.away.unsent.extend(new.into_iter().map(|held| held.message));
            self.say_of_away(t!("away.unsent").into_owned(), cx);
        }
    }

    /// Puts it there, in front of what has been written since. Done where the box is drawn, which has the window.
    pub(in crate::conversacion) fn gives_back_to_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.away.unsent.is_empty() {
            return;
        }
        let unsent = std::mem::take(&mut self.away.unsent);
        let text = sin_mandar(unsent.iter(), &self.entrada.read(cx).value());
        replace_box(&text, &self.entrada, window, cx);
        let mut images: Vec<_> = unsent.into_iter().flat_map(|recado| recado.adjuntos).collect();
        images.append(&mut self.adjuntos);
        self.adjuntos = images;
    }

    /// Above the box, once `/away` is off: the way back to the files as they were before it, a line for each folder of
    /// the latest run, or of the one picked. With earlier runs, each says when it was and they are offered below.
    pub(in crate::conversacion) fn away_back_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.away.kept.as_ref().filter(|_| !self.away.hidden && !self.away.is_on())?;
        // Never with a turn on, nor under the card that says what would happen.
        let busy = self.trabaja() || !self.permisos.is_empty() || self.agentes.trabajando() > 0;
        let card = !matches!(self.volver, Volver::Nada | Volver::Dice { .. });
        let now = ahora();
        let runs = record.runs(now);
        if busy || card || runs.is_empty() {
            return None;
        }
        // The one picked, or the latest.
        let shown = runs.iter().position(|run| run.0 == self.away.picked).unwrap_or(0);
        let (made, entries) = runs[shown];
        let when = |made| away_files::when(de_aqui(made), de_aqui(now));
        let several = runs.len() > 1;
        let row = || div().h_flex().flex_wrap().w_full().min_h(px(28.)).gap_2().text_sm().text_color(cx.t().lana_media());
        let goes_back = |name: &'static str, ix: usize, label: SharedString| {
            Button::new((name, ix))
                .ghost()
                .xsmall()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.offers_going_back_before_away(made, ix, cx)))
        };
        // Those asked for have a line each. The repositories inside them go together on one.
        let named = entries.iter().filter(|entry| !entry.inside).count();
        let rows = entries.iter().enumerate().filter(|(_, entry)| !entry.inside).map(|(ix, entry)| {
            let folder = || nombre_de(&entry.folder);
            let said = match (named, several) {
                (1, false) => t!("away.back_offer"),
                (1, true) => t!("away.back_offer_when", when = when(made)),
                (_, false) => t!("away.back_offer_folder", folder = folder()),
                (_, true) => t!("away.back_offer_folder_when", folder = folder(), when = when(made)),
            };
            let back = goes_back("away-back", ix, t!("handoff.back.button").into());
            let hide = (ix == 0).then(|| {
                boton("away-back-hide", IconName::X, t!("away.back_hide")).xsmall().on_click(cx.listener(|this, _, _, cx| {
                    this.away.hidden = true;
                    cx.notify();
                }))
            });
            row().child(said).child(back).children(hide)
        });
        let inside = entries.iter().enumerate().filter(|(_, entry)| entry.inside).map(|(ix, entry)| {
            goes_back("away-back-inside", ix, away_files::said_from(&record.project, &entry.folder).into())
        });
        let inside = (named < entries.len()).then(|| row().child(t!("away.back_inside")).children(inside));
        let others = runs.iter().enumerate().filter(|(run, _)| *run != shown).map(|(run, &(made, entries))| {
            let folders = entries.len();
            Button::new(("away-back-run", run)).ghost().xsmall().label(when(made)).on_click(cx.listener(move |this, _, _, cx| {
                // With one folder there is nothing else to choose; with more, its lines come up to choose among them.
                match folders {
                    1 => this.offers_going_back_before_away(made, 0, cx),
                    _ => {
                        this.away.picked = made;
                        cx.notify();
                    }
                }
            }))
        });
        let others = several.then(|| row().child(t!("away.back_other_times")).children(others));
        let lines = div().v_flex().w_full().max_w(ANCHO).mx_auto().pb_1();
        Some(lines.children(rows).children(inside).children(others).into_any_element())
    }
}
