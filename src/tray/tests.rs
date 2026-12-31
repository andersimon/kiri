use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use super::*;

#[test]
fn what_closing_does() {
    let stands = |under_way, cuts| Stands { under_way, cuts };
    let (nothing, work, unsaved, waits) = (stands(false, false), stands(true, true), stands(false, true), stands(true, false));
    for (asked, on_close, stands, does_that) in [
        // With nothing under way X closes kiri as ever, asking only for what would be lost.
        (Asked::Button, OnClose::Tray, nothing, Does::Close),
        (Asked::Button, OnClose::Tray, unsaved, Does::Ask),
        // With something working or waiting it goes to the tray, unsaved files or not: hiding loses nothing.
        (Asked::Button, OnClose::Tray, work, Does::Hide),
        // Something under way with nothing to name, as files being put back: hiding does not stop it.
        (Asked::Button, OnClose::Tray, waits, Does::Hide),
        (Asked::Button, OnClose::Ask, nothing, Does::Close),
        (Asked::Button, OnClose::Ask, unsaved, Does::Ask),
        (Asked::Button, OnClose::Ask, work, Does::Ask),
        (Asked::Button, OnClose::Ask, waits, Does::Close),
        // "Quit" never hides.
        (Asked::Quit, OnClose::Tray, nothing, Does::Close),
        (Asked::Quit, OnClose::Tray, unsaved, Does::Ask),
        (Asked::Quit, OnClose::Tray, work, Does::Ask),
        (Asked::Quit, OnClose::Tray, waits, Does::Close),
        (Asked::Quit, OnClose::Ask, work, Does::Ask),
    ] {
        assert_eq!(does(asked, on_close, stands), does_that, "{asked:?} {on_close:?} {stands:?}");
    }
}

#[test]
fn the_tooltip_counts_who_works_and_who_waits_for_you() {
    for (working, waiting, english, spanish) in [
        (0, 0, "kiri: nothing working", "kiri: nada en marcha"),
        (1, 0, "kiri: 1 working", "kiri: 1 trabajando"),
        (2, 1, "kiri: 2 working, 1 waiting for you", "kiri: 2 trabajando, 1 te espera"),
        (0, 1, "kiri: 1 waiting for you", "kiri: 1 te espera"),
        (0, 3, "kiri: 3 waiting for you", "kiri: 3 te esperan"),
        (12, 4, "kiri: 12 working, 4 waiting for you", "kiri: 12 trabajando, 4 te esperan"),
    ] {
        assert_eq!(tip_in("en", working, waiting), english);
        assert_eq!(tip_in("es", working, waiting), spanish);
        // Windows cuts a longer one.
        assert!(tip_in("es", working, waiting).chars().count() < 128);
    }
}

#[test]
fn the_end_of_away_is_told_only_when_nothing_else_tells_it() {
    use Estado::*;
    for (was, is, state, told) in [
        (true, false, Quieta, true),
        (true, false, Duerme, true),
        // Said already by the change of state.
        (true, false, Lista, false),
        (true, false, Fallo, false),
        (true, false, Espera, false),
        // Turned off in the middle of a turn, which is told when it ends.
        (true, false, Trabaja, false),
        // Between rounds, and chats that never had it.
        (true, true, Quieta, false),
        (false, false, Quieta, false),
        (false, true, Quieta, false),
    ] {
        assert_eq!(ends_quietly(was, is, state), told, "{was} {is} {state:?}");
    }
}

#[derive(Default)]
struct Written(RefCell<Vec<String>>, Cell<bool>);

impl Desk for Written {
    fn window(&self, window: isize, seen: bool, in_front: bool) {
        self.0.borrow_mut().push(format!("window {window} seen {seen} in front {in_front}"));
    }

    fn icon(&self, tip: Option<&str>) -> bool {
        self.0.borrow_mut().push(format!("icon {}", tip.unwrap_or("none")));
        !self.1.get()
    }

    fn minimise(&self, window: isize) {
        self.0.borrow_mut().push(format!("minimise {window}"));
    }
}

impl Written {
    fn takes(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

#[test]
fn hidden_the_window_has_an_icon_in_its_place_which_keeps_up() {
    let (desk, mut place) = (Written::default(), Place::default());
    // In sight there is no icon to tell.
    place.says(&desk, "kiri: 1 working".into());
    assert_eq!(desk.takes(), Vec::<String>::new());
    place.hides(&desk, 7, "kiri: 2 working".into());
    assert!(place.hidden());
    // The icon first: the window is never gone with nothing in its place.
    assert_eq!(desk.takes(), ["icon kiri: 2 working", "window 7 seen false in front false"]);
    // Asked again each time, as Explorer can lose it; the window stays as it is.
    place.says(&desk, "kiri: 2 working".into());
    assert_eq!(desk.takes(), ["icon kiri: 2 working"]);
    place.says(&desk, "kiri: nothing working".into());
    assert_eq!(desk.takes(), ["icon kiri: nothing working"]);
    assert!(place.shows(&desk, 7, true));
    assert!(!place.hidden());
    assert_eq!(desk.takes(), ["window 7 seen true in front true", "icon none"]);
    // Asked to show itself while in sight, it only comes to the front.
    assert!(!place.shows(&desk, 7, true));
    assert_eq!(desk.takes(), ["window 7 seen true in front true"]);
    // Hidden again, it says it all again.
    place.hides(&desk, 7, "kiri: 2 working".into());
    assert_eq!(desk.takes().len(), 2);
}

#[test]
fn an_icon_windows_refuses_leaves_the_window_in_the_taskbar_until_it_takes_it() {
    let (desk, mut place) = (Written::default(), Place::default());
    desk.1.set(true);
    place.hides(&desk, 7, "kiri: 1 working".into());
    assert!(!place.hidden() && place.waits(), "never out of sight with nothing in its place");
    assert_eq!(desk.takes(), ["icon kiri: 1 working", "minimise 7"]);
    place.says(&desk, "kiri: 1 working".into());
    assert_eq!(desk.takes(), ["icon kiri: 1 working"], "it goes on trying");
    desk.1.set(false);
    place.says(&desk, "kiri: 1 working".into());
    assert!(place.hidden() && !place.waits());
    assert_eq!(desk.takes(), ["icon kiri: 1 working", "window 7 seen false in front false"]);
    // Lost while hidden, as when Explorer starts again and will not have it back yet.
    desk.1.set(true);
    place.says(&desk, "kiri: nothing working".into());
    assert!(!place.hidden() && place.waits());
    assert_eq!(desk.takes(), ["icon kiri: nothing working", "minimise 7"]);
    // The person brings it back: no more trying, and no icon turns up later.
    place.is_back(&desk);
    assert!(!place.waits());
    assert_eq!(desk.takes(), ["icon none"]);
    desk.1.set(false);
    place.says(&desk, "kiri: nothing working".into());
    place.is_back(&desk);
    assert_eq!(desk.takes(), Vec::<String>::new());
}

#[test]
fn of_a_terminal_everything_ends_but_what_the_person_has_on_screen() {
    // 10 the shell; 11 a server with its worker 12; 20 an editor with a window, and 21 what it opened; 30 a program in a
    // console window of its own, 31 the console that shows it.
    let opened_by = |pid: u32| -> Vec<(u32, String)> {
        let of: &[(u32, u32, &str)] = &[
            (10, 11, "node.exe"),
            (11, 12, "node.exe"),
            (10, 20, "code.exe"),
            (20, 21, "git.exe"),
            (10, 30, "cmd.exe"),
            (30, 31, "conhost.exe"),
            (10, 40, "ping.exe"),
            (40, 41, "conhost.exe"),
        ];
        of.iter().filter(|(by, ..)| *by == pid).map(|(_, child, name)| (*child, name.to_string())).collect()
    };
    let seen = HashSet::from([20, 31]);
    let ended = to_end(10, opened_by, &seen);
    let of = |pid| ended.iter().position(|one| *one == pid);
    let mut sorted = ended.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, [10, 11, 12, 40, 41]);
    assert!(of(12) < of(11), "the deepest first: {ended:?}");
    assert_eq!(ended.last(), Some(&10), "the shell last");
}

#[test]
fn a_program_that_looks_like_it_opened_the_shell_does_not_go_round() {
    let opened_by = |pid: u32| match pid {
        1 => vec![(2, "a.exe".into())],
        2 => vec![(1, "b.exe".into())],
        _ => vec![],
    };
    assert_eq!(to_end(1, opened_by, &HashSet::new()), [2, 1]);
}
