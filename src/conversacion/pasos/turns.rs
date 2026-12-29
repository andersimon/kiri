//! The focus view: of each turn, what stays in sight and what folds into one line. A turn goes from one message of the person to
//! the next. Worked out here, away from the screen; `turn_line.rs` draws it.

use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde_json::Value;

use super::imagen::{es_dibujo, es_imagen};
use crate::charla::{Paso, Pieza};
use crate::motor::herramienta::{Clase, describe};
use crate::motor::texto;

/// Whether the focus view is on, for the whole app. `Memoria` keeps it.
#[derive(Debug, Clone, Copy, Default)]
pub struct FocusView(pub bool);

impl Global for FocusView {}

impl FocusView {
    pub fn is_on(cx: &App) -> bool {
        cx.try_global::<Self>().is_some_and(|on| on.0)
    }

    pub fn switch(cx: &mut App) {
        cx.default_global::<Self>();
        cx.update_global::<Self, _>(|on, _| on.0 = !on.0);
    }
}

/// The turns that have been opened whole, each by the index of its first piece.
#[derive(Default)]
pub struct Opened(HashSet<usize>);

impl Opened {
    pub fn has(&self, turn: &Turn) -> bool {
        self.0.contains(&turn.pieces.start)
    }

    pub fn open(&mut self, turn: &Turn) -> bool {
        self.0.insert(turn.pieces.start)
    }

    pub fn toggle(&mut self, turn: &Turn) {
        if !self.open(turn) {
            self.0.remove(&turn.pieces.start);
        }
    }

    /// The first `gone` pieces have been swapped for `put` others.
    pub fn shift(&mut self, gone: usize, put: usize) {
        self.0 = self.0.iter().filter_map(|from| Some(from.checked_sub(gone)? + put)).collect();
    }

    /// Only those that start before `end` are still there.
    pub fn keep_before(&mut self, end: usize) {
        self.0.retain(|from| *from < end);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    /// From the person's message to just before the next one.
    pub pieces: Range<usize>,
    /// The last thing the AI said in it: it stays.
    answer: Option<usize>,
}

/// How much a turn did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub steps: usize,
    pub files: usize,
    pub failed: usize,
}

/// What a turn under way is doing.
#[derive(Debug, PartialEq, Eq)]
pub enum Doing {
    /// A step, in the words of its own line.
    Step(String),
    Thinking,
    Writing,
    Working,
}

/// A step with an image to be looked at: one it answered with, one it read, or a drawing it wrote, which is shown drawn.
fn shows_images(paso: &Paso) -> bool {
    let path = texto(&paso.entrada, "file_path");
    let failed = paso.resultado.as_ref().is_some_and(|end| end.error);
    let read = describe(&paso.nombre, &paso.entrada).clase == Clase::Lectura && es_imagen(path) && !failed;
    let drawn = paso.nombre == "Write" && es_dibujo(path) && paso.resultado.is_some() && !failed;
    !paso.kept.is_empty() || read || drawn
}

/// The files a step that edits says it touches.
fn files_of(input: &Value) -> Vec<&str> {
    let several = input["archivos"].as_array().into_iter().flatten().map(|file| texto(file, "ruta"));
    let one = [texto(input, "file_path"), texto(input, "notebook_path")];
    let all: Vec<&str> = several.collect();
    let all = if all.is_empty() { one.to_vec() } else { all };
    all.into_iter().filter(|path| !path.is_empty()).collect()
}

impl Turn {
    /// The one that piece is in.
    pub fn of(pieces: &[Pieza], ix: usize) -> Self {
        let person = |piece: &Pieza| matches!(piece, Pieza::Persona { .. });
        let from = pieces[..=ix].iter().rposition(person).unwrap_or(0);
        let to = pieces[ix + 1..].iter().position(person).map_or(pieces.len(), |next| ix + 1 + next);
        let answer = (from..to).rev().find(|ix| matches!(pieces[*ix], Pieza::Respuesta { .. }));
        Self { pieces: from..to, answer }
    }

    /// Whether the focus view folds that piece away: steps, thinking and what was said along the way.
    pub fn folds(&self, pieces: &[Pieza], ix: usize) -> bool {
        match &pieces[ix] {
            Pieza::Paso(paso) => !shows_images(paso),
            Pieza::Pensado { .. } => pieces[ix].se_ve(),
            Pieza::Respuesta { .. } => self.answer != Some(ix),
            _ => false,
        }
    }

    /// The piece the turn's line goes on top of: the first of what the AI did. None if nothing folds.
    pub fn line_on(&self, pieces: &[Pieza]) -> Option<usize> {
        let mut all = self.pieces.clone();
        all.clone().any(|ix| self.folds(pieces, ix)).then_some(())?;
        all.find(|&ix| {
            let piece = &pieces[ix];
            piece.se_ve() && !matches!(piece, Pieza::Persona { .. }) && !piece.es_raya() && !piece.is_new_session()
        })
    }

    pub fn summary(&self, pieces: &[Pieza]) -> Summary {
        let mut summary = Summary::default();
        let mut files = HashSet::new();
        for piece in &pieces[self.pieces.clone()] {
            let Pieza::Paso(paso) = piece else { continue };
            summary.steps += 1;
            let failed = paso.resultado.as_ref().is_some_and(|end| end.error);
            if paso.resultado.as_ref().is_some_and(|end| end.error && !end.es_un_no()) {
                summary.failed += 1;
            }
            if !failed && describe(&paso.nombre, &paso.entrada).clase == Clase::Edicion {
                files.extend(files_of(&paso.entrada));
            }
        }
        summary.files = files.len();
        summary
    }

    /// Only for the turn under way. A step still running comes first; between two, the last one stays said.
    pub fn doing(&self, pieces: &[Pieza]) -> Doing {
        let said = |paso: &Paso| {
            let what = describe(&paso.nombre, &paso.entrada);
            Doing::Step(format!("{} {}", what.verbo, what.objeto).trim_end().to_string())
        };
        let all = &pieces[self.pieces.clone()];
        let running = all.iter().rev().find_map(|piece| match piece {
            Pieza::Paso(paso) if paso.resultado.is_none() => Some(paso),
            _ => None,
        });
        if let Some(paso) = running {
            return said(paso);
        }
        match all.iter().rfind(|piece| piece.se_ve()) {
            Some(Pieza::Pensado { acabado: false, .. }) => Doing::Thinking,
            Some(Pieza::Respuesta { acabada: false, .. }) => Doing::Writing,
            _ => all
                .iter()
                .rev()
                .find_map(|piece| if let Pieza::Paso(paso) = piece { Some(said(paso)) } else { None })
                .unwrap_or(Doing::Working),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::charla::{Fin, Hecho};

    fn person() -> Pieza {
        Pieza::Persona { texto: "Fix the menu".into(), imagenes: 0, cuando: None, numero: None, kept: vec![] }
    }

    fn says(done: bool) -> Pieza {
        Pieza::Respuesta { texto: "Looking".into(), acabada: done }
    }

    fn thinks(text: &str, done: bool) -> Pieza {
        Pieza::Pensado { texto: text.into(), acabado: done }
    }

    fn step(name: &str, input: Value, result: Option<bool>) -> Pieza {
        let resultado = result.map(|error| Fin { texto: "out".into(), error });
        Pieza::Paso(Paso { id: name.into(), nombre: name.into(), entrada: input, resultado, ayudante: vec![], kept: vec![] })
    }

    fn read(path: &str) -> Pieza {
        step("Read", json!({"file_path": path}), Some(false))
    }

    /// Which of them stay in sight.
    fn stays(pieces: &[Pieza]) -> Vec<usize> {
        (0..pieces.len()).filter(|&ix| pieces[ix].se_ve() && !Turn::of(pieces, ix).folds(pieces, ix)).collect()
    }

    #[test]
    fn a_turn_goes_from_one_message_to_the_next() {
        let pieces = [says(true), person(), read("a"), says(true), person(), says(true)];
        let turns = [0, 1, 3, 4, 5].map(|ix| Turn::of(&pieces, ix).pieces);
        assert_eq!(turns, [0..1, 1..4, 1..4, 4..6, 4..6]);
    }

    #[test]
    fn the_message_the_last_answer_and_what_needs_the_person_stay() {
        let pieces = [
            person(),
            says(true),
            thinks("The oven", true),
            read("a.rs"),
            Pieza::Aviso("Mind this".into()),
            Pieza::Lista(vec![("Bake".into(), Hecho::Hecho)]),
            step("Bash", json!({"command": "cargo test"}), Some(true)),
            says(true),
            Pieza::Error("It stopped".into()),
            Pieza::Resumido(String::new()),
        ];
        assert_eq!(stays(&pieces), [0, 4, 5, 7, 8, 9]);
        assert_eq!(Turn::of(&pieces, 0).line_on(&pieces), Some(1));
    }

    #[test]
    fn a_step_with_an_image_stays() {
        let mut with_one = step("mcp__a__b", json!({}), Some(false));
        if let Pieza::Paso(paso) = &mut with_one {
            paso.kept = vec!["one.png".into()];
        }
        let drawing = step("Write", json!({"file_path": "cake.svg"}), Some(false));
        let failed = step("Read", json!({"file_path": "no.png"}), Some(true));
        let pieces = [person(), read("cake.png"), with_one, failed, drawing];
        assert_eq!(stays(&pieces), [0, 1, 2, 4]);
    }

    #[test]
    fn a_turn_of_one_plain_step_folds_and_one_with_only_an_answer_has_no_line() {
        let pieces = [person(), read("a"), says(true), person(), says(true), person(), thinks("", true), says(true)];
        assert_eq!(Turn::of(&pieces, 0).line_on(&pieces), Some(1));
        assert_eq!(Turn::of(&pieces, 3).line_on(&pieces), None);
        // Thinking that left nothing to read is not something folded.
        assert_eq!(Turn::of(&pieces, 5).line_on(&pieces), None);
    }

    #[test]
    fn the_line_stays_on_the_same_piece_while_the_turn_grows() {
        let mut pieces = vec![person(), says(true)];
        pieces.push(step("Bash", json!({"command": "ls"}), None));
        let first = Turn::of(&pieces, 0).line_on(&pieces);
        pieces.extend([says(true), read("a"), says(false)]);
        assert_eq!((first, Turn::of(&pieces, 0).line_on(&pieces)), (Some(1), Some(1)));
        // What was said last is the one in sight.
        assert_eq!(stays(&pieces), [0, 5]);
    }

    #[test]
    fn a_line_from_the_app_does_not_carry_the_turns_line() {
        let pieces = [person(), Pieza::DeNuevo, read("a")];
        assert_eq!(Turn::of(&pieces, 0).line_on(&pieces), Some(2));
    }

    #[test]
    fn the_line_says_how_many_steps_files_and_failures() {
        let edit = |path: &str, result| step("Edit", json!({"file_path": path}), result);
        let pieces = [
            person(),
            edit("a.rs", Some(false)),
            edit("a.rs", Some(false)),
            edit("never.rs", Some(true)),
            step("Edit", json!({"archivos": [{"ruta": "b.rs"}, {"ruta": "c.rs"}]}), Some(false)),
            read("d.rs"),
        ];
        assert_eq!(Turn::of(&pieces, 0).summary(&pieces), Summary { steps: 5, files: 3, failed: 1 });
    }

    #[test]
    fn under_way_it_says_what_it_is_doing() {
        let doing = |pieces: &[Pieza]| Turn::of(pieces, 0).doing(pieces);
        let reads = || Doing::Step("Reads menu.md".into());
        assert_eq!(doing(&[person()]), Doing::Working);
        assert_eq!(doing(&[person(), thinks("", false)]), Doing::Thinking);
        assert_eq!(doing(&[person(), read("menu.md"), says(false)]), Doing::Writing);
        assert_eq!(doing(&[person(), read("menu.md")]), reads());
        // One still running is said even with something after it.
        assert_eq!(doing(&[person(), step("Read", json!({"file_path": "menu.md"}), None), says(true)]), reads());
    }
}
