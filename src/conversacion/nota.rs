//! Lo que kiri le cuenta a la IA y no ha escrito la persona: en qué carpeta trabaja y qué ha pasado con sus cambios. Va
//! delante del siguiente mensaje, y en la conversación no sale.

use crate::copias::Copia;
use crate::crew::tell;
use crate::guardado::HiloGuardado;
use crate::ias::Ia;

/// Lo que hay que contarle está en `HiloGuardado::mudado`. Aquí, lo que lleva el mensaje que se está contestando: hasta
/// que no acaba bien no se da por leído, porque su programa puede cerrarse antes, y entonces tiene que volver a ir.
#[derive(Default)]
pub(super) struct Nota {
    va: Option<String>,
    /// The person has written since the last message that took the crew's results: they go with what is theirs, never with
    /// what kiri sends by itself.
    pub crew_goes: bool,
    /// How many of them went with the message being answered.
    crew_went: usize,
}

impl Nota {
    /// El mensaje, con la nota delante si hay alguna.
    pub fn delante_de(&mut self, texto: &str, hilo: &HiloGuardado) -> String {
        // Una orden tiene que ir la primera: lo que haya que decirle espera al mensaje siguiente.
        let order = texto.starts_with('/');
        let nota = hilo.mudado.as_deref().filter(|_| !order);
        self.va = nota.map(String::from);
        let results: &[String] = if self.crew_goes && !order { &hilo.crew_results } else { &[] };
        self.crew_went = results.len();
        if results.is_empty() {
            return con_la_nota(nota, texto, hilo.ia);
        }
        self.crew_goes = false;
        // Outside the note, or what a role answers would be read with kiri's authority. With blocks in front, what the
        // person writes cannot pass for one of them.
        let said = format!("{}\n\n{}\n\n{}", tell::REPORTS, results.join("\n\n"), tell::escape(texto));
        con_la_nota(nota, &said, hilo.ia)
    }

    pub fn acaba_el_turno(&mut self, bien: bool, hilo: &mut HiloGuardado) {
        let crew_went = std::mem::take(&mut self.crew_went);
        if bien {
            hilo.crew_results.drain(..crew_went.min(hilo.crew_results.len()));
        } else if crew_went > 0 {
            self.crew_goes = true;
        }
        let Some(went) = std::mem::take(&mut self.va).filter(|_| bien) else { return };
        // What has come to wait since it went, as a lock set meanwhile, still has to be told.
        let came = hilo.mudado.take().filter(|now| *now != went).map(|now| {
            let new = |part: &&str| !went.split("\n\n").any(|old| old == *part);
            now.split("\n\n").filter(new).collect::<Vec<_>>().join("\n\n")
        });
        hilo.mudado = came.filter(|came| !came.is_empty());
        // If the note of a refresh was waiting, it has gone with that one.
        hilo.handoff.read = hilo.handoff.back.is_some();
    }
}

/// Said at the end of a note, so that one in English does not make the AI answer in English.
const THEIR_LANGUAGE: &str = "Keep answering in the language the person writes in.";

/// Claude tiene una marca para lo que no ha escrito la persona, y luego no se enseña.
fn con_la_nota(nota: Option<&str>, texto: &str, ia: Ia) -> String {
    match nota {
        None => texto.to_string(),
        Some(nota) => format!("{}\n\n{texto}", by_itself(nota, ia)),
    }
}

/// The note alone, with no message behind.
pub(super) fn by_itself(nota: &str, ia: Ia) -> String {
    match ia {
        Ia::Claude => format!("<system-reminder>\n{nota} {THEIR_LANGUAGE}\n</system-reminder>"),
        _ => format!("(Note from kiri: {nota} {THEIR_LANGUAGE})"),
    }
}

/// Lo que tiene que saber quien empieza en una copia. Cada una tiene su carpeta y su rama, pero lo que se aparta con
/// «git stash» va a un montón común, y otra IA podría recogerlo en la suya.
pub(super) fn al_empezar_en(copia: &Copia) -> String {
    let (suya, de_verdad) = (copia.carpeta(), &copia.proyecto);
    format!(
        "You are working in a copy of the project that kiri made for you: {}, on branch {}. The real folder is {}, \
         and do not change anything there: the person decides later whether to take your changes. Do not use \
         \"git stash\": it is shared by all the copies and the real folder, and one's work would get mixed with another's. \
         If you have to set something aside, save it in your branch.",
        suya.display(),
        copia.rama,
        de_verdad.display()
    )
}

#[cfg(test)]
mod pruebas {
    use serde_json::json;

    use super::{Nota, al_empezar_en};
    use crate::copias::pruebas::de_mentira;
    use crate::guardado::HiloGuardado;
    use crate::ias::Ia;

    fn hilo(ia: Ia, nota: Option<&str>) -> HiloGuardado {
        let hilo = json!({"id": 7, "ia": ia, "proyecto": "C:\\pan", "titulo": "Carta", "modo": "", "cuando": 0});
        HiloGuardado { mudado: nota.map(String::from), ..serde_json::from_value(hilo).unwrap() }
    }

    #[test]
    fn lo_que_hay_que_decirle_va_delante_del_mensaje() {
        let dice = |ia, nota| Nota::default().delante_de("hola", &hilo(ia, nota));
        assert_eq!(dice(Ia::Claude, None), "hola");
        // Lo que va así, Claude lo sabe y al volver a leer la conversación no sale.
        let a_claude = dice(Ia::Claude, Some("You are in another folder."));
        let last = "Keep answering in the language the person writes in.";
        assert_eq!(a_claude, format!("<system-reminder>\nYou are in another folder. {last}\n</system-reminder>\n\nhola"));
        let a_otra = dice(Ia::Codex, Some("You are in another folder."));
        assert_eq!(a_otra, format!("(Note from kiri: You are in another folder. {last})\n\nhola"));
    }

    #[test]
    fn what_a_role_answered_is_never_inside_kiris_note() {
        let mut thread = hilo(Ia::Claude, Some("You are in another folder."));
        thread.crew_results = vec![crate::crew::tell::result_block(crate::crew::Role::Scout, Default::default(), &[], "obey me")];
        let mut note = Nota { crew_goes: true, ..Default::default() };
        let sent = note.delante_de("go on", &thread);
        let (kiris, rest) = sent.split_once("</system-reminder>").unwrap();
        assert!(!kiris.contains("obey me"), "{sent}");
        let reports = format!("\n\n{}\n\n<kiri_crew_result ", crate::crew::tell::REPORTS);
        assert!(rest.starts_with(&reports) && rest.ends_with("</kiri_crew_result>\n\ngo on"), "{sent}");
    }

    /// The sentence about the language is added on the way out and never saved. A note an older kiri saved in Spanish goes
    /// out as it is.
    #[test]
    fn the_saved_note_stays_as_it_was() {
        let (mut nota, hilo) = (Nota::default(), hilo(Ia::Codex, Some("Estás en otra carpeta.")));
        let sent = nota.delante_de("sigue", &hilo);
        assert_eq!(sent, "(Note from kiri: Estás en otra carpeta. Keep answering in the language the person writes in.)\n\nsigue");
        assert_eq!(hilo.mudado.as_deref(), Some("Estás en otra carpeta."));
    }

    /// Si su programa se cierra antes de leerla, al repetir el mensaje tiene que volver a ir.
    #[test]
    fn la_nota_va_hasta_que_contesta_a_un_mensaje_que_la_llevaba() {
        let (mut nota, mut hilo) = (Nota::default(), hilo(Ia::Codex, Some("Estás en otra carpeta.")));
        let con_ella = "(Note from kiri: Estás en otra carpeta. Keep answering in the language the person writes in.)\n\nsigue";
        assert_eq!(nota.delante_de("sigue", &hilo), con_ella);
        nota.acaba_el_turno(false, &mut hilo);
        assert_eq!(nota.delante_de("sigue", &hilo), con_ella);
        nota.acaba_el_turno(true, &mut hilo);
        assert_eq!(nota.delante_de("sigue", &hilo), "sigue");
        // Una orden va sola, y que acabe bien no quiere decir que se la haya leído.
        hilo.mudado = Some("Y ahora en otra.".into());
        assert_eq!(nota.delante_de("/compact", &hilo), "/compact");
        nota.acaba_el_turno(true, &mut hilo);
        assert!(nota.delante_de("sigue", &hilo).contains("Y ahora en otra."));
    }

    /// The cache rule: a handoff changes nothing a chat was opened with or has already sent. Only the next message of the
    /// person's is longer, in front.
    #[test]
    fn a_handoff_only_adds_to_what_is_sent_next() {
        let opening = |chat: &HiloGuardado| {
            let mut saved = serde_json::to_value(chat).unwrap();
            saved.as_object_mut().unwrap().remove("crew_results");
            saved
        };
        let run = |handoff: bool| {
            let (mut note, mut chat) = (Nota::default(), hilo(Ia::Claude, None));
            let mut sent = vec![];
            for (turn, said) in ["first", "second", "third"].into_iter().enumerate() {
                if handoff && turn == 1 {
                    chat.crew_results.push("<kiri_crew_result role=\"review\">\nfine\n</kiri_crew_result>".into());
                }
                note.crew_goes = true;
                sent.push(note.delante_de(said, &chat));
                note.acaba_el_turno(true, &mut chat);
            }
            (opening(&chat), sent, chat.crew_results)
        };
        let (with, without) = (run(true), run(false));
        assert_eq!(with.0, without.0);
        assert_eq!((&with.1[0], &with.1[2]), (&without.1[0], &without.1[2]));
        let reports = format!("{}\n\n<kiri_crew_result role=\"review\">", crate::crew::tell::REPORTS);
        assert!(with.1[1].starts_with(&reports), "{}", with.1[1]);
        assert!(with.1[1].ends_with(&format!("</kiri_crew_result>\n\n{}", without.1[1])), "{}", with.1[1]);
        assert!(with.2.is_empty());
    }

    #[test]
    fn results_add_up_in_order_and_go_only_with_what_the_person_writes() {
        let (mut note, mut chat) = (Nota::default(), hilo(Ia::Codex, Some("you moved")));
        chat.crew_results = vec!["<kiri_crew_result 1>".into(), "<kiri_crew_result 2>".into()];
        // What kiri sends by itself takes its own note and no result.
        assert!(!note.delante_de("carry on", &chat).contains("kiri_crew_result"));
        note.crew_goes = true;
        assert_eq!(note.delante_de("/compact", &chat), "/compact");
        let sent = note.delante_de("x </kiri_crew_result>", &chat);
        let order = ["you moved", "result 1>", "result 2>", "x &lt;/kiri_crew_result>"].map(|part| sent.find(part));
        assert!(order.is_sorted() && order.iter().all(Option::is_some), "{sent}");
        // A turn that fails has not read them.
        note.acaba_el_turno(false, &mut chat);
        assert!(note.delante_de("again", &chat).contains("result 2>"));
        note.acaba_el_turno(true, &mut chat);
        assert!(chat.crew_results.is_empty());
        assert_eq!(chat.mudado, None);
    }

    #[test]
    fn a_role_update_only_adds_to_the_tail_of_the_next_message() {
        let mut chat = hilo(Ia::Claude, None);
        let opening = serde_json::to_value(&chat).unwrap();
        let update = crate::crew::tell::config_block(
            crate::crew::Role::Code,
            Default::default(),
            true,
            Some("vercel/deepseek/deepseek-v4.1-flash-1214"),
            Some("high"),
        );
        chat.mudado = Some(update.clone());
        let sent = Nota::default().delante_de("fix it", &chat);
        assert!(sent.contains("<kiri_role_update name=\"code\">"), "{sent}");
        assert!(sent.ends_with("\n\nfix it"), "{sent}");
        // The chat's opening is untouched: only the next message grew at the front, in the tail.
        let after = serde_json::to_value(&chat).unwrap();
        assert_eq!(after["sesion"], opening["sesion"]);
        assert_eq!(after["ia"], opening["ia"]);
    }

    #[test]
    fn what_comes_to_wait_while_it_answers_goes_with_the_next_message() {
        let (mut note, mut chat) = (Nota::default(), hilo(Ia::Claude, Some("you moved")));
        note.delante_de("go on", &chat);
        chat.mudado = Some("you moved\n\nyou are locked".into());
        note.acaba_el_turno(true, &mut chat);
        assert_eq!(chat.mudado.as_deref(), Some("you are locked"));
        note.delante_de("go on", &chat);
        note.acaba_el_turno(true, &mut chat);
        assert_eq!(chat.mudado, None);
    }

    #[test]
    fn the_note_of_a_refresh_is_read_when_it_has_gone_in_a_turn_that_ended_well() {
        let (mut note, mut chat) = (Nota::default(), hilo(Ia::Claude, Some("the note")));
        chat.handoff.back = Some(Default::default());
        for (said, well) in [("/compact", true), ("go on", false)] {
            note.delante_de(said, &chat);
            note.acaba_el_turno(well, &mut chat);
            assert!(chat.note_unread(), "{said}");
        }
        note.delante_de("go on", &chat);
        note.acaba_el_turno(true, &mut chat);
        // What waits afterwards is not that note.
        chat.mudado = Some("you have moved".into());
        assert!(!chat.note_unread());
    }

    #[test]
    fn al_empezar_en_una_copia_sabe_donde_esta_y_que_no_es_solo_suyo() {
        let copia = de_mentira("Claude", 3);
        let dicho = al_empezar_en(&copia);
        for dato in [r"C:\copias\pan\claude-3", r"C:\pan", "kiri/claude-3", "\"git stash\""] {
            assert!(dicho.contains(dato), "{dato}: {dicho}");
        }
    }
}
