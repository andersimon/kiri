//! Still pictures of a project: keyframes, pictures to work from and portraits for the cast, made with image models. This file is what is kept of each one and how it is asked for. Who sends it, and so who pays, is `queue`, as
//! with every shot.
//!
//! They are in `.kiri/studio/stills/` (or Lup's folder, see `manifest::folder`), with their list in `stills.json` beside them. That list may come from someone else's
//! project: nothing is written where it says, and a picture is only shown or used under the name its own number gives it.

mod view;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::clip::{NotSaved, may_be_fetched};
use super::manifest::{State, existing, folder as studio_folder, place, to_write};
use super::models::{Aspect, Family, Provider, Resolution, StillModel, StillRoute};
use crate::claves::direccion::Direccion;
use crate::claves::red::{self, Fallo, Peticion};
use crate::guardado::{Lectura, escribe_json, lee_json};

pub use view::{StillsEvent, StillsView};

/// The folder of the stills of that project, from the project.
pub fn folder(project: &Path) -> String {
    format!("{}/stills", studio_folder(project))
}
const VERSION: u32 = 1;
/// Far more than a picture of two thousand pixels a side.
const HEAVIEST: usize = 64 << 20;
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const SILENCE: Duration = Duration::from_secs(60);

/// What the person asks for. The references are paths of the project, inside the studio's folder.
#[derive(Debug, Clone, PartialEq)]
pub struct StillOrder {
    pub model: &'static str,
    pub provider: Provider,
    pub prompt: String,
    pub references: Vec<String>,
    pub resolution: Resolution,
    pub aspect: Aspect,
    pub transparent: bool,
    /// The video whose limit it counts for. None is a loose one.
    pub video: Option<String>,
}

impl StillOrder {
    /// How it is asked for there, if that provider can make it.
    pub fn route(&self) -> Option<&'static StillRoute> {
        let model = StillModel::of(self.model)?;
        model.route(self.provider).filter(|route| route.does(self.resolution, self.references.len()))
    }

    /// Those that cost the same, but for their words.
    pub fn kindred(&self) -> (&'static str, Provider, Resolution, Aspect, usize) {
        (self.model, self.provider, self.resolution, self.aspect, self.references.len())
    }
}

/// Every still was made there before there were others.
fn at_fal() -> Provider {
    Provider::Fal
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Still {
    /// "still-007", which is also how its file is called.
    pub id: String,
    /// The name kiri gave the job before sending it.
    pub job: String,
    /// The provider's name for it, once it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    pub state: State,
    pub model: String,
    #[serde(default = "at_fal")]
    pub provider: Provider,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    pub resolution: Resolution,
    pub aspect: Aspect,
    #[serde(default)]
    pub transparent: bool,
    /// What the person said yes to, in millionths of a dollar.
    pub micro_usd: u64,
    /// The person has looked at their panel, and it was not charged.
    #[serde(default)]
    pub not_charged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    /// In seconds since 1970.
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl Still {
    /// What it takes out of its video's limit, by the same rule as a shot: when in doubt, it counts.
    pub fn costs(&self) -> u64 {
        let may_be_charged = match self.state {
            // One that never left, or was turned away at the door, has no name there.
            State::Failed { .. } => self.remote.is_some() && !self.not_charged,
            State::Unknown | State::Cancelled => !self.not_charged,
            _ => true,
        };
        if may_be_charged { self.micro_usd } else { 0 }
    }

    pub fn is_in_doubt(&self) -> bool {
        matches!(self.state, State::Failed { .. } | State::Unknown | State::Cancelled) && self.costs() > 0
    }

    /// Where its picture is, if what the list says is the name its number gives it. Before it is opened it is still looked
    /// at with `existing`, so that a link leads nowhere else.
    pub fn picture(&self, project: &Path) -> Option<&str> {
        let file = self.file.as_deref()?;
        let kind = file.strip_prefix(&folder(project))?.strip_prefix('/')?.strip_prefix(self.id.as_str())?.strip_prefix('.')?;
        (is_id(&self.id) && matches!(kind, "png" | "jpg" | "webp")).then_some(file)
    }
}

fn is_id(id: &str) -> bool {
    id.strip_prefix("still-").is_some_and(|n| (1..=9).contains(&n.len()) && n.bytes().all(|letter| letter.is_ascii_digit()))
}

#[derive(Serialize, Deserialize)]
struct List {
    version: u32,
    #[serde(default)]
    stills: Vec<Still>,
}

fn list(project: &Path) -> String {
    format!("{}/stills.json", folder(project))
}

/// Those of the project, and where the list was put aside if it could not be understood. An error if the list is there and
/// must not be written over.
pub fn read(project: &Path) -> Result<(Vec<Still>, Option<PathBuf>), String> {
    // Asked first, so that looking at a project with none makes no folder in it.
    if !place(project, &list(project)).is_some_and(|file| file.exists()) {
        return Ok((vec![], None));
    }
    // A broken one is put aside by changing its name: through a link that would be somebody else's file.
    let file = to_write(project, &list(project)).map_err(|error| error.to_string())?;
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let head = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Head>(&bytes).ok());
    if head.is_some_and(|head| head.version > VERSION) {
        return Err(rust_i18n::t!("studio.newer").into_owned());
    }
    match lee_json::<List>(&file) {
        Lectura::Bien(all) => Ok((one_of_each(project, all.stills.into_iter().filter(|still| is_id(&still.id)).collect()), None)),
        Lectura::NoHay => Ok((vec![], None)),
        Lectura::Rota(aside) => Ok((vec![], Some(aside))),
        Lectura::Cogida(error) => Err(error.to_string()),
    }
}

/// Two computers can each make a `still-005`, and git keeps both. One repeated, by its job, is left out. Of two with one
/// number, the one whose picture is here keeps it: the other gets a number nobody has, and no file, so that saving its
/// picture never lands on the first one's.
fn one_of_each(project: &Path, stills: Vec<Still>) -> Vec<Still> {
    let mut jobs: HashMap<String, usize> = HashMap::new();
    let mut all: Vec<Still> = vec![];
    for still in stills {
        match jobs.get(&still.job) {
            // Of the two, the one that knows of its picture.
            Some(&at) if all[at].file.is_none() && still.file.is_some() => all[at] = still,
            Some(_) => {}
            None => {
                jobs.insert(still.job.clone(), all.len());
                all.push(still);
            }
        }
    }
    let here = |still: &Still| still.picture(project).is_some_and(|path| existing(project, path).is_some());
    let mut owners: HashMap<String, usize> = HashMap::new();
    for (n, still) in all.iter().enumerate() {
        let owner = owners.entry(still.id.clone()).or_insert(n);
        if !here(&all[*owner]) && here(still) {
            *owner = n;
        }
    }
    for n in 0..all.len() {
        if owners.get(&all[n].id).is_some_and(|owner| *owner != n) {
            (all[n].id, all[n].file) = (next_id(project, &all), None);
        }
    }
    all
}

/// It is whole on the disk when this returns.
pub fn write(project: &Path, stills: &[Still]) -> Result<(), String> {
    let disk = |error: io::Error| error.to_string();
    let file = to_write(project, &list(project)).map_err(disk)?;
    // It is written here first, and then takes the other's name.
    let folder = folder(project);
    to_write(project, &format!("{folder}/stills.nuevo")).map_err(disk)?;
    let ignore = to_write(project, &format!("{folder}/.gitignore")).map_err(disk)?;
    if !ignore.exists() {
        // Pictures weigh too much for git. The list does go in.
        fs::write(ignore, "*.png\n*.jpg\n*.webp\n*.part\n*.nuevo\n*.roto-*\n").map_err(disk)?;
    }
    escribe_json(&file, &List { version: VERSION, stills: stills.to_vec() }).map_err(|error| error.to_string())
}

/// One that no still has nor any file on the disk, so that nothing is written over.
pub fn next_id(project: &Path, stills: &[Still]) -> String {
    let taken: HashSet<&str> = stills.iter().map(|still| still.id.as_str()).collect();
    let folder = folder(project);
    let used = |id: &String| {
        taken.contains(id.as_str())
            || ["png", "jpg", "webp"].iter().any(|kind| place(project, &format!("{folder}/{id}.{kind}")).is_some_and(|file| file.exists()))
    };
    (stills.len() + 1..).map(|n| format!("still-{n:03}")).find(|id| !used(id)).expect("endless")
}

/// Takes in those that somebody else has written in the list meanwhile. What is here stays as it is here.
pub fn takes_in(project: &Path, ours: &mut Vec<Still>, theirs: Vec<Still>) {
    let known: HashSet<String> = ours.iter().map(|still| still.job.clone()).collect();
    for mut still in theirs.into_iter().filter(|still| !known.contains(&still.job)) {
        if ours.iter().any(|one| one.id == still.id) {
            // The file with that name is that of the one that is here.
            (still.id, still.file) = (next_id(project, ours), None);
        }
        if still.state.is_going() {
            // Nobody is asking for it here.
            still.state = State::Unknown;
        }
        ours.push(still);
    }
}

/// Where it goes under its provider and what it is sent. `pictures` are the addresses of the references: with the picture
/// inside, or where they have been put.
pub fn request(model: &StillModel, route: &StillRoute, order: &StillOrder, pictures: &[String]) -> (String, Value) {
    // One that does not take them so is not sent: `writes_down_still` sees to it.
    let which = if pictures.is_empty() { route.from_words } else { route.from_pictures }.unwrap_or_default();
    let endpoint = if which.is_empty() { route.app.to_string() } else { format!("{}/{which}", route.app) };
    if route.provider != Provider::Fal {
        return (endpoint, elsewhere(model, route, order, pictures));
    }
    let prompt = order.prompt.trim();
    let transparent = order.transparent && model.transparent();
    // At 2K a PNG can pass the 10 MB that a picture to start from may weigh. See-through needs it.
    let format = if order.resolution == Resolution::Two && !transparent { "jpeg" } else { "png" };
    // Those that can rewrite the words by themselves are told not to, as they are the person's. What each is not known to
    // take is not sent, and what would change the price is said, whatever its default is tomorrow.
    let (width, height) = order.aspect.pixels(order.resolution);
    let size = json!({"width": width, "height": height});
    let mut body = match model.family {
        Family::Flux => json!({
            "prompt": prompt,
            "resolution": order.resolution.name(),
            "aspect_ratio": order.aspect.name(),
            "enable_prompt_expansion": false,
            "output_format": format,
        }),
        Family::Qwen => json!({
            "prompt": prompt,
            "image_size": size,
            "enable_prompt_expansion": false,
            "num_images": 1,
            "output_format": format,
        }),
        Family::Muse => json!({"prompt": prompt, "image_size": size, "num_images": 1, "output_format": format}),
        Family::Banana => json!({
            "prompt": prompt,
            "resolution": order.resolution.name().to_uppercase(),
            "aspect_ratio": order.aspect.name(),
            "num_images": 1,
            "limit_generations": true,
            "thinking_level": "medium",
            "enable_web_search": false,
            "enable_image_search": false,
            "output_format": format,
        }),
        Family::Gpt(quality) => json!({
            "prompt": prompt,
            "image_size": size,
            "quality": quality,
            "reasoning_effort": "high",
            "num_images": 1,
            "output_format": format,
        }),
        // These are not asked of fal.
        Family::Economy | Family::Seedream | Family::Recraft => json!({"prompt": prompt}),
    };
    if transparent {
        body["background"] = "transparent".into();
    }
    if !pictures.is_empty() {
        body["image_urls"] = json!(pictures);
    }
    (endpoint, body)
}

/// What it is sent where it is not fal. Of each model, only what that provider's schema has.
fn elsewhere(model: &StillModel, route: &StillRoute, order: &StillOrder, pictures: &[String]) -> Value {
    let prompt = order.prompt.trim();
    let transparent = order.transparent && model.transparent();
    let format = if order.resolution == Resolution::Two && !transparent { "jpeg" } else { "png" };
    let (width, height) = order.aspect.pixels(order.resolution);
    let (size, aspect, background) = (order.resolution.name().to_uppercase(), order.aspect.name(), if transparent { "transparent" } else { "opaque" });
    let (mut body, name) = match (route.provider, model.family) {
        (Provider::Vercel, family) => {
            let (width, height) = if family == Family::Recraft { recraft(order.aspect) } else { (width, height) };
            let mut body = json!({"model": route.app, "prompt": prompt, "n": 1, "size": format!("{width}x{height}"), "response_format": "b64_json"});
            if family == Family::Flux {
                let mode = if model.id == "flux-3.1-fast" { "fast" } else { "quality" };
                body["providerOptions"] = json!({"blackForestLabs": {"mode": mode, "outputFormat": format}});
            }
            if !pictures.is_empty() {
                body["images"] = pictures.iter().map(|one| json!({"image_url": one})).collect();
            }
            return body;
        }
        (Provider::Replicate, _) => {
            (json!({"prompt": prompt, "resolution": size, "aspect_ratio": aspect, "output_format": "png", "transparent_background": transparent}), "image_input")
        }
        (Provider::Pika, Family::Muse) => {
            (json!({"prompt": prompt, "num_images": 1, "size": format!("{width}x{height}"), "output_format": format}), "image_urls")
        }
        (Provider::Pika, _) => {
            (json!({"prompt": prompt, "num_images": 1, "size": size, "aspect_ratio": aspect, "background": background, "output_format": format}), "image_urls")
        }
        (_, Family::Seedream) => (json!({"prompt": prompt, "size": size, "aspect_ratio": aspect, "background": background, "output_format": format}), "image_urls"),
        (_, Family::Muse) => (json!({"prompt": prompt, "resolution": size, "aspect_ratio": aspect, "output_format": format}), "images"),
        (_, Family::Economy) => (json!({"prompt": prompt, "aspect_ratio": aspect, "background": background, "output_format": "png"}), "image_urls"),
        _ => (json!({"prompt": prompt, "resolution": size, "aspect_ratio": aspect, "background": background, "output_format": format}), "image_input"),
    };
    if !pictures.is_empty() {
        body[name] = json!(pictures);
    }
    body
}

/// Recraft makes these sizes and no others.
fn recraft(aspect: Aspect) -> (u32, u32) {
    match aspect {
        Aspect::Wide => (1344, 768),
        Aspect::Tall => (768, 1344),
        Aspect::Square => (1024, 1024),
        Aspect::Landscape => (1216, 896),
        Aspect::Portrait => (896, 1216),
    }
}

/// The kind of a picture that is there whole, by what is in it.
fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        // Its last chunk, which is always the same.
        [0x89, b'P', b'N', b'G', ..] if bytes.ends_with(&[b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82]) => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] if bytes.ends_with(&[0xFF, 0xD9]) => Some("jpg"),
        [b'R', b'I', b'F', b'F', a, b, c, d, b'W', b'E', b'B', b'P', ..] => {
            let says = u64::from(u32::from_le_bytes([*a, *b, *c, *d])) + 8;
            (says == bytes.len() as u64).then_some("webp")
        }
        _ => None,
    }
}

/// Puts in its folder a picture that came whole in an answer, and gives its path.
pub fn keeps(bytes: &[u8], project: &Path, id: &str) -> Result<String, NotSaved> {
    let disk = |error: io::Error| NotSaved::Disk(error.to_string());
    let kind = kind_of(bytes).filter(|_| is_id(id)).ok_or(NotSaved::Lost)?;
    let folder = folder(project);
    let path = format!("{folder}/{id}.{kind}");
    let (part, to) = (to_write(project, &format!("{folder}/{id}.part")).map_err(disk)?, to_write(project, &path).map_err(disk)?);
    // What is left of another time, or a link that came with the project: what is taken away is the link.
    fs::remove_file(&part).ok();
    let mut file = File::create_new(&part).map_err(disk)?;
    let kept = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let kept = kept.and_then(|()| fs::rename(&part, to)).map_err(disk);
    if kept.is_err() {
        fs::remove_file(&part).ok();
    }
    kept.map(|()| path)
}

/// Brings the picture of a still into its folder, and gives its path. It takes a while: never on the window's thread.
pub fn save(address: &str, with: Vec<(&'static str, String)>, project: &Path, id: &str) -> Result<String, NotSaved> {
    let a = Direccion::de(address).ok().filter(may_be_fetched).ok_or(NotSaved::Lost)?;
    let disk = |error: io::Error| NotSaved::Disk(error.to_string());
    if !is_id(id) {
        return Err(NotSaved::Lost);
    }
    let folder = folder(project);
    let part = to_write(project, &format!("{folder}/{id}.part")).map_err(disk)?;
    fs::remove_file(&part).ok();
    let mut file = File::create_new(&part).map_err(disk)?;
    // No key goes with it unless the provider's own files ask for it: whoever has the address can open it.
    let headers = with.into_iter().chain([("accept", "image/*".into())]).collect();
    let request = Peticion { a, cabeceras: headers, cuerpo: None, paciencia: PATIENCE, tope: HEAVIEST };
    let brought = red::downloads(&request, SILENCE, &mut file, |_, _| {});
    let written = file.sync_all().map_err(disk);
    drop(file);
    let saved = match brought {
        Ok((200, _)) => written.and_then(|()| {
            let kind = kind_of(&fs::read(&part).map_err(disk)?).ok_or(NotSaved::Lost)?;
            let path = format!("{folder}/{id}.{kind}");
            let to = to_write(project, &path).map_err(disk)?;
            fs::rename(&part, to).map_err(disk)?;
            Ok(path)
        }),
        Ok((403 | 404 | 410, _)) => Err(NotSaved::Gone),
        Err(Fallo::NoCabe) => Err(NotSaved::Disk(io::Error::from(io::ErrorKind::StorageFull).to_string())),
        _ => Err(NotSaved::Lost),
    };
    if saved.is_err() {
        fs::remove_file(&part).ok();
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::super::manifest::existing;
    use super::super::manifest::tests::Project;
    use super::*;

    fn still(id: &str, file: Option<&str>) -> Still {
        Still {
            id: id.into(),
            job: "3f2b8c1a-1111-4222-8333-444455556666".into(),
            remote: None,
            state: State::Ready,
            model: "flux-3.1".into(),
            provider: Provider::Fal,
            prompt: "a harbour".into(),
            references: vec![],
            resolution: Resolution::One,
            aspect: Aspect::Wide,
            transparent: false,
            micro_usd: 30_000,
            not_charged: false,
            video: None,
            created: 1,
            file: file.map(Into::into),
        }
    }

    #[test]
    fn a_path_that_would_leave_the_folder_is_refused() {
        let inside = ".kiri/studio/stills/still-001.png";
        let project = Project::new("stillpaths");
        assert_eq!(still("still-001", Some(inside)).picture(&project.0), Some(inside));
        for bad in [
            "../../secret.png",
            "C:/Windows/x.png",
            ".kiri/studio/stills/../../../x.png",
            ".kiri/studio/stills/still-001.exe",
            ".kiri/studio/stills/still-002.png",
            ".kiri/studio/cast/mira.png",
        ] {
            assert_eq!(still("still-001", Some(bad)).picture(&project.0), None, "{bad}");
        }
        let odd = still("still-..", Some(".kiri/studio/stills/still-...png"));
        assert_eq!(odd.picture(&project.0), None, "a made up name is nobody's");
        assert!(save("http://127.0.0.1:9/a.png", vec![], Project::new("stillname").0.as_path(), "../../x").is_err());
    }

    #[test]
    fn the_list_is_kept_beside_the_pictures_and_reading_nothing_makes_nothing() {
        let project = Project::new("stilllist");
        assert_eq!(read(&project.0), Ok((vec![], None)));
        assert!(!project.0.join(".kiri").exists());
        let all = vec![still("still-001", None)];
        write(&project.0, &all).unwrap();
        assert_eq!(read(&project.0), Ok((all.clone(), None)));
        assert!(existing(&project.0, ".kiri/studio/stills/stills.json").is_some());
        assert_eq!(next_id(&project.0, &all), "still-002");
        project.put(".kiri/studio/stills/still-002.png", b"mine");
        assert_eq!(next_id(&project.0, &all), "still-003", "a file that is there is not written over");
        // One from a newer kiri is left as it is.
        project.put(".kiri/studio/stills/stills.json", br#"{"version":99,"stills":[]}"#);
        assert!(read(&project.0).is_err());
    }

    #[test]
    fn each_model_is_asked_in_its_own_fields() {
        let order = |provider| StillOrder {
            model: "x",
            provider,
            prompt: " a harbour ".into(),
            references: vec![],
            resolution: Resolution::Two,
            aspect: Aspect::Tall,
            transparent: true,
            video: None,
        };
        let from = |id, provider, pictures: &[String]| {
            let model = StillModel::of(id).unwrap();
            request(model, model.route(provider).unwrap(), &order(provider), pictures)
        };
        let ask = |id, pictures: &[String]| from(id, Provider::Fal, pictures);
        let (endpoint, body) = ask("flux-3.1", &[]);
        assert_eq!(endpoint, "blackforestlabs/flux-3.1/text-to-image");
        assert_eq!(body, json!({"prompt": "a harbour", "resolution": "2k", "aspect_ratio": "9:16", "enable_prompt_expansion": false, "output_format": "jpeg"}));
        let one = ["data:1".to_string()];
        assert_eq!(ask("flux-3.1-fast", &one).0, "blackforestlabs/flux-3.1/fast/edit-image");
        let (endpoint, body) = ask("qwen-image-3.5", &one);
        assert_eq!(endpoint, "alibaba/qwen-image-3.5/edit");
        assert_eq!(body["image_size"], json!({"width": 1152, "height": 2048}));
        assert_eq!((&body["background"], &body["image_urls"], &body["output_format"]), (&json!("transparent"), &json!(["data:1"]), &json!("png")));
        assert_eq!(ask("flux-3-edit", &one).0, "blackforestlabs/flux-3/edit-image");
        let (endpoint, body) = ask("muse-image-2", &[]);
        assert_eq!(endpoint, "meta/muse-image-2", "the app itself");
        assert_eq!(body, json!({"prompt": "a harbour", "image_size": {"width": 1152, "height": 2048}, "num_images": 1, "output_format": "jpeg"}));
        let (endpoint, body) = ask("nano-banana-3", &one);
        assert_eq!(endpoint, "google/nano-banana-3/edit");
        assert_eq!((&body["resolution"], &body["aspect_ratio"], &body["background"], &body["output_format"]), (&json!("2K"), &json!("9:16"), &json!("transparent"), &json!("png")));
        assert_eq!(ask("nano-banana-3", &[]).0, "google/nano-banana-3");
        for (id, which, quality) in [("gpt-image-2.6-flare", "flare", "high"), ("gpt-image-2.6-sunburst", "sunburst", "max")] {
            let (endpoint, body) = ask(id, &[]);
            assert_eq!((endpoint, &body["quality"]), (format!("openai/gpt-image-2.6/{which}/text-to-image"), &json!(quality)));
            assert_eq!(ask(id, &one).0, format!("openai/gpt-image-2.6/{which}/edit"));
        }
        // The same models, and others, where it is not fal.
        let (_, body) = from("flux-3.1-fast", Provider::Vercel, &one);
        assert_eq!((&body["model"], &body["size"], &body["images"]), (&json!("bfl/flux-3.1-image"), &json!("1152x2048"), &json!([{"image_url": "data:1"}])));
        assert_eq!(body["providerOptions"], json!({"blackForestLabs": {"mode": "fast", "outputFormat": "jpeg"}}));
        assert_eq!(from("recraft-4.1-flash", Provider::Vercel, &[]).1["size"], "768x1344");
        let (api, body) = from("seedream-5.5", Provider::Pika, &one);
        assert_eq!((api.as_str(), &body["size"], &body["background"]), ("bytedance/seedream-5.5/image-to-image", &json!("2K"), &json!("transparent")));
        assert_eq!(from("seedream-5.5", Provider::Kie, &[]).0, "seedream/5-5-text-to-image");
        assert_eq!(from("gpt-image-2.6-economy", Provider::Kie, &[]).0, "gpt-image-2-6/economy-text-to-image");
        let (model, body) = from("nano-banana-3", Provider::Replicate, &one);
        assert_eq!((model.as_str(), &body["image_input"], &body["transparent_background"]), ("google/nano-banana-3", &json!(["data:1"]), &json!(true)));
        // GPT Image takes sides in sixteens, and no fewer than these pixels.
        for (width, height) in Aspect::ALL.iter().flat_map(|aspect| [Resolution::One, Resolution::Two].map(|size| aspect.pixels(size))) {
            assert!(width % 16 == 0 && height % 16 == 0 && (655_360..=8_294_400).contains(&(width * height)), "{width}x{height}");
        }
        // Over the size where it costs the 2K price, and never a side that cannot be given back to it.
        for aspect in Aspect::ALL {
            let (width, height) = aspect.pixels(Resolution::Two);
            assert!(width * height > 2_250_000 && width.max(height) <= 2048, "{aspect:?}");
            let (width, height) = aspect.pixels(Resolution::One);
            assert!(width * height <= 2_250_000 && width.min(height) >= 384, "{aspect:?}");
        }
    }

    #[test]
    fn only_a_whole_picture_is_one() {
        let png = b"\x89PNG\r\n\x1a\n....IEND\xAE\x42\x60\x82";
        assert_eq!(kind_of(png), Some("png"));
        assert_eq!(kind_of(&png[..png.len() - 2]), None);
        assert_eq!(kind_of(b"RIFF\x0c\0\0\0WEBPVP8 \0\0\0\0"), Some("webp"));
        assert_eq!(kind_of(b"RIFF\xff\0\0\0WEBPVP8 "), None);
        assert_eq!(kind_of(b"<!doctype html>"), None);
    }

    #[test]
    fn two_with_the_same_number_are_told_apart_and_neither_picture_is_written_over() {
        let project = Project::new("stillsame");
        let path = ".kiri/studio/stills/still-001.png";
        // Two computers each made their first one, and git kept both lines. The picture here is the second's.
        let theirs = Still { job: "theirs".into(), ..still("still-001", Some(".kiri/studio/stills/still-001.jpg")) };
        let ours = Still { job: "ours".into(), ..still("still-001", Some(path)) };
        project.put(path, b"ours");
        write(&project.0, &[theirs.clone(), ours.clone(), theirs.clone()]).unwrap();
        let all = read(&project.0).unwrap().0;
        assert_eq!(all, [Still { id: "still-003".into(), file: None, ..theirs.clone() }, ours.clone()]);
        assert_eq!(std::fs::read(project.0.join(path)).unwrap(), b"ours");
        // Where both name the same file the disk cannot say whose it is: one keeps it, and the other never lands on it.
        write(&project.0, &[ours.clone(), Still { file: Some(path.into()), ..theirs }]).unwrap();
        let all = read(&project.0).unwrap().0;
        assert_eq!((all[0].id.as_str(), all[0].picture(&project.0)), ("still-001", Some(path)));
        assert_eq!((all[1].id.as_str(), &all[1].file), ("still-003", &None));
    }
}
