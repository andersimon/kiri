//! What every provider is asked, in one shape: send a shot, ask how it goes, stop it. Each one's words are in its file.
//!
//! A request that costs money is made once. If its answer is lost, or unclear about money, the shot is `Unknown`: it may
//! have been charged, so it is never called failed and never sent again by itself. All of this takes a while: never on the
//! window's thread.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::models::{Model, Provider, Quality, Route, Shape};
use super::{fal, runware};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::{self, Fallo, Peticion, Respuesta, Unanswered};

/// Enough for a request with ten pictures inside on a slow line.
const SENDING: Duration = Duration::from_secs(180);
const ASKING: Duration = Duration::from_secs(30);

/// The pictures that go with a shot, already as `data:` addresses. No model takes both kinds at once.
#[derive(Clone, PartialEq)]
pub enum Pictures {
    None,
    Frames { first: String, last: Option<String> },
    Cast(Vec<String>),
}

/// All a provider needs to make a shot.
pub struct Request {
    /// Made by Lup before sending. Runware takes it as the job's own, and refuses it twice.
    pub job: String,
    pub model: &'static Model,
    pub route: &'static Route,
    pub quality: Quality,
    pub seconds: u32,
    pub shape: Shape,
    /// With the names of the cast already in the model's words.
    pub prompt: String,
    pub seed: u32,
    pub pictures: Pictures,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Key,
    Balance,
    /// It does not take the request as it is written.
    Invalid,
    /// It does not want to make that.
    Refused,
    Failed,
    /// There was too much going on there, and it was turned away.
    Busy,
    /// It never left this computer.
    Offline,
}

/// Why it did not go, with the provider's own words if it gave any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub said: String,
}

impl Trouble {
    /// Their words are something from the internet: short, on one line, and without addresses nor the key.
    pub fn new(kind: Kind, said: &str, key: &Clave) -> Self {
        let without = said.replace(key.entera(), "");
        let words = without.split_whitespace().filter(|word| !word.contains("://"));
        let said: String = words.collect::<Vec<_>>().join(" ").chars().filter(|letter| !letter.is_control()).take(300).collect();
        Self { kind, said }
    }
}

#[derive(Debug, PartialEq)]
pub enum Sent {
    /// It has it, under this name.
    Taken(String),
    /// Turned away before running: it costs nothing.
    Refused(Trouble),
    /// Turned away because there is too much going on: it costs nothing, and it can be tried again.
    Busy,
    /// It never left.
    NotSent(Fallo),
    Unknown,
}

/// A finished clip, still at the provider's. Whoever has the address can open it: it is not written anywhere.
#[derive(Debug, PartialEq)]
pub struct Output {
    pub address: String,
    pub seed: Option<u64>,
    /// What it says it has charged.
    pub micro: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Look {
    /// In line, with so many ahead if it says.
    Waiting(Option<u32>),
    Making,
    Done(Output),
    /// The shot is over, without a clip.
    Failed(Trouble),
    /// It is about the key or the credit, and says nothing of the shot.
    Account(Trouble),
    /// It knows of no such shot.
    NoRecord,
    /// It says that it is over, and nothing that is understood of how. It is asked again, but not for ever.
    Unclear,
    /// No usable answer: it is asked again.
    NoAnswer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    Yes,
    /// It was already being made, or finished: it goes on, and it is charged.
    TooLate,
    NoAnswer,
}

/// Where each provider is. The tests point it at a server on this computer.
#[derive(Clone)]
pub struct Addresses {
    pub fal: Direccion,
    /// Where fal says what something would cost, at the person's own prices.
    pub fal_prices: Direccion,
    pub runware: Direccion,
}

impl Default for Addresses {
    fn default() -> Self {
        let at = |address| Direccion::de(address).expect("address");
        Self {
            fal: at("https://queue.fal.run"),
            fal_prices: at("https://api.fal.ai/v1/models/pricing/estimate?expand=account_pricing"),
            runware: at("https://api.runware.ai/v1"),
        }
    }
}

impl Addresses {
    pub fn send(&self, request: &Request, key: &Clave) -> Sent {
        match request.route.provider {
            Provider::Fal => fal::send(&self.fal, request, key),
            Provider::Runware => runware::send(&self.runware, request, key),
        }
    }

    /// `remote` is what `Taken` said. It comes from a file of the project, so each provider looks at it before using it.
    pub fn look(&self, route: &Route, remote: &str, key: &Clave) -> Look {
        match route.provider {
            Provider::Fal => fal::look(&self.fal, route, remote, key),
            Provider::Runware => runware::look(&self.runware, remote, key),
        }
    }

    pub fn stop(&self, route: &Route, remote: &str, key: &Clave) -> Stopped {
        match route.provider {
            Provider::Fal => fal::stop(&self.fal, route, remote, key),
            // It documents no way to.
            Provider::Runware => Stopped::TooLate,
        }
    }
}

impl Provider {
    /// Whether a shot already sent can be asked to stop.
    pub fn can_stop(self) -> bool {
        self == Self::Fal
    }

    /// Whether a shot whose answer was lost can be looked for: the name is Lup's own, so it is known.
    pub fn finds_lost_shots(self) -> bool {
        self == Self::Runware
    }
}

/// The one request that costs money. Nothing here ever makes it twice.
pub(super) fn pays(a: Direccion, headers: Vec<(&'static str, String)>, body: &Value) -> Result<Respuesta, Unanswered> {
    let cuerpo = Some(body.to_string());
    red::asks("POST", &Peticion { a, cabeceras: headers, cuerpo, paciencia: SENDING, tope: 1 << 20 })
}

/// Any other: it costs nothing, and can be repeated.
pub(super) fn asks(verb: &str, a: Direccion, headers: Vec<(&'static str, String)>, body: Option<&Value>) -> Option<Respuesta> {
    let cuerpo = body.map(Value::to_string);
    red::asks(verb, &Peticion { a, cabeceras: headers, cuerpo, paciencia: ASKING, tope: 4 << 20 }).ok()
}

/// A name a provider gave to a job, fit to go in an address: it may come from a file that somebody else wrote.
pub(super) fn is_plain_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|letter| letter.is_ascii_alphanumeric() || letter == b'-')
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn key() -> Clave {
        Clave::nueva("invented-key-1234567890").unwrap()
    }

    pub fn request(model: &str, provider: Provider, pictures: Pictures) -> Request {
        let model = Model::of(model).unwrap();
        Request {
            job: "3f2b8c1a-1111-4222-8333-444455556666".into(),
            model,
            route: model.route(provider).unwrap(),
            quality: Quality::Draft,
            seconds: model.nearest_length(5),
            shape: Shape::Wide,
            prompt: "a harbour at dawn".into(),
            seed: 7,
            pictures,
        }
    }

    #[test]
    fn their_words_come_without_the_key_nor_addresses() {
        let said = "Bad key invented-key-1234567890\r\nsee https://evil.example/x now\u{7}";
        assert_eq!(Trouble::new(Kind::Key, said, &key()).said, "Bad key see now");
        assert_eq!(Trouble::new(Kind::Key, &"a".repeat(1_000), &key()).said.len(), 300);
    }

    #[test]
    fn a_name_that_would_lead_elsewhere_is_not_one() {
        assert!(is_plain_id("764cabcf-b745-4b3e-ae38-1200304cf45b"));
        for bad in ["", "short", "../../../v1/keys", "764cabcf/../x", "764cabcf?x=12345", "764cabcf@evil.example", &"a".repeat(65)] {
            assert!(!is_plain_id(bad), "{bad}");
        }
    }
}
