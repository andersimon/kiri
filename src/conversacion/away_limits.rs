//! What `/away` holds a chat to, on the screen: the limits of `lock/away.rs` put to the engine and kept up with the goal,
//! and what the chat says of them. Only Claude asks Lup before each tool, so only Claude can be held.

use std::path::PathBuf;

use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use super::lock::holds;
use crate::charla::Pieza;
use crate::handoff::named::named_in;
use crate::lock::away::{Limits, Shared};
use crate::motor::SIN_PREGUNTAR;
use crate::motor::claude::Guard;
use crate::piezas::nombre_de;

#[derive(Default)]
pub(super) struct AwayLimits {
    /// As the guard of the engine that is open reads them.
    shared: Shared,
    /// The other folders of the goal that the chat has said it can change.
    said: Vec<PathBuf>,
}

impl AwayLimits {
    /// `/away` is off: the guard that is there lets everything through, and nothing has to be closed.
    pub fn end(&mut self) {
        self.shared.set(None);
        self.said.clear();
    }
}

/// Some folders, as they are said.
fn listed(folders: &[PathBuf]) -> String {
    let all: Vec<String> = folders.iter().map(|folder| folder.display().to_string()).collect();
    crate::i18n::and(&all, &crate::i18n::current()).into_owned()
}

impl Conversacion {
    /// What a new engine is held to: the folder lock and, while `/away` is on, its limits.
    pub(super) fn guard(&self) -> Guard {
        let lock = self.folder_lock();
        if holds(self.hilo.ia) && self.away.is_on() {
            self.away_limits_follow();
            return Guard::Away(self.away.limits.shared.clone(), lock);
        }
        lock.map_or(Guard::Nothing, Guard::Inside)
    }

    /// The limits as the chat and the goal now are.
    pub(super) fn away_limits_follow(&self) {
        if holds(self.hilo.ia) && self.away.is_on() {
            let limits = Limits::new(&self.hilo.proyecto, self.away.goal()).scoped(&self.away.scope());
            self.away.limits.shared.set(Some(limits));
        }
    }

    /// `/away` is on and the engine that is open was not opened to refuse anything for it.
    pub(super) fn lacks_away_limits(&self) -> bool {
        holds(self.hilo.ia) && self.away.is_on() && self.motor.as_ref().is_some_and(|motor| !motor.away_held)
    }

    /// `/away` has just been turned on: the limits are put, and the chat says what they are.
    pub(super) fn away_limits_start(&mut self, cx: &mut Context<Self>) {
        if !holds(self.hilo.ia) {
            return self.away_says_no_limits(cx);
        }
        self.away_limits_follow();
        let project = nombre_de(&self.hilo.proyecto);
        let named = self.away.goal().map(named_in).unwrap_or_default();
        // Whether there are worktrees of before it may reach, which changes what is said.
        let others = self.away.scope().reaches_others(&self.hilo.proyecto);
        let mut said = match &self.hilo.lock {
            Some(folder) => t!("away.limits_locked", folder = folder),
            None if named.is_empty() && others => t!("away.limits", project = project),
            None if named.is_empty() => t!("away.limits_alone", project = project),
            None if others => t!("away.limits_named", project = project, named = listed(&named)),
            None => t!("away.limits_named_alone", project = project, named = listed(&named)),
        }
        .into_owned();
        // What is working now was opened without them.
        if self.lacks_away_limits() {
            if self.trabaja() || self.agentes.en_corto().is_some() {
                said = format!("{said} {}", t!("away.limits_next"));
            }
            if !self.de_fondo.is_empty() {
                said = format!("{said} {}", t!("chat.pay.closes_background"));
            }
        }
        self.away.limits.said = named;
        self.nueva_pieza(Pieza::Aviso(said), cx);
    }

    /// Once the goal is there, the folders it names are said.
    pub(super) fn away_tells_folders(&mut self, cx: &mut Context<Self>) {
        // With a lock they change nothing: it holds them out.
        if !holds(self.hilo.ia) || !self.away.is_on() || self.hilo.lock.is_some() {
            return;
        }
        let named = self.away.goal().map(named_in).unwrap_or_default();
        if named.is_empty() || named == self.away.limits.said {
            return;
        }
        let said = t!("away.also", named = listed(&named)).into_owned();
        self.away.limits.said = named;
        self.nueva_pieza(Pieza::Aviso(said), cx);
    }

    /// With another AI nothing of this holds yet, and where it asks nobody that has to be said.
    pub(super) fn away_says_no_limits(&mut self, cx: &mut Context<Self>) {
        if holds(self.hilo.ia) || !self.away.is_on() || self.hilo.modo != SIN_PREGUNTAR {
            return;
        }
        let said = t!("away.no_limits", ai = self.hilo.ia.nombre()).into_owned();
        self.nueva_pieza(Pieza::Aviso(said), cx);
    }
}
