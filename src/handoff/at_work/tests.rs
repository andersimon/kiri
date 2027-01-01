use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use super::{AwayLeft, Book, Facts, IN_A_ROW, Left, Next, Offer, Why, goal_of, may_go_on_alone, next};
use crate::claves::Cobro;
use crate::handoff::away::Counted;
use crate::startup::tests::Pretend;

const NOW: u64 = 1_798_405_200;

fn away(goal: bool) -> Option<AwayLeft> {
    Some(AwayLeft { goal, counted: Counted::default(), scope: None })
}

/// A chat on a plan, after something that was not the person, with its goal there.
fn crashed() -> Facts {
    Facts { goal_there: true, now: NOW, ..Facts::default() }
}

/// Left a minute ago.
fn left() -> Left {
    Left { used: NOW - 60, ..Left::default() }
}

fn button(why: Why, away: bool) -> Next {
    Next::Offer(Offer { why, away })
}

#[test]
fn what_is_done_with_each_as_kiri_opens() {
    let turn = Left { turn: true, ..left() };
    let working = Left { turn: true, away: away(true), ..left() };
    // Between two turns of `/away`, and waiting for the plan's limit.
    let between = Left { away: away(true), ..left() };
    let waiting = Left { away: away(true), limit: Some(NOW + 100), ..left() };
    let waited = Left { away: away(true), limit: Some(NOW - 100), ..left() };
    let waited_for_days = waited.clone();
    let plain_waiting = Left { limit: Some(NOW + 100), ..left() };
    let once = Left { tries: 1, ..working.clone() };
    let twice = Left { tries: IN_A_ROW, ..working.clone() };
    let no_goal_yet = Left { away: away(false), ..left() };
    let offered = Left { offer: Some(Offer { why: Why::TooOften, away: true }), ..left() };
    let go = Next::GoOn { until: None };
    let (paid, closed) = (Facts { paid: true, ..crashed() }, Facts { closed_by_person: true, ..crashed() });
    let named = Facts { named: true, ..crashed() };
    let used = Facts { used_since: true, ..crashed() };
    let no_file = Facts { goal_there: false, ..crashed() };
    let cases = [
        ("nothing was left", left(), crashed(), Next::Nothing),
        ("a turn, on a plan, without /away", turn.clone(), crashed(), button(Why::Cut, false)),
        ("a turn, paid", turn.clone(), paid, button(Why::Cut, false)),
        ("a turn, closed by the person", turn.clone(), closed, button(Why::Cut, false)),
        ("/away, on a plan", working.clone(), crashed(), go),
        ("/away between two turns", between.clone(), crashed(), go),
        ("/away, paid now", working.clone(), paid, button(Why::Cut, true)),
        ("/away, closed by the person", working.clone(), closed, button(Why::Cut, true)),
        ("/away between turns, closed by the person", between.clone(), closed, button(Why::Cut, true)),
        ("once by itself already", once, crashed(), go),
        ("twice by itself already", twice.clone(), crashed(), button(Why::TooOften, true)),
        ("named in after-restart.json", working.clone(), named, Next::Nothing),
        ("named, without /away", turn.clone(), named, Next::Nothing),
        ("used since it was written", working.clone(), used, Next::Nothing),
        ("the limit is still in force", waiting.clone(), crashed(), Next::GoOn { until: Some(NOW + 100) }),
        ("the limit is over", waited, crashed(), go),
        ("the limit, without /away", plain_waiting.clone(), crashed(), button(Why::Cut, false)),
        ("the limit, paid", waiting, paid, button(Why::Cut, true)),
        ("/away, left yesterday", Left { used: NOW - 86_401, ..working.clone() }, crashed(), button(Why::Cut, true)),
        ("a limit of days, over a while ago", Left { used: NOW - 400_000, ..waited_for_days }, crashed(), go),
        ("the goal's file is missing", working.clone(), no_file, button(Why::NoGoal, true)),
        ("/away with no goal yet, nothing under way", no_goal_yet.clone(), crashed(), Next::Nothing),
        ("/away with no goal yet, and a turn", Left { turn: true, ..no_goal_yet }, crashed(), button(Why::Cut, true)),
        ("offered before, and still", offered.clone(), crashed(), button(Why::TooOften, true)),
        ("offered before, closed by the person", offered.clone(), closed, button(Why::TooOften, true)),
        ("offered before, used since", offered, used, Next::Nothing),
    ];
    for (which, left, facts, expected) in cases {
        assert_eq!(next(&left, facts), expected, "{which}");
    }
}

struct Site(PathBuf);

impl Site {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("kiri-at-work-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// kiri opening: what was written is read again from the disk.
    fn open(&self, list: &Pretend) -> Book {
        Book::open(&self.0, Box::new(list.clone()), Path::new(r"C:\kiri\kiri.exe").into())
    }

    fn file(&self) -> PathBuf {
        self.0.join("at-work.json")
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// Every chat there is was last used before anything was written, and none is paid with a key.
fn any_chat(_: u64) -> Option<(u64, bool)> {
    Some((NOW - 10, false))
}

fn first_look(book: &mut Book) -> Vec<u64> {
    book.opens(any_chat, &[], |_| true, NOW)
}

fn at_turn(left: &mut Left) {
    (left.used, left.turn) = (NOW - 10, true);
}

fn at_away(left: &mut Left) {
    at_turn(left);
    left.away = away(true);
}

#[test]
fn what_is_written_is_there_the_next_time_and_what_is_over_goes() {
    let (site, list) = (Site::new(), Pretend::default());
    let mut book = site.open(&list);
    assert!(book.change(4, at_away));
    assert!(site.file().is_file());
    let left = site.open(&list).left(4).cloned().unwrap();
    assert!(left.turn && left.away == away(true));
    assert!(book.change(4, |left| (left.turn, left.away) = (false, None)));
    assert_eq!(site.open(&list).left(4), None);
    // Nothing is written of a chat there is nothing to say of.
    assert!(book.change(5, |left| left.used = NOW));
    assert_eq!(book.left(5), None);
}

#[test]
fn closed_by_the_person_everything_cut_gets_the_button_and_stays_offered() {
    let (site, list) = (Site::new(), Pretend::default());
    let mut book = site.open(&list);
    book.change(1, at_away);
    book.change(2, at_turn);
    book.closed_by_the_person();
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), Vec::<u64>::new());
    assert_eq!(book.offer(1), Some(Offer { why: Why::Cut, away: true }));
    assert_eq!(book.offer(2), Some(Offer { why: Why::Cut, away: false }));
    // Opened and closed again at once, or killed: nothing of it is lost.
    let mut again = site.open(&list);
    assert_eq!(first_look(&mut again), Vec::<u64>::new());
    assert_eq!((again.offer(1), again.offer(2)), (book.offer(1), book.offer(2)));
}

#[test]
fn a_crash_while_starting_loses_nothing() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), [1]);
    assert!(book.waits(1));
    // Killed before it took it up: the next one finds the same.
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), [1]);
    assert!(book.take(1).is_some_and(|left| left.away == away(true)));
    assert!(!book.waits(1) && book.take(1).is_none());
}

#[test]
fn it_goes_on_by_itself_twice_and_the_third_time_it_waits() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    for time in 1..=IN_A_ROW {
        let mut book = site.open(&list);
        assert_eq!(first_look(&mut book), [1], "time {time}");
        book.take(1);
        // Written before anything is sent, so that the crash it may cause does not forget it.
        assert!(book.change(1, |left| left.tries += 1));
        assert_eq!(site.open(&list).left(1).map(|left| left.tries), Some(time));
    }
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), Vec::<u64>::new());
    assert_eq!(book.offer(1), Some(Offer { why: Why::TooOften, away: true }));
    assert_eq!(site.open(&list).offer(1), book.offer(1));
}

#[test]
fn what_after_restart_names_is_left_for_it_and_what_is_gone_or_used_is_dropped() {
    let (site, list) = (Site::new(), Pretend::default());
    let mut book = site.open(&list);
    for chat in [1, 2, 3, 4] {
        book.change(chat, at_away);
    }
    let chat = |chat| match chat {
        3 => None,
        4 => Some((NOW, false)),
        _ => Some((NOW - 10, false)),
    };
    let mut book = site.open(&list);
    assert_eq!(book.opens(chat, &[2], |_| true, NOW), [1]);
    // Neither offered nor gone on with: kept until it is told, in case kiri dies before that.
    assert!(book.waits(2) && book.offer(2).is_none() && book.left(2).is_some());
    assert!(book.left(3).is_none() && book.left(4).is_none());
    book.forget(2);
    assert!(!book.waits(2) && site.open(&list).left(2).is_none());
}

#[test]
fn paid_with_a_key_now_it_gets_the_button() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    let mut book = site.open(&list);
    assert_eq!(book.opens(|_| Some((NOW - 10, true)), &[], |_| true, NOW), Vec::<u64>::new());
    assert_eq!(book.offer(1), Some(Offer { why: Why::Cut, away: true }));
}

#[test]
fn a_file_that_is_not_there_or_cannot_be_read_or_has_more_in_it_opens_well() {
    let (site, list) = (Site::new(), Pretend::default());
    assert_eq!(first_look(&mut site.open(&list)), Vec::<u64>::new());
    fs::write(site.file(), "{").unwrap();
    assert_eq!(first_look(&mut site.open(&list)), Vec::<u64>::new());
    // As a later kiri might write it, and with most of it missing.
    fs::write(site.file(), r#"{"new": 1, "chats": {"1": {"turn": true, "offer": {"why": "Unheard", "away": false}, "x": 2}}}"#).unwrap();
    let book = site.open(&list);
    assert_eq!(book.left(1), Some(&Left { turn: true, ..Left::default() }));
}

#[test]
fn the_goal_is_read_only_if_it_says_something() {
    let site = Site::new();
    assert_eq!(goal_of(&site.0, 3), None);
    fs::create_dir_all(site.0.join("away")).unwrap();
    fs::write(site.0.join("away").join("3.md"), " \n").unwrap();
    assert_eq!(goal_of(&site.0, 3), None);
    fs::write(site.0.join("away").join("3.md"), "Build the shop").unwrap();
    assert_eq!(goal_of(&site.0, 3).as_deref(), Some("Build the shop"));
}

#[test]
fn kiri_opens_at_sign_in_only_while_some_chat_has_away_on() {
    let (site, list) = (Site::new(), Pretend::default());
    let line = Some(r#""C:\kiri\kiri.exe""#.to_string());
    let mut book = site.open(&list);
    book.change(1, at_turn);
    assert!(list.holds().is_none() && !book.opens_at_sign_in());
    book.change(2, at_away);
    assert_eq!((list.holds(), book.opens_at_sign_in()), (line.clone(), true));
    book.change(3, at_away);
    book.change(2, |left| left.away = None);
    assert_eq!(list.holds(), line);
    book.forget(3);
    assert!(list.holds().is_none() && !book.opens_at_sign_in());
    // Closing it ends `/away`.
    book.change(2, at_away);
    book.closed_by_the_person();
    assert!(list.holds().is_none());
    // One left behind goes the next time kiri is opened, also with no record at all.
    list.has("\"left behind\"");
    fs::remove_file(site.file()).unwrap();
    first_look(&mut site.open(&list));
    assert!(list.holds().is_none());
    // And after a crash it stays, for the next sign-in.
    site.open(&list).change(1, at_away);
    first_look(&mut site.open(&list));
    assert_eq!(list.holds(), line);
}

#[test]
fn a_start_up_list_that_refuses_stops_nothing() {
    let (site, list) = (Site::new(), Pretend { refuses: true, ..Pretend::default() });
    let mut book = site.open(&list);
    assert!(book.change(1, at_away));
    assert!(!book.opens_at_sign_in() && list.holds().is_none());
    assert_eq!(first_look(&mut site.open(&list)), [1]);
}

#[test]
fn it_goes_on_alone_only_where_nothing_is_known_to_be_paid_for_each_use() {
    for billed in [Cobro::Cuenta, Cobro::Gratis, Cobro::EnCasa, Cobro::TokenPass] {
        assert!(may_go_on_alone(billed), "{billed:?}");
    }
    // What may charge, and what has not been said yet: the person is asked.
    for billed in [Cobro::PorUso, Cobro::PuedeCobrar, Cobro::NoSeSabe] {
        assert!(!may_go_on_alone(billed), "{billed:?}");
    }
}

/// The record held by another program, as an antivirus or a copy of the disk does.
fn held(path: &Path) -> fs::File {
    fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
}

#[test]
fn what_cannot_be_read_at_once_is_read_again_before_anything_is_written() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    let lock = held(&site.file());
    let mut book = site.open(&list);
    drop(lock);
    assert_eq!(first_look(&mut book), [1]);
}

#[test]
fn while_it_cannot_be_read_nothing_goes_on_and_the_close_of_the_person_is_not_lost() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    let lock = held(&site.file());
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), Vec::<u64>::new());
    // Nor is kiri's line taken out of the start-up list: what the record says is not known.
    assert!(list.holds().is_some());
    drop(lock);
    book.closed_by_the_person();
    assert!(list.holds().is_none());
    let mut next = site.open(&list);
    assert_eq!(first_look(&mut next), Vec::<u64>::new());
    assert_eq!(next.offer(1), Some(Offer { why: Why::Cut, away: true }));
}

#[test]
fn read_late_what_was_there_is_only_offered_and_what_is_new_is_kept() {
    let (site, list) = (Site::new(), Pretend::default());
    let mut before = site.open(&list);
    before.change(1, at_away);
    before.change(2, at_turn);
    let lock = held(&site.file());
    let mut book = site.open(&list);
    assert_eq!(first_look(&mut book), Vec::<u64>::new());
    drop(lock);
    // The person turns `/away` on in another chat, and deletes one.
    book.forget(2);
    assert!(book.change(3, at_away));
    let mut next = site.open(&list);
    assert_eq!(next.offer(1), Some(Offer { why: Why::Cut, away: true }));
    assert!(next.left(2).is_none());
    assert_eq!(first_look(&mut next), [3]);
}

#[test]
fn held_all_along_nothing_is_written_over_it() {
    let (site, list) = (Site::new(), Pretend::default());
    site.open(&list).change(1, at_away);
    let was = fs::read(site.file()).unwrap();
    let lock = held(&site.file());
    let mut book = site.open(&list);
    first_look(&mut book);
    // Nothing that must be on the disk is taken as written.
    assert!(!book.change(2, at_away));
    book.closed_by_the_person();
    drop(lock);
    assert_eq!(fs::read(site.file()).unwrap(), was);
}
