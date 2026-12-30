//! Every condition of the refresh, one by one.

use super::{LIMITS, Mode, Moment, Setting, Since, What, asks_midway, goes_ahead, possible, what};

fn ready() -> Moment {
    Moment { can: true, fill: Some(50), talked: true, ended_well: true, ..Moment::default() }
}

fn by(mode: Mode) -> Setting {
    Setting { mode, ..Setting::default() }
}

/// Chosen by the person: it is not the default.
fn by_itself() -> Setting {
    by(Mode::ByItself)
}

fn does(now: Moment) -> What {
    what(by_itself(), &now)
}

#[test]
fn it_asks_from_fifty_unless_changed() {
    assert_eq!(Setting::default(), Setting { mode: Mode::AskMe, limit: 50, whole_room: false });
    assert_eq!(Mode::default(), Mode::AskMe);
    assert_eq!(LIMITS, [30, 40, 50, 60]);
    assert_eq!(what(Setting::default(), &ready()), What::Ask);
    assert_eq!(does(ready()), What::Refresh);
    assert_eq!(does(Moment { fill: Some(49), ..ready() }), What::Nothing);
    assert_eq!(does(Moment { fill: Some(97), ..ready() }), What::Refresh);
    assert_eq!(what(Setting { limit: 60, ..by_itself() }, &Moment { fill: Some(59), ..ready() }), What::Nothing);
    assert_eq!(what(Setting { limit: 30, ..by_itself() }, &Moment { fill: Some(31), ..ready() }), What::Refresh);
}

#[test]
fn with_away_on_it_does_not_stop_to_ask() {
    let away = Moment { away: true, ..ready() };
    assert_eq!(what(Setting::default(), &away), What::Refresh);
    // Nor does a "Not now" from before hold it.
    assert_eq!(what(Setting::default(), &Moment { dismissed: Some(50), ..away }), What::Refresh);
    assert!(goes_ahead(Setting::default(), &away, false));
    let long = Moment { working: true, ended_well: false, ..away };
    assert!(asks_midway(Setting::default(), &long));
    // "Never" is still never, and the rest of the conditions still hold.
    assert_eq!(what(by(Mode::Never), &away), What::Nothing);
    assert!(!asks_midway(by(Mode::Never), &long));
    assert_eq!(what(Setting::default(), &Moment { fill: Some(49), ..away }), What::Nothing);
    assert_eq!(what(Setting::default(), &Moment { asking: true, ..away }), What::Nothing);
}

#[test]
fn never_with_anything_under_way() {
    let under_way: [(&str, fn(&mut Moment)); 7] = [
        ("working", |now| now.working = true),
        ("a message waiting", |now| now.waiting = true),
        ("a permission or a question", |now| now.asking = true),
        ("something in the background", |now| now.background = true),
        ("helpers working", |now| now.helpers = true),
        ("a move or a go back", |now| now.moving = true),
        ("open in another program", |now| now.elsewhere = true),
    ];
    for (name, set) in under_way {
        let mut now = ready();
        set(&mut now);
        for mode in Mode::ALL {
            assert_eq!(what(by(mode), &now), What::Nothing, "{name}");
            assert!(!possible(by(mode), &now), "{name}");
        }
    }
}

#[test]
fn only_at_the_end_of_a_turn_that_ended_well() {
    let now = Moment { ended_well: false, ..ready() };
    assert_eq!(does(now), What::Nothing);
    // By hand it can still be done.
    assert!(possible(by_itself(), &now));
}

#[test]
fn only_where_it_can_be_done() {
    for now in [Moment { can: false, ..ready() }, Moment { fill: None, ..ready() }, Moment { talked: false, ..ready() }] {
        assert_eq!(does(now), What::Nothing);
        assert!(!possible(by_itself(), &now));
    }
}

#[test]
fn ask_me_asks_and_never_does_nothing_by_itself() {
    assert_eq!(what(by(Mode::AskMe), &ready()), What::Ask);
    assert_eq!(what(by(Mode::Never), &ready()), What::Nothing);
    // The word beside the ring is there whatever was chosen, from the limit on.
    for mode in Mode::ALL {
        assert!(possible(by(mode), &ready()));
        assert!(!possible(by(mode), &Moment { fill: Some(49), ..ready() }));
    }
}

#[test]
fn not_again_until_two_turns_and_fifteen_points() {
    let after = |turns, first, fill| {
        does(Moment { since: Some(Since { turns, first }), fill: Some(fill), ..ready() })
    };
    // A fresh session that already starts high must not go round and round.
    assert_eq!(after(0, Some(55), 55), What::Nothing);
    assert_eq!(after(1, Some(20), 90), What::Nothing);
    assert_eq!(after(2, Some(45), 59), What::Nothing);
    assert_eq!(after(2, Some(45), 60), What::Refresh);
    assert_eq!(after(9, Some(4), 50), What::Refresh);
    assert_eq!(after(9, None, 90), What::Nothing);
    // And it still has to be over the limit.
    assert_eq!(after(2, Some(4), 30), What::Nothing);
}

#[test]
fn not_now_lasts_until_it_has_grown_fifteen_points_more() {
    let asked = |fill| what(by(Mode::AskMe), &Moment { dismissed: Some(52), fill: Some(fill), ..ready() });
    assert_eq!(asked(52), What::Nothing);
    assert_eq!(asked(66), What::Nothing);
    assert_eq!(asked(67), What::Ask);
    // It is only about being asked: by itself it goes on, and by hand too.
    let now = Moment { dismissed: Some(52), ..ready() };
    assert_eq!(does(now), What::Refresh);
    assert!(possible(by(Mode::AskMe), &now));
}

#[test]
fn one_that_has_started_goes_ahead_only_while_it_still_could() {
    // By itself: all that started it has to hold still, the choice too.
    assert!(goes_ahead(by_itself(), &ready(), false));
    for mode in [Mode::AskMe, Mode::Never] {
        assert!(!goes_ahead(by(mode), &ready(), false), "the choice was changed while it was being prepared");
    }
    assert!(!goes_ahead(Setting { limit: 60, ..by_itself() }, &ready(), false));
    assert!(!goes_ahead(by_itself(), &Moment { ended_well: false, ..ready() }, false));
    // By hand: whatever was chosen and however full, with nothing under way.
    for mode in Mode::ALL {
        assert!(goes_ahead(by(mode), &Moment { fill: Some(3), ended_well: false, ..ready() }, true));
    }
    for by_hand in [false, true] {
        assert!(!goes_ahead(by_itself(), &Moment { asking: true, ..ready() }, by_hand));
        assert!(!goes_ahead(by_itself(), &Moment { waiting: true, ..ready() }, by_hand));
    }
}

#[test]
fn an_older_memory_file_still_loads_and_an_unknown_choice_is_the_default() {
    let read = |json: &str| serde_json::from_str::<Setting>(json);
    assert_eq!(read("{}").unwrap(), Setting::default());
    // What was chosen, or saved while it was the default, is kept as it is.
    assert_eq!(read(r#"{"mode":"ByItself","limit":50}"#).unwrap().mode, Mode::ByItself);
    assert_eq!(read(r#"{"limit":30}"#).unwrap(), Setting { limit: 30, ..Setting::default() });
    assert_eq!(read(r#"{"mode":"Never","limit":60}"#).unwrap(), Setting { mode: Mode::Never, limit: 60, whole_room: false });
    let saved = serde_json::to_string(&Setting { mode: Mode::AskMe, limit: 40, whole_room: true }).unwrap();
    assert_eq!(read(&saved).unwrap(), Setting { mode: Mode::AskMe, limit: 40, whole_room: true });
    let memory: crate::guardado::Memoria = serde_json::from_str(r#"{"letra": 17.0, "avisa_al": 30}"#).unwrap();
    assert_eq!((memory.refresh, memory.letra), (Setting::default(), 17.));
    let newer: crate::guardado::Memoria = serde_json::from_str(r#"{"refresh": {"mode": "Sometimes"}, "letra": 16.0}"#).unwrap();
    assert_eq!((newer.refresh, newer.letra), (Setting::default(), 16.));
}

#[test]
fn in_the_middle_of_a_turn_it_is_asked_when_it_would_be_refreshed_at_its_end() {
    let long = Moment { working: true, ended_well: false, ..ready() };
    assert!(asks_midway(by_itself(), &long));
    assert!(!asks_midway(by_itself(), &ready()), "with no turn there is nothing to stop");
    assert!(!asks_midway(by_itself(), &Moment { fill: Some(49), ..long }));
    for mode in [Mode::AskMe, Mode::Never] {
        assert!(!asks_midway(by(mode), &long));
    }
    let under_way: [fn(&mut Moment); 6] = [
        |now| now.waiting = true,
        |now| now.asking = true,
        |now| now.background = true,
        |now| now.helpers = true,
        |now| now.moving = true,
        |now| now.elsewhere = true,
    ];
    for set in under_way {
        let mut now = long;
        set(&mut now);
        assert!(!asks_midway(by_itself(), &now));
    }
}

#[test]
fn a_turn_ended_on_request_needs_no_other_but_it_does_need_to_have_grown() {
    let after = |first, fill| Moment { on_request: true, since: Some(Since { turns: 1, first }), fill: Some(fill), ..ready() };
    assert_eq!(does(after(Some(20), 50)), What::Refresh);
    assert_eq!(does(after(Some(45), 59)), What::Nothing);
    assert_eq!(does(after(None, 90)), What::Nothing);
    // The same that is asked of it before asking.
    let long = |first, fill| Moment { working: true, on_request: false, ..after(first, fill) };
    assert!(asks_midway(by_itself(), &long(Some(20), 50)) && !asks_midway(by_itself(), &long(Some(45), 59)));
}
