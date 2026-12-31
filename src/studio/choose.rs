//! Which provider makes a shot or a still: the cheapest of those the person has a key for, among the ones that can make it as
//! it is asked for. Here nothing is asked of anyone and nothing is sent.
//!
//! kie.ai does not count unless the person has turned it on, and is never what the window says could be saved with.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::models::{Model, Provider, Quality, Route, Size, StillModel, StillRoute};

/// Whether the unofficial one may be used. The window's settings say it: see `allows`.
static UNOFFICIAL: std::sync::LazyLock<Arc<AtomicBool>> = std::sync::LazyLock::new(Arc::default);

/// The same switch for everyone who holds it.
pub fn switch() -> Arc<AtomicBool> {
    UNOFFICIAL.clone()
}

pub fn allows(unofficial: bool) {
    UNOFFICIAL.store(unofficial, Ordering::Relaxed);
}

pub fn allowed(provider: Provider) -> bool {
    provider.official() || UNOFFICIAL.load(Ordering::Relaxed)
}

/// What a shot asks of whoever makes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wants {
    pub quality: Quality,
    pub seconds: u32,
    /// How many of the cast go with it.
    pub cast: usize,
    pub first: bool,
    pub last: bool,
}

pub fn does(model: &Model, route: &Route, wants: &Wants) -> bool {
    route.makes_length(model, wants.seconds)
        && (wants.cast == 0 || route.cast)
        && (!wants.first || !route.frameless)
        && (!wants.last || model.ends)
}

/// Two sizes with the same name are not always the same to the pixel.
fn as_big(one: &Size, other: &Size) -> bool {
    let pixels = |size: &Size| u64::from(size.wide.0) * u64::from(size.wide.1);
    pixels(one) * 100 >= pixels(other) * 95
}

/// The cheapest of those that can. `costs` says what each asks for this very shot, and at the same price the first of the
/// table stays. A master is for its size, so one that makes it smaller only counts if nobody makes it bigger.
pub fn cheapest(model: &'static Model, wants: &Wants, usable: impl Fn(Provider) -> bool, costs: impl Fn(&Route) -> u64) -> Option<&'static Route> {
    let can: Vec<&'static Route> = model.routes.iter().filter(|route| usable(route.provider) && does(model, route, wants)).collect();
    let big = |route: &&&'static Route| wants.quality == Quality::Draft || can.iter().all(|other| as_big(&route.master, &other.master));
    can.iter().filter(big).min_by_key(|route| costs(route)).copied()
}

/// An official one without a key that would make the same for less, and how much less. Under a cent nothing is said.
pub fn saves(model: &'static Model, wants: &Wants, now: &Route, pays: u64, has_key: impl Fn(Provider) -> bool, costs: impl Fn(&Route) -> u64) -> Option<(Provider, u64)> {
    let others = model.routes.iter().filter(|route| route.provider.official() && !has_key(route.provider) && does(model, route, wants));
    let as_big = others.filter(|route| as_big(route.size(wants.quality), now.size(wants.quality)) || wants.quality == Quality::Draft);
    let (cost, provider) = as_big.map(|route| (costs(route), route.provider)).min_by_key(|(cost, _)| *cost)?;
    let less = pays.checked_sub(cost).filter(|less| *less >= 10_000)?;
    Some((provider, less))
}

/// The same for a still.
pub fn cheapest_still(model: &'static StillModel, usable: impl Fn(&StillRoute) -> bool, costs: impl Fn(&StillRoute) -> u64) -> Option<&'static StillRoute> {
    model.routes.iter().filter(|route| usable(route)).min_by_key(|route| costs(route))
}

#[cfg(test)]
mod tests {
    use super::super::price::listed;
    use super::*;

    const NOW: u64 = 1_798_700_000;

    fn wants(quality: Quality) -> Wants {
        Wants { quality, seconds: 5, cast: 0, first: false, last: false }
    }

    fn chosen(model: &str, wants: Wants, keys: &[Provider]) -> Option<Provider> {
        let model = Model::of(model).unwrap();
        let costs = |route: &Route| listed(route, &wants, NOW);
        cheapest(model, &wants, |provider| keys.contains(&provider), costs).map(|route| route.provider)
    }

    const OFFICIAL: [Provider; 5] = [Provider::Fal, Provider::Runware, Provider::Pika, Provider::Replicate, Provider::Vercel];

    #[test]
    fn each_model_goes_to_whoever_is_cheapest() {
        let both = |model| [Quality::Draft, Quality::Master].map(|quality| chosen(model, wants(quality), &OFFICIAL).unwrap());
        assert_eq!(both("pika-h3-flex"), [Provider::Pika; 2]);
        assert_eq!(both("wan-3.0"), [Provider::Pika; 2]);
        assert_eq!(both("kling-4.5"), [Provider::Replicate; 2]);
        // By the token it is less at Pika, but it can charge more than Runware.
        assert_eq!(both("seedance-2.6"), [Provider::Runware; 2]);
        assert_eq!(both("magi-2"), [Provider::Pika; 2]);
        assert_eq!(both("pixverse-v7"), [Provider::Runware; 2]);
        // While its offer lasts.
        assert_eq!(both("happy-wan"), [Provider::Fal; 2]);
        // At the same price, the first of the table.
        assert_eq!((both("muse-video-2"), both("h3")), ([Provider::Fal; 2], [Provider::Fal; 2]));
    }

    #[test]
    fn a_shot_with_cast_never_goes_where_the_cast_would_be_lost() {
        let cast = Wants { cast: 2, ..wants(Quality::Master) };
        assert_eq!(chosen("kling-4.5", cast, &OFFICIAL), Some(Provider::Fal));
        assert_eq!(chosen("kling-4.5", cast, &[Provider::Replicate, Provider::Pika]), None);
        for model in &super::super::models::MODELS {
            for route in model.routes.iter().filter(|route| does(model, route, &cast)) {
                assert!(route.cast && route.provider != Provider::Replicate, "{}", route.at);
            }
        }
        let frames = Wants { first: true, ..wants(Quality::Draft) };
        assert_eq!(chosen("muse-video-2", frames, &[Provider::Runware, Provider::Kie]), None);
    }

    #[test]
    fn a_master_is_not_made_smaller_to_be_cheaper() {
        let master = wants(Quality::Master);
        assert_eq!(chosen("h3-max-turbo", master, &OFFICIAL), Some(Provider::Fal));
        // With nothing else, it is better than none.
        assert_eq!(chosen("h3-max-turbo", master, &[Provider::Runware]), Some(Provider::Runware));
        // Kling's at Runware is a few pixels short, and is the same size to anyone.
        assert_eq!(chosen("kling-4.5", master, &[Provider::Runware]), Some(Provider::Runware));
    }

    #[test]
    fn what_could_be_saved_is_only_with_an_official_one_without_a_key() {
        let (model, wants) = (Model::of("kling-4.5").unwrap(), wants(Quality::Master));
        let costs = |route: &Route| listed(route, &wants, NOW);
        let fal = model.route(Provider::Fal).unwrap();
        let hint = |keys: &[Provider]| saves(model, &wants, fal, costs(fal), |provider| keys.contains(&provider), costs);
        assert_eq!(hint(&[Provider::Fal]), Some((Provider::Replicate, 245_000)));
        assert_eq!(hint(&[Provider::Fal, Provider::Replicate]), None);
        // The cheapest of all is kie.ai, and it is not said.
        let muse = Model::of("muse-video-2").unwrap();
        let fal = muse.route(Provider::Fal).unwrap();
        assert_eq!(saves(muse, &wants, fal, costs(fal), |provider| provider == Provider::Fal, costs), None);
    }

    #[test]
    fn the_unofficial_one_is_off_until_it_is_turned_on() {
        assert!(!Provider::Kie.official());
        assert_eq!(Provider::ALL.iter().filter(|provider| !provider.official()).count(), 1);
        assert!(!AtomicBool::default().load(Ordering::Relaxed) && OFFICIAL.iter().all(|provider| allowed(*provider)));
        let off = |provider: Provider| provider.official();
        let muse = Model::of("muse-video-2").unwrap();
        let wants = wants(Quality::Draft);
        let pick = |usable: fn(Provider) -> bool| cheapest(muse, &wants, usable, |route| listed(route, &wants, NOW)).unwrap().provider;
        assert_eq!((pick(off), pick(|_| true)), (Provider::Fal, Provider::Kie));
    }
}
