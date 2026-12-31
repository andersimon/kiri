//! fal.ai, through its queue: send, ask for the status, bring the result. From its documentation, read on December 29, 2026
//! (https://fal.ai/docs/documentation/model-apis/inference/queue).
//!
//! It gives the job its name when it answers. If that answer is lost there is nothing to ask for: the shot stays `Unknown`,
//! and the person is sent to look at their panel at fal.

use std::io::Cursor;

use base64::Engine as _;
use serde_json::{Value, json};

use super::models::{Provider, Route, Shape};
use super::price::{self, Price};
use super::provider::{Kind, Look, Output, Pictures, Request, Sent, Stopped, Trouble, asks, is_plain_id, pays};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// How long it keeps the finished clip. kiri brings it as soon as it is there; this is for when kiri is closed.
const KEPT_SECONDS: u32 = 7 * 24 * 60 * 60;

fn headers(key: &Clave) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Key {}", key.entera()))]
}

/// What each model calls the same things. What it is not known to take is not sent: some refuse the whole for it. Whether it
/// takes a seed is in the table of models.
struct Names {
    /// "480P", and not "480p".
    upper: bool,
    /// The seconds go as a text.
    worded_seconds: bool,
    /// How it is told to make the sound. None where it always does.
    sound: Option<&'static str>,
    /// How it is told to leave the words as they are. None where there is no such thing.
    as_written: Option<(&'static str, Value)>,
    first: &'static str,
    cast: &'static str,
}

fn names(model: &str) -> Names {
    let unexpanded = || Some(("enable_prompt_expansion", json!(false)));
    let plain = Names { upper: false, worded_seconds: false, sound: None, as_written: None, first: "image_url", cast: "reference_image_urls" };
    match model {
        "wan-3.0" => Names { sound: Some("audio"), as_written: unexpanded(), first: "start_image_url", ..plain },
        "happy-wan" => Names { sound: Some("audio"), first: "start_image_url", ..plain },
        "h3" => Names { upper: true, as_written: Some(("prompt_expansion_mode", json!("disabled"))), ..plain },
        "h3-max" | "h3-max-turbo" => Names { sound: Some("generate_audio"), ..names("h3") },
        "kling-4.5" => Names { first: "start_image_url", cast: "image_urls", ..plain },
        "magi-2" => Names { sound: Some("generate_audio"), as_written: unexpanded(), ..plain },
        "pixverse-v7" => Names { sound: Some("generate_audio_switch"), cast: "image_references", ..plain },
        "seedance-2.6" => Names { worded_seconds: true, sound: Some("generate_audio"), cast: "image_urls", ..plain },
        // Muse Video 2, and any other that needs nothing said.
        _ => plain,
    }
}

/// The shape nearest to that of a picture, for a model that does not follow it by itself.
pub(super) fn shape_of(picture: &str) -> Option<&'static str> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(picture.split_once("base64,")?.1).ok()?;
    let (width, height) = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()?;
    let shape = (f64::from(width) / f64::from(height)).ln();
    let all = [("21:9", 21. / 9.), ("16:9", 16. / 9.), ("4:3", 4. / 3.), ("1:1", 1.), ("3:4", 3. / 4.), ("9:16", 9. / 16.)];
    let far = |(_, ratio): &(&str, f64)| (ratio.ln() - shape).abs();
    all.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).map(|(name, _)| name)
}

/// Which version of the model takes these pictures, and what it is sent.
fn body(request: &Request) -> (&'static str, Value) {
    let Request { model, route, quality, seconds, shape, prompt, seed, pictures, .. } = request;
    let names = names(model.id);
    let size = route.size(*quality).name;
    // Everything that could change the price or the result is said, whatever its default is tomorrow.
    let mut body = json!({
        "prompt": prompt,
        "duration": if names.worded_seconds { json!(seconds.to_string()) } else { json!(seconds) },
    });
    // MAGI-2 makes one size, and has no word for it.
    if model.id != "magi-2" {
        body["resolution"] = if names.upper { size.to_uppercase().into() } else { size.into() };
    }
    if route.seeded(model) {
        body["seed"] = json!(seed);
    }
    if let Some(sound) = names.sound {
        body[sound] = true.into();
    }
    // Those that rewrite the words unless told not to are told: a master would not be made from those of its draft.
    if let Some((name, value)) = names.as_written {
        body[name] = value;
    }
    let aspect = match shape {
        Shape::Wide => "16:9",
        Shape::Tall => "9:16",
    };
    let which = match pictures {
        Pictures::None => {
            body["aspect_ratio"] = aspect.into();
            "text-to-video"
        }
        Pictures::Frames { first, last } => {
            // The clip takes the shape of its first picture.
            body[names.first] = first.as_str().into();
            if model.id == "magi-2" {
                body["aspect_ratio"] = shape_of(first).unwrap_or(aspect).into();
            }
            if let Some(last) = last {
                body["end_image_url"] = last.as_str().into();
            }
            "image-to-video"
        }
        Pictures::Cast(cast) => {
            body["aspect_ratio"] = aspect.into();
            body[names.cast] = if model.id == "pixverse-v7" {
                // Each has the name that the words call it by: `Naming::At`.
                cast.iter().enumerate().map(|(n, one)| json!({"ref_name": format!("Image{}", n + 1), "image_url": one})).collect()
            } else {
                json!(cast)
            };
            "reference-to-video"
        }
    };
    (which, body)
}

pub fn send(at: &Direccion, request: &Request, key: &Clave) -> Sent {
    let (which, body) = body(request);
    submit(at, &format!("{}/{which}", request.route.at), &body, key)
}

/// A still, already in the words of its model. `endpoint` comes from kiri's own table, never from a file.
pub fn send_still(at: &Direccion, endpoint: &str, body: &Value, key: &Clave) -> Sent {
    submit(at, endpoint, body, key)
}

/// The only way anything is put in fal's queue, once.
fn submit(at: &Direccion, endpoint: &str, body: &Value, key: &Clave) -> Sent {
    let mut headers = headers(key);
    // It keeps no record of what was asked, and lets the clip go after a week.
    headers.push(("X-Fal-Store-IO", "0".into()));
    headers.push(("X-Fal-Object-Lifecycle-Preference", json!({"expiration_duration_seconds": KEPT_SECONDS}).to_string()));
    match pays(at.con(&format!("/{endpoint}")), headers, body) {
        Ok(answer) => read_sent(&answer, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

/// What it would cost at the person's own prices, and whether that is exact. Asking is free. `None` if it does not say.
pub fn estimate(at: &Direccion, request: &Request, key: &Clave) -> Option<Price> {
    let (which, body) = body(request);
    estimate_of(at, &format!("{}/{which}", request.route.at), &body, key)
}

pub fn estimate_of(at: &Direccion, endpoint: &str, input: &Value, key: &Clave) -> Option<Price> {
    let asked = json!({"items": [{"endpoint_id": endpoint, "input": input}]});
    let answer = asks("POST", at.clone(), headers(key), Some(&asked)).filter(|answer| answer.estado == 200)?.json();
    let item = &answer["items"][0];
    if answer["currency"] != "USD" || item["status"] != "complete" {
        return None;
    }
    let micro = price::micro_of(answer["cost_total"].as_str()?).filter(|micro| *micro > 0)?;
    Some(Price { micro, about: answer["confidence"] != "exact" })
}

/// `detail` is a text, or a list of what is wrong with each field.
fn their_words(answer: &Value) -> String {
    let one = |value: &Value| value.as_str().or_else(|| value["msg"].as_str()).unwrap_or_default().to_string();
    match &answer["detail"] {
        Value::Array(all) => all.iter().map(one).collect::<Vec<_>>().join(". "),
        Value::Null => one(&answer["error"]),
        detail => one(detail),
    }
}

/// None if the status says nothing for sure.
fn trouble(answer: &Respuesta, key: &Clave) -> Option<Trouble> {
    let body = answer.json();
    let said = their_words(&body);
    let about_money = said.to_lowercase().contains("balance");
    let refused = body["detail"].as_array().is_some_and(|all| all.iter().any(|one| one["type"] == "content_policy_violation"));
    let kind = match answer.estado {
        402 => Kind::Balance,
        401 | 403 if about_money => Kind::Balance,
        401 | 403 => Kind::Key,
        400 | 404 | 405 | 413 | 422 if refused => Kind::Refused,
        400 | 404 | 405 | 413 | 422 => Kind::Invalid,
        _ => return None,
    };
    Some(Trouble::new(kind, &said, key))
}

fn read_sent(answer: &Respuesta, key: &Clave) -> Sent {
    if (200..300).contains(&answer.estado) {
        let id = answer.json()["request_id"].as_str().map(String::from);
        // It said yes, but not under which name: it may be running.
        return id.filter(|id| is_plain_id(id)).map_or(Sent::Unknown, Sent::Taken);
    }
    if answer.estado == 429 {
        return Sent::Busy;
    }
    trouble(answer, key).map_or(Sent::Unknown, Sent::Refused)
}

/// The address is made here and never taken from an answer or from the project: the key goes with it.
fn of_job(at: &Direccion, app: &str, remote: &str) -> Option<Direccion> {
    is_plain_id(remote).then(|| at.con(&format!("/{app}/requests/{remote}")))
}

pub fn look(at: &Direccion, route: &Route, remote: &str, key: &Clave) -> Look {
    debug_assert_eq!(route.provider, Provider::Fal);
    look_at(at, route.at, remote, key, |body| body["video"]["url"].as_str())
}

/// The same for a still, whose answer has the pictures in a list.
pub fn look_still(at: &Direccion, app: &str, remote: &str, key: &Clave) -> Look {
    look_at(at, app, remote, key, |body| body["images"][0]["url"].as_str())
}

/// Where in an answer the address of what was made is.
type Made = fn(&Value) -> Option<&str>;

fn look_at(at: &Direccion, app: &str, remote: &str, key: &Clave, made: Made) -> Look {
    let Some(job) = of_job(at, app, remote) else { return Look::NoRecord };
    let Some(answer) = asks("GET", job.con("/status"), headers(key), None) else { return Look::NoAnswer };
    let status = answer.json();
    match (answer.estado, status["status"].as_str()) {
        (200 | 202, Some("IN_QUEUE")) => {
            Look::Waiting(status["queue_position"].as_u64().and_then(|ahead| u32::try_from(ahead).ok()))
        }
        (200 | 202, Some("IN_PROGRESS")) => Look::Making,
        // One that failed is also said to be completed.
        (200 | 202, Some("COMPLETED")) => asks("GET", job, headers(key), None).map_or(Look::NoAnswer, |answer| read_result(&answer, key, made)),
        (404, _) => Look::NoRecord,
        (401..=403, _) => trouble(&answer, key).map_or(Look::NoAnswer, Look::Account),
        // It does not take the question, and would not take it later. Those two do ask to come back.
        (400..=499, _) if !matches!(answer.estado, 408 | 429) => Look::Unclear,
        _ => Look::NoAnswer,
    }
}

fn read_result(answer: &Respuesta, key: &Clave, made: Made) -> Look {
    let body = answer.json();
    if answer.estado == 200 {
        return match made(&body) {
            Some(address) => Look::Done(Output { address: address.into(), seed: body["seed"].as_u64(), micro: None }),
            None if body.is_object() => Look::Failed(Trouble::new(Kind::Failed, &their_words(&body), key)),
            // Something on the way answered for it.
            None => Look::Unclear,
        };
    }
    match trouble(answer, key) {
        Some(trouble) if matches!(trouble.kind, Kind::Key | Kind::Balance) => Look::Account(trouble),
        Some(_) if answer.estado == 404 => Look::NoRecord,
        Some(trouble) => Look::Failed(trouble),
        // The model broke, and that is its answer: asking again gives the same.
        None if answer.estado >= 500 && !their_words(&body).is_empty() => {
            Look::Failed(Trouble::new(Kind::Failed, &their_words(&body), key))
        }
        // It was stopped there.
        None if answer.estado == 499 => Look::Failed(Trouble::new(Kind::Failed, &their_words(&body), key)),
        // It may have been made and charged, and no longer be kept: that is not to have failed.
        None => Look::Unclear,
    }
}

pub fn stop(at: &Direccion, route: &Route, remote: &str, key: &Clave) -> Stopped {
    let Some(job) = of_job(at, route.at, remote) else { return Stopped::NoAnswer };
    match asks("PUT", job.con("/cancel"), headers(key), None).map(|answer| answer.estado) {
        // It has heard. If it was only waiting it never runs; if not, the next look says how it ended.
        Some(200 | 202) => Stopped::Yes,
        Some(400 | 404 | 409) => Stopped::TooLate,
        _ => Stopped::NoAnswer,
    }
}

#[cfg(test)]
mod tests {
    use super::super::provider::tests::{key, request};
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    const ID: &str = "764cabcf-b745-4b3e-ae38-1200304cf45b";

    fn at(contesta: Vec<(u16, &'static str)>) -> (Direccion, std::sync::mpsc::Receiver<String>) {
        let (direccion, pedido) = servidor(contesta);
        (Direccion::de(&direccion).unwrap(), pedido)
    }

    fn sent(status: u16, says: &'static str) -> Sent {
        send(&at(vec![(status, says)]).0, &request("wan-3.0", Provider::Fal, Pictures::None), &key())
    }

    fn looked(answers: Vec<(u16, &'static str)>) -> Look {
        look(&at(answers).0, request("wan-3.0", Provider::Fal, Pictures::None).route, ID, &key())
    }

    #[test]
    fn it_is_sent_once_with_the_key_in_its_place_and_nothing_kept() {
        let (at, heard) = at(vec![(200, r#"{"request_id":"764cabcf-b745-4b3e-ae38-1200304cf45b","status_url":"https://evil.example"}"#)]);
        let sent = send(&at, &request("wan-3.0", Provider::Fal, Pictures::None), &key());
        assert_eq!(sent, Sent::Taken(ID.into()));
        let heard: Vec<String> = heard.iter().collect();
        let [once] = heard.as_slice() else { panic!("{} requests", heard.len()) };
        assert!(once.starts_with("POST /alibaba/wan-3.0/text-to-video HTTP/1.1\r\n"), "{once}");
        for header in ["Authorization: Key invented-key-1234567890\r\n", "X-Fal-Store-IO: 0\r\n", "604800"] {
            assert!(once.contains(header), "{header}");
        }
        let body: Value = serde_json::from_str(once.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body, json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "seed": 7, "audio": true, "enable_prompt_expansion": false, "aspect_ratio": "16:9"}));
    }

    #[test]
    fn each_kind_of_picture_goes_to_its_own_version_of_the_model() {
        let frames = |last: Option<&str>| Pictures::Frames { first: "data:1".into(), last: last.map(Into::into) };
        let (which, sent) = body(&request("wan-3.0", Provider::Fal, frames(Some("data:2"))));
        assert_eq!((which, &sent["start_image_url"], &sent["end_image_url"]), ("image-to-video", &json!("data:1"), &json!("data:2")));
        assert!(sent.get("aspect_ratio").is_none(), "the clip takes the shape of its first picture");
        let (which, sent) = body(&request("h3-max-turbo", Provider::Fal, frames(None)));
        assert_eq!((which, &sent["image_url"], &sent["resolution"], &sent["generate_audio"]), ("image-to-video", &json!("data:1"), &json!("480P"), &json!(true)));
        assert_eq!(sent["prompt_expansion_mode"], "disabled", "the words are the person's");
        let (which, sent) = body(&request("wan-3.0", Provider::Fal, Pictures::Cast(vec!["data:1".into()])));
        assert_eq!((which, &sent["reference_image_urls"]), ("reference-to-video", &json!(["data:1"])));
    }

    /// Against fal's own pages of December 31, 2026: only fields that each one has, by its own names.
    #[test]
    fn each_new_model_is_asked_in_its_own_words() {
        let words = |id: &str| body(&request(id, Provider::Fal, Pictures::None)).1;
        assert_eq!(words("kling-4.5"), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "aspect_ratio": "16:9"}));
        assert_eq!(words("muse-video-2"), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "720p", "aspect_ratio": "16:9"}));
        assert_eq!(words("h3"), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "768P", "seed": 7, "prompt_expansion_mode": "disabled", "aspect_ratio": "16:9"}));
        assert_eq!(words("h3-max")["generate_audio"], json!(true));
        assert_eq!(words("pixverse-v7"), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "seed": 7, "generate_audio_switch": true, "aspect_ratio": "16:9"}));
        assert_eq!(words("happy-wan"), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "audio": true, "aspect_ratio": "16:9"}));
        assert_eq!(words("magi-2"), json!({"prompt": "a harbour at dawn", "duration": 5, "seed": 7, "generate_audio": true, "enable_prompt_expansion": false, "aspect_ratio": "16:9"}));
        assert_eq!(words("seedance-2.6"), json!({"prompt": "a harbour at dawn", "duration": "5", "resolution": "720p", "generate_audio": true, "aspect_ratio": "16:9"}));

        let cast = |id: &str| body(&request(id, Provider::Fal, Pictures::Cast(vec!["data:1".into(), "data:2".into()]))).1;
        assert_eq!(cast("pixverse-v7")["image_references"], json!([{"ref_name": "Image1", "image_url": "data:1"}, {"ref_name": "Image2", "image_url": "data:2"}]));
        for (id, name) in [("kling-4.5", "image_urls"), ("seedance-2.6", "image_urls"), ("muse-video-2", "reference_image_urls"), ("h3", "reference_image_urls"), ("happy-wan", "reference_image_urls")] {
            assert_eq!(cast(id)[name], json!(["data:1", "data:2"]), "{id}");
        }
        let first = |id: &str| body(&request(id, Provider::Fal, Pictures::Frames { first: "data:1".into(), last: None })).1;
        for (id, name) in [("kling-4.5", "start_image_url"), ("happy-wan", "start_image_url"), ("muse-video-2", "image_url"), ("pixverse-v7", "image_url"), ("seedance-2.6", "image_url")] {
            assert_eq!(first(id)[name], json!("data:1"), "{id}");
            assert!(first(id).get("aspect_ratio").is_none(), "{id}");
        }
    }

    #[test]
    fn a_model_that_does_not_follow_the_picture_is_told_its_shape() {
        let picture = |width, height| {
            let mut png = Cursor::new(vec![]);
            image::RgbImage::new(width, height).write_to(&mut png, image::ImageFormat::Png).unwrap();
            format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png.into_inner()))
        };
        let shape = |first| body(&request("magi-2", Provider::Fal, Pictures::Frames { first, last: None })).1["aspect_ratio"].clone();
        assert_eq!([shape(picture(72, 128)), shape(picture(100, 98)), shape(picture(1280, 720))], ["9:16", "1:1", "16:9"]);
        assert_eq!(shape("data:1".into()), "16:9", "what cannot be read goes as the order says");
    }

    #[test]
    fn only_a_clear_no_is_a_no() {
        let kind = |sent| match sent {
            Sent::Refused(trouble) => trouble.kind,
            other => panic!("{other:?}"),
        };
        assert_eq!(kind(sent(401, r#"{"detail":"No user found"}"#)), Kind::Key);
        assert_eq!(kind(sent(403, r#"{"detail":"User is locked. Reason: Exhausted balance."}"#)), Kind::Balance);
        assert_eq!(kind(sent(422, r#"{"detail":[{"msg":"too long","type":"value_error"}]}"#)), Kind::Invalid);
        assert_eq!(kind(sent(422, r#"{"detail":[{"msg":"no","type":"content_policy_violation"}]}"#)), Kind::Refused);
        assert_eq!(sent(429, "{}"), Sent::Busy);
        // It may be running, and charged.
        for (status, says) in [(500, "{}"), (502, "<html>"), (504, "{}"), (200, "{}"), (200, "<html>"), (302, "")] {
            assert_eq!(sent(status, says), Sent::Unknown, "{status} {says}");
        }
    }

    #[test]
    fn a_price_is_only_what_it_says_for_sure() {
        let asked = |says: &'static str| estimate(&at(vec![(200, says)]).0, &request("wan-3.0", Provider::Fal, Pictures::None), &key());
        let exact = r#"{"currency":"USD","confidence":"exact","cost_total":"0.230000000","items":[{"status":"complete"}]}"#;
        assert_eq!(asked(exact), Some(Price { micro: 230_000, about: false }));
        assert_eq!(asked(r#"{"currency":"USD","confidence":"approximate","cost_total":"0.23","items":[{"status":"complete"}]}"#), Some(Price { micro: 230_000, about: true }));
        for doubtful in [
            r#"{"currency":"EUR","confidence":"exact","cost_total":"0.23","items":[{"status":"complete"}]}"#,
            r#"{"currency":"USD","confidence":"exact","cost_total":null,"items":[{"status":"complete"}]}"#,
            r#"{"currency":"USD","confidence":"exact","cost_total":"0.23","items":[{"status":"partial"}]}"#,
            r#"{"currency":"USD","confidence":"exact","cost_total":"0.000000000","items":[{"status":"complete"}]}"#,
            "{}",
            "<html>",
        ] {
            assert_eq!(asked(doubtful), None, "{doubtful}");
        }
    }

    #[test]
    fn it_says_how_it_goes() {
        assert_eq!(looked(vec![(202, r#"{"status":"IN_QUEUE","queue_position":2}"#)]), Look::Waiting(Some(2)));
        assert_eq!(looked(vec![(202, r#"{"status":"IN_PROGRESS"}"#)]), Look::Making);
        let done = looked(vec![(200, r#"{"status":"COMPLETED"}"#), (200, r#"{"video":{"url":"https://v3.fal.media/a.mp4"},"seed":7}"#)]);
        assert_eq!(done, Look::Done(Output { address: "https://v3.fal.media/a.mp4".into(), seed: Some(7), micro: None }));
        let failed = looked(vec![(200, r#"{"status":"COMPLETED","error":"x"}"#), (422, r#"{"detail":"The picture cannot be read"}"#)]);
        assert_eq!(failed, Look::Failed(Trouble { kind: Kind::Invalid, said: "The picture cannot be read".into() }));
        // It was stopped, and that is its end too: nothing else is ever going to come.
        assert!(matches!(looked(vec![(200, r#"{"status":"COMPLETED"}"#), (499, "{}")]), Look::Failed(_)));
        assert!(matches!(looked(vec![(401, "{}")]), Look::Account(_)));
        assert_eq!(looked(vec![(404, "{}")]), Look::NoRecord);
        for answers in [vec![(500, "{}")], vec![(200, "<html>")]] {
            assert_eq!(looked(answers), Look::NoAnswer);
        }
        assert_eq!(looked(vec![(410, "{}")]), Look::Unclear);
        for (status, says) in [(503, ""), (429, "{}"), (200, "<html>"), (410, "{}"), (451, "<html>")] {
            assert_eq!(looked(vec![(200, r#"{"status":"COMPLETED"}"#), (status, says)]), Look::Unclear, "{status}");
        }
    }

    #[test]
    fn a_name_from_a_strange_project_takes_the_key_nowhere() {
        let (at, heard) = at(vec![(200, "{}")]);
        let route = request("wan-3.0", Provider::Fal, Pictures::None).route;
        assert_eq!(look(&at, route, "../../other/app", &key()), Look::NoRecord);
        assert_eq!(stop(&at, route, "x@evil.example/", &key()), Stopped::NoAnswer);
        assert!(heard.try_recv().is_err(), "nothing was asked");
    }

    #[test]
    fn stopping_is_a_put_and_can_come_too_late() {
        let (at, heard) = at(vec![(202, "{}"), (400, r#"{"status":"ALREADY_COMPLETED"}"#)]);
        let route = request("wan-3.0", Provider::Fal, Pictures::None).route;
        assert_eq!([stop(&at, route, ID, &key()), stop(&at, route, ID, &key())], [Stopped::Yes, Stopped::TooLate]);
        assert!(heard.recv().unwrap().starts_with(&format!("PUT /alibaba/wan-3.0/requests/{ID}/cancel ")));
    }
}
