//! Bringing a finished clip and making sure it is whole. It comes from the internet: every size it claims is checked against
//! the room it has. Until it is known to be whole it has another name, so nobody takes half a clip for one.

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::claves::direccion::Direccion;
use crate::claves::red::{self, Peticion};

/// Far more than thirty seconds at full size.
const HEAVIEST: usize = 2 << 30;
const PATIENCE: Duration = Duration::from_secs(30 * 60);
/// What it can go without a word. After that it is asked for again.
const SILENCE: Duration = Duration::from_secs(60);
const MOST_BOXES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotSaved {
    /// It did not come, or came broken. It is worth another try.
    Lost,
    /// The provider no longer has it.
    Gone,
    /// It cannot be written here, and Windows says why.
    Disk(String),
}

/// Brings the clip to `to`. `with` is what `Provider::to_fetch` says goes with the question. It takes a while: never on the window's thread.
pub fn save(address: &str, with: Vec<(&'static str, String)>, to: &Path, progress: impl FnMut(u64, Option<u64>)) -> Result<(), NotSaved> {
    let a = Direccion::de(address).ok().filter(may_be_fetched).ok_or(NotSaved::Lost)?;
    let on_disk = |error: io::Error| NotSaved::Disk(error.to_string());
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(on_disk)?;
    }
    let part = to.with_extension("mp4.part");
    // What is left of another time, or a link that came with the project: what is taken away is the link.
    fs::remove_file(&part).ok();
    let mut file = File::create_new(&part).map_err(on_disk)?;
    // No key goes with it unless the provider's own files ask for it: whoever has the address can open it.
    let headers = with.into_iter().chain([("accept", "*/*".into())]).collect();
    let request = Peticion { a, cabeceras: headers, cuerpo: None, paciencia: PATIENCE, tope: HEAVIEST };
    let brought = red::downloads(&request, SILENCE, &mut file, progress);
    let written = file.sync_all().map_err(on_disk);
    drop(file);
    let whole = match brought {
        Ok((200, _)) => written.and_then(|()| if is_whole(&part) { Ok(()) } else { Err(NotSaved::Lost) }),
        Ok((403 | 404 | 410, _)) => Err(NotSaved::Gone),
        Err(red::Fallo::NoCabe) => Err(NotSaved::Disk(io::Error::from(io::ErrorKind::StorageFull).to_string())),
        _ => Err(NotSaved::Lost),
    };
    let saved = whole.and_then(|()| fs::rename(&part, to).map_err(on_disk));
    if saved.is_err() {
        fs::remove_file(&part).ok();
    }
    saved
}

/// The address comes in an answer. Out on the internet and encrypted, so that it cannot be used to knock on doors at home.
pub(super) fn may_be_fetched(a: &Direccion) -> bool {
    if cfg!(test) { true } else { a.cifrada && !a.es_de_casa() }
}

/// Whether the file is an MP4 from beginning to end: its boxes fill it exactly, and it has a film inside.
pub fn is_whole(path: &Path) -> bool {
    let walk = || -> io::Result<bool> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let (mut at, mut kinds) = (0, vec![]);
        while at < size && kinds.len() < MOST_BOXES {
            let mut head = [0; 16];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut head[..8])?;
            let mut length = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
            let mut shortest = 8;
            if length == 1 {
                file.read_exact(&mut head[8..])?;
                (length, shortest) = (u64::from_be_bytes(head[8..].try_into().expect("bytes")), 16);
            }
            // A length of 0 means "until the end", which would hide that it was cut.
            if length < shortest || length > size - at {
                return Ok(false);
            }
            kinds.push([head[4], head[5], head[6], head[7]]);
            at += length;
        }
        Ok(at == size && [b"ftyp", b"moov", b"mdat"].iter().all(|kind| kinds.contains(kind)))
    };
    walk().unwrap_or(false)
}

#[cfg(test)]
pub mod tests {
    use super::super::manifest::tests::Project;
    use super::*;
    use crate::claves::red::de_mentira::servidor;

    fn a_box(kind: &str, inside: &str) -> String {
        let length = (8 + inside.len()) as u32;
        String::from_utf8(length.to_be_bytes().to_vec()).unwrap() + kind + inside
    }

    /// Whole by its boxes, though there is nothing to see in it.
    pub fn small_clip() -> String {
        a_box("ftyp", "isom") + &a_box("moov", "film") + &a_box("mdat", "pictures")
    }

    #[test]
    fn a_whole_clip_is_saved_under_its_name() {
        let project = Project::new("clip");
        let to = project.0.join("a/shot-001.mp4");
        let (address, _heard) = servidor(vec![(200, small_clip().leak())]);
        let mut last = (0, None);
        assert_eq!(save(&address, vec![], &to, |come, whole| last = (come, whole)), Ok(()));
        assert_eq!(fs::read_to_string(&to).unwrap(), small_clip());
        assert_eq!(last, (small_clip().len() as u64, Some(small_clip().len() as u64)));
    }

    #[test]
    fn what_has_the_name_of_the_half_is_not_written_through() {
        let project = Project::new("through");
        project.put("mine.txt", b"mine");
        // A link of the kind that needs no permission.
        fs::hard_link(project.0.join("mine.txt"), project.0.join("shot-001.mp4.part")).unwrap();
        let (address, _heard) = servidor(vec![(200, small_clip().leak())]);
        assert_eq!(save(&address, vec![], &project.0.join("shot-001.mp4"), |_, _| {}), Ok(()));
        assert_eq!(fs::read(project.0.join("mine.txt")).unwrap(), b"mine");
    }

    #[test]
    fn half_a_clip_or_something_else_leaves_nothing_behind() {
        let project = Project::new("half");
        let to = project.0.join("shot-001.mp4");
        let whole = small_clip();
        let cases: [(u16, &'static str, NotSaved); 5] = [
            (200, whole[..whole.len() - 3].to_string().leak(), NotSaved::Lost),
            (200, "<!doctype html><title>Sign in</title>", NotSaved::Lost),
            (200, "", NotSaved::Lost),
            (404, "", NotSaved::Gone),
            (500, "", NotSaved::Lost),
        ];
        for (status, body, why) in cases {
            let (address, _heard) = servidor(vec![(status, body)]);
            assert_eq!(save(&address, vec![], &to, |_, _| {}), Err(why), "{status} {body}");
            assert_eq!(fs::read_dir(&project.0).unwrap().count(), 0);
        }
    }
}
