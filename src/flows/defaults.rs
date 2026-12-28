//! The model a step goes with when nothing was changed: the head with Opus and the hands with Sonnet, if Claude offers
//! them and they cost nothing extra. If not, the one chosen above.

use super::steps::Maker;
use crate::guardado::Gusto;
use crate::ias::Ia;
use crate::modelos;
use crate::motor::{Capacidades, Modelo};

/// The name Claude has to say, and the short one it sometimes takes.
fn wanted(maker: Maker) -> (&'static str, &'static str) {
    match maker {
        Maker::Head => ("Opus 5.6", "opus"),
        Maker::Hands => ("Sonnet 5.6", "sonnet"),
    }
}

/// How much both of them think.
const EFFORT: &str = "high";

/// Looks for it in what Claude says it has: a model it has not named is never asked for.
fn find_model(maker: Maker, knows: &Capacidades) -> Option<&Modelo> {
    let (name, short) = wanted(maker);
    // "default" is whatever it recommends today, which is already in the list under its own name.
    let current = || knows.modelos.iter().filter(|model| model.valor != "default" && !model.antiguo);
    let by_name =
        |model: &&Modelo| model.nombre == name || modelos::nombre(&model.valor, &Capacidades::default()) == name;
    // With no version in the name, "Opus" is today's Opus.
    let no_version = |model: &&Modelo| model.valor == short && model.nombre.to_lowercase() == short;
    current().find(by_name).or_else(|| current().find(no_version))
}

/// `claude` is what Claude can do, only if it is here and usable. `above` is what was chosen to start with. `costs`
/// says whether a pick would be paid for on top: what the person has not chosen can never be one of those.
pub fn default_pick(
    maker: Maker,
    claude: Option<&Capacidades>,
    above: Option<&Gusto>,
    costs: impl Fn(&Gusto) -> bool,
) -> Option<Gusto> {
    let from_claude = claude.and_then(|knows| {
        let model = find_model(maker, knows)?;
        let effort = model.esfuerzos.iter().any(|one| one == EFFORT).then(|| EFFORT.to_string());
        let pick = Gusto { modelo: Some(model.valor.clone()), esfuerzo: effort, ..Gusto::de_serie(Ia::Claude) };
        Some(pick).filter(|pick| !costs(pick))
    });
    from_claude.or_else(|| above.cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(value: &str, name: &str, efforts: &[&str]) -> Modelo {
        Modelo {
            valor: value.into(),
            nombre: name.into(),
            detalle: String::new(),
            esfuerzos: efforts.iter().map(|one| one.to_string()).collect(),
            antiguo: false,
            sin_abrir: false,
        }
    }

    fn knows(models: Vec<Modelo>) -> Capacidades {
        Capacidades { modelos: models, ..Capacidades::default() }
    }

    fn above() -> Gusto {
        Gusto { modelo: Some("gpt-6".into()), ..Gusto::de_serie(Ia::Codex) }
    }

    fn free(_: &Gusto) -> bool {
        false
    }

    #[test]
    fn the_head_goes_with_opus_and_the_hands_with_sonnet_at_high_effort() {
        let claude = knows(vec![
            model("default", "Opus 5.6", &["high"]),
            model("opus", "Opus 5.6", &["low", "high"]),
            model("claude-sonnet-5-6", "Anything", &["high"]),
        ]);
        let of = |maker| default_pick(maker, Some(&claude), Some(&above()), free).unwrap();
        let head = of(Maker::Head);
        assert_eq!((head.ia, head.modelo.as_deref(), head.esfuerzo.as_deref()), (Ia::Claude, Some("opus"), Some("high")));
        // Also by the long name it is asked for with.
        assert_eq!(of(Maker::Hands).modelo.as_deref(), Some("claude-sonnet-5-6"));
        assert_eq!(head.clave_de, None, "with the person's account");
        // And with no version, "Opus" is today's.
        let claude = knows(vec![model("opus", "Opus", &[])]);
        let head = default_pick(Maker::Head, Some(&claude), None, free).unwrap();
        assert_eq!((head.modelo.as_deref(), head.esfuerzo), (Some("opus"), None));
    }

    #[test]
    fn without_claude_or_those_models_the_one_above_is_used() {
        let of = |claude: Option<&Capacidades>| default_pick(Maker::Head, claude, Some(&above()), free);
        assert_eq!(of(None), Some(above()));
        assert_eq!(of(Some(&knows(vec![]))), Some(above()));
        assert_eq!(of(Some(&knows(vec![model("opus", "Opus 4.9", &["high"])]))), Some(above()), "not another version");
        // With nothing chosen above, none is made up.
        assert_eq!(default_pick(Maker::Hands, None, None, free), None);
    }

    #[test]
    fn a_default_is_never_one_that_is_paid_on_top() {
        let claude = knows(vec![model("opus", "Opus 5.6", &["high"])]);
        let claude_charges = |pick: &Gusto| pick.ia == Ia::Claude;
        let out = default_pick(Maker::Head, Some(&claude), Some(&above()), claude_charges);
        assert_eq!(out, Some(above()));
        assert_eq!(default_pick(Maker::Head, Some(&claude), None, claude_charges), None);
    }
}
