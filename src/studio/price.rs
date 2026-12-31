//! What a shot costs, before it is made. In whole millionths of a dollar, and never rounded down.
//!
//! Runware publishes a rate card for each model that anyone can read: a price comes out of it only if the card says it
//! beyond doubt. A card is something from the internet, and is treated as such.

use std::time::Duration;

use rust_i18n::t;
use serde_json::Value;

use super::choose::Wants;
use super::models::{Aspect, Quality, Rate, Resolution, Route, StillRoute};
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

/// What a still costs by its provider's published price, with so many pictures to start from. It is given to the thousandth
/// of a dollar, so it is said and compared whole. It is a list with a date: only about that until the provider says it.
pub fn still(route: &StillRoute, resolution: Resolution, aspect: Aspect, references: usize, letters: usize) -> Price {
    let words = route.micro_per_thousand_letters * letters.div_ceil(1_000) as u64;
    Price { micro: route.micro(resolution, aspect) + route.micro_per_reference * references as u64 + words, about: true }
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

/// What the pictures that go with a shot add to it.
fn pictures(route: &Route, wants: &Wants) -> u64 {
    let beyond = route.dearer_cast.map_or(0, |(free, each)| each * wants.cast.saturating_sub(free) as u64);
    beyond + route.each_picture * (wants.cast + usize::from(wants.first) + usize::from(wants.last)) as u64
}

/// What a second costs, in units, if the card says it beyond doubt.
fn per_second(route: &Route, card: &Value, label: &str) -> Option<u64> {
    // With `basis` the rates are not exactly what is charged, and with an offer it is not known until when.
    let plain = card["currency"] == "USD" && card.get("basis").is_none() && card.get("sale").is_none_or(Value::is_null);
    let rates = card["rates"].as_array().filter(|_| plain)?;
    // A charge in another unit goes on top, and how much it is cannot be told here: unless it is the one for the pictures that
    // is already counted, and still the same.
    let counted = |rate: &Value| {
        let amount = whole_units(&rate["amount"]);
        let is = |micro: u64| rate["unit"] == "inputImage" && amount == Some(micro * UNITS_IN_A_MICRO);
        match rate.get("after") {
            None => route.each_picture > 0 && is(route.each_picture),
            Some(after) => route.dearer_cast.is_some_and(|(free, each)| after.as_u64() == Some(free as u64) && is(each)),
        }
    };
    if rates.iter().any(|rate| rate["unit"] != "durationSecond" && !counted(rate)) {
        return None;
    }
    let mut ours = rates.iter().filter(|rate| rate["label"] == label && rate["unit"] == "durationSecond");
    match (ours.next(), ours.next()) {
        (Some(rate), None) if rate.get("after").is_none() => whole_units(&rate["amount"]),
        _ => None,
    }
}

/// The price of a shot. `card` is the route's rate card, where it has one.
pub fn of(route: &Route, wants: &Wants, card: Option<&Value>) -> Option<Price> {
    let seconds = u64::from(wants.seconds);
    let micro = match route.size(wants.quality).rate {
        Rate::Written(_) => written(route, wants) * seconds,
        // The card's own examples come out a little dearer than its rate: $0.504 for five seconds at $0.10.
        Rate::Card(label, _) => (per_second(route, card?, label)? * seconds).div_ceil(UNITS_IN_A_MICRO),
    };
    Some(Price { micro: micro + pictures(route, wants), about: true })
}

/// What a second was on the date of the table.
fn written(route: &Route, wants: &Wants) -> u64 {
    match route.cast_micro.filter(|_| wants.cast > 0) {
        Some(both) => both[usize::from(wants.quality == Quality::Master)],
        None => route.size(wants.quality).rate.listed(),
    }
}

/// What a shot was on the date of the table, with an offer that is still on at `now`. It is to compare with, and to say what
/// could be saved: what is agreed to on the button is not this.
pub fn listed(route: &Route, wants: &Wants, now: u64) -> u64 {
    let offer = route.offer.filter(|offer| now < offer.until).map(|offer| offer.micro[usize::from(wants.quality == Quality::Master)]);
    offer.unwrap_or_else(|| written(route, wants)) * u64::from(wants.seconds) + pictures(route, wants)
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

    use super::super::models::{MODELS, Model, Provider, StillModel};
    use super::*;

    const DRAFT: Wants = Wants { quality: Quality::Draft, seconds: 5, cast: 0, first: false, last: false };

    fn at(model: &str, provider: Provider) -> &'static Route {
        Model::of(model).unwrap().route(provider).unwrap()
    }

    fn wan() -> &'static Route {
        at("wan-3.0", Provider::Runware)
    }

    fn card(rates: Value) -> Value {
        json!({"currency": "USD", "rates": rates})
    }

    fn known() -> Value {
        json!([{"amount": 0.05, "unit": "durationSecond", "label": "480p"}, {"amount": 0.2, "unit": "durationSecond", "label": "1080p"}])
    }

    fn micro(card: &Value) -> Option<u64> {
        of(wan(), &DRAFT, Some(card)).map(|price| price.micro)
    }

    #[test]
    fn a_plain_card_gives_its_price_which_is_only_about_that() {
        assert_eq!(of(wan(), &DRAFT, Some(&card(known()))), Some(Price { micro: 250_000, about: true }));
        // 0.10237 a second is not a round number of cents: up, never down.
        let odd = card(json!([{"amount": 0.10237, "unit": "durationSecond", "label": "480p"}]));
        assert_eq!(micro(&odd), Some(511_850));
        assert_eq!(shown(511_850), "$0.52");
        assert_eq!([0, 1, 250_000, 250_001, 12_340_000].map(shown), ["$0.00", "$0.01", "$0.25", "$0.26", "$12.34"]);
    }

    /// What fal's pages said on December 31, 2026, for ten seconds.
    #[test]
    fn a_shot_at_fal_costs_what_its_page_says() {
        let of = |id: &str, quality| super::of(at(id, Provider::Fal), &Wants { quality, seconds: 10, ..DRAFT }, None).unwrap().micro;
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
        assert_eq!(of(wan(), &DRAFT, None), None);
    }

    #[test]
    fn a_price_is_more_only_if_the_person_would_read_more() {
        let price = |micro| Price { micro, about: false };
        assert!(!price(250_000).is_more_than(price(250_000)));
        assert!(!price(249_000).is_more_than(price(241_000)));
        assert!(price(250_001).is_more_than(price(250_000)));
    }

    /// What each provider said on December 31, 2026, a second, draft and master.
    #[test]
    fn a_second_costs_what_each_provider_says() {
        let both = |id: &str, provider| [Quality::Draft, Quality::Master].map(|quality| listed(at(id, provider), &Wants { quality, seconds: 1, ..DRAFT }, u64::MAX));
        assert_eq!(both("pika-h3-flex", Provider::Pika), [10_000, 35_000]);
        assert_eq!(both("wan-3.0", Provider::Pika), [32_500, 130_000]);
        assert_eq!(both("magi-2", Provider::Pika), [20_000, 80_000]);
        assert_eq!(both("kling-4.5", Provider::Replicate), [49_000, 197_000]);
        // kie.ai by its own list, where the cheap one is the small one.
        assert_eq!(both("happy-wan", Provider::Kie), [50_000, 200_000]);
        assert_eq!(both("wan-3.0", Provider::Kie), [40_000, 160_000]);
        assert_eq!(both("kling-4.5", Provider::Kie), [59_000, 221_000]);
        assert_eq!(both("h3", Provider::Kie), [40_000, 65_000]);
        assert_eq!(both("grok-video-1.5", Provider::Kie), [12_000, 22_500]);
        assert_eq!(both("muse-video-2", Provider::Kie), [30_000, 30_000]);
    }

    #[test]
    fn the_cast_the_pictures_and_an_offer_are_counted() {
        let flex = at("pika-h3-flex", Provider::Pika);
        let cast = Wants { cast: 2, ..DRAFT };
        assert_eq!([of(flex, &DRAFT, None), of(flex, &cast, None)].map(|price| price.unwrap().micro), [50_000, 150_000]);
        assert_eq!(of(flex, &Wants { quality: Quality::Master, ..cast }, None).unwrap().micro, 375_000);
        // Five of the cast come with the price of H3, and the others do not.
        let h3 = at("h3", Provider::Pika);
        assert_eq!([5, 7].map(|cast| of(h3, &Wants { cast, ..DRAFT }, None).unwrap().micro), [400_000, 480_000]);
        let grok = Wants { first: true, ..DRAFT };
        assert_eq!(of(at("grok-video-1.5", Provider::Pika), &grok, None).unwrap().micro, 430_500);
        // An offer is only to compare with, and ends on its day.
        let happy = at("happy-wan", Provider::Fal);
        assert_eq!([listed(happy, &DRAFT, 1_799_884_799), listed(happy, &DRAFT, 1_799_884_800)], [125_000, 250_000]);
        assert_eq!(of(happy, &DRAFT, None).unwrap().micro, 250_000);
    }

    #[test]
    fn a_card_that_charges_for_pictures_is_only_believed_if_it_is_what_is_counted() {
        let grok = at("grok-video-1.5", Provider::Runware);
        let wants = Wants { first: true, ..DRAFT };
        let with = |each: f64| card(json!([{"amount": 0.08, "unit": "durationSecond", "label": "480p"}, {"amount": each, "unit": "inputImage"}]));
        assert_eq!(of(grok, &wants, Some(&with(0.01))).map(|price| price.micro), Some(410_000));
        assert_eq!(of(grok, &wants, Some(&with(0.02))), None);
        let beyond = |after: u64| card(json!([{"amount": 0.08, "unit": "durationSecond", "label": "768p"}, {"amount": 0.04, "unit": "inputImage", "after": after}]));
        let h3 = at("h3", Provider::Runware);
        assert_eq!(of(h3, &Wants { cast: 6, ..DRAFT }, Some(&beyond(5))).map(|price| price.micro), Some(440_000));
        assert_eq!(of(h3, &DRAFT, Some(&beyond(3))), None);
    }

    #[test]
    fn a_still_costs_what_its_page_says_and_is_read_whole() {
        let from = |id: &str, provider, resolution, references, letters| {
            still(StillModel::of(id).unwrap().route(provider).unwrap(), resolution, Aspect::Square, references, letters).micro
        };
        let of = |id: &str, resolution, references| from(id, Provider::Fal, resolution, references, 0);
        let (one, two) = (Resolution::One, Resolution::Two);
        assert_eq!([of("flux-3.1", one, 0), of("flux-3.1", one, 10), of("flux-3.1", two, 3)], [30_000, 30_000, 60_000]);
        assert_eq!([of("flux-3.1-fast", one, 0), of("flux-3.1-fast", two, 10)], [15_000, 40_000]);
        assert_eq!([of("qwen-image-3.5", one, 0), of("qwen-image-3.5", one, 1), of("qwen-image-3.5", two, 3)], [12_000, 20_000, 48_000]);
        assert_eq!([of("flux-3-edit", one, 1), of("flux-3-edit", two, 10), of("muse-image-2", two, 0)], [48_000, 100_000, 10_000]);
        assert_eq!([of("gpt-image-2.6-flare", one, 0), of("gpt-image-2.6-sunburst", one, 0), of("gpt-image-2.6-sunburst", two, 1)], [63_000, 221_000, 447_000]);
        // The words cost where they go by the token.
        let long = |id: &str, letters| from(id, Provider::Fal, one, 0, letters);
        assert_eq!([long("gpt-image-2.6-flare", 1), long("gpt-image-2.6-flare", 32_000), long("flux-3.1", 32_000)], [65_500, 143_000, 30_000]);
        assert_eq!([15_000, 30_000, 28_000, 1_000_000, 1_234_567].map(exactly), ["$0.015", "$0.03", "$0.028", "$1.00", "$1.234567"]);
        // At Vercel by the pixels: 2K is one price wide and another square.
        let vercel = |id: &str, resolution, aspect| still(StillModel::of(id).unwrap().route(Provider::Vercel).unwrap(), resolution, aspect, 0, 0).micro;
        assert_eq!([Aspect::Wide, Aspect::Square].map(|aspect| vercel("flux-3.1-fast", one, aspect)), [7_500, 7_500]);
        assert_eq!([Aspect::Wide, Aspect::Square].map(|aspect| vercel("flux-3.1", two, aspect)), [21_000, 30_000]);
        assert_eq!([Aspect::Wide, Aspect::Square].map(|aspect| vercel("seedream-5.5", two, aspect)), [20_000, 35_000]);
        assert_eq!(vercel("recraft-4.1-flash", one, Aspect::Tall), 7_000);
        let kie = |id: &str, resolution| from(id, Provider::Kie, resolution, 0, 0);
        assert_eq!([kie("nano-banana-3", one), kie("nano-banana-3", two), kie("seedream-5.5", one), kie("seedream-5.5", two)], [20_000, 30_000, 18_000, 31_500]);
        assert_eq!([kie("gpt-image-2.6-economy", one), from("nano-banana-3", Provider::Replicate, one, 0, 0)], [25_000, 34_000]);
    }

    /// Asks Runware's public pages, with no key: `./compilar.sh test the_live_cards -- --ignored`.
    #[test]
    #[ignore = "goes out to the internet"]
    fn the_live_cards_still_price_every_size() {
        for route in MODELS.iter().flat_map(|model| model.routes).filter(|route| route.provider == Provider::Runware) {
            let card = fetch_card(route).unwrap();
            for quality in [Quality::Draft, Quality::Master] {
                assert!(of(route, &Wants { quality, ..DRAFT }, card.as_ref()).is_some(), "{} {quality:?}", route.at);
            }
        }
    }
}
