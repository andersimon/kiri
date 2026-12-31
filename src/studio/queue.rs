//! The order in which things happen to a shot, which is what keeps it from being paid twice or lost:
//!
//! 1. The price is looked at again. If it is more than what the person said yes to, nothing is sent.
//! 2. The shot is written down whole, on the disk. If it cannot be, nothing is sent. At that same moment, with the list held, it
//!    is seen to fit in what its video may still cost: two at once do not both take what is left.
//! 3. It is sent, once. What is not a clear answer is `Unknown`, and is never sent again by itself.
//! 4. It is asked for until it is over, also after closing Lup. Asking costs nothing.
//! 5. The clip is brought, looked at and saved. If something fails here it can be tried again, and it costs nothing.
//!
//! A still picture is paid work too, and goes the same way: see "Still pictures" below.
//!
//! There is no window here: it all goes on in the background, and says when something has changed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use rust_i18n::t;
use serde_json::Value;
use smol::Timer;
use smol::channel::Sender;
use smol::lock::Semaphore;
use smol::unblock;

use super::budget::{Purse, Video};
use super::clip::{self, NotSaved};
use super::fal;
use super::ffmpeg::{FRAMES, Ffmpeg};
use super::manifest::{Manifest, Shot, State, Trim, Unusable, clip_at, clip_of, existing, frame_of, to_write};
use super::models::{MOST_CAST, MOST_REFERENCES, Model, Provider, Quality, Resolution, Route, Shape, StillModel};
use super::price::{self, Price};
use super::provider::{Addresses, Kind, Look, Pictures, Request, Sent, Stopped, Trouble};
use super::stills::{self, Still, StillOrder};
use super::cast;
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::piezas::ahora;

/// A provider can take this long to know of a shot it has just been sent.
const SETTLES: u64 = 30;
/// What a picture can weigh. They go inside the request.
const HEAVIEST_PICTURE: u64 = 10 << 20;
/// How many times in a row it has to say that it knows of no such shot to be believed.
const NOT_FOUND: u32 = 3;
/// How many times in a row it can say that a shot is over without saying how. Some minutes.
const UNCLEAR: u32 = 20;
/// How many shots are asked for at the same moment. The list may be somebody else's, with thousands.
const AT_ONCE: usize = 8;
/// In seconds, how long a provider keeps a clip. Of an older shot, no answer is an answer.
const KEPT: u64 = 7 * 24 * 60 * 60;

/// The smallest PNG there is: it stands for the person's pictures where only the price is asked.
const DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// What the person asks for. The paths are the manifest's.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub model: &'static str,
    pub provider: Provider,
    pub quality: Quality,
    pub seconds: u32,
    pub shape: Shape,
    pub prompt: String,
    /// How many of the cast it names, for its price. When it is sent they are counted again.
    pub cast: usize,
    /// The one of its draft. Without it, a new one.
    pub seed: Option<u64>,
    pub first_frame: Option<String>,
    pub last_frame: Option<String>,
    pub follows: Option<String>,
    pub master_of: Option<String>,
    /// The first take of the shot this is another take of.
    pub take_of: Option<String>,
    /// The video it is for, if it is for one.
    pub video: Option<String>,
    pub thread: Option<u64>,
}

/// Why a shot was not sent. In all of these nothing has been charged.
#[derive(Debug, Clone, PartialEq)]
pub enum NotShot {
    /// The model is not at that provider, or does not make that length.
    NotOffered,
    Empty,
    TooLong(usize),
    /// A still from a model that only changes a picture, without one.
    NothingToChange,
    /// The cast is named, and the model takes no pictures of it.
    NoCast,
    /// So many more of the cast are named than a shot can carry.
    TooManyCast(usize),
    /// No model takes a first frame and the cast at once.
    FrameAndCast,
    /// That picture is not there, is not one or weighs too much.
    Picture(String),
    NoKey,
    NoPrice,
    PriceUp(Price),
    /// It does not fit in what its video may cost, and how that is.
    OverLimit(Purse),
    /// The video it was for is not in the list.
    NoVideo,
    /// It could not be written down, and why.
    Disk(String),
}

/// How long is waited between questions. The tests are in a hurry.
#[derive(Clone, Copy)]
pub struct Pace {
    pub shortest: Duration,
    pub longest: Duration,
    pub settles: u64,
}

impl Default for Pace {
    fn default() -> Self {
        Self { shortest: Duration::from_secs(2), longest: Duration::from_secs(20), settles: SETTLES }
    }
}

/// The pictures a shot goes with. Each kind is asked of another version of the model, which could have another price.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum With {
    Nothing,
    Frames { last: bool },
    Cast(usize),
}

/// The shots that cost the same: of a model, with those pictures, at a size and of a length.
type Kindred = (&'static str, With, Quality, u32);

/// What is only known while Lup is open.
#[derive(Default)]
struct Live {
    /// The rate cards, and when they came.
    cards: HashMap<&'static str, (Option<Value>, Instant)>,
    /// What fal says each kind of shot costs, and when. None if it did not say.
    estimates: HashMap<Kindred, (Option<Price>, Instant)>,
    /// Those that are being asked for right now.
    asking: HashSet<Kindred>,
    /// How much of each clip has come, and of how much.
    coming: HashMap<String, (u64, Option<u64>)>,
    /// Those the person has asked to stop.
    stopping: HashSet<String>,
    /// Those somebody is already asking for.
    followed: HashSet<String>,
    /// What each provider says is wrong with the account.
    account: HashMap<Provider, Trouble>,
    /// The last time the manifest could not be written.
    unwritten: Option<String>,
    /// One that somebody else had changed and could not be understood, and where it was put.
    aside: Option<PathBuf>,
    /// The jobs the person has taken off the list, so that they do not come back from the file.
    gone: HashSet<String>,
    /// The still pictures, as their own list in the project has them.
    stills: Vec<Still>,
    /// Where their list was put, if it could not be understood.
    stills_aside: Option<PathBuf>,
    /// What fal has said that a still costs, by model, size and how many pictures go with it.
    still_prices: HashMap<(&'static str, Resolution, usize), Price>,
}

/// The shots of one project. Its copies are all the same one.
#[derive(Clone)]
pub struct Queue {
    project: PathBuf,
    manifest: Arc<Mutex<Manifest>>,
    live: Arc<Mutex<Live>>,
    /// Held only while asking, and not while waiting to ask again: one that never ends takes nobody's place.
    asking: Arc<Semaphore>,
    addresses: Addresses,
    pace: Pace,
    changed: Sender<()>,
}

/// Reading the file, adding to it and writing it is one thing. Of all the queues, in case two were of the same folder.
static TURN: Mutex<()> = Mutex::new(());

/// A shot that is written down and has not left yet.
pub struct Written {
    pub id: String,
    request: Request,
    key: Clave,
}

/// A still that is written down and has not left yet.
pub struct WrittenStill {
    pub id: String,
    endpoint: String,
    body: Value,
    key: Clave,
}

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // One that broke while holding it leaves whole values: each change is a single one.
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// The picture as an address with itself inside.
fn as_data(project: &Path, path: &str) -> Result<String, NotShot> {
    let bad = || NotShot::Picture(path.rsplit('/').next().unwrap_or(path).to_string());
    let place = existing(project, path).ok_or_else(bad)?;
    if std::fs::metadata(&place).map_err(|_| bad())?.len() > HEAVIEST_PICTURE {
        return Err(bad());
    }
    let bytes = std::fs::read(place).map_err(|_| bad())?;
    // By what it is and not by its name.
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return Err(bad()),
    };
    Ok(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

impl Order {
    pub fn route(&self) -> Option<(&'static Model, &'static Route)> {
        let model = Model::of(self.model)?;
        let offered = model.lengths().any(|length| length == self.seconds);
        model.route(self.provider).filter(|_| offered).map(|route| (model, route))
    }

    fn with(&self) -> With {
        match self.cast {
            _ if self.first_frame.is_some() => With::Frames { last: self.last_frame.is_some() },
            cast if cast > 0 && self.route().is_some_and(|(_, route)| route.cast) => With::Cast(cast),
            _ => With::Nothing,
        }
    }

    fn kindred(&self) -> Kindred {
        (self.model, self.with(), self.quality, self.seconds)
    }

    /// The same request with nothing of the person's in it, to ask what it costs: what the words say and what is in the
    /// pictures does not change that, and they have no reason to leave before the button is pressed.
    fn without_the_persons(&self) -> Option<Request> {
        let (model, route) = self.route()?;
        let pictures = match self.with() {
            With::Nothing => Pictures::None,
            With::Frames { last } => Pictures::Frames { first: DOT.into(), last: last.then(|| DOT.into()) },
            With::Cast(many) => Pictures::Cast(vec![DOT.into(); many]),
        };
        let Self { quality, seconds, shape, .. } = *self;
        Some(Request { job: String::new(), model, route, quality, seconds, shape, prompt: "shot".into(), seed: 1, pictures })
    }

    /// Everything that can be known to be wrong without asking anyone, and what would be sent.
    fn prepare(&self, project: &Path, id: String, agreed: Price) -> Result<(Shot, Request), NotShot> {
        let (model, route) = self.route().ok_or(NotShot::NotOffered)?;
        let written = self.prompt.trim();
        if written.is_empty() {
            return Err(NotShot::Empty);
        }
        let everyone = cast::all(project);
        let (named, nobody) = cast::named(written, &everyone);
        // An outfit that was meant and has no picture is not left out quietly.
        if let Some(outfit) = cast::lacking(&nobody, &everyone).first() {
            return Err(NotShot::Picture(format!("@{outfit}")));
        }
        if route.cast && named.len() != self.cast {
            // A picture has come or gone since it was priced: the price was of another.
            return Err(NotShot::NoPrice);
        }
        let prompt = cast::sent_words(written, &named, model.naming);
        let letters = prompt.chars().count();
        if letters > model.longest_prompt {
            return Err(NotShot::TooLong(letters - model.longest_prompt));
        }
        if !named.is_empty() && !route.cast {
            return Err(NotShot::NoCast);
        }
        if named.len() > MOST_CAST {
            return Err(NotShot::TooManyCast(named.len() - MOST_CAST));
        }
        let pictures = match (&self.first_frame, &self.last_frame) {
            (None, None) if named.is_empty() => Pictures::None,
            (None, None) => Pictures::Cast(named.iter().map(|one| as_data(project, &one.picture)).collect::<Result<_, _>>()?),
            _ if !named.is_empty() => return Err(NotShot::FrameAndCast),
            // It is not left out quietly.
            (Some(_), Some(_)) if !model.ends => return Err(NotShot::NotOffered),
            // A last one alone is taken by almost none.
            (None, Some(last)) => return Err(NotShot::Picture(last.clone())),
            (Some(first), last) => Pictures::Frames {
                first: as_data(project, first)?,
                last: last.as_ref().map(|last| as_data(project, last)).transpose()?,
            },
        };
        let job = uuid::Uuid::new_v4();
        // Every model here takes seeds of 31 bits.
        let fresh = u64::from(job.as_u128() as u32 >> 1);
        let seed = self.seed.filter(|seed| *seed <= u64::from(u32::MAX >> 1)).unwrap_or(fresh);
        let shot = Shot {
            id,
            job: job.to_string(),
            remote: None,
            state: State::Sending,
            model: model.id.into(),
            provider: self.provider,
            quality: self.quality,
            size: route.size(self.quality).name.into(),
            seconds: self.seconds,
            shape: self.shape,
            prompt: written.into(),
            seed,
            first_frame: self.first_frame.clone(),
            last_frame: self.last_frame.clone(),
            cast: named,
            follows: self.follows.clone(),
            master_of: self.master_of.clone(),
            take_of: self.take_of.clone(),
            declined: false,
            trim: Trim::default(),
            thread: self.thread,
            estimate_micro_usd: agreed.micro,
            estimate_is_approximate: agreed.about,
            charged_micro_usd: None,
            not_charged: false,
            video: self.video.clone(),
            created: ahora(),
            finished: None,
            clip: None,
            frames: vec![],
            kept: false,
        };
        let request = Request {
            job: shot.job.clone(),
            model,
            route,
            quality: self.quality,
            seconds: self.seconds,
            shape: self.shape,
            prompt,
            seed: seed as u32,
            pictures,
        };
        Ok((shot, request))
    }
}

impl Queue {
    pub fn new(project: PathBuf, manifest: Manifest, changed: Sender<()>) -> Self {
        // One that cannot be read is shown as none, and every change reads it again before writing.
        let (stills, stills_aside) = stills::read(&project).unwrap_or_default();
        let live = Live { stills, stills_aside, ..Live::default() };
        Self {
            project,
            manifest: Arc::new(Mutex::new(manifest)),
            live: Arc::new(Mutex::new(live)),
            asking: Arc::new(Semaphore::new(AT_ONCE)),
            addresses: Addresses::default(),
            pace: Pace::default(),
            changed,
        }
    }

    pub fn project(&self) -> &Path {
        &self.project
    }

    pub fn manifest(&self) -> MutexGuard<'_, Manifest> {
        hold(&self.manifest)
    }

    pub fn shot(&self, id: &str) -> Option<Shot> {
        self.manifest().shot(id).cloned()
    }

    pub fn coming(&self, id: &str) -> Option<(u64, Option<u64>)> {
        hold(&self.live).coming.get(id).copied()
    }

    pub fn is_stopping(&self, id: &str) -> bool {
        hold(&self.live).stopping.contains(id)
    }

    pub fn account(&self, provider: Provider) -> Option<Trouble> {
        hold(&self.live).account.get(&provider).cloned()
    }

    /// Where the list of shots is that somebody else changed while Lup was open, if it could not be understood.
    pub fn set_aside(&self) -> Option<PathBuf> {
        hold(&self.live).aside.clone()
    }

    /// Why the manifest is not being written, if it is so.
    pub fn unwritten(&self) -> Option<String> {
        hold(&self.live).unwritten.clone()
    }

    /// The key has been changed: what was wrong with the other says nothing of this one.
    pub fn forget_account(&self, provider: Provider) {
        let mut live = hold(&self.live);
        live.account.remove(&provider);
        // Each account has its own prices.
        live.estimates.clear();
        live.still_prices.clear();
        drop(live);
        self.says();
    }

    fn says(&self) {
        // If one is already waiting to be heard, that is enough.
        self.changed.try_send(()).ok();
    }

    /// Before writing over the file, what somebody else may have put in it since: a `git pull` with Lup open brings shots.
    fn takes_in_the_file(&self, held: &mut Manifest) -> Result<(), String> {
        let (theirs, aside) = Manifest::read(&self.project).map_err(|why| match why {
            Unusable::Newer => t!("studio.newer").into_owned(),
            Unusable::Locked(why) => why,
        })?;
        let mut live = hold(&self.live);
        live.aside = aside.or(live.aside.take());
        held.takes_in(theirs, &self.project, &live.gone);
        Ok(())
    }

    /// A change that has to be on the disk before going on. If it cannot be written it is as if it had not happened.
    fn writes<T>(&self, change: impl FnOnce(&mut Manifest) -> T) -> Result<T, String> {
        let _turn = hold(&TURN);
        // On a copy: the window is drawn from the other, and does not wait for the disk.
        let mut next = self.manifest().clone();
        self.takes_in_the_file(&mut next)?;
        let result = change(&mut next);
        next.write(&self.project).map_err(|error| error.to_string())?;
        *self.manifest() = next;
        hold(&self.live).unwritten = None;
        self.says();
        Ok(result)
    }

    /// A change that has already happened out there: it is kept even if it cannot be written, and goes in with the next.
    pub fn notes<T>(&self, change: impl FnOnce(&mut Manifest) -> T) -> T {
        let _turn = hold(&TURN);
        let mut next = self.manifest().clone();
        let read = self.takes_in_the_file(&mut next);
        let result = change(&mut next);
        // One that cannot be read is not written over.
        let written = read.and_then(|()| next.write(&self.project).map_err(|error| error.to_string()));
        *self.manifest() = next;
        hold(&self.live).unwritten = written.err();
        self.says();
        result
    }

    /// A new video, with the most it may cost. It is on the disk when this returns its id.
    pub fn starts_video(&self, name: &str, limit_micro_usd: u64) -> Result<String, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let video = Video { id: id.clone(), name: name.into(), limit_micro_usd, forgotten_micro_usd: BTreeMap::new(), created: ahora() };
        self.writes(|manifest| manifest.videos.push(video))?;
        Ok(id)
    }

    /// Only because the person says so. What was already sent goes on, though it no longer fits.
    pub fn limits(&self, video: &str, limit_micro_usd: u64) -> Result<(), String> {
        self.writes(|manifest| {
            if let Some(video) = manifest.video_mut(video) {
                video.limit_micro_usd = limit_micro_usd;
            }
        })
    }

    /// The person has looked at their panel, and one that gave no clip was not charged.
    pub fn was_not_charged(&self, id: &str) {
        self.changes(id, |shot| shot.not_charged |= shot.is_in_doubt());
    }

    /// Takes out of the list one that gave no clip. Those that did stay: their files are the person's. What it may have cost
    /// stays in its video.
    pub fn forgets(&self, id: &str) {
        let has_ended = |shot: &Shot| (shot.state.is_over() || shot.state == State::Unknown) && shot.clip.is_none();
        let Some(shot) = self.shot(id).filter(has_ended) else { return };
        hold(&self.live).gone.insert(shot.job);
        self.notes(|manifest| {
            let Some(at) = manifest.shots.iter().position(|shot| shot.id == id && has_ended(shot)) else { return };
            let shot = manifest.shots.remove(at);
            if let Some(video) = shot.video.as_ref().and_then(|video| manifest.video_mut(video)) {
                let cost = shot.costs();
                // With a 0 too, if the person says so: somebody else may have taken it off as charged.
                if cost > 0 || shot.not_charged {
                    video.forgotten_micro_usd.insert(shot.job, cost);
                }
            }
        });
    }

    fn becomes(&self, id: &str, state: State) {
        // It is said at each look, and most say the same.
        if self.shot(id).is_some_and(|shot| shot.state != state) {
            self.changes(id, |shot| shot.state = state);
        }
    }

    /// On the shot as it is once the file has been read, and not on what was known of it before.
    fn changes(&self, id: &str, change: impl FnOnce(&mut Shot)) {
        self.notes(|manifest| {
            if let Some(shot) = manifest.shot_mut(id) {
                change(shot);
            }
        });
    }

    // -----------------------------------------------------------------------------------------
    // The price

    /// The last known. None if it is not known, and `needs_price` says whether it is worth asking.
    pub fn price(&self, order: &Order) -> Option<Price> {
        let (_, route) = order.route()?;
        let live = hold(&self.live);
        let estimate = live.estimates.get(&order.kindred()).filter(|(_, when)| when.elapsed() <= price::FRESH);
        let estimate = estimate.and_then(|(price, _)| *price);
        // An offer is only believed when fal is sure of it: a guess is never under what its page says.
        if let Some(price) = estimate.filter(|price| !price.about) {
            return Some(price);
        }
        let card = live.cards.get(route.card).and_then(|(card, _)| card.as_ref());
        let Some(price) = price::of(route.size(order.quality), order.seconds, card) else { return estimate };
        let apart = match (order.with(), route.dearer_cast) {
            (With::Cast(many), Some((free, each))) => each * many.saturating_sub(free) as u64,
            _ => 0,
        };
        Some(Price { micro: (price.micro + apart).max(estimate.map_or(0, |guess| guess.micro)), ..price })
    }

    /// Whether its provider has never been asked, or was too long ago.
    pub fn needs_price(&self, order: &Order) -> bool {
        let Some((_, route)) = order.route() else { return false };
        let live = hold(&self.live);
        let when = match route.provider {
            Provider::Fal => live.estimates.get(&order.kindred()).map(|(_, when)| when),
            Provider::Runware => live.cards.get(route.card).map(|(_, when)| when),
        };
        when.is_none_or(|when| when.elapsed() > price::FRESH)
    }

    /// Whether nobody is asking for it yet. From then on somebody is, until `asked_for_the_window` ends.
    pub fn asks_first(&self, order: &Order) -> bool {
        hold(&self.live).asking.insert(order.kindred())
    }

    /// For a price that is only looked at. If it does not come it waits before it can be asked for again: each answer draws
    /// the window, and drawing it is what asks.
    pub async fn asked_for_the_window(&self, order: &Order) {
        self.fetch_price(order).await;
        if self.needs_price(order) {
            Timer::after(self.pace.longest).await;
        }
        hold(&self.live).asking.remove(&order.kindred());
        self.says();
    }

    /// Asks its provider if it is needed. A rate card that does not come leaves the one there was, which is then too old to
    /// send anything with. Where fal does not answer, the price of its page is left, which says that it is only about that.
    pub async fn fetch_price(&self, order: &Order) {
        let Some((_, route)) = order.route().filter(|_| self.needs_price(order)) else { return };
        match route.provider {
            Provider::Runware => {
                if let Ok(card) = unblock(move || price::fetch_card(route)).await {
                    hold(&self.live).cards.insert(route.card, (card, Instant::now()));
                }
            }
            Provider::Fal => {
                let (Some(asks), at) = (order.without_the_persons(), self.addresses.fal_prices.clone()) else { return };
                let estimate = unblock(move || fal::estimate(&at, &asks, &almacen::lee(Provider::Fal.key_id())?)).await;
                hold(&self.live).estimates.insert(order.kindred(), (estimate, Instant::now()));
            }
        }
        self.says();
    }

    // -----------------------------------------------------------------------------------------
    // Sending

    /// Everything up to the moment before paying: the shot is on the disk when this returns.
    pub async fn write_down(&self, order: Order, agreed: Price) -> Result<Written, NotShot> {
        order.route().ok_or(NotShot::NotOffered)?;
        let project = self.project.clone();
        let order = unblock(move || {
            let (named, _) = cast::named(&order.prompt, &cast::all(&project));
            Order { cast: named.len(), ..order }
        })
        .await;
        self.fetch_price(&order).await;
        if self.needs_price(&order) {
            return Err(NotShot::NoPrice);
        }
        let price = self.price(&order).ok_or(NotShot::NoPrice)?;
        if price.is_more_than(agreed) {
            return Err(NotShot::PriceUp(price));
        }
        let this = self.clone();
        unblock(move || {
            let key = almacen::lee(order.provider.key_id()).ok_or(NotShot::NoKey)?;
            // It is given its name when it is written down.
            let (shot, request) = order.prepare(&this.project, String::new(), price)?;
            let id = this
                .writes(|manifest| {
                    if let Some(video) = &shot.video {
                        let purse = manifest.purse(video).ok_or(NotShot::NoVideo)?;
                        if !purse.fits(price) {
                            return Err(NotShot::OverLimit(purse));
                        }
                    }
                    let id = manifest.next_id(&this.project);
                    manifest.shots.push(Shot { id: id.clone(), ..shot });
                    Ok(id)
                })
                .map_err(NotShot::Disk)??;
            Ok(Written { id, request, key })
        })
        .await
    }

    /// Sends it, once, and goes with it until the end. It can only be called with what `write_down` gave, which is used up.
    pub async fn shoot(&self, written: Written) {
        let Written { id, request, key } = written;
        let (addresses, provider) = (self.addresses.clone(), request.route.provider);
        let sent = unblock(move || addresses.send(&request, &key)).await;
        // Its name is known, so it can be looked for.
        if sent == Sent::Unknown && provider.finds_lost_shots() {
            self.changes(&id, |shot| shot.remote = Some(shot.job.clone()));
            return self.follow(&id).await;
        }
        match self.how_it_left(sent, provider) {
            Ok(remote) => {
                self.changes(&id, |shot| (shot.remote, shot.state) = (Some(remote), State::Waiting { ahead: None }));
                self.follow(&id).await;
            }
            Err(state) => self.becomes(&id, state),
        }
    }

    /// What an answer to something that was sent means: the provider's name for it, or how it is left.
    fn how_it_left(&self, sent: Sent, provider: Provider) -> Result<String, State> {
        let over = |kind, said: &str| State::Failed { why: Trouble { kind, said: said.into() } };
        Err(match sent {
            Sent::Taken(remote) => return Ok(remote),
            Sent::Unknown => State::Unknown,
            Sent::Refused(why) => {
                if matches!(why.kind, Kind::Key | Kind::Balance) {
                    hold(&self.live).account.insert(provider, why.clone());
                }
                State::Failed { why }
            }
            Sent::Busy => over(Kind::Busy, ""),
            Sent::NotSent(why) => over(Kind::Offline, &why.dicho(provider.name())),
        })
    }

    /// What was left halfway when Lup was closed. It has to be asked before anything new is sent.
    pub fn halfway(&self) -> HashSet<String> {
        let shots: Vec<String> = self.manifest().shots.iter().filter(|shot| shot.state.is_going()).map(|shot| shot.id.clone()).collect();
        let stills = self.stills().into_iter().filter(|still| still.state.is_going()).map(|still| still.id);
        shots.into_iter().chain(stills).collect()
    }

    /// Goes on with those. Nothing here sends anything that costs money. Returns those to follow. It writes on the disk, once:
    /// not on the window's thread.
    fn picks_up(&self, halfway: &HashSet<String>) -> Vec<String> {
        let nobody_heard = |shot: &Shot| halfway.contains(&shot.id) && shot.state.is_going() && shot.remote.is_none();
        let some = self.manifest().shots.iter().any(nobody_heard);
        if some {
            self.notes(|manifest| {
                for shot in manifest.shots.iter_mut().filter(|shot| nobody_heard(shot)) {
                    if shot.provider.finds_lost_shots() {
                        shot.remote = Some(shot.job.clone());
                    } else {
                        shot.state = State::Unknown;
                    }
                }
            });
        }
        let mut going: Vec<String> = {
            let manifest = self.manifest();
            manifest.shots.iter().filter(|shot| halfway.contains(&shot.id) && shot.state.is_going()).map(|shot| shot.id.clone()).collect()
        };
        // The stills the same: all of them written once.
        let unheard = |still: &Still| halfway.contains(&still.id) && still.state.is_going() && still.remote.is_none();
        if self.stills().iter().any(unheard) {
            self.stills_change(|all| all.iter_mut().filter(|still| unheard(still)).for_each(|still| still.state = State::Unknown));
        }
        let stills = self.stills().into_iter().filter(|still| halfway.contains(&still.id) && still.state.is_going());
        going.extend(stills.map(|still| still.id));
        going
    }

    /// The same, and follows them all until they are over.
    pub async fn goes_on_with(&self, halfway: HashSet<String>) {
        let this = self.clone();
        let going = unblock(move || this.picks_up(&halfway)).await;
        let follows = |id: String| {
            let this = self.clone();
            smol::spawn(async move {
                if id.starts_with("still-") { this.follow_still(&id).await } else { this.follow(&id).await }
            })
        };
        let all: Vec<_> = going.into_iter().map(follows).collect();
        for one in all {
            one.await;
        }
    }

    // -----------------------------------------------------------------------------------------
    // Asking for it

    /// Asks for a shot until it is over. Two at once would bring the clip twice: the second leaves it to the first.
    pub async fn follow(&self, id: &str) {
        if !hold(&self.live).followed.insert(id.to_string()) {
            return;
        }
        self.asks_until_over(id).await;
        let mut live = hold(&self.live);
        live.followed.remove(id);
        live.stopping.remove(id);
        live.coming.remove(id);
        drop(live);
        self.says();
    }

    async fn asks_until_over(&self, id: &str) {
        let (mut wait, mut not_found, mut unclear, mut lost) = (self.pace.shortest, 0, 0, 0);
        loop {
            let Some(shot) = self.shot(id).filter(|shot| shot.state.is_going()) else { return };
            let route = Model::of(&shot.model).and_then(|model| model.route(shot.provider));
            let (Some(route), Some(remote)) = (route, shot.remote.clone()) else { return self.becomes(id, State::Unknown) };
            let addresses = self.addresses.clone();
            let look = {
                // Before `unblock`, which starts as soon as it is called.
                let _turn = self.asking.acquire().await;
                unblock(move || {
                    let key = almacen::lee(shot.provider.key_id())?;
                    Some(addresses.look(route, &remote, &key))
                })
                .await
            };
            // It is asked often at first, and then less and less.
            wait = (wait + wait / 4).min(self.pace.longest);
            if !matches!(look, Some(Look::Account(_)) | None) {
                hold(&self.live).account.remove(&shot.provider);
            }
            // In a row: one of them now and then, in the hours a shot can take, says nothing.
            not_found = if look == Some(Look::NoRecord) { not_found + 1 } else { 0 };
            // A date that has not come yet is not to be believed: it is as good as an old one.
            let age = ahora().checked_sub(shot.created).unwrap_or(u64::MAX);
            let nothing_said = matches!(look, None | Some(Look::NoAnswer | Look::Account(_)));
            unclear = if look == Some(Look::Unclear) || nothing_said && age > KEPT { unclear + 1 } else { 0 };
            if unclear >= UNCLEAR {
                return self.becomes(id, State::Unknown);
            }
            match look {
                // Without a key it cannot be asked. It is still there.
                None => {}
                Some(Look::Waiting(ahead)) => self.becomes(id, State::Waiting { ahead }),
                Some(Look::Making) => self.becomes(id, State::Making),
                Some(Look::Unclear | Look::NoAnswer) => {}
                Some(Look::Account(why)) => {
                    hold(&self.live).account.insert(shot.provider, why);
                    self.says();
                }
                Some(Look::Failed(why)) => {
                    let state = if self.is_stopping(id) { State::Cancelled } else { State::Failed { why } };
                    return self.changes(id, |shot| (shot.state, shot.finished) = (state, Some(ahora())));
                }
                Some(Look::NoRecord) => {
                    let stopping = self.is_stopping(id);
                    if not_found >= NOT_FOUND && (stopping || age >= self.pace.settles) {
                        return self.becomes(id, if stopping { State::Cancelled } else { State::Unknown });
                    }
                }
                Some(Look::Done(output)) => {
                    self.changes(id, |shot| {
                        shot.state = State::Saving;
                        shot.charged_micro_usd = output.micro.or(shot.charged_micro_usd);
                        shot.seed = output.seed.unwrap_or(shot.seed);
                    });
                    match self.saves(id, output.address).await {
                        Ok(()) => return self.takes_frames(id).await,
                        // The line may have been cut. It is asked again where the clip is.
                        Err(NotSaved::Lost) if lost < 3 => lost += 1,
                        Err(why) => return self.becomes(id, State::NotSaved { why }),
                    }
                }
            }
            Timer::after(wait).await;
        }
    }

    async fn saves(&self, id: &str, address: String) -> Result<(), NotSaved> {
        let path = clip_of(id);
        let (this, name, at) = (self.clone(), id.to_string(), path.clone());
        unblock(move || {
            let to = to_write(&this.project, &at).map_err(|error| NotSaved::Disk(error.to_string()))?;
            let mut said = Instant::now();
            clip::save(&address, &to, |come, whole| {
                hold(&this.live).coming.insert(name.clone(), (come, whole));
                if said.elapsed() > Duration::from_millis(200) {
                    said = Instant::now();
                    this.says();
                }
            })
        })
        .await?;
        self.changes(id, |shot| (shot.state, shot.clip, shot.finished) = (State::Ready, Some(path), Some(ahora())));
        Ok(())
    }

    /// The pictures to look through the clip. Without ffmpeg there are none, and the clip is as good.
    pub async fn takes_frames(&self, id: &str) {
        let Some(shot) = self.shot(id).filter(|shot| shot.state == State::Ready && shot.frames.is_empty()) else { return };
        let (Some(clip), project, name) = (shot.clip, self.project.clone(), id.to_string()) else { return };
        let taken = unblock(move || {
            let ffmpeg = Ffmpeg::find()?;
            let clip = clip_at(&project, &clip)?;
            // Each of them, and not only their folder: any could be a link.
            let to: Vec<PathBuf> = (1..=FRAMES).map(|n| to_write(&project, &frame_of(&name, n))).collect::<Result<_, _>>().ok()?;
            ffmpeg.frames(&clip, shot.seconds, |n| to[n - 1].clone()).ok()
        });
        if let Some(taken) = taken.await {
            self.changes(id, |shot| shot.frames = (1..=taken).map(|n| frame_of(&shot.id, n)).collect());
        }
    }

    /// Tries again to bring one that is finished there. It costs nothing.
    pub async fn save_again(&self, id: &str) {
        if self.shot(id).is_some_and(|shot| matches!(shot.state, State::NotSaved { .. })) {
            self.becomes(id, State::Saving);
            self.follow(id).await;
        }
    }

    /// Asks again for one nobody knows how it ended, if it has a name to be asked for by. It costs nothing.
    pub async fn look_again(&self, id: &str) {
        if self.shot(id).is_some_and(|shot| shot.can_be_looked_for()) {
            self.changes(id, |shot| {
                // Reading the file may have said how it ended.
                if shot.can_be_looked_for() {
                    shot.state = State::Waiting { ahead: None };
                }
            });
            self.follow(id).await;
        }
    }

    /// Asks the provider to leave it. Whether it was in time is said by the next answer about the shot.
    pub async fn stop(&self, id: &str) -> Stopped {
        let Some(shot) = self.shot(id).filter(|shot| shot.state.is_going()) else { return Stopped::TooLate };
        let route = Model::of(&shot.model).and_then(|model| model.route(shot.provider));
        let (Some(route), Some(remote)) = (route, shot.remote) else { return Stopped::NoAnswer };
        hold(&self.live).stopping.insert(id.to_string());
        self.says();
        let addresses = self.addresses.clone();
        let stopped = unblock(move || {
            almacen::lee(shot.provider.key_id()).map_or(Stopped::NoAnswer, |key| addresses.stop(route, &remote, &key))
        })
        .await;
        if stopped != Stopped::Yes {
            hold(&self.live).stopping.remove(id);
            self.says();
        }
        stopped
    }
}

// ---------------------------------------------------------------------------------------------
// Still pictures. The same order as a shot: the price is looked at again, it is written down whole, with what it takes out
// of its video, it is sent once, what is not a clear answer is `Unknown`, and it is asked for until it is over.
//
// What a still takes out of a video is kept in the video itself, under the still's job, where the money of what is not in
// the list of shots goes: so the limit counts both, whichever is made first.

impl Queue {
    pub fn stills(&self) -> Vec<Still> {
        hold(&self.live).stills.clone()
    }

    pub fn still(&self, id: &str) -> Option<Still> {
        hold(&self.live).stills.iter().find(|still| still.id == id).cloned()
    }

    /// What one would cost: fal's published price, or what fal has said since if that is more. It is exact only if fal has
    /// called that same amount exact.
    pub fn still_price(&self, order: &StillOrder) -> Option<Price> {
        let model = StillModel::of(order.model)?;
        let published = price::still(model, order.resolution, order.references.len(), order.prompt.trim().chars().count());
        let said = hold(&self.live).still_prices.get(&(model.id, order.resolution, order.references.len())).copied();
        let Some(said) = said else { return Some(published) };
        let micro = said.micro.max(published.micro);
        Some(Price { micro, about: said.about || said.micro < micro })
    }

    /// Where the list of stills is that could not be understood.
    pub fn set_aside_stills(&self) -> Option<PathBuf> {
        hold(&self.live).stills_aside.clone()
    }

    /// Takes in what the list in the file has, and notes where it went if it could not be understood.
    fn takes_in_the_stills(&self, ours: &mut Vec<Still>) -> Result<(), String> {
        let (theirs, aside) = stills::read(&self.project)?;
        let mut live = hold(&self.live);
        live.stills_aside = aside.or(live.stills_aside.take());
        drop(live);
        stills::takes_in(&self.project, ours, theirs);
        Ok(())
    }

    fn still_changes(&self, id: &str, change: impl FnOnce(&mut Still)) {
        self.stills_change(|all| {
            if let Some(still) = all.iter_mut().find(|still| still.id == id) {
                change(still);
            }
        });
    }

    /// Changes the list, as the file has it now. What is noted has already happened out there: it is kept even if it cannot
    /// be written.
    fn stills_change(&self, change: impl FnOnce(&mut [Still])) {
        let _turn = hold(&TURN);
        let mut all = self.stills();
        let read = self.takes_in_the_stills(&mut all);
        change(&mut all);
        let written = read.and_then(|()| stills::write(&self.project, &all));
        let mut live = hold(&self.live);
        live.stills = all;
        // Only the shots' own list says that all is well again.
        live.unwritten = written.err().or(live.unwritten.take());
        drop(live);
        self.says();
    }

    /// Puts in its video what a still takes out of it, as it stands now.
    fn counts_still(&self, id: &str) {
        let Some(Still { video: Some(video), job, .. }) = self.still(id) else { return };
        let costs = self.still(id).map_or(0, |still| still.costs());
        self.notes(|manifest| {
            if let Some(video) = manifest.video_mut(&video) {
                video.forgotten_micro_usd.insert(job, costs);
            }
        });
    }

    /// Everything up to the moment before paying: the still is on the disk when this returns.
    pub async fn write_down_still(&self, order: StillOrder, agreed: Price) -> Result<WrittenStill, NotShot> {
        let this = self.clone();
        unblock(move || this.writes_down_still(order, agreed)).await
    }

    fn writes_down_still(&self, order: StillOrder, agreed: Price) -> Result<WrittenStill, NotShot> {
        let model = StillModel::of(order.model).ok_or(NotShot::NotOffered)?;
        let prompt = order.prompt.trim().to_string();
        if prompt.is_empty() {
            return Err(NotShot::Empty);
        }
        if let Some(over) = model.longest_prompt.and_then(|longest| prompt.chars().count().checked_sub(longest)).filter(|over| *over > 0) {
            return Err(NotShot::TooLong(over));
        }
        if order.references.len() > MOST_REFERENCES || order.transparent && !model.transparent() {
            return Err(NotShot::NotOffered);
        }
        if order.references.is_empty() && model.from_words.is_none() {
            return Err(NotShot::NothingToChange);
        }
        let pictures = order.references.iter().map(|path| as_data(&self.project, path)).collect::<Result<Vec<_>, _>>()?;
        let key = almacen::lee(Provider::Fal.key_id()).ok_or(NotShot::NoKey)?;
        // fal is asked what it would cost at the person's own prices, with nothing of theirs in the question.
        let blank = StillOrder { prompt: "still".into(), ..order.clone() };
        let (endpoint, input) = stills::request(model, &blank, &vec![DOT.to_string(); pictures.len()]);
        let said = fal::estimate_of(&self.addresses.fal_prices, &endpoint, &input, &key);
        let asked = (model.id, order.resolution, pictures.len());
        match said {
            // A guess counts too: when it is more, it is the price.
            Some(said) => {
                hold(&self.live).still_prices.insert(asked, said);
            }
            // It does not say now: what it said before stays, and is only about that.
            None => {
                if let Some(before) = hold(&self.live).still_prices.get_mut(&asked) {
                    before.about = true;
                }
            }
        }
        let price = self.still_price(&order).ok_or(NotShot::NoPrice)?;
        // To the thousandth, as it was read on the button.
        if price.micro > agreed.micro {
            self.says();
            return Err(NotShot::PriceUp(price));
        }
        let (endpoint, body) = stills::request(model, &order, &pictures);
        let job = uuid::Uuid::new_v4().to_string();
        let mut listed = None;
        // With the list held: two at once do not both take what is left.
        let written = self.writes(|manifest| {
            if let Some(video) = &order.video {
                let purse = manifest.purse(video).ok_or(NotShot::NoVideo)?;
                if !purse.fits(price) {
                    return Err(NotShot::OverLimit(purse));
                }
            }
            let mut all = self.stills();
            self.takes_in_the_stills(&mut all).map_err(NotShot::Disk)?;
            let id = stills::next_id(&self.project, &all);
            all.push(Still {
                id: id.clone(),
                job: job.clone(),
                remote: None,
                state: State::Sending,
                model: model.id.into(),
                prompt: prompt.clone(),
                references: order.references.clone(),
                resolution: order.resolution,
                aspect: order.aspect,
                transparent: order.transparent,
                micro_usd: price.micro,
                not_charged: false,
                video: order.video.clone(),
                created: ahora(),
                file: None,
            });
            stills::write(&self.project, &all).map_err(NotShot::Disk)?;
            hold(&self.live).stills = all;
            listed = Some(id.clone());
            if let Some(video) = order.video.as_ref().and_then(|video| manifest.video_mut(video)) {
                video.forgotten_micro_usd.insert(job.clone(), price.micro);
            }
            Ok(id)
        });
        match written {
            Ok(id) => Ok(WrittenStill { id: id?, endpoint, body, key }),
            Err(why) => {
                // It is not going to leave, and the list says so instead of showing one that nobody knows about.
                if let Some(id) = listed {
                    let why = Trouble { kind: Kind::Offline, said: String::new() };
                    self.still_changes(&id, |still| still.state = State::Failed { why });
                }
                Err(NotShot::Disk(why))
            }
        }
    }

    /// Sends it, once, and goes with it until the end. It can only be called with what `write_down_still` gave.
    pub async fn shoot_still(&self, written: WrittenStill) {
        let WrittenStill { id, endpoint, body, key } = written;
        let at = self.addresses.fal.clone();
        let sent = unblock(move || fal::send_still(&at, &endpoint, &body, &key)).await;
        match self.how_it_left(sent, Provider::Fal) {
            Ok(remote) => {
                self.still_changes(&id, |still| (still.remote, still.state) = (Some(remote), State::Waiting { ahead: None }));
                self.follow_still(&id).await;
            }
            Err(state) => {
                self.still_changes(&id, |still| still.state = state);
                self.counts_still(&id);
            }
        }
    }

    /// Asks for a still until it is over. Asking costs nothing.
    pub async fn follow_still(&self, id: &str) {
        if !hold(&self.live).followed.insert(id.to_string()) {
            return;
        }
        self.asks_for_still(id).await;
        // How it ended may change what it takes out of its video, as with one said not to be charged that then arrives.
        self.counts_still(id);
        hold(&self.live).followed.remove(id);
        self.says();
    }

    async fn asks_for_still(&self, id: &str) {
        let (mut wait, mut not_found, mut unclear, mut lost) = (self.pace.shortest, 0, 0, 0);
        let becomes = |state: State| {
            // It is said at each look, and most say the same.
            if self.still(id).is_some_and(|still| still.state != state) {
                self.still_changes(id, |still| still.state = state);
            }
        };
        loop {
            let Some(still) = self.still(id).filter(|still| still.state.is_going()) else { return };
            let (Some(model), Some(remote)) = (StillModel::of(&still.model), still.remote.clone()) else { return becomes(State::Unknown) };
            let at = self.addresses.fal.clone();
            let look = {
                let _turn = self.asking.acquire().await;
                unblock(move || Some(fal::look_still(&at, model.app, &remote, &almacen::lee(Provider::Fal.key_id())?))).await
            };
            wait = (wait + wait / 4).min(self.pace.longest);
            if !matches!(look, Some(Look::Account(_)) | None) {
                hold(&self.live).account.remove(&Provider::Fal);
            }
            // By the same measure as a shot.
            not_found = if look == Some(Look::NoRecord) { not_found + 1 } else { 0 };
            let age = ahora().checked_sub(still.created).unwrap_or(u64::MAX);
            let nothing_said = matches!(look, None | Some(Look::NoAnswer | Look::Account(_)));
            unclear = if look == Some(Look::Unclear) || nothing_said && age > KEPT { unclear + 1 } else { 0 };
            if unclear >= UNCLEAR {
                return becomes(State::Unknown);
            }
            match look {
                None | Some(Look::Unclear | Look::NoAnswer) => {}
                Some(Look::Waiting(ahead)) => becomes(State::Waiting { ahead }),
                Some(Look::Making) => becomes(State::Making),
                Some(Look::Account(why)) => {
                    hold(&self.live).account.insert(Provider::Fal, why);
                    self.says();
                }
                // It was taken, so it may have been charged: it goes on counting.
                Some(Look::Failed(why)) => return becomes(State::Failed { why }),
                Some(Look::NoRecord) => {
                    if not_found >= NOT_FOUND && age >= self.pace.settles {
                        return becomes(State::Unknown);
                    }
                }
                Some(Look::Done(output)) => {
                    becomes(State::Saving);
                    let (project, name) = (self.project.clone(), id.to_string());
                    match unblock(move || stills::save(&output.address, &project, &name)).await {
                        Ok(file) => return self.still_changes(id, |still| (still.state, still.file) = (State::Ready, Some(file))),
                        // The line may have been cut. It is asked again where the picture is.
                        Err(NotSaved::Lost) if lost < 3 => lost += 1,
                        Err(why) => return becomes(State::NotSaved { why }),
                    }
                }
            }
            Timer::after(wait).await;
        }
    }

    /// Brings again one that is made there and did not get here, or asks once more for one nobody knows how it ended. It
    /// costs nothing.
    pub async fn look_for_still(&self, id: &str) {
        let there = |still: &Still| {
            matches!(still.state, State::NotSaved { .. }) || still.state == State::Unknown && still.remote.is_some()
        };
        if self.still(id).is_some_and(|still| there(&still)) {
            self.still_changes(id, |still| {
                if there(still) {
                    still.state = State::Waiting { ahead: None };
                }
            });
            // On its way again, it counts again.
            self.counts_still(id);
            self.follow_still(id).await;
        }
    }

    /// The person has looked at their panel, and one that gave no picture was not charged.
    pub fn still_was_not_charged(&self, id: &str) {
        self.still_changes(id, |still| still.not_charged |= still.is_in_doubt());
        self.counts_still(id);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use serde_json::json;
    use smol::block_on;
    use smol::future::FutureExt as _;

    use super::super::clip::tests::small_clip;
    use super::super::manifest::tests::{Project, shot};
    use super::*;
    use crate::claves::direccion::Direccion;

    /// A fal of our own, that goes through what it has to say to each question in order and repeats the last.
    struct Fal {
        at: String,
        heard: Arc<Mutex<Vec<String>>>,
        /// The status of the answer with the clip's address.
        result: Arc<Mutex<u16>>,
    }

    /// What it answers when it is sent a shot.
    #[derive(Clone, Copy)]
    enum Sends {
        Says(u16, &'static str),
        /// It takes it and hangs up.
        HangsUp,
    }

    const TAKEN: Sends = Sends::Says(200, r#"{"request_id":"764cabcf-b745-4b3e-ae38-1200304cf45b"}"#);

    impl Fal {
        fn that(sends: Sends, looks: Vec<(u16, &'static str)>, clips: Vec<(u16, String)>) -> Self {
            Self::pricing(None, sends, looks, clips)
        }

        /// With what it says a shot costs.
        fn pricing(price: Option<&'static str>, sends: Sends, looks: Vec<(u16, &'static str)>, clips: Vec<(u16, String)>) -> Self {
            let listens = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", listens.local_addr().unwrap());
            let heard: Arc<Mutex<Vec<String>>> = Arc::default();
            let result = Arc::new(Mutex::new(200));
            let (own, hears, ends) = (at.clone(), heard.clone(), result.clone());
            std::thread::spawn(move || {
                let (mut looked, mut brought) = (0, 0);
                for call in listens.incoming() {
                    let Ok(mut call) = call else { return };
                    let (mut read, mut piece) = (vec![], [0; 65_536]);
                    loop {
                        let n = call.read(&mut piece).unwrap_or(0);
                        read.extend_from_slice(&piece[..n]);
                        let text = String::from_utf8_lossy(&read);
                        let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                            let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
                            body.len() >= length.unwrap_or(0)
                        });
                        if whole || n == 0 {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&read).into_owned();
                    let first = text.lines().next().unwrap_or_default().to_string();
                    hold(&hears).push(text);
                    let (status, says) = if first.starts_with("POST /estimate") {
                        price.map_or((500, String::new()), |total| {
                            // With a "~" in front, it is only a guess.
                            let (sure, total) = total.strip_prefix('~').map_or(("exact", total), |total| ("approximate", total));
                            (200, json!({"currency": "USD", "confidence": sure, "cost_total": total, "items": [{"status": "complete"}]}).to_string())
                        })
                    } else if first.starts_with("POST") {
                        match sends {
                            Sends::Says(status, says) => (status, says.to_string()),
                            Sends::HangsUp => continue,
                        }
                    } else if first.starts_with("PUT") {
                        (202, "{}".into())
                    } else if first.contains("/status") {
                        looked += 1;
                        let (status, says) = looks[(looked - 1).min(looks.len() - 1)];
                        (status, says.to_string())
                    } else if first.contains("/requests/") && *hold(&ends) != 200 {
                        (*hold(&ends), String::new())
                    } else if first.contains("/requests/") {
                        let made = format!("{own}/clip.mp4");
                        (200, json!({"video": {"url": made}, "images": [{"url": made}], "seed": 99}).to_string())
                    } else {
                        brought += 1;
                        clips[(brought - 1).min(clips.len() - 1)].clone()
                    };
                    write!(call, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{says}", says.len()).ok();
                }
            });
            Self { at, heard, result }
        }

        fn with_result(self, status: u16) -> Self {
            *hold(&self.result) = status;
            self
        }

        fn count(&self, starts: &str) -> usize {
            hold(&self.heard).iter().filter(|text| text.starts_with(starts)).count()
        }
    }

    const DONE: (u16, &str) = (200, r#"{"status":"COMPLETED"}"#);
    const MAKING: (u16, &str) = (202, r#"{"status":"IN_PROGRESS"}"#);
    const IN_LINE: (u16, &str) = (202, r#"{"status":"IN_QUEUE","queue_position":1}"#);

    fn queue(project: &Project, fal: &Fal) -> Queue {
        almacen::guarda(Provider::Fal.key_id(), &Clave::nueva("invented-key-1234567890").unwrap()).unwrap();
        let (changed, _) = smol::channel::bounded(1);
        let (manifest, _) = Manifest::read(&project.0).unwrap();
        let mut queue = Queue::new(project.0.clone(), manifest, changed);
        queue.addresses.fal = Direccion::de(&fal.at).unwrap();
        queue.addresses.fal_prices = Direccion::de(&format!("{}/estimate", fal.at)).unwrap();
        queue.pace = Pace { shortest: Duration::from_millis(5), longest: Duration::from_millis(10), settles: 0 };
        queue
    }

    fn order() -> Order {
        Order {
            model: "wan-3.0",
            provider: Provider::Fal,
            quality: Quality::Draft,
            seconds: 5,
            shape: Shape::Wide,
            prompt: " a harbour at dawn ".into(),
            cast: 0,
            seed: None,
            first_frame: None,
            last_frame: None,
            follows: None,
            master_of: None,
            take_of: None,
            video: None,
            thread: None,
        }
    }

    const AGREED: Price = Price { micro: 250_000, about: true };

    fn shoot(queue: &Queue, order: Order) -> Result<Shot, NotShot> {
        block_on(async {
            let written = queue.write_down(order, AGREED).await?;
            let id = written.id.clone();
            queue.shoot(written).await;
            Ok(queue.shot(&id).unwrap())
        })
    }

    #[test]
    fn from_the_order_to_the_clip_in_the_project_paying_once() {
        let project = Project::new("whole");
        let fal = Fal::that(TAKEN, vec![IN_LINE, MAKING, (503, ""), MAKING, DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let shot = shoot(&queue, order()).unwrap();
        assert_eq!((shot.state, shot.id.as_str(), shot.seed, shot.prompt.as_str()), (State::Ready, "shot-001", 99, "a harbour at dawn"));
        assert_eq!(std::fs::read_to_string(project.0.join(".lup/studio/shots/shot-001.mp4")).unwrap(), small_clip());
        assert_eq!(fal.count("POST /alibaba"), 1);
        // What is on the disk is the same, and the key is nowhere in it.
        let written = std::fs::read_to_string(super::super::manifest::file(&project.0)).unwrap();
        assert!(written.contains("shot-001") && !written.contains("invented-key") && !written.contains("clip.mp4\""));
        assert_eq!(Manifest::read(&project.0).unwrap().0, *queue.manifest());
    }

    #[test]
    fn a_lost_answer_is_never_sent_again_nor_called_failed() {
        let project = Project::new("lost");
        for sends in [Sends::HangsUp, Sends::Says(502, "<html>"), Sends::Says(200, "{}")] {
            let fal = Fal::that(sends, vec![DONE], vec![(200, small_clip())]);
            let queue = queue(&project, &fal);
            assert_eq!(shoot(&queue, order()).unwrap().state, State::Unknown);
            assert_eq!(fal.count("POST /alibaba"), 1);
            // Nor when Lup is opened again.
            let again = self::queue(&project, &fal);
            assert!(again.picks_up(&again.halfway()).is_empty());
            assert_eq!(fal.count("POST /alibaba"), 1);
        }
    }

    #[test]
    fn closing_lup_halfway_loses_nothing_and_pays_nothing_more() {
        let project = Project::new("halfway");
        let mut waiting = shot("shot-001", State::Waiting { ahead: None });
        waiting.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
        // This one was leaving when the light went out: nobody knows whether it arrived.
        let leaving = shot("shot-002", State::Sending);
        Manifest { shots: vec![waiting, leaving], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![MAKING, DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        assert_eq!(queue.picks_up(&queue.halfway()), ["shot-001"]);
        block_on(queue.follow("shot-001"));
        assert_eq!((queue.shot("shot-001").unwrap().state, queue.shot("shot-002").unwrap().state), (State::Ready, State::Unknown));
        assert_eq!(fal.count("POST /alibaba"), 0);
    }

    #[test]
    fn nothing_is_sent_if_it_cannot_be_written_down() {
        let project = Project::new("nowhere");
        // A file where the folder should go.
        project.put(".lup", b"in the way");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        assert!(matches!(shoot(&queue, order()), Err(NotShot::Disk(_))));
        assert_eq!(fal.count("POST /alibaba"), 0);
        assert!(queue.manifest().shots.is_empty());
    }

    #[test]
    fn nothing_is_sent_for_more_than_was_agreed_nor_with_something_wrong() {
        let project = Project::new("wrong");
        project.put(".lup/studio/cast/mira.png", b"\x89PNG\r\n\x1a\n");
        project.put(".lup/studio/pictures/notes.png", b"these are notes");
        project.put("secret.png", b"\x89PNG\r\n\x1a\n");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let frame = |path: &str| Some(path.to_string());
        let cases = [
            (Order { prompt: "  ".into(), ..order() }, NotShot::Empty),
            (Order { prompt: "a".repeat(20_001), ..order() }, NotShot::TooLong(1)),
            (Order { seconds: 31, ..order() }, NotShot::NotOffered),
            (Order { model: "veo-3.1-fast", ..order() }, NotShot::NotOffered),
            (Order { model: "h3-max-turbo", prompt: "@mira".into(), ..order() }, NotShot::NoCast),
            (Order { prompt: "@mira".into(), first_frame: frame(".lup/studio/cast/mira.png"), ..order() }, NotShot::FrameAndCast),
            (Order { first_frame: frame(".lup/studio/pictures/notes.png"), ..order() }, NotShot::Picture("notes.png".into())),
            (Order { first_frame: frame("secret.png"), ..order() }, NotShot::Picture("secret.png".into())),
            // Its last picture is not left out quietly.
            (Order { model: "pixverse-v7", first_frame: frame("a.png"), last_frame: frame("b.png"), ..order() }, NotShot::NotOffered),
        ];
        for (order, why) in cases {
            assert_eq!(shoot(&queue, order).unwrap_err(), why);
        }
        let master = Order { quality: Quality::Master, ..order() };
        assert_eq!(shoot(&queue, master).unwrap_err(), NotShot::PriceUp(Price { micro: 1_000_000, about: true }));
        assert_eq!(fal.count("POST /alibaba"), 0);
    }

    #[test]
    fn the_price_is_fals_own_and_asking_for_it_says_nothing_of_the_person() {
        let project = Project::new("price");
        project.put(".lup/studio/pictures/mine.png", b"\x89PNG\r\n\x1a\nmine");
        let order = Order { first_frame: Some(".lup/studio/pictures/mine.png".into()), prompt: "my secret plan".into(), ..order() };
        // It has gone up since the person read the price of its page.
        let fal = Fal::pricing(Some("0.260000000"), TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        assert_eq!(queue.price(&order), Some(AGREED), "what its page said, until it is asked");
        assert_eq!(shoot(&queue, order.clone()), Err(NotShot::PriceUp(Price { micro: 260_000, about: false })));
        assert_eq!(fal.count("POST /alibaba"), 0);
        let asked = hold(&fal.heard)[0].clone();
        assert!(asked.contains("alibaba/wan-3.0/image-to-video") && !asked.contains("secret"));
        assert!(!asked.contains(&base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nmine")));
        // Agreed to, it goes, and the same price is not asked for twice.
        let agreed = queue.price(&order).unwrap();
        let written = block_on(queue.write_down(order, agreed)).unwrap();
        assert_eq!(queue.shot(&written.id).unwrap().estimate_micro_usd, 260_000);
        assert_eq!(fal.count("POST /estimate"), 1);
    }

    #[test]
    fn a_no_costs_nothing_and_says_why() {
        let project = Project::new("no");
        for (status, says, kind) in [(422, r#"{"detail":"bad"}"#, Kind::Invalid), (429, "{}", Kind::Busy), (403, r#"{"detail":"Exhausted balance"}"#, Kind::Balance)] {
            let fal = Fal::that(Sends::Says(status, says), vec![DONE], vec![(200, small_clip())]);
            let queue = queue(&project, &fal);
            let State::Failed { why } = shoot(&queue, order()).unwrap().state else { panic!("{status}") };
            assert_eq!((why.kind, queue.account(Provider::Fal).is_some()), (kind, kind == Kind::Balance));
        }
        // Nobody is listening there.
        let nobody = Fal { at: "http://127.0.0.1:9".into(), heard: Arc::default(), result: Arc::default() };
        let State::Failed { why } = shoot(&queue(&project, &nobody), order()).unwrap().state else { panic!() };
        assert_eq!(why.kind, Kind::Offline);
    }

    #[test]
    fn a_clip_that_does_not_come_whole_is_asked_for_again_for_free() {
        let project = Project::new("again");
        let half = small_clip()[..20].to_string();
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, half.clone()), (200, half), (200, small_clip())]);
        assert_eq!(shoot(&queue(&project, &fal), order()).unwrap().state, State::Ready);
        assert_eq!(fal.count("POST /alibaba"), 1);

        let fal = Fal::that(TAKEN, vec![DONE], vec![(404, String::new()), (200, small_clip())]);
        let queue = queue(&project, &fal);
        let shot = shoot(&queue, order()).unwrap();
        assert_eq!(shot.state, State::NotSaved { why: NotSaved::Gone });
        block_on(queue.save_again(&shot.id));
        assert_eq!(queue.shot(&shot.id).unwrap().state, State::Ready);
        assert_eq!(fal.count("POST /alibaba"), 1);
    }

    #[test]
    fn one_that_is_stopped_ends_as_cancelled() {
        let project = Project::new("stop");
        let mut going = shot("shot-001", State::Waiting { ahead: Some(1) });
        going.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
        Manifest { shots: vec![going], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![IN_LINE, (404, "{}")], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        assert_eq!(block_on(queue.stop("shot-001")), Stopped::Yes);
        block_on(queue.follow("shot-001"));
        assert_eq!(queue.shot("shot-001").unwrap().state, State::Cancelled);
        assert_eq!(fal.count("PUT"), 1);
    }

    #[test]
    fn the_cast_goes_with_the_shot_and_a_master_keeps_its_drafts_seed() {
        let project = Project::new("master");
        project.put(".lup/studio/cast/mira.png", b"\x89PNG\r\n\x1a\n");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let order = Order { prompt: "@mira waves".into(), seed: Some(41), master_of: Some("shot-000".into()), ..order() };
        let shot = shoot(&queue, order).unwrap();
        assert_eq!((shot.cast[0].name.as_str(), shot.master_of.as_deref(), shot.prompt.as_str()), ("mira", Some("shot-000"), "@mira waves"));
        let heard = hold(&fal.heard).iter().find(|text| text.starts_with("POST /alibaba")).unwrap().clone();
        let sent: Value = serde_json::from_str(heard.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert!(heard.starts_with("POST /alibaba/wan-3.0/reference-to-video "));
        assert_eq!((&sent["seed"], &sent["prompt"]), (&json!(41), &json!("Image 1 waves")));
        assert!(sent["reference_image_urls"][0].as_str().unwrap().starts_with("data:image/png;base64,"));
    }

    #[test]
    fn a_shot_that_is_not_found_now_and_then_is_not_given_up() {
        let project = Project::new("flicker");
        const NOT_FOUND: (u16, &str) = (404, "{}");
        let looks = vec![NOT_FOUND, MAKING, NOT_FOUND, NOT_FOUND, IN_LINE, NOT_FOUND, MAKING, DONE];
        let fal = Fal::that(TAKEN, looks, vec![(200, small_clip())]);
        assert_eq!(shoot(&queue(&project, &fal), order()).unwrap().state, State::Ready);
    }

    #[test]
    fn stopping_does_not_take_one_not_found_for_the_end() {
        let project = Project::new("stopping");
        let mut going = shot("shot-001", State::Waiting { ahead: Some(1) });
        going.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
        Manifest { shots: vec![going], ..Manifest::default() }.write(&project.0).unwrap();
        // It was too late: it was being made, is charged and has to be here.
        let fal = Fal::that(TAKEN, vec![(404, "{}"), MAKING, DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        assert_eq!(block_on(queue.stop("shot-001")), Stopped::Yes);
        block_on(queue.follow("shot-001"));
        assert_eq!(queue.shot("shot-001").unwrap().state, State::Ready);
    }

    #[test]
    fn one_dated_in_the_future_is_not_asked_for_for_ever() {
        let project = Project::new("future");
        let mut going = shot("shot-001", State::Making);
        (going.remote, going.created) = (Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into()), u64::MAX);
        Manifest { shots: vec![going], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![(404, "{}")], vec![(200, small_clip())]);
        let mut queue = queue(&project, &fal);
        queue.pace.settles = SETTLES;
        block_on(smol::future::or(queue.follow("shot-001"), async {
            Timer::after(Duration::from_secs(3)).await;
        }));
        assert_eq!(queue.shot("shot-001").unwrap().state, State::Unknown);
    }

    #[test]
    fn one_that_says_it_is_over_and_not_how_does_not_go_on_for_ever_and_can_be_looked_for_again() {
        let project = Project::new("unclear");
        // After so many looks, it says it knows nothing of it. The last is when it is there again.
        let fal = Fal::that(TAKEN, vec![(404, "{}"), (404, "{}"), (404, "{}"), DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let shot = shoot(&queue, order()).unwrap();
        assert_eq!((&shot.state, shot.can_be_looked_for()), (&State::Unknown, true));
        block_on(queue.look_again(&shot.id));
        assert_eq!(queue.shot(&shot.id).unwrap().state, State::Ready);
        assert_eq!(fal.count("POST /alibaba"), 1);

        let fal = Fal::that(TAKEN, vec![DONE], vec![]).with_result(503);
        let shot = shoot(&self::queue(&project, &fal), order()).unwrap();
        assert_eq!((&shot.state, shot.can_be_looked_for()), (&State::Unknown, true));
        assert_eq!(fal.count("POST /alibaba"), 1);
    }

    #[test]
    fn a_list_with_thousands_halfway_is_written_once_and_followed_a_few_at_a_time() {
        let project = Project::new("thousands");
        let shots = (0..3_000).map(|n| Shot { job: format!("job-{n}"), ..shot(&format!("shot-{n:04}"), State::Sending) }).collect();
        Manifest { shots, ..Manifest::default() }.write(&project.0).unwrap();
        let (changed, heard) = smol::channel::unbounded();
        let queue = Queue::new(project.0.clone(), Manifest::read(&project.0).unwrap().0, changed);
        assert!(queue.picks_up(&queue.halfway()).is_empty());
        assert_eq!(heard.len(), 1, "each time it is written, it is told");
        assert!(Manifest::read(&project.0).unwrap().0.shots.iter().all(|shot| shot.state == State::Unknown));
    }

    #[test]
    fn what_does_not_fit_in_its_video_is_not_sent() {
        let project = Project::new("limit");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("The harbour", 500_000).unwrap();
        let order = Order { video: Some(video.clone()), ..order() };
        // Two are exactly what it may cost.
        for _ in 0..2 {
            assert_eq!(shoot(&queue, order.clone()).unwrap().video.as_ref(), Some(&video));
        }
        let full = Purse { limit: 500_000, spent: 500_000, held: 0, about: true, held_about: false };
        assert_eq!(shoot(&queue, order.clone()), Err(NotShot::OverLimit(full)));
        assert_eq!((fal.count("POST /alibaba"), queue.manifest().shots.len()), (2, 2));
        // A cent short is short.
        queue.limits(&video, 749_999).unwrap();
        assert!(matches!(shoot(&queue, order.clone()), Err(NotShot::OverLimit(_))));
        // The person raises it, and lowers it again: what is made stays.
        queue.limits(&video, 750_000).unwrap();
        shoot(&queue, order.clone()).unwrap();
        queue.limits(&video, 100_000).unwrap();
        assert!(matches!(shoot(&queue, order.clone()), Err(NotShot::OverLimit(_))));
        assert_eq!(fal.count("POST /alibaba"), 3);
        // A loose one has no other limit than the price on its button.
        shoot(&queue, self::order()).unwrap();
        assert_eq!(shoot(&queue, Order { video: Some("another".into()), ..order }), Err(NotShot::NoVideo));
        assert_eq!(fal.count("POST /alibaba"), 4);
        assert_eq!(Manifest::read(&project.0).unwrap().0, *queue.manifest());
    }

    #[test]
    fn many_at_once_do_not_all_take_what_is_left() {
        let project = Project::new("atonce");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("The harbour", 700_000).unwrap();
        let all: Vec<_> = (0..8)
            .map(|_| {
                let (queue, order) = (queue.clone(), Order { video: Some(video.clone()), ..order() });
                std::thread::spawn(move || block_on(queue.write_down(order, AGREED)).is_ok())
            })
            .collect();
        assert_eq!(all.into_iter().map(|one| one.join().unwrap()).filter(|fits| *fits).count(), 2);
        // None has been sent yet, and they are already taken into account.
        assert_eq!(queue.manifest().purse(&video), Some(Purse { limit: 700_000, spent: 0, held: 500_000, about: false, held_about: true }));
    }

    #[test]
    fn one_that_is_lost_counts_until_the_person_says_it_was_not_charged() {
        let project = Project::new("doubt");
        let lost = Fal::that(Sends::HangsUp, vec![DONE], vec![]);
        let queue = queue(&project, &lost);
        let video = queue.starts_video("The harbour", 250_000).unwrap();
        let order = Order { video: Some(video.clone()), ..order() };
        let shot = shoot(&queue, order.clone()).unwrap();
        assert!(matches!(shoot(&queue, order.clone()), Err(NotShot::OverLimit(_))));
        queue.was_not_charged(&shot.id);
        let second = shoot(&queue, order.clone()).unwrap();
        // Taking it off the list does not bring the money back.
        queue.forgets(&second.id);
        assert!(queue.shot(&second.id).is_none());
        assert!(matches!(shoot(&queue, order), Err(NotShot::OverLimit(_))));
        assert_eq!(queue.manifest().purse(&video).unwrap().spent, 250_000);
        assert_eq!(lost.count("POST /alibaba"), 2);
    }

    #[test]
    fn what_two_people_took_off_their_lists_is_all_gone_and_only_once() {
        let project = Project::new("bothgone");
        let lost = Fal::that(Sends::HangsUp, vec![DONE], vec![]);
        let queue = queue(&project, &lost);
        let video = queue.starts_video("The harbour", 1_000_000).unwrap();
        let mine = shoot(&queue, Order { video: Some(video.clone()), ..order() }).unwrap();
        let both = shoot(&queue, Order { video: Some(video.clone()), ..order() }).unwrap();
        // Somebody else took off one that never was here, and one that still is.
        let mut theirs = queue.manifest().clone();
        theirs.shots.retain(|shot| shot.job != both.job);
        theirs.videos[0].forgotten_micro_usd = BTreeMap::from([("theirs".to_string(), 250_000), (both.job.clone(), 250_000)]);
        theirs.write(&project.0).unwrap();
        queue.forgets(&mine.id);
        let spent = || queue.manifest().purse(&video).unwrap().spent;
        assert_eq!(spent(), 750_000);
        // The person sees that it was not charged, and then takes it off here too.
        queue.was_not_charged(&both.id);
        assert_eq!(spent(), 500_000);
        queue.forgets(&both.id);
        assert_eq!(spent(), 500_000);
        assert_eq!(Manifest::read(&project.0).unwrap().0.purse(&video).unwrap().spent, 500_000);
    }

    #[test]
    fn one_turned_away_takes_nothing_from_its_video() {
        let project = Project::new("away");
        let fal = Fal::that(Sends::Says(422, r#"{"detail":"bad"}"#), vec![DONE], vec![]);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("The harbour", 250_000).unwrap();
        for _ in 0..3 {
            let shot = shoot(&queue, Order { video: Some(video.clone()), ..order() }).unwrap();
            assert!(matches!(shot.state, State::Failed { .. }));
            queue.was_not_charged(&shot.id);
            assert!(!queue.shot(&shot.id).unwrap().not_charged, "there was nothing to say");
        }
        assert_eq!(queue.manifest().purse(&video).unwrap().left(), 250_000);
    }

    #[test]
    fn one_taken_off_the_list_does_not_come_back_from_the_file() {
        let project = Project::new("gone");
        let list = Manifest { shots: vec![shot("shot-001", State::Cancelled)], ..Manifest::default() };
        list.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        queue.forgets("shot-001");
        // A `git checkout` puts it back.
        list.write(&project.0).unwrap();
        shoot(&queue, order()).unwrap();
        assert_eq!(Manifest::read(&project.0).unwrap().0.shots.len(), 1);
    }

    #[test]
    fn a_list_left_with_the_marks_of_a_merge_is_put_aside_and_told() {
        let project = Project::new("marks");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        shoot(&queue, order()).unwrap();
        project.put(".lup/studio/manifest.json", b"<<<<<<< HEAD");
        shoot(&queue, order()).unwrap();
        assert_eq!(std::fs::read(queue.set_aside().unwrap()).unwrap(), b"<<<<<<< HEAD");
        assert_eq!(Manifest::read(&project.0).unwrap().0.shots.len(), 2);
        // One of a newer Lup is not touched, and nothing is paid for that could not be written down.
        project.put(".lup/studio/manifest.json", br#"{"version": 3}"#);
        assert!(matches!(shoot(&queue, order()), Err(NotShot::Disk(_))));
        assert_eq!(fal.count("POST /alibaba"), 2);
        assert_eq!(std::fs::read(super::super::manifest::file(&project.0)).unwrap(), br#"{"version": 3}"#);
    }

    #[test]
    fn with_the_cast_the_price_is_that_of_the_version_that_takes_it() {
        let project = Project::new("castprice");
        project.put(".lup/studio/cast/mira.png", b"\x89PNG\r\n\x1a\n");
        let fal = Fal::pricing(Some("0.40"), TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let order = Order { prompt: "@mira waves".into(), ..order() };
        // The card said the price without knowing of her: it is more, so it is not sent.
        assert_eq!(shoot(&queue, order.clone()), Err(NotShot::PriceUp(Price { micro: 400_000, about: false })));
        let asked = hold(&fal.heard)[0].clone();
        assert!(asked.starts_with("POST /estimate") && asked.contains("alibaba/wan-3.0/reference-to-video"), "{asked}");
        assert_eq!(queue.price(&Order { cast: 1, ..order.clone() }), Some(Price { micro: 400_000, about: false }));
        assert!(queue.needs_price(&order), "without her it is another");
        assert_eq!(fal.count("POST /alibaba"), 0);
    }

    #[test]
    fn those_that_cannot_be_asked_for_do_not_keep_the_others_waiting() {
        let project = Project::new("stuck");
        // Nobody has a key of Runware here.
        let stuck = |n: usize| Shot { job: format!("job-{n}"), provider: Provider::Runware, remote: Some(format!("job-{n}-aaaa")), created: ahora(), ..shot(&format!("shot-{n:03}"), State::Making) };
        let mut mine = Shot { job: "mine".into(), ..shot("shot-100", State::Making) };
        mine.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
        let shots = (0..AT_ONCE + 2).map(stuck).chain([mine]).collect();
        Manifest { shots, ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        block_on(smol::future::or(queue.goes_on_with(queue.halfway()), async {
            while queue.shot("shot-100").unwrap().state != State::Ready {
                Timer::after(Duration::from_millis(20)).await;
            }
        }).or(async { Timer::after(Duration::from_secs(5)).await; }));
        assert_eq!(queue.shot("shot-100").unwrap().state, State::Ready);
    }

    #[test]
    fn only_a_few_are_asked_for_at_once() {
        let project = Project::new("few");
        let mut going = shot("shot-001", State::Making);
        going.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
        Manifest { shots: vec![going], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let others: Vec<_> = (0..AT_ONCE).map(|_| queue.asking.try_acquire().unwrap()).collect();
        block_on(async {
            let waits = async { Timer::after(Duration::from_millis(100)).await; };
            queue.follow("shot-001").or(waits).await;
        });
        assert_eq!(fal.count("GET"), 0);
        drop(others);
    }

    #[test]
    fn an_old_one_that_nobody_answers_for_ends_some_day() {
        let project = Project::new("old");
        for (created, state) in [(1, State::Unknown), (ahora(), State::Making)] {
            let mut going = Shot { created, ..shot("shot-001", State::Making) };
            going.remote = Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into());
            Manifest { shots: vec![going], ..Manifest::default() }.write(&project.0).unwrap();
            let fal = Fal::that(TAKEN, vec![(500, "")], vec![(200, small_clip())]);
            let queue = queue(&project, &fal);
            block_on(queue.follow("shot-001").or(async { Timer::after(Duration::from_secs(2)).await; }));
            assert_eq!(queue.shot("shot-001").unwrap().state, state);
        }
    }

    #[test]
    fn looking_again_does_not_undo_how_it_ended_elsewhere() {
        let project = Project::new("undo");
        let unknown = Shot { remote: Some("764cabcf-b745-4b3e-ae38-1200304cf45b".into()), ..shot("shot-001", State::Unknown) };
        Manifest { shots: vec![unknown.clone()], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![(404, "{}")], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        // A pull brings its end, and here it still says that nobody knows.
        let ended = Shot { charged_micro_usd: Some(250_000), clip: Some(clip_of("shot-001")), state: State::Ready, ..unknown };
        Manifest { shots: vec![ended.clone()], ..Manifest::default() }.write(&project.0).unwrap();
        block_on(queue.look_again("shot-001"));
        assert_eq!(Manifest::read(&project.0).unwrap().0.shots, [ended]);
    }

    #[test]
    fn taking_one_off_never_takes_another_with_the_same_name() {
        let project = Project::new("twins");
        // Two branches with a `shot-002` each, put together by hand.
        let failed = Shot { job: "failed".into(), ..shot("shot-002", State::Cancelled) };
        let paid = Shot { job: "paid".into(), clip: Some(clip_of("shot-002")), ..shot("shot-002", State::Ready) };
        Manifest { shots: vec![failed, paid], ..Manifest::default() }.write(&project.0).unwrap();
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        let queue = queue(&project, &fal);
        let failed = queue.manifest().shots[0].clone();
        assert_ne!(failed.id, "shot-002", "the name stays with the one that has the clip");
        queue.forgets(&failed.id);
        let left = Manifest::read(&project.0).unwrap().0.shots;
        assert_eq!(left.iter().map(|shot| (shot.id.as_str(), shot.job.as_str())).collect::<Vec<_>>(), [("shot-002", "paid")]);
    }

    #[test]
    fn what_somebody_else_writes_meanwhile_is_not_lost() {
        let project = Project::new("meanwhile");
        let fal = Fal::that(TAKEN, vec![DONE], vec![(200, small_clip())]);
        // Both have read the list when it was empty, as happens with a `git pull` or with the folder written in another way.
        let (one, other) = (queue(&project, &fal), queue(&project, &fal));
        shoot(&one, order()).unwrap();
        shoot(&other, order()).unwrap();
        let (written, _) = Manifest::read(&project.0).unwrap();
        assert_eq!(written.shots.iter().map(|shot| shot.id.as_str()).collect::<Vec<_>>(), ["shot-001", "shot-002"]);
        assert_ne!(written.shots[0].job, written.shots[1].job);
    }

    #[test]
    fn the_cast_that_costs_apart_is_in_the_price() {
        let project = Project::new("dearcast");
        let queue = queue(&project, &Fal::that(TAKEN, vec![DONE], vec![]));
        let micro = |model, cast| queue.price(&Order { model, cast, ..order() }).unwrap().micro;
        assert_eq!([0, 5, 6, 9].map(|cast| micro("h3", cast)), [300_000, 300_000, 380_000, 620_000]);
        assert_eq!(micro("muse-video-2", 9), 400_000);
        // Nor does a low guess of fal's take it away. What it is sure of, as an offer, is the price.
        let six = Order { model: "h3", cast: 6, ..order() };
        for (guess, shown) in [((90_000, true), 380_000), ((500_000, true), 500_000), ((90_000, false), 90_000)] {
            let guess = Price { micro: guess.0, about: guess.1 };
            hold(&queue.live).estimates.insert(six.kindred(), (Some(guess), Instant::now()));
            assert_eq!(queue.price(&six).unwrap().micro, shown, "{guess:?}");
        }
    }

    #[test]
    fn one_that_only_changes_a_picture_is_not_sent_without_one() {
        let project = Project::new("nopicture");
        let fal = still_fal(TAKEN);
        let queue = queue(&project, &fal);
        let order = StillOrder { model: "flux-3-edit", ..still_order() };
        let agreed = Price { micro: 48_000, about: true };
        assert!(matches!(block_on(queue.write_down_still(order, agreed)), Err(NotShot::NothingToChange)));
        assert_eq!(fal.count("POST"), 0);
    }

    /// Whole by what it says of itself, and all of it letters, so that the fake can give it out.
    const PICTURE: &str = "RIFF\x0c\0\0\0WEBPVP8 \0\0\0\0";

    fn still_order() -> StillOrder {
        StillOrder {
            model: "flux-3.1",
            prompt: " a harbour at dawn ".into(),
            references: vec![],
            resolution: Resolution::One,
            aspect: super::super::models::Aspect::Wide,
            transparent: false,
            video: None,
        }
    }

    const A_STILL: Price = Price { micro: 30_000, about: false };
    const SENT: &str = "POST /blackforestlabs";

    fn still_fal(sends: Sends) -> Fal {
        Fal::that(sends, vec![MAKING, DONE], vec![(200, PICTURE.into())])
    }

    fn make(queue: &Queue, order: StillOrder) -> Result<Still, NotShot> {
        block_on(async {
            let written = queue.write_down_still(order, A_STILL).await?;
            let id = written.id.clone();
            queue.shoot_still(written).await;
            Ok(queue.still(&id).unwrap())
        })
    }

    fn left(queue: &Queue, video: &str) -> u64 {
        queue.manifest().purse(video).unwrap().left()
    }

    #[test]
    fn a_still_is_on_the_disk_before_it_leaves_and_leaves_once() {
        let project = Project::new("stillonce");
        let fal = still_fal(TAKEN);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("harbour", 1_000_000).unwrap();
        let order = StillOrder { video: Some(video.clone()), ..still_order() };
        let written = block_on(queue.write_down_still(order, A_STILL)).unwrap();
        // On the disk, counted, and nothing has been sent yet.
        let listed = stills::read(&project.0).unwrap().0;
        assert_eq!((listed.len(), &listed[0].state, listed[0].prompt.as_str()), (1, &State::Sending, "a harbour at dawn"));
        assert_eq!(left(&queue, &video), 970_000);
        assert_eq!(fal.count(SENT), 0);
        block_on(queue.shoot_still(written));
        block_on(queue.follow_still("still-001"));
        assert_eq!(fal.count(SENT), 1);
        let still = queue.still("still-001").unwrap();
        assert_eq!((&still.state, still.picture()), (&State::Ready, Some(".lup/studio/stills/still-001.webp")));
        assert_eq!(std::fs::read_to_string(project.0.join(".lup/studio/stills/still-001.webp")).unwrap(), PICTURE);
        assert_eq!(left(&queue, &video), 970_000);
        let written = std::fs::read_to_string(project.0.join(".lup/studio/stills/stills.json")).unwrap();
        assert!(!written.contains("invented-key") && !written.contains("clip.mp4"));
    }

    #[test]
    fn a_still_with_an_unclear_answer_is_unknown_and_never_sent_again() {
        for sends in [Sends::HangsUp, Sends::Says(502, "<html>"), Sends::Says(200, "{}")] {
            let project = Project::new("stilllost");
            let fal = still_fal(sends);
            let queue = queue(&project, &fal);
            let video = queue.starts_video("harbour", 1_000_000).unwrap();
            let still = make(&queue, StillOrder { video: Some(video.clone()), ..still_order() }).unwrap();
            assert_eq!(still.state, State::Unknown);
            // It may have been charged, until the person says it was not.
            assert_eq!(left(&queue, &video), 970_000);
            // Nor when Lup is opened again, nor if it is looked for.
            let again = self::queue(&project, &fal);
            block_on(again.goes_on_with(again.halfway()));
            block_on(again.look_for_still(&still.id));
            assert_eq!((fal.count(SENT), again.still(&still.id).unwrap().state), (1, State::Unknown));
            again.still_was_not_charged(&still.id);
            assert_eq!(left(&again, &video), 1_000_000);
        }
    }

    #[test]
    fn one_that_was_leaving_when_lup_closed_is_not_sent_again() {
        let project = Project::new("stillleaving");
        let fal = still_fal(TAKEN);
        let first = queue(&project, &fal);
        // Written down, and the light goes out before the answer.
        drop(block_on(first.write_down_still(still_order(), A_STILL)).unwrap());
        let again = queue(&project, &fal);
        block_on(again.goes_on_with(again.halfway()));
        assert_eq!((fal.count(SENT), again.still("still-001").unwrap().state), (0, State::Unknown));
    }

    #[test]
    fn a_still_over_the_limit_is_refused_and_a_no_gives_the_money_back() {
        let project = Project::new("stillover");
        let fal = still_fal(TAKEN);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("harbour", 50_000).unwrap();
        let order = StillOrder { video: Some(video.clone()), ..still_order() };
        make(&queue, order.clone()).unwrap();
        assert!(matches!(make(&queue, order.clone()), Err(NotShot::OverLimit(_))));
        assert_eq!((fal.count(SENT), queue.stills().len(), left(&queue, &video)), (1, 1, 20_000));
        // One that is turned away at the door costs nothing.
        let fal = still_fal(Sends::Says(422, r#"{"detail":"no"}"#));
        let queue = self::queue(&project, &fal);
        let cheap = StillOrder { model: "flux-3.1-fast", ..order };
        assert!(matches!(make(&queue, cheap).unwrap().state, State::Failed { .. }));
        assert_eq!(left(&queue, &video), 20_000);
    }

    #[test]
    fn stills_and_shots_take_from_the_same_limit() {
        let project = Project::new("stillshared");
        let fal = still_fal(TAKEN);
        let queue = queue(&project, &fal);
        // Room for the shot alone, or for the still, and not for both.
        let video = queue.starts_video("harbour", 270_000).unwrap();
        make(&queue, StillOrder { video: Some(video.clone()), ..still_order() }).unwrap();
        let shot = block_on(queue.write_down(Order { video: Some(video.clone()), ..order() }, AGREED));
        assert!(matches!(shot.map(|written| written.id), Err(NotShot::OverLimit(_))));
        assert_eq!((left(&queue, &video), fal.count("POST /alibaba")), (240_000, 0));
    }

    #[test]
    fn a_still_is_not_sent_dearer_than_read_nor_unwritten_nor_with_a_picture_from_outside() {
        let project = Project::new("stillno");
        let fal = Fal::pricing(Some("0.09"), TAKEN, vec![DONE], vec![(200, PICTURE.into())]);
        let queue = queue(&project, &fal);
        assert!(matches!(make(&queue, still_order()), Err(NotShot::PriceUp(Price { micro: 90_000, .. }))));
        assert_eq!(queue.still_price(&still_order()).unwrap().micro, 90_000, "the button says the new one");
        project.put("secret.png", b"\x89PNG mine");
        for outside in ["secret.png", "../secret.png", ".lup/studio/../../secret.png"] {
            let order = StillOrder { references: vec![outside.into()], ..still_order() };
            assert!(matches!(make(&queue, order), Err(NotShot::Picture(_))), "{outside}");
        }
        assert!(queue.stills().is_empty());
        let project = Project::new("stillnowhere");
        // A file where the folder should go.
        project.put(".lup", b"in the way");
        let fal = still_fal(TAKEN);
        let queue = self::queue(&project, &fal);
        assert!(matches!(make(&queue, still_order()), Err(NotShot::Disk(_))));
        assert_eq!(fal.count(SENT), 0);
    }

    #[test]
    fn a_still_said_not_charged_that_later_arrives_counts_again() {
        let project = Project::new("stillarrives");
        let nothing = (404, "{}");
        let fal = Fal::that(TAKEN, vec![nothing, nothing, nothing, DONE], vec![(200, PICTURE.into())]);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("harbour", 1_000_000).unwrap();
        let still = make(&queue, StillOrder { video: Some(video.clone()), ..still_order() }).unwrap();
        // It has a name there, and for now nobody knows of it.
        assert_eq!((&still.state, still.remote.is_some()), (&State::Unknown, true));
        queue.still_was_not_charged(&still.id);
        assert_eq!(left(&queue, &video), 1_000_000);
        block_on(queue.look_for_still(&still.id));
        assert_eq!(queue.still(&still.id).unwrap().state, State::Ready);
        assert_eq!((left(&queue, &video), fal.count(SENT)), (970_000, 1));
        // And so it is on the disk.
        assert_eq!(left(&self::queue(&project, &fal), &video), 970_000);
    }

    #[test]
    fn a_still_is_not_sent_for_less_than_fal_guesses_nor_its_price_called_exact_when_fal_has_not_said_it() {
        // A guess that is more than what was read sends nothing, and it is the price from then on.
        let project = Project::new("stillguess");
        let fal = Fal::pricing(Some("~0.09"), TAKEN, vec![DONE], vec![(200, PICTURE.into())]);
        let queue = queue(&project, &fal);
        let video = queue.starts_video("harbour", 1_000_000).unwrap();
        let order = StillOrder { video: Some(video.clone()), ..still_order() };
        assert_eq!(queue.still_price(&order), Some(Price { micro: 30_000, about: true }), "a page with a date");
        let dearer = Price { micro: 90_000, about: true };
        assert_eq!(make(&queue, order.clone()).unwrap_err(), NotShot::PriceUp(dearer));
        assert_eq!((fal.count(SENT), queue.stills().len(), queue.still_price(&order)), (0, 0, Some(dearer)));
        // Agreed to, it goes, and that is what counts.
        let written = block_on(queue.write_down_still(order, dearer)).unwrap();
        assert_eq!((queue.still(&written.id).unwrap().micro_usd, left(&queue, &video)), (90_000, 910_000));
        // With no answer it can still be made, and the price is only about that.
        let project = Project::new("stillsilent");
        let fal = still_fal(TAKEN);
        let queue = self::queue(&project, &fal);
        let still = make(&queue, still_order()).unwrap();
        assert_eq!((still.micro_usd, fal.count(SENT)), (30_000, 1));
        assert_eq!(queue.still_price(&still_order()), Some(Price { micro: 30_000, about: true }));
        // Only fal's own exact figure makes it exact.
        for (said, micro, about) in [("0.03", 30_000, false), ("~0.03", 30_000, true), ("0.02", 30_000, true), ("0.04", 40_000, false)] {
            let fal = Fal::pricing(Some(said), TAKEN, vec![DONE], vec![(200, PICTURE.into())]);
            let queue = self::queue(&project, &fal);
            drop(block_on(queue.write_down_still(still_order(), Price { micro: 40_000, about: true })).unwrap());
            assert_eq!(queue.still_price(&still_order()), Some(Price { micro, about }), "{said}");
        }
    }

    #[test]
    fn a_list_of_stills_that_cannot_be_read_is_put_aside_and_told() {
        let project = Project::new("stillbroken");
        let fal = still_fal(TAKEN);
        // When the project is opened.
        project.put(".lup/studio/stills/stills.json", b"<<<<<<< HEAD");
        let queue = queue(&project, &fal);
        let aside = queue.set_aside_stills().expect("it says where it is");
        assert_eq!(std::fs::read(aside).unwrap(), b"<<<<<<< HEAD");
        assert!(queue.stills().is_empty());
        // And when something changes it from outside with Lup open, what is here goes on.
        let project = Project::new("stillbrokenlater");
        let queue = self::queue(&project, &fal);
        let written = block_on(queue.write_down_still(still_order(), A_STILL)).unwrap();
        assert_eq!(queue.set_aside_stills(), None);
        project.put(".lup/studio/stills/stills.json", b">>>>>>> theirs");
        block_on(queue.shoot_still(written));
        let aside = queue.set_aside_stills().expect("it says where it is");
        assert_eq!(std::fs::read(aside).unwrap(), b">>>>>>> theirs");
        assert_eq!(queue.still("still-001").unwrap().state, State::Ready);
    }
}
