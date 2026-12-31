use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::charla::{Paso, Pieza};

const NOW: u64 = 1_798_405_200;

fn under_way() -> Away {
    let mut away = Away::default();
    assert!(away.person_writes("Build the shop", false));
    away
}

fn well(answer: &str) -> Ended<'_> {
    Ended::Well { answer, tools: true, busy: false }
}

fn silent(answer: &str) -> Ended<'_> {
    Ended::Well { answer, tools: false, busy: false }
}

/// The turn ends like that, and what is due then is sent.
fn turn(away: &mut Away, ended: Ended) -> Result<Says, Off> {
    if let Some(off) = away.turn_ends(ended, NOW) {
        return Err(off);
    }
    let says = away.due(NOW + 100_000).expect("something is due");
    away.sent(says);
    Ok(says)
}

#[test]
fn only_the_last_line_alone_is_a_mark() {
    for answer in ["KIRI: DONE", "All in.\n\nKIRI: DONE\n\n", "x\n  **KIRI: DONE**  ", "`KIRI: DONE`", "**`KIRI: DONE`**"] {
        assert_eq!(mark(answer), Some(Mark::Done), "{answer}");
    }
    assert_eq!(mark("I cannot.\nKIRI: BLOCKED"), Some(Mark::Blocked));
    // A session started when the program was called Lup was asked for its marks, and may still end with one.
    assert_eq!((mark("LUP: DONE"), mark("**LUP: BLOCKED**")), (Some(Mark::Done), Some(Mark::Blocked)));
    for answer in ["KIRI: DONE.", "\"KIRI: DONE\"", "_KIRI: DONE!_", "Over.\n```\nKIRI: DONE\n```", "**\"KIRI: DONE\".**\n\n```"] {
        assert_eq!(mark(answer), Some(Mark::Done), "{answer}");
    }
    let not = ["", "KIRI: DONE\nand one thing more", "I will say KIRI: DONE", "kiri: done", "```", "KIRI:DONE", "> KIRI: DONE"];
    for answer in not {
        assert_eq!(mark(answer), None, "{answer}");
    }
}

#[test]
fn nothing_is_sent_until_there_is_a_goal_and_a_command_is_not_one() {
    let mut away = Away::default();
    assert_eq!(away.turn_ends(well("Hello"), NOW), None);
    assert_eq!(away.due(NOW + 100_000), None);
    for command in ["/compact", "/compact keep the plan", "/clear", "  "] {
        assert!(!away.person_writes(command, false), "{command}");
    }
    assert!(away.person_writes("", true), "an image can be the whole request");
    assert!(!away.person_writes("and this too", false), "the goal is the first one");
    assert!(under_way().note(Says::CarryOn, true, None, false).contains("Build the shop"));
}

#[test]
fn without_a_mark_it_carries_on_until_three_turns_go_without_a_tool() {
    let mut away = under_way();
    for round in 1..=20 {
        assert_eq!(turn(&mut away, well("Step done.")), Ok(Says::CarryOn), "{round}");
    }
    assert_eq!(away.rounds, 20);
    assert_eq!(turn(&mut away, silent("Shall I?")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, silent("Shall I?")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, well("Fine.")), Ok(Says::CarryOn), "one with a tool starts again");
    assert_eq!(turn(&mut away, silent("Shall I?")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, silent("Shall I?")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, silent("Shall I?")), Err(Off::Idle));
}

#[test]
fn waiting_for_what_it_started_is_not_standing_still() {
    let mut away = under_way();
    for _ in 0..10 {
        let waiting = Ended::Well { answer: "Waiting for them.", tools: false, busy: true };
        assert_eq!(turn(&mut away, waiting), Ok(Says::CarryOn));
    }
}

#[test]
fn done_is_checked_and_only_a_checked_done_ends_it() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
    // The check found something: back to work.
    assert_eq!(turn(&mut away, well("Fixed one more thing.")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check), "after other work it is checked again");
    assert_eq!(turn(&mut away, silent("All of it holds.\nKIRI: DONE")), Err(Off::Done));
}

#[test]
fn a_check_that_goes_on_by_itself_is_still_the_check() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
    // Its reviewer is still at it: the turn ends, and it goes on when the reviewer is back, before anything is sent.
    assert_eq!(away.turn_ends(Ended::Well { answer: "Reviewing.", tools: true, busy: true }, NOW), None);
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Err(Off::Done));
}

#[test]
fn ten_checks_and_it_stops_trying() {
    let mut away = under_way();
    for check in 1..10 {
        assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check), "{check}");
        assert_eq!(turn(&mut away, well("Not yet.")), Ok(Says::CarryOn), "{check}");
    }
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
    assert_eq!(turn(&mut away, well("Not yet.")), Err(Off::Checks));
    // Nor is an eleventh asked for when each check is taken up by something else.
    let mut away = under_way();
    for _ in 0..10 {
        assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
        assert_eq!(away.turn_ends(Ended::Well { answer: "Waiting.", tools: true, busy: true }, NOW), None);
        away.sent(Says::CarryOn);
    }
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Err(Off::Checks));
}

#[test]
fn blocked_twice_in_a_row_ends_it() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, well("KIRI: BLOCKED")), Ok(Says::Unblock));
    assert_eq!(turn(&mut away, well("There was something.")), Ok(Says::CarryOn));
    assert_eq!(turn(&mut away, well("KIRI: BLOCKED")), Ok(Says::Unblock), "not twice in a row");
    assert_eq!(turn(&mut away, silent("KIRI: BLOCKED")), Err(Off::Blocked));
}

#[test]
fn a_failure_is_tried_again_later_and_later_and_without_an_end() {
    let mut away = under_way();
    for (n, wait) in [30, 60, 120, 300, 600, 900, 900, 900].into_iter().chain([900; 300]).enumerate() {
        assert_eq!(away.turn_ends(Ended::Failed, NOW), None, "{n}");
        assert_eq!(away.due(NOW + wait - 1), None, "{n}");
        assert_eq!(away.due(NOW + wait), Some(Says::GoOn), "{n}");
        away.sent(Says::GoOn);
    }
    // One that ends well sets it to the start.
    assert_eq!(turn(&mut away, well("Back.")), Ok(Says::CarryOn));
    away.turn_ends(Ended::Failed, NOW);
    assert_eq!(away.due(NOW + 30), Some(Says::GoOn));
}

#[test]
fn a_limit_that_does_not_say_when_is_tried_every_quarter_of_an_hour() {
    let mut away = under_way();
    for _ in 0..5 {
        away.turn_ends(Ended::Blind, NOW);
        assert_eq!((away.due(NOW + 899), away.due(NOW + 900)), (None, Some(Says::GoOn)));
        away.sent(Says::GoOn);
    }
}

#[test]
fn cut_halfway_it_takes_up_what_it_was_on() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
    assert_eq!(turn(&mut away, Ended::Cut), Ok(Says::GoOn));
    let note = away.note(Says::GoOn, false, None, false);
    assert!(note.contains("You said it is done"), "{note}");
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Err(Off::Done));
}

#[test]
fn blocked_again_and_again_with_work_in_between_ends_it_too() {
    let mut away = under_way();
    for ask in 1..=5 {
        assert_eq!(turn(&mut away, well("KIRI: BLOCKED")), Ok(Says::Unblock), "{ask}");
        assert_eq!(turn(&mut away, well("There was something.")), Ok(Says::CarryOn), "{ask}");
    }
    assert_eq!(turn(&mut away, well("KIRI: BLOCKED")), Err(Off::Blocked));
}

#[test]
fn signed_out_it_tries_once_more_two_minutes_later() {
    let mut away = under_way();
    assert_eq!(away.turn_ends(Ended::SignedOut, NOW), None);
    assert_eq!((away.due(NOW + 119), away.due(NOW + 120)), (None, Some(Says::GoOn)));
    away.sent(Says::GoOn);
    assert_eq!(away.turn_ends(Ended::SignedOut, NOW), Some(Off::SignedOut));
    // With one that went well in between, it is the first time again.
    let mut away = under_way();
    away.turn_ends(Ended::SignedOut, NOW);
    assert_eq!(turn(&mut away, well("Back.")), Ok(Says::CarryOn));
    assert_eq!(away.turn_ends(Ended::SignedOut, NOW), None);
}

#[test]
fn twice_stopped_for_credits_without_knowing_the_reset_ends_it() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, Ended::Spent), Ok(Says::GoOn));
    assert_eq!(turn(&mut away, Ended::Failed), Ok(Says::GoOn), "something else in between does not clear it");
    assert_eq!(turn(&mut away, Ended::Spent), Err(Off::Credits));
    for between in [well("On the plan again."), Ended::Cut] {
        let mut away = under_way();
        turn(&mut away, Ended::Spent).unwrap();
        turn(&mut away, between).unwrap();
        assert_eq!(turn(&mut away, Ended::Spent), Ok(Says::GoOn));
    }
    let mut away = under_way();
    away.turn_ends(Ended::Spent, NOW);
    assert_eq!((away.due(NOW + 899), away.due(NOW + 900)), (None, Some(Says::GoOn)));
}

#[test]
fn every_five_failures_in_a_row_it_asks_for_a_fresh_session() {
    let mut away = under_way();
    for failure in 1..=12 {
        turn(&mut away, Ended::Failed).unwrap();
        assert_eq!(away.take_fresh(), failure % 5 == 0, "{failure}");
        assert!(!away.take_fresh(), "once");
    }
    // Not after good turns, nor for a limit that does not say when.
    let mut away = under_way();
    for _ in 0..4 {
        turn(&mut away, Ended::Failed).unwrap();
    }
    turn(&mut away, well("Back.")).unwrap();
    for ended in [Ended::Failed, Ended::Blind, Ended::Blind, Ended::Blind, Ended::Blind, Ended::Blind] {
        turn(&mut away, ended).unwrap();
        assert!(!away.take_fresh());
    }
}

#[test]
fn a_silent_turn_is_stuck_after_an_hour_or_three_inside_a_tool() {
    let after = |seconds| Duration::from_secs(seconds);
    assert!(!is_stuck(after(3_599), false, false) && is_stuck(after(3_600), false, false));
    assert!(!is_stuck(after(10_799), true, false) && is_stuck(after(10_800), true, false));
    // Waiting for an answer is not being silent.
    assert!(!is_stuck(after(90_000), false, true));
}

#[test]
fn what_is_left_running_is_waited_for_half_an_hour_and_a_minute_after_it_ends() {
    let after = |seconds| Duration::from_secs(seconds);
    assert!(waits_for_behind(true, after(1_799), None));
    assert!(!waits_for_behind(true, after(1_800), None));
    assert!(!waits_for_behind(false, after(0), None));
    assert!(waits_for_behind(false, after(5_000), Some(after(59))));
    assert!(!waits_for_behind(false, after(5_000), Some(after(60))));
}

#[test]
fn what_the_person_writes_drops_what_was_pending() {
    let mut away = under_way();
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check));
    away.turn_ends(well("Still looking."), NOW);
    assert!(!away.person_writes("Also a menu", false));
    // Their message goes, and until its turn ends there is nothing else to say.
    away.dropped();
    assert_eq!(turn(&mut away, well("KIRI: DONE")), Ok(Says::Check), "their words are not part of the check");
}

#[test]
fn a_fresh_session_is_told_where_the_goal_is_and_in_full_if_it_is_short() {
    let file = Path::new("C:/kiri/away/7.md");
    let long = format!("{}END", "é".repeat(7_000));
    let mut away = Away::default();
    away.person_writes(&long, false);
    let note = away.note(Says::CarryOn, true, Some(file), false);
    assert!(note.starts_with(rules()) && note.contains("C:/kiri/away/7.md") && !note.contains('é'), "{}", note.len());
    // Where reading it may be refused, or where it could not be kept, it goes in full.
    for note in [away.note(Says::CarryOn, true, Some(file), true), away.note(Says::CarryOn, true, None, false)] {
        assert!(note.contains(&long), "{}", note.len());
    }
    let short = away.note(Says::CarryOn, false, Some(file), false);
    assert!(!short.contains('é') && short.contains("KIRI: DONE") && short.len() < rules().len());
    let note = under_way().note(Says::CarryOn, true, Some(file), false);
    assert!(note.contains("C:/kiri/away/7.md") && note.contains("Build the shop"), "{note}");
}

#[test]
fn of_a_turn_the_last_thing_said_counts_if_nothing_was_done_after_it() {
    let said = |text: &str| Pieza::Respuesta { texto: text.into(), acabada: true };
    let step = || Pieza::Paso(Paso { id: "1".into(), nombre: "Bash".into(), entrada: json!({}), resultado: None, ayudante: vec![], kept: vec![] });
    let notice = || Pieza::Aviso("something".into());
    assert_eq!(of_turn(&[]), ("", false));
    assert_eq!(of_turn(&[said("a"), step(), said("b"), notice()]), ("b", true));
    assert_eq!(of_turn(&[said("KIRI: DONE"), step()]), ("", true));
    assert_eq!(of_turn(&[said("KIRI: DONE")]), ("KIRI: DONE", false));
    // A step `/away` refused did nothing: a turn of only those is no sign of going forward.
    let no = crate::motor::told::not_in_away(crate::motor::told::AwayNo::Push);
    let mut refused = step();
    if let Pieza::Paso(paso) = &mut refused {
        paso.resultado = Some(crate::charla::Fin { texto: no.into(), error: true });
    }
    assert_eq!(of_turn(&[refused.clone()]), ("", false));
    assert_eq!(of_turn(&[step(), refused]), ("", true));
}

#[test]
fn after_kiri_went_away_it_goes_on_with_its_goal_and_its_limits_do_not_start_again() {
    let mut before = under_way();
    for _ in 1..CHECKS {
        assert_eq!(turn(&mut before, well("KIRI: DONE")), Ok(Says::Check));
        assert_eq!(turn(&mut before, well("Not yet.")), Ok(Says::CarryOn));
    }
    assert_eq!(turn(&mut before, well("KIRI: DONE")), Ok(Says::Check));
    let counted = before.counted();
    assert_eq!((counted.rounds, counted.checks, counted.checking), (before.rounds, CHECKS, true));
    let mut after = Away::resumed("Build the shop".into(), counted.clone(), NOW);
    assert_eq!((after.goal(), after.rounds, after.counted()), (Some("Build the shop"), before.rounds, counted));
    // Told to go on at once, and the check that was cut is asked again.
    assert_eq!(after.due(NOW), Some(Says::GoOn));
    assert!(after.note(Says::GoOn, true, None, false).contains("check it"));
    after.sent(Says::GoOn);
    // That was the last check there is: not done after it, and it goes off.
    assert_eq!(after.turn_ends(well("Not yet."), NOW), Some(Off::Checks));
}
