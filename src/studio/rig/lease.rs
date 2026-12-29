//! The hourly budget of a rented machine, apart from the shots' (`budget`), and the one machine there may be.
//!
//! What keeps money from being lost: it is written on the disk before the machine is asked for; the machine carries the time
//! at which RunPod stops it, which is moved a little ahead while Lup is open and never past the limit; and until RunPod says
//! that it is gone, it counts as running. Time always comes in as an argument. All of this takes a while where RunPod is
//! asked: never on the window's thread.

use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::PathBuf;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::super::provider::Trouble;
use super::catalog::Sum;
use super::runpod::{Client, Created, Look, STOPS_WITHIN, Typed};
use crate::guardado::{self, escribe_json, insiste};

/// How far ahead the machine's stop time is put.
pub const AHEAD: u64 = 15 * 60;
/// How often it is moved.
pub const RENEW_EVERY: u64 = 5 * 60;
/// How long the trial of step 1 lasts.
pub const TRIAL: u64 = 15 * 60;
/// How long after asking a machine can still not be in RunPod's list.
const SETTLES: u64 = 2 * 60;
/// What RunPod charges for the disk of a machine that is on: $0.10 a gigabyte a month (docs.runpod.io/pods/pricing,
/// 2026-12-29). Counted on a month of 30 days.
const DISK_MICRO_PER_GB_MONTH: u64 = 100_000;
const HOURS_A_MONTH: u64 = 30 * 24;

/// What the card and its disk cost an hour.
pub fn per_hour(card_micro: u64, disk_gb: u32) -> u64 {
    card_micro.saturating_add((u64::from(disk_gb) * DISK_MICRO_PER_GB_MONTH).div_ceil(HOURS_A_MONTH))
}

/// What so many seconds cost. Up to the whole minute.
pub fn cost_of(per_hour_micro: u64, seconds: u64) -> u64 {
    let micro = (u128::from(per_hour_micro) * u128::from(seconds.div_ceil(60))).div_ceil(60);
    u64::try_from(micro).unwrap_or(u64::MAX)
}

/// The whole minutes that fit in a limit, in seconds.
pub fn seconds_that_fit(limit_micro: u64, per_hour_micro: u64) -> u64 {
    let minutes = (u128::from(limit_micro) * 60).checked_div(u128::from(per_hour_micro)).unwrap_or(0);
    u64::try_from(minutes).unwrap_or(u64::MAX).saturating_mul(60)
}

/// The most a trial costs, in whole cents. RunPod takes a little to stop a machine, and that is in it.
pub fn trial_limit(per_hour_micro: u64) -> u64 {
    cost_of(per_hour_micro, TRIAL + STOPS_WITHIN).div_ceil(10_000).saturating_mul(10_000)
}

/// What would be rented, and for how much at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// What RunPod calls the card.
    pub card: String,
    pub card_name: String,
    pub card_per_hour_micro: u64,
    /// With the disk.
    pub per_hour_micro: u64,
    pub disk_gb: u32,
    pub limit_micro: u64,
    /// The longest it may be on, whatever fits in the limit.
    pub longest: u64,
}

impl Plan {
    /// The trial of 15 minutes of what a sum says. None if no card can be rented.
    pub fn trial(sum: &Sum) -> Option<Self> {
        let gpu = sum.gpu?;
        let card_per_hour_micro = gpu.per_hour_micro()?;
        let per_hour_micro = per_hour(card_per_hour_micro, sum.disk_gb);
        Some(Self {
            card: gpu.runpod.clone()?,
            card_name: gpu.name.clone(),
            card_per_hour_micro,
            per_hour_micro,
            disk_gb: sum.disk_gb,
            limit_micro: trial_limit(per_hour_micro),
            longest: TRIAL,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Machine {
    /// Asked for, and nothing has been heard. It counts as running.
    Asked,
    On,
    /// RunPod does not say how it is. It counts as running.
    Unknown,
    Gone,
}

/// A rental, as it is kept on the disk. The account's key is not in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub limit_micro: u64,
    pub per_hour_micro: u64,
    pub card_per_hour_micro: u64,
    pub card: String,
    pub card_name: String,
    pub disk_gb: u32,
    /// In seconds since 1970, as all here.
    pub started: u64,
    /// The stop time the machine has at RunPod.
    pub until: u64,
    /// When it was last moved.
    pub renewed: u64,
    pub longest: u64,
    /// Made before asking: the request's `Idempotency-Key`, and in the machine's name.
    pub ticket: String,
    /// RunPod's name for it, once it has one.
    pub machine: Option<String>,
    pub state: Machine,
    /// Since when it costs nothing.
    pub gone: Option<u64>,
}

impl Lease {
    pub fn name(&self) -> String {
        format!("lup-{}", self.ticket)
    }

    /// Whether it may be spending.
    pub fn is_running(&self) -> bool {
        self.gone.is_none()
    }

    /// The latest it may be told to stop: early enough for RunPod to stop it within the limit.
    pub fn hard_stop(&self) -> u64 {
        let fits = seconds_that_fit(self.limit_micro, self.per_hour_micro).saturating_sub(STOPS_WITHIN);
        self.started.saturating_add(fits.min(self.longest))
    }

    /// The stop time to give it now.
    pub fn next_stop(&self, now: u64) -> u64 {
        now.saturating_add(AHEAD).min(self.hard_stop())
    }

    /// How long until it is turned off, at the latest.
    pub fn seconds_left(&self, now: u64) -> u64 {
        if self.is_running() { self.hard_stop().saturating_sub(now) } else { 0 }
    }

    /// What it has cost so far, or cost in all if it is gone. An estimate, never less than the minutes it was on.
    pub fn spent_micro(&self, now: u64) -> u64 {
        cost_of(self.per_hour_micro, self.gone.unwrap_or(now).saturating_sub(self.started))
    }

    /// Since when it costs nothing, if RunPod says now that it does not run: no later than its stop time could have it.
    fn ended(&mut self, now: u64) {
        self.gone = Some(now.min(self.until.saturating_add(STOPS_WITHIN)).max(self.started));
        self.state = Machine::Gone;
    }
}

/// Why no machine was rented, or why nothing can be said of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRented {
    /// There is one already.
    AlreadyOne,
    /// The phrase was written for another price.
    OtherPrice,
    /// The limit does not give even a few minutes.
    TooLittle,
    /// It could not be written down, or what is written cannot be read. Why.
    Disk(String),
    /// RunPod says no. Nothing was rented.
    Refused(Trouble),
    /// It came without its stop time, or dearer than agreed. It was told to go: the lease says whether it has.
    NotAsAgreed,
}

impl NotRented {
    pub fn said(&self) -> String {
        let said = match self {
            Self::AlreadyOne => t!("rig_engine.already_one"),
            Self::OtherPrice => t!("rig_engine.other_price"),
            Self::TooLittle => t!("rig_engine.too_little"),
            Self::Disk(why) => t!("rig_engine.disk", why = why),
            Self::Refused(trouble) => t!("rig_engine.refused", said = trouble.said),
            Self::NotAsAgreed => t!("rig_engine.not_as_agreed"),
        };
        said.into_owned()
    }
}

/// The one rental there may be, on the disk.
pub struct Keeper {
    file: PathBuf,
}

impl Keeper {
    pub fn of_lup() -> Self {
        Self::at(guardado::sitio().join("studio").join("rented.json"))
    }

    pub fn at(file: PathBuf) -> Self {
        Self { file }
    }

    /// The last rental, gone or not. One that cannot be read is left where it is: there may be a machine behind it.
    pub fn lease(&self) -> Result<Option<Lease>, NotRented> {
        let disk = |error: String| NotRented::Disk(error);
        match insiste(5, || fs::read(&self.file)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| disk(error.to_string())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(disk(error.to_string())),
        }
    }

    fn write(&self, lease: &Lease) -> Result<(), NotRented> {
        escribe_json(&self.file, lease).map_err(|error| NotRented::Disk(error.to_string()))
    }

    /// Held while something is done with the rental, by this Lup or by another.
    fn holds(&self) -> Result<fs::File, NotRented> {
        let disk = |error: std::io::Error| NotRented::Disk(error.to_string());
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder).map_err(disk)?;
        }
        let file = self.file.with_extension("lock");
        insiste(100, || fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(&file)).map_err(disk)
    }

    /// Rents the machine of a plan. Only with what the person has written for that price.
    pub fn rent(&self, client: &Client, plan: &Plan, typed: Typed, now: u64) -> Result<Lease, NotRented> {
        let _held = self.holds()?;
        if self.lease()?.is_some_and(|lease| lease.is_running()) {
            return Err(NotRented::AlreadyOne);
        }
        if typed.price() != plan.limit_micro {
            return Err(NotRented::OtherPrice);
        }
        let mut lease = Lease {
            limit_micro: plan.limit_micro,
            per_hour_micro: plan.per_hour_micro,
            card_per_hour_micro: plan.card_per_hour_micro,
            card: plan.card.clone(),
            card_name: plan.card_name.clone(),
            disk_gb: plan.disk_gb,
            started: now,
            until: now,
            renewed: now,
            longest: plan.longest,
            ticket: uuid::Uuid::new_v4().to_string(),
            machine: None,
            state: Machine::Asked,
            gone: None,
        };
        if lease.hard_stop() < now.saturating_add(2 * 60) {
            return Err(NotRented::TooLittle);
        }
        lease.until = lease.next_stop(now);
        self.write(&lease)?;
        match client.create(&lease, typed) {
            Created::Taken { id, timed, per_hour_micro } => {
                (lease.machine, lease.state) = (Some(id.clone()), Machine::On);
                let dearer = per_hour_micro.is_some_and(|micro| micro > lease.card_per_hour_micro);
                if !timed || dearer {
                    match client.stops(&id) {
                        true => lease.ended(now),
                        false => lease.state = Machine::Unknown,
                    }
                    self.write(&lease)?;
                    return Err(NotRented::NotAsAgreed);
                }
            }
            Created::Refused(trouble) => {
                (lease.gone, lease.state) = (Some(now), Machine::Gone);
                self.write(&lease)?;
                return Err(NotRented::Refused(trouble));
            }
            Created::Unknown => lease.state = Machine::Unknown,
        }
        // One that cannot be written now is still found by its name, which is on the disk.
        self.write(&lease).ok();
        Ok(lease)
    }

    /// Looks at the machine and does what is due: takes it up again, moves its stop time, or turns it off. When Lup opens
    /// and then every little while, while there is one running. It never rents.
    pub fn tend(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        self.looks_at_it(client, now, false)
    }

    /// The person turns it off now.
    pub fn turn_off(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        self.looks_at_it(client, now, true)
    }

    fn looks_at_it(&self, client: &Client, now: u64, off: bool) -> Result<Option<Lease>, NotRented> {
        let _held = self.holds()?;
        let Some(mut lease) = self.lease()?.filter(Lease::is_running) else { return self.lease() };
        let look = match &lease.machine {
            Some(id) => client.looks(id),
            None => match client.finds(&lease.name()) {
                Some(Some((id, look))) => {
                    lease.machine = Some(id);
                    look
                }
                Some(None) if now >= lease.started.saturating_add(SETTLES) => Look::Gone,
                _ => Look::Unknown,
            },
        };
        let due = off || now >= lease.hard_stop();
        match (look, lease.machine.clone()) {
            (Look::Gone, _) => lease.ended(now),
            // A stopped one costs nothing, as it has no volume. It is deleted all the same.
            (Look::Stopped, Some(id)) => match client.stops(&id) {
                true => lease.ended(now),
                false => lease.state = Machine::Unknown,
            },
            (Look::On { per_hour_micro }, Some(id)) => {
                let dearer = per_hour_micro.is_some_and(|micro| micro > lease.card_per_hour_micro);
                if due || dearer {
                    match client.stops(&id) {
                        true => (lease.gone, lease.state) = (Some(now), Machine::Gone),
                        false => lease.state = Machine::Unknown,
                    }
                } else {
                    lease.state = Machine::On;
                    self.renews(client, &id, &mut lease, now)?;
                }
            }
            (_, id) => {
                lease.state = Machine::Unknown;
                if due && id.is_some_and(|id| client.stops(&id)) {
                    (lease.gone, lease.state) = (Some(now), Machine::Gone);
                }
            }
        }
        self.write(&lease)?;
        Ok(Some(lease))
    }

    fn renews(&self, client: &Client, id: &str, lease: &mut Lease, now: u64) -> Result<(), NotRented> {
        let next = lease.next_stop(now);
        if now < lease.renewed.saturating_add(RENEW_EVERY) || next <= lease.until {
            return Ok(());
        }
        // Written first: if the answer is lost, RunPod may have the later one.
        let before = lease.renewed;
        (lease.until, lease.renewed) = (next, now);
        self.write(lease)?;
        if !client.renews(id, next) {
            lease.renewed = before;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use super::super::runpod::phrase;
    use super::super::runpod::tests::{Fake, KEY, fake};
    use super::*;

    const START: u64 = 1_800_000_000;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("lup-rig-{name}-{}", uuid::Uuid::new_v4())))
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
        Typed::from(&phrase(plan.limit_micro), plan.limit_micro).unwrap()
    }

    const MADE: &str = r#"{"id":"pod123abc","status":"PROVISIONING","stopAt":"2027-01-15T08:15:00Z","cost":0.89}"#;
    const ON: &str = r#"{"id":"pod123abc","status":"RUNNING","cost":0.89}"#;

    fn rented(folder: &Folder, answers: Vec<(u16, &str)>) -> (Result<Lease, NotRented>, Fake) {
        let fake = fake(answers);
        let plan = plan();
        (folder.keeper().rent(&fake.client, &plan, typed(&plan), START), fake)
    }

    #[test]
    fn money_is_whole_and_rounds_up_to_the_minute() {
        assert_eq!(per_hour(890_000, 60), 898_334);
        assert_eq!([0, 1, 60, 61].map(|seconds| cost_of(600_000, seconds)), [0, 10_000, 10_000, 20_000]);
        assert_eq!((seconds_that_fit(10_000, 600_000), seconds_that_fit(19_999, 600_000), seconds_that_fit(5, 0)), (60, 60, 0));
        // A trial has room for what RunPod takes to stop it, and is in whole cents.
        assert_eq!((plan().limit_micro % 10_000, plan().limit_micro >= cost_of(plan().per_hour_micro, TRIAL + STOPS_WITHIN)), (0, true));
    }

    #[test]
    fn it_is_on_the_disk_before_it_is_asked_for_and_carries_its_stop_time() {
        let folder = Folder::new("made");
        let file = folder.0.join("rented.json");
        let seen = Arc::new(Mutex::new(String::new()));
        let fake = super::super::runpod::tests::fake_with({
            let seen = seen.clone();
            move |_| {
                *seen.lock().unwrap() = fs::read_to_string(&file).unwrap();
                Some((201, MADE.into()))
            }
        });
        let plan = plan();
        let lease = folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
        assert_eq!((lease.machine.as_deref(), lease.state, lease.until), (Some("pod123abc"), Machine::On, START + TRIAL));
        assert!(seen.lock().unwrap().contains(&lease.ticket), "written before asking");
        let asked = fake.asked();
        let [create] = asked.as_slice() else { panic!("{asked:?}") };
        assert!(create.starts_with("POST /v2/pods HTTP/1.1\r\n"), "{create}");
        assert!(create.contains(&format!("Idempotency-Key: {}\r\n", lease.ticket)), "{create}");
        for inside in [r#""stopAt":"2027-01-15T08:15:00Z""#, r#""terminateOnExit":true"#, r#""policy":"NEVER""#, &lease.name()] {
            assert!(create.contains(inside), "{inside}: {create}");
        }
        assert!(!create.contains("mounts"), "a volume would cost when stopped");
        // The key is in its header and nowhere else.
        assert!(!fs::read_to_string(folder.0.join("rented.json")).unwrap().contains(KEY));
        assert!(!format!("{lease:?}").contains(KEY));
    }

    #[test]
    fn a_lost_answer_is_asked_again_with_the_same_key_and_never_makes_two() {
        let folder = Folder::new("lost");
        let (lease, fake) = rented(&folder, vec![(0, ""), (201, MADE)]);
        let asked = fake.asked();
        assert_eq!((lease.unwrap().state, asked.len()), (Machine::On, 2));
        assert_eq!(asked[0], asked[1], "the same key and the same body");
    }

    #[test]
    fn an_unknown_one_counts_as_running_and_is_looked_for_by_its_name_and_never_asked_again() {
        let folder = Folder::new("unknown");
        let (lease, _) = rented(&folder, vec![(0, ""), (500, "{}"), (409, "{}")]);
        let lease = lease.unwrap();
        assert_eq!((lease.state, lease.machine.clone(), lease.is_running()), (Machine::Unknown, None, true));
        assert_eq!(lease.spent_micro(START + 3600), cost_of(lease.per_hour_micro, 3600), "as running, past its stop time too");
        assert_eq!(rented(&folder, vec![]).0, Err(NotRented::AlreadyOne));
        // No answer says nothing.
        let silent = fake(vec![(500, "{}")]);
        assert!(folder.keeper().tend(&silent.client, START + 600).unwrap().unwrap().is_running());
        // RunPod's list without it, once it has had time to be there.
        let empty = fake(vec![(200, r#"{"pods":[],"pagination":{"hasNextPage":false}}"#)]);
        let lease = folder.keeper().tend(&empty.client, START + 3600).unwrap().unwrap();
        assert_eq!((lease.state, lease.gone), (Machine::Gone, Some(START + TRIAL + STOPS_WITHIN)));
        assert!(empty.asked().iter().all(|one| one.starts_with("GET ")), "it never creates by itself");
    }

    #[test]
    fn opened_again_it_takes_up_its_machine_and_moves_the_stop_time_never_past_the_limit() {
        let folder = Folder::new("again");
        let fake = fake(vec![(201, MADE), (200, ON), (200, ON), (200, "{}"), (200, ON), (204, "")]);
        let mut plan = plan();
        // An hour of limit, to have something to move.
        (plan.limit_micro, plan.longest) = (plan.per_hour_micro, u64::MAX);
        folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
        // Too soon to move it.
        let lease = folder.keeper().tend(&fake.client, START + 60).unwrap().unwrap();
        assert_eq!(lease.until, START + AHEAD);
        let lease = folder.keeper().tend(&fake.client, START + RENEW_EVERY).unwrap().unwrap();
        assert_eq!((lease.until, lease.state), (START + RENEW_EVERY + AHEAD, Machine::On));
        assert_eq!(lease.next_stop(START + 3500), START + 3600 - STOPS_WITHIN);
        // The limit is reached: it is deleted and not renewed.
        let lease = folder.keeper().tend(&fake.client, START + 3600).unwrap().unwrap();
        assert_eq!((lease.state, lease.is_running()), (Machine::Gone, false));
        assert!(lease.spent_micro(START + 9999) <= plan.limit_micro, "{}", lease.spent_micro(START + 9999));
        let asked = fake.asked();
        assert!(asked[3].starts_with("PATCH /v2/pods/pod123abc ") && asked[3].contains("stopAt"), "{}", asked[3]);
        assert!(asked[5].starts_with("DELETE /v2/pods/pod123abc "), "{}", asked[5]);
    }

    #[test]
    fn a_stopped_one_is_deleted_and_one_that_cannot_be_still_counts() {
        let folder = Folder::new("stopped");
        let exited = r#"{"id":"pod123abc","status":"EXITED"}"#;
        let fake = fake(vec![(201, MADE), (200, exited), (500, "{}"), (200, exited), (204, "")]);
        let plan = plan();
        folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
        assert!(folder.keeper().tend(&fake.client, START + 100).unwrap().unwrap().is_running());
        assert!(!folder.keeper().turn_off(&fake.client, START + 200).unwrap().unwrap().is_running());
    }

    #[test]
    fn a_refusal_rents_nothing_and_leaves_room_for_another() {
        let folder = Folder::new("refused");
        let (refused, _) = rented(&folder, vec![(401, r#"{"detail":"bad token rpa_invented-key-1234567890"}"#)]);
        let Err(NotRented::Refused(trouble)) = refused else { panic!("{refused:?}") };
        assert!(!trouble.said.contains(KEY), "{}", trouble.said);
        let kept = folder.keeper().lease().unwrap().unwrap();
        assert_eq!((kept.is_running(), kept.spent_micro(START + 999)), (false, 0));
        assert!(rented(&folder, vec![(201, MADE)]).0.is_ok());
    }

    #[test]
    fn without_its_stop_time_or_dearer_it_is_deleted_at_once() {
        for made in [r#"{"id":"pod123abc","status":"PROVISIONING","stopAt":null,"cost":0.89}"#, r#"{"id":"pod123abc","stopAt":"2027-01-15T08:15:00Z","cost":1.39}"#] {
            let folder = Folder::new("odd");
            let (lease, fake) = rented(&folder, vec![(201, made), (204, "")]);
            assert_eq!(lease, Err(NotRented::NotAsAgreed), "{made}");
            assert!(fake.asked()[1].starts_with("DELETE "));
            assert!(!folder.keeper().lease().unwrap().unwrap().is_running());
        }
    }

    #[test]
    fn a_phrase_for_another_price_or_a_file_that_cannot_be_read_rents_nothing() {
        let folder = Folder::new("wrong");
        let fake = fake(vec![]);
        let plan = plan();
        let other = Typed::from(&phrase(1_000_000), 1_000_000).unwrap();
        assert_eq!(folder.keeper().rent(&fake.client, &plan, other, START), Err(NotRented::OtherPrice));
        assert_eq!(folder.keeper().lease(), Ok(None));
        fs::write(Path::new(&folder.0).join("rented.json"), "{half").unwrap();
        assert!(matches!(folder.keeper().rent(&fake.client, &plan, typed(&plan), START), Err(NotRented::Disk(_))));
        assert!(folder.0.join("rented.json").exists(), "left where it is");
        assert!(fake.asked().is_empty());
    }
}
