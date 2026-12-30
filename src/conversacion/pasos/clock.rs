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

struct Going {
    since: Instant,
    /// Of an agent: it goes on when the turn of the chat ends.
    agent: bool,
}

/// Since when each step that has not ended has been going, by its name. A chat that is read again has none.
#[derive(Default)]
pub(in super::super) struct Clock {
    going: HashMap<String, Going>,
    /// The step each open permission is for, by the name of the permission.
    asked: HashMap<String, Option<String>>,
}

impl Clock {
    pub fn hears(&mut self, event: &Suceso, now: Instant) {
        match event {
            Suceso::Aparte { que: Aparte::Hace(event), .. } => self.step(event, true, now),
            Suceso::Permiso(permission) => _ = self.asked.insert(permission.id.clone(), permission.paso.clone()),
            // Answered somewhere else, as from the phone.
            Suceso::PermisoRetirado(id) => self.answered(id, now),
            // What was still being asked may have gone without an answer, as when the turn is stopped.
            Suceso::FinTurno { .. } => {
                self.going.retain(|_, step| step.agent);
                self.asked.clear();
            }
            Suceso::Cerrado(_) | Suceso::DeNuevo => *self = Self::default(),
            _ => self.step(event, false, now),
        }
    }

    fn step(&mut self, event: &Suceso, agent: bool, now: Instant) {
        match event {
            // The same one may be announced twice: the second time brings more detail.
            Suceso::Herramienta { id, .. } => _ = self.going.entry(id.clone()).or_insert(Going { since: now, agent }),
            Suceso::Resultado { id, .. } => _ = self.going.remove(id),
            _ => {}
        }
    }

    /// While it asked it was the person who was being waited for: it counts from the answer. So do the other steps of the
    /// same one, which were in line behind it.
    pub fn answered(&mut self, permission: &str, now: Instant) {
        let Some(step) = self.asked.remove(permission).flatten() else { return };
        let Some(agent) = self.going.get(&step).map(|step| step.agent) else { return };
        for (name, going) in &mut self.going {
            if *name == step || (!agent && !going.agent) {
                going.since = now;
            }
        }
    }

    fn of(&self, step: &Paso, now: Instant) -> Option<Duration> {
        let going = self.going.get(&step.id).filter(|_| step.resultado.is_none() && self.asked.is_empty())?;
        Some(now.duration_since(going.since)).filter(|long| *long >= SAID_FROM)
    }

    /// Of the steps that turn has open, the one that has been going the longest: the AI goes on when all have ended.
    fn longest(&self, pieces: &[Pieza], now: Instant) -> Option<Duration> {
        if self.going.is_empty() {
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
    fn the_steps_of_an_agent_go_on_when_the_turn_of_the_chat_ends() {
        let inside = |event| Suceso::Aparte { id: "agent".into(), que: Aparte::Hace(Box::new(event)) };
        let (start, mut clock) = (Instant::now(), Clock::default());
        let at = |second| start + Duration::from_secs(second);
        clock.hears(&inside(starts("a")), at(0));
        clock.hears(&starts("b"), at(0));
        clock.hears(&Suceso::FinTurno { error: None }, at(20));
        assert_eq!((clock.of(&step("a"), at(60)), clock.of(&step("b"), at(60))), (Some(Duration::from_secs(60)), None));
        clock.hears(&inside(ends("a")), at(70));
        assert_eq!(clock.of(&step("a"), at(80)), None);
    }

    #[test]
    fn while_it_asks_nothing_counts_and_then_it_does_from_the_answer() {
        let (start, ask) = (Instant::now(), Suceso::Permiso(asks("p", "a")));
        let at = |second| start + Duration::from_secs(second);
        // Answered here, or taken back because it was answered on the phone.
        for on_the_phone in [false, true] {
            let mut clock = Clock::default();
            clock.hears(&starts("a"), at(0));
            clock.hears(&starts("b"), at(0));
            clock.hears(&ask, at(1));
            assert!(clock.of(&step("a"), at(300)).is_none() && clock.of(&step("b"), at(300)).is_none());
            if on_the_phone {
                clock.hears(&Suceso::PermisoRetirado("p".into()), at(300));
            } else {
                clock.answered("p", at(300));
            }
            let ten = Some(Duration::from_secs(10));
            assert_eq!((clock.of(&step("a"), at(310)), clock.of(&step("b"), at(310))), (ten, ten));
        }
    }

    #[test]
    fn a_turn_stopped_while_it_asked_does_not_silence_the_next() {
        let (start, mut clock) = (Instant::now(), Clock::default());
        clock.hears(&starts("a"), start);
        clock.hears(&Suceso::Permiso(asks("p", "a")), start);
        clock.hears(&Suceso::FinTurno { error: None }, start);
        clock.hears(&starts("b"), start);
        assert_eq!(clock.of(&step("b"), start + Duration::from_secs(9)), Some(Duration::from_secs(9)));
    }

    fn step(id: &str) -> Paso {
        Paso { id: id.into(), nombre: "Bash".into(), entrada: json!({}), resultado: None, ayudante: vec![], kept: vec![] }
    }

    fn asks(id: &str, step: &str) -> Permiso {
        Permiso {
            id: id.into(),
            paso: Some(step.into()),
            herramienta: "Bash".into(),
            entrada: json!({}),
            opciones: vec![],
            clase: ClasePermiso::Accion,
            de: None,
            avisos: vec![],
            delicado: false,
            held: false,
            para_contestar: json!({}),
        }
    }
}
