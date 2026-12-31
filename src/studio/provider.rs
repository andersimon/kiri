//! What every provider is asked, in one shape: send a shot, ask how it goes, stop it. Each one's words are in its file.
//!
//! A request that costs money is made once. If its answer is lost, or unclear about money, the shot is `Unknown`: it may
//! have been charged, so it is never called failed and never sent again by itself. All of this takes a while: never on the
//! window's thread.

use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::models::{Model, Provider, Quality, Route, Shape, StillRoute};
use super::{fal, kie, pika, replicate, runware, vercel};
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
#[derive(Clone)]
pub struct Request {
    /// Made by kiri before sending. Runware takes it as the job's own, and refuses it twice.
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
    /// The provider's name for the draft this finishes: the same take at full size. Then the words and the pictures are the
    /// draft's, and are not sent.
    pub finishes: Option<String>,
    /// The most it may cost, in millionths of a dollar, where the provider can be told.
    pub most_micro: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Key,
    Balance,
    /// It asks for a membership before it makes anything. Pika's.
    Membership,
    /// It would have charged more than it was told it could, and made nothing.
    Price,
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
    /// It is already made, and this is it: there is nothing to ask for later.
    Made(Made),
    Unknown,
}

#[derive(Debug, PartialEq)]
pub enum Made {
    Bytes(Vec<u8>),
    At(String),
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
    /// It was made, and is no longer kept there.
    Gone,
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
    pub pika: Direccion,
    pub replicate: Direccion,
    pub vercel: Direccion,
    pub kie: Direccion,
}

impl Default for Addresses {
    fn default() -> Self {
        let at = |address| Direccion::de(address).expect("address");
        Self {
            fal: at("https://queue.fal.run"),
            fal_prices: at("https://api.fal.ai/v1/models/pricing/estimate?expand=account_pricing"),
            runware: at("https://api.runware.ai/v1"),
            pika: at("https://api.dev.pika.art"),
            replicate: at("https://api.replicate.com/v1"),
            vercel: at("https://ai-gateway.vercel.sh/v1"),
            kie: at("https://api.kie.ai"),
        }
    }
}

impl Addresses {
    /// Puts the pictures where the provider can take them from, if it does not take them inside the request. It is before
    /// paying: if one does not get there, nothing has been sent.
    fn hosts(&self, provider: Provider, pictures: &[String], key: &Clave) -> Result<Vec<String>, Sent> {
        let puts: fn(&Direccion, &Picture, &Clave) -> Result<String, Sent> = match provider {
            Provider::Fal | Provider::Runware | Provider::Vercel => return Ok(pictures.to_vec()),
            Provider::Pika => pika::upload,
            Provider::Replicate => replicate::upload,
            Provider::Kie => kie::upload,
        };
        let at = match provider {
            Provider::Pika => &self.pika,
            Provider::Replicate => &self.replicate,
            _ => &self.kie,
        };
        let invalid = || Sent::Refused(Trouble { kind: Kind::Invalid, said: String::new() });
        pictures.iter().map(|one| puts(at, &Picture::of(one).ok_or_else(invalid)?, key)).collect()
    }

    pub fn send(&self, request: &Request, key: &Clave) -> Sent {
        let provider = request.route.provider;
        let mut request = request.clone();
        let hosted = match &request.pictures {
            Pictures::None => Ok(Pictures::None),
            Pictures::Cast(all) => self.hosts(provider, all, key).map(Pictures::Cast),
            Pictures::Frames { first, last } => {
                let all: Vec<String> = [first.clone()].into_iter().chain(last.clone()).collect();
                self.hosts(provider, &all, key).map(|all| Pictures::Frames { first: all[0].clone(), last: all.get(1).cloned() })
            }
        };
        // Once it is there it cannot be measured, and one of the models has to be told its shape.
        let first = match &request.pictures {
            Pictures::Frames { first, .. } => Some(first.clone()),
            _ => None,
        };
        match hosted {
            Ok(pictures) => request.pictures = pictures,
            Err(why) => return why,
        }
        match provider {
            Provider::Fal => fal::send(&self.fal, &request, key),
            Provider::Runware => runware::send(&self.runware, &request, key),
            Provider::Pika => pika::send(&self.pika, &request, first.as_deref(), key),
            Provider::Replicate => replicate::send(&self.replicate, &request, key),
            Provider::Kie => kie::send(&self.kie, &request, key),
            // It is only for stills, and no video model has it.
            Provider::Vercel => Sent::Refused(Trouble { kind: Kind::Invalid, said: String::new() }),
        }
    }

    /// A still. `asks` makes what is sent out of the addresses of its pictures.
    pub fn send_still(&self, still: &StillRequest, asks: impl FnOnce(&[String]) -> (String, Value), key: &Clave) -> Sent {
        let pictures = match self.hosts(still.provider, &still.pictures, key) {
            Ok(pictures) => pictures,
            Err(why) => return why,
        };
        let (endpoint, body) = asks(&pictures);
        match still.provider {
            Provider::Fal => fal::send_still(&self.fal, &endpoint, &body, key),
            Provider::Pika => pika::submit(&self.pika, &endpoint, body, &still.job, Some(still.most_micro), key),
            Provider::Replicate => replicate::submit(&self.replicate, &endpoint, &body, key),
            Provider::Kie => kie::submit(&self.kie, &endpoint, &body, key),
            Provider::Vercel => vercel::send(&self.vercel, &body, key),
            // No still model is asked of it.
            Provider::Runware => Sent::Refused(Trouble { kind: Kind::Invalid, said: String::new() }),
        }
    }

    /// `remote` is what `Taken` said. It comes from a file of the project, so each provider looks at it before using it.
    pub fn look(&self, route: &Route, remote: &str, key: &Clave) -> Look {
        match route.provider {
            Provider::Fal => fal::look(&self.fal, route, remote, key),
            Provider::Runware => runware::look(&self.runware, remote, key),
            other => self.looks(other, remote, key),
        }
    }

    pub fn look_still(&self, route: &StillRoute, remote: &str, key: &Clave) -> Look {
        match route.provider {
            Provider::Fal => fal::look_still(&self.fal, route.app, remote, key),
            other => self.looks(other, remote, key),
        }
    }

    /// Those that are asked the same way for a clip and for a picture.
    fn looks(&self, provider: Provider, remote: &str, key: &Clave) -> Look {
        match provider {
            _ if !is_plain_id(remote) => Look::NoRecord,
            Provider::Pika => pika::look(&self.pika, remote, key),
            Provider::Replicate => replicate::look(&self.replicate, remote, key),
            Provider::Kie => kie::look(&self.kie, remote, key),
            _ => Look::NoRecord,
        }
    }

    pub fn stop(&self, route: &Route, remote: &str, key: &Clave) -> Stopped {
        match route.provider {
            Provider::Fal => fal::stop(&self.fal, route, remote, key),
            _ if !is_plain_id(remote) => Stopped::TooLate,
            Provider::Pika => pika::stop(&self.pika, remote, key),
            Provider::Replicate => replicate::stop(&self.replicate, remote, key),
            // They document no way to.
            Provider::Runware | Provider::Kie | Provider::Vercel => Stopped::TooLate,
        }
    }
}

/// What does not depend on how each provider wants a still said.
pub struct StillRequest {
    pub provider: Provider,
    pub job: String,
    /// As `data:` addresses.
    pub pictures: Vec<String>,
    pub most_micro: u64,
}

/// A picture taken out of its `data:` address, to be put somewhere else.
pub(super) struct Picture {
    /// "png", "jpeg" or "webp".
    pub kind: String,
    /// As it was in the address.
    pub base64: String,
    pub bytes: Vec<u8>,
}

impl Picture {
    fn of(address: &str) -> Option<Self> {
        let (kind, base64) = address.strip_prefix("data:image/")?.split_once(";base64,")?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(base64).ok()?;
        matches!(kind, "png" | "jpeg" | "webp").then(|| Self { kind: kind.into(), base64: base64.into(), bytes })
    }

    pub fn name(&self) -> String {
        format!("{}.{}", uuid::Uuid::new_v4(), if self.kind == "jpeg" { "jpg" } else { &self.kind })
    }
}

/// How an upload that did not get there is told. Nothing was paid for, whatever its answer.
pub(super) fn not_uploaded(answer: Result<Respuesta, Unanswered>, trouble: impl FnOnce(&Respuesta) -> Option<Trouble>) -> Sent {
    match answer {
        Err(unanswered) => Sent::NotSent(unanswered.why),
        Ok(answer) if answer.estado == 429 => Sent::Busy,
        Ok(answer) => trouble(&answer).map_or(Sent::NotSent(Fallo::NoLlega), Sent::Refused),
    }
}

/// An address that came in an answer, for something to be put in or taken from: encrypted and out of the house.
pub(super) fn outside(address: &str) -> Option<Direccion> {
    Direccion::de(address).ok().filter(super::clip::may_be_fetched)
}

impl Provider {
    /// Whether a shot already sent can be asked to stop.
    pub fn can_stop(self) -> bool {
        matches!(self, Self::Fal | Self::Pika | Self::Replicate)
    }

    /// Whether a shot whose answer was lost can be looked for: the name is kiri's own, so it is known.
    pub fn finds_lost_shots(self) -> bool {
        self == Self::Runware
    }

    /// What goes with the question for a finished clip. Only Replicate's own files may ask for the key, and it goes nowhere
    /// else, whatever address the answer had.
    pub fn to_fetch(self, address: &str, key: Option<&Clave>) -> Vec<(&'static str, String)> {
        let own = |a: &Direccion| a.cifrada && (a.servidor == "replicate.delivery" || a.servidor.ends_with(".replicate.delivery"));
        match key {
            Some(key) if self == Self::Replicate && Direccion::de(address).is_ok_and(|a| own(&a)) => {
                vec![("Authorization", format!("Bearer {}", key.entera()))]
            }
            _ => vec![],
        }
    }
}

/// The one request that costs money. Nothing here ever makes it twice.
pub(super) fn pays(a: Direccion, headers: Vec<(&'static str, String)>, body: &Value) -> Result<Respuesta, Unanswered> {
    let cuerpo = Some(body.to_string());
    red::asks("POST", &Peticion { a, cabeceras: headers, cuerpo, paciencia: SENDING, tope: 1 << 20 })
}

/// The same for one that answers with the picture itself: it takes as long as making it, and weighs what it weighs.
pub(super) fn pays_and_waits(a: Direccion, headers: Vec<(&'static str, String)>, body: &Value) -> Result<Respuesta, Unanswered> {
    let cuerpo = Some(body.to_string());
    red::asks("POST", &Peticion { a, cabeceras: headers, cuerpo, paciencia: Duration::from_secs(600), tope: 64 << 20 })
}

/// A picture on its way to a provider. It costs nothing.
pub(super) fn puts(verb: &str, a: Direccion, headers: Vec<(&'static str, String)>, bytes: &[u8]) -> Result<Respuesta, Unanswered> {
    red::sends_bytes(verb, &Peticion { a, cabeceras: headers, cuerpo: None, paciencia: SENDING, tope: 1 << 20 }, bytes)
}

/// Any other: it costs nothing, and can be repeated.
pub(super) fn asks(verb: &str, a: Direccion, headers: Vec<(&'static str, String)>, body: Option<&Value>) -> Option<Respuesta> {
    let cuerpo = body.map(Value::to_string);
    red::asks(verb, &Peticion { a, cabeceras: headers, cuerpo, paciencia: ASKING, tope: 4 << 20 }).ok()
}

/// A name a provider gave to a job, fit to go in an address: it may come from a file that somebody else wrote.
pub(super) fn is_plain_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, b'-' | b'_'))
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
            finishes: None,
            most_micro: None,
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
