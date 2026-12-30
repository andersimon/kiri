//! The video models Lup offers, and what each one allows at each provider. Checked on December 29, 2026 against Runware's
//! published schemas and fal's model pages: if something changes there, it is changed here with its date.
//!
//! Only models that take a seed are here. No provider promises that the same seed gives the same clip at another size: a
//! master is a new take that starts from the same place, and the window says so.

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
}

impl Route {
    pub fn size(&self, quality: Quality) -> &Size {
        match quality {
            Quality::Draft => &self.draft,
            Quality::Master => &self.master,
        }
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
    pub routes: &'static [Route],
}

/// Most pictures of the cast in one shot: what every model that takes them allows.
pub const MOST_CAST: usize = 9;

const fn card(name: &'static str, wide: (u32, u32), label: &'static str) -> Size {
    Size { name, wide, rate: Rate::Card(label) }
}

const fn written(name: &'static str, wide: (u32, u32), micro: u64) -> Size {
    Size { name, wide, rate: Rate::Written(micro) }
}

pub static MODELS: [Model; 4] = [
    Model {
        id: "wan-3.0",
        name: "Wan 3.0",
        shortest: 2,
        longest: 30,
        step: 1,
        longest_prompt: 20_000,
        naming: Naming::Words,
        rewrites: false,
        routes: &[
            Route {
                provider: Provider::Fal,
                at: "alibaba/wan-3.0",
                card: "",
                draft: written("480p", (832, 480), 50_000),
                master: written("1080p", (1920, 1080), 200_000),
                cast: true,
            },
            Route {
                provider: Provider::Runware,
                at: "alibaba:wan@3.0",
                card: "alibaba-wan3-0",
                draft: card("480p", (832, 480), "480p"),
                master: card("1080p", (1920, 1080), "1080p"),
                cast: true,
            },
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
        routes: &[
            Route {
                provider: Provider::Fal,
                at: "minimax/h3-max-turbo",
                card: "",
                draft: written("480p", (832, 480), 25_000),
                master: written("1080p", (1920, 1080), 80_000),
                // It takes them, but charges for what they weigh, and that cannot be known beforehand.
                cast: false,
            },
            Route {
                provider: Provider::Runware,
                at: "minimax:h3@max-turbo",
                card: "minimax-h3-max-turbo",
                draft: card("480p", (832, 480), "480p"),
                master: card("768p", (1344, 768), "768p"),
                cast: false,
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
        routes: &[Route {
            provider: Provider::Runware,
            at: "bytedance:seedance@2.6-flash",
            card: "bytedance-seedance-2-6-flash",
            draft: card("720p", (1280, 720), "Text/Image to Video · 720p"),
            master: card("1080p", (1920, 1080), "Text/Image to Video · 1080p"),
            cast: true,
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
        routes: &[Route {
            provider: Provider::Runware,
            at: "google:3@3",
            card: "google-veo-3-1-fast",
            draft: card("720p", (1280, 720), "720p · with audio"),
            master: card("1080p", (1920, 1080), "1080p · with audio"),
            cast: false,
        }],
    },
];

impl Model {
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
// (https://fal.ai/models/<endpoint>/llms.txt), read on December 30, 2026.

/// Which fields a still model is asked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Flux,
    Qwen,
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
    /// What goes after the app to make one from words alone, and from pictures too.
    pub from_words: &'static str,
    pub from_pictures: &'static str,
    /// What one costs at 1K and at 2K, in millionths of a dollar.
    pub micro: [u64; 2],
    /// What each picture it starts from adds.
    pub micro_per_reference: u64,
    pub family: Family,
    /// In letters. None where its page gives no limit.
    pub longest_prompt: Option<usize>,
}

/// What both of them take.
pub const MOST_REFERENCES: usize = 10;

pub static STILL_MODELS: [StillModel; 3] = [
    StillModel {
        id: "flux-3.1",
        name: "FLUX 3.1 Image",
        app: "blackforestlabs/flux-3.1",
        from_words: "text-to-image",
        from_pictures: "edit-image",
        micro: [30_000, 60_000],
        micro_per_reference: 0,
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "flux-3.1-fast",
        name: "FLUX 3.1 Image Fast",
        app: "blackforestlabs/flux-3.1",
        from_words: "fast/text-to-image",
        from_pictures: "fast/edit-image",
        micro: [15_000, 40_000],
        micro_per_reference: 0,
        family: Family::Flux,
        longest_prompt: None,
    },
    StillModel {
        id: "qwen-image-3.5",
        name: "Qwen Image 3.5",
        app: "alibaba/qwen-image-3.5",
        from_words: "text-to-image",
        from_pictures: "edit",
        micro: [12_000, 24_000],
        micro_per_reference: 8_000,
        family: Family::Qwen,
        longest_prompt: Some(5_000),
    },
];

impl StillModel {
    /// None for one that a newer Lup wrote down.
    pub fn of(id: &str) -> Option<&'static Self> {
        STILL_MODELS.iter().find(|model| model.id == id)
    }

    /// Whether it can leave the background of a picture see-through.
    pub fn transparent(&self) -> bool {
        self.family == Family::Qwen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_smaller_and_never_dearer_than_its_master() {
        for route in MODELS.iter().flat_map(|model| model.routes) {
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
    fn a_model_of_another_version_is_not_an_error() {
        assert!(Model::of("something-from-2028").is_none());
    }
}
