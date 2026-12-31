//! What a rented machine can be set up with: profiles, add-ons and cards, read from `recursos/studio/rigs.json`, which is
//! built into kiri. What could not be checked there is `null`: it is never guessed, and it is said to be not known.
//!
//! `Catalog::sum` is pure: it only adds up what the person has chosen.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::super::price;
use super::lease::per_hour;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Catalog {
    /// The day its figures were looked up, "2026-12-29".
    pub checked: String,
    pub gpus: Vec<Gpu>,
    pub profiles: Vec<Profile>,
    pub addons: Vec<Addon>,
    /// Models to know about that kiri cannot run yet. They are only told of: nothing of them is rented, sent or added up.
    #[serde(default)]
    pub known: Vec<Known>,
    /// The day their figures were looked up.
    #[serde(default)]
    pub known_checked: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Known {
    pub id: String,
    pub name: String,
    pub line: String,
    pub license: String,
    pub size_or_price: String,
    pub link: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Gpu {
    pub id: String,
    pub name: String,
    /// What RunPod calls it. Without it, it cannot be rented.
    pub runpod: Option<String>,
    pub vram_gb: Option<u32>,
    /// "0.89". Text, read with `price::micro_of`: money is never a float.
    pub usd_per_hour: Option<String>,
    pub source: Option<String>,
}

impl Gpu {
    pub fn per_hour_micro(&self) -> Option<u64> {
        self.usd_per_hour.as_deref().and_then(price::micro_of).filter(|micro| *micro > 0)
    }
}

/// Whether what is made with it may be sold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Commercial {
    Yes,
    Conditions,
    No,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Weight {
    pub name: String,
    pub repo: String,
    pub gb: Option<f64>,
    pub license: Option<String>,
    /// Its terms have to be accepted at Hugging Face before it can be downloaded.
    pub gated: Option<bool>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub line: String,
    pub weights: Vec<Weight>,
    pub min_vram_gb: Option<u32>,
    /// Room for what it makes and works with, on top of the weights.
    pub disk_extra_gb: Option<u32>,
    pub prep_minutes: Option<u32>,
    pub commercial: Option<Commercial>,
    pub license_note: Option<String>,
    /// The memory a card of the person's own needs for it. Null if it is not made there.
    pub local_vram_gb: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Addon {
    pub id: String,
    pub name: String,
    pub line: String,
    pub gb: Option<f64>,
    pub min_vram_gb: Option<u32>,
    pub prep_minutes: Option<u32>,
    pub license: Option<String>,
    pub commercial: Option<Commercial>,
    pub license_note: Option<String>,
    /// The profiles it goes with.
    pub for_profiles: Vec<String>,
    /// "repo": the person writes a Hugging Face repository for it.
    pub asks_for: Option<String>,
    pub source: Option<String>,
}

impl Addon {
    pub fn asks_for_repo(&self) -> bool {
        self.asks_for.as_deref() == Some("repo")
    }

    pub fn goes_with(&self, profile: &str) -> bool {
        self.for_profiles.iter().any(|one| one == profile)
    }
}

/// What the person has chosen. Kept in the project's list, so it is only names: it may come from somebody else's project.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rig {
    #[serde(default)]
    pub profile: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub addons: BTreeSet<String>,
    /// "org/name" at Hugging Face, for the add-on that asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// The card the person chose. None lets the cheapest that fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
}

/// Something of the sum that the person has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// No profile is chosen, or one that is not in the list.
    NoProfile,
    /// The add-on does not go with the profile, or is not in the list: it is not counted. Its name.
    NotForProfile(String),
    /// The add-on asks for a repository, and none is written that could be one. Its name.
    NoRepo(String),
    /// No card of the list has the memory and a price.
    NoCard,
    /// The chosen card has not the memory, or is not in the list: another is taken. Its name.
    CardTooSmall(String),
    /// Weights whose terms have to be accepted at Hugging Face. The repository.
    Gated(String),
    /// Something chosen is not in the list. It is not named: the name comes from the project's file.
    NotInList,
}

impl Notice {
    pub fn said(&self) -> String {
        let said = match self {
            Self::NoProfile => t!("rig_engine.no_profile"),
            Self::NotForProfile(name) => t!("rig_engine.not_for_profile", name = name),
            Self::NoRepo(name) => t!("rig_engine.no_repo", name = name),
            Self::NoCard => t!("rig_engine.no_card"),
            Self::CardTooSmall(name) => t!("rig_engine.card_too_small", name = name),
            Self::Gated(repo) => t!("rig_engine.gated", repo = repo),
            Self::NotInList => t!("rig_engine.not_in_list"),
        };
        said.into_owned()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sum<'a> {
    /// Weights, add-ons and room to work, up to the whole gigabyte. At least this much if `unknown` is not empty.
    pub disk_gb: u32,
    /// Once, when the machine is set up.
    pub prep_minutes: u32,
    /// The highest of its parts, not their sum: they run one after another.
    pub min_vram_gb: u32,
    pub gpu: Option<&'a Gpu>,
    /// What an hour costs: the card and the disk. The card alone is `gpu.per_hour_micro()`.
    pub per_hour_micro: Option<u64>,
    /// The strictest of its parts. None if one of them is not known and none says no.
    pub commercial: Option<Commercial>,
    pub notices: Vec<Notice>,
    /// The names of the parts of which some figure is not known.
    pub unknown: Vec<String>,
}

/// "org/name", as Hugging Face writes a repository.
pub fn is_repo(written: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part.len() <= 96
            && !part.starts_with(['.', '-'])
            && part.bytes().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, b'-' | b'_' | b'.'))
    };
    written.split_once('/').is_some_and(|(org, name)| part(org) && part(name))
}

impl Catalog {
    pub fn built_in() -> &'static Catalog {
        static BUILT_IN: OnceLock<Catalog> = OnceLock::new();
        // A test reads it whole.
        BUILT_IN.get_or_init(|| {
            serde_json::from_str(include_str!("../../../recursos/studio/rigs.json")).expect("catalog")
        })
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn addon(&self, id: &str) -> Option<&Addon> {
        self.addons.iter().find(|addon| addon.id == id)
    }

    pub fn gpu(&self, id: &str) -> Option<&Gpu> {
        self.gpus.iter().find(|gpu| gpu.id == id)
    }

    pub fn sum(&self, rig: &Rig) -> Sum<'_> {
        let mut sum = Sum {
            disk_gb: 0,
            prep_minutes: 0,
            min_vram_gb: 0,
            gpu: None,
            per_hour_micro: None,
            commercial: None,
            notices: vec![],
            unknown: vec![],
        };
        let Some(profile) = self.profile(&rig.profile) else {
            sum.notices.push(Notice::NoProfile);
            return sum;
        };
        // In hundredths of a gigabyte, so that adding them does not leave a crumb that rounds up to one more.
        let (mut disk, mut licenses) = (0_u64, vec![]);
        let hundredths = |gb: f64| (gb.clamp(0., 1e6) * 100.).round() as u64;
        {
            let mut known = profile.disk_extra_gb.is_some() && profile.prep_minutes.is_some() && profile.min_vram_gb.is_some();
            disk += u64::from(profile.disk_extra_gb.unwrap_or(0)) * 100;
            for weight in &profile.weights {
                known &= weight.gb.is_some();
                disk += weight.gb.map_or(0, hundredths);
                if weight.gated == Some(true) && !sum.notices.contains(&Notice::Gated(weight.repo.clone())) {
                    sum.notices.push(Notice::Gated(weight.repo.clone()));
                }
            }
            if !known {
                sum.unknown.push(profile.name.clone());
            }
            sum.prep_minutes = profile.prep_minutes.unwrap_or(0);
            sum.min_vram_gb = profile.min_vram_gb.unwrap_or(0);
            licenses.push(profile.commercial);
        }
        for id in &rig.addons {
            let Some(addon) = self.addon(id).filter(|addon| addon.goes_with(&profile.id)) else {
                let not = self.addon(id).map_or(Notice::NotInList, |addon| Notice::NotForProfile(addon.name.clone()));
                if !sum.notices.contains(&not) {
                    sum.notices.push(not);
                }
                continue;
            };
            disk += addon.gb.map_or(0, hundredths);
            sum.prep_minutes = sum.prep_minutes.saturating_add(addon.prep_minutes.unwrap_or(0));
            sum.min_vram_gb = sum.min_vram_gb.max(addon.min_vram_gb.unwrap_or(0));
            licenses.push(addon.commercial);
            let repo = rig.repo.as_deref().filter(|repo| addon.asks_for_repo() && is_repo(repo));
            if addon.asks_for_repo() && repo.is_none() {
                sum.notices.push(Notice::NoRepo(addon.name.clone()));
            }
            if addon.gb.is_none() || addon.prep_minutes.is_none() || addon.min_vram_gb.is_none() {
                sum.unknown.push(repo.map_or_else(|| addon.name.clone(), str::to_string));
            }
        }
        sum.disk_gb = u32::try_from(disk.div_ceil(100)).unwrap_or(u32::MAX);
        sum.commercial = match licenses.iter().flatten().max() {
            Some(Commercial::No) => Some(Commercial::No),
            strictest if licenses.iter().all(Option::is_some) => strictest.copied(),
            _ => None,
        };
        // A part whose memory is not known does not stop a card from being named: `unknown` says which it is.
        let needed = profile.min_vram_gb.map(|_| sum.min_vram_gb);
        let fits = |gpu: &Gpu| needed.is_some_and(|needed| gpu.vram_gb.is_some_and(|has| has >= needed));
        let cheapest = self
            .gpus
            .iter()
            .filter(|gpu| fits(gpu) && gpu.runpod.is_some())
            .filter_map(|gpu| Some((gpu.per_hour_micro()?, gpu)))
            .min_by_key(|(micro, _)| *micro)
            .map(|(_, gpu)| gpu);
        let chosen = rig.gpu.as_deref().map(|id| (id, self.gpu(id).filter(|gpu| fits(gpu))));
        if let Some((id, None)) = chosen {
            sum.notices.push(self.gpu(id).map_or(Notice::NotInList, |gpu| Notice::CardTooSmall(gpu.name.clone())));
        }
        sum.gpu = chosen.and_then(|(_, gpu)| gpu).or(cheapest);
        if sum.gpu.is_none() {
            sum.notices.push(Notice::NoCard);
        }
        sum.per_hour_micro = sum.gpu.and_then(Gpu::per_hour_micro).map(|card| per_hour(card, sum.disk_gb));
        sum
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn small() -> Catalog {
        let gpu = |id: &str, vram: u32, price: &str| json!({"id": id, "name": id, "runpod": id, "vram_gb": vram, "usd_per_hour": price, "source": null});
        let profile = |id: &str, gb: f64, vram: u32, commercial: &str| {
            json!({"id": id, "name": id, "line": "x", "weights": [{"name": "w", "repo": "org/w", "gb": gb, "license": null, "gated": id == "locked", "source": null}],
                "min_vram_gb": vram, "disk_extra_gb": 20, "prep_minutes": 7, "commercial": commercial, "license_note": null, "local_vram_gb": null})
        };
        let addon = |id: &str, gb: Option<f64>, vram: Option<u32>, asks: Option<&str>| {
            json!({"id": id, "name": id, "line": "x", "gb": gb, "min_vram_gb": vram, "prep_minutes": gb.map(|_| 2), "license": null,
                "commercial": gb.map(|_| "yes"), "license_note": null, "for_profiles": ["film"], "asks_for": asks, "source": null})
        };
        serde_json::from_value(json!({
            "checked": "2026-12-29",
            "gpus": [gpu("big", 80, "2.09"), gpu("mid", 48, "0.59"), gpu("small", 24, "0.89")],
            "profiles": [profile("film", 38.1, 24, "conditions"), profile("locked", 1.0, 100, "yes")],
            "addons": [addon("upscaler", Some(8.84), Some(48), None), addon("mine", None, None, Some("repo"))],
        }))
        .unwrap()
    }

    fn rig(profile: &str, addons: &[&str]) -> Rig {
        Rig { profile: profile.into(), addons: addons.iter().map(|one| one.to_string()).collect(), ..Rig::default() }
    }

    #[test]
    fn disk_and_minutes_add_up_and_memory_is_the_highest_of_the_parts() {
        let catalog = small();
        let sum = catalog.sum(&rig("film", &["upscaler"]));
        // 38.1 + 20 + 8.84, up to the whole gigabyte.
        assert_eq!((sum.disk_gb, sum.prep_minutes, sum.min_vram_gb), (67, 9, 48));
        assert_eq!((sum.gpu.unwrap().id.as_str(), sum.per_hour_micro), ("mid", Some(599_306)), "the cheapest that fits, with its disk");
        assert_eq!((sum.commercial, sum.unknown.len()), (Some(Commercial::Conditions), 0));
        assert!(sum.notices.is_empty(), "{:?}", sum.notices);
    }

    #[test]
    fn the_chosen_card_stays_only_if_it_fits() {
        let catalog = small();
        let with = |addons: &[&str], gpu: &str| {
            let sum = catalog.sum(&Rig { gpu: Some(gpu.into()), ..rig("film", addons) });
            (sum.gpu.unwrap().id.clone(), sum.notices)
        };
        assert_eq!(with(&[], "big"), ("big".into(), vec![]));
        assert_eq!(with(&["upscaler"], "small"), ("mid".into(), vec![Notice::CardTooSmall("small".into())]));
        assert_eq!(with(&[], "nothing").1, vec![Notice::NotInList], "what the file says is not said back");
    }

    #[test]
    fn what_is_not_known_is_said_and_not_made_up() {
        let catalog = small();
        let mine = |repo: Option<&str>| {
            let sum = catalog.sum(&Rig { repo: repo.map(Into::into), ..rig("film", &["mine"]) });
            (sum.unknown, sum.notices, sum.commercial)
        };
        assert_eq!(mine(Some("someone/style")), (vec!["someone/style".into()], vec![], None));
        for bad in [None, Some("nothing"), Some("../x"), Some("a/b/c"), Some("https://evil.example/x")] {
            assert_eq!(mine(bad), (vec!["mine".into()], vec![Notice::NoRepo("mine".into())], None), "{bad:?}");
        }
    }

    #[test]
    fn what_does_not_go_with_the_profile_is_not_counted_and_no_card_is_said() {
        let catalog = small();
        let sum = catalog.sum(&rig("locked", &["upscaler", "gone"]));
        assert_eq!((sum.disk_gb, sum.min_vram_gb, sum.gpu, sum.per_hour_micro), (21, 100, None, None));
        let said = [Notice::Gated("org/w".into()), Notice::NotInList, Notice::NotForProfile("upscaler".into()), Notice::NoCard];
        assert_eq!(sum.notices, said);
        assert_eq!(catalog.sum(&Rig::default()).notices, [Notice::NoProfile]);
    }

    #[test]
    fn the_built_in_catalog_is_whole() {
        let catalog = Catalog::built_in();
        assert!(!catalog.profiles.is_empty() && !catalog.gpus.is_empty());
        let mut ids = BTreeSet::new();
        let all = catalog.gpus.iter().map(|one| &one.id);
        for id in all.chain(catalog.profiles.iter().map(|one| &one.id)).chain(catalog.addons.iter().map(|one| &one.id)) {
            assert!(!id.is_empty() && ids.insert(id.clone()), "twice: {id}");
        }
        for model in &catalog.known {
            assert!(!model.id.is_empty() && ids.insert(model.id.clone()), "twice: {}", model.id);
            let said = [&model.name, &model.line, &model.license, &model.size_or_price];
            assert!(said.iter().all(|text| !text.is_empty()) && model.link.starts_with("https://"), "{}", model.id);
        }
        assert!(!catalog.known.is_empty() && !catalog.known_checked.is_empty());
        for gpu in &catalog.gpus {
            if let Some(written) = &gpu.usd_per_hour {
                assert!(price::micro_of(written).is_some_and(|micro| micro > 0), "{}: {written}", gpu.id);
            }
        }
        for addon in &catalog.addons {
            assert!(!addon.for_profiles.is_empty(), "{}", addon.id);
            for profile in &addon.for_profiles {
                assert!(catalog.profile(profile).is_some(), "{}: {profile}", addon.id);
            }
        }
        for profile in &catalog.profiles {
            let sum = catalog.sum(&Rig { profile: profile.id.clone(), ..Rig::default() });
            assert!(sum.gpu.is_some_and(|gpu| gpu.runpod.is_some()) && sum.per_hour_micro.is_some(), "no card for {}", profile.id);
        }
    }
}
