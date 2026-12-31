//! kie.ai, an unofficial reseller: it is only asked for anything if the person has turned it on. From its documentation
//! (https://docs.kie.ai), read on December 31, 2026.
//!
//! It answers 200 to everything, and what happened is in the `code` inside. It charges nothing for a task that fails, and
//! deletes what it has made after 14 days: kiri brings it as soon as it is there.

use serde_json::{Value, json};

use super::models::Shape;
use super::provider::{Kind, Look, Output, Picture, Pictures, Request, Sent, Trouble, asks, is_plain_id, not_uploaded, outside, pays};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// What one of its credits costs, in millionths of a dollar.
const CREDIT: f64 = 5_000.;

fn headers(key: &Clave) -> Vec<(&'static str, String)> {
    vec![("Authorization", format!("Bearer {}", key.entera()))]
}

/// Which model it is asked for, and with what.
fn body(request: &Request) -> (String, Value) {
    let Request { model, route, quality, seconds, shape, prompt, seed, pictures, .. } = request;
    let size = route.size(*quality).name;
    let mut input = json!({"prompt": prompt, "duration": seconds, "resolution": size});
    if route.seeded(model) {
        input["seed"] = json!(seed);
    }
    let aspect = if *shape == Shape::Wide { "16:9" } else { "9:16" };
    let mut at = route.at.to_string();
    let frames = |input: &mut Value| {
        if let Pictures::Frames { first, last } = pictures {
            input["first_frame_url"] = first.as_str().into();
            if let Some(last) = last {
                input["last_frame_url"] = last.as_str().into();
            }
        }
    };
    match model.id {
        "kling-4.5" | "h3" => {
            if model.id == "h3" {
                input["resolution"] = size.to_uppercase().into();
            }
            let which = match pictures {
                Pictures::None => "text-to-video",
                Pictures::Frames { .. } => "image-to-video",
                Pictures::Cast(cast) => {
                    input[if model.id == "h3" { "reference_image_urls" } else { "image_urls" }] = json!(cast);
                    "reference-to-video"
                }
            };
            at = format!("{at}/{which}");
            frames(&mut input);
            // The clip has the shape of its first picture.
            if !matches!(pictures, Pictures::Frames { .. }) {
                input["aspect_ratio"] = aspect.into();
            }
        }
        "muse-video-2" => {
            input["ratio"] = aspect.into();
            if let Pictures::Cast(cast) = pictures {
                input["reference_images"] = json!(cast);
            }
        }
        "grok-video-1.5" => {
            if let Pictures::Frames { first, .. } = pictures {
                input["image_urls"] = json!([first]);
            }
        }
        // Wan and HappyWan.
        _ => {
            input["resolution"] = size.to_uppercase().into();
            input["audio"] = true.into();
            input["aspect_ratio"] = if matches!(pictures, Pictures::Frames { .. }) { "adaptive" } else { aspect }.into();
            frames(&mut input);
            if let Pictures::Cast(cast) = pictures {
                input["reference_image_urls"] = json!(cast);
            }
        }
    }
    (at, input)
}

pub fn send(at: &Direccion, request: &Request, key: &Clave) -> Sent {
    let (model, input) = body(request);
    submit(at, &model, &input, key)
}

/// The only way anything is asked of it that costs money, once. `model` comes from kiri's own table.
pub fn submit(at: &Direccion, model: &str, input: &Value, key: &Clave) -> Sent {
    match pays(at.con("/api/v1/jobs/createTask"), headers(key), &json!({"model": model, "input": input})) {
        Ok(answer) => read_sent(&answer, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

/// What it says inside, or the status if it says nothing.
fn code(answer: &Respuesta, body: &Value) -> u64 {
    body["code"].as_u64().unwrap_or(u64::from(answer.estado))
}

/// None if it says nothing for sure.
fn trouble(answer: &Respuesta, key: &Clave) -> Option<Trouble> {
    let body = answer.json();
    let said = body["msg"].as_str().or_else(|| body["message"].as_str()).unwrap_or_default();
    let kind = match code(answer, &body) {
        401 | 403 => Kind::Key,
        402 | 433 => Kind::Balance,
        429 | 455 => Kind::Busy,
        400 | 404 | 405 | 410 | 413 | 422 | 505 => Kind::Invalid,
        _ => return None,
    };
    Some(Trouble::new(kind, said, key))
}

fn read_sent(answer: &Respuesta, key: &Clave) -> Sent {
    let body = answer.json();
    if answer.estado == 200 && body["code"] == 200 {
        let id = body["data"]["taskId"].as_str().filter(|id| is_plain_id(id)).map(String::from);
        return id.map_or(Sent::Unknown, Sent::Taken);
    }
    match trouble(answer, key) {
        Some(Trouble { kind: Kind::Busy, .. }) => Sent::Busy,
        Some(trouble) => Sent::Refused(trouble),
        None => Sent::Unknown,
    }
}

pub fn look(at: &Direccion, remote: &str, key: &Clave) -> Look {
    let a = at.con(&format!("/api/v1/jobs/recordInfo?taskId={remote}"));
    let Some(answer) = asks("GET", a, headers(key), None) else { return Look::NoAnswer };
    let body = answer.json();
    match code(&answer, &body) {
        200 => {}
        404 => return Look::NoRecord,
        401..=403 => return trouble(&answer, key).map_or(Look::NoAnswer, Look::Account),
        _ => return Look::NoAnswer,
    }
    let data = &body["data"];
    match data["state"].as_str() {
        Some("waiting" | "queuing") => Look::Waiting(None),
        Some("generating") => Look::Making,
        Some("success") => {
            // A text with JSON inside.
            let result: Value = data["resultJson"].as_str().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default();
            let credits = data["creditsConsumed"].as_f64().filter(|credits| *credits >= 0.);
            match result["resultUrls"][0].as_str() {
                Some(address) => Look::Done(Output { address: address.into(), seed: None, micro: credits.map(|credits| (credits * CREDIT).ceil() as u64) }),
                None => Look::Unclear,
            }
        }
        Some("fail") => Look::Failed(Trouble::new(Kind::Failed, data["failMsg"].as_str().unwrap_or_default(), key)),
        None if data.is_null() => Look::NoRecord,
        _ => Look::Unclear,
    }
}

/// Puts a picture where its models can take it from. It is kept there for a day.
pub fn upload(at: &Direccion, picture: &Picture, key: &Clave) -> Result<String, Sent> {
    let asked = json!({
        "base64Data": format!("data:image/{};base64,{}", picture.kind, picture.base64),
        "uploadPath": "images",
        "fileName": picture.name(),
    });
    let answer = pays(at.con("/api/file-base64-upload"), headers(key), &asked);
    let said = answer.as_ref().ok().map(Respuesta::json).unwrap_or_default();
    match said["data"]["downloadUrl"].as_str().filter(|address| outside(address).is_some()) {
        Some(address) => Ok(address.into()),
        None => Err(not_uploaded(answer, |answer| trouble(answer, key))),
    }
}

#[cfg(test)]
mod tests {
    use super::super::models::Provider;
    use super::super::provider::tests::{key, request};
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    fn at(status: u16, says: &'static str) -> Direccion {
        Direccion::de(&servidor(vec![(status, says)]).0).unwrap()
    }

    fn sent(says: &'static str) -> Sent {
        send(&at(200, says), &request("wan-3.0", Provider::Kie, Pictures::None), &key())
    }

    #[test]
    fn a_yes_with_an_error_inside_is_a_no() {
        let kind = |says| match sent(says) {
            Sent::Refused(trouble) => trouble.kind,
            other => panic!("{other:?}"),
        };
        assert_eq!(kind(r#"{"code":401,"msg":"no"}"#), Kind::Key);
        assert_eq!(kind(r#"{"code":402,"msg":"no"}"#), Kind::Balance);
        assert_eq!(kind(r#"{"code":422,"msg":"no"}"#), Kind::Invalid);
        assert_eq!(sent(r#"{"code":429}"#), Sent::Busy);
        assert_eq!(sent(r#"{"code":200,"data":{"taskId":"task_wan_1765"}}"#), Sent::Taken("task_wan_1765".into()));
        for unclear in [r#"{"code":500}"#, r#"{"code":200}"#, "{}", "<html>"] {
            assert_eq!(sent(unclear), Sent::Unknown, "{unclear}");
        }
    }

    #[test]
    fn it_says_how_it_goes_and_what_it_charged_in_credits() {
        let looked = |says| look(&at(200, says), "task_wan_1765", &key());
        let done = r#"{"code":200,"data":{"state":"success","resultJson":"{\"resultUrls\":[\"https://file.aiquickdraw.com/a.mp4\"]}","creditsConsumed":40}}"#;
        assert_eq!(looked(done), Look::Done(Output { address: "https://file.aiquickdraw.com/a.mp4".into(), seed: None, micro: Some(200_000) }));
        assert_eq!(looked(r#"{"code":200,"data":{"state":"generating"}}"#), Look::Making);
        assert!(matches!(looked(r#"{"code":200,"data":{"state":"fail","failMsg":"why"}}"#), Look::Failed(_)));
        assert_eq!(looked(r#"{"code":200,"data":{"state":"success","resultJson":"?"}}"#), Look::Unclear);
        assert!(matches!(looked(r#"{"code":401}"#), Look::Account(_)));
    }

    #[test]
    fn each_model_is_asked_in_its_own_words() {
        let picture = || "https://kie.example/a.png".to_string();
        let of = |model, pictures| body(&request(model, Provider::Kie, pictures));
        assert_eq!(of("wan-3.0", Pictures::None).1["resolution"], "480P");
        assert_eq!(of("h3", Pictures::None), ("minimax-h3/text-to-video".into(), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "768P", "aspect_ratio": "16:9"})));
        let kling = of("kling-4.5", Pictures::Frames { first: picture(), last: Some(picture()) });
        assert_eq!(kling, ("kling-4.5-preview/image-to-video".into(), json!({"prompt": "a harbour at dawn", "duration": 5, "resolution": "480p", "first_frame_url": picture(), "last_frame_url": picture()})));
        assert_eq!(of("grok-video-1.5", Pictures::Frames { first: picture(), last: None }).1["image_urls"], json!([picture()]));
    }
}
