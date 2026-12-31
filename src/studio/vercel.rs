//! Vercel's AI Gateway, for stills. It has no queue: it answers with the picture itself once it is made, so there is nothing to
//! ask for later. An answer that is lost, or that has no picture in it, may have been charged: that still is `Unknown`.

use base64::Engine as _;
use serde_json::Value;

use super::provider::{Kind, Made, Sent, Trouble, pays_and_waits};
use crate::claves::clave::Clave;
use crate::claves::direccion::Direccion;
use crate::claves::red::Respuesta;

/// The only way anything is asked of it, once.
pub fn send(at: &Direccion, body: &Value, key: &Clave) -> Sent {
    let which = if body.get("images").is_some() { "/images/edits" } else { "/images/generations" };
    let headers = vec![("Authorization", format!("Bearer {}", key.entera()))];
    match pays_and_waits(at.con(which), headers, body) {
        Ok(answer) => read(&answer, key),
        Err(unanswered) if unanswered.may_have_arrived => Sent::Unknown,
        Err(unanswered) => Sent::NotSent(unanswered.why),
    }
}

fn read(answer: &Respuesta, key: &Clave) -> Sent {
    let body = answer.json();
    if (200..300).contains(&answer.estado) {
        let one = &body["data"][0];
        let address = one["url"].as_str().unwrap_or_default();
        let inside = one["b64_json"].as_str().or_else(|| address.strip_prefix("data:")?.split_once("base64,").map(|(_, inside)| inside));
        return match inside.map(|inside| base64::engine::general_purpose::STANDARD.decode(inside)) {
            Some(Ok(bytes)) => Sent::Made(Made::Bytes(bytes)),
            None if address.starts_with("https://") => Sent::Made(Made::At(address.into())),
            _ => Sent::Unknown,
        };
    }
    let kind = match answer.estado {
        401 | 403 => Kind::Key,
        402 => Kind::Balance,
        429 => return Sent::Busy,
        400 | 404 | 405 | 413 | 422 => Kind::Invalid,
        _ => return Sent::Unknown,
    };
    let said = body["error"]["message"].as_str().or_else(|| body["message"].as_str()).unwrap_or_default();
    Sent::Refused(Trouble::new(kind, said, key))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::provider::tests::key;
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    #[test]
    fn the_picture_comes_in_the_answer_and_without_it_nobody_knows() {
        let sent = |status, says| send(&Direccion::de(&servidor(vec![(status, says)]).0).unwrap(), &json!({"model": "m"}), &key());
        assert_eq!(sent(200, r#"{"data":[{"b64_json":"aG9sYQ=="}]}"#), Sent::Made(Made::Bytes(b"hola".to_vec())));
        assert_eq!(sent(200, r#"{"data":[{"url":"https://vercel.example/a.png"}]}"#), Sent::Made(Made::At("https://vercel.example/a.png".into())));
        for (status, says) in [(200, "{}"), (200, r#"{"data":[{"b64_json":"%"}]}"#), (500, "{}"), (504, "")] {
            assert_eq!(sent(status, says), Sent::Unknown, "{status} {says}");
        }
        assert!(matches!(sent(402, "{}"), Sent::Refused(Trouble { kind: Kind::Balance, .. })));
        assert_eq!(sent(429, "{}"), Sent::Busy);
    }
}
