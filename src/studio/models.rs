//! The video models Lup offers, and what each one allows at each provider. Checked on December 29, 2026 against Runware's
//! published schemas, and on December 31, 2026 against fal's own page of each model
//! (https://fal.ai/models/<endpoint>/llms.txt): if something changes there, it is changed here with its date.
//!
//! No provider promises that the same seed gives the same clip at another size: a master is a new take that starts from
//! the same place, and the window says so. Some models take no seed at all, and then the window says that instead.
//!
//! Not here, though asked for: Pika H3 Flex, which fal does not have, and H3 Max's 3d-to-video, which starts from a video
//! made in Blender and published at an address, and a shot starts from pictures.

use std::borrow::Cow;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Fal,
    Runware,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::Fal, Self::Runware];

    pub fn name(self) -> &'static str {
        match self {
            Self::Fal => "fal.ai",
            Self::Runware => "Runware",
        }
    }

    /// Under which its key is kept in Windows' Credential Manager.
    pub fn key_id(self) -> &'static str {
        match self {
            Self::Fal => "studio-fal",
            Self::Runware => "studio-runware",
        }
    }

    /// Where the person gets a key and adds credit.
    pub fn keys_page(self) -> &'static str {
        match self {
            Self::Fal => "https://fal.ai/dashboard/keys",
            Self::Runware => "https://runware.ai/dashboard",
        }
    }
}

/// A draft is for finding the shot, cheaply. A master is asked for with the same words, pictures and seed, at full size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Draft,
    Master,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Wide,
    Tall,
}

/// What a second costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rate {
    /// The label of the rate on the provider's live rate card.
    Card(&'static str),
    /// In millionths of a dollar, as its page said on the date above. It is only for when fal cannot be asked, as when there is
    /// no key yet.
    Written(u64),
}

/// One of the sizes a model makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// As the person reads it, and as Runware is asked for it.
    pub name: &'static str,
    /// Of a wide clip. A tall one is the same on its side.
    pub wide: (u32, u32),
    pub rate: Rate,
}

impl Size {
    pub fn pixels(&self, shape: Shape) -> (u32, u32) {
        match shape {
            Shape::Wide => self.wide,
            Shape::Tall => (self.wide.1, self.wide.0),
        }
    }
}

/// How a model is run at one provider.
#[derive(Debug)]
pub struct Route {
    pub provider: Provider,
    /// Runware's name for the model, or the owner and app at fal.
    pub at: &'static str,
    /// The model's name in the address of Runware's schema, where its rate card is.
    pub card: &'static str,
    pub draft: Size,
    pub master: Size,
    /// Whether it takes pictures of the cast here.
    pub cast: bool,
    /// How many of the cast come with the price, and what each one more adds, in millionths of a dollar. None where they
    /// cost nothing, and where the rate card says it.
    pub dearer_cast: Option<(usize, u64)>,
}

impl Route {
    pub fn size(&self, quality: Quality) -> &Size {
        match quality {
            Quality::Draft => &self.draft,
            Quality::Master => &self.master,
        }
    }

    /// Whether it makes one size only, and so there is no draft to tell from a master.
    pub fn one_size(&self) -> bool {
        self.draft == self.master
    }
}

/// How the prompt names the picture number so many of the cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// "Image 1"
    Words,
    /// "@Image1"
    At,
}

#[derive(Debug)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub shortest: u32,
    pub longest: u32,
    pub step: u32,
    /// In letters.
    pub longest_prompt: usize,
    pub naming: Naming,
    /// It rewrites the words by itself, and there is no way to tell it not to. The others are told not to.
    pub rewrites: bool,
    /// It takes a seed. Without one, asking for the same again gives something else.
    pub seeded: bool,
    /// It takes a picture to end on, beside the one to start from.
    pub ends: bool,
    pub routes: &'static [Route],
}

/// From here on the window warns before the button: in millionths of a dollar, a second of video and a still.
pub const DEAR_SECOND: u64 = 333_000;
pub const DEAR_STILL: u64 = 100_000;

/// Most pictures of the cast in one shot: what every model that takes them allows.
pub const MOST_CAST: usize = 9;

const fn card(name: &'static str, wide: (u32, u32), label: &'static str) -> Size {
    Size { name, wide, rate: Rate::Card(label) }
}

const fn written(name: &'static str, wide: (u32, u32), micro: u64) -> Size {
    Size { name, wide, rate: Rate::Written(micro) }
}

/// The way to a model at fal.
const fn fal(at: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    Route { provider: Provider::Fal, at, card: "", draft, master, cast, dearer_cast: None }
}

pub static MODELS: [Model; 12] = [
    Model {
        id: "wan-3.0",
        name: "Wan 3.0",
        shortest: 2,
        longest: 30,
        step: 1,
        longest_prompt: 20_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        routes: &[
            Route {
                provider: Provider::Fal,
                at: "alibaba/wan-3.0",
                card: "",
                draft: written("480p", (832, 480), 50_000),
                master: written("1080p", (1920, 1080), 200_000),
                cast: true,
                dearer_cast: None,
            },
            Route {
                provider: Provider::Runware,
                at: "alibaba:wan@3.0",
                card: "alibaba-wan3-0",
                draft: card("480p", (832, 480), "480p"),
                master: card("1080p", (1920, 1080), "1080p"),
                cast: true,
                dearer_cast: None,
            },
        ],
    },
    Model {
        id: "kling-4.5",
        name: "Kling 4.5 Preview",
        shortest: 3,
        longest: 45,
        step: 1,
        // Fifty-two thousand in English, and this many in other alphabets.
        longest_prompt: 22_000,
        naming: Naming::At,
        rewrites: false,
        seeded: false,
        ends: true,
        routes: &[fal("kling/v4.5-preview", written("480p", (832, 480), 66_000), written("1080p", (1920, 1080), 246_000), true)],
    },
    Model {
        id: "muse-video-2",
        name: "Muse Video 2",
        shortest: 4,
        longest: 30,
        step: 1,
        longest_prompt: 31_964,
        naming: Naming::At,
        rewrites: false,
        seeded: false,
        ends: false,
        routes: &[fal("meta/muse-video-2", written("720p", (1280, 720), 80_000), written("720p", (1280, 720), 80_000), true)],
    },
    Model {
        id: "h3",
        name: "MiniMax H3",
        shortest: 5,
        longest: 15,
        step: 1,
        longest_prompt: 50_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        routes: &[Route {
            // 2K is made out of a clip at 768p, so a draft at that size is the closest to it.
            dearer_cast: Some((5, 80_000)),
            ..fal("minimax/h3", written("768p", (1344, 768), 60_000), written("2K", (2560, 1440), 130_000), true)
        }],
    },
    Model {
        id: "h3-max",
        name: "MiniMax H3 Max",
        shortest: 5,
        longest: 15,
        step: 1,
        longest_prompt: 50_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        // It takes the cast, but charges for what the pictures weigh, and that cannot be known beforehand.
        routes: &[fal("minimax/h3-max", written("768p", (1344, 768), 80_000), written("1080p", (1920, 1080), 160_000), false)],
    },
    Model {
        id: "pixverse-v7",
        name: "PixVerse V7",
        shortest: 3,
        longest: 60,
        step: 1,
        longest_prompt: 20_000,
        naming: Naming::At,
        rewrites: false,
        seeded: true,
        ends: false,
        routes: &[fal("pixverse/v7", written("480p", (832, 480), 35_520), written("1080p", (1920, 1080), 142_080), true)],
    },
    Model {
        id: "happy-wan",
        name: "HappyWan",
        shortest: 2,
        longest: 45,
        step: 1,
        longest_prompt: 25_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: false,
        ends: true,
        // At half this price until January 14, 2027: fal says it when it is asked, and this is for afterwards too.
        routes: &[fal("alibaba/happy-wan", written("480p", (832, 480), 50_000), written("1080p", (1920, 1080), 200_000), true)],
    },
    Model {
        id: "magi-2",
        name: "MAGI-2",
        shortest: 4,
        longest: 30,
        step: 1,
        longest_prompt: 15_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        // It takes the cast, but its page does not say how the words are to name each picture.
        routes: &[fal("sand-ai/magi-2", written("1080p", (1920, 1080), 100_000), written("1080p", (1920, 1080), 100_000), false)],
    },
    Model {
        id: "seedance-2.6",
        name: "Seedance 2.6",
        shortest: 4,
        longest: 30,
        step: 1,
        longest_prompt: 50_000,
        naming: Naming::At,
        rewrites: false,
        seeded: false,
        ends: true,
        // Its page gives the price by the token: width x height x 24 / 1024 of them a second, at $0.0234 a thousand at 720p
        // and $0.0256 at 1080p.
        routes: &[fal("bytedance/seedance-2.6", written("720p", (1280, 720), 505_440), written("1080p", (1920, 1080), 1_244_160), true)],
    },
    Model {
        id: "h3-max-turbo",
        name: "MiniMax H3 Max Turbo",
        shortest: 5,
        longest: 15,
        step: 1,
        longest_prompt: 7_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        routes: &[
            Route {
                provider: Provider::Fal,
                at: "minimax/h3-max-turbo",
                card: "",
                draft: written("480p", (832, 480), 25_000),
                master: written("1080p", (1920, 1080), 80_000),
                // It takes them, but charges for what they weigh, and that cannot be known beforehand.
                cast: false,
                dearer_cast: None,
            },
            Route {
                provider: Provider::Runware,
                at: "minimax:h3@max-turbo",
                card: "minimax-h3-max-turbo",
                draft: card("480p", (832, 480), "480p"),
                master: card("768p", (1344, 768), "768p"),
                cast: false,
                dearer_cast: None,
            },
        ],
    },
    Model {
        id: "seedance-2.6-flash",
        name: "Seedance 2.6 Flash",
        shortest: 4,
        longest: 30,
        step: 1,
        longest_prompt: 50_000,
        naming: Naming::At,
        rewrites: false,
        seeded: true,
        ends: true,
        routes: &[Route {
            provider: Provider::Runware,
            at: "bytedance:seedance@2.6-flash",
            card: "bytedance-seedance-2-6-flash",
            draft: card("720p", (1280, 720), "Text/Image to Video · 720p"),
            master: card("1080p", (1920, 1080), "Text/Image to Video · 1080p"),
            cast: true,
            dearer_cast: None,
        }],
    },
    Model {
        id: "veo-3.1-fast",
        name: "Veo 3.1 Fast",
        shortest: 4,
        longest: 8,
        step: 2,
        longest_prompt: 3_000,
        naming: Naming::Words,
        rewrites: true,
        seeded: true,
        ends: true,
        routes: &[Route {
            provider: Provider::Runware,
            at: "google:3@3",
            card: "google-veo-3-1-fast",
            draft: card("720p", (1280, 720), "720p · with audio"),
            master: card("1080p", (1920, 1080), "1080p · with audio"),
            cast: false,
            dearer_cast: None,
        }],
    },
];

impl Model {
    /// What it is best at, in a few words.
    pub fn hint(&self) -> Cow<'static, str> {
        match self.id {
            "wan-3.0" => t!("studio.hint.wan"),
            "kling-4.5" => t!("studio.hint.kling"),
            "muse-video-2" => t!("studio.hint.muse_video"),
            "h3" => t!("studio.hint.h3"),
            "h3-max" => t!("studio.hint.h3_max"),
            "h3-max-turbo" => t!("studio.hint.h3_turbo"),
            "pixverse-v7" => t!("studio.hint.pixverse"),
            "happy-wan" => t!("studio.hint.happy_wan"),
            "magi-2" => t!("studio.hint.magi"),
            "seedance-2.6" => t!("studio.hint.seedance"),
            "seedance-2.6-flash" => t!("studio.hint.seedance_flash"),
            "veo-3.1-fast" => t!("studio.hint.veo"),
            _ => Cow::Borrowed(""),
        }
    }

    /// None for one that a newer Lup wrote down.
    pub fn of(id: &str) -> Option<&'static Self> {
        MODELS.iter().find(|model| model.id == id)
    }

    pub fn route(&self, provider: Provider) -> Option<&'static Route> {
        self.routes.iter().find(|route| route.provider == provider)
    }

    pub fn lengths(&self) -> impl Iterator<Item = u32> + use<> {
        (self.shortest..=self.longest).step_by(self.step as usize)
    }

    /// The nearest it makes. Of two as near, the shorter, which costs less.
    pub fn nearest_length(&self, seconds: u32) -> u32 {
        self.lengths().min_by_key(|length| length.abs_diff(seconds)).unwrap_or(self.shortest)
    }
}

// ---------------------------------------------------------------------------------------------
// Still pictures. Only at fal.ai. The endpoints, what each is sent and the prices are from fal's own page of each model
// (https://fal.ai/models/<endpoint>/llms.txt), read on December 31, 2026.

/// Which fields a still model is asked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Flux,
    Qwen,
    Muse,
    Banana,
    /// With the quality it is asked for, which is most of its price.
    Gpt(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    #[serde(rename = "1k")]
    One,
    #[serde(rename = "2k")]
    Two,
}

impl Resolution {
    pub fn name(self) -> &'static str {
        match self {
            Self::One => "1k",
            Self::Two => "2k",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aspect {
    Wide,
    Tall,
    Square,
    Landscape,
    Portrait,
}

impl Aspect {
    pub const ALL: [Self; 5] = [Self::Wide, Self::Tall, Self::Square, Self::Landscape, Self::Portrait];

    pub fn name(self) -> &'static str {
        match self {
            Self::Wide => "16:9",
            Self::Tall => "9:16",
            Self::Square => "1:1",
            Self::Landscape => "4:3",
            Self::Portrait => "3:4",
        }
    }

    /// For a model that is asked in pixels. At 2K no side is over 2048, so that the picture can be given back to it.
    pub fn pixels(self, resolution: Resolution) -> (u32, u32) {
        let (one, two) = match self {
            Self::Wide => ((1344, 768), (2048, 1152)),
            Self::Tall => ((768, 1344), (1152, 2048)),
            Self::Square => ((1024, 1024), (2048, 2048)),
            Self::Landscape => ((1152, 864), (2048, 1536)),
            Self::Portrait => ((864, 1152), (1536, 2048)),
        };
        if resolution == Resolution::One { one } else { two }
    }
}

#[derive(Debug)]
pub struct StillModel {
    pub id: &'static str,
    pub name: &'static str,
    /// The owner and app at fal: what a job is asked about under, once sent.
    pub app: &'static str,
    /// What goes after the app to make one from words alone, and from pictures too. Nothing, if it is the app itself. None
    /// for one that only changes a picture.
    pub from_words: Option<&'static str>,
    pub from_pictures: &'static str,
    /// What one costs at 1K and at 2K, in millionths of a dollar.
    pub micro: [u64; 2],
    /// What each picture it starts from adds.
    pub micro_per_reference: u64,
    /// What every thousand letters begun add, where the words are charged by the token: at two letters each, as some
    /// alphabets need.
    pub micro_per_thousand_letters: u64,
    pub family: Family,
    /// In letters. None where its page gives no limit.
    pub longest_prompt: Option<usize>,
}

/// What every one of them takes.
pub const MOST_REFERENCES: usize = 10;

pub static STILL_MODELS: [StillModel; 8] = [
    StillModel {
        id: "flux-3.1",
        name: "FLUX 3.1 Image Quality",
        app: "blackforestlabs/flux-3.1",
        from_words: Some("text-to-image"),
        from_pictures: "edit-image",
        micro: [30_000, 60_000],
        micro_per_reference: 0,
        micro_per_thousand_letters: 0,
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "flux-3.1-fast",
        name: "FLUX 3.1 Image Fast",
        app: "blackforestlabs/flux-3.1",
        from_words: Some("fast/text-to-image"),
        from_pictures: "fast/edit-image",
        micro: [15_000, 40_000],
        micro_per_reference: 0,
        micro_per_thousand_letters: 0,
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "flux-3-edit",
        name: "FLUX 3 Image Edit",
        app: "blackforestlabs/flux-3",
        from_words: None,
        from_pictures: "edit-image",
        micro: [48_000, 100_000],
        micro_per_reference: 0,
        micro_per_thousand_letters: 0,
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "qwen-image-3.5",
        name: "Qwen Image 3.5",
        app: "alibaba/qwen-image-3.5",
        from_words: Some("text-to-image"),
        from_pictures: "edit",
        micro: [12_000, 24_000],
        micro_per_reference: 8_000,
        micro_per_thousand_letters: 0,
        family: Family::Qwen,
        longest_prompt: Some(5_000),
    },
    StillModel {
        id: "muse-image-2",
        name: "Muse Image 2",
        app: "meta/muse-image-2",
        from_words: Some(""),
        from_pictures: "edit",
        micro: [10_000, 10_000],
        micro_per_reference: 0,
        micro_per_thousand_letters: 0,
        family: Family::Muse,
        longest_prompt: None,
    },
    StillModel {
        id: "nano-banana-3",
        name: "Nano Banana 3",
        app: "google/nano-banana-3",
        from_words: Some(""),
        from_pictures: "edit",
        // By the token at fal: $35.294 a million, and Google counts 1,120 for a picture at 1K and 1,680 at 2K. With a
        // thousand more, at $8.823 a million, for what it thinks, and as many for each picture as one of its own.
        micro: [49_000, 69_000],
        micro_per_reference: 2_000,
        micro_per_thousand_letters: 1_000,
        family: Family::Banana,
        longest_prompt: Some(50_000),
    },
    StillModel {
        id: "gpt-image-2.6-flare",
        name: "GPT Image 2.6 Flare, high",
        app: "openai/gpt-image-2.6",
        from_words: Some("flare/text-to-image"),
        from_pictures: "flare/edit",
        // By the token. These are of the square, the dearest shape, from the table at the foot of its page, and a thousand
        // tokens more, $0.01, for what it thinks. The pictures to start from go by what they weigh: a thousand tokens each in
        // the page's own example.
        micro: [63_000, 118_000],
        micro_per_reference: 8_000,
        micro_per_thousand_letters: 2_500,
        family: Family::Gpt("high"),
        longest_prompt: Some(32_000),
    },
    StillModel {
        id: "gpt-image-2.6-sunburst",
        name: "GPT Image 2.6 Sunburst, max",
        app: "openai/gpt-image-2.6",
        from_words: Some("sunburst/text-to-image"),
        from_pictures: "sunburst/edit",
        // From the same table, with the same added.
        micro: [221_000, 439_000],
        micro_per_reference: 8_000,
        micro_per_thousand_letters: 2_500,
        family: Family::Gpt("max"),
        longest_prompt: Some(32_000),
    },
];

impl StillModel {
    /// What it is best at, in a few words.
    pub fn hint(&self) -> Cow<'static, str> {
        match self.id {
            "flux-3.1" => t!("studio.hint.flux"),
            "flux-3.1-fast" => t!("studio.hint.flux_fast"),
            "flux-3-edit" => t!("studio.hint.flux_edit"),
            "qwen-image-3.5" => t!("studio.hint.qwen"),
            "muse-image-2" => t!("studio.hint.muse_image"),
            "nano-banana-3" => t!("studio.hint.banana"),
            "gpt-image-2.6-flare" => t!("studio.hint.gpt_flare"),
            "gpt-image-2.6-sunburst" => t!("studio.hint.gpt_sunburst"),
            _ => Cow::Borrowed(""),
        }
    }

    /// None for one that a newer Lup wrote down.
    pub fn of(id: &str) -> Option<&'static Self> {
        STILL_MODELS.iter().find(|model| model.id == id)
    }

    /// Whether it can leave the background of a picture see-through.
    pub fn transparent(&self) -> bool {
        matches!(self.family, Family::Qwen | Family::Banana | Family::Gpt(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_smaller_and_never_dearer_than_its_master() {
        for route in MODELS.iter().flat_map(|model| model.routes) {
            if route.one_size() {
                continue;
            }
            assert!(route.draft.wide.0 < route.master.wide.0, "{}", route.at);
            if let (Rate::Written(draft), Rate::Written(master)) = (route.draft.rate, route.master.rate) {
                assert!(draft < master, "{}", route.at);
            }
        }
    }

    #[test]
    fn the_length_moves_to_the_nearest_and_cheaper() {
        let veo = Model::of("veo-3.1-fast").unwrap();
        assert_eq!(veo.lengths().collect::<Vec<_>>(), [4, 6, 8]);
        assert_eq!([1, 5, 7, 30].map(|seconds| veo.nearest_length(seconds)), [4, 4, 6, 8]);
    }

    #[test]
    fn every_model_says_what_it_is_best_at_and_is_there_once() {
        let hints = MODELS.iter().map(|model| (model.id, model.hint())).chain(STILL_MODELS.iter().map(|model| (model.id, model.hint())));
        let mut seen = std::collections::HashSet::new();
        for (id, hint) in hints {
            assert!((2..=6).contains(&hint.split_whitespace().count()) && !hint.contains("studio."), "{id}: {hint}");
            assert!(seen.insert(id), "{id} is there twice");
        }
    }

    #[test]
    fn a_model_of_another_version_is_not_an_error() {
        assert!(Model::of("something-from-2028").is_none());
    }
}
