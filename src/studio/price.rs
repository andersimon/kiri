//! What a shot costs, before it is made. In whole millionths of a dollar, and never rounded down.
//!
//! Runware publishes a rate card for each model that anyone can read: a price comes out of it only if the card says it
//! beyond doubt. A card is something from the internet, and is treated as such.

use std::time::Duration;

use rust_i18n::t;
use serde_json::Value;

use super::models::{Rate, Resolution, Route, Size, StillModel};
use crate::claves::direccion::Direccion;
use crate::claves::red::{self, Fallo, Peticion};

/// A price older than this is asked for again before anything is sent.
pub const FRESH: Duration = Duration::from_secs(15 * 60);

/// Amounts are held in hundred-millionths of a dollar, where every published one fits exactly.
const UNITS: f64 = 100_000_000.;
const UNITS_IN_A_MICRO: u64 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Price {
    pub micro: u64,
    /// It may be charged a little differently: the provider says so, or it comes from a list with a date.
    pub about: bool,
}

/// "0.250000000", as fal writes it, in millionths. Up, never down.
pub fn micro_of(dollars: &str) -> Option<u64> {
    let (whole, part) = dollars.split_once('.').unwrap_or((dollars, ""));
    let digits = |text: &str| text.bytes().all(|letter| letter.is_ascii_digit());
    if whole.is_empty() || whole.len() > 9 || part.len() > 12 || !digits(whole) || !digits(part) {
        return None;
    }
    let part: u64 = format!("{part:0<12}").parse().ok()?;
    Some(whole.parse::<u64>().ok()? * 1_000_000 + part.div_ceil(1_000_000))
}

/// "$0.25". Up to the cent, so that nobody pays more than what they read.
pub fn shown(micro: u64) -> String {
    in_cents(micro.div_ceil(10_000))
}

/// What a still costs by fal's published price, with so many pictures to start from. Its page gives it to the thousandth
/// of a dollar, so it is said and compared whole. It is a list with a date: only about that until fal says it itself.
pub fn still(model: &StillModel, resolution: Resolution, references: usize, letters: usize) -> Price {
    let each = model.micro[usize::from(resolution == Resolution::Two)];
    let words = model.micro_per_thousand_letters * letters.div_ceil(1_000) as u64;
    Price { micro: each + model.micro_per_reference * references as u64 + words, about: true }
}

/// "$0.015": every decimal it has, and never fewer than two. For a price that is paid as it is read.
pub fn exactly(micro: u64) -> String {
    let mut part = format!("{:06}", micro % 1_000_000);
    while part.len() > 2 && part.ends_with('0') {
        part.pop();
    }
    t!("price.amount", amount = format!("{}.{part}", micro / 1_000_000)).into_owned()
}

/// The same for what is left, which goes the other way: nobody has less than what they read.
pub fn shown_down(micro: u64) -> String {
    in_cents(micro / 10_000)
}

/// An amount as a person writes it: "10", "$10", "7.50" or "7,50". None if it could be taken for another.
pub fn typed(written: &str) -> Option<u64> {
    let plain = written.trim();
    let plain = plain.strip_prefix('$').or_else(|| plain.strip_suffix('$')).unwrap_or(plain).trim().replace(',', ".");
    // With three decimals it would be "1,000", which for some is a thousand and for others one.
    let decimals = plain.split_once('.').map_or(0, |(_, part)| part.len());
    let whole = plain.split('.').next().unwrap_or_default().len();
    let fits = (1..=6).contains(&whole) && decimals <= 2 && !plain.ends_with('.');
    micro_of(&plain).filter(|micro| fits && *micro > 0)
}

fn in_cents(cents: u64) -> String {
    t!("price.amount", amount = format!("{}.{:02}", cents / 100, cents % 100)).into_owned()
}

impl Price {
    pub fn shown(self) -> String {
        if self.about { t!("studio.about_price", price = shown(self.micro)).into_owned() } else { shown(self.micro) }
    }

    /// The same to the thousandth, for a still.
    pub fn shown_exactly(self) -> String {
        if self.about { t!("studio.about_price", price = exactly(self.micro)).into_owned() } else { exactly(self.micro) }
    }

    /// Whether this one asks for more than what the person said yes to. By the cent, which is what they read.
    pub fn is_more_than(self, agreed: Self) -> bool {
        self.micro.div_ceil(10_000) > agreed.micro.div_ceil(10_000)
    }
}

fn whole_units(amount: &Value) -> Option<u64> {
    let amount = amount.as_f64()?;
    let units = (amount * UNITS).round();
    // One that does not fit would have to be rounded, perhaps down.
    (units > 0. && units < 1e15 && units / UNITS == amount).then_some(units as u64)
}

/// What a second costs, in units, if the card says it beyond doubt.
fn per_second(card: &Value, label: &str) -> Option<u64> {
    // With `basis` the rates are not exactly what is charged, and with an offer it is not known until when.
    let plain = card["currency"] == "USD" && card.get("basis").is_none() && card.get("sale").is_none_or(Value::is_null);
    let rates = card["rates"].as_array().filter(|_| plain)?;
    // A charge in another unit goes on top, and how much it is cannot be told here.
    if rates.iter().any(|rate| rate["unit"] != "durationSecond") {
        return None;
    }
    let mut ours = rates.iter().filter(|rate| rate["label"] == label);
    match (ours.next(), ours.next()) {
        (Some(rate), None) if rate.get("after").is_none() => whole_units(&rate["amount"]),
        _ => None,
    }
}

/// The price of so many seconds. `card` is the route's rate card, where it has one.
pub fn of(size: &Size, seconds: u32, card: Option<&Value>) -> Option<Price> {
    match size.rate {
        Rate::Written(micro) => Some(Price { micro: micro * u64::from(seconds), about: true }),
        Rate::Card(label) => {
            let units = per_second(card?, label)? * u64::from(seconds);
            // The card's own examples come out a little dearer than its rate: $0.504 for five seconds at $0.10.
            Some(Price { micro: units.div_ceil(UNITS_IN_A_MICRO), about: true })
        }
    }
}

/// Brings the rate card of a route. It carries no key and says nothing of the person. It takes a while: never on the
/// window's thread.
pub fn fetch_card(route: &Route) -> Result<Option<Value>, Fallo> {
    let address = format!("https://runware.ai/docs/models/{}/schema.json", route.card);
    let a = Direccion::de(&address).map_err(|_| Fallo::NoLlega)?;
    let answer = red::pide(&Peticion { a, cabeceras: vec![], cuerpo: None, paciencia: Duration::from_secs(20), tope: 4 << 20 })?;
    let card = answer.json()["info"]["x-pricing"].take();
    Ok((answer.estado == 200 && card.is_object()).then_some(card))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::models::{MODELS, Model, Provider, Quality};
    use super::*;

    fn wan() -> &'static Size {
        &Model::of("wan-3.0").unwrap().route(Provider::Runware).unwrap().draft
    }

    fn card(rates: Value) -> Value {
        json!({"currency": "USD", "rates": rates})
    }

    fn known() -> Value {
        json!([{"amount": 0.05, "unit": "durationSecond", "label": "480p"}, {"amount": 0.2, "unit": "durationSecond", "label": "1080p"}])
    }

    fn micro(card: &Value) -> Option<u64> {
        of(wan(), 5, Some(card)).map(|price| price.micro)
    }

    #[test]
    fn a_plain_card_gives_its_price_which_is_only_about_that() {
        assert_eq!(of(wan(), 5, Some(&card(known()))), Some(Price { micro: 250_000, about: true }));
        // 0.10237 a second is not a round number of cents: up, never down.
        let odd = card(json!([{"amount": 0.10237, "unit": "durationSecond", "label": "480p"}]));
        assert_eq!(micro(&odd), Some(511_850));
        assert_eq!(shown(511_850), "$0.52");
        assert_eq!([0, 1, 250_000, 250_001, 12_340_000].map(shown), ["$0.00", "$0.01", "$0.25", "$0.26", "$12.34"]);
    }

    /// What fal's pages said on December 31, 2026, for ten seconds.
    #[test]
    fn a_shot_at_fal_costs_what_its_page_says() {
        let of = |id: &str, quality| super::of(Model::of(id).unwrap().route(Provider::Fal).unwrap().size(quality), 10, None).unwrap().micro;
        let both = |id| [of(id, Quality::Draft), of(id, Quality::Master)];
        assert_eq!(both("kling-4.5"), [660_000, 2_460_000]);
        assert_eq!(both("muse-video-2"), [800_000, 800_000]);
        assert_eq!(both("h3"), [600_000, 1_300_000]);
        assert_eq!(both("h3-max"), [800_000, 1_600_000]);
        assert_eq!(both("pixverse-v7"), [355_200, 1_420_800]);
        assert_eq!(both("happy-wan"), [500_000, 2_000_000]);
        assert_eq!(both("magi-2"), [1_000_000, 1_000_000]);
        assert_eq!(both("seedance-2.6"), [5_054_400, 12_441_600]);
        let by_token = |width: u64, height: u64, per_million: u64| width * height * 24 / 1024 * per_million / 1_000;
        assert_eq!([by_token(1280, 720, 23_400), by_token(1920, 1080, 25_600)], [505_440, 1_244_160]);
    }

    #[test]
    fn dollars_with_their_decimals_are_read_whole() {
        assert_eq!(["0.250000000", "1", "12.5", "0.000000001", "0"].map(micro_of), [Some(250_000), Some(1_000_000), Some(12_500_000), Some(1), Some(0)]);
        for bad in ["", ".5", "-1", "1e3", "0,25", "$1", "1.2.3", "99999999999"] {
            assert_eq!(micro_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_amount_is_read_only_if_it_is_beyond_doubt() {
        assert_eq!(["10", " $10 ", "7.50", "7,5", "10$", "0.01"].map(typed), [10_000_000, 10_000_000, 7_500_000, 7_500_000, 10_000_000, 10_000].map(Some));
        for bad in ["", "$", "0", "0.00", "1,000", "1.000", "1,000.50", "-5", "ten", "1e3", "10.", ".5", "5 5", "1000000"] {
            assert_eq!(typed(bad), None, "{bad}");
        }
        // What is left is never said to be more than it is.
        assert_eq!([shown_down(249_999), shown(249_999)], ["$0.24", "$0.25"]);
    }

    #[test]
    fn anything_the_card_leaves_in_doubt_has_no_price() {
        let with = |key: &str, value: Value| {
            let mut card = card(known());
            card[key] = value;
            card
        };
        let rate = |change: Value| {
            let mut rate = json!({"amount": 0.05, "unit": "durationSecond", "label": "480p"});
            rate.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            card(json!([rate]))
        };
        let mut twice = known();
        twice.as_array_mut().unwrap().push(json!({"amount": 0.01, "unit": "durationSecond", "label": "480p"}));
        let mut on_top = known();
        on_top.as_array_mut().unwrap().push(json!({"amount": 0.01, "unit": "inputImage", "label": "each image"}));
        let doubtful = [
            with("currency", json!("EUR")),
            with("basis", json!("floor")),
            with("sale", json!({"percentOff": 50})),
            rate(json!({"after": 5})),
            rate(json!({"amount": 0})),
            rate(json!({"amount": -0.05})),
            rate(json!({"amount": 0.050000001})),
            rate(json!({"amount": "0.05"})),
            rate(json!({"label": "480p HD"})),
            card(twice),
            card(on_top),
            card(json!([])),
            json!({}),
            Value::Null,
        ];
        for card in doubtful {
            assert_eq!(micro(&card), None, "{card}");
        }
        assert_eq!(of(wan(), 5, None), None);
    }

    #[test]
    fn a_price_is_more_only_if_the_person_would_read_more() {
        let price = |micro| Price { micro, about: false };
        assert!(!price(250_000).is_more_than(price(250_000)));
        assert!(!price(249_000).is_more_than(price(241_000)));
        assert!(price(250_001).is_more_than(price(250_000)));
    }

    #[test]
    fn a_still_costs_what_fals_page_says_and_is_read_whole() {
        let of = |id: &str, resolution, references| still(StillModel::of(id).unwrap(), resolution, references, 0).micro;
        let (one, two) = (Resolution::One, Resolution::Two);
        assert_eq!([of("flux-3.1", one, 0), of("flux-3.1", one, 10), of("flux-3.1", two, 3)], [30_000, 30_000, 60_000]);
        assert_eq!([of("flux-3.1-fast", one, 0), of("flux-3.1-fast", two, 10)], [15_000, 40_000]);
        assert_eq!([of("qwen-image-3.5", one, 0), of("qwen-image-3.5", one, 1), of("qwen-image-3.5", two, 3)], [12_000, 20_000, 48_000]);
        assert_eq!([of("flux-3-edit", one, 1), of("flux-3-edit", two, 10), of("muse-image-2", two, 0)], [48_000, 100_000, 10_000]);
        assert_eq!([of("gpt-image-2.6-flare", one, 0), of("gpt-image-2.6-sunburst", one, 0), of("gpt-image-2.6-sunburst", two, 1)], [63_000, 221_000, 447_000]);
        // The words cost where they go by the token.
        let long = |id: &str, letters| still(StillModel::of(id).unwrap(), one, 0, letters).micro;
        assert_eq!([long("gpt-image-2.6-flare", 1), long("gpt-image-2.6-flare", 32_000), long("flux-3.1", 32_000)], [65_500, 143_000, 30_000]);
        assert_eq!([15_000, 30_000, 28_000, 1_000_000, 1_234_567].map(exactly), ["$0.015", "$0.03", "$0.028", "$1.00", "$1.234567"]);
    }

    /// Asks Runware's public pages, with no key: `./compilar.sh test the_live_cards -- --ignored`.
    #[test]
    #[ignore = "goes out to the internet"]
    fn the_live_cards_still_price_every_size() {
        for route in MODELS.iter().flat_map(|model| model.routes).filter(|route| route.provider == Provider::Runware) {
            let card = fetch_card(route).unwrap();
            for quality in [Quality::Draft, Quality::Master] {
                assert!(of(route.size(quality), 5, card.as_ref()).is_some(), "{} {quality:?}", route.at);
            }
        }
    }
}
