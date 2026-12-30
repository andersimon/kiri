//! The files `/away` keeps before it starts, on the screen: taking them, what is written meanwhile, and the line that
//! offers to go back to them. What is kept, and the rule of the wait, are in `handoff/away_files.rs`; going back, in
//! `conversacion/back.rs`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;

use super::{AvisoHilo, Conversacion, FAST, Recado, Volver};
use crate::conversacion::lock::holds;
use crate::conversacion::piezas::ANCHO;
use crate::conversacion::redactar::sin_mandar;
use crate::conversacion::replace_box;
use crate::guardado;
use crate::handoff::away_files::{self, FirstCopy, Taken};
use crate::handoff::folded;
use crate::handoff::named::named_in;
use crate::handoff::prepare;
use crate::hilo::Estado;
use crate::piezas::{ahora, boton, nombre_de};
use crate::taller::enumera;
use crate::tema::ConTintes as _;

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
        let takes = cx.background_spawn(async move {
            // A script that drives the window can make the wait long enough to write or to stop during it.
            let slow = std::env::var("LUP_SLOW_COPY").ok().filter(|_| FAST).and_then(|time| time.parse().ok());
            slow.inspect(|time| std::thread::sleep(Duration::from_millis(*time)));
            let mut taken = away_files::take(&folders, thread, prepare::CHECKPOINT)?;
            for other in others {
                if let Ok(one) = away_files::take(std::slice::from_ref(&other), thread, prepare::CHECKPOINT) {
                    taken.entries.extend(one.entries);
                }
            }
            anyhow::Ok(taken)
        });
        on.taking = cx.spawn(async move |this, cx| {
            let taken = takes.await;
            this.update(cx, |this, cx| this.away_has_taken(taken, again, halfway, cx)).ok();
        });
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
        let through = on.copy.lets_through((recado, ya), first);
        if through.is_none() {
            // Saved with the chat, as what is written and not sent.
            cx.emit(AvisoHilo::Cambia);
            cx.notify();
        }
        through.map(|(recado, _)| recado)
    }

    /// The files are taken, or could not be.
    fn away_has_taken(&mut self, taken: anyhow::Result<Taken>, again: bool, halfway: bool, cx: &mut Context<Self>) {
        if !self.away.is_taking() {
            return;
        }
        // A key chosen meanwhile: what waits would be paid for each use.
        if self.is_paid_per_use(cx) {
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
        (self.away.kept, self.away.hidden) = (Some(record), false);
        // Of the repository, what is saved may now be changed, and no more.
        let saved: Vec<PathBuf> = taken.entries.iter().map(|one| one.folder.clone()).collect();
        let left_out = self.away.keeps(&saved, &project);
        self.away_limits_follow();
        if !left_out.is_empty() && self.hilo.lock.is_none() && holds(self.hilo.ia) {
            let folders: Vec<String> = left_out.iter().map(|one| one.display().to_string()).collect();
            self.say_of_away(t!("away.not_allowed", folders = enumera(&folders)).into_owned(), cx);
        }
        if taken.entries.is_empty() {
            self.say_of_away(t!("away.no_git").into_owned(), cx);
        } else {
            if !again {
                let said = if halfway { t!("away.saved_halfway") } else { t!("away.saved") };
                self.say_of_away(said.into_owned(), cx);
            }
            if !taken.passed_over.is_empty() {
                let folders: Vec<String> = taken.passed_over.iter().map(|one| one.display().to_string()).collect();
                self.say_of_away(t!("away.passed_over", folders = folders.join(", ")).into_owned(), cx);
            }
        }
        let Some(on) = &mut self.away.on else { return };
        let waited = on.copy.made();
        for (recado, ya) in waited {
            self.delivers(recado, ya, cx);
        }
        self.notes_where_it_stands(cx);
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// What was written and is not going to be sent is on its way back to the box, and that is said.
    pub(super) fn away_gives_back(&mut self, waited: VecDeque<(Recado, bool)>, cx: &mut Context<Self>) {
        if !waited.is_empty() {
            self.away.unsent.extend(waited.into_iter().map(|one| one.0));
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

    /// Above the box, once `/away` is off: the way back to the files as they were before it, a line for each folder.
    pub(in crate::conversacion) fn away_back_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.away.kept.as_ref().filter(|_| !self.away.hidden && !self.away.is_on())?;
        // Never with a turn on, nor under the card that says what would happen.
        let busy = self.trabaja() || !self.permisos.is_empty() || self.agentes.trabajando() > 0;
        let card = !matches!(self.volver, Volver::Nada | Volver::Dice { .. });
        let entries = record.offered(ahora());
        if busy || card || entries.is_empty() {
            return None;
        }
        let rows = entries.iter().enumerate().map(|(ix, entry)| {
            let said = match entries.len() {
                1 => t!("away.back_offer"),
                _ => t!("away.back_offer_folder", folder = nombre_de(&entry.folder)),
            };
            let back = Button::new(("away-back", ix))
                .ghost()
                .xsmall()
                .label(t!("handoff.back.button"))
                .on_click(cx.listener(move |this, _, _, cx| this.offers_going_back_before_away(ix, cx)));
            let hide = (ix == 0).then(|| {
                boton("away-back-hide", IconName::X, t!("away.back_hide")).xsmall().on_click(cx.listener(|this, _, _, cx| {
                    this.away.hidden = true;
                    cx.notify();
                }))
            });
            let row = div().h_flex().flex_wrap().w_full().min_h(px(28.)).gap_2().text_sm();
            row.text_color(cx.t().lana_media()).child(said).child(back).children(hide)
        });
        Some(div().v_flex().w_full().max_w(ANCHO).mx_auto().pb_1().children(rows).into_any_element())
    }
}
