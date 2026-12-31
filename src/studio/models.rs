//! The video models kiri offers, and what each one allows at each provider. Checked on December 29, 2026 against Runware's
//! published schemas, and on December 31, 2026 against fal's own page of each model
//! (https://fal.ai/models/<endpoint>/llms.txt): if something changes there, it is changed here with its date.
//!
//! No provider promises that the same seed gives the same clip at another size: a master is a new take that starts from
//! the same place, and the window says so. Some models take no seed at all, and then the window says that instead.
//!
//! The same day, for the others: Pika's public catalogue (https://api.dev.pika.art/catalog/apis), Replicate's and Vercel's
//! pages, Runware's rate cards and kie.ai's own price list. Which of them makes a shot is chosen in `choose`.
//!
//! Not here, though asked for: H3 Max's 3d-to-video, which starts from a video made in Blender and published at an address,
//! and a shot starts from pictures. Nor GPT Image 2.6 Flare and Sunburst at kie.ai: they go by the token there, and nothing
//! says beforehand what one would cost.

use std::borrow::Cow;

use rust_i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Fal,
    Runware,
    Pika,
    Replicate,
    /// Vercel's AI Gateway. Only for stills.
    Vercel,
    /// A reseller. It is not used unless the person turns it on: see `choose`.
    Kie,
}

impl Provider {
    pub const ALL: [Self; 6] = [Self::Fal, Self::Runware, Self::Pika, Self::Replicate, Self::Vercel, Self::Kie];

    pub fn name(self) -> &'static str {
        match self {
            Self::Fal => "fal.ai",
            Self::Runware => "Runware",
            Self::Pika => "Pika",
            Self::Replicate => "Replicate",
            Self::Vercel => "Vercel AI Gateway",
            Self::Kie => "kie.ai",
        }
    }

    /// Under which its key is kept in Windows' Credential Manager.
    pub fn key_id(self) -> &'static str {
        match self {
            Self::Fal => "studio-fal",
            Self::Runware => "studio-runware",
            Self::Pika => "studio-pika",
            Self::Replicate => "studio-replicate",
            Self::Vercel => "studio-vercel",
            Self::Kie => "studio-kie",
        }
    }

    /// Where the person gets a key and adds credit.
    pub fn keys_page(self) -> &'static str {
        match self {
            Self::Fal => "https://fal.ai/dashboard/keys",
            Self::Runware => "https://runware.ai/dashboard",
            Self::Pika => "https://dev.pika.art",
            Self::Replicate => "https://replicate.com/account/api-tokens",
            Self::Vercel => "https://vercel.com/dashboard/ai-gateway",
            Self::Kie => "https://kie.ai/api-key",
        }
    }

    /// Whether the models' makers have it sell them. The other resells them for less, and does not say that they let it.
    pub fn official(self) -> bool {
        self != Self::Kie
    }

    /// In seconds, how long it keeps what it has made. kiri brings it as soon as it is there: this is for when kiri is closed.
    /// Of Pika it is not known, and it is taken for a day.
    pub fn keeps(self) -> u64 {
        const DAY: u64 = 24 * 60 * 60;
        match self {
            Self::Fal | Self::Runware => 7 * DAY,
            Self::Kie => 14 * DAY,
            Self::Pika => DAY,
            Self::Replicate => 60 * 60,
            // It gives the picture in its answer, and keeps nothing.
            Self::Vercel => 0,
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
    /// The label of the rate on the provider's live rate card, and what it said on the date above, in millionths of a dollar. That
    /// is only to compare with: nothing is sent at a price that the card has not said now.
    Card(&'static str, u64),
    /// In millionths of a dollar, as its page said on the date above. It is only for when the provider cannot be asked, as
    /// when there is no key yet, or says no prices.
    Written(u64),
}

impl Rate {
    /// What it was on the date above.
    pub fn listed(self) -> u64 {
        match self {
            Self::Card(_, micro) | Self::Written(micro) => micro,
        }
    }
}

/// A lower price, until a day. In seconds since 1970, and in millionths of a dollar a second, of a draft and of a master.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub until: u64,
    pub micro: [u64; 2],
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
    /// What a second costs with the cast, a draft and a master, where that is another price.
    pub cast_micro: Option<[u64; 2]>,
    /// What each picture adds, of any kind.
    pub each_picture: u64,
    pub offer: Option<Offer>,
    /// It takes no seed here, though the model does.
    pub seedless: bool,
    /// It takes no picture to start from.
    pub frameless: bool,
    /// What it calls the cast, the letters it takes and the shortest and longest clip, where they are not the model's.
    pub own_naming: Option<Naming>,
    pub own_prompt: Option<usize>,
    pub own_lengths: Option<(u32, u32)>,
    /// What to ask it for to finish a draft of its own: the same take at full size, for the difference.
    pub finishes: Option<&'static str>,
}

/// One with nothing out of the ordinary.
const fn route(provider: Provider, at: &'static str, card: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    Route {
        provider,
        at,
        card,
        draft,
        master,
        cast,
        dearer_cast: None,
        cast_micro: None,
        each_picture: 0,
        offer: None,
        seedless: false,
        frameless: false,
        own_naming: None,
        own_prompt: None,
        own_lengths: None,
        finishes: None,
    }
}

impl Route {
    pub fn naming(&self, model: &Model) -> Naming {
        self.own_naming.unwrap_or(model.naming)
    }

    pub fn longest_prompt(&self, model: &Model) -> usize {
        self.own_prompt.unwrap_or(model.longest_prompt)
    }

    pub fn seeded(&self, model: &Model) -> bool {
        model.seeded && !self.seedless
    }

    pub fn makes_length(&self, model: &Model, seconds: u32) -> bool {
        let fits = self.own_lengths.is_none_or(|(shortest, longest)| (shortest..=longest).contains(&seconds));
        fits && model.lengths().any(|length| length == seconds)
    }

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
    /// "Image1"
    Joined,
    /// "@image_1"
    Under,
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
    /// It only makes a clip out of a first picture.
    pub starts_from_picture: bool,
    pub routes: &'static [Route],
}

/// From here on the window warns before the button: in millionths of a dollar, a second of video and a still.
pub const DEAR_SECOND: u64 = 333_000;
pub const DEAR_STILL: u64 = 100_000;

/// Most pictures of the cast in one shot: what every model that takes them allows.
pub const MOST_CAST: usize = 9;

const fn card(name: &'static str, wide: (u32, u32), label: &'static str, micro: u64) -> Size {
    Size { name, wide, rate: Rate::Card(label, micro) }
}

const fn written(name: &'static str, wide: (u32, u32), micro: u64) -> Size {
    Size { name, wide, rate: Rate::Written(micro) }
}

/// The way to a model at fal.
const fn fal(at: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    route(Provider::Fal, at, "", draft, master, cast)
}

const fn runware(at: &'static str, card: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    route(Provider::Runware, at, card, draft, master, cast)
}

const fn pika(at: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    route(Provider::Pika, at, "", draft, master, cast)
}

const fn kie(at: &'static str, draft: Size, master: Size, cast: bool) -> Route {
    route(Provider::Kie, at, "", draft, master, cast)
}

const P480: (u32, u32) = (832, 480);
const P720: (u32, u32) = (1280, 720);
const P768: (u32, u32) = (1344, 768);
const P1080: (u32, u32) = (1920, 1080);
const P1440: (u32, u32) = (2560, 1440);

pub static MODELS: [Model; 14] = [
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
        starts_from_picture: false,
        routes: &[
            fal("alibaba/wan-3.0", written("480p", P480, 50_000), written("1080p", P1080, 200_000), true),
            runware("alibaba:wan@3.0", "alibaba-wan3-0", card("480p", P480, "480p", 50_000), card("1080p", P1080, "1080p", 200_000), true),
            pika("alibaba/wan3.0-video", written("480p", P480, 32_500), written("1080p", P1080, 130_000), true),
            Route {
                own_naming: Some(Naming::Joined),
                ..kie("wan/3-0-video", written("480p", P480, 40_000), written("1080p", P1080, 160_000), true)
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
        starts_from_picture: false,
        routes: &[
            fal("kling/v4.5-preview", written("480p", P480, 66_000), written("1080p", P1080, 246_000), true),
            runware("klingai:kling-video@4.5-preview", "klingai-video-4-5-preview", card("480p", (848, 480), "480p", 66_000), card("1080p", (1888, 1072), "1080p", 246_000), false),
            // It takes the cast here only at 480p, so it is not offered.
            pika("kling/kling-4.5-preview", written("480p", P480, 66_000), written("1080p", P1080, 246_000), false),
            route(Provider::Replicate, "kwaivgi/kling-v4.5-preview", "", written("480p", P480, 49_000), written("1080p", P1080, 197_000), false),
            Route {
                own_naming: Some(Naming::Under),
                own_prompt: Some(20_000),
                ..kie("kling-4.5-preview", written("480p", P480, 59_000), written("1080p", P1080, 221_000), true)
            },
        ],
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
        starts_from_picture: false,
        routes: &[
            fal("meta/muse-video-2", written("720p", P720, 80_000), written("720p", P720, 80_000), true),
            // These two only take pictures to look at, and none to start from.
            Route {
                frameless: true,
                ..runware("meta:muse@video-2", "meta-muse-video-2", card("720p", P720, "720p", 80_000), card("720p", P720, "720p", 80_000), true)
            },
            Route { frameless: true, ..kie("muse/video-2-0", written("720p", P720, 30_000), written("720p", P720, 30_000), true) },
        ],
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
        starts_from_picture: false,
        routes: &[
            Route {
                // 2K is made out of a clip at 768p, so a draft at that size is the closest to it.
                dearer_cast: Some((5, 80_000)),
                ..fal("minimax/h3", written("768p", P768, 60_000), written("2K", P1440, 130_000), true)
            },
            Route {
                dearer_cast: Some((5, 40_000)),
                own_prompt: Some(7_000),
                ..runware("minimax:h3@0", "minimax-h3", card("768p", P768, "768p", 80_000), card("2K", P1440, "2K", 130_000), true)
            },
            Route {
                dearer_cast: Some((5, 40_000)),
                own_prompt: Some(7_000),
                ..pika("minimax/h3", written("768p", P768, 80_000), written("2K", P1440, 130_000), true)
            },
            Route {
                own_prompt: Some(7_000),
                seedless: true,
                // Its list says that a picture costs, and not that the first ones are free.
                each_picture: 20_000,
                ..kie("minimax-h3", written("768p", P768, 40_000), written("2K", P1440, 65_000), true)
            },
        ],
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
        starts_from_picture: false,
        // It takes the cast, but charges for what the pictures weigh, and that cannot be known beforehand.
        routes: &[fal("minimax/h3-max", written("768p", P768, 80_000), written("1080p", P1080, 160_000), false)],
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
        starts_from_picture: false,
        routes: &[
            fal("pixverse/v7", written("480p", P480, 35_520), written("1080p", P1080, 142_080), true),
            Route {
                seedless: true,
                ..runware("pixverse:pixverse@7", "pixverse-v7", card("480p", (854, 480), "480p", 35_000), card("1080p", P1080, "1080p", 140_000), true)
            },
        ],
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
        starts_from_picture: false,
        routes: &[
            Route {
                // At half its price until January 14, 2027.
                offer: Some(Offer { until: 1_799_884_800, micro: [25_000, 100_000] }),
                ..fal("alibaba/happy-wan", written("480p", P480, 50_000), written("1080p", P1080, 200_000), true)
            },
            runware("alibaba:happywan@0", "alibaba-happywan", card("480p", (854, 480), "480p", 50_000), card("1080p", P1080, "1080p", 200_000), true),
            Route { own_prompt: Some(20_000), ..pika("alibaba/happywan", written("480p", P480, 50_000), written("1080p", P1080, 200_000), true) },
            Route {
                own_naming: Some(Naming::Joined),
                own_prompt: Some(20_000),
                ..kie("happywan/video", written("480p", P480, 50_000), written("1080p", P1080, 200_000), true)
            },
        ],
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
        starts_from_picture: false,
        routes: &[
            // It takes the cast, but its page does not say how the words are to name each picture. Pika's does.
            fal("sand-ai/magi-2", written("1080p", P1080, 100_000), written("1080p", P1080, 100_000), false),
            Route { own_naming: Some(Naming::At), ..pika("sand-ai/magi-2", written("540p", (960, 540), 20_000), written("1080p", P1080, 80_000), true) },
        ],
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
        starts_from_picture: false,
        // By the token at fal and at Pika: width x height x 24 / 1024 of them a second. At $0.0234 a thousand at 720p and $0.0256
        // at 1080p at fal. At Pika, the most that its quotes say it can charge: a tenth over what the tokens come to.
        routes: &[
            fal("bytedance/seedance-2.6", written("720p", P720, 505_440), written("1080p", P1080, 1_244_160), true),
            Route {
                own_prompt: Some(30_000),
                ..runware(
                    "bytedance:seedance@2.6",
                    "bytedance-seedance-2-6",
                    card("720p", P720, "Text/Image to Video · 720p", 254_830),
                    card("1080p", P1080, "Text/Image to Video · 1080p", 627_260),
                    true,
                )
            },
            Route { own_prompt: Some(30_000), ..pika("bytedance/seedance-2.6", written("720p", P720, 277_995), written("1080p", P1080, 684_288), true) },
        ],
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
        starts_from_picture: false,
        routes: &[
            // It takes the cast, but charges for what the pictures weigh, and that cannot be known beforehand.
            fal("minimax/h3-max-turbo", written("480p", P480, 25_000), written("1080p", P1080, 80_000), false),
            runware("minimax:h3@max-turbo", "minimax-h3-max-turbo", card("480p", P480, "480p", 25_000), card("768p", P768, "768p", 40_000), false),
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
        starts_from_picture: false,
        routes: &[runware(
            "bytedance:seedance@2.6-flash",
            "bytedance-seedance-2-6-flash",
            card("720p", P720, "Text/Image to Video · 720p", 102_370),
            card("1080p", P1080, "Text/Image to Video · 1080p", 205_820),
            true,
        )],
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
        starts_from_picture: false,
        routes: &[runware(
            "google:3@3",
            "google-veo-3-1-fast",
            card("720p", P720, "720p · with audio", 100_000),
            card("1080p", P1080, "1080p · with audio", 120_000),
            false,
        )],
    },
    Model {
        id: "pika-h3-flex",
        name: "Pika H3 Flex",
        shortest: 3,
        longest: 15,
        step: 1,
        longest_prompt: 8_000,
        naming: Naming::Words,
        rewrites: false,
        seeded: true,
        ends: true,
        starts_from_picture: false,
        routes: &[Route {
            cast_micro: Some([30_000, 75_000]),
            finishes: Some("draft-to-video"),
            ..pika("pika/pika-h3-flex", written("480p", P480, 10_000), written("1080p", P1080, 35_000), true)
        }],
    },
    Model {
        id: "grok-video-1.5",
        name: "Grok Imagine Video 1.5",
        shortest: 1,
        longest: 15,
        step: 1,
        longest_prompt: 4_096,
        naming: Naming::At,
        rewrites: false,
        seeded: false,
        ends: false,
        starts_from_picture: true,
        routes: &[
            Route {
                each_picture: 10_000,
                ..runware("xai:grok-imagine@video-1.5", "xai-grok-imagine-video-1-5", card("480p", P480, "480p", 80_000), card("720p", P720, "720p", 140_000), false)
            },
            Route { each_picture: 10_500, ..pika("x-ai/grok-imagine-video-1.5", written("480p", P480, 84_000), written("720p", P720, 147_000), false) },
            kie("grok-imagine-video-1-5-preview", written("480p", P480, 12_000), written("720p", P720, 22_500), false),
        ],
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
            "pika-h3-flex" => t!("studio.hint.pika_flex"),
            "grok-video-1.5" => t!("studio.hint.grok"),
            _ => Cow::Borrowed(""),
        }
    }

    /// None for one that a newer kiri wrote down.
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
// Still pictures. At fal, the endpoints, what each is sent and the prices are from its own page of each model
// (https://fal.ai/models/<endpoint>/llms.txt); at the others, from where their video prices are. Read on December 31, 2026.

/// Which fields a still model is asked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Flux,
    Qwen,
    Muse,
    Banana,
    /// With the quality it is asked for, which is most of its price.
    Gpt(&'static str),
    /// GPT Image at its cheapest, which has no quality to choose.
    Economy,
    Seedream,
    Recraft,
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

/// How a still model is asked for at one provider.
#[derive(Debug)]
pub struct StillRoute {
    pub provider: Provider,
    /// The owner and app at fal, which is what a job is asked about under once sent. At the others, their name for the model.
    pub app: &'static str,
    /// What goes after the app to make one from words alone, and from pictures too. Nothing, if it is the app itself. None
    /// for one that does not.
    pub from_words: Option<&'static str>,
    pub from_pictures: Option<&'static str>,
    /// What one costs up to so many pixels, in millionths of a dollar. The last one is for any size it makes.
    pub tiers: &'static [(u64, u64)],
    /// What each picture it starts from adds.
    pub micro_per_reference: u64,
    /// What every thousand letters begun add, where the words are charged by the token: at two letters each, as some
    /// alphabets need.
    pub micro_per_thousand_letters: u64,
    /// It makes them at 2K too, and at a price that is known.
    pub two_k: bool,
}

impl StillRoute {
    pub fn does(&self, resolution: Resolution, references: usize) -> bool {
        let starts = if references == 0 { self.from_words } else { self.from_pictures };
        starts.is_some() && (self.two_k || resolution == Resolution::One)
    }

    /// What one costs, before what its pictures and its words add.
    pub fn micro(&self, resolution: Resolution, aspect: Aspect) -> u64 {
        let (width, height) = aspect.pixels(resolution);
        let pixels = u64::from(width) * u64::from(height);
        let tier = self.tiers.iter().find(|(most, _)| pixels <= *most).or(self.tiers.last());
        tier.map_or(u64::MAX, |(_, micro)| *micro)
    }
}

#[derive(Debug)]
pub struct StillModel {
    pub id: &'static str,
    pub name: &'static str,
    pub routes: &'static [StillRoute],
    pub family: Family,
    /// In letters. None where its page gives no limit.
    pub longest_prompt: Option<usize>,
}

/// More than any picture at 1K has, and less than any at 2K.
const ONE_K: u64 = 1_200_000;
const ANY: u64 = u64::MAX;

const fn still(provider: Provider, app: &'static str, words: Option<&'static str>, pictures: Option<&'static str>, tiers: &'static [(u64, u64)]) -> StillRoute {
    StillRoute { provider, app, from_words: words, from_pictures: pictures, tiers, micro_per_reference: 0, micro_per_thousand_letters: 0, two_k: true }
}

/// What every one of them takes.
pub const MOST_REFERENCES: usize = 10;

pub static STILL_MODELS: [StillModel; 11] = [
    StillModel {
        id: "flux-3.1",
        name: "FLUX 3.1 Image Quality",
        routes: &[
            still(Provider::Fal, "blackforestlabs/flux-3.1", Some("text-to-image"), Some("edit-image"), &[(ONE_K, 30_000), (ANY, 60_000)]),
            still(Provider::Vercel, "bfl/flux-3.1-image", Some(""), Some(""), &[(1024 * 1024, 15_000), (1536 * 1536, 21_000), (ANY, 30_000)]),
        ],
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "flux-3.1-fast",
        name: "FLUX 3.1 Image Fast",
        routes: &[
            still(Provider::Fal, "blackforestlabs/flux-3.1", Some("fast/text-to-image"), Some("fast/edit-image"), &[(ONE_K, 15_000), (ANY, 40_000)]),
            still(Provider::Vercel, "bfl/flux-3.1-image", Some(""), Some(""), &[(1024 * 1024, 7_500), (1536 * 1536, 12_000), (ANY, 20_000)]),
        ],
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "flux-3-edit",
        name: "FLUX 3 Image Edit",
        routes: &[still(Provider::Fal, "blackforestlabs/flux-3", None, Some("edit-image"), &[(ONE_K, 48_000), (ANY, 100_000)])],
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "recraft-4.1-flash",
        name: "Recraft V4.1 Flash",
        routes: &[StillRoute { two_k: false, ..still(Provider::Vercel, "recraft/recraft-v4.1-flash-v2", Some(""), None, &[(ANY, 7_000)]) }],
        family: Family::Recraft,
        longest_prompt: None,
    },
    StillModel {
        id: "seedream-5.5",
        name: "Seedream 5.5",
        routes: &[
            still(Provider::Vercel, "bytedance/seedream-5.5", Some(""), Some(""), &[(2_601_123, 20_000), (ANY, 35_000)]),
            StillRoute {
                micro_per_reference: 8_000,
                ..still(Provider::Pika, "bytedance/seedream-5.5", Some("text-to-image"), Some("image-to-image"), &[(ONE_K, 20_000), (ANY, 27_000)])
            },
            StillRoute {
                micro_per_reference: 7_200,
                ..still(Provider::Kie, "seedream", Some("5-5-text-to-image"), Some("5-5-image-to-image"), &[(ONE_K, 18_000), (ANY, 31_500)])
            },
        ],
        family: Family::Seedream,
        longest_prompt: Some(5_000),
    },
    StillModel {
        id: "qwen-image-3.5",
        name: "Qwen Image 3.5",
        routes: &[
            StillRoute {
                micro_per_reference: 8_000,
                ..still(Provider::Fal, "alibaba/qwen-image-3.5", Some("text-to-image"), Some("edit"), &[(ONE_K, 12_000), (ANY, 24_000)])
            },
        ],
        family: Family::Qwen,
        longest_prompt: Some(5_000),
    },
    StillModel {
        id: "muse-image-2",
        name: "Muse Image 2",
        routes: &[
            still(Provider::Fal, "meta/muse-image-2", Some(""), Some("edit"), &[(ANY, 10_000)]),
            still(Provider::Pika, "meta/muse-image-2.0", Some("text-to-image"), Some("image-to-image"), &[(ANY, 11_000)]),
            still(Provider::Kie, "muse/image-2-0", Some(""), Some(""), &[(ANY, 5_000)]),
        ],
        family: Family::Muse,
        longest_prompt: None,
    },
    StillModel {
        id: "nano-banana-3",
        name: "Nano Banana 3",
        routes: &[
            StillRoute {
                // By the token at fal: $35.294 a million, and Google counts 1,120 for a picture at 1K and 1,680 at 2K. With a
                // thousand more, at $8.823 a million, for what it thinks, and as many for each picture as one of its own.
                micro_per_reference: 2_000,
                micro_per_thousand_letters: 1_000,
                ..still(Provider::Fal, "google/nano-banana-3", Some(""), Some("edit"), &[(ONE_K, 49_000), (ANY, 69_000)])
            },
            // Its price at 2K has not been read.
            StillRoute { two_k: false, ..still(Provider::Replicate, "google/nano-banana-3", Some(""), Some(""), &[(ANY, 34_000)]) },
            still(Provider::Kie, "nano-banana-3", Some(""), Some(""), &[(ONE_K, 20_000), (ANY, 30_000)]),
        ],
        family: Family::Banana,
        longest_prompt: Some(20_000),
    },
    StillModel {
        id: "gpt-image-2.6-flare",
        name: "GPT Image 2.6 Flare, high",
        routes: &[StillRoute {
            // By the token. These are of the square, the dearest shape, from the table at the foot of its page, and a thousand
            // tokens more, $0.01, for what it thinks. The pictures to start from go by what they weigh: a thousand tokens each
            // in the page's own example.
            micro_per_reference: 8_000,
            micro_per_thousand_letters: 2_500,
            ..still(Provider::Fal, "openai/gpt-image-2.6", Some("flare/text-to-image"), Some("flare/edit"), &[(ONE_K, 63_000), (ANY, 118_000)])
        }],
        family: Family::Gpt("high"),
        longest_prompt: Some(32_000),
    },
    StillModel {
        id: "gpt-image-2.6-sunburst",
        name: "GPT Image 2.6 Sunburst, max",
        routes: &[StillRoute {
            // From the same table, with the same added.
            micro_per_reference: 8_000,
            micro_per_thousand_letters: 2_500,
            ..still(Provider::Fal, "openai/gpt-image-2.6", Some("sunburst/text-to-image"), Some("sunburst/edit"), &[(ONE_K, 221_000), (ANY, 439_000)])
        }],
        family: Family::Gpt("max"),
        longest_prompt: Some(32_000),
    },
    StillModel {
        id: "gpt-image-2.6-economy",
        name: "GPT Image 2.6 Economy",
        routes: &[StillRoute { two_k: false, ..still(Provider::Kie, "gpt-image-2-6", Some("economy-text-to-image"), None, &[(ANY, 25_000)]) }],
        family: Family::Economy,
        longest_prompt: Some(20_000),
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
            "recraft-4.1-flash" => t!("studio.hint.recraft"),
            "seedream-5.5" => t!("studio.hint.seedream"),
            "gpt-image-2.6-economy" => t!("studio.hint.gpt_economy"),
            "gpt-image-2.6-flare" => t!("studio.hint.gpt_flare"),
            "gpt-image-2.6-sunburst" => t!("studio.hint.gpt_sunburst"),
            _ => Cow::Borrowed(""),
        }
    }

    /// None for one that a newer kiri wrote down.
    pub fn of(id: &str) -> Option<&'static Self> {
        STILL_MODELS.iter().find(|model| model.id == id)
    }

    /// Whether it can leave the background of a picture see-through.
    pub fn transparent(&self) -> bool {
        matches!(self.family, Family::Qwen | Family::Banana | Family::Gpt(_) | Family::Economy | Family::Seedream)
    }

    pub fn route(&self, provider: Provider) -> Option<&'static StillRoute> {
        self.routes.iter().find(|route| route.provider == provider)
    }

    /// It only changes a picture, wherever it is.
    pub fn only_changes(&self) -> bool {
        self.routes.iter().all(|route| route.from_words.is_none())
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
            assert!(route.draft.rate.listed() < route.master.rate.listed(), "{}", route.at);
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
