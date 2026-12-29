//! The shots of a project as the window sees them. There is one for each project, and the cards in the chats and the studio
//! all look at the same one: what happens to a shot is seen in every place at once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Context, Entity, Global, Image, SharedString, Task};
use rust_i18n::t;

use super::cast;
use super::ffmpeg::{Ffmpeg, Trouble as Ffmpegs};
use super::manifest::{self, Film, Manifest, Member, Shot, State, Unusable, existing, place};
use super::models::Provider;
use super::price::Price;
use super::provider::Stopped;
use super::queue::{NotShot, Order, Queue};
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::conversacion::{DeDonde, open_picture};
use crate::piezas::ahora;

/// A picture from outside the project.
pub enum Picture {
    File(PathBuf),
    Pasted(Vec<u8>),
}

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
        if let Some(reel) = cx.default_global::<Reels>().0.get(project) {
            return reel.clone();
        }
        let reel = cx.new(|cx| Self::opens(project.to_path_buf(), cx));
        cx.update_global(|reels: &mut Reels, _| reels.0.insert(project.to_path_buf(), reel.clone()));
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
        let reel = cx.try_global::<Reels>()?.0.get(project)?;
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
            for id in queue.picks_up() {
                let queue = queue.clone();
                cx.background_spawn(async move { queue.follow(&id).await }).detach();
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

    pub fn last_film(&self) -> Option<Film> {
        self.queue.manifest().films.last().cloned()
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

    /// None until it has been looked for.
    pub fn has_key(&self, provider: Provider) -> Option<bool> {
        self.keys.get(&provider).copied()
    }

    /// Why nothing can be made in this project, or what has to be known about it.
    pub fn notice(&self) -> Option<SharedString> {
        match &self.unusable {
            Some(Unusable::Newer) => Some(t!("studio.newer").into_owned().into()),
            Some(Unusable::Locked(why)) => Some(t!("studio.locked", why = why).into_owned().into()),
            None => {
                let unwritten = self.queue.unwritten().map(|why| t!("studio.not_written", why = why).into_owned().into());
                unwritten.or_else(|| self.said.clone())
            }
        }
    }

    pub fn is_usable(&self) -> bool {
        self.unusable.is_none()
    }

    pub fn path_of(&self, path: &str) -> Option<PathBuf> {
        existing(self.project(), path)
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

    /// Takes the frames of one that has none, once there is an ffmpeg.
    pub fn takes_frames(&self, id: &str, cx: &mut Context<Self>) {
        let (queue, id) = (self.queue.clone(), id.to_string());
        cx.background_spawn(async move { queue.takes_frames(&id).await }).detach();
    }

    /// Takes out of the list one that gave no clip. Those that did stay: their files are the person's.
    pub fn forgets(&self, id: &str) {
        self.queue.notes(|manifest| {
            manifest.shots.retain(|shot| shot.id != id || !(shot.state.is_over() || shot.state == State::Unknown) || shot.clip.is_some());
        });
    }

    pub fn keeps(&self, id: &str, kept: bool) {
        self.queue.notes(|manifest| {
            if let Some(shot) = manifest.shot_mut(id) {
                shot.kept = kept;
            }
        });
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
            let kind = match bytes.as_slice() {
                [0x89, b'P', b'N', b'G', ..] => "png",
                [0xFF, 0xD8, 0xFF, ..] => "jpg",
                [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
                _ => return Err(t!("studio.wrong.picture", name = name).into_owned()),
            };
            // The same picture twice is the same file.
            let path = manifest::picture(&format!("{}.{kind}", uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &bytes)));
            let to = place(&project, &path).ok_or_else(String::new)?;
            puts(&to, &bytes)?;
            Ok(path)
        })
    }

    pub fn adds_to_cast(&mut self, from: PathBuf, cx: &mut Context<Self>) {
        let project = self.project().to_path_buf();
        let adds = cx.background_spawn(async move {
            let to = cast::place_for(&project, &from);
            let to = to.ok_or_else(|| t!("studio.wrong.picture", name = name_of(&from)).into_owned())?;
            puts(&to, &std::fs::read(&from).map_err(|error| error.to_string())?)
        });
        cx.spawn(async move |reel, cx| {
            let added = adds.await;
            reel.update(cx, |reel, cx| {
                reel.said = added.err().map(Into::into);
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

    /// Puts the kept clips together in a new one, in the order they were made.
    pub fn stitches(&mut self, cx: &mut Context<Self>) {
        let Some(ffmpeg) = self.ffmpeg.clone().filter(|_| !self.stitching) else { return };
        let (shots, film) = {
            let manifest = self.queue.manifest();
            (manifest.kept().cloned().collect::<Vec<Shot>>(), manifest.next_film(self.queue.project()))
        };
        let clips: Vec<PathBuf> = shots.iter().filter_map(|shot| self.path_of(shot.clip.as_deref()?)).collect();
        let Some(to) = place(self.project(), &film).filter(|_| clips.len() == shots.len()) else {
            self.said = Some(t!("studio.film.missing").into_owned().into());
            return cx.notify();
        };
        (self.stitching, self.said) = (true, None);
        cx.notify();
        let makes = cx.background_spawn(async move { ffmpeg.stitch(&clips, &to) });
        cx.spawn(async move |reel, cx| {
            let made = makes.await;
            reel.update(cx, |reel, cx| {
                reel.stitching = false;
                match made {
                    Ok(()) => reel.queue.notes(|manifest| {
                        let shots = shots.into_iter().map(|shot| shot.id).collect();
                        manifest.films.push(Film { clip: film, shots, created: ahora() });
                    }),
                    Err(Ffmpegs::Said(why) | Ffmpegs::Disk(why)) => {
                        reel.said = Some(t!("studio.film.failed", why = why).into_owned().into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn puts(to: &Path, bytes: &[u8]) -> Result<(), String> {
    let writes = || {
        std::fs::create_dir_all(to.parent().unwrap_or(to))?;
        std::fs::write(to, bytes)
    };
    writes().map_err(|error: std::io::Error| error.to_string())
}
