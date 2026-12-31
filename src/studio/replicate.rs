//! Replicate. From its HTTP reference (https://replicate.com/docs/reference/http), read on December 31, 2026.
//!
//! It lets go of what it has made after one hour, which is less than anyone else: the window says so. It gives the job its
//! name when it answers, so if that answer is lost the shot stays `Unknown`.

use serde_json::{Value, json};

use super::models::Shape;
use super::provider::{Kind, Look, Output, Picture, Pictures, Request, Sent, Stopped, Trouble, asks, is_plain_id, not_uploaded, outside, pays, puts};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

fn headers(key: &Clave) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {}", key.entera()))]
}

/// Kling, which is the only video model asked of it.
fn body(request: &Request) -> Value {
    let Request { route, quality, seconds, shape, prompt, pictures, .. } = request;
    let mut input = json!({"prompt": prompt, "duration": seconds, "resolution": route.size(*quality).name});
    match pictures {
        // The clip has the shape of its first picture.
        Pictures::Frames { first, last } => {
            input["start_image"] = first.as_str().into();
            if let Some(last) = last {
                input["end_image"] = last.as_str().into();
            }
        }
        _ => input["aspect_ratio"] = if *shape == Shape::Wide { "16:9" } else { "9:16" }.into(),
    }
    input
}

pub fn send(at: &Direccion, request: &Request, key: &Clave) -> Sent {
    // Without its pictures it would be another shot, and just as dear.
    if matches!(request.pictures, Pictures::Cast(_)) {
        return Sent::Refused(Trouble { kind: Kind::Invalid, said: String::new() });
    }
    submit(at, request.route.at, &body(request), key)
}

/// The only way anything is asked of it that costs money, once. `model` comes from kiri's own table.
pub fn submit(at: &Direccion, model: &str, input: &Value, key: &Clave) -> Sent {
    match pays(at.con(&format!("/models/{model}/predictions")), headers(key), &json!({"input": input})) {
        Ok(answer) => read_sent(&answer, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

/// None if the status says nothing for sure.
fn trouble(answer: &Respuesta, key: &Clave) -> Option<Trouble> {
    let kind = match answer.estado {
        401 | 403 => Kind::Key,
        402 => Kind::Balance,
        400 | 404 | 405 | 413 | 422 => Kind::Invalid,
        _ => return None,
    };
    Some(Trouble::new(kind, answer.json()["detail"].as_str().unwrap_or_default(), key))
}

fn read_sent(answer: &Respuesta, key: &Clave) -> Sent {
    if (200..300).contains(&answer.estado) {
        let id = answer.json()["id"].as_str().filter(|id| is_plain_id(id)).map(String::from);
        return id.map_or(Sent::Unknown, Sent::Taken);
    }
    if answer.estado == 429 {
        return Sent::Busy;
    }
    trouble(answer, key).map_or(Sent::Unknown, Sent::Refused)
}

pub fn look(at: &Direccion, remote: &str, key: &Clave) -> Look {
    let Some(answer) = asks("GET", at.con(&format!("/predictions/{remote}")), headers(key), None) else { return Look::NoAnswer };
    let body = answer.json();
    match answer.estado {
        200 => {}
        404 => return Look::NoRecord,
        401..=403 => return trouble(&answer, key).map_or(Look::NoAnswer, Look::Account),
        _ => return Look::NoAnswer,
    }
    match body["status"].as_str() {
        Some("starting") => Look::Waiting(None),
        Some("processing") => Look::Making,
        Some("succeeded") => match body["output"].as_str().or_else(|| body["output"][0].as_str()) {
            Some(address) => Look::Done(Output { address: address.into(), seed: None, micro: None }),
            // It was made, and it has been let go of.
            None => Look::Gone,
        },
        Some("failed" | "canceled" | "aborted") => {
            let said = body["error"].as_str().unwrap_or_default();
            let refused = ["sensitive", "moderation", "safety", "policy"].iter().any(|word| said.to_lowercase().contains(word));
            Look::Failed(Trouble::new(if refused { Kind::Refused } else { Kind::Failed }, said, key))
        }
        _ => Look::Unclear,
    }
}

pub fn stop(at: &Direccion, remote: &str, key: &Clave) -> Stopped {
    match asks("POST", at.con(&format!("/predictions/{remote}/cancel")), headers(key), None).map(|answer| answer.estado) {
        Some(200..=299) => Stopped::Yes,
        Some(400..=499) => Stopped::TooLate,
        _ => Stopped::NoAnswer,
    }
}

/// Puts a picture in its files, and gives the address the model takes it from.
pub fn upload(at: &Direccion, picture: &Picture, key: &Clave) -> Result<String, Sent> {
    let edge = format!("kiri-{}", uuid::Uuid::new_v4().simple());
    let head = format!(
        "--{edge}\r\nContent-Disposition: form-data; name=\"content\"; filename=\"{}\"\r\nContent-Type: image/{}\r\n\r\n",
        picture.name(),
        picture.kind
    );
    let whole = [head.as_bytes(), &picture.bytes, format!("\r\n--{edge}--\r\n").as_bytes()].concat();
    let mut with = headers(key);
    with.push(("Content-Type", format!("multipart/form-data; boundary={edge}")));
    let answer = puts("POST", at.con("/files"), with, &whole);
    let said = answer.as_ref().ok().filter(|answer| (200..300).contains(&answer.estado)).map(Respuesta::json).unwrap_or_default();
    match said["urls"]["get"].as_str().filter(|address| outside(address).is_some()) {
        Some(address) => Ok(address.into()),
        None => Err(not_uploaded(answer, |answer| trouble(answer, key))),
    }
}

#[cfg(test)]
mod tests {
    use super::super::models::Provider;
    use super::super::provider::Addresses;
    use super::super::provider::tests::{key, request};
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    const TAKEN: &str = r#"{"id":"gm3qorzdhgbfurvjtvhg6dckhu","status":"starting"}"#;

    fn sent(status: u16, says: &'static str) -> Sent {
        send(&Direccion::de(&servidor(vec![(status, says)]).0).unwrap(), &request("kling-4.5", Provider::Replicate, Pictures::None), &key())
    }

    #[test]
    fn pictures_go_first_and_the_shot_once() {
        let (address, heard) = servidor(vec![(201, r#"{"urls":{"get":"https://api.replicate.com/v1/files/a"}}"#), (201, TAKEN)]);
        let addresses = Addresses { replicate: Direccion::de(&address).unwrap(), ..Addresses::default() };
        let frames = Pictures::Frames { first: "data:image/png;base64,iVBORw0KGgo=".into(), last: None };
        assert_eq!(addresses.send(&request("kling-4.5", Provider::Replicate, frames), &key()), Sent::Taken("gm3qorzdhgbfurvjtvhg6dckhu".into()));
        let heard: Vec<String> = heard.iter().collect();
        assert_eq!(heard.len(), 2);
        assert!(heard[0].starts_with("POST /files ") && heard[0].contains("name=\"content\""));
        assert!(heard[1].starts_with("POST /models/kwaivgi/kling-v4.5-preview/predictions "));
        let body: Value = serde_json::from_str(heard[1].split_once("\r\n\r\n").unwrap().1).unwrap();
        let input = json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "start_image": "https://api.replicate.com/v1/files/a"});
        assert_eq!(body, json!({"input": input}));
    }

    #[test]
    fn only_a_clear_no_is_a_no() {
        for (status, kind) in [(401, Kind::Key), (402, Kind::Balance), (422, Kind::Invalid)] {
            assert_eq!(sent(status, r#"{"detail":"why"}"#), Sent::Refused(Trouble { kind, said: "why".into() }));
        }
        assert_eq!((sent(429, ""), sent(500, ""), sent(201, "{}")), (Sent::Busy, Sent::Unknown, Sent::Unknown));
    }

    #[test]
    fn what_it_has_let_go_of_is_told() {
        let looked = |says| look(&Direccion::de(&servidor(vec![(200, says)]).0).unwrap(), "gm3qorzdhgbfurvjtvhg6dckhu", &key());
        assert_eq!(looked(r#"{"status":"succeeded","output":null}"#), Look::Gone);
        let done = Look::Done(Output { address: "https://replicate.delivery/a.mp4".into(), seed: None, micro: None });
        assert_eq!(looked(r#"{"status":"succeeded","output":"https://replicate.delivery/a.mp4"}"#), done);
        assert_eq!(looked(r#"{"status":"processing"}"#), Look::Making);
        assert!(matches!(looked(r#"{"status":"failed","error":"flagged as sensitive"}"#), Look::Failed(Trouble { kind: Kind::Refused, .. })));
    }

    #[test]
    fn the_key_goes_only_to_its_own_files() {
        let goes = |who: Provider, address: &str| !who.to_fetch(address, Some(&key())).is_empty();
        assert!(goes(Provider::Replicate, "https://replicate.delivery/xezq/a.mp4"));
        assert!(goes(Provider::Replicate, "https://pbxt.replicate.delivery/a.mp4"));
        for other in ["https://evil.example/a.mp4", "https://replicate.delivery.evil.example/a", "https://notreplicate.delivery/a", "http://127.0.0.1/a"] {
            assert!(!goes(Provider::Replicate, other), "{other}");
        }
        assert!(!goes(Provider::Fal, "https://replicate.delivery/a.mp4"));
    }
}
