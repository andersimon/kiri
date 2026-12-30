//! How long the step under way has been going, said on the step itself. In the middle of a command of several minutes an
//! AI says nothing, and without this it looks stuck.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::super::Conversacion;
use crate::charla::{Paso, Pieza};
use crate::motor::{Aparte, Suceso};
use crate::piezas::duracion;

/// What takes less is not worth a word: it would only flicker.
const SAID_FROM: Duration = Duration::from_secs(5);

/// Since when each step that has not ended has been going, by its name. A chat that is read again has none.
#[derive(Default)]
pub(in super::super) struct Clock(HashMap<String, Instant>);

impl Clock {
    pub fn hears(&mut self, event: &Suceso, now: Instant) {
        match event {
            // The same one may be announced twice: the second time brings more detail.
            Suceso::Herramienta { id, .. } => _ = self.0.entry(id.clone()).or_insert(now),
            Suceso::Resultado { id, .. } => _ = self.0.remove(id),
            // While it asks it is the person who is being waited for: it counts from the answer.
            Suceso::Permiso(permission) => _ = permission.paso.as_ref().and_then(|step| self.0.remove(step)),
            Suceso::Aparte { que: Aparte::Hace(event), .. } => self.hears(event, now),
            Suceso::FinTurno { .. } | Suceso::Cerrado(_) | Suceso::DeNuevo => self.0.clear(),
            _ => {}
        }
    }

    /// The person has answered what it asked.
    pub fn answered(&mut self, step: Option<&String>, now: Instant) {
        if let Some(step) = step {
            self.0.insert(step.clone(), now);
        }
    }

    fn of(&self, step: &Paso, now: Instant) -> Option<Duration> {
        let since = self.0.get(&step.id).filter(|_| step.resultado.is_none())?;
        Some(now.duration_since(*since)).filter(|long| *long >= SAID_FROM)
    }

    /// Of the steps that turn has open, the one that has been going the longest: the AI goes on when all have ended.
    fn longest(&self, pieces: &[Pieza], now: Instant) -> Option<Duration> {
        if self.0.is_empty() {
            return None;
        }
        let turn = pieces.iter().rev().take_while(|piece| !matches!(piece, Pieza::Persona { .. }));
        turn.filter_map(|piece| if let Pieza::Paso(step) = piece { self.of(step, now) } else { None }).max()
    }
}

impl Conversacion {
    /// «2 min 10 s», for a step that is taking its time.
    pub(super) fn step_time(&self, step: &Paso) -> Option<String> {
        let long = self.clock.of(step, Instant::now()).filter(|_| self.sigue_lo_que_se_ve())?;
        Some(duracion(long.as_secs()))
    }

    /// The same for the turn that is in sight.
    pub(super) fn turn_step_time(&self) -> Option<String> {
        Some(duracion(self.clock.longest(&self.la_charla().piezas, Instant::now())?.as_secs()))
    }

    /// And for what the AI itself is on, which is what a message written meanwhile waits for.
    pub(in super::super) fn waits_for_step(&self) -> Option<String> {
        Some(duracion(self.clock.longest(&self.charla.piezas, Instant::now())?.as_secs()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::charla::Charla;
    use crate::motor::{ClasePermiso, Permiso};

    fn starts(id: &str) -> Suceso {
        Suceso::Herramienta { id: id.into(), nombre: "Bash".into(), entrada: json!({"command": "cargo build"}) }
    }

    fn ends(id: &str) -> Suceso {
        Suceso::Resultado { id: id.into(), texto: "ok".into(), error: false }
    }

    /// A chat to which those things happen, each at its second, and what it says at the end.
    fn longest(events: &[(u64, Suceso)], at: u64) -> Option<u64> {
        let (start, mut clock, mut chat) = (Instant::now(), Clock::default(), Charla::default());
        for (second, event) in events {
            clock.hears(event, start + Duration::from_secs(*second));
            chat.aplica(event);
        }
        clock.longest(&chat.piezas, start + Duration::from_secs(at)).map(|long| long.as_secs())
    }

    #[test]
    fn a_step_says_how_long_it_has_been_going_until_it_ends() {
        assert_eq!(longest(&[(0, starts("a"))], 130), Some(130));
        // Announced again with more detail, it is still the same one.
        assert_eq!(longest(&[(0, starts("a")), (3, starts("a"))], 130), Some(130));
        assert_eq!(longest(&[(0, starts("a"))], 4), None);
        assert_eq!(longest(&[(0, starts("a")), (20, ends("a"))], 130), None);
    }

    #[test]
    fn of_several_at_once_it_is_the_oldest_that_has_not_ended() {
        let two = [(0, starts("a")), (10, starts("b"))];
        assert_eq!(longest(&two, 60), Some(60));
        assert_eq!(longest(&[two[0].clone(), two[1].clone(), (30, ends("a"))], 60), Some(50));
    }

    #[test]
    fn a_turn_that_ends_leaves_no_clock_going() {
        assert_eq!(longest(&[(0, starts("a")), (20, Suceso::FinTurno { error: None })], 130), None);
        assert_eq!(longest(&[(0, starts("a")), (20, Suceso::Cerrado(None))], 130), None);
    }

    #[test]
    fn after_a_permission_it_counts_from_the_answer() {
        let (start, mut clock) = (Instant::now(), Clock::default());
        let at = |second| start + Duration::from_secs(second);
        let step = |id: &str| Paso { id: id.into(), nombre: "Bash".into(), entrada: json!({}), resultado: None, ayudante: vec![], kept: vec![] };
        let asks = Permiso {
            id: "p".into(),
            paso: Some("a".into()),
            herramienta: "Bash".into(),
            entrada: json!({}),
            opciones: vec![],
            clase: ClasePermiso::Accion,
            de: None,
            avisos: vec![],
            delicado: false,
            held: false,
            para_contestar: json!({}),
        };
        clock.hears(&starts("a"), at(0));
        clock.hears(&Suceso::Permiso(asks), at(1));
        assert_eq!(clock.of(&step("a"), at(300)), None);
        clock.answered(Some(&"a".to_string()), at(300));
        assert_eq!(clock.of(&step("a"), at(310)), Some(Duration::from_secs(10)));
        clock.answered(None, at(300));
        assert_eq!(clock.0.len(), 1);
    }
}
