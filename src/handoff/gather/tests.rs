//! What the note is made of, taken from a chat, from Claude's files and from git.

use std::time::Duration;

use serde_json::json;

use super::{from_files, from_git, from_pieces};
use crate::charla::{Fin, Hecho, Paso, Pieza};
use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};
use crate::volver::Tramo;
use crate::volver::antes::pruebas::{Casa, tu};

fn me(text: &str) -> Pieza {
    Pieza::Persona { texto: text.into(), imagenes: 0, cuando: None, numero: None, kept: vec![] }
}

fn you(text: &str) -> Pieza {
    Pieza::Respuesta { texto: text.into(), acabada: true }
}

fn plan(text: &str, approved: bool) -> Pieza {
    let resultado = Some(Fin { texto: String::new(), error: !approved });
    let entrada = json!({"plan": text});
    Pieza::Paso(Paso { id: text.into(), nombre: "ExitPlanMode".into(), entrada, resultado, ayudante: vec![], kept: vec![] })
}

#[test]
fn from_the_chat_it_takes_the_messages_the_plan_the_tasks_and_two_turns() {
    let tasks = |how| Pieza::Lista(vec![("Read".into(), how)]);
    let pieces = [
        me("forgotten"), you("forgotten too"), plan("old plan", true), tasks(Hecho::Pendiente), Pieza::DeNuevo,
        me("one"), you("a"), plan("the plan", true), tasks(Hecho::Pendiente), me("two"), you("b"), you("c"),
        plan("turned down", false), tasks(Hecho::Hecho), me("/compact"), me("three"),
        Pieza::Pensado { texto: "hm".into(), acabado: true }, you("d"),
    ];
    let facts = from_pieces(&pieces);
    assert_eq!(facts.said, ["one", "two", "three"]);
    assert_eq!(facts.plan.as_deref(), Some("the plan"));
    assert_eq!(facts.tasks, [("Read".to_string(), Hecho::Hecho)]);
    assert_eq!(facts.turns, [("two".to_string(), "b\n\nc".to_string()), ("three".into(), "d".into())]);
    assert!(from_pieces(&[]).said.is_empty() && from_pieces(&[you("alone")]).turns.is_empty());
}

#[test]
fn claudes_files_hold_what_the_chat_has_not_brought_up() {
    let house = Casa::nueva("handoff-said");
    let asks = |plan: &str| {
        json!({"type": "assistant", "uuid": "p", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": "ExitPlanMode", "input": {"plan": plan}}]}})
    };
    let answers = |error: bool| {
        json!({"type": "user", "uuid": "r", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok", "is_error": error}]}})
    };
    house.escribe("forgotten", &[tu("1", "forgotten")]);
    house.escribe("a", &[tu("2", "<system-reminder>a note</system-reminder>\n\ntwo"), asks("first plan"), answers(false), tu("3", "/compact")]);
    // A session that carries on from another one holds some of its messages again.
    house.escribe("b", &[tu("2", "two"), tu("4", "four"), asks("turned down"), answers(true)]);
    let side = json!({"type": "user", "uuid": "5", "isSidechain": true, "message": {"content": "an agent's"}});
    house.escribe("c", &[side, tu("6", "six")]);
    let donde = |session: &str| Some(house.sitio().join(format!("{session}.jsonl")));
    let before = [Tramo::entero("forgotten"), Tramo { sigue: true, ..Tramo::entero("a") }, Tramo::entero("b")];
    // "forgotten" ends in a start from nothing: a whole one that nothing carries on from.
    let before = [before[0].clone(), before[1].clone(), Tramo { sigue: true, ..before[2].clone() }];
    let (said, plan) = from_files(&donde, &before, Some("c"));
    assert_eq!(said, ["two", "four", "six"]);
    assert_eq!(plan.as_deref(), Some("first plan"));
    assert_eq!(from_files(&donde, &[], None), (vec![], None));
}

#[test]
fn git_says_the_branch_and_what_changed_also_what_is_new() {
    let base = repo_de_usar_y_tirar("handoff-state");
    pon(&base, "menu.md", "bread\n");
    guarda_todo(&base, "first");
    pon(&base, "menu.md", "rye\n");
    pon(&base, "new ñ.md", "new\n");
    let (branch, changes) = from_git(&base, Duration::from_secs(20));
    assert_eq!(branch.as_deref(), Some("main"));
    assert!(changes.contains("menu.md |") && changes.contains("new ñ.md"), "{changes}");
    let folder = Carpeta::nueva("handoff-state-no-git");
    assert_eq!(from_git(&folder, Duration::from_secs(20)), (None, String::new()));
}

/// As Claude writes a conversation cut from another: numbers of its own, and beside each the one it had.
#[test]
fn what_was_said_is_not_said_again_in_the_ones_cut_from_it() {
    let house = Casa::nueva("handoff-fork");
    let copied = |number: &str, was: &str, said: &str| {
        let mut line = tu(number, said);
        line["forkedFrom"] = json!({"sessionId": "old", "messageUuid": was});
        line
    };
    house.escribe("old", &[tu("1", "one"), tu("2", "two")]);
    house.escribe("fresh", &[tu("3", "three")]);
    house.escribe("cut", &[copied("a", "1", "one"), copied("b", "2", "two"), tu("c", "four")]);
    // And one cut from that one, which knows them by the numbers they had there.
    house.escribe("again", &[copied("d", "a", "one"), copied("e", "b", "two"), copied("f", "c", "four"), tu("g", "five")]);
    let file = |session: &str| Some(house.sitio().join(format!("{session}.jsonl")));
    let line = crate::handoff::Line { n: 1, ..Default::default() };
    let part = |session: &str| Tramo { refreshed: Some(line.clone()), ..Tramo::entero(session) };
    let before = [part("old"), part("fresh"), part("cut")];
    assert_eq!(from_files(&file, &before, Some("again")).0, ["one", "two", "three", "four", "five"]);
}
