//! How RunPod's API v2 is spoken to (api.runpod.io/v2/openapi.json, read on 2026-12-29).
//!
//! `stopAt` only stops a machine, it does not delete it. A stopped one is not charged for its container disk, but it is for
//! a volume disk: none is ever asked for, so a stopped one costs nothing, and it is deleted as soon as it is seen. Its own
//! command ends at the latest time it may be on, and RunPod deletes one whose command ends.

use rust_i18n::t;
use serde_json::{Value, json};

use super::super::price;
use super::super::provider::{Kind, Trouble, asks, pays};
use super::lease::{Lease, Plan};
use crate::enlace::cifrado::sha256_en_hex;
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// Under which name the Credential Manager keeps the key.
pub const KEY_ID: &str = "runpod";
pub const KEYS_PAGE: &str = "https://console.runpod.io/user/settings";
/// Where the person sees their machines and can turn any off.
pub const CONSOLE_PAGE: &str = "https://console.runpod.io/pods";
/// RunPod says that it stops a machine "usually within about 90 seconds" of its time.
pub const STOPS_WITHIN: u64 = 90;
/// How the name of a machine of kiri's starts: the second, from when the program was called Lup.
pub(super) const OUR_NAMES: [&str; 2] = ["kiri-", "lup-"];
/// A small public image: the machine of step 1 does nothing.
const IMAGE: &str = "alpine:3.21";
/// How many times a creation whose answer is lost is asked, always with the same key.
const TRIES: u32 = 3;
/// The most pages of the machines' list that are followed.
const PAGES: u32 = 20;

/// What the person has to write to rent for at most this.
pub fn phrase(limit_micro: u64) -> String {
    t!("rig_engine.phrase", price = price::shown(limit_micro)).into_owned()
}

/// That the person has written the phrase for a plan: its price, its card and its disk. There is no other way to make one,
/// and it is used once.
#[derive(Debug)]
pub struct Typed {
    price: u64,
    card: String,
    disk_gb: u32,
}

impl Typed {
    pub fn from(written: &str, plan: &Plan) -> Option<Self> {
        let typed = Self { price: plan.limit_micro, card: plan.card.clone(), disk_gb: plan.disk_gb };
        (written.trim() == phrase(plan.limit_micro)).then_some(typed)
    }

    pub(super) fn is_for(&self, plan: &Plan) -> bool {
        (self.price, self.card.as_str(), self.disk_gb) == (plan.limit_micro, plan.card.as_str(), plan.disk_gb)
    }
}

pub(super) enum Created {
    /// `timed`: it has a stop time. `born`: when RunPod says that it was made.
    Taken { id: String, timed: bool, per_hour_micro: Option<u64>, born: Option<u64> },
    /// Nothing was rented.
    Refused(Trouble),
    Unknown,
}

pub(super) enum Look {
    On { per_hour_micro: Option<u64> },
    Stopped,
    /// It says that it has been deleted.
    Gone,
    /// It has none, as far as this key sees. Not proof that it is gone.
    NotFound,
    /// The one with that id is not the rental's: it is not to be touched.
    NotOurs,
    Unknown,
}

/// One of the machines of RunPod's list that has a name of kiri's.
pub(super) struct Found {
    pub id: String,
    pub name: String,
    pub look: Look,
    pub card: String,
    pub disk_gb: u32,
    pub per_hour_micro: Option<u64>,
    pub born: Option<u64>,
    pub stops: Option<u64>,
}

/// "2027-01-15T08:00:00Z", of seconds since 1970.
fn rfc3339(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's way from days to a date, in years that begin in March.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Seconds since 1970 of "2027-01-15T08:00:00.123+01:00".
fn seconds_of(written: &str) -> Option<u64> {
    let number = |from: usize, to: usize| written.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    // The other way round from `rfc3339`.
    let year = year - u64::from(month <= 2);
    let (era, yoe) = (year / 400, year % 400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day.checked_sub(1)?;
    let days = (era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy).checked_sub(719_468)?;
    let utc = days * 86_400 + hour * 3600 + minute * 60 + second;
    let zone = written.get(19..)?.trim_start_matches(|letter: char| letter == '.' || letter.is_ascii_digit());
    if zone == "Z" {
        return Some(utc);
    }
    let away = zone.get(1..3)?.parse::<u64>().ok()? * 3600 + zone.get(4..6)?.parse::<u64>().ok()? * 60;
    match zone.get(..1)? {
        "+" => utc.checked_sub(away),
        "-" => utc.checked_add(away),
        _ => None,
    }
}

/// Their price an hour, a number, in whole millionths. Up, never down.
fn micro_of(number: &Value) -> Option<u64> {
    let written = number.as_number()?.to_string();
    let end = written.find('.').map_or(written.len(), |dot| written.len().min(dot + 13));
    price::micro_of(&written[..end])
}

pub(super) fn is_pod_id(id: &str) -> bool {
    (4..=64).contains(&id.len()) && id.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-')
}

fn look_of(pod: &Value) -> Look {
    match pod["status"].as_str() {
        Some("PROVISIONING" | "STARTING" | "RUNNING") => Look::On { per_hour_micro: micro_of(&pod["cost"]) },
        Some("EXITED" | "ERROR") => Look::Stopped,
        Some("TERMINATED") => Look::Gone,
        _ => Look::Unknown,
    }
}

/// Speaks to RunPod with the person's key. It is not printed, and neither is the key.
pub struct Client {
    at: Direccion,
    key: Clave,
}

impl Client {
    /// None if there is no key.
    pub fn from_store() -> Option<Self> {
        let at = Direccion::de("https://api.runpod.io/v2").expect("address");
        Some(Self { at, key: almacen::lee(KEY_ID)? })
    }

    /// Only a test says where RunPod is.
    #[cfg(test)]
    fn at(address: &str, key: Clave) -> Self {
        Self { at: Direccion::de(address).expect("address"), key }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        vec![("Authorization", format!("Bearer {}", self.key.entera()))]
    }

    fn ask(&self, verb: &str, path: &str, body: Option<&Value>) -> Option<Respuesta> {
        asks(verb, self.at.con(path), self.headers(), body)
    }

    fn trouble(&self, answer: &Respuesta) -> Trouble {
        let kind = match answer.estado {
            401 | 403 => Kind::Key,
            402 => Kind::Balance,
            429 => Kind::Busy,
            400 | 404 | 422 => Kind::Invalid,
            _ => Kind::Refused,
        };
        let body = answer.json();
        Trouble::new(kind, body["detail"].as_str().or_else(|| body["title"].as_str()).unwrap_or_default(), &self.key)
    }

    /// Asks for the machine of a rental that is already on the disk, with its stop time inside. `_typed` is the person's
    /// word, used up here.
    pub(super) fn create(&self, lease: &Lease, _typed: Typed) -> Created {
        // It ends at its latest time, and after no longer than that from its start, whatever this computer's clock says.
        let ends = lease.hard_stop().saturating_sub(30);
        let most = ends.saturating_sub(lease.started);
        let body = json!({
            "name": lease.name(),
            "cloud": "SECURE",
            "gpu": {"id": lease.card, "count": 1},
            "image": IMAGE,
            "disk": lease.disk_gb.max(1),
            "entrypoint": ["/bin/sh", "-c"],
            "cmd": [format!("s=$(({ends}-$(date +%s))); [ $s -gt {most} ] && s={most}; [ $s -gt 0 ] && sleep $s")],
            "stopAt": rfc3339(lease.until),
            "restarts": {"policy": "NEVER", "terminateOnExit": true},
        });
        let mut headers = self.headers();
        headers.push(("Idempotency-Key", lease.ticket.clone()));
        let mut may_be_there = false;
        for _ in 0..TRIES {
            let answer = match pays(self.at.con("/pods"), headers.clone(), &body) {
                Ok(answer) => answer,
                Err(unanswered) if !unanswered.may_have_arrived && !may_be_there => {
                    return Created::Refused(Trouble::new(Kind::Offline, "", &self.key));
                }
                Err(unanswered) => {
                    may_be_there |= unanswered.may_have_arrived;
                    continue;
                }
            };
            let pod = answer.json();
            match (answer.estado, pod["id"].as_str().filter(|id| is_pod_id(id))) {
                (200 | 201, Some(id)) => {
                    let (timed, per_hour_micro) = (pod["stopAt"].is_string(), micro_of(&pod["cost"]));
                    let born = pod["createdAt"].as_str().and_then(seconds_of);
                    return Created::Taken { id: id.into(), timed, per_hour_micro, born };
                }
                // After one that may have arrived, a no says nothing of that one.
                (400..500, _) if !may_be_there => return Created::Refused(self.trouble(&answer)),
                (400..500, _) => return Created::Unknown,
                _ => may_be_there = true,
            }
        }
        Created::Unknown
    }

    /// Moves its stop time. Whether RunPod has said yes.
    pub(super) fn renews(&self, id: &str, stop_at: u64) -> bool {
        let body = json!({"stopAt": rfc3339(stop_at)});
        is_pod_id(id) && self.ask("PATCH", &format!("/pods/{id}"), Some(&body)).is_some_and(|answer| answer.estado == 200)
    }

    /// What tells one key from another without keeping any of it. `salt` is the rental's own.
    pub(super) fn print(&self, salt: &str) -> String {
        sha256_en_hex(format!("kiri-runpod:{salt}:{}", self.key.entera()).as_bytes())
    }

    /// Deletes it, which is what ends in a machine that costs nothing. Only after `looks` has said that it is the
    /// rental's. Whether it is gone.
    pub(super) fn deletes(&self, id: &str) -> bool {
        is_pod_id(id) && self.ask("DELETE", &format!("/pods/{id}"), None).is_some_and(|answer| matches!(answer.estado, 200 | 204 | 404))
    }

    /// `name` is the one its rental gave it: one with another is somebody else's.
    pub(super) fn looks(&self, id: &str, name: &str) -> Look {
        if !is_pod_id(id) {
            return Look::Unknown;
        }
        match self.ask("GET", &format!("/pods/{id}"), None) {
            Some(answer) if answer.estado == 200 => {
                let pod = answer.json();
                match pod["name"].as_str() {
                    Some(theirs) if theirs == name => look_of(&pod),
                    Some(_) => Look::NotOurs,
                    None => Look::Unknown,
                }
            }
            Some(answer) if answer.estado == 404 => Look::NotFound,
            _ => Look::Unknown,
        }
    }

    /// Every machine with a name of kiri's, through all the pages. Or why it cannot be told.
    pub(super) fn lists(&self) -> Result<Vec<Found>, Trouble> {
        let unclear = || Trouble::new(Kind::Failed, "", &self.key);
        let (mut found, mut path) = (vec![], "/pods".to_string());
        for _ in 0..PAGES {
            let Some(answer) = self.ask("GET", &path, None) else { return Err(Trouble::new(Kind::Offline, "", &self.key)) };
            if answer.estado != 200 {
                return Err(self.trouble(&answer));
            }
            let body = answer.json();
            for pod in body["pods"].as_array().ok_or_else(unclear)? {
                let Some(name) = pod["name"].as_str().filter(|name| OUR_NAMES.iter().any(|start| name.starts_with(start))) else { continue };
                let id = pod["id"].as_str().filter(|id| is_pod_id(id)).ok_or_else(unclear)?;
                found.push(Found {
                    id: id.into(),
                    name: name.into(),
                    look: look_of(pod),
                    card: pod["gpu"]["id"].as_str().filter(|card| card.len() <= 64).unwrap_or_default().into(),
                    disk_gb: pod["disk"].as_u64().and_then(|gb| u32::try_from(gb).ok()).unwrap_or(0),
                    per_hour_micro: micro_of(&pod["cost"]),
                    born: pod["createdAt"].as_str().and_then(seconds_of),
                    stops: pod["stopAt"].as_str().and_then(seconds_of),
                });
            }
            if body["pagination"]["hasNextPage"] != true {
                return Ok(found);
            }
            let cursor = body["pagination"]["nextCursor"].as_str().ok_or_else(unclear)?;
            // It goes back as it came, written so that it cannot add anything to the address.
            let written: String = cursor
                .bytes()
                .map(|byte| match byte {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
                    other => format!("%{other:02X}"),
                })
                .collect();
            path = format!("/pods?cursor={written}");
        }
        Err(unclear())
    }
}

#[cfg(test)]
pub mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;

    pub const KEY: &str = "rpa_invented-key-1234567890";

    pub struct Fake {
        pub client: Client,
        heard: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        pub fn asked(&self) -> Vec<String> {
            self.heard.lock().unwrap().clone()
        }
    }

    /// A RunPod on this computer. None hangs up without a word.
    pub fn fake_with(mut answer: impl FnMut(&str) -> Option<(u16, String)> + Send + 'static) -> Fake {
        fake_answering(move |request| (answer(request), true))
    }

    /// The same, saying too whether the request is noted.
    fn fake_answering(mut answer: impl FnMut(&str) -> (Option<(u16, String)>, bool) + Send + 'static) -> Fake {
        let listens = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v2", listens.local_addr().unwrap());
        let heard: Arc<Mutex<Vec<String>>> = Arc::default();
        let writes = heard.clone();
        std::thread::spawn(move || {
            for mut call in listens.incoming().flatten() {
                let (mut read, mut piece) = (vec![], [0; 4096]);
                loop {
                    let many = call.read(&mut piece).unwrap_or(0);
                    read.extend_from_slice(&piece[..many]);
                    let text = String::from_utf8_lossy(&read);
                    let whole = text.split_once("\r\n\r\n").is_some_and(|(head, inside)| {
                        let long = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
                        inside.len() >= long.unwrap_or(0)
                    });
                    if whole || many == 0 {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&read).into_owned();
                let (says, noted) = answer(&request);
                if noted {
                    writes.lock().unwrap().push(request.clone());
                }
                if let Some((status, body)) = says {
                    write!(call, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok();
                }
            }
        });
        Fake { client: Client::at(&address, Clave::nueva(KEY).unwrap()), heard }
    }

    /// One answer for each request, in order. A status of 0 hangs up.
    pub fn fake(answers: Vec<(u16, &str)>) -> Fake {
        let mut answers: std::collections::VecDeque<(u16, String)> = answers.into_iter().map(|(status, body)| (status, body.to_string())).collect();
        // `$NAME` in an answer is the name the machine was asked with.
        let (mut name, mut posted) = (String::new(), false);
        fake_answering(move |request| {
            // Renting asks for the list first. Unless the next answer is a list, there are no machines, and it is not noted.
            let listing = request.starts_with("GET /v2/pods ") && !posted;
            if listing && !answers.front().is_some_and(|(_, body)| body.contains("\"pods\"")) {
                return (Some((200, r#"{"pods":[],"pagination":{"hasNextPage":false}}"#.into())), false);
            }
            if request.starts_with("POST ") {
                posted = true;
                if let Some(rest) = request.split_once(r#""name":""#) {
                    name = rest.1.chars().take_while(|letter| *letter != '"').collect();
                }
            }
            (answers.pop_front().filter(|(status, _)| *status != 0).map(|(status, body)| (status, body.replace("$NAME", &name))), true)
        })
    }

    #[test]
    fn only_the_phrase_for_that_price_makes_it() {
        let plan = Plan { card: "a".into(), card_name: "a".into(), card_per_hour_micro: 1, per_hour_micro: 1, disk_gb: 1, limit_micro: 230_000, longest: 1 };
        let right = phrase(230_000);
        assert!(right.contains("$0.23"), "{right}");
        let typed = Typed::from(&format!("  {right} "), &plan).unwrap();
        assert!(typed.is_for(&plan));
        for other in [Plan { card: "b".into(), ..plan.clone() }, Plan { disk_gb: 2, ..plan.clone() }, Plan { limit_micro: 240_000, ..plan.clone() }] {
            assert!(!typed.is_for(&other), "{other:?}");
        }
        for wrong in ["", "yes", "rent", &phrase(240_000), &right.to_uppercase(), &format!("{right}!")] {
            assert!(Typed::from(wrong, &plan).is_none(), "{wrong}");
        }
    }

    #[test]
    fn times_and_prices_are_written_and_read_whole() {
        assert_eq!([0, 1_800_000_000, 1_835_481_599].map(rfc3339), ["1970-01-01T00:00:00Z", "2027-01-15T08:00:00Z", "2028-02-29T23:59:59Z"]);
        for seconds in [0, 1_800_000_000, 1_835_481_599] {
            assert_eq!(seconds_of(&rfc3339(seconds)), Some(seconds));
        }
        assert_eq!(seconds_of("2027-01-15T09:00:00.5+01:00"), Some(1_800_000_000));
        assert_eq!(["", "yesterday", "2027-13-01T00:00:00Z"].map(seconds_of), [None; 3]);
        assert_eq!([json!(0.89), json!(1), json!("0.89"), json!(null)].map(|one| micro_of(&one)), [Some(890_000), Some(1_000_000), None, None]);
    }

    #[test]
    fn a_name_that_would_lead_elsewhere_takes_the_key_nowhere() {
        let fake = fake(vec![]);
        for bad in ["../keys", "a/b", "pod@evil.example", ""] {
            assert!(!fake.client.deletes(bad) && !fake.client.renews(bad, 1), "{bad}");
        }
        assert!(fake.asked().is_empty());
    }
}
