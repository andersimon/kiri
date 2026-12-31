//! All that happens before a new session is opened, together.

use std::fs;

use super::{Job, prepare, record};
use crate::charla::Pieza;
use crate::handoff::checkpoint::Checkpoint;
use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};

fn job(project: &std::path::Path, data: &std::path::Path) -> Job {
    let said = Pieza::Persona { texto: "the second one is the blue one".into(), imagenes: 0, cuando: None, numero: None, kept: vec![] };
    let answer = Pieza::Respuesta { texto: "Noted.".into(), acabada: true };
    Job { project: project.into(), thread: 3, pieces: vec![said, answer], claude: None, data: data.into(), ai: "Claude".into() }
}

#[test]
fn it_leaves_the_checkpoint_the_files_and_the_note() {
    let base = repo_de_usar_y_tirar("handoff-prepare");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, "menu.md", "rye\n");
    let data = Carpeta::nueva("handoff-prepare-data");
    let done = prepare(job(&base, &data)).unwrap();
    let name = done.checkpoint.unwrap();
    for what in [&name, "the second one is the blue one", "Noted.", "menu.md |", "main", ".kiri/handoff/3/1/"] {
        assert!(done.note.contains(what), "{what}:\n{}", done.note);
    }
    assert_eq!(done.n, 1);
    assert!(fs::read_to_string(base.join(".kiri/handoff/3/1/said.md")).unwrap().contains("the blue one"));
    let kept: Checkpoint = serde_json::from_slice(&fs::read(record(&data, 3, 1)).unwrap()).unwrap();
    assert!(kept.commit.starts_with(&name));
    assert_eq!(prepare(job(&base, &data)).unwrap().n, 2);
}

/// A chat brought over from when the program was called Lup has its refreshes noted in `.lup/handoff` and in the data
/// folder. The next one takes a number none of them has: with one of theirs, the way back to it would be written over.
#[test]
fn the_numbers_of_the_refreshes_made_in_lup_are_not_taken_again() {
    let base = repo_de_usar_y_tirar("handoff-prepare-of-lup");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, ".lup/handoff/.gitignore", "*\n");
    pon(&base, ".lup/handoff/3/2/note.md", "Lup's note\n");
    let data = Carpeta::nueva("handoff-prepare-of-lup-data");
    assert_eq!(prepare(job(&base, &data)).unwrap().n, 3);
    // And the records that came with the data folder, also with their notes gone.
    pon(&data, "handoff/3/7.json", "{}");
    assert_eq!(prepare(job(&base, &data)).unwrap().n, 8);
    assert_eq!(fs::read(record(&data, 3, 7)).unwrap(), b"{}");
    assert_eq!(fs::read_to_string(base.join(".lup/handoff/3/2/note.md")).unwrap(), "Lup's note\n");
}

#[test]
fn without_git_there_is_a_note_and_no_checkpoint_and_with_a_broken_git_nothing() {
    let folder = Carpeta::nueva("handoff-prepare-no-git");
    let data = Carpeta::nueva("handoff-prepare-no-git-data");
    let done = prepare(job(&folder, &data)).unwrap();
    assert_eq!((done.checkpoint, done.n), (None, 1));
    assert!(folder.join(".kiri/handoff/3/1/note.md").is_file());
    let broken = Carpeta::nueva("handoff-prepare-broken");
    pon(&broken, ".git", "gitdir: nowhere\n");
    assert!(prepare(job(&broken, &data)).is_err());
    assert!(!broken.join(".kiri").exists());
}
