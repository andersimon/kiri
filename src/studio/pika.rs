//! Pika's own API, which also sells other makers' models. From its documentation (https://dev.pika.art/llms.txt), read on
//! December 31, 2026.
//!
//! Before anything is made it says what it would cost, and it is told the most that may be charged: over that it makes
//! nothing. Pictures are put in its own storage first, which is free. If the answer to a job is lost there is nothing to ask
//! for, and the shot stays `Unknown`.

use serde_json::{Value, json};

use super::fal::shape_of;
use super::models::Shape;
use super::price::Price;
use super::provider::{Kind, Look, Output, Picture, Pictures, Request, Sent, Stopped, Trouble, asks, is_plain_id, not_uploaded, outside, pays, puts};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// It stands for the person's pictures where only the price is asked: it takes addresses, and does not open them for that.
pub const NOWHERE: &str = "https://example.com/picture.png";
/// What goes with an upload is said by its answer. Of anything not here it is not known what it does.
const UPLOAD_HEADERS: [&str; 4] = ["content-type", "cache-control", "x-amz-acl", "x-amz-server-side-encryption"];

fn headers(key: &Clave) -> Vec<(&'static str, String)> {
    vec![("X-API-Key", key.entera().into())]
}

/// Which of its operations makes this, and what it is sent. It refuses the whole for a field it does not know.
fn body(request: &Request) -> (String, Value) {
    let Request { model, route, quality, seconds, shape, prompt, seed, pictures, .. } = request;
    let size = route.size(*quality).name;
    if let (Some(draft), Some(which)) = (&request.finishes, route.finishes) {
        return (format!("{}/{which}", route.at), json!({"draft_job_id": draft, "resolution": route.master.name}));
    }
    // Everything that could change the price or the result is said, whatever its default is tomorrow.
    let mut body = json!({"prompt": prompt, "duration": seconds, "resolution": size});
    if route.seeded(model) {
        body["seed"] = json!(seed);
    }
    // How each one calls the shape, the first picture, the last one and the cast.
    let (ratio, first_name, last_name, cast_name) = match model.id {
        "pika-h3-flex" => {
            body["rewrite"] = false.into();
            ("aspect_ratio", "image", "last_frame_image", "references")
        }
        "wan-3.0" | "happy-wan" => {
            body["audio"] = true.into();
            ("ratio", "first_frame_url", "last_frame_url", "reference_image_urls")
        }
        "kling-4.5" => ("aspect_ratio", "image_url", "last_frame_url", "image_urls"),
        "h3" => {
            body["resolution"] = size.to_uppercase().into();
            ("ratio", "first_frame_image", "last_frame_image", "image_urls")
        }
        "magi-2" => {
            body["enhance_prompt"] = false.into();
            body["generate_audio"] = true.into();
            ("ratio", "image_url", "end_image_url", "image_urls")
        }
        "seedance-2.6" => {
            body["generate_audio"] = true.into();
            ("ratio", "image_url", "end_image_url", "image_urls")
        }
        // Grok, which only starts from a picture.
        _ => ("aspect_ratio", "image_url", "last_frame_url", "image_urls"),
    };
    let aspect = match shape {
        Shape::Wide => "16:9",
        Shape::Tall => "9:16",
    };
    let which = match pictures {
        Pictures::None => {
            body[ratio] = aspect.into();
            "text-to-video"
        }
        Pictures::Frames { first, last } => {
            body[first_name] = first.as_str().into();
            if let Some(last) = last {
                body[last_name] = last.as_str().into();
            }
            // The clip takes the shape of its first picture. Where it does not by itself, it is told: the picture is no longer
            // here to be measured, so whoever sends it says it before.
            match model.id {
                "pika-h3-flex" => body[ratio] = "auto".into(),
                "wan-3.0" | "happy-wan" => body[ratio] = "adaptive".into(),
                _ => {}
            }
            "image-to-video"
        }
        Pictures::Cast(cast) => {
            body[ratio] = aspect.into();
            body[cast_name] = match model.id {
                "pika-h3-flex" => cast.iter().map(|one| json!({"type": "image", "url": one})).collect(),
                _ => json!(cast),
            };
            if model.id == "wan-3.0" { "omni-video" } else { "reference-to-video" }
        }
    };
    (format!("{}/{which}", route.at), body)
}

/// `first` is the first picture as it was before being put there, for the one that has to be told its shape.
pub fn send(at: &Direccion, request: &Request, first: Option<&str>, key: &Clave) -> Sent {
    let (api, mut body) = body(request);
    if request.model.id == "magi-2"
        && let Some(shape) = first.and_then(shape_of)
    {
        body["ratio"] = shape.into();
    }
    submit(at, &api, body, &request.job, request.most_micro, key)
}

/// The only way anything is asked of it that costs money, once. `api` comes from kiri's own table.
pub fn submit(at: &Direccion, api: &str, mut body: Value, job: &str, most_micro: Option<u64>, key: &Clave) -> Sent {
    if let Some(most) = most_micro {
        body["max_micro_usd"] = most.into();
    }
    let mut headers = headers(key);
    headers.push(("Idempotency-Key", job.into()));
    match pays(at.con(&format!("/v1/media/{api}")), headers, &body) {
        Ok(answer) => read_sent(&answer, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

/// What one of its codes means. Of those not here nothing is known.
fn kind(code: &str) -> Option<Kind> {
    Some(match code {
        "insufficient_balance" | "cycle_limit_exceeded" => Kind::Balance,
        "membership_required" => Kind::Membership,
        "content_moderation" => Kind::Refused,
        "invalid_input" => Kind::Invalid,
        "rate_limited" => Kind::Busy,
        "provider_error" | "provider_timeout" | "provider_unavailable" | "timed_out" | "internal" | "admission_suspended" => Kind::Failed,
        _ if code.starts_with("price_above_max") => Kind::Price,
        _ => return None,
    })
}

/// Its code and its words, wherever they are.
fn error(body: &Value) -> (&str, &str) {
    let error = &body["error"];
    let code = error["code"].as_str().or_else(|| error.as_str()).or_else(|| body["code"].as_str()).unwrap_or_default();
    (code, error["message"].as_str().or_else(|| body["message"].as_str()).unwrap_or_default())
}

/// None if the status and the code say nothing for sure.
fn trouble(answer: &Respuesta, key: &Clave) -> Option<Trouble> {
    let body = answer.json();
    let (code, said) = error(&body);
    let kind = kind(code).filter(|kind| *kind != Kind::Failed).or(match answer.estado {
        401 | 403 => Some(Kind::Key),
        402 => Some(Kind::Balance),
        429 => Some(Kind::Busy),
        400 | 404 | 405 | 409 | 413 | 415 | 422 => Some(Kind::Invalid),
        _ => None,
    })?;
    Some(Trouble::new(kind, said, key))
}

fn read_sent(answer: &Respuesta, key: &Clave) -> Sent {
    let body = answer.json();
    if (200..300).contains(&answer.estado) {
        // One it turns away is a job too, born failed: it was not made, and is not charged.
        if body["status"] == "failed" {
            let (code, said) = error(&body);
            return match kind(code) {
                Some(Kind::Busy) => Sent::Busy,
                Some(kind) => Sent::Refused(Trouble::new(kind, said, key)),
                None => Sent::Refused(Trouble::new(Kind::Failed, said, key)),
            };
        }
        let id = body["id"].as_str().filter(|id| is_plain_id(id)).map(String::from);
        // It said yes, but not under which name: it may be running.
        return id.map_or(Sent::Unknown, Sent::Taken);
    }
    if answer.estado >= 500 {
        return Sent::Unknown;
    }
    match trouble(answer, key) {
        Some(Trouble { kind: Kind::Busy, .. }) => Sent::Busy,
        Some(trouble) => Sent::Refused(trouble),
        None => Sent::Unknown,
    }
}

pub fn look(at: &Direccion, remote: &str, key: &Clave) -> Look {
    let Some(answer) = asks("GET", at.con(&format!("/v1/media/jobs/{remote}")), headers(key), None) else { return Look::NoAnswer };
    let body = answer.json();
    match answer.estado {
        200 => {}
        404 => return Look::NoRecord,
        401 | 403 => return Look::Account(Trouble::new(Kind::Key, error(&body).1, key)),
        _ => return Look::NoAnswer,
    }
    let output = &body["output"];
    match body["status"].as_str() {
        Some("queued") => Look::Waiting(None),
        Some("running") => Look::Making,
        Some("completed") => match output["video"]["url"].as_str().or_else(|| output["images"][0]["url"].as_str()) {
            Some(address) => {
                let settled = body["billing"]["state"] == "settled";
                let micro = body["billing"]["charge_micro_usd"].as_u64().filter(|_| settled);
                Look::Done(Output { address: address.into(), seed: output["seed"].as_u64(), micro })
            }
            None => Look::Unclear,
        },
        Some("failed" | "cancelled") => {
            let (code, said) = error(&body);
            Look::Failed(Trouble::new(kind(code).unwrap_or(Kind::Failed), said, key))
        }
        _ => Look::Unclear,
    }
}

pub fn stop(at: &Direccion, remote: &str, key: &Clave) -> Stopped {
    match asks("POST", at.con(&format!("/v1/media/jobs/{remote}/cancel")), headers(key), None).map(|answer| answer.estado) {
        // With a 202 it will try to: the next look says how it ended.
        Some(200 | 202) => Stopped::Yes,
        Some(400..=499) => Stopped::TooLate,
        _ => Stopped::NoAnswer,
    }
}

/// What a shot would cost now. It takes nothing of the person's but, to finish a draft, whose it is.
pub fn estimate(at: &Direccion, request: &Request, key: Option<&Clave>) -> Option<Price> {
    let with_address = match &request.pictures {
        Pictures::None => Pictures::None,
        Pictures::Frames { last, .. } => Pictures::Frames { first: NOWHERE.into(), last: last.as_ref().map(|_| NOWHERE.into()) },
        Pictures::Cast(cast) => Pictures::Cast(vec![NOWHERE.into(); cast.len()]),
    };
    let (api, body) = body(&Request { pictures: with_address, ..request.clone() });
    quote(at, &api, &body, key.filter(|_| request.finishes.is_some()))
}

/// Asking is free, and needs no key. `None` if it does not say.
pub fn quote(at: &Direccion, api: &str, body: &Value, key: Option<&Clave>) -> Option<Price> {
    let a = at.con(&format!("/catalog/apis/{api}/quote"));
    let said = asks("POST", a, key.map(headers).unwrap_or_default(), Some(body)).filter(|answer| answer.estado == 200)?.json();
    let micro = said["micro_usd"].as_u64().filter(|micro| *micro > 0)?;
    // What it holds is the most it can charge.
    Some(Price { micro, about: said["expected_basis"] != "exact" })
}

/// Puts a picture in its storage, and gives the address it is known by there.
pub fn upload(at: &Direccion, picture: &Picture, key: &Clave) -> Result<String, Sent> {
    let asked = json!({"content_type": format!("image/{}", picture.kind), "size_bytes": picture.bytes.len()});
    let answer = pays(at.con("/v1/media/uploads"), headers(key), &asked);
    let said = answer.as_ref().ok().filter(|answer| (200..300).contains(&answer.estado)).map(Respuesta::json).unwrap_or_default();
    let (Some(to), Some(address)) = (said["upload_url"].as_str().and_then(outside), said["url"].as_str()) else {
        return Err(not_uploaded(answer, |answer| trouble(answer, key)));
    };
    // The key does not go with it: that address is another's.
    let mut with = vec![];
    for (name, value) in said["headers"].as_object().into_iter().flatten() {
        let name = name.to_ascii_lowercase();
        // This one is always sent, with what it really measures.
        if name == "content-length" {
            continue;
        }
        let known = UPLOAD_HEADERS.iter().find(|known| **known == name).copied();
        let value = value.as_str().filter(|value| !value.chars().any(char::is_control)).map(String::from);
        let (Some(known), Some(value)) = (known, value) else { return Err(Sent::Refused(Trouble::new(Kind::Failed, "", key))) };
        with.push((known, value));
    }
    match puts("PUT", to, with, &picture.bytes) {
        Ok(answer) if (200..300).contains(&answer.estado) => Ok(address.into()),
        other => Err(not_uploaded(other, |_| None)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::super::models::{Provider, Quality};
    use super::super::provider::Addresses;
    use super::super::provider::tests::{key, request};
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    const ID: &str = "media_8f3a2c91-5b7d-4e0a-9c26-31d4f2a8e6b0";

    fn at(answers: Vec<(u16, &'static str)>) -> (Direccion, Receiver<String>) {
        let (address, heard) = servidor(answers);
        (Direccion::de(&address).unwrap(), heard)
    }

    fn sent(status: u16, says: &'static str) -> Sent {
        send(&at(vec![(status, says)]).0, &request("pika-h3-flex", Provider::Pika, Pictures::None), None, &key())
    }

    #[test]
    fn it_is_sent_once_with_the_most_it_may_cost_and_the_words_as_they_are() {
        let (at, heard) = at(vec![(200, r#"{"id":"media_8f3a2c91-5b7d-4e0a-9c26-31d4f2a8e6b0","status":"queued"}"#)]);
        let one = Request { most_micro: Some(50_000), ..request("pika-h3-flex", Provider::Pika, Pictures::None) };
        assert_eq!(send(&at, &one, None, &key()), Sent::Taken(ID.into()));
        let heard: Vec<String> = heard.iter().collect();
        assert_eq!(heard.len(), 1);
        assert!(heard[0].starts_with("POST /v1/media/pika/pika-h3-flex/text-to-video "));
        assert!(heard[0].contains("Idempotency-Key: 3f2b8c1a-1111-4222-8333-444455556666\r\n"));
        let body: Value = serde_json::from_str(heard[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body, json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "seed": 7, "rewrite": false, "aspect_ratio": "16:9", "max_micro_usd": 50_000}));
    }

    #[test]
    fn a_membership_it_asks_for_is_told_apart_and_costs_nothing() {
        let kind = |sent| match sent {
            Sent::Refused(trouble) => trouble.kind,
            other => panic!("{other:?}"),
        };
        let failed = |code: &str| -> &'static str { format!(r#"{{"id":"{ID}","status":"failed","error":{{"code":"{code}","message":"why"}}}}"#).leak() };
        assert_eq!(kind(sent(200, failed("membership_required"))), Kind::Membership);
        assert_eq!(kind(sent(403, r#"{"error":{"code":"membership_required","message":"join"}}"#)), Kind::Membership);
        assert_eq!(kind(sent(200, failed("insufficient_balance"))), Kind::Balance);
        assert_eq!(kind(sent(403, r#"{"error":{"code":"price_above_max"}}"#)), Kind::Price);
        assert_eq!(kind(sent(200, failed("content_moderation"))), Kind::Refused);
        assert_eq!((kind(sent(401, "{}")), kind(sent(422, "{}"))), (Kind::Key, Kind::Invalid));
        assert_eq!((sent(429, "{}"), sent(200, failed("rate_limited"))), (Sent::Busy, Sent::Busy));
        for (status, says) in [(500, "{}"), (200, "{}"), (200, "<html>"), (302, "")] {
            assert_eq!(sent(status, says), Sent::Unknown, "{status} {says}");
        }
    }

    #[test]
    fn it_says_how_it_goes_and_what_it_charged() {
        let looked = |status, says| look(&at(vec![(status, says)]).0, ID, &key());
        assert_eq!(looked(200, r#"{"status":"queued"}"#), Look::Waiting(None));
        assert_eq!(looked(200, r#"{"status":"running"}"#), Look::Making);
        let done = r#"{"status":"completed","output":{"video":{"url":"https://cdn.pika.art/a.mp4"},"seed":9},"billing":{"state":"settled","charge_micro_usd":50000}}"#;
        assert_eq!(looked(200, done), Look::Done(Output { address: "https://cdn.pika.art/a.mp4".into(), seed: Some(9), micro: Some(50_000) }));
        assert!(matches!(looked(200, r#"{"status":"failed","error":{"code":"provider_error"}}"#), Look::Failed(Trouble { kind: Kind::Failed, .. })));
        assert_eq!((looked(404, "{}"), looked(500, "")), (Look::NoRecord, Look::NoAnswer));
        assert!(matches!(looked(401, "{}"), Look::Account(_)));
    }

    #[test]
    fn a_draft_is_finished_as_the_same_take_and_for_what_it_quotes() {
        let one = Request { finishes: Some(ID.into()), quality: Quality::Master, ..request("pika-h3-flex", Provider::Pika, Pictures::None) };
        assert_eq!(body(&one), ("pika/pika-h3-flex/draft-to-video".into(), json!({"draft_job_id": ID, "resolution": "1080p"})));
        let (at, heard) = at(vec![(200, r#"{"micro_usd":125000,"expected_basis":"exact"}"#)]);
        assert_eq!(estimate(&at, &one, Some(&key())), Some(Price { micro: 125_000, about: false }));
        assert!(heard.recv().unwrap().contains("X-API-Key: "));
    }

    #[test]
    fn a_price_is_asked_with_nothing_of_the_persons() {
        let (at, heard) = at(vec![(200, r#"{"micro_usd":650000,"expected_basis":"maximum"}"#), (200, "{}")]);
        let one = request("wan-3.0", Provider::Pika, Pictures::Cast(vec!["data:image/png;base64,c2VjcmV0".into()]));
        assert_eq!(estimate(&at, &one, Some(&key())), Some(Price { micro: 650_000, about: true }));
        assert_eq!(estimate(&at, &one, None), None);
        let asked = heard.recv().unwrap();
        assert!(asked.starts_with("POST /catalog/apis/alibaba/wan3.0-video/omni-video/quote ") && !asked.contains("X-API-Key") && !asked.contains("c2VjcmV0"));
    }

    #[test]
    fn if_a_picture_does_not_get_there_nothing_is_sent() {
        let (at, heard) = at(vec![(500, "{}"), (200, r#"{"id":"never"}"#)]);
        let addresses = Addresses { pika: at, ..Addresses::default() };
        let one = request("pika-h3-flex", Provider::Pika, Pictures::Frames { first: "data:image/png;base64,iVBORw0KGgo=".into(), last: None });
        assert!(matches!(addresses.send(&one, &key()), Sent::NotSent(_)));
        assert!(heard.recv().unwrap().starts_with("POST /v1/media/uploads "));
        assert!(heard.try_recv().is_err());
    }

    /// Asks its public quotes, with no key and for free, about every kind of request there is: it refuses a field it does not
    /// know. `./compilar.sh test --features studio the_live_quotes -- --ignored`.
    #[test]
    #[ignore = "goes out to the internet"]
    fn the_live_quotes_take_every_request_at_the_price_of_the_table() {
        use super::super::choose::Wants;
        use super::super::models::MODELS;
        use super::super::price;
        let at = Addresses::default().pika;
        let dot = || "data:image/png;base64,iVBORw0KGgo=".to_string();
        let mut wrong = vec![];
        for model in &MODELS {
            let Some(route) = model.route(Provider::Pika) else { continue };
            let mut kinds = if model.starts_from_picture { vec![] } else { vec![Pictures::None] };
            kinds.push(Pictures::Frames { first: dot(), last: model.ends.then(dot) });
            if route.cast {
                kinds.push(Pictures::Cast(vec![dot(), dot()]));
            }
            for pictures in kinds {
                for quality in [Quality::Draft, Quality::Master] {
                    let one = Request { quality, ..request(model.id, Provider::Pika, pictures.clone()) };
                    let (first, last) = matches!(&pictures, Pictures::Frames { .. }).then(|| (true, model.ends)).unwrap_or_default();
                    let cast = if let Pictures::Cast(cast) = &pictures { cast.len() } else { 0 };
                    let listed = price::of(route, &Wants { quality, seconds: one.seconds, cast, first, last }, None).unwrap().micro;
                    let said = estimate(&at, &one, None).map(|price| price.micro);
                    if said.is_none_or(|said| said.abs_diff(listed) * 10 > listed) {
                        wrong.push(format!("{} {quality:?} cast {cast} first {first}: said {said:?}, listed {listed}", body(&one).0));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
