//! What is known of every shot, inside the project: `.kiri/studio/manifest.json`. The clips and pictures are beside it, so that
//! whoever works in the folder, a person or an AI, finds them by their path. A project that has its shots in `.lup/studio`,
//! from when the program was called Lup, goes on with them there (`folder`).
//!
//! The project may come from someone else, and this file with it. So nothing written here is ever taken as a place to send a
//! key, a file outside the studio's folder is never read, sent nor written, what is not a clip is never opened as one, and
//! nothing that costs money starts because of it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf};

use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::budget::{self, Purse, Video};
use super::clip::{NotSaved, is_whole};
use super::models::{Provider, Quality, Shape};
use super::provider::Trouble;
use super::rig::Rig;
use crate::guardado::{Lectura, escribe_json, lee_json};

/// Goes up when an older kiri could no longer read it, or would lose something that matters: 2 brought the videos' limits.
const VERSION: u32 = 2;
const FOLDER: &str = ".kiri/studio";
/// Where it was when the program was called Lup.
const OF_LUP: &str = ".lup/studio";

/// The studio's folder of that project, from the project. One that has shots or stills from Lup, and none of kiri's folder,
/// goes on in Lup's, read and written where they are: they weigh gigabytes, they are paid for, and some may be on their
/// way. Nothing of it is copied or moved.
pub fn folder(project: &Path) -> &'static str {
    let there = |path: PathBuf| fs::symlink_metadata(path).is_ok();
    if there(project.join(FOLDER)) {
        return FOLDER;
    }
    let old = project.join(OF_LUP);
    // A list that could not be understood is put aside under another name: what it named is still there.
    let aside = |folder: PathBuf, list: &str| {
        let files = fs::read_dir(folder).into_iter().flatten().flatten();
        files.filter_map(|file| file.file_name().into_string().ok()).any(|name| name.starts_with(list))
    };
    let used = there(old.join("manifest.json"))
        || there(old.join("stills").join("stills.json"))
        || aside(old.clone(), "manifest.roto-")
        || aside(old.join("stills"), "stills.roto-");
    if used { OF_LUP } else { FOLDER }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "at")]
pub enum State {
    /// Written down, and leaving. If it is still here when kiri opens, nobody knows whether it arrived.
    Sending,
    /// Its answer was lost, or was not clear. It may have been charged.
    Unknown,
    Waiting { ahead: Option<u32> },
    Making,
    /// Finished there, on its way here.
    Saving,
    /// Finished there, and it could not be written here. Trying again costs nothing.
    NotSaved { why: NotSaved },
    Ready,
    Failed { why: Trouble },
    Cancelled,
}

impl State {
    /// There is something at the provider to ask for.
    pub fn is_going(&self) -> bool {
        matches!(self, Self::Sending | Self::Waiting { .. } | Self::Making | Self::Saving)
    }

    pub fn is_over(&self) -> bool {
        matches!(self, Self::Ready | Self::Failed { .. } | Self::Cancelled)
    }
}

/// Someone or something of the cast that was in the shot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub picture: String,
    /// What the outfit is, as it went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outfit: Option<String>,
}

/// What is left out of a clip at each end when the film is put together. The clip itself stays whole.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trim {
    #[serde(default)]
    pub start_ms: u32,
    #[serde(default)]
    pub end_ms: u32,
}

impl Trim {
    /// More, or with a negative step less, off one end. Something of a clip that long is always left.
    pub fn moves(&mut self, at_start: bool, by_ms: i64, seconds: u32) {
        let other = if at_start { self.end_ms } else { self.start_ms };
        let most = (i64::from(seconds) * 1000 - 500 - i64::from(other)).clamp(0, i64::from(u32::MAX));
        let end = if at_start { &mut self.start_ms } else { &mut self.end_ms };
        *end = (i64::from(*end).saturating_add(by_ms)).clamp(0, most) as u32;
    }
}

fn uncut(trim: &Trim) -> bool {
    *trim == Trim::default()
}

/// One shot. The paths are from the project's folder, with `/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// "shot-007", which is also how its files are called.
    pub id: String,
    /// The name kiri gave the job before sending it.
    pub job: String,
    /// The provider's name for it, once it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    pub state: State,
    pub model: String,
    pub provider: Provider,
    pub quality: Quality,
    /// "480p", as it was asked for.
    pub size: String,
    pub seconds: u32,
    pub shape: Shape,
    /// As the person wrote it, with the `@names` of the cast.
    pub prompt: String,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_frame: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast: Vec<Member>,
    /// The shot whose last frame this one starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    /// The draft this one is the master of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master_of: Option<String>,
    /// The provider's name for the draft this one finishes: the same take at full size, and not another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finishes: Option<String>,
    /// The first take of the shot this is another take of. None for a first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_of: Option<String>,
    /// A master that the person has passed over, to stay with its draft.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
    #[serde(default, skip_serializing_if = "uncut")]
    pub trim: Trim,
    /// The chat it was asked from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<u64>,
    /// What the person said yes to, in millionths of a dollar, and whether it was only about that.
    pub estimate_micro_usd: u64,
    #[serde(default)]
    pub estimate_is_approximate: bool,
    /// What the provider says it has charged, if it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charged_micro_usd: Option<u64>,
    /// The person has looked at their panel, and it was not charged. It only says something of one that gave no clip.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_charged: bool,
    /// The video it is of, whose limit it counts for. None is a loose one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    /// In seconds since 1970.
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<String>,
    /// The pictures taken out of the clip: the first, some in between and the last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<String>,
    /// Chosen by the person for the film.
    #[serde(default)]
    pub kept: bool,
}

impl Shot {
    /// How much is known of it, to choose between two records of the same one: that it is here, how it ended, or at least what
    /// its provider calls it.
    fn says(&self) -> (bool, bool, bool) {
        (self.state == State::Ready, self.state.is_over(), self.remote.is_some())
    }

    /// Nobody knows how it ended, and its provider gave it a name: it can be asked about once more.
    pub fn can_be_looked_for(&self) -> bool {
        self.state == State::Unknown && self.remote.is_some()
    }
}

/// Several clips put together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Film {
    pub clip: String,
    pub shots: Vec<String>,
    /// The video it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
    pub created: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub shots: Vec<Shot>,
    #[serde(default)]
    pub films: Vec<Film>,
    /// The audio that goes under each video's film, by the video's name; the loose shots' is under "".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub backing: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<Video>,
    /// What the person has chosen for a rented machine. Older files have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig: Option<Rig>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self { version: VERSION, shots: vec![], films: vec![], backing: BTreeMap::new(), videos: vec![], rig: None }
    }
}

/// Why a project's shots cannot be used. Nothing is made while it is so: there would be nowhere to write it down.
#[derive(Debug, Clone, PartialEq)]
pub enum Unusable {
    /// A newer kiri wrote it.
    Newer,
    Locked(String),
}

/// What was read, and the file that had to be put aside because it could not be understood.
pub type Read = Result<(Manifest, Option<PathBuf>), Unusable>;

/// Exclusive cross-process single-writer lock over `<studio_folder>/manifest.lock`.
/// Dropping releases the handle immediately so another studio window (kiri or Kadro) can take over.
pub struct ProjectLock {
    _file: fs::File,
}

impl ProjectLock {
    /// Non-blocking exclusive lock acquisition using Windows `share_mode(0)`.
    /// Returns `Unusable::Locked` when another process already holds the project.
    pub fn acquire(project: &Path) -> Result<Self, Unusable> {
        let path = lock_file(project);
        without_links(project, &path).map_err(|error| Unusable::Locked(error.to_string()))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| Unusable::Locked(error.to_string()))?;
        }
        let opened = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&path);
        match opened {
            Ok(file) => Ok(Self { _file: file }),
            Err(error)
                if matches!(error.raw_os_error(), Some(32 | 33)) || error.kind() == io::ErrorKind::WouldBlock =>
            {
                Err(Unusable::Locked(t!("studio.project_locked").into_owned()))
            }
            Err(error) => Err(Unusable::Locked(error.to_string())),
        }
    }
}

impl Manifest {
    pub fn read(project: &Path) -> Read {
        // Looked at first on its own: a newer one could not be understood whole, and it must not be put aside.
        let file = file(project);
        // Putting a broken one aside changes its name: through a link, that would be somebody else's file.
        without_links(project, &file).map_err(|error| Unusable::Locked(error.to_string()))?;
        #[derive(Deserialize)]
        struct Head {
            version: u32,
        }
        let head = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Head>(&bytes).ok());
        if head.is_some_and(|head| head.version > VERSION) {
            return Err(Unusable::Newer);
        }
        match lee_json(&file) {
            Lectura::Bien(manifest) => Ok((Self { version: VERSION, ..manifest }.one_of_each(project), None)),
            Lectura::NoHay => Ok((Self::default(), None)),
            Lectura::Rota(aside) => Ok((Self::default(), Some(aside))),
            Lectura::Cogida(error) => Err(Unusable::Locked(error.to_string())),
        }
    }

    /// Two branches put together by hand can leave the same shot twice, or two with one name. Everything is looked for by its
    /// name, so the second would never be found, and its clip could be written over.
    fn one_of_each(mut self, project: &Path) -> Self {
        let mut jobs: HashMap<String, usize> = HashMap::new();
        let mut shots: Vec<Shot> = vec![];
        for shot in std::mem::take(&mut self.shots) {
            match jobs.get(&shot.job) {
                Some(at) if shot.says() > shots[*at].says() => shots[*at] = shot,
                Some(_) => {}
                None => {
                    jobs.insert(shot.job.clone(), shots.len());
                    shots.push(shot);
                }
            }
        }
        self.shots = shots;
        self.videos = budget::one_of_each(std::mem::take(&mut self.videos));
        // The files are called like the shot: the name stays with the one that has its clip.
        let mut owners: HashMap<String, usize> = HashMap::new();
        for (n, shot) in self.shots.iter().enumerate() {
            let owner = owners.entry(shot.id.clone()).or_insert(n);
            if self.shots[*owner].clip.is_none() && shot.clip.is_some() {
                *owner = n;
            }
        }
        if owners.len() < self.shots.len() {
            let mut free = self.free_ids(project);
            for (_, shot) in self.shots.iter_mut().enumerate().filter(|(n, shot)| owners[&shot.id] != *n) {
                (shot.id, shot.clip, shot.frames) = (free(), None, vec![]);
            }
        }
        self
    }

    /// It is whole on the disk when this returns. Acquires `ProjectLock` to protect concurrent writers.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn write(&self, project: &Path) -> anyhow::Result<()> {
        let lock = ProjectLock::acquire(project).map_err(|why| match why {
            Unusable::Newer => anyhow::Error::msg(t!("studio.newer").into_owned()),
            Unusable::Locked(msg) => anyhow::Error::msg(msg),
        })?;
        self.write_holding(project, &lock)
    }

    /// Writes `manifest.json` while the caller already holds `ProjectLock` for the read-modify-write cycle.
    pub fn write_holding(&self, project: &Path, _lock: &ProjectLock) -> anyhow::Result<()> {
        let file = file(project);
        without_links(project, &file)?;
        // It is written here first, and then takes the other's name.
        without_links(project, &file.with_extension("nuevo"))?;
        keep_clips_out_of_git(project)?;
        escribe_json(&file, self)
    }

    /// Takes in the shots and films that somebody else has written in the file meanwhile, as a `git pull` does. Those that are
    /// here already stay as they are here, unless only there it is known how they ended. `gone` are the jobs the person has
    /// taken off the list.
    pub fn takes_in(&mut self, theirs: Self, project: &Path, gone: &HashSet<String>) {
        self.videos = budget::one_of_each(std::mem::take(&mut self.videos).into_iter().chain(theirs.videos));
        self.rig = self.rig.take().or(theirs.rig);
        for (video, audio) in theirs.backing {
            self.backing.entry(video).or_insert(audio);
        }
        let known: HashMap<String, usize> = self.shots.iter().enumerate().map(|(n, shot)| (shot.job.clone(), n)).collect();
        let mut names: HashSet<String> = self.shots.iter().map(|shot| shot.id.clone()).collect();
        let mut free = self.free_ids(project);
        // A first take that has to change its name takes its other takes with it.
        let mut renamed: HashMap<String, String> = HashMap::new();
        for mut shot in theirs.shots {
            if let Some(ours) = known.get(&shot.job).map(|n| &mut self.shots[*n]) {
                if ours.state == State::Unknown && shot.state.is_over() {
                    if shot.id != ours.id {
                        (shot.id, shot.clip, shot.frames) = (ours.id.clone(), None, vec![]);
                    }
                    // How it ended is theirs to say. What it is of and what was agreed to are known here.
                    *ours = Shot {
                        video: ours.video.take(),
                        estimate_micro_usd: ours.estimate_micro_usd,
                        estimate_is_approximate: ours.estimate_is_approximate,
                        not_charged: ours.not_charged,
                        ..shot
                    };
                } else if ours.state == State::Unknown && ours.remote.is_none() {
                    ours.remote = shot.remote;
                }
                continue;
            }
            if gone.contains(&shot.job) {
                continue;
            }
            let called = shot.id.clone();
            while names.contains(&shot.id) {
                // The files with that name are those of the one that is here.
                (shot.id, shot.clip, shot.frames) = (free(), None, vec![]);
            }
            if shot.id != called {
                renamed.insert(called, shot.id.clone());
            }
            if let Some(now) = shot.take_of.as_ref().and_then(|of| renamed.get(of)) {
                shot.take_of = Some(now.clone());
            }
            names.insert(shot.id.clone());
            if shot.state.is_going() {
                // Nobody is asking for it here. It can be looked for by hand.
                shot.state = State::Unknown;
            }
            self.shots.push(shot);
        }
        let mut clips: HashSet<String> = self.films.iter().map(|film| film.clip.clone()).collect();
        self.films.extend(theirs.films.into_iter().filter(|film| clips.insert(film.clip.clone())));
    }

    pub fn shot(&self, id: &str) -> Option<&Shot> {
        self.shots.iter().find(|shot| shot.id == id)
    }

    pub fn shot_mut(&mut self, id: &str) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|shot| shot.id == id)
    }

    /// One that no shot has nor any file on the disk, so that nothing is ever written over.
    pub fn next_id(&self, project: &Path) -> String {
        self.free_ids(project)()
    }

    /// One after another, each different, without looking through all the shots for each.
    fn free_ids(&self, project: &Path) -> impl FnMut() -> String + use<> {
        // The name of a first take that is gone stays taken: its other takes still say it.
        let names = self.shots.iter().flat_map(|shot| [Some(&shot.id), shot.take_of.as_ref()]).flatten().cloned();
        let (taken, project) = (names.collect::<HashSet<_>>(), project.to_path_buf());
        let mut ids = (self.shots.len() + 1..).map(|n| format!("shot-{n:03}"));
        let used = move |id: &String| taken.contains(id) || place(&project, &clip_of(&project, id)).is_some_and(|path| path.exists());
        move || ids.find(|id| !used(id)).expect("endless")
    }

    pub fn next_film(&self, project: &Path) -> String {
        let used = |path: &String| place(project, path).is_some_and(|path| path.exists());
        let folder = folder(project);
        (self.films.len() + 1..).map(|n| format!("{folder}/films/film-{n:03}.mp4")).find(|path| !used(path)).expect("endless")
    }

    pub fn video(&self, id: &str) -> Option<&Video> {
        self.videos.iter().find(|video| video.id == id)
    }

    pub fn video_mut(&mut self, id: &str) -> Option<&mut Video> {
        self.videos.iter_mut().find(|video| video.id == id)
    }

    /// Whether what says it is of `of` is of that video or, with None, is loose: also when its video is not in the list.
    fn is_of<'a>(&'a self, video: Option<&'a str>) -> impl Fn(Option<&str>) -> bool + 'a {
        // Once, and not for each: the list may be somebody else's, with thousands.
        let known: HashSet<&str> = self.videos.iter().map(|video| video.id.as_str()).collect();
        move |of| of.filter(|id| known.contains(id)) == video
    }

    pub fn shots_of<'a>(&'a self, video: Option<&'a str>) -> impl Iterator<Item = &'a Shot> {
        let is_of = self.is_of(video);
        self.shots.iter().filter(move |shot| is_of(shot.video.as_deref()))
    }

    pub fn last_film_of(&self, video: Option<&str>) -> Option<&Film> {
        let is_of = self.is_of(video);
        self.films.iter().rev().find(|film| is_of(film.video.as_deref()))
    }

    pub fn purse(&self, video: &str) -> Option<Purse> {
        Some(self.video(video)?.purse(self.shots_of(Some(video))))
    }

    /// The one that was being worked on in the studio: the last to be started or to have a shot. None if that shot was a loose
    /// one. Those made in a chat say nothing of it: after one, the studio would open where there is no limit.
    pub fn last_video(&self) -> Option<String> {
        let known: HashSet<&str> = self.videos.iter().map(|video| video.id.as_str()).collect();
        let of = |shot: &'_ Shot| shot.video.clone().filter(|id| known.contains(id.as_str()));
        let shots = self.shots.iter().filter(|shot| shot.thread.is_none()).max_by_key(|shot| shot.created);
        let video = self.videos.iter().max_by_key(|video| video.created);
        match (shots, video) {
            // Of two of the same second, the shot: its video was there before.
            (Some(shot), Some(video)) if shot.created >= video.created => of(shot),
            (_, video) => video.map(|video| video.id.clone()),
        }
    }

    /// Those chosen for a film. Another take goes where the first take of its shot was, however late it was made.
    pub fn kept<'a>(&'a self, video: Option<&'a str>) -> impl Iterator<Item = &'a Shot> {
        let mut kept: Vec<&Shot> = self.shots_of(video).filter(|shot| shot.kept && shot.state == State::Ready).collect();
        kept.sort_by_cached_key(|shot| {
            let root = self.root(shot);
            self.shots.iter().position(|one| self.root(one) == root)
        });
        kept.into_iter()
    }

    pub fn backing_of(&self, video: Option<&str>) -> Option<&str> {
        self.backing.get(video.unwrap_or_default()).map(String::as_str)
    }

    /// The name of the first take of the shot this one is of. A master from before there were takes is one of its draft's.
    pub fn root<'a>(&'a self, shot: &'a Shot) -> &'a str {
        let mut at = shot;
        // So many steps and no more: the list may be somebody else's, and go in a circle.
        for _ in 0..8 {
            if let Some(first) = &at.take_of {
                return first;
            }
            match at.master_of.as_deref().and_then(|draft| self.shot(draft)) {
                Some(draft) => at = draft,
                None => break,
            }
        }
        &at.id
    }

    /// All the takes of the shot that one is of, in the order they were made.
    pub fn takes(&self, id: &str) -> Vec<&Shot> {
        let Some(shot) = self.shot(id) else { return vec![] };
        let root = self.root(shot);
        self.shots.iter().filter(|one| one.video == shot.video && self.root(one) == root).collect()
    }

    /// Chooses a take for the film, or leaves it out. Only one take of a shot is in it.
    pub fn keeps(&mut self, id: &str, kept: bool) {
        let others: Vec<String> = self.takes(id).iter().map(|one| one.id.clone()).filter(|one| one != id).collect();
        for shot in &mut self.shots {
            if shot.id == id {
                shot.kept = kept;
            } else if kept && others.contains(&shot.id) {
                shot.kept = false;
                // Its draft was chosen with the master already there: that is not asked again.
                shot.declined |= shot.state == State::Ready && shot.master_of.as_deref() == Some(id);
            }
        }
    }

    /// The draft and the master between which the person has yet to choose, seen from either: the draft was approved, and its
    /// master has arrived. Until they choose, the film has the draft.
    pub fn to_choose(&self, id: &str) -> Option<(String, String)> {
        self.shots.iter().rev().filter(|master| master.state == State::Ready && !master.kept && !master.declined).find_map(|master| {
            let draft = self.shot(master.master_of.as_deref()?)?;
            (draft.kept && (master.id == id || draft.id == id)).then(|| (draft.id.clone(), master.id.clone()))
        })
    }
}

pub fn file(project: &Path) -> PathBuf {
    project.join(folder(project)).join("manifest.json")
}

pub fn lock_file(project: &Path) -> PathBuf {
    project.join(folder(project)).join("manifest.lock")
}

pub fn cast_folder(project: &Path) -> PathBuf {
    project.join(folder(project)).join("cast")
}

pub fn clip_of(project: &Path, id: &str) -> String {
    format!("{}/shots/{id}.mp4", folder(project))
}

pub fn frame_of(project: &Path, id: &str, n: usize) -> String {
    format!("{}/frames/{id}/{n:02}.png", folder(project))
}

pub fn audio(project: &Path, name: &str) -> String {
    format!("{}/audio/{name}", folder(project))
}

pub fn picture(project: &Path, name: &str) -> String {
    format!("{}/pictures/{name}", folder(project))
}

/// Where one of the manifest's paths is. None if it leaves the studio's folder.
pub fn place(project: &Path, path: &str) -> Option<PathBuf> {
    let inside = Path::new(path).strip_prefix(folder(project)).ok()?;
    let plain = inside.components().all(|part| matches!(part, Component::Normal(_)));
    // A colon names another drive, or a hidden part of a file.
    (plain && !path.contains([':', '\\'])).then(|| project.join(path))
}

/// The same for one that is there and is going to be read or sent: a link inside the folder does not lead out of it.
pub fn existing(project: &Path, path: &str) -> Option<PathBuf> {
    real(project, path).map(|(place, _)| place)
}

/// Where it is, and what Windows says that is in truth.
fn real(project: &Path, path: &str) -> Option<(PathBuf, PathBuf)> {
    let place = place(project, path)?;
    let (real, folder) = (place.canonicalize().ok()?, project.canonicalize().ok()?.join(folder(project)));
    (real.is_file() && real.starts_with(folder)).then_some((place, real))
}

/// One called as a clip is. It is only enough to show its button: before it is opened or given to ffmpeg, `clip_at`.
pub fn called_a_clip(project: &Path, path: &str) -> Option<PathBuf> {
    let (place, real) = real(project, path)?;
    // Windows opens a file with the program its name says, so an `.exe` would be run. The short name of another can end the same.
    let is_mp4 = |path: &Path| path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mp4"));
    (is_mp4(&place) && is_mp4(&real)).then_some(place)
}

/// A clip that is there and is one, also on the inside. It reads the file: not while the window is being drawn.
pub fn clip_at(project: &Path, path: &str) -> Option<PathBuf> {
    called_a_clip(project, path).filter(|clip| is_whole(clip))
}

/// Where one of the manifest's paths is going to be written, with its folder made.
pub fn to_write(project: &Path, path: &str) -> io::Result<PathBuf> {
    let to = place(project, path).ok_or(io::ErrorKind::InvalidFilename)?;
    without_links(project, &to)?;
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    Ok(to)
}

/// An error if there is a link anywhere from the project to there: the project may have come with one, and what is written
/// through it would go to another folder of this computer.
fn without_links(project: &Path, to: &Path) -> io::Result<()> {
    let mut so_far = project.to_path_buf();
    for part in to.strip_prefix(project).map_err(io::Error::other)?.components() {
        so_far.push(part);
        match fs::symlink_metadata(&so_far) {
            // Junctions too.
            Ok(what) if what.is_symlink() => return Err(io::Error::other(t!("studio.linked", path = so_far.display()))),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// The folder itself, however it was written: `C:\Dev` and `c:\dev` are one, and so is a drive that leads to it.
pub fn real_folder(project: &Path) -> PathBuf {
    project.canonicalize().unwrap_or_else(|_| project.to_path_buf())
}

/// Clips weigh too much for git. The manifest and the cast do go in.
fn keep_clips_out_of_git(project: &Path) -> io::Result<()> {
    let file = project.join(folder(project)).join(".gitignore");
    without_links(project, &file)?;
    if file.exists() {
        return Ok(());
    }
    fs::create_dir_all(project.join(folder(project)))?;
    fs::write(file, "/shots/\n/frames/\n/films/\n/pictures/\n/audio/\n*.part\n*.nuevo\n*.roto-*\nmanifest.lock\n")
}

#[cfg(test)]
pub mod tests {
    use super::super::budget::tests::video;
    use super::super::provider::Kind;
    use super::*;

    /// A folder of its own for each test, gone at the end.
    pub struct Project(pub PathBuf);

    impl Project {
        pub fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("kiri-studio-{name}-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        pub fn put(&self, path: &str, bytes: &[u8]) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    pub fn shot(id: &str, state: State) -> Shot {
        Shot {
            id: id.into(),
            // Each has its own, as they do.
            job: uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, id.as_bytes()).to_string(),
            remote: None,
            state,
            model: "wan-3.0".into(),
            provider: Provider::Fal,
            quality: Quality::Draft,
            size: "480p".into(),
            seconds: 5,
            shape: Shape::Wide,
            prompt: "@mira crosses the harbour".into(),
            seed: 7,
            first_frame: None,
            last_frame: None,
            cast: vec![Member { name: "mira".into(), picture: ".kiri/studio/cast/mira.png".into(), outfit: None }],
            follows: None,
            master_of: None,
            finishes: None,
            take_of: None,
            declined: false,
            trim: Trim::default(),
            thread: Some(3),
            estimate_micro_usd: 250_000,
            estimate_is_approximate: true,
            charged_micro_usd: None,
            not_charged: false,
            video: None,
            created: 1,
            finished: None,
            clip: None,
            frames: vec![],
            kept: false,
        }
    }

    #[test]
    fn what_is_written_is_read_back_the_same() {
        let project = Project::new("back");
        let failed = State::Failed { why: Trouble { kind: Kind::Refused, said: "no".into() } };
        let states = [State::Sending, State::Unknown, State::Waiting { ahead: Some(2) }, State::Making, State::NotSaved { why: NotSaved::Disk("full".into()) }, State::Ready, failed, State::Cancelled];
        let shots = states.into_iter().enumerate().map(|(n, state)| shot(&format!("shot-{n:03}"), state)).collect();
        let manifest = Manifest { shots, ..Manifest::default() };
        manifest.write(&project.0).unwrap();
        assert_eq!(Manifest::read(&project.0), Ok((manifest, None)));
        let ignored = fs::read_to_string(project.0.join(".kiri/studio/.gitignore")).unwrap();
        assert!(ignored.contains("/shots/") && ignored.contains("manifest.lock") && !ignored.contains("manifest.json") && !ignored.contains("cast"));
    }

    #[test]
    fn one_from_a_newer_kiri_is_left_alone() {
        let project = Project::new("newer");
        let text = br#"{"version": 3, "shots": {"another": "shape"}}"#;
        project.put(".kiri/studio/manifest.json", text);
        assert_eq!(Manifest::read(&project.0), Err(Unusable::Newer));
        assert_eq!(fs::read(file(&project.0)).unwrap(), text);
    }

    #[test]
    fn a_broken_one_is_put_aside_and_not_lost() {
        let project = Project::new("broken");
        project.put(".kiri/studio/manifest.json", b"{ half");
        let (manifest, aside) = Manifest::read(&project.0).unwrap();
        assert!(manifest.shots.is_empty());
        assert_eq!(fs::read(aside.unwrap()).unwrap(), b"{ half");
    }

    #[test]
    fn a_path_never_leaves_the_studio() {
        let project = Project::new("paths");
        project.put("secret.txt", b"x");
        project.put(".kiri/studio/cast/mira.png", b"x");
        for bad in ["secret.txt", "../secret.txt", ".kiri/studio/../../secret.txt", "C:\\Users\\x\\.ssh\\id_rsa", "C:/Users/x", "//server/share/x", ".kiri/studio/cast/mira.png:hidden", ".kiri/studio\\..\\..\\secret.txt", "/etc/passwd", ""] {
            assert_eq!(existing(&project.0, bad), None, "{bad}");
        }
        assert!(existing(&project.0, ".kiri/studio/cast/mira.png").is_some());
        assert_eq!(existing(&project.0, ".kiri/studio/cast/nobody.png"), None);
    }

    /// A junction, which needs no special permission. It has to be taken away before the folder is.
    fn link(project: &Project, at: &str, to: &Path) -> PathBuf {
        let link = project.0.join(at);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.to_string_lossy().replace('/', "\\")).arg(to).output();
        assert!(made.unwrap().status.success());
        link
    }

    #[test]
    fn a_new_project_gets_kiris_folder_and_one_with_a_studio_from_lup_keeps_it() {
        let new = Project::new("folder-new");
        assert_eq!(folder(&new.0), ".kiri/studio");
        Manifest::default().write(&new.0).unwrap();
        assert!(new.0.join(".kiri/studio/manifest.json").is_file() && !new.0.join(".lup").exists());
        // The list of shots, that of stills, or one of them put aside for not being understood.
        for sign in ["manifest.json", "stills/stills.json", "manifest.roto-2026-12-30-101010.json", "stills/stills.roto-2026-12-30-101010.json"] {
            let old = Project::new("folder-old");
            old.put(&format!(".lup/studio/{sign}"), b"{}");
            assert_eq!(folder(&old.0), ".lup/studio", "{sign}");
        }
        // What else Lup kept in the project is no studio.
        let notes = Project::new("folder-notes");
        notes.put(".lup/handoff/1/1/note.md", b"x");
        assert_eq!(folder(&notes.0), ".kiri/studio");
        // With both, kiri's, and Lup's paths are no longer in it.
        let both = Project::new("folder-both");
        both.put(".lup/studio/manifest.json", b"{}");
        both.put(".lup/studio/cast/mira.png", b"x");
        both.put(".kiri/studio/cast/mira.png", b"x");
        assert_eq!(folder(&both.0), ".kiri/studio");
        assert_eq!(file(&both.0), both.0.join(".kiri/studio/manifest.json"));
        assert_eq!(existing(&both.0, ".lup/studio/cast/mira.png"), None);
        assert!(existing(&both.0, ".kiri/studio/cast/mira.png").is_some());
    }

    #[test]
    fn a_project_from_lup_is_read_and_written_where_its_studio_is() {
        let project = Project::new("of-lup");
        for file in ["shots/shot-001.mp4", "cast/mira.png", "stills/still-001.png"] {
            project.put(&format!(".lup/studio/{file}"), b"x");
        }
        let old = Shot { clip: Some(".lup/studio/shots/shot-001.mp4".into()), ..shot("shot-001", State::Ready) };
        let written = Manifest { shots: vec![old.clone()], ..Manifest::default() };
        project.put(".lup/studio/manifest.json", &serde_json::to_vec(&written).unwrap());
        let (read, aside) = Manifest::read(&project.0).unwrap();
        assert_eq!((&read.shots, aside), (&vec![old], None));
        assert!(existing(&project.0, ".lup/studio/shots/shot-001.mp4").is_some());
        let cast = super::super::cast::all(&project.0);
        assert_eq!(cast.iter().map(|one| one.picture.as_str()).collect::<Vec<_>>(), [".lup/studio/cast/mira.png"]);
        let added = super::super::cast::place_for(&project.0, Path::new("C:/x/mira.jpg"));
        assert_eq!(added.as_deref(), Some(".lup/studio/cast/mira-2.jpg"));
        assert_eq!(read.next_id(&project.0), "shot-002");
        assert_eq!(clip_of(&project.0, "shot-002"), ".lup/studio/shots/shot-002.mp4");
        assert_eq!(read.next_film(&project.0), ".lup/studio/films/film-001.mp4");
        read.write(&project.0).unwrap();
        assert!(project.0.join(".lup/studio/.gitignore").is_file());
        assert_eq!(Manifest::read(&project.0).unwrap().0, read);
        assert!(!project.0.join(".kiri").exists(), "nothing of it is copied or moved");
    }

    #[test]
    fn lups_folder_is_held_to_the_same_as_kiris() {
        let (project, elsewhere) = (Project::new("lup-hostile"), Project::new("lup-elsewhere"));
        project.put(".lup/studio/manifest.json", b"{}");
        project.put("secret.txt", b"secret");
        for bad in ["secret.txt", ".lup/studio/../../secret.txt", ".lup/studio\\..\\..\\secret.txt", ".lup/handoff/x", ".kiri/studio/x.png",
            "C:/Users/x", "//server/share/x", ".lup/studio/cast/mira.png:hidden", "/etc/passwd", ""] {
            assert_eq!(existing(&project.0, bad), None, "{bad}");
            assert!(to_write(&project.0, bad).is_err(), "{bad}");
        }
        elsewhere.put("id_rsa.png", b"secret");
        let way = link(&project, ".lup/studio/cast", &elsewhere.0);
        assert_eq!(existing(&project.0, ".lup/studio/cast/id_rsa.png"), None);
        assert!(to_write(&project.0, ".lup/studio/cast/mira.png").is_err());
        fs::remove_dir(way).unwrap();
        // The whole of `.lup` a way out: its list is not read, nor anything written through it.
        let through = Project::new("lup-through");
        elsewhere.put("studio/manifest.json", b"{}");
        let way = link(&through, ".lup", &elsewhere.0);
        assert!(matches!(Manifest::read(&through.0), Err(Unusable::Locked(_))));
        assert!(Manifest::default().write(&through.0).is_err());
        assert_eq!(fs::read(elsewhere.0.join("studio/manifest.json")).unwrap(), b"{}");
        fs::remove_dir(way).unwrap();
    }

    #[test]
    fn a_link_inside_the_folder_does_not_lead_out() {
        let (project, elsewhere) = (Project::new("link"), Project::new("elsewhere"));
        elsewhere.put("id_rsa.png", b"secret");
        let link = link(&project, ".kiri/studio/cast", &elsewhere.0);
        assert_eq!(existing(&project.0, ".kiri/studio/cast/id_rsa.png"), None);
        assert!(to_write(&project.0, ".kiri/studio/cast/mira.png").is_err());
        assert!(to_write(&project.0, ".kiri/studio/pictures/mira.png").is_ok());
        fs::remove_dir(link).unwrap();
        assert!(to_write(&project.0, ".kiri/studio/../../mira.png").is_err());
    }

    #[test]
    fn nothing_is_put_aside_nor_written_in_another_folder() {
        for at in [".kiri", ".kiri/studio"] {
            let (project, elsewhere) = (Project::new("away"), Project::new("theirs"));
            let inside = if at == ".kiri" { "studio/manifest.json" } else { "manifest.json" };
            elsewhere.put(inside, b"{ not ours");
            let link = link(&project, at, &elsewhere.0);
            assert!(matches!(Manifest::read(&project.0), Err(Unusable::Locked(_))));
            assert!(Manifest::default().write(&project.0).is_err());
            assert_eq!(fs::read(elsewhere.0.join(inside)).unwrap(), b"{ not ours");
            assert_eq!(fs::read_dir(elsewhere.0.join(inside).parent().unwrap()).unwrap().count(), 1, "nothing was left there");
            fs::remove_dir(link).unwrap();
        }
    }

    #[test]
    fn only_a_clip_is_taken_for_one() {
        let project = Project::new("clips");
        let whole = super::super::clip::tests::small_clip();
        for (file, inside) in [("a.mp4", whole.as_str()), ("b.MP4", &whole), ("a.mp4.exe", &whole), ("a.lnk", &whole), ("list.mp4", "#EXTM3U\nC:/secret.ts")] {
            project.put(&format!(".kiri/studio/shots/{file}"), inside.as_bytes());
        }
        project.put("outside.mp4", whole.as_bytes());
        let is_one = |path: &str| clip_at(&project.0, path).is_some();
        assert!(is_one(".kiri/studio/shots/a.mp4") && is_one(".kiri/studio/shots/b.MP4"));
        for bad in [".kiri/studio/shots/a.mp4.exe", ".kiri/studio/shots/a.lnk", ".kiri/studio/shots/list.mp4", ".kiri/studio/shots/none.mp4", "outside.mp4"] {
            assert!(!is_one(bad), "{bad}");
        }
        assert_eq!(called_a_clip(&project.0, ".kiri/studio/shots/a.mp4.exe"), None);
    }

    #[test]
    fn how_it_ended_elsewhere_is_taken_by_one_that_nobody_knows_how_it_ended() {
        let project = Project::new("ended");
        let ended = Shot { charged_micro_usd: Some(250_000), clip: Some(clip_of(&project.0, "shot-001")), ..shot("shot-001", State::Ready) };
        // What it is of and what was agreed to do not change because of what comes.
        let theirs = Manifest { shots: vec![Shot { video: Some("another".into()), estimate_micro_usd: 0, not_charged: true, ..ended.clone() }], ..Manifest::default() };
        for (ours, now) in [(State::Unknown, State::Ready), (State::Making, State::Making), (State::Cancelled, State::Cancelled)] {
            let mut here = Manifest { shots: vec![shot("shot-001", ours)], ..Manifest::default() };
            here.takes_in(theirs.clone(), &project.0, &HashSet::new());
            assert_eq!((here.shots.len(), &here.shots[0].state), (1, &now));
            if now == State::Ready {
                assert_eq!(here.shots[0], ended);
            }
        }
    }

    #[test]
    fn one_that_has_to_change_its_name_does_not_keep_the_files_of_the_other() {
        let project = Project::new("both");
        let one = |job: &str| Shot { job: job.into(), clip: Some(clip_of(&project.0, "shot-002")), frames: vec![frame_of(&project.0, "shot-002", 1)], ..shot("shot-002", State::Ready) };
        Manifest { shots: vec![one("a"), one("b")], ..Manifest::default() }.write(&project.0).unwrap();
        let read = Manifest::read(&project.0).unwrap().0.shots;
        assert_eq!(read[0], one("a"));
        assert_eq!((read[1].job.as_str(), read[1].id == "shot-002", &read[1].clip, read[1].frames.len()), ("b", false, &None, 0));
    }

    #[test]
    fn of_the_same_shot_the_one_that_says_more_stays() {
        let project = Project::new("more");
        let named = |state| Shot { remote: Some("764cabcf-b745".into()), ..shot("shot-001", state) };
        let failed = shot("shot-001", State::Cancelled);
        let ready = Shot { clip: Some(clip_of(&project.0, "shot-001")), ..named(State::Ready) };
        for (less, more) in [(shot("shot-001", State::Unknown), named(State::Making)), (failed.clone(), ready.clone()), (named(State::Making), failed)] {
            for shots in [vec![less.clone(), more.clone()], vec![more.clone(), less.clone()]] {
                Manifest { shots, ..Manifest::default() }.write(&project.0).unwrap();
                assert_eq!(Manifest::read(&project.0).unwrap().0.shots, [more.clone()]);
            }
        }
        // The name its provider gave it is what it can be looked for by.
        let mut here = Manifest { shots: vec![shot("shot-001", State::Unknown)], ..Manifest::default() };
        here.takes_in(Manifest { shots: vec![named(State::Making)], ..Manifest::default() }, &project.0, &HashSet::new());
        assert!(here.shots[0].can_be_looked_for());
    }

    #[test]
    fn the_same_job_twice_is_one_shot() {
        let project = Project::new("twice");
        let shots = vec![shot("shot-001", State::Making), shot("shot-001", State::Ready)];
        Manifest { shots, ..Manifest::default() }.write(&project.0).unwrap();
        let (read, _) = Manifest::read(&project.0).unwrap();
        assert_eq!((read.shots.len(), &read.shots[0].state), (1, &State::Ready));
    }

    #[test]
    fn a_folder_is_one_however_it_is_written() {
        let project = Project::new("Case");
        let shouted = PathBuf::from(project.0.to_string_lossy().to_uppercase());
        assert_ne!(shouted, project.0);
        assert_eq!(real_folder(&shouted), real_folder(&project.0));
    }

    #[test]
    fn what_comes_from_elsewhere_goes_beside_what_is_here() {
        let project = Project::new("beside");
        let named = |id: &str, job: &str, state| Shot { job: job.into(), clip: Some(clip_of(&project.0, id)), ..shot(id, state) };
        let mut ours = Manifest { shots: vec![named("shot-001", "a", State::Ready)], ..Manifest::default() };
        let film = Film { clip: ".kiri/studio/films/film-001.mp4".into(), shots: vec![], video: None, created: 1 };
        let theirs = Manifest {
            shots: vec![named("shot-001", "a", State::Making), named("shot-001", "b", State::Ready), named("shot-007", "c", State::Making), named("shot-008", "gone", State::Unknown)],
            films: vec![film.clone()],
            ..Manifest::default()
        };
        let gone = HashSet::from(["gone".to_string()]);
        for _ in 0..2 {
            ours.takes_in(theirs.clone(), &project.0, &gone);
        }
        let now: Vec<_> = ours.shots.iter().map(|shot| (shot.id.as_str(), shot.job.as_str(), &shot.state, shot.clip.is_some())).collect();
        assert_eq!(now, [("shot-001", "a", &State::Ready, true), ("shot-002", "b", &State::Ready, false), ("shot-007", "c", &State::Unknown, true)]);
        assert_eq!(ours.films, [film]);
    }

    #[test]
    fn a_list_from_before_there_were_videos_is_read_and_all_in_it_is_loose() {
        let project = Project::new("before");
        let before = Manifest { shots: vec![shot("shot-001", State::Ready)], ..Manifest::default() };
        before.write(&project.0).unwrap();
        let written = fs::read_to_string(file(&project.0)).unwrap();
        assert!(!written.contains("video") && !written.contains("not_charged"), "{written}");
        let read = Manifest::read(&project.0).unwrap().0;
        assert_eq!((read.shots_of(None).count(), read.last_video()), (1, None));
    }

    #[test]
    fn a_pull_brings_the_others_videos_and_raises_no_limit() {
        let project = Project::new("videos");
        let of = |id: &str, video: &str| Shot { video: Some(video.into()), ..shot(id, State::Ready) };
        let mut ours = Manifest { shots: vec![of("shot-001", "a")], videos: vec![video("a", 1_000_000)], ..Manifest::default() };
        let theirs = Manifest { shots: vec![of("shot-002", "b"), of("shot-003", "nobody")], videos: vec![video("a", 9_000_000), video("b", 500_000)], ..Manifest::default() };
        for _ in 0..2 {
            ours.takes_in(theirs.clone(), &project.0, &HashSet::new());
        }
        assert_eq!(ours.videos, [video("a", 1_000_000), video("b", 500_000)]);
        assert_eq!(ours.purse("b").map(Purse::left), Some(250_000));
        assert_eq!(ours.shots_of(None).map(|shot| shot.id.as_str()).collect::<Vec<_>>(), ["shot-003"], "of a video that is not here");
    }

    #[test]
    fn it_opens_on_the_video_that_was_being_worked_on() {
        let at = |id: &str, created, video: Option<&str>| Shot { created, video: video.map(Into::into), thread: None, ..shot(id, State::Ready) };
        let videos = vec![video("a", 1), Video { created: 20, ..video("b", 1) }];
        let last = |shots| Manifest { shots, videos: videos.clone(), ..Manifest::default() }.last_video();
        assert_eq!(last(vec![at("shot-001", 10, Some("a"))]).as_deref(), Some("b"));
        assert_eq!(last(vec![at("shot-001", 30, Some("a"))]).as_deref(), Some("a"));
        assert_eq!(last(vec![at("shot-001", 30, None)]), None);
        // A clip made in a chat does not take the studio away from its video, and from its limit.
        assert_eq!(last(vec![at("shot-001", 30, Some("a")), Shot { thread: Some(3), ..at("shot-002", 40, None) }]).as_deref(), Some("a"));
    }

    #[test]
    fn a_name_is_never_used_twice() {
        let project = Project::new("names");
        let mut manifest = Manifest::default();
        assert_eq!(manifest.next_id(&project.0), "shot-001");
        // A clip that is there, though the manifest was lost.
        project.put(&clip_of(&project.0, "shot-001"), b"x");
        assert_eq!(manifest.next_id(&project.0), "shot-002");
        manifest.shots.push(shot("shot-002", State::Ready));
        assert_eq!(manifest.next_id(&project.0), "shot-003");
    }

    #[test]
    fn a_list_from_before_takes_loads_and_another_take_removes_none() {
        let old: Manifest = serde_json::from_str(r#"{"version":2,"shots":[{"id":"shot-001","job":"a","state":{"at":"ready"},"model":"wan-3.0","provider":"fal","quality":"draft","size":"480p","seconds":5,"shape":"wide","prompt":"x","seed":7,"estimate_micro_usd":1,"created":1,"kept":true}]}"#).unwrap();
        assert_eq!((old.shots[0].take_of.as_deref(), old.takes("shot-001").len()), (None, 1));
        let project = Project::new("takes");
        let mut list = old.clone();
        let second = Shot { take_of: Some("shot-001".into()), ..shot("shot-003", State::Ready) };
        list.shots.extend([shot("shot-002", State::Ready), second]);
        list.write(&project.0).unwrap();
        let mut list = Manifest::read(&project.0).unwrap().0;
        let names = |shots: Vec<&Shot>| shots.iter().map(|shot| shot.id.clone()).collect::<Vec<_>>();
        assert_eq!(names(list.takes("shot-003")), ["shot-001", "shot-003"]);
        // The other take goes in the film instead of the first, and where the first was.
        list.shots[1].kept = true;
        list.keeps("shot-003", true);
        assert_eq!(names(list.kept(None).collect()), ["shot-003", "shot-002"]);
        assert_eq!(list.shots.len(), 3);
        // The name of a first take that is taken off is not given to another shot.
        list.shots.remove(0);
        list.shots.remove(0);
        assert_eq!(list.next_id(&project.0), "shot-002");
    }

    #[test]
    fn a_master_does_not_replace_an_approved_draft_until_the_person_chooses() {
        let draft = Shot { kept: true, ..shot("shot-001", State::Ready) };
        let master = Shot { quality: Quality::Master, master_of: Some("shot-001".into()), ..shot("shot-002", State::Ready) };
        let mut list = Manifest { shots: vec![draft, master], ..Manifest::default() };
        let film = |list: &Manifest| list.kept(None).map(|shot| shot.id.clone()).collect::<Vec<_>>();
        let both = Some(("shot-001".to_string(), "shot-002".to_string()));
        assert_eq!((film(&list), list.to_choose("shot-001"), list.to_choose("shot-002")), (vec!["shot-001".to_string()], both.clone(), both));
        // To stay with the draft.
        let mut stays = list.clone();
        stays.shots[1].declined = true;
        assert_eq!((film(&stays), stays.to_choose("shot-001")), (vec!["shot-001".to_string()], None));
        // Choosing the draft again, with the master there, is an answer too.
        let mut again = list.clone();
        again.keeps("shot-001", true);
        assert_eq!((film(&again), again.to_choose("shot-001")), (vec!["shot-001".to_string()], None));
        // To use the master.
        list.keeps("shot-002", true);
        assert_eq!((film(&list), list.to_choose("shot-002")), (vec!["shot-002".to_string()], None));
    }

    #[test]
    fn a_list_without_a_rig_still_opens_and_one_with_it_keeps_it() {
        let old: Manifest = serde_json::from_str(r#"{"version":2,"shots":[],"films":[]}"#).unwrap();
        assert_eq!(old.rig, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("rig"));
        let chosen = Manifest { rig: Some(Rig { profile: "apache".into(), ..Rig::default() }), ..Manifest::default() };
        assert_eq!(serde_json::from_str::<Manifest>(&serde_json::to_string(&chosen).unwrap()).unwrap(), chosen);
    }

    #[test]
    fn project_lock_blocks_second_writer_until_dropped() {
        let project = Project::new("lock");
        Manifest::default().write(&project.0).unwrap();

        let first = ProjectLock::acquire(&project.0).expect("first lock acquires");
        let second = ProjectLock::acquire(&project.0);
        assert!(matches!(second, Err(Unusable::Locked(_))), "expected Locked while first guard is held");
        assert!(Manifest::default().write(&project.0).is_err(), "write must fail while another writer holds lock");
        // Reads stay unblocked so a second window can inspect read-only.
        assert!(Manifest::read(&project.0).is_ok());

        drop(first);
        let after = ProjectLock::acquire(&project.0);
        assert!(after.is_ok(), "second lock must succeed immediately after first guard drops");
    }
}
