//! The clock of what moves. There is only one: what is due together moves together, and the window is painted once per
//! step even with four chats in front.
//!
//! Each thing signs up when it is painted. If it stops being painted, because it is out of sight or the window is
//! minimized, it drops out on its own; when it is seen again, it signs up again.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::*;

use crate::capas;

/// One that nobody has painted for this long is not in sight.
const SIN_VERSE: Duration = Duration::from_millis(400);
/// How often things move while the person is in another window: what is seen out of the corner of the eye needs no more.
const BEHIND: Duration = Duration::from_millis(100);

static IN_FRONT: AtomicBool = AtomicBool::new(true);

/// Whether the person has this window in front.
pub fn in_front(is: bool) {
    IN_FRONT.store(is, Ordering::Relaxed);
}

fn pace(wait: Duration) -> Duration {
    if IN_FRONT.load(Ordering::Relaxed) { wait } else { wait.max(BEHIND) }
}

pub trait SeMueve: Sized + 'static {
    /// Moves as far as those seconds take it and says how long it can wait for the next step. Telling the window is the
    /// clock's job.
    fn pasa(&mut self, segundos: f32) -> Duration;
}

/// Puts something that moves over what is still. Called when it is placed, and with that it is alive while it is seen.
pub fn pon<T: SeMueve>(
    cosa: &Entity<T>,
    pinta: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    window: &Window,
    cx: &mut App,
) {
    let cosa = cosa.clone();
    let pinta = move |window: &mut Window, cx: &mut App| {
        if !cx.reduce_motion() {
            apunta(&cosa, cx);
        }
        cosa.update(cx, |cosa, cx| pinta(cosa, window, cx));
    };
    capas::encima(pinta, window, cx);
}

/// When a thing is due.
#[derive(Clone, Copy, Debug)]
struct Turno {
    antes: Instant,
    pintada: Instant,
    espera: Duration,
}

#[derive(Debug, PartialEq)]
enum Toca {
    AunNo,
    /// With the seconds that have passed.
    Ya(f32),
    NoSeVe,
}

impl Turno {
    fn nuevo(ahora: Instant) -> Self {
        Self { antes: ahora, pintada: ahora, espera: Duration::from_millis(10) }
    }

    fn cuando(&self) -> Instant {
        self.antes + self.espera
    }

    fn le_toca(&mut self, ahora: Instant) -> Toca {
        // One that is nearly due goes now, with the others: that way they all end up in step.
        if self.cuando() > ahora + self.espera / 2 {
            return Toca::AunNo;
        }
        // One that waits for long is not painted meanwhile.
        if ahora.duration_since(self.pintada) > SIN_VERSE + self.espera {
            return Toca::NoSeVe;
        }
        // If the window stalls, it goes on from where it was: no jump.
        let segundos = ahora.duration_since(self.antes).as_secs_f32().min(self.espera.as_secs_f32().max(0.1));
        self.antes = ahora;
        Toca::Ya(segundos)
    }
}

/// Moves a thing those seconds and says how long it can wait, if it still exists.
type Pasa = Rc<dyn Fn(f32, &mut App) -> Option<Duration>>;

struct Apuntada {
    id: EntityId,
    turno: Turno,
    pasa: Pasa,
}

#[derive(Default)]
struct Reloj {
    apuntadas: Vec<Apuntada>,
    /// When it rings.
    alarma: Option<(Instant, Task<()>)>,
}

impl Global for Reloj {}

/// Called each time something that moves is painted. If the window is painted for something else and it is nearly due,
/// it moves in that same pass: that way the window is not painted again for it.
fn apunta<T: SeMueve>(cosa: &Entity<T>, cx: &mut App) {
    let (id, ahora, reloj) = (cosa.entity_id(), Instant::now(), cx.default_global::<Reloj>());
    if let Some(ix) = reloj.apuntadas.iter().position(|otra| otra.id == id) {
        let turno = &mut reloj.apuntadas[ix].turno;
        turno.pintada = ahora;
        if let Toca::Ya(segundos) = turno.le_toca(ahora) {
            let espera = cosa.update(cx, |cosa, _| cosa.pasa(segundos));
            cx.default_global::<Reloj>().apuntadas[ix].turno.espera = pace(espera);
            pon_la_alarma(cx);
        }
        return;
    }
    let cosa = cosa.downgrade();
    let pasa = move |segundos, cx: &mut App| {
        let mueve = |cosa: &mut T, cx: &mut Context<T>| {
            cx.notify();
            cosa.pasa(segundos)
        };
        cosa.update(cx, mueve).ok()
    };
    reloj.apuntadas.push(Apuntada { id, turno: Turno::nuevo(ahora), pasa: Rc::new(pasa) });
    pon_la_alarma(cx);
}

fn pon_la_alarma(cx: &mut App) {
    let reloj = cx.default_global::<Reloj>();
    let Some(cuando) = reloj.apuntadas.iter().map(|apuntada| apuntada.turno.cuando()).min() else { return };
    if matches!(reloj.alarma, Some((puesta, _)) if puesta <= cuando) {
        return;
    }
    let espera = cuando.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
    let suena = cx.spawn(async move |cx| {
        cx.background_executor().timer(espera).await;
        cx.update(suena);
    });
    cx.default_global::<Reloj>().alarma = Some((cuando, suena));
}

fn suena(cx: &mut App) {
    let reloj = cx.default_global::<Reloj>();
    if let Some((_, esta)) = reloj.alarma.take() {
        esta.detach();
    }
    let (ahora, mut apuntadas) = (Instant::now(), std::mem::take(&mut reloj.apuntadas));
    apuntadas.retain_mut(|apuntada| match apuntada.turno.le_toca(ahora) {
        Toca::AunNo => true,
        Toca::NoSeVe => false,
        Toca::Ya(segundos) => match (apuntada.pasa)(segundos, cx) {
            Some(espera) => {
                apuntada.turno.espera = pace(espera);
                true
            }
            None => false,
        },
    });
    // Another may have signed up meanwhile.
    let reloj = cx.default_global::<Reloj>();
    apuntadas.append(&mut reloj.apuntadas);
    reloj.apuntadas = apuntadas;
    pon_la_alarma(cx);
}

#[cfg(test)]
mod pruebas {
    use std::time::{Duration, Instant};

    use super::{Toca, Turno};

    const fn ms(cuantos: u64) -> Duration {
        Duration::from_millis(cuantos)
    }

    /// The times the clock rings in one second, with all of them painted at each step.
    fn horas(turnos: &mut [Turno], cada: &[Duration], inicio: Instant) -> Vec<Duration> {
        let mut horas = vec![];
        let mut ahora = inicio;
        while ahora < inicio + ms(1_000) {
            ahora = ahora.max(turnos.iter().map(Turno::cuando).min().unwrap());
            horas.push(ahora - inicio);
            for (turno, espera) in turnos.iter_mut().zip(cada) {
                if matches!(turno.le_toca(ahora), Toca::Ya(_)) {
                    (turno.pintada, turno.espera) = (ahora, *espera);
                }
            }
        }
        horas
    }

    #[test]
    fn cuatro_a_la_vez_acaban_al_mismo_paso() {
        let inicio = Instant::now();
        let mut turnos = [0, 17, 41, 60].map(|tarde| Turno::nuevo(inicio + ms(tarde)));
        let cuantas = horas(&mut turnos, &[ms(75); 4], inicio).len();
        // One alone would move fourteen times.
        assert!(cuantas <= 18, "{cuantas}");
    }

    #[test]
    fn la_que_va_despacio_se_suma_a_la_que_corre() {
        let inicio = Instant::now();
        let mut turnos = [Turno::nuevo(inicio), Turno::nuevo(inicio + ms(8))];
        let cuantas = horas(&mut turnos, &[ms(33), ms(75)], inicio).len();
        assert!((30..=33).contains(&cuantas), "{cuantas}");
    }

    #[test]
    fn la_que_no_se_pinta_se_borra() {
        let inicio = Instant::now();
        let mut turno = Turno { espera: ms(75), ..Turno::nuevo(inicio) };
        assert!(matches!(turno.le_toca(inicio + ms(80)), Toca::Ya(_)));
        assert!(matches!(turno.le_toca(inicio + ms(160)), Toca::Ya(_)));
        assert_eq!(turno.le_toca(inicio + ms(500)), Toca::NoSeVe);
    }

    #[test]
    fn si_la_ventana_ya_se_pinta_se_mueve_en_esa_pasada() {
        let inicio = Instant::now();
        let mut turno = Turno { espera: ms(33), ..Turno::nuevo(inicio) };
        // One just moved is not due, even if the window is painted.
        assert_eq!(turno.le_toca(inicio + ms(10)), Toca::AunNo);
        assert!(matches!(turno.le_toca(inicio + ms(25)), Toca::Ya(_)));
        // And when the alarm that was already set rings, nothing is painted again.
        assert_eq!(turno.le_toca(inicio + ms(33)), Toca::AunNo);
    }

    #[test]
    fn one_that_waits_for_long_is_still_there_and_is_told_how_long_it_was() {
        let start = Instant::now();
        let mut turn = Turno { espera: ms(90_000), ..Turno::nuevo(start) };
        assert_eq!(turn.le_toca(start + ms(20_000)), Toca::AunNo);
        assert_eq!(turn.le_toca(start + ms(90_000)), Toca::Ya(90.));
    }

    #[test]
    fn un_atasco_no_da_un_salto() {
        let inicio = Instant::now();
        let mut turno = Turno { pintada: inicio + ms(2_900), ..Turno::nuevo(inicio) };
        assert_eq!(turno.le_toca(inicio + ms(3_000)), Toca::Ya(0.1));
        assert_eq!(turno.le_toca(inicio + ms(3_001)), Toca::AunNo);
    }
}
