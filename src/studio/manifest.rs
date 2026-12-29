//! What is known of every shot, inside the project: `.lup/studio/manifest.json`. The clips and pictures are beside it, so that
//! whoever works in the folder, a person or an AI, finds them by their path.
//!
//! The project may come from someone else, and this file with it. So nothing written here is ever taken as a place to send a
//! key, a file outside the studio's folder is never read nor sent, and nothing that costs money starts because of it.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::clip::NotSaved;
use super::models::{Provider, Quality, Shape};
use super::provider::Trouble;
use crate::guardado::{Lectura, escribe_json, lee_json};

/// Goes up when an older Lup could no longer read it.
const VERSION: u32 = 1;
const FOLDER: &str = ".lup/studio";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "at")]
pub enum State {
    /// Written down, and leaving. If it is still here when Lup opens, nobody knows whether it arrived.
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
}

/// One shot. The paths are from the project's folder, with `/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// "shot-007", which is also how its files are called.
    pub id: String,
    /// The name Lup gave the job before sending it.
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

/// Several clips put together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Film {
    pub clip: String,
    pub shots: Vec<String>,
    pub created: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub shots: Vec<Shot>,
    #[serde(default)]
    pub films: Vec<Film>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self { version: VERSION, shots: vec![], films: vec![] }
    }
}

/// Why a project's shots cannot be used. Nothing is made while it is so: there would be nowhere to write it down.
#[derive(Debug, Clone, PartialEq)]
pub enum Unusable {
    /// A newer Lup wrote it.
    Newer,
    Locked(String),
}

/// What was read, and the file that had to be put aside because it could not be understood.
pub type Read = Result<(Manifest, Option<PathBuf>), Unusable>;

impl Manifest {
    pub fn read(project: &Path) -> Read {
        // Looked at first on its own: a newer one could not be understood whole, and it must not be put aside.
        let file = file(project);
        #[derive(Deserialize)]
        struct Head {
            version: u32,
        }
        let head = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Head>(&bytes).ok());
        if head.is_some_and(|head| head.version > VERSION) {
            return Err(Unusable::Newer);
        }
        match lee_json(&file) {
            Lectura::Bien(manifest) => Ok((manifest, None)),
            Lectura::NoHay => Ok((Self::default(), None)),
            Lectura::Rota(aside) => Ok((Self::default(), Some(aside))),
            Lectura::Cogida(error) => Err(Unusable::Locked(error.to_string())),
        }
    }

    /// It is whole on the disk when this returns.
    pub fn write(&self, project: &Path) -> anyhow::Result<()> {
        keep_clips_out_of_git(project)?;
        escribe_json(&file(project), self)
    }

    pub fn shot(&self, id: &str) -> Option<&Shot> {
        self.shots.iter().find(|shot| shot.id == id)
    }

    pub fn shot_mut(&mut self, id: &str) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|shot| shot.id == id)
    }

    /// One that no shot has nor any file on the disk, so that nothing is ever written over.
    pub fn next_id(&self, project: &Path) -> String {
        let used = |id: &String| self.shot(id).is_some() || place(project, &clip_of(id)).is_some_and(|path| path.exists());
        (self.shots.len() + 1..).map(|n| format!("shot-{n:03}")).find(|id| !used(id)).expect("endless")
    }

    pub fn next_film(&self, project: &Path) -> String {
        let used = |path: &String| place(project, path).is_some_and(|path| path.exists());
        (self.films.len() + 1..).map(|n| format!("{FOLDER}/films/film-{n:03}.mp4")).find(|path| !used(path)).expect("endless")
    }

    /// Those chosen for the film, in the order they were made.
    pub fn kept(&self) -> impl Iterator<Item = &Shot> {
        self.shots.iter().filter(|shot| shot.kept && shot.state == State::Ready)
    }
}

pub fn file(project: &Path) -> PathBuf {
    project.join(FOLDER).join("manifest.json")
}

pub fn cast_folder(project: &Path) -> PathBuf {
    project.join(FOLDER).join("cast")
}

pub fn clip_of(id: &str) -> String {
    format!("{FOLDER}/shots/{id}.mp4")
}

pub fn frame_of(id: &str, n: usize) -> String {
    format!("{FOLDER}/frames/{id}/{n:02}.png")
}

pub fn picture(name: &str) -> String {
    format!("{FOLDER}/pictures/{name}")
}

/// Where one of the manifest's paths is. None if it leaves the studio's folder.
pub fn place(project: &Path, path: &str) -> Option<PathBuf> {
    let inside = Path::new(path).strip_prefix(FOLDER).ok()?;
    let plain = inside.components().all(|part| matches!(part, Component::Normal(_)));
    // A colon names another drive, or a hidden part of a file.
    (plain && !path.contains([':', '\\'])).then(|| project.join(path))
}

/// The same for one that is there and is going to be read or sent: a link inside the folder does not lead out of it.
pub fn existing(project: &Path, path: &str) -> Option<PathBuf> {
    let place = place(project, path)?;
    let (real, folder) = (place.canonicalize().ok()?, project.canonicalize().ok()?.join(FOLDER));
    (real.is_file() && real.starts_with(folder)).then_some(place)
}

/// Clips weigh too much for git. The manifest and the cast do go in.
fn keep_clips_out_of_git(project: &Path) -> io::Result<()> {
    let file = project.join(FOLDER).join(".gitignore");
    if file.exists() {
        return Ok(());
    }
    fs::create_dir_all(project.join(FOLDER))?;
    fs::write(file, "/shots/\n/frames/\n/films/\n/pictures/\n*.part\n*.nuevo\n*.roto-*\n")
}

#[cfg(test)]
pub mod tests {
    use super::super::provider::Kind;
    use super::*;

    /// A folder of its own for each test, gone at the end.
    pub struct Project(pub PathBuf);

    impl Project {
        pub fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("lup-studio-{name}-{}", uuid::Uuid::new_v4()));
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
            job: "3f2b8c1a-1111-4222-8333-444455556666".into(),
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
            cast: vec![Member { name: "mira".into(), picture: ".lup/studio/cast/mira.png".into() }],
            follows: None,
            master_of: None,
            thread: Some(3),
            estimate_micro_usd: 250_000,
            estimate_is_approximate: true,
            charged_micro_usd: None,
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
        let ignored = fs::read_to_string(project.0.join(".lup/studio/.gitignore")).unwrap();
        assert!(ignored.contains("/shots/") && !ignored.contains("manifest") && !ignored.contains("cast"));
    }

    #[test]
    fn one_from_a_newer_lup_is_left_alone() {
        let project = Project::new("newer");
        let text = br#"{"version": 2, "shots": {"another": "shape"}}"#;
        project.put(".lup/studio/manifest.json", text);
        assert_eq!(Manifest::read(&project.0), Err(Unusable::Newer));
        assert_eq!(fs::read(file(&project.0)).unwrap(), text);
    }

    #[test]
    fn a_broken_one_is_put_aside_and_not_lost() {
        let project = Project::new("broken");
        project.put(".lup/studio/manifest.json", b"{ half");
        let (manifest, aside) = Manifest::read(&project.0).unwrap();
        assert!(manifest.shots.is_empty());
        assert_eq!(fs::read(aside.unwrap()).unwrap(), b"{ half");
    }

    #[test]
    fn a_path_never_leaves_the_studio() {
        let project = Project::new("paths");
        project.put("secret.txt", b"x");
        project.put(".lup/studio/cast/mira.png", b"x");
        for bad in ["secret.txt", "../secret.txt", ".lup/studio/../../secret.txt", "C:\\Users\\x\\.ssh\\id_rsa", "C:/Users/x", "//server/share/x", ".lup/studio/cast/mira.png:hidden", ".lup/studio\\..\\..\\secret.txt", "/etc/passwd", ""] {
            assert_eq!(existing(&project.0, bad), None, "{bad}");
        }
        assert!(existing(&project.0, ".lup/studio/cast/mira.png").is_some());
        assert_eq!(existing(&project.0, ".lup/studio/cast/nobody.png"), None);
    }

    #[test]
    fn a_link_inside_the_folder_does_not_lead_out() {
        let (project, elsewhere) = (Project::new("link"), Project::new("elsewhere"));
        elsewhere.put("id_rsa.png", b"secret");
        fs::create_dir_all(project.0.join(".lup/studio")).unwrap();
        let link = project.0.join(".lup/studio/cast");
        // A junction, which needs no special permission.
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link.to_string_lossy().replace('/', "\\")).arg(&elsewhere.0).output();
        assert!(made.unwrap().status.success());
        assert_eq!(existing(&project.0, ".lup/studio/cast/id_rsa.png"), None);
        fs::remove_dir(link).unwrap();
    }

    #[test]
    fn a_name_is_never_used_twice() {
        let project = Project::new("names");
        let mut manifest = Manifest::default();
        assert_eq!(manifest.next_id(&project.0), "shot-001");
        // A clip that is there, though the manifest was lost.
        project.put(&clip_of("shot-001"), b"x");
        assert_eq!(manifest.next_id(&project.0), "shot-002");
        manifest.shots.push(shot("shot-002", State::Ready));
        assert_eq!(manifest.next_id(&project.0), "shot-003");
    }
}
