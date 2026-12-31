//! The hourly budget of a rented machine, apart from the shots' (`budget`), and the one machine there may be.
//!
//! What keeps money from being lost: it is written on the disk before the machine is asked for; the machine carries the time
//! at which RunPod stops it, which is moved a little ahead while kiri is open and never past the limit; and until RunPod says
//! that it is gone, it counts as running. Time always comes in as an argument. All of this takes a while where RunPod is
//! asked: never on the window's thread.

use std::fs;
use std::io::ErrorKind;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::time::Instant;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::super::provider::Trouble;
use super::catalog::Sum;
use super::runpod::{Client, Created, Found, Look, OUR_NAMES, STOPS_WITHIN, Typed, is_pod_id};
use crate::guardado::{self, escribe_json, insiste};

/// How far ahead the machine's stop time is put.
pub const AHEAD: u64 = 15 * 60;
/// How often it is moved.
pub const RENEW_EVERY: u64 = 5 * 60;
/// How long the trial of step 1 lasts.
pub const TRIAL: u64 = 15 * 60;
/// The longest any rental may be on, and the most its limit may be: what is read from the disk is held to the same.
const LONGEST: u64 = 60 * 60;
const MOST_MICRO: u64 = 10_000_000;
/// How far this computer's clock may be from RunPod's.
const CLOCK: u64 = 5 * 60;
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
    /// The latest time it has been looked at, and what has to be added to the clock since it was put back.
    #[serde(default)]
    pub seen: u64,
    #[serde(default)]
    pub skew: u64,
    /// It is to be turned off: never renewed again, and deleted at every look until RunPod says that it is gone.
    #[serde(default)]
    pub off: bool,
    /// kiri had not written it down: it was found in RunPod's list. It is shown, never renewed, and its limit is not known.
    #[serde(default)]
    pub found: bool,
    /// What RunPod calls a found one. Empty for one that was rented here.
    #[serde(default)]
    pub name_there: String,
    /// Tells the account's key from another. None of it is in it.
    #[serde(default)]
    pub key_print: String,
}

impl Lease {
    pub fn name(&self) -> String {
        if self.name_there.is_empty() { self.own_name() } else { self.name_there.clone() }
    }

    fn own_name(&self) -> String {
        format!("kiri-{}", self.ticket)
    }

    /// What it was called when the program was Lup.
    fn lups_name(&self) -> String {
        format!("lup-{}", self.ticket)
    }

    /// The name, fit to be shown: it comes from RunPod.
    pub fn shown_name(&self) -> String {
        shown_name(&self.name())
    }

    /// Whether its name is one that kiri gives, or gave when it was Lup. Another is never deleted from here.
    pub fn is_kiris(&self) -> bool {
        self.name() == self.own_name() || self.name() == self.lups_name()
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

    /// The time as the rental counts it: a clock put back does not take back what has gone by.
    fn at(&self, now: u64) -> u64 {
        if now >= self.seen { now } else { now.saturating_add(self.skew) }
    }

    /// Notes that it is being looked at now, and says what time that is for it.
    fn sees(&mut self, now: u64) -> u64 {
        // A clock that is right again: what was added to it would be counted twice.
        if now >= self.seen {
            self.skew = 0;
        } else if now.saturating_add(self.skew) < self.seen {
            self.skew = self.seen - now;
        }
        self.seen = self.at(now);
        self.seen
    }

    /// The stop time to give it now.
    pub fn next_stop(&self, now: u64) -> u64 {
        self.at(now).saturating_add(AHEAD).min(self.hard_stop())
    }

    /// How long until it is turned off, at the latest. None for a found one: nothing is known of that.
    pub fn seconds_left(&self, now: u64) -> Option<u64> {
        (!self.found).then(|| if self.is_running() { self.hard_stop().saturating_sub(self.at(now)) } else { 0 })
    }

    /// What it has cost so far, or cost in all if it is gone. An estimate, never less than the minutes it was on.
    pub fn spent_micro(&self, now: u64) -> u64 {
        let end = self.gone.unwrap_or_else(|| self.at(now).max(self.seen));
        cost_of(self.per_hour_micro, end.saturating_sub(self.started))
    }

    /// Since when it costs nothing, if RunPod says now that it does not run: no later than its stop time could have it.
    fn ended(&mut self, at: u64) {
        // Of a found one no stop time bounds it.
        let latest = if self.found { at } else { self.until.saturating_add(STOPS_WITHIN) };
        self.gone = Some(at.min(latest).max(self.started));
        self.state = Machine::Gone;
    }

    /// Whether, not being found, it can be said to be gone: with the same key past the latest time it could be on, and
    /// with any key once the longest a rental may be has gone by, or nothing could ever be rented again.
    fn is_surely_gone(&self, client: &Client, at: u64) -> bool {
        let same = client.print(&self.ticket) == self.key_print && at > self.until.saturating_add(STOPS_WITHIN);
        same || at > self.started.saturating_add(LONGEST + AHEAD)
    }

    /// The machine came dearer than was written: that is what it costs.
    fn costs(&mut self, card_micro: Option<u64>) -> bool {
        let Some(micro) = card_micro.filter(|micro| *micro > self.card_per_hour_micro) else { return false };
        (self.card_per_hour_micro, self.per_hour_micro) = (micro, per_hour(micro, self.disk_gb));
        true
    }

    /// Whether it could have been made here: the file may have been written by anybody.
    fn adds_up(&self) -> bool {
        self.longest <= LONGEST
            && self.limit_micro <= MOST_MICRO
            && self.per_hour_micro == per_hour(self.card_per_hour_micro, self.disk_gb)
            && uuid::Uuid::parse_str(&self.ticket).is_ok()
            && self.started <= self.renewed
            && self.renewed <= self.seen
            && (self.found || self.until <= self.seen.saturating_add(AHEAD).min(self.started.saturating_add(LONGEST)))
            && self.machine.as_deref().is_none_or(is_pod_id)
    }

    /// The rental of a machine of kiri's that is on and was not written down.
    fn of_found(client: &Client, machine: &Found, now: u64) -> Self {
        let own = OUR_NAMES.iter().find_map(|start| machine.name.strip_prefix(start)).filter(|ticket| uuid::Uuid::parse_str(ticket).is_ok());
        // With another name it gets a ticket that is not in it, so it is shown and never deleted.
        let ticket = own.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_string);
        let card_per_hour_micro = machine.per_hour_micro.unwrap_or(0);
        Self {
            limit_micro: 0,
            per_hour_micro: per_hour(card_per_hour_micro, machine.disk_gb),
            card_per_hour_micro,
            card: machine.card.clone(),
            card_name: machine.card.clone(),
            disk_gb: machine.disk_gb,
            started: machine.born.unwrap_or(now).min(now),
            until: machine.stops.unwrap_or(0),
            renewed: now,
            longest: 0,
            key_print: client.print(&ticket),
            ticket,
            name_there: machine.name.clone(),
            machine: Some(machine.id.clone()),
            state: Machine::On,
            gone: None,
            seen: now,
            skew: 0,
            off: false,
            found: true,
        }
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
    /// This computer's clock is not RunPod's. The machine was told to go.
    ClockOff,
    /// Something is still being done with the rental.
    Busy,
    /// It is being asked for: it will be turned off as soon as the answer comes.
    OffLater,
    /// A machine that was not written down is on at RunPod. Its name.
    Found(String),
    /// That one was not made by kiri, so it is not deleted from here. Its name.
    NotOurs(String),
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
            Self::ClockOff => t!("rig_engine.clock_off"),
            Self::Busy => t!("rig_engine.busy"),
            Self::OffLater => t!("rig_engine.off_later"),
            Self::Found(name) => t!("rig_engine.found", name = name),
            Self::NotOurs(name) => t!("rig_engine.not_ours", name = name),
        };
        said.into_owned()
    }
}

/// A name from RunPod, short and on one line.
fn shown_name(name: &str) -> String {
    name.chars().filter(|letter| !letter.is_control()).take(64).collect()
}

/// The one rental there may be, on the disk.
pub struct Keeper {
    file: PathBuf,
}

impl Keeper {
    pub fn of_kiri() -> Self {
        Self::at(guardado::sitio().join("studio").join("rented.json"))
    }

    pub fn at(file: PathBuf) -> Self {
        Self { file }
    }

    /// The last rental, gone or not. One that cannot be read is said, and left where it is: there may be a machine behind
    /// it. One that could not have been made here is as if it were not there.
    pub fn lease(&self) -> Result<Option<Lease>, NotRented> {
        let disk = |error: String| NotRented::Disk(error);
        match insiste(5, || fs::read(&self.file)) {
            Ok(bytes) => {
                let lease: Lease = serde_json::from_slice(&bytes).map_err(|error| disk(error.to_string()))?;
                Ok(Some(lease).filter(Lease::adds_up))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(disk(error.to_string())),
        }
    }

    /// One that is half written, or is something else, is put beside under another name, so that RunPod's list is looked
    /// at. Only while the rental is held.
    fn sets_aside_half(&self) {
        let half = fs::read(&self.file).is_ok_and(|bytes| serde_json::from_slice::<Lease>(&bytes).is_err());
        if half {
            fs::rename(&self.file, self.file.with_extension(format!("broken-{}.json", uuid::Uuid::new_v4()))).ok();
        }
    }

    fn write(&self, lease: &Lease) -> Result<(), NotRented> {
        escribe_json(&self.file, lease).map_err(|error| NotRented::Disk(error.to_string()))
    }

    /// Where "turn it off" is left while the rental is held by another.
    fn off_wish(&self) -> PathBuf {
        self.file.with_extension("off")
    }

    /// Held while something is done with the rental, by this kiri or by another.
    fn holds(&self) -> Result<fs::File, NotRented> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder).map_err(|error| NotRented::Disk(error.to_string()))?;
        }
        let file = self.file.with_extension("lock");
        let open = || fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(&file);
        insiste(100, open).map_err(|_| NotRented::Busy)
    }

    /// Rents the machine of a plan. Only with what the person has written for it.
    pub fn rent(&self, client: &Client, plan: &Plan, typed: Typed, now: u64) -> Result<Lease, NotRented> {
        let _held = self.holds()?;
        self.sets_aside_half();
        if self.lease()?.is_some_and(|lease| lease.is_running()) {
            return Err(NotRented::AlreadyOne);
        }
        // One from before says nothing of this rental.
        fs::remove_file(self.off_wish()).ok();
        if !typed.is_for(plan) || plan.per_hour_micro != per_hour(plan.card_per_hour_micro, plan.disk_gb) || plan.limit_micro > MOST_MICRO {
            return Err(NotRented::OtherPrice);
        }
        let ticket = uuid::Uuid::new_v4().to_string();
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
            longest: plan.longest.min(LONGEST),
            key_print: client.print(&ticket),
            ticket,
            machine: None,
            state: Machine::Asked,
            gone: None,
            seen: now,
            skew: 0,
            off: false,
            found: false,
            name_there: String::new(),
        };
        if lease.hard_stop() < now.saturating_add(2 * 60) {
            return Err(NotRented::TooLittle);
        }
        lease.until = lease.next_stop(now);
        // The file is not all there is: whatever it says, a machine of kiri's that is on stops another.
        if let Some(found) = self.takes_in_what_is_on(client, now)? {
            return Err(NotRented::Found(found.shown_name()));
        }
        self.write(&lease)?;
        let asking = Instant::now();
        let mut wrong = None;
        match client.create(&lease, typed) {
            Created::Taken { id, timed, per_hour_micro, born } => {
                (lease.machine, lease.state) = (Some(id), Machine::On);
                let latest = now.saturating_add(asking.elapsed().as_secs() + CLOCK);
                if born.is_some_and(|born| born < now.saturating_sub(CLOCK) || born > latest) {
                    wrong = Some(NotRented::ClockOff);
                }
                if lease.costs(per_hour_micro) || !timed {
                    wrong = wrong.or(Some(NotRented::NotAsAgreed));
                }
            }
            Created::Refused(trouble) => {
                (lease.gone, lease.state) = (Some(now), Machine::Gone);
                self.write(&lease)?;
                return Err(NotRented::Refused(trouble));
            }
            Created::Unknown => lease.state = Machine::Unknown,
        }
        lease.off = wrong.is_some() || self.off_wish().exists();
        if lease.off {
            // Written before going to delete it: if that fails, or kiri is closed, it is still to be deleted.
            self.write(&lease).ok();
            if let Some(id) = lease.machine.clone() {
                if matches!(client.looks(&id, &lease.name()), Look::On { .. } | Look::Stopped) && client.deletes(&id) {
                    (lease.gone, lease.state) = (Some(now), Machine::Gone);
                } else {
                    lease.state = Machine::Unknown;
                }
            }
        }
        // One that cannot be written now is still found by its name, which is on the disk.
        self.write(&lease).ok();
        match wrong {
            Some(why) => Err(why),
            None => Ok(lease),
        }
    }

    /// Writes down a machine of kiri's that is on at RunPod and is in no file. Refused if RunPod cannot be asked.
    fn takes_in_what_is_on(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        let list = client.lists().map_err(NotRented::Refused)?;
        let on = || list.iter().filter(|one| matches!(one.look, Look::On { .. } | Look::Unknown));
        // One with a name of kiri's making first: that one can be turned off from here.
        let found = on().map(|one| Lease::of_found(client, one, now)).min_by_key(|lease| !lease.is_kiris());
        let Some(lease) = found else { return Ok(None) };
        // A wish left from before was not about this one.
        fs::remove_file(self.off_wish()).ok();
        self.write(&lease)?;
        Ok(Some(lease))
    }

    /// When kiri opens with a key: a machine of kiri's that is on is shown, also without its file. It never rents.
    pub fn opens(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        let _held = self.holds()?;
        self.sets_aside_half();
        match self.lease()? {
            Some(lease) if lease.is_running() => Ok(Some(lease)),
            last => Ok(self.takes_in_what_is_on(client, now)?.or(last)),
        }
    }

    /// Looks at the machine and does what is due: takes it up again, moves its stop time, or turns it off. When kiri opens
    /// and then every little while, while there is one running. It never rents.
    pub fn tend(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        let _held = self.holds()?;
        self.looks_at_it(client, now, false)
    }

    /// The person turns it off now.
    pub fn turn_off(&self, client: &Client, now: u64) -> Result<Option<Lease>, NotRented> {
        match self.holds() {
            Ok(_held) => self.looks_at_it(client, now, true),
            Err(NotRented::Busy) => {
                fs::write(self.off_wish(), "").map_err(|error| NotRented::Disk(error.to_string()))?;
                Err(NotRented::OffLater)
            }
            Err(other) => Err(other),
        }
    }

    fn looks_at_it(&self, client: &Client, now: u64, off: bool) -> Result<Option<Lease>, NotRented> {
        let Some(mut lease) = self.lease()?.filter(Lease::is_running) else { return self.lease() };
        let wished = off || self.off_wish().exists();
        if wished && !lease.is_kiris() {
            fs::remove_file(self.off_wish()).ok();
            return Err(NotRented::NotOurs(lease.shown_name()));
        }
        lease.off |= wished;
        let at = lease.sees(now);
        // The wish is written before anything is asked. If it cannot be, the machine is deleted all the same: money
        // before notes. The wish's own file stays until the rental's says it.
        if lease.off && self.write(&lease).is_ok() {
            fs::remove_file(self.off_wish()).ok();
        }
        let name = lease.name();
        let look = match &lease.machine {
            Some(id) => client.looks(id, &name),
            None => match client.lists() {
                Ok(list) => match list.into_iter().find(|one| one.name == name) {
                    Some(one) => {
                        lease.machine = Some(one.id);
                        one.look
                    }
                    None => Look::NotFound,
                },
                Err(_) => Look::Unknown,
            },
        };
        let dearer = match look {
            Look::On { per_hour_micro } => lease.costs(per_hour_micro),
            _ => false,
        };
        lease.off |= dearer && !lease.found;
        let due = lease.off || (!lease.found && at >= lease.hard_stop());
        match (look, lease.machine.clone()) {
            (Look::On { .. }, Some(id)) => {
                if due {
                    // It was on just now: it has cost up to now.
                    match client.deletes(&id) {
                        true => (lease.gone, lease.state) = (Some(at), Machine::Gone),
                        false => lease.state = Machine::Unknown,
                    }
                } else {
                    lease.state = Machine::On;
                    self.renews(client, &id, &mut lease, now)?;
                }
            }
            // A found one is deleted only if the person says so.
            (Look::Stopped, _) if lease.found && !lease.off => lease.ended(at),
            // A stopped one costs nothing, as it has no volume. It is deleted all the same.
            (Look::Stopped, Some(id)) => match client.deletes(&id) {
                true => lease.ended(at),
                false => lease.state = Machine::Unknown,
            },
            (Look::Gone, _) => lease.ended(at),
            (Look::NotFound, _) if lease.is_surely_gone(client, at) => lease.ended(at),
            (Look::NotOurs, _) => (lease.machine, lease.state) = (None, Machine::Unknown),
            (Look::Unknown, Some(id)) if due => {
                lease.state = Machine::Unknown;
                // Once more: it is only deleted if it can be read and is the rental's.
                match client.looks(&id, &name) {
                    Look::On { .. } | Look::Stopped if client.deletes(&id) => lease.ended(at),
                    Look::NotFound if lease.is_surely_gone(client, at) => lease.ended(at),
                    _ => {}
                }
            }
            _ => lease.state = Machine::Unknown,
        }
        self.write(&lease)?;
        Ok(Some(lease))
    }

    fn renews(&self, client: &Client, id: &str, lease: &mut Lease, now: u64) -> Result<(), NotRented> {
        // Never further than 15 minutes from this computer's time either.
        let next = lease.next_stop(now).min(now.saturating_add(AHEAD));
        if lease.found || lease.seen < lease.renewed.saturating_add(RENEW_EVERY) || next <= lease.until {
            return Ok(());
        }
        // Written first: if the answer is lost, RunPod may have the later one.
        let before = lease.renewed;
        (lease.until, lease.renewed) = (next, lease.seen);
        self.write(lease)?;
        if !client.renews(id, next) {
            lease.renewed = before;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::runpod::phrase;
    use super::super::runpod::tests::{Fake, KEY, fake};
    use super::*;

    const START: u64 = 1_800_000_000;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(std::env::temp_dir().join(format!("kiri-rig-{name}-{}", uuid::Uuid::new_v4())))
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

    const MADE: &str = r#"{"id":"pod123abc","status":"PROVISIONING","stopAt":"2027-01-15T08:15:00Z","cost":0.89}"#;
    const ON: &str = r#"{"id":"pod123abc","name":"$NAME","status":"RUNNING","cost":0.89}"#;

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
            move |request| {
                if request.starts_with("GET ") {
                    return Some((200, r#"{"pods":[]}"#.into()));
                }
                *seen.lock().unwrap() = fs::read_to_string(&file).unwrap();
                Some((201, MADE.into()))
            }
        });
        let plan = plan();
        let lease = folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
        assert_eq!((lease.machine.as_deref(), lease.state, lease.until), (Some("pod123abc"), Machine::On, START + TRIAL));
        assert!(seen.lock().unwrap().contains(&lease.ticket), "written before asking");
        let asked = fake.asked();
        let [list, create] = asked.as_slice() else { panic!("{asked:?}") };
        assert!(list.starts_with("GET /v2/pods "), "asked before renting: {list}");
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
        let exited = r#"{"id":"pod123abc","name":"$NAME","status":"EXITED"}"#;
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
            let (lease, fake) = rented(&folder, vec![(201, made), (200, ON), (204, "")]);
            assert_eq!(lease, Err(NotRented::NotAsAgreed), "{made}");
            assert!(fake.asked()[2].starts_with("DELETE "), "{:?}", fake.asked());
            assert!(!folder.keeper().lease().unwrap().unwrap().is_running());
        }
    }

    #[test]
    fn a_machine_in_a_later_page_is_found_written_down_and_left_on() {
        let folder = Folder::new("pages");
        let first = r#"{"pods":[{"id":"other123","name":"mine","status":"RUNNING"}],"pagination":{"hasNextPage":true,"nextCursor":"a b&c"}}"#;
        let then = r#"{"pods":[{"id":"pod123abc","name":"kiri-3f2b8c1a-1111-4222-8333-444455556666","status":"RUNNING","cost":0.89,"disk":60}],"pagination":{"hasNextPage":false}}"#;
        let fake = fake(vec![(200, first), (200, then), (200, r#"{"id":"pod123abc","name":"kiri-3f2b8c1a-1111-4222-8333-444455556666","status":"RUNNING","cost":0.89}"#)]);
        let lease = folder.keeper().opens(&fake.client, START).unwrap().unwrap();
        assert!(lease.found && lease.is_running() && folder.keeper().lease().unwrap() == Some(lease));
        assert!(folder.keeper().tend(&fake.client, START + 3600).unwrap().unwrap().is_running(), "it is the person who turns it off");
        let asked = fake.asked();
        assert!(asked[1].starts_with("GET /v2/pods?cursor=a%20b%26c "), "{}", asked[1]);
        assert!(asked.iter().all(|one| one.starts_with("GET ")), "{asked:?}");
    }

    /// One rented by the program when it was called Lup costs by the hour all the same: it is seen, it stops another from
    /// being rented, and the person can turn it off.
    #[test]
    fn a_machine_rented_in_lup_is_found_and_can_be_turned_off() {
        let folder = Folder::new("of-lup");
        let name = "lup-3f2b8c1a-1111-4222-8333-444455556666";
        let fake = super::super::runpod::tests::fake_with(move |request| {
            let one = format!(r#"{{"id":"pod123abc","name":"{name}","status":"RUNNING","cost":0.89,"disk":60}}"#);
            Some(match request.split(' ').next().unwrap() {
                "DELETE" => (204, String::new()),
                _ if request.starts_with("GET /v2/pods ") => (200, format!(r#"{{"pods":[{one}]}}"#)),
                _ => (200, one),
            })
        });
        let lease = folder.keeper().opens(&fake.client, START).unwrap().expect("it is seen");
        assert!(lease.found && lease.is_running() && lease.is_kiris(), "{lease:?}");
        let plan = plan();
        assert!(matches!(folder.keeper().rent(&fake.client, &plan, typed(&plan), START), Err(NotRented::AlreadyOne)));
        assert!(folder.keeper().tend(&fake.client, START + 3600).unwrap().unwrap().is_running(), "only the person turns it off");
        assert!(fake.asked().iter().all(|one| one.starts_with("GET ")), "{:?}", fake.asked());
        assert!(!folder.keeper().turn_off(&fake.client, START + 3600).unwrap().unwrap().is_running());
        assert!(fake.asked().last().is_some_and(|one| one.starts_with("DELETE ")), "{:?}", fake.asked());
    }

    #[test]
    fn a_turn_off_asked_while_it_is_being_rented_is_done_as_soon_as_it_answers() {
        let folder = Folder::new("wish");
        let wish = folder.0.join("rented.off");
        let fake = super::super::runpod::tests::fake_with(move |request| {
            Some(match request.split(' ').next().unwrap() {
                "POST" => {
                    fs::write(&wish, "").unwrap();
                    (201, MADE.into())
                }
                "DELETE" => (204, String::new()),
                _ if request.starts_with("GET /v2/pods ") => (200, r#"{"pods":[]}"#.into()),
                _ => (200, ON.replace("\"name\":\"$NAME\",", "")),
            })
        });
        let plan = plan();
        // The read has no name, so it is not deleted yet: it stays marked.
        let lease = folder.keeper().rent(&fake.client, &plan, typed(&plan), START).unwrap();
        assert!(lease.off && lease.is_running(), "{lease:?}");
    }

    #[test]
    fn a_phrase_for_another_price_rents_nothing_and_half_a_file_is_kept_beside() {
        let folder = Folder::new("wrong");
        let fake = fake(vec![]);
        let plan = plan();
        let other = typed(&Plan { limit_micro: 1_000_000, ..plan.clone() });
        assert_eq!(folder.keeper().rent(&fake.client, &plan, other, START), Err(NotRented::OtherPrice));
        assert_eq!(folder.keeper().lease(), Ok(None));
        assert!(fake.asked().is_empty());
        // Half a file is kept beside, RunPod's list is looked at, and then it can be rented.
        fs::create_dir_all(&folder.0).unwrap();
        fs::write(folder.0.join("rented.json"), "{half").unwrap();
        let (lease, _) = rented(&folder, vec![(201, MADE)]);
        assert!(lease.is_ok(), "{lease:?}");
        let beside = fs::read_dir(&folder.0).unwrap().flatten().find(|one| one.file_name().to_string_lossy().contains("broken-"));
        assert_eq!(fs::read_to_string(beside.unwrap().path()).unwrap(), "{half");
    }
}
