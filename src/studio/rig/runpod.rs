//! How RunPod's API v2 is spoken to (api.runpod.io/v2/openapi.json, read on 2026-12-29).
//!
//! `stopAt` only stops a machine, it does not delete it. A stopped one is not charged for its container disk, but it is for
//! a volume disk: none is ever asked for, so a stopped one costs nothing, and it is deleted as soon as it is seen. Its own
//! command ends at the latest time it may be on, and RunPod deletes one whose command ends.

use rust_i18n::t;
use serde_json::{Value, json};

use super::super::price;
use super::super::provider::{Kind, Trouble, asks, pays};
use super::lease::Lease;
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// Under which name the Credential Manager keeps the key.
pub const KEY_ID: &str = "runpod";
pub const KEYS_PAGE: &str = "https://console.runpod.io/user/settings";
/// RunPod says that it stops a machine "usually within about 90 seconds" of its time.
pub const STOPS_WITHIN: u64 = 90;
/// A small public image: the machine of step 1 does nothing.
const IMAGE: &str = "alpine:3.21";
/// How many times a creation whose answer is lost is asked, always with the same key.
const TRIES: u32 = 3;

/// What the person has to write to rent for at most this.
pub fn phrase(limit_micro: u64) -> String {
    t!("rig_engine.phrase", price = price::shown(limit_micro)).into_owned()
}

/// That the person has written the phrase, for a price. There is no other way to make one, and it is used once.
#[derive(Debug)]
pub struct Typed {
    price: u64,
}

impl Typed {
    pub fn from(written: &str, price: u64) -> Option<Self> {
        (written.trim() == phrase(price)).then_some(Self { price })
    }

    pub(super) fn price(&self) -> u64 {
        self.price
    }
}

pub(super) enum Created {
    Taken { id: String, timed: bool, per_hour_micro: Option<u64> },
    /// Nothing was rented.
    Refused(Trouble),
    Unknown,
}

pub(super) enum Look {
    On { per_hour_micro: Option<u64> },
    Stopped,
    Gone,
    Unknown,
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

/// Their price an hour, a number, in whole millionths. Up, never down.
fn micro_of(number: &Value) -> Option<u64> {
    let written = number.as_number()?.to_string();
    let end = written.find('.').map_or(written.len(), |dot| written.len().min(dot + 13));
    price::micro_of(&written[..end])
}

fn is_pod_id(id: &str) -> bool {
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
        let ends = lease.hard_stop().saturating_sub(30);
        let body = json!({
            "name": lease.name(),
            "cloud": "SECURE",
            "gpu": {"id": lease.card, "count": 1},
            "image": IMAGE,
            "disk": lease.disk_gb.max(1),
            "entrypoint": ["/bin/sh", "-c"],
            "cmd": [format!("s=$(({ends}-$(date +%s))); [ $s -gt 0 ] && sleep $s")],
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
                    return Created::Taken { id: id.into(), timed, per_hour_micro };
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

    /// Deletes it, which is what ends in a machine that costs nothing. Whether it is gone.
    pub(super) fn stops(&self, id: &str) -> bool {
        is_pod_id(id) && self.ask("DELETE", &format!("/pods/{id}"), None).is_some_and(|answer| matches!(answer.estado, 200 | 204 | 404))
    }

    pub(super) fn looks(&self, id: &str) -> Look {
        if !is_pod_id(id) {
            return Look::Unknown;
        }
        match self.ask("GET", &format!("/pods/{id}"), None) {
            Some(answer) if answer.estado == 200 => look_of(&answer.json()),
            Some(answer) if answer.estado == 404 => Look::Gone,
            _ => Look::Unknown,
        }
    }

    /// Looks for one by its name. None if it cannot be told, Some(None) if RunPod has none with it.
    pub(super) fn finds(&self, name: &str) -> Option<Option<(String, Look)>> {
        let answer = self.ask("GET", "/pods", None).filter(|answer| answer.estado == 200)?;
        let body = answer.json();
        let ours = body["pods"].as_array()?.iter().find(|pod| pod["name"] == name);
        match ours {
            Some(pod) => Some(Some((pod["id"].as_str().filter(|id| is_pod_id(id))?.to_string(), look_of(pod)))),
            // With more pages, it may be in another.
            None => (body["pagination"]["hasNextPage"] != true).then_some(None),
        }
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
                writes.lock().unwrap().push(request.clone());
                if let Some((status, body)) = answer(&request) {
                    write!(call, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).ok();
                }
            }
        });
        Fake { client: Client::at(&address, Clave::nueva(KEY).unwrap()), heard }
    }

    /// One answer for each request, in order. A status of 0 hangs up.
    pub fn fake(answers: Vec<(u16, &str)>) -> Fake {
        let mut answers: std::collections::VecDeque<(u16, String)> = answers.into_iter().map(|(status, body)| (status, body.to_string())).collect();
        fake_with(move |_| answers.pop_front().filter(|(status, _)| *status != 0))
    }

    #[test]
    fn only_the_phrase_for_that_price_makes_it() {
        let right = phrase(230_000);
        assert!(right.contains("$0.23"), "{right}");
        assert!(Typed::from(&format!("  {right} "), 230_000).is_some());
        for wrong in ["", "yes", "rent", &phrase(240_000), &right.to_uppercase(), &format!("{right}!")] {
            assert!(Typed::from(wrong, 230_000).is_none(), "{wrong}");
        }
    }

    #[test]
    fn times_and_prices_are_written_and_read_whole() {
        assert_eq!([0, 1_800_000_000, 1_835_481_599].map(rfc3339), ["1970-01-01T00:00:00Z", "2027-01-15T08:00:00Z", "2028-02-29T23:59:59Z"]);
        assert_eq!([json!(0.89), json!(1), json!("0.89"), json!(null)].map(|one| micro_of(&one)), [Some(890_000), Some(1_000_000), None, None]);
    }

    #[test]
    fn a_name_that_would_lead_elsewhere_takes_the_key_nowhere() {
        let fake = fake(vec![]);
        for bad in ["../keys", "a/b", "pod@evil.example", ""] {
            assert!(!fake.client.stops(bad) && !fake.client.renews(bad, 1), "{bad}");
        }
        assert!(fake.asked().is_empty());
    }
}
