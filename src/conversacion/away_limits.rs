//! What `/away` holds a chat to, on the screen: the limits of `lock/away.rs` put to the engine and kept up with the goal,
//! and what the chat says of them. Claude asks kiri before each tool. OpenCode does when it is opened for it, which is in
//! "Never ask" (`lock/away/opencode.rs`). The others cannot be held.

use std::path::PathBuf;

use gpui_kit::*;
use rust_i18n::t;

use super::Conversacion;
use super::lock::holds;
use crate::charla::Pieza;
use crate::claves::Entorno;
use crate::handoff::named::named_in;
use crate::ias::Ia;
use crate::lock::away::{Limits, Shared, can_hold_opencode, hold_opencode};
use crate::motor::{Orden, SIN_PREGUNTAR};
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

/// What Windows already gives OpenCode, which what makes it ask is added to.
fn opencode_has() -> Option<String> {
    std::env::var("OPENCODE_CONFIG_CONTENT").ok()
}

/// Whether OpenCode can be opened to ask about everything, as a role that changes nothing needs.
pub(super) fn can_guard_opencode() -> bool {
    can_hold_opencode(opencode_has().as_deref())
}

/// Opens it that way, for such a role. Says whether it could.
pub(super) fn hold_for_role(given: &mut Entorno) -> bool {
    hold_opencode(given, opencode_has())
}

/// Whether that AI can be held to the limits, in one mode or in all.
fn can_hold(ia: Ia) -> bool {
    holds(ia) || ia == Ia::OpenCode && can_hold_opencode(opencode_has().as_deref())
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

    /// Whether the chat's OpenCode is to be open so that it asks about everything: with `/away` on and "Never ask". In
    /// "Ask first" every one of those would be asked of the person, so it is left as it is.
    fn asks_about_all(&self) -> bool {
        self.hilo.ia == Ia::OpenCode && self.away.is_on() && self.away_would_hold()
    }

    /// Whether `/away` holds the chat's AI to its limits, in the mode it is in.
    pub(super) fn away_would_hold(&self) -> bool {
        let ia = self.hilo.ia;
        holds(ia) || ia == Ia::OpenCode && self.hilo.modo == SIN_PREGUNTAR && can_hold(ia)
    }

    /// The folder the chat is locked to, with an AI that can be held to it.
    pub(super) fn locked_to(&self) -> Option<&String> {
        self.hilo.lock.as_ref().filter(|_| holds(self.hilo.ia))
    }

    /// For a new engine of OpenCode's, which is given `given`: the limits it answers from, and whether it was opened to
    /// ask about everything.
    pub(super) fn holds_opencode(&self, given: &mut Entorno) -> (Shared, bool) {
        self.away_limits_follow();
        let asks = self.asks_about_all() && hold_opencode(given, opencode_has());
        (self.away.limits.shared.clone(), asks)
    }

    /// The limits as the chat and the goal now are.
    pub(super) fn away_limits_follow(&self) {
        if self.away.is_on() && can_hold(self.hilo.ia) {
            let limits = Limits::new(&self.hilo.proyecto, self.away.goal()).scoped(&self.away.scope());
            let limits = if self.hilo.ia == Ia::OpenCode { limits.for_opencode() } else { limits };
            self.away.limits.shared.set(Some(limits));
        }
    }

    /// The engine that is open is not as `/away` needs it: opened without what refuses for it, or, for OpenCode, still
    /// asking about everything when it is no longer to.
    pub(super) fn lacks_away_limits(&self) -> bool {
        let Some(motor) = &self.motor else { return false };
        if self.hilo.ia != Ia::OpenCode {
            return holds(self.hilo.ia) && self.away.is_on() && !motor.away_held;
        }
        let wanted = self.asks_about_all();
        // What it runs behind is not closed only to stop it asking: until that ends, it is answered as any other.
        motor.away_held != wanted && (wanted || !self.has_behind())
    }

    /// `/away` has just been turned on: the limits are put, and the chat says what they are.
    pub(super) fn away_limits_start(&mut self, cx: &mut Context<Self>) {
        if !can_hold(self.hilo.ia) {
            return self.away_says_no_limits(cx);
        }
        self.away_limits_follow();
        if self.hilo.ia == Ia::OpenCode && self.hilo.modo != SIN_PREGUNTAR {
            let said = t!("away.limits_never_only", ai = self.hilo.ia.nombre()).into_owned();
            return self.nueva_pieza(Pieza::Aviso(said), cx);
        }
        let project = nombre_de(&self.hilo.proyecto);
        let named = self.away.goal().map(named_in).unwrap_or_default();
        // Whether there are worktrees of before it may reach, which changes what is said.
        let others = self.away.scope().reaches_others(&self.hilo.proyecto);
        let mut said = match self.locked_to() {
            Some(folder) => t!("away.limits_locked", folder = folder),
            None if named.is_empty() && others => t!("away.limits", project = project),
            None if named.is_empty() => t!("away.limits_alone", project = project),
            None if others => t!("away.limits_named", project = project, named = listed(&named)),
            None => t!("away.limits_named_alone", project = project, named = listed(&named)),
        }
        .into_owned();
        // What is working now was opened without them.
        if self.lacks_away_limits() {
            if self.trabaja() || self.agentes.en_corto().is_some() || !self.helpers.is_empty() {
                said = format!("{said} {}", t!("away.limits_next"));
            }
            if self.has_behind() {
                said = format!("{said} {}", t!("chat.pay.closes_background"));
            }
        }
        self.away.limits.said = named;
        self.nueva_pieza(Pieza::Aviso(said), cx);
    }

    /// Once the goal is there, the folders it names are said.
    pub(super) fn away_tells_folders(&mut self, cx: &mut Context<Self>) {
        // With a lock they change nothing: it holds them out.
        let refuses = holds(self.hilo.ia) && self.hilo.lock.is_none() || self.asks_about_all();
        if !refuses || !self.away.is_on() {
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

    /// Its AI ran something without asking kiri, although it was opened to ask about everything: it cannot be held. The
    /// turn is stopped, `/away` goes off and that is said.
    pub(super) fn away_ran_unasked(&mut self, what: String, cx: &mut Context<Self>) {
        if !self.away.is_on() {
            return;
        }
        self.limit.no_longer();
        self.no_carrying_on();
        self.line_waits = true;
        // They are closed with it, below: nothing is to be said of their going on.
        self.helpers.clear();
        self.away_off(t!("away.unasked", ai = self.hilo.ia.nombre(), what = what).into_owned(), cx);
        if let Some(motor) = &self.motor {
            motor.dice(Orden::Interrumpir);
        }
        // Not from within what it is saying: the rest of that is heard first.
        cx.spawn(async move |this, cx| this.update(cx, |this, cx| this.closes_unheld(cx)).ok()).detach();
    }

    /// Stopping the turn does not stop what it runs behind, commands or helpers: only closing it does.
    fn closes_unheld(&mut self, cx: &mut Context<Self>) {
        if !self.motor.as_ref().is_some_and(|motor| motor.away_held) {
            return;
        }
        self.apunta_que_no_se_le_deja(cx);
        self.permisos.clear();
        let working = self.trabaja();
        self.suelta_el_motor();
        if working {
            self.acaba(None, true, cx);
        }
        cx.notify();
    }

    /// With an AI that is not held in every way, what holds is said, as `/away` starts and when the mode changes.
    pub(super) fn away_says_no_limits(&mut self, cx: &mut Context<Self>) {
        if holds(self.hilo.ia) || !self.away.is_on() {
            return;
        }
        // OpenCode is held in one mode and not in the other.
        if can_hold(self.hilo.ia) {
            return self.away_limits_start(cx);
        }
        // With another nothing of this holds yet, and where it asks nobody that has to be said.
        if self.hilo.modo != SIN_PREGUNTAR {
            return;
        }
        let said = t!("away.no_limits", ai = self.hilo.ia.nombre()).into_owned();
        self.nueva_pieza(Pieza::Aviso(said), cx);
    }
}
