//! Runware, as Aura speaks to it: a list with one task in each request. What each error means was taken from Aura's table.
//!
//! The job's name is kiri's own and is refused twice, so a lost answer can be looked for. Where a reply is unclear about
//! money it stays unclear.

use serde_json::{Value, json};

use super::provider::{Kind, Look, Output, Pictures, Request, Sent, Trouble, asks, is_plain_id, pays};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// How long it keeps the finished clip.
const KEPT_SECONDS: u32 = 7 * 24 * 60 * 60;

fn headers(key: &Clave) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {}", key.entera()))]
}

fn body(request: &Request) -> Value {
    let Request { job, model, route, quality, seconds, shape, prompt, seed, pictures, .. } = request;
    let size = route.size(*quality);
    let mut task = json!({
        "taskType": "videoInference",
        "taskUUID": job,
        "model": route.at,
        "positivePrompt": prompt,
        "duration": seconds,
        "deliveryMethod": "async",
        "ttl": KEPT_SECONDS,
        "includeCost": true,
    });
    if route.seeded(model) {
        task["seed"] = json!(seed);
    }
    // Sound is said wherever there is a switch for it: at some it has a price of its own.
    match model.id {
        "veo-3.1-fast" => task["providerSettings"] = json!({"google": {"generateAudio": true}}),
        // These rewrite the words by themselves unless told not to: a master would not be made from those of its draft.
        "wan-3.0" => task["settings"] = json!({"audio": true, "promptExtend": false}),
        "h3" | "h3-max-turbo" => task["settings"] = json!({"promptExpansion": "disabled"}),
        "seedance-2.6" | "seedance-2.6-flash" | "pixverse-v7" | "happy-wan" => task["settings"] = json!({"audio": true}),
        // The others have no such switch, and refuse the whole for it.
        _ => {}
    }
    match pictures {
        Pictures::Frames { first, last } => {
            // Beside a first picture they take the name of the size and not its pixels: the clip has the picture's shape.
            task["resolution"] = if size.name == "2K" { "1440p" } else { size.name }.into();
            let first = json!({"image": first, "frame": "first"});
            let last = last.as_ref().map(|last| json!({"image": last, "frame": "last"}));
            let frames: Vec<Value> = [first].into_iter().chain(last).collect();
            task["inputs"] = json!({"frameImages": frames});
        }
        others => {
            let (width, height) = size.pixels(*shape);
            (task["width"], task["height"]) = (width.into(), height.into());
            if let Pictures::Cast(cast) = others {
                task["inputs"] = json!({"referenceImages": cast});
            }
        }
    }
    json!([task])
}

/// What one of its codes means. Of those not here nothing is known.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meaning {
    Of(Kind),
    Busy,
    Duplicate,
    NoRecord,
    /// Its own trouble, which says nothing about the task.
    Theirs,
}

fn meaning(code: &str) -> Option<Meaning> {
    Some(match code {
        "invalidApiKey" | "missingApiKey" => Meaning::Of(Kind::Key),
        "missingParameter" | "unsupportedParameter" | "invalidType" | "invalidValue" | "conflictParameters" | "invalidMedia"
        | "unreachableMedia" | "invalidArrayCount" | "inferenceRateLimitRequestTooLarge" => Meaning::Of(Kind::Invalid),
        "rejectedContent" | "invalidProviderContent" | "sensitiveContentDetected" | "contentPolicyViolation"
        | "providerContentPolicyViolation" | "unsafeContentDetected" | "nsfwContentDetected" | "promptBlocked" | "imageBlocked"
        | "moderationFailed" => Meaning::Of(Kind::Refused),
        "rejectedRequest" | "failedGeneration" | "unavailableProvider" | "timedOutTask" | "timeoutProvider" => {
            Meaning::Of(Kind::Failed)
        }
        "serviceOverloaded" | "inferenceRateLimitExceeded" => Meaning::Busy,
        "conflictTaskUUID" => Meaning::Duplicate,
        "internalServerError" | "internalError" | "serverError" | "serviceUnavailable" | "serverUnavailable"
        | "temporarilyUnavailable" | "unknownError" | "undefinedError" | "defaultError" | "unrecognizedResponse"
        | "unknownErrorWhileReadingResults" => Meaning::Theirs,
        other if other.contains("Credits") || other.contains("Balance") => Meaning::Of(Kind::Balance),
        other if other.ends_with("NotFound") => Meaning::NoRecord,
        _ => return None,
    })
}

/// The parts of a reply that are about this job, or about nobody.
struct Reply {
    rows: Vec<Value>,
    errors: Vec<Value>,
}

impl Reply {
    fn of(answer: &Respuesta, job: &str) -> Option<Self> {
        let body = answer.json();
        if !body.is_object() {
            return None;
        }
        let list = |name: &str| body[name].as_array().cloned().unwrap_or_default();
        let rows = list("data").into_iter().filter(|row| row["taskUUID"] == job).collect();
        let nobody = |error: &Value| matches!(error["taskUUID"].as_str(), None | Some("" | "N/A"));
        let errors = list("errors").into_iter().filter(|error| error["taskUUID"] == job || nobody(error)).collect();
        Some(Self { rows, errors })
    }

    fn meanings(&self) -> impl Iterator<Item = (&Value, Option<Meaning>)> {
        self.errors.iter().map(|error| (error, meaning(error["code"].as_str().unwrap_or_default())))
    }

    fn has(&self, what: Meaning) -> bool {
        self.meanings().any(|(_, meaning)| meaning == Some(what))
    }

    /// The first of these kinds that is there.
    fn trouble(&self, kinds: &[Kind], key: &Clave) -> Option<Trouble> {
        kinds.iter().find_map(|kind| {
            let (error, _) = self.meanings().find(|(_, meaning)| *meaning == Some(Meaning::Of(*kind)))?;
            Some(Trouble::new(*kind, error["message"].as_str().unwrap_or_default(), key))
        })
    }
}

/// What the status alone says about the account.
fn about_the_account(answer: &Respuesta, reply: Option<&Reply>, key: &Clave) -> Option<Trouble> {
    let kind = match answer.estado {
        401 | 403 => Kind::Key,
        402 => Kind::Balance,
        _ => return reply?.trouble(&[Kind::Key, Kind::Balance], key),
    };
    let said = reply.and_then(|reply| reply.errors.first()?["message"].as_str().map(String::from)).unwrap_or_default();
    Some(Trouble::new(kind, &said, key))
}

pub fn send(at: &Direccion, request: &Request, key: &Clave) -> Sent {
    match pays(at.clone(), headers(key), &body(request)) {
        Ok(answer) => read_sent(&answer, &request.job, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

fn read_sent(answer: &Respuesta, job: &str, key: &Clave) -> Sent {
    let reply = Reply::of(answer, job);
    let taken = || Sent::Taken(job.to_string());
    if let Some(reply) = &reply {
        // It already has one with this name: the shot is on its way.
        if reply.has(Meaning::Duplicate) {
            return taken();
        }
        // It was taken, whatever else is said: how it ended comes with the next look, and it may have been charged.
        if !reply.rows.is_empty() {
            return taken();
        }
    }
    // A server that breaks says nothing for sure about what it was sent.
    if answer.estado >= 500 {
        return Sent::Unknown;
    }
    if let Some(trouble) = about_the_account(answer, reply.as_ref(), key) {
        return Sent::Refused(trouble);
    }
    if answer.estado == 429 || reply.as_ref().is_some_and(|reply| reply.has(Meaning::Busy)) {
        return Sent::Busy;
    }
    // To have failed is not to have been turned away: it may have been taken.
    let refused = reply.and_then(|reply| reply.trouble(&[Kind::Refused, Kind::Invalid], key));
    refused.map_or(Sent::Unknown, Sent::Refused)
}

pub fn look(at: &Direccion, remote: &str, key: &Clave) -> Look {
    if !is_plain_id(remote) {
        return Look::NoRecord;
    }
    let ask = |task: &str| asks("POST", at.clone(), headers(key), Some(&json!([{"taskType": task, "taskUUID": remote}])));
    let looked = ask("getResponse").map_or(Look::NoAnswer, |answer| read_look(&answer, remote, key));
    if looked != Look::NoRecord {
        return looked;
    }
    // An empty answer is normal while it settles in. Its record says whether it ever arrived.
    let Some(answer) = ask("getTaskDetails") else { return Look::NoAnswer };
    match Reply::of(&answer, remote) {
        Some(reply) if reply.has(Meaning::NoRecord) => Look::NoRecord,
        Some(reply) if !reply.rows.is_empty() => Look::Making,
        _ => Look::NoAnswer,
    }
}

/// Up, but not because of how a computer writes 4.03.
fn micro_charged(cost: f64) -> u64 {
    ((cost * 1e8).round() / 100.).ceil() as u64
}

fn read_look(answer: &Respuesta, job: &str, key: &Clave) -> Look {
    let Some(reply) = Reply::of(answer, job) else { return Look::NoAnswer };
    // A finished clip is brought whatever else is said.
    if let Some(done) = reply.rows.iter().find(|row| row["status"] == "success") {
        let Some(address) = done["videoURL"].as_str() else { return Look::Unclear };
        let micro = done["cost"].as_f64().filter(|cost| *cost >= 0.).map(micro_charged);
        return Look::Done(Output { address: address.into(), seed: done["seed"].as_u64(), micro });
    }
    if let Some(trouble) = about_the_account(answer, Some(&reply), key) {
        return Look::Account(trouble);
    }
    // A complaint about the question is not one about the shot.
    let about_the_shot = |error: &Value| error["taskUUID"] == job && !matches!(error["taskType"].as_str(), Some("getResponse" | "getTaskDetails"));
    let own = Reply { rows: vec![], errors: reply.errors.iter().filter(|error| about_the_shot(error)).cloned().collect() };
    if let Some(trouble) = own.trouble(&[Kind::Refused, Kind::Failed, Kind::Invalid], key) {
        return Look::Failed(trouble);
    }
    if reply.has(Meaning::NoRecord) {
        return Look::NoRecord;
    }
    if !reply.errors.is_empty() || answer.estado >= 300 {
        return Look::NoAnswer;
    }
    // A row named after the question, and not after a clip, is how it says it knows of none.
    match reply.rows.iter().find(|row| row["taskType"] != "getResponse") {
        Some(row) if row["status"] == "error" => Look::Failed(Trouble::new(Kind::Failed, "", key)),
        Some(_) => Look::Making,
        None => Look::NoRecord,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::super::models::{MODELS, Provider, Quality, Shape};
    use super::super::provider::tests::{key, request};
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    const JOB: &str = "3f2b8c1a-1111-4222-8333-444455556666";
    const TAKEN: &str = r#"{"data":[{"taskType":"videoInference","taskUUID":"3f2b8c1a-1111-4222-8333-444455556666"}]}"#;

    fn at(answers: Vec<(u16, &'static str)>) -> (Direccion, Receiver<String>) {
        let (address, heard) = servidor(answers);
        (Direccion::de(&address).unwrap(), heard)
    }

    fn error(code: &str) -> &'static str {
        format!(r#"{{"errors":[{{"code":"{code}","message":"why","taskType":"videoInference","taskUUID":"{JOB}"}}]}}"#).leak()
    }

    fn sent(status: u16, says: &'static str) -> Sent {
        send(&at(vec![(status, says)]).0, &request("wan-3.0", Provider::Runware, Pictures::None), &key())
    }

    #[test]
    fn it_is_sent_once_under_kiris_own_name() {
        let (at, heard) = at(vec![(200, TAKEN)]);
        let sent = send(&at, &request("wan-3.0", Provider::Runware, Pictures::None), &key());
        assert_eq!(sent, Sent::Taken(JOB.into()));
        let heard: Vec<String> = heard.iter().collect();
        assert_eq!(heard.len(), 1);
        assert!(heard[0].contains("Authorization: Bearer invented-key-1234567890\r\n"));
        let task: Value = serde_json::from_str(heard[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!((&task[0]["taskUUID"], &task[0]["width"], &task[0]["seed"]), (&json!(JOB), &json!(832), &json!(7)));
    }

    #[test]
    fn the_words_are_the_persons_wherever_that_can_be_asked_for() {
        let settings = |model| body(&request(model, Provider::Runware, Pictures::None))[0]["settings"].clone();
        assert_eq!(settings("wan-3.0"), json!({"audio": true, "promptExtend": false}));
        assert_eq!(settings("h3-max-turbo"), json!({"promptExpansion": "disabled"}));
        // Its schema takes no other answer than yes, so the card says it.
        assert_eq!(MODELS.iter().filter(|model| model.rewrites).map(|model| model.id).collect::<Vec<_>>(), ["veo-3.1-fast"]);
    }

    #[test]
    fn only_a_clear_no_is_a_no() {
        let kind = |sent| match sent {
            Sent::Refused(trouble) => trouble.kind,
            other => panic!("{other:?}"),
        };
        assert_eq!(kind(sent(401, "{}")), Kind::Key);
        assert_eq!(kind(sent(402, "{}")), Kind::Balance);
        assert_eq!(kind(sent(400, error("insufficientCredits"))), Kind::Balance);
        assert_eq!(kind(sent(400, error("invalidValue"))), Kind::Invalid);
        assert_eq!(kind(sent(400, error("promptBlocked"))), Kind::Refused);
        assert_eq!(sent(429, "{}"), Sent::Busy);
        assert_eq!(sent(400, error("conflictTaskUUID")), Sent::Taken(JOB.into()));
        // It has it, and it went wrong there: not the same as having been turned away.
        let both = format!(r#"{{"data":[{{"taskType":"videoInference","taskUUID":"{JOB}"}}],"errors":[{{"code":"failedGeneration","message":"why","taskUUID":"{JOB}"}}]}}"#).leak();
        assert_eq!(sent(200, both), Sent::Taken(JOB.into()));
        assert_eq!(sent(400, error("failedGeneration")), Sent::Unknown);
        assert_eq!([4.03, 0.25, 0.0000001, 0.].map(micro_charged), [4_030_000, 250_000, 1, 0]);
        for (status, says) in [(500, error("invalidValue")), (502, "<html>"), (200, "{}"), (400, error("somethingNew")), (200, "[")] {
            assert_eq!(sent(status, says), Sent::Unknown, "{status} {says}");
        }
    }

    #[test]
    fn it_says_how_it_goes() {
        let looked = |answers| look(&at(answers).0, JOB, &key());
        let row = |more: &str| -> &'static str { format!(r#"{{"data":[{{"taskUUID":"{JOB}",{more}}}]}}"#).leak() };
        assert_eq!(looked(vec![(200, row(r#""taskType":"videoInference","status":"processing""#))]), Look::Making);
        let done = row(r#""status":"success","videoURL":"https://vm.runware.ai/a.mp4","cost":0.25,"seed":7"#);
        assert_eq!(looked(vec![(200, done)]), Look::Done(Output { address: "https://vm.runware.ai/a.mp4".into(), seed: Some(7), micro: Some(250_000) }));
        assert_eq!(looked(vec![(200, row(r#""status":"success""#))]), Look::Unclear);
        assert!(matches!(looked(vec![(200, error("failedGeneration"))]), Look::Failed(_)));
        assert!(matches!(looked(vec![(401, "{}")]), Look::Account(_)));
        assert_eq!(looked(vec![(500, error("internalServerError"))]), Look::NoAnswer);
        // It has no answer yet, so its record is asked for.
        let empty = r#"{"data":[]}"#;
        assert_eq!(looked(vec![(200, empty), (400, error("taskNotFound"))]), Look::NoRecord);
        assert_eq!(looked(vec![(200, empty), (200, row(r#""taskType":"getTaskDetails""#))]), Look::Making);
        assert_eq!(looked(vec![(200, empty), (500, "")]), Look::NoAnswer);
    }

    /// Writes down every kind of request, to be checked against Runware's published schemas from outside:
    /// `STUDIO_BODIES=<file> ./compilar.sh test every_kind_of_request`.
    #[test]
    fn every_kind_of_request_is_well_formed() {
        let picture = || "data:image/png;base64,iVBORw0KGgo=".to_string();
        let mut all = vec![];
        for model in &MODELS {
            let Some(route) = model.route(Provider::Runware) else { continue };
            let frames = |last| Pictures::Frames { first: picture(), last };
            let mut kinds = if model.starts_from_picture { vec![] } else { vec![Pictures::None] };
            if !route.frameless {
                kinds.push(frames(None));
            }
            if model.ends {
                kinds.push(frames(Some(picture())));
            }
            if route.cast {
                kinds.push(Pictures::Cast(vec![picture(), picture()]));
            }
            for pictures in kinds {
                for (quality, shape) in [(Quality::Draft, Shape::Wide), (Quality::Draft, Shape::Tall), (Quality::Master, Shape::Wide), (Quality::Master, Shape::Tall)] {
                    for seconds in [model.shortest, model.longest] {
                        let one = Request { quality, shape, seconds, ..request(model.id, Provider::Runware, pictures.clone()) };
                        let sent = body(&one);
                        assert_eq!(sent[0].get("resolution").is_some(), matches!(one.pictures, Pictures::Frames { .. }));
                        assert_ne!(sent[0].get("resolution").is_some(), sent[0].get("width").is_some());
                        all.push(json!({"card": route.card, "body": sent[0]}));
                    }
                }
            }
        }
        if let Some(file) = std::env::var_os("STUDIO_BODIES") {
            std::fs::write(file, json!(all).to_string()).unwrap();
        }
    }
}
