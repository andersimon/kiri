//! The shots of a project as the window sees them. There is one for each project, and the cards in the chats and the studio
//! all look at the same one: what happens to a shot is seen in every place at once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Context, Entity, Global, Image, SharedString, Task};
use rust_i18n::t;

use super::budget::{Purse, Video};
use super::cast;
use super::ffmpeg::{Ffmpeg, Trouble as Ffmpegs, audio_kind};
use super::manifest::{self, Film, Manifest, Member, Shot, Trim, Unusable, called_a_clip, clip_at, existing, real_folder, to_write};
use super::choose::{self, Wants};
use super::models::{Model, Provider, Route, StillModel, StillRoute};
use super::price::Price;
use super::provider::{Kind, Stopped};
use super::queue::{NotShot, Order, Queue};
use super::rig::Rig;
use super::stills::StillOrder;
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::conversacion::{DeDonde, open_picture};
use crate::piezas::ahora;

/// A picture from outside the project.
pub enum Picture {
    File(PathBuf),
    Pasted(Vec<u8>),
}

/// By the folder itself and not by how it is written: two for one folder would write over each other's shots.
#[derive(Default)]
struct Reels(HashMap<PathBuf, Entity<Reel>>);

impl Global for Reels {}

pub struct Reel {
    queue: Queue,
    /// Why nothing can be made here.
    unusable: Option<Unusable>,
    keys: HashMap<Provider, bool>,
    cast: Vec<Member>,
    ffmpeg: Option<Ffmpeg>,
    /// The small version of each picture. None while it is being opened, or if it cannot be.
    pictures: HashMap<String, Option<Arc<Image>>>,
    stitching: bool,
    /// Something about the project's clips that has to be told, and is not about one shot.
    said: Option<SharedString>,
    _hears: Task<()>,
}

impl Reel {
    pub fn of(project: &Path, cx: &mut App) -> Entity<Self> {
        let folder = real_folder(project);
        if let Some(reel) = cx.default_global::<Reels>().0.get(&folder) {
            return reel.clone();
        }
        let reel = cx.new(|cx| Self::opens(project.to_path_buf(), cx));
        cx.update_global(|reels: &mut Reels, _| reels.0.insert(folder, reel.clone()));
        reel
    }

    /// Goes on with what was left halfway in this project, if it has ever had a shot.
    pub fn wakes(project: &Path, cx: &mut App) {
        if manifest::file(project).is_file() {
            Self::of(project, cx);
        }
    }

    /// The shot that chat asked for, if it is still being made.
    pub fn going_in(project: &Path, thread: u64, cx: &App) -> Option<String> {
        let reel = cx.try_global::<Reels>()?.0.get(&real_folder(project))?;
        let manifest = reel.read(cx).queue.manifest();
        manifest.shots.iter().rev().find(|shot| shot.thread == Some(thread) && shot.state.is_going()).map(|shot| shot.id.clone())
    }

    fn opens(project: PathBuf, cx: &mut Context<Self>) -> Self {
        let (changed, hears) = smol::channel::bounded(1);
        let (manifest, unusable, said) = match Manifest::read(&project) {
            Ok((manifest, None)) => (manifest, None, None),
            Ok((manifest, Some(aside))) => (manifest, None, Some(t!("studio.broken", path = aside.display()).into_owned().into())),
            Err(unusable) => (Manifest::default(), Some(unusable), None),
        };
        let queue = Queue::new(project, manifest, changed);
        if unusable.is_none() {
            // Those there are now: one that is sent from here on is not among them.
            let (halfway, queue) = (queue.halfway(), queue.clone());
            if !halfway.is_empty() {
                cx.background_spawn(async move { queue.goes_on_with(halfway).await }).detach();
            }
        }
        let hears = cx.spawn(async move |reel, cx| {
            while hears.recv().await.is_ok() {
                if reel.update(cx, |_: &mut Self, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        let mut reel = Self {
            queue,
            unusable,
            keys: HashMap::new(),
            cast: vec![],
            ffmpeg: None,
            pictures: HashMap::new(),
            stitching: false,
            said,
            _hears: hears,
        };
        reel.looks_around(cx);
        reel
    }

    /// Looks again at what can change outside: the keys, the cast and whether there is an ffmpeg.
    pub fn looks_around(&mut self, cx: &mut Context<Self>) {
        let project = self.project().to_path_buf();
        let looks = cx.background_spawn(async move {
            let keys = Provider::ALL.map(|provider| (provider, almacen::lee(provider.key_id()).is_some()));
            (keys, cast::all(&project), Ffmpeg::find())
        });
        cx.spawn(async move |reel, cx| {
            let (keys, cast, ffmpeg) = looks.await;
            reel.update(cx, |reel, cx| {
                (reel.keys, reel.cast, reel.ffmpeg) = (keys.into(), cast, ffmpeg);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn project(&self) -> &Path {
        self.queue.project()
    }

    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    pub fn shots(&self) -> Vec<Shot> {
        self.queue.manifest().shots.clone()
    }

    pub fn shot(&self, id: &str) -> Option<Shot> {
        self.queue.shot(id)
    }

    pub fn videos(&self) -> Vec<Video> {
        self.queue.manifest().videos.clone()
    }

    /// Of a video or, with None, the loose ones.
    pub fn shots_of(&self, video: Option<&str>) -> Vec<Shot> {
        self.queue.manifest().shots_of(video).cloned().collect()
    }

    pub fn purse(&self, video: &str) -> Option<Purse> {
        self.queue.manifest().purse(video)
    }

    pub fn last_film(&self, video: Option<&str>) -> Option<Film> {
        self.queue.manifest().last_film_of(video).cloned()
    }

    /// Starts a video with the most it may cost, and gives its id once it is on the disk.
    pub fn starts_video(&self, name: String, limit_micro_usd: u64, cx: &App) -> Task<Result<String, String>> {
        let queue = self.queue.clone();
        cx.background_spawn(async move { queue.starts_video(&name, limit_micro_usd) })
    }

    /// The same for the limit of one there is.
    pub fn limits(&self, video: String, limit_micro_usd: u64, cx: &App) -> Task<Result<String, String>> {
        let queue = self.queue.clone();
        cx.background_spawn(async move { queue.limits(&video, limit_micro_usd).map(|()| video) })
    }

    pub fn was_not_charged(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.was_not_charged(&id) }).detach();
    }

    pub fn cast(&self) -> &[Member] {
        &self.cast
    }

    pub fn has_ffmpeg(&self) -> bool {
        self.ffmpeg.is_some()
    }

    pub fn is_stitching(&self) -> bool {
        self.stitching
    }

    /// What the person has chosen for a rented machine in this project.
    pub fn rig(&self) -> Rig {
        self.queue.manifest().rig.clone().unwrap_or_default()
    }

    /// Keeps it in the project's list. In one that cannot be used, nothing is written.
    pub fn keeps_rig(&mut self, rig: Rig, cx: &mut Context<Self>) {
        if self.is_usable() {
            self.queue.notes(|manifest| manifest.rig = Some(rig));
            cx.notify();
        }
    }

    /// None until it has been looked for.
    pub fn has_key(&self, provider: Provider) -> Option<bool> {
        self.keys.get(&provider).copied()
    }

    /// Whether something can be sent to it by itself: with a key, turned on if it is the unofficial one, and not one that has said
    /// that it wants a membership first.
    fn may_use(&self, provider: Provider) -> bool {
        let asks_membership = || self.queue.account(provider).is_some_and(|why| why.kind == Kind::Membership);
        self.has_key(provider) == Some(true) && choose::allowed(provider) && !asks_membership()
    }

    /// Who makes this shot: the one the person has chosen, if it can, or the cheapest of those there is a key for. If none of them
    /// can, the cheapest official one, so that what is missing is its key.
    pub fn settles(&self, order: &Order, chosen: Option<Provider>) -> Provider {
        let Some(model) = Model::of(order.model) else { return order.provider };
        if let Some(chosen) = chosen.filter(|chosen| choose::allowed(*chosen) && model.route(*chosen).is_some()) {
            return chosen;
        }
        // The keys have not been looked for yet.
        if self.keys.is_empty() && model.route(order.provider).is_some_and(|route| choose::allowed(route.provider)) {
            return order.provider;
        }
        let wants = order.wants();
        let costs = |route: &Route| self.queue.costs(order, route);
        let cheapest = choose::cheapest(model, &wants, |provider| self.may_use(provider), costs);
        // One where part of it does not fit is better than none: the card says what does not go.
        let bare = Wants { cast: 0, first: false, last: false, ..wants };
        let found = cheapest
            .or_else(|| choose::cheapest(model, &wants, Provider::official, costs))
            .or_else(|| choose::cheapest(model, &bare, |provider| self.may_use(provider), costs))
            .or_else(|| choose::cheapest(model, &bare, Provider::official, costs));
        found.map_or(order.provider, |route| route.provider)
    }

    /// What could be saved with an official one that has no key yet, and with which.
    pub fn saves(&self, order: &Order, pays: Price) -> Option<(Provider, u64)> {
        let (model, route) = order.route()?;
        let has_key = |provider| self.has_key(provider) != Some(false);
        choose::saves(model, &order.wants(), route, pays.micro, has_key, |route| self.queue.costs(order, route))
    }

    fn still_costs(&self, order: &StillOrder, route: &StillRoute) -> u64 {
        self.queue.still_price(&StillOrder { provider: route.provider, ..order.clone() }).map_or(u64::MAX, |price| price.micro)
    }

    /// The same for a still.
    pub fn settles_still(&self, order: &StillOrder, chosen: Option<Provider>) -> Provider {
        let Some(model) = StillModel::of(order.model) else { return order.provider };
        if let Some(chosen) = chosen.filter(|chosen| choose::allowed(*chosen) && model.route(*chosen).is_some()) {
            return chosen;
        }
        if self.keys.is_empty() && model.route(order.provider).is_some_and(|route| choose::allowed(route.provider)) {
            return order.provider;
        }
        let does = |route: &StillRoute| route.does(order.resolution, order.references.len());
        let costs = |route: &StillRoute| self.still_costs(order, route);
        let found = choose::cheapest_still(model, |route| self.may_use(route.provider) && does(route), costs)
            .or_else(|| choose::cheapest_still(model, |route| route.provider.official() && does(route), costs))
            .or_else(|| choose::cheapest_still(model, |route| choose::allowed(route.provider), costs));
        found.map_or(order.provider, |route| route.provider)
    }

    pub fn saves_still(&self, order: &StillOrder, pays: Price) -> Option<(Provider, u64)> {
        let model = StillModel::of(order.model)?;
        let lacks = |route: &StillRoute| {
            route.provider.official() && self.has_key(route.provider) == Some(false) && route.does(order.resolution, order.references.len())
        };
        let route = choose::cheapest_still(model, lacks, |route| self.still_costs(order, route))?;
        // A still is a matter of tenths of a cent.
        let less = pays.micro.checked_sub(self.still_costs(order, route)).filter(|less| *less >= 1_000)?;
        Some((route.provider, less))
    }

    /// Why nothing can be made in this project, or what has to be known about it.
    pub fn notice(&self) -> Option<SharedString> {
        match &self.unusable {
            Some(Unusable::Newer) => Some(t!("studio.newer").into_owned().into()),
            Some(Unusable::Locked(why)) => Some(t!("studio.locked", why = why).into_owned().into()),
            None => {
                let unwritten = self.queue.unwritten().map(|why| t!("studio.not_written", why = why).into_owned().into());
                let aside = || self.queue.set_aside().map(|path| t!("studio.set_aside", path = path.display()).into_owned().into());
                let stills = || {
                    let path = self.queue.set_aside_stills()?;
                    Some(t!("studio.stills.broken", path = path.display()).into_owned().into())
                };
                unwritten.or_else(aside).or_else(|| self.said.clone()).or_else(stills)
            }
        }
    }

    pub fn is_usable(&self) -> bool {
        self.unusable.is_none()
    }

    /// A clip or a film, to show what can be done with it.
    pub fn clip(&self, path: &str) -> Option<PathBuf> {
        called_a_clip(self.project(), path)
    }

    /// Opens a clip in the person's own player, once it is seen to be one: the list that names it may be somebody else's.
    pub fn plays(&self, path: &str, cx: &mut Context<Self>) {
        let (project, path) = (self.project().to_path_buf(), path.to_string());
        let looks = cx.background_spawn(async move { clip_at(&project, &path) });
        cx.spawn(async move |reel, cx| {
            let clip = looks.await;
            reel.update(cx, |reel, cx| match clip {
                Some(clip) => cx.open_with_system(&clip),
                None => {
                    reel.said = Some(t!("studio.not_a_clip").into_owned().into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // -----------------------------------------------------------------------------------------
    // Making

    /// Its price, asking for it if it is not known or is old.
    pub fn price(&self, order: &Order, cx: &mut Context<Self>) -> Option<Price> {
        if self.queue.needs_price(order) && self.queue.asks_first(order) {
            let (queue, order) = (self.queue.clone(), order.clone());
            cx.background_spawn(async move { queue.asked_for_the_window(&order).await }).detach();
        }
        self.queue.price(order)
    }

    /// Writes the shot down and sends it. It goes on whether or not anyone waits for the answer, which comes when the shot is
    /// written down and is leaving.
    pub fn shoots(&self, order: Order, agreed: Price, cx: &mut Context<Self>) -> Task<Result<String, NotShot>> {
        let queue = self.queue.clone();
        let (says, hears) = smol::channel::bounded(1);
        cx.background_spawn(async move {
            match queue.write_down(order, agreed).await {
                Err(why) => says.send(Err(why)).await.ok(),
                Ok(written) => {
                    says.send(Ok(written.id.clone())).await.ok();
                    queue.shoot(written).await;
                    Some(())
                }
            };
        })
        .detach();
        cx.background_spawn(async move { hears.recv().await.unwrap_or(Err(NotShot::Disk(String::new()))) })
    }

    pub fn stops(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.spawn(async move |reel, cx| {
            let stopped = cx.background_spawn(async move { queue.stop(&id).await }).await;
            let said = match stopped {
                Stopped::Yes => return,
                Stopped::TooLate => t!("studio.too_late"),
                Stopped::NoAnswer => t!("studio.no_answer"),
            };
            reel.update(cx, |reel, cx| {
                reel.said = Some(said.into_owned().into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn saves_again(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.save_again(&id).await }).detach();
    }

    pub fn looks_again(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.look_again(&id).await }).detach();
    }

    /// Takes the frames of one that has none, once there is an ffmpeg.
    pub fn takes_frames(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.takes_frames(&id).await }).detach();
    }

    pub fn forgets(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.forgets(&id) }).detach();
    }

    pub fn keeps(&self, id: &str, kept: bool, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        let keeps = async move {
            queue.notes(|manifest| manifest.keeps(&id, kept));
        };
        cx.background_spawn(keeps).detach();
    }

    /// The person stays with the draft: its master stays among the takes and is not asked about again.
    pub fn keeps_draft(&self, master: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), master.to_string());
        let keeps = async move {
            queue.notes(|manifest| {
                if let Some(shot) = manifest.shot_mut(&id) {
                    shot.declined = true;
                }
            });
        };
        cx.background_spawn(keeps).detach();
    }

    /// The name of the first take of that shot.
    pub fn root(&self, shot: &Shot) -> String {
        self.queue.manifest().root(shot).to_string()
    }

    pub fn takes(&self, id: &str) -> Vec<Shot> {
        self.queue.manifest().takes(id).into_iter().cloned().collect()
    }

    pub fn to_choose(&self, id: &str) -> Option<(String, String)> {
        self.queue.manifest().to_choose(id)
    }

    // -----------------------------------------------------------------------------------------
    // Keys, pictures and films

    pub fn puts_key(&mut self, provider: Provider, written: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let key = Clave::nueva(written).ok_or_else(|| t!("keys.odd_key").into_owned())?;
        almacen::guarda(provider.key_id(), &key)?;
        self.keys.insert(provider, true);
        self.queue.forget_account(provider);
        cx.notify();
        Ok(())
    }

    pub fn removes_key(&mut self, provider: Provider, cx: &mut Context<Self>) -> Result<(), String> {
        almacen::quita(provider.key_id())?;
        self.keys.insert(provider, false);
        self.queue.forget_account(provider);
        cx.notify();
        Ok(())
    }

    /// Copies a picture into the project, to start or end a shot with it. Returns its path in the manifest.
    pub fn brings_picture(&self, from: Picture, cx: &mut Context<Self>) -> Task<Result<String, String>> {
        let project = self.project().to_path_buf();
        cx.background_spawn(async move {
            let (bytes, name) = match from {
                Picture::File(path) => (std::fs::read(&path).map_err(|error| error.to_string())?, name_of(&path)),
                Picture::Pasted(bytes) => (bytes, String::new()),
            };
            let kind = kind_of(&bytes).ok_or_else(|| t!("studio.wrong.picture", name = name).into_owned())?;
            // The same picture twice is the same file.
            let path = manifest::picture(&project, &format!("{}.{kind}", uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &bytes)));
            puts(&project, &path, &bytes)?;
            Ok(path)
        })
    }

    pub fn adds_to_cast(&mut self, from: PathBuf, cx: &mut Context<Self>) {
        let project = self.project().to_path_buf();
        let adds = cx.background_spawn(async move {
            let to = cast::place_for(&project, &from);
            let to = to.ok_or_else(|| t!("studio.wrong.picture", name = name_of(&from)).into_owned())?;
            puts(&project, &to, &std::fs::read(&from).map_err(|error| error.to_string())?)
        });
        self.after_the_cast(adds, cx);
    }

    /// The picture of an outfit that was named and had none. `name` is "who:outfit", as a prompt says it.
    pub fn adds_outfit(&mut self, name: String, from: PathBuf, cx: &mut Context<Self>) {
        let project = self.project().to_path_buf();
        let adds = cx.background_spawn(async move {
            let bad = || t!("studio.wrong.picture", name = name_of(&from)).into_owned();
            let bytes = std::fs::read(&from).map_err(|error| error.to_string())?;
            let (who, outfit) = name.split_once(':').ok_or_else(bad)?;
            let kind = kind_of(&bytes).ok_or_else(bad)?;
            puts(&project, &format!("{}/cast/{who}.{outfit}.{kind}", manifest::folder(&project)), &bytes)
        });
        self.after_the_cast(adds, cx);
    }

    /// Writes down what the outfit of that picture is, or takes it away if nothing is said.
    pub fn wears(&mut self, picture: &str, outfit: String, cx: &mut Context<Self>) {
        let (project, path) = (self.project().to_path_buf(), cast::outfit_file(picture));
        let writes = cx.background_spawn(async move {
            match outfit.trim() {
                "" if existing(&project, &path).is_none() => Ok(()),
                "" => to_write(&project, &path).and_then(std::fs::remove_file).map_err(|error| error.to_string()),
                outfit => puts(&project, &path, outfit.as_bytes()),
            }
        });
        self.after_the_cast(writes, cx);
    }

    /// Says what went wrong, if something did, and reads the cast again.
    fn after_the_cast(&mut self, done: Task<Result<(), String>>, cx: &mut Context<Self>) {
        cx.spawn(async move |reel, cx| {
            let done = done.await;
            reel.update(cx, |reel, cx| {
                reel.said = done.err().map(Into::into);
                reel.looks_around(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The small version of one of the project's pictures. The first time it is asked for, it is opened in the background.
    pub fn picture(&mut self, path: &str, cx: &mut Context<Self>) -> Option<Arc<Image>> {
        if let Some(picture) = self.pictures.get(path) {
            return picture.clone();
        }
        self.pictures.insert(path.to_string(), None);
        let place = existing(self.project(), path)?;
        let opens = cx.background_spawn(async move { open_picture(DeDonde::Archivo(place)) });
        let path = path.to_string();
        cx.spawn(async move |reel, cx| {
            let Some(opened) = opens.await else { return };
            reel.update(cx, |reel, cx| {
                reel.pictures.insert(path, Some(opened.imagen));
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    /// Cuts more, or less, off one end of a clip in the film. The clip itself is not touched.
    pub fn trims(&self, id: &str, at_start: bool, by_ms: i64, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        let trims = async move {
            queue.notes(|manifest| {
                if let Some(shot) = manifest.shot_mut(&id) {
                    shot.trim.moves(at_start, by_ms, shot.seconds);
                }
            });
        };
        cx.background_spawn(trims).detach();
    }

    /// The audio under a video's film, as the list writes it.
    pub fn backing(&self, video: Option<&str>) -> Option<String> {
        self.queue.manifest().backing_of(video).map(str::to_string)
    }

    /// Copies a WAV or MP3 into the project and puts it under that video's film.
    pub fn brings_backing(&mut self, video: Option<String>, from: PathBuf, cx: &mut Context<Self>) {
        let (project, queue) = (self.project().to_path_buf(), self.queue.clone());
        let brings = cx.background_spawn(async move {
            let path = copies_audio(&project, &from)?;
            queue.notes(|manifest| manifest.backing.insert(video.unwrap_or_default(), path));
            Ok(())
        });
        self.after_the_cast(brings, cx);
    }

    /// Takes it from under the film. The copy stays in the project.
    pub fn removes_backing(&self, video: Option<String>, cx: &mut Context<Self>) {
        let queue = self.queue.clone();
        let removes = async move {
            queue.notes(|manifest| manifest.backing.remove(&video.unwrap_or_default()));
        };
        cx.background_spawn(removes).detach();
    }

    /// Puts the kept clips of a video together in a new one, in the order they were made.
    pub fn stitches(&mut self, video: Option<String>, cx: &mut Context<Self>) {
        let Some(ffmpeg) = self.ffmpeg.clone().filter(|_| !self.stitching) else { return };
        let (shots, film) = {
            let manifest = self.queue.manifest();
            (manifest.kept(video.as_deref()).cloned().collect::<Vec<Shot>>(), manifest.next_film(self.queue.project()))
        };
        (self.stitching, self.said) = (true, None);
        cx.notify();
        let (project, at) = (self.project().to_path_buf(), film.clone());
        let clips: Vec<Option<String>> = shots.iter().map(|shot| shot.clip.clone()).collect();
        let trims: Vec<Trim> = shots.iter().map(|shot| shot.trim).collect();
        let backing = self.backing(video.as_deref());
        let queue = self.queue.clone();
        let makes = cx.background_spawn(async move {
            let clips: Option<Vec<PathBuf>> = clips.into_iter().map(|clip| clip_at(&project, &clip?)).collect();
            let clips = clips.ok_or_else(|| t!("studio.film.missing").into_owned())?;
            let failed = |why: String| t!("studio.film.failed", why = why).into_owned();
            let to = to_write(&project, &at).map_err(|error| failed(error.to_string()))?;
            // One that was chosen and is not there is not left out quietly.
            let gone = || failed(t!("studio.backing.gone").into_owned());
            let backing = backing.map(|path| existing(&project, &path).filter(|file| audio_kind(file).is_some()).ok_or_else(gone)).transpose()?;
            ffmpeg.stitch(&clips, &trims, backing.as_deref(), &to).map_err(|(Ffmpegs::Said(why) | Ffmpegs::Disk(why))| failed(why))?;
            let shots = shots.into_iter().map(|shot| shot.id).collect();
            queue.notes(|manifest| manifest.films.push(Film { clip: film, shots, video, created: ahora() }));
            Ok(())
        });
        cx.spawn(async move |reel, cx| {
            let made = makes.await;
            reel.update(cx, |reel, cx| {
                reel.stitching = false;
                reel.said = made.err().map(|why: String| why.into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// By what it is and not by its name.
fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// More than an hour of WAV.
const HEAVIEST_AUDIO: u64 = 700 << 20;

/// Copies it beside the clips, under a name that still says which it was. Returns its path in the list.
fn copies_audio(project: &Path, from: &Path) -> Result<String, String> {
    let bad = || t!("studio.backing.odd", name = name_of(from)).into_owned();
    if std::fs::metadata(from).map_err(|error| error.to_string())?.len() > HEAVIEST_AUDIO {
        return Err(bad());
    }
    let bytes = std::fs::read(from).map_err(|error| error.to_string())?;
    let kind = match bytes.as_slice() {
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => "wav",
        [b'I', b'D', b'3', ..] => "mp3",
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => "mp3",
        _ => return Err(bad()),
    };
    let stem = from.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String = stem.chars().map(|letter| if letter.is_alphanumeric() { letter } else { '-' }).take(40).collect();
    let mark = uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &bytes).simple().to_string();
    let path = manifest::audio(project, &format!("{stem}-{}.{kind}", &mark[..8]));
    puts(project, &path, &bytes)?;
    Ok(path)
}

fn puts(project: &Path, path: &str, bytes: &[u8]) -> Result<(), String> {
    to_write(project, path).and_then(|to| std::fs::write(to, bytes)).map_err(|error| error.to_string())
}
