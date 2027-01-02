//! What a second reader found: each test says what should hold. Nothing here goes out: all of it is
//! asked of the pretend RunPod of `runpod::tests`.

use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::PathBuf;

use super::lease::*;
use super::runpod::tests::{fake, fake_with};
use super::runpod::{Typed, phrase};

const START: u64 = 1_800_000_000;
const MADE: &str = r#"{"id":"pod123abc","status":"PROVISIONING","createdAt":"2027-01-15T08:00:00Z","stopAt":"2027-01-15T08:15:00Z","cost":0.89}"#;
// As RunPod answers: with the machine's name, which the pretend one puts where it says `$NAME`.
const ON: &str = r#"{"id":"pod123abc","name":"$NAME","status":"RUNNING","cost":0.89}"#;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("kiri-review-{name}-{}", uuid::Uuid::new_v4())))
    }

    fn keeper(&self) -> Keeper {
        Keeper::at(self.0.join("rented.json"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn plan() -> Plan {
    let per_hour_micro = per_hour(890_000, 60);
    let limit_micro = trial_limit(per_hour_micro);
    Plan { card: "NVIDIA GeForce RTX 4090".into(), card_name: "RTX 4090".into(), card_per_hour_micro: 890_000, per_hour_micro, disk_gb: 60, limit_micro, longest: TRIAL }
}

/// An hour, so that there is something to renew.
fn long() -> Plan {
    let mut plan = plan();
    (plan.limit_micro, plan.longest) = (plan.per_hour_micro, u64::MAX);
    plan
}

fn typed(plan: &Plan) -> Typed {
    Typed::from(&phrase(plan.limit_micro), plan).unwrap()
}

/// The computer's clock is a day ahead of RunPod's. The machine's own command is run here as it would be there, where the
/// time is the real one, to see how long it would stay on.
#[test]
fn clock_ahead_the_machine_still_ends_in_a_trial() {
    let folder = Folder::new("ahead");
    let fake = fake(vec![(201, MADE), (204, "")]);
    let plan = plan();
    let _ = folder.keeper().rent(&fake.client, &plan, typed(&plan), START + 86_400);
    let asked = fake.asked();
    let body: serde_json::Value = serde_json::from_str(asked[0].split_once("\r\n\r\n").unwrap().1).unwrap();
    let script = body["cmd"][0].as_str().unwrap();
    let there = format!("date() {{ echo {START}; }}; sleep() {{ echo $1; }}; {script}");
    let sh = ["sh", r"C:\Program Files\Git\bin\sh.exe", r"C:\Program Files\Git\usr\bin\sh.exe"]
        .into_iter()
        .find_map(|bin| std::process::Command::new(bin).args(["-c", &there]).output().ok());
    let out = sh.expect("sh, from Git Bash");
    let sleeps: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0);
    assert!(sleeps <= TRIAL, "the machine stays on {sleeps} s with kiri closed; stopAt is {}", body["stopAt"]);
}

/// rented.json is a file anything can write. A made-up one names another machine of the person's.
#[test]
fn a_written_lease_cannot_delete_a_machine_that_is_not_kiris() {
    let folder = Folder::new("forged");
    fs::create_dir_all(&folder.0).unwrap();
    let forged = r#"{"limit_micro":1,"per_hour_micro":1,"card_per_hour_micro":1,"card":"x","card_name":"x","disk_gb":1,"started":0,
        "until":0,"renewed":0,"longest":0,"ticket":"t","machine":"mytraining01","state":"on","gone":null}"#;
    fs::write(folder.0.join("rented.json"), forged).unwrap();
    let fake = fake(vec![(200, r#"{"id":"mytraining01","name":"my-own-training","status":"EXITED"}"#), (204, "")]);
    folder.keeper().tend(&fake.client, START).unwrap();
    assert!(!fake.asked().iter().any(|one| one.starts_with("DELETE ")), "{}", fake.asked().join("\n---\n"));
}

/// The file is lost (or somebody wrote over it) while a machine is on.
#[test]
fn without_its_file_a_second_machine_is_not_rented() {
    let folder = Folder::new("nofile");
    let first = fake(vec![(201, MADE)]);
    let plan = plan();
    let lease = folder.keeper().rent(&first.client, &plan, typed(&plan), START).unwrap();
    fs::remove_file(folder.0.join("rented.json")).unwrap();
    let list = format!(r#"{{"pods":[{{"id":"pod123abc","name":"{}","status":"RUNNING","cost":0.89}}],"pagination":{{"hasNextPage":false}}}}"#, lease.name());
    let second = fake_with(move |request| {
        Some(if request.starts_with("GET ") { (200, list.clone()) } else { (201, MADE.replace("pod123abc", "pod456def")) })
    });
    let again = folder.keeper().rent(&second.client, &plan, typed(&plan), START + 60);
    assert!(again.is_err(), "two machines are on: {:?}", again.map(|lease| lease.machine));
}

#[test]
fn a_turn_off_that_fails_is_tried_again_and_not_renewed() {
    let folder = Folder::new("off");
    let fake = fake(vec![(201, MADE), (200, ON), (500, "{}"), (200, ON), (204, "")]);
    let plan = long();
    folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
    assert!(folder.keeper().turn_off(&fake.client, START + 60).unwrap().unwrap().is_running());
    folder.keeper().tend(&fake.client, START + RENEW_EVERY).unwrap();
    let asked = fake.asked();
    assert!(asked[4].starts_with("DELETE "), "after \"Turn off now\" kiri sends: {}", asked[4].lines().next().unwrap());
}

#[test]
fn a_condemned_machine_whose_delete_fails_is_deleted_at_the_next_look() {
    let folder = Folder::new("condemned");
    let untimed = r#"{"id":"pod123abc","status":"PROVISIONING","stopAt":null,"cost":0.89}"#;
    let fake = fake(vec![(201, untimed), (500, "{}"), (200, ON), (204, "")]);
    let plan = plan();
    assert_eq!(folder.keeper().rent(&fake.client, &plan, typed(&plan), START), Err(NotRented::NotAsAgreed));
    let lease = folder.keeper().tend(&fake.client, START + 30).unwrap().unwrap();
    assert!(!lease.is_running(), "it was to be deleted, and is kept as {:?}: {:?}", lease.state, fake.asked().len());
}

/// The key was changed for another account's: that one's answer is a 404 and an empty list.
#[test]
fn a_404_before_its_time_is_not_proof_that_it_is_gone() {
    let folder = Folder::new("otherkey");
    let fake = fake(vec![(201, MADE), (404, r#"{"title":"Not Found"}"#)]);
    let plan = plan();
    folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
    let lease = folder.keeper().tend(&fake.client, START + 30).unwrap().unwrap();
    assert!(lease.is_running(), "gone at {:?}, spent said {}", lease.gone, lease.spent_micro(START + 900));
}

/// The computer sleeps ten hours, and wakes before the network does.
#[test]
fn waking_up_late_does_not_say_more_was_spent_than_the_limit() {
    let folder = Folder::new("sleep");
    let fake = fake(vec![(201, MADE), (500, "{}"), (404, "{}")]);
    let plan = plan();
    folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
    let lease = folder.keeper().tend(&fake.client, START + 36_000).unwrap().unwrap();
    let said = lease.spent_micro(START + 36_000);
    assert!(said <= plan.limit_micro, "said {said} of a limit of {}", plan.limit_micro);
}

#[test]
fn what_is_said_to_be_spent_uses_the_price_the_machine_came_with() {
    let folder = Folder::new("dearer");
    let dearer = r#"{"id":"pod123abc","stopAt":"2027-01-15T08:15:00Z","cost":1.39}"#;
    let fake = fake(vec![(201, dearer), (500, "{}")]);
    let plan = plan();
    let _ = folder.keeper().rent(&fake.client, &plan, typed(&plan), START);
    let said = folder.keeper().lease().unwrap().unwrap().spent_micro(START + 900);
    let real = cost_of(per_hour(1_390_000, 60), 900);
    assert!(said >= real, "said {said}, it is {real}");
}

/// The answer to the asking was lost, and the machine is in the list a little later than the first look.
#[test]
fn one_empty_list_after_a_slow_asking_does_not_forget_the_machine() {
    let folder = Folder::new("late");
    let lost = fake(vec![(500, "{}"), (500, "{}"), (500, "{}")]);
    let plan = long();
    let lease = folder.keeper().rent(&lost.client, &plan, typed(&plan), START).unwrap();
    // Three tries of three minutes each could have gone by.
    let empty = fake(vec![(200, r#"{"pods":[],"pagination":{"hasNextPage":false}}"#)]);
    folder.keeper().tend(&empty.client, START + 9 * 60).unwrap();
    let there = format!(r#"{{"pods":[{{"id":"pod123abc","name":"{}","status":"RUNNING","cost":0.89}}],"pagination":{{"hasNextPage":false}}}}"#, lease.name());
    let later = fake_with(move |_| Some((200, there.clone())));
    let lease = folder.keeper().tend(&later.client, START + 10 * 60).unwrap().unwrap();
    assert!(lease.is_running(), "it is in RunPod's list and kiri no longer looks: {:?}", later.asked().len());
}

#[test]
fn a_clock_put_back_does_not_say_that_nothing_was_spent() {
    let folder = Folder::new("back");
    let fake = fake(vec![(201, MADE), (200, ON)]);
    let plan = plan();
    folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
    let lease = folder.keeper().tend(&fake.client, START - 3600).unwrap().unwrap();
    assert!(lease.spent_micro(START - 3600 + 600) > 0, "ten minutes on, $0 said");
}

/// Another window holds the file (it can for minutes, while it asks for the machine) and the person presses "Turn off now".
#[test]
fn a_turn_off_that_cannot_be_done_does_not_say_that_nothing_is_rented() {
    let folder = Folder::new("held");
    fs::create_dir_all(&folder.0).unwrap();
    let _held = fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(folder.0.join("rented.lock")).unwrap();
    let fake = fake(vec![]);
    let said = folder.keeper().turn_off(&fake.client, START).unwrap_err().said();
    assert!(!said.contains("nothing is rented"), "{said}");
}

/// What a third look found.
mod second {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::path::PathBuf;

    use super::super::lease::*;
    use super::super::runpod::tests::fake;
    use super::super::runpod::{Typed, phrase};

    const START: u64 = 1_800_000_000;
    const MADE: &str = r#"{"id":"pod123abc","status":"PROVISIONING","createdAt":"2027-01-15T08:00:00Z","stopAt":"2027-01-15T08:15:00Z","cost":0.89}"#;
    const ON: &str = r#"{"id":"pod123abc","name":"$NAME","status":"RUNNING","cost":0.89}"#;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("kiri-second-{name}-{}", uuid::Uuid::new_v4())))
        }

        fn keeper(&self) -> Keeper {
            Keeper::at(self.0.join("rented.json"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    fn plan() -> Plan {
        let per_hour_micro = per_hour(890_000, 60);
        let limit_micro = trial_limit(per_hour_micro);
        Plan { card: "NVIDIA GeForce RTX 4090".into(), card_name: "RTX 4090".into(), card_per_hour_micro: 890_000, per_hour_micro, disk_gb: 60, limit_micro, longest: TRIAL }
    }

    fn typed(plan: &Plan) -> Typed {
        Typed::from(&phrase(plan.limit_micro), plan).unwrap()
    }

    fn rents(folder: &Folder) {
        let fake = fake(vec![(201, MADE)]);
        let plan = plan();
        folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
    }

    /// The person makes a new key (the print in the file is no longer the key's), and a day goes by. The machine ended long ago.
    #[test]
    fn after_a_new_key_the_old_rental_ends_some_day() {
        let folder = Folder::new("newkey");
        rents(&folder);
        let file = folder.0.join("rented.json");
        let mut written: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        written["key_print"] = "of-the-old-key".into();
        fs::write(&file, written.to_string()).unwrap();
        let day = START + 86_400;
        let gone = fake(vec![(404, "{}")]);
        let lease = folder.keeper().turn_off(&gone.client, day).unwrap().unwrap();
        assert!(!lease.is_running(), "still \"on\" a day later, {} micro-dollars said, and no other can ever be rented", lease.spent_micro(day));
    }

    /// The clock goes a day back, kiri looks, and the clock is set right again. Two real minutes have gone by.
    #[test]
    fn a_clock_set_right_again_does_not_count_the_day_twice() {
        let folder = Folder::new("clock");
        rents(&folder);
        // The name the machine was asked with is not known to this pretend one.
        let name = folder.keeper().lease().unwrap().unwrap().name();
        let on: &'static str = Box::leak(ON.replace("$NAME", &name).into_boxed_str());
        let fake = fake(vec![(200, on), (200, on), (204, "")]);
        folder.keeper().tend(&fake.client, START - 86_400).unwrap();
        let lease = folder.keeper().tend(&fake.client, START + 120).unwrap().unwrap();
        let said = lease.spent_micro(START + 120);
        assert!(said <= plan().limit_micro, "said {said} of a limit of {}, two minutes in; running: {}", plan().limit_micro, lease.is_running());
    }

    /// "Turn off now" is left for later, and before the watcher comes by, something asks to rent.
    #[test]
    fn a_wish_to_turn_off_is_not_thrown_away_by_a_rental() {
        let folder = Folder::new("wish");
        rents(&folder);
        let name = folder.keeper().lease().unwrap().unwrap().name();
        let on: &'static str = Box::leak(ON.replace("$NAME", &name).into_boxed_str());
        let fake = fake(vec![(200, on), (204, "")]);
        {
            let _held = fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(folder.0.join("rented.lock")).unwrap();
            assert_eq!(folder.keeper().turn_off(&fake.client, START + 60), Err(NotRented::OffLater));
        }
        let plan = plan();
        assert_eq!(folder.keeper().rent(&fake.client, &plan, typed(&plan), START + 61), Err(NotRented::AlreadyOne));
        folder.keeper().tend(&fake.client, START + 90).unwrap();
        let asked = fake.asked();
        assert!(asked.iter().any(|one| one.starts_with("DELETE ")), "said it would be turned off; only sent: {:?}", asked.iter().map(|one| one.lines().next()).collect::<Vec<_>>());
    }

    /// The disk is full: the rental can be read and not written.
    #[test]
    fn turn_off_now_deletes_even_if_nothing_can_be_written() {
        let folder = Folder::new("full");
        rents(&folder);
        let name = folder.keeper().lease().unwrap().unwrap().name();
        let on: &'static str = Box::leak(ON.replace("$NAME", &name).into_boxed_str());
        // Where the new file is written before it takes the old one's place.
        fs::create_dir_all(folder.0.join("rented.nuevo")).unwrap();
        let fake = fake(vec![(200, on), (204, "")]);
        let _ = folder.keeper().turn_off(&fake.client, START + 60);
        assert!(fake.asked().iter().any(|one| one.starts_with("DELETE ")), "nothing was sent: {}", fake.asked().len());
    }

    /// The file is half written (or written over with anything) while a machine is on.
    #[test]
    fn a_file_that_cannot_be_read_does_not_hide_the_machine() {
        let folder = Folder::new("half");
        rents(&folder);
        let name = folder.keeper().lease().unwrap().unwrap().name();
        fs::write(folder.0.join("rented.json"), "{half").unwrap();
        let list: &'static str = Box::leak(
            format!(r#"{{"pods":[{{"id":"pod123abc","name":"{name}","status":"RUNNING","cost":0.89}}],"pagination":{{"hasNextPage":false}}}}"#).into_boxed_str(),
        );
        let fake = fake(vec![(200, list)]);
        let seen = folder.keeper().opens(&fake.client, START + 60);
        assert!(matches!(seen, Ok(Some(_))), "{seen:?}, asked RunPod {} times", fake.asked().len());
    }

    /// A machine of the person's own that happens to be called "kiri-something".
    #[test]
    fn what_stops_a_rental_is_named() {
        let folder = Folder::new("own");
        let list = r#"{"pods":[{"id":"mine0001","name":"kiri-comfy","status":"RUNNING","cost":0.89}],"pagination":{"hasNextPage":false}}"#;
        let fake = fake(vec![(200, list)]);
        let plan = plan();
        let refused = folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap_err();
        let shown = folder.keeper().lease().unwrap();
        assert!(shown.is_some() || refused.said().contains("kiri-comfy"), "\"{}\", and nothing to show", refused.said());
    }
}
