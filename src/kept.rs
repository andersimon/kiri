//! The images kiri keeps: those the person sent and those a tool answered with. Each one is a file of its own in
//! `images/`, named by the sum of what it holds, so the saved chat only carries the name and the same image is kept once.
//! All together they have a limit: past it, the ones used longest ago go. It only ever removes files with such a name.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use base64::Engine as _;

/// What one can weigh, the same as an image that is opened.
const EACH: usize = 40 << 20;
/// And what all of them can.
const ALL: u64 = 500 << 20;
const ENDINGS: [&str; 5] = ["png", "jpg", "webp", "gif", "bmp"];

/// And how many one tool can answer with.
pub const AT_ONCE: usize = 12;

/// An image not yet written down.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub name: String,
    bytes: Arc<[u8]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not its bytes: they are thousands.
        f.write_str(&self.name)
    }
}

impl Picture {
    /// `None` if it is not an image of a known kind, or weighs too much. An svg is not kept: it is text.
    pub fn new(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > EACH {
            return None;
        }
        let ending = match image::guess_format(bytes).ok()? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::WebP => "webp",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Bmp => "bmp",
            _ => return None,
        };
        let name = format!("{}.{ending}", crate::enlace::cifrado::sha256_en_hex(bytes));
        Some(Self { name, bytes: bytes.into() })
    }

    /// As the AIs send them.
    pub fn from_base64(text: &str) -> Option<Self> {
        if text.len() > EACH / 3 * 4 + 4 {
            return None;
        }
        Self::new(&base64::engine::general_purpose::STANDARD.decode(text).ok()?)
    }
}

fn folder() -> PathBuf {
    crate::guardado::sitio().join("images")
}

/// Only what `Picture::new` would have named. A saved chat is a file anybody can have changed: its names are not paths.
fn is_ours(name: &str) -> bool {
    name.split_once('.').is_some_and(|(sum, ending)| {
        sum.len() == 64 && sum.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && ENDINGS.contains(&ending)
    })
}

/// Where the one with that name is, if it is a name of ours.
pub fn path(name: &str) -> Option<PathBuf> {
    is_ours(name).then(|| folder().join(name))
}

/// Writes it down. Its name, if it could be.
pub fn keep(picture: &Picture) -> Option<String> {
    keep_in(&folder(), picture, ALL)
}

fn keep_in(folder: &Path, picture: &Picture, all: u64) -> Option<String> {
    let to = folder.join(&picture.name);
    if let Ok(file) = fs::File::options().write(true).open(&to) {
        // Seen again: it is the last one to go.
        file.set_modified(SystemTime::now()).ok();
    } else {
        fs::create_dir_all(folder).ok()?;
        let half = to.with_extension("part");
        fs::write(&half, &picture.bytes).and_then(|()| fs::rename(&half, &to)).ok()?;
        trim(folder, all, &picture.name);
    }
    Some(picture.name.clone())
}

/// Removes the ones used longest ago until the rest fit. Never the one just kept, nor anything that is not ours.
fn trim(folder: &Path, all: u64, just: &str) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut ours: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_ours))
        .filter_map(|entry| {
            // Of the entry itself: a link is not followed.
            let about = entry.metadata().ok().filter(|about| about.is_file())?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    let mut weigh: u64 = ours.iter().map(|(_, weighs, _)| weighs).sum();
    ours.sort();
    for (_, weighs, path) in ours {
        if weigh <= all {
            break;
        }
        if path.file_name().is_some_and(|name| name != just) && fs::remove_file(&path).is_ok() {
            weigh -= weighs;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;

    use super::*;

    fn picture(wide: u32) -> Picture {
        let mut png = vec![];
        image::DynamicImage::new_rgb8(wide, 1).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        Picture::new(&png).unwrap()
    }

    fn age(path: &Path, seconds: u64) {
        let then = SystemTime::now() - Duration::from_secs(seconds);
        fs::File::options().write(true).open(path).unwrap().set_modified(then).unwrap();
    }

    fn throwaway() -> PathBuf {
        std::env::temp_dir().join(format!("kiri-kept-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn only_an_image_is_taken_and_only_a_name_of_ours_is_a_path() {
        assert!(Picture::new(b"bread").is_none() && Picture::from_base64("").is_none());
        let one = picture(3);
        assert!(is_ours(&one.name) && path(&one.name).is_some());
        let name = &one.name;
        let outside = format!(r"..\..\{name}");
        for bad in ["", "a.png", r"C:\x.png", r"\\evil\a.png", outside.as_str(), &name.replace(".png", ".exe"), &name.to_uppercase()] {
            assert!(path(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn past_the_limit_the_ones_used_longest_ago_go_and_nothing_else() {
        let folder = throwaway();
        let all: Vec<Picture> = (1..=4).map(picture).collect();
        let weighs = |some: &[Picture]| some.iter().map(|one| one.bytes.len() as u64).sum::<u64>();
        for (one, seconds) in all.iter().take(3).zip([300, 200, 100]) {
            keep_in(&folder, one, u64::MAX).unwrap();
            age(&folder.join(&one.name), seconds);
        }
        fs::write(folder.join("notes.txt"), vec![0; 10_000]).unwrap();
        // Seeing the oldest again saves it.
        keep_in(&folder, &all[0], u64::MAX).unwrap();
        keep_in(&folder, &all[3], weighs(&all) - 1).unwrap();
        let there = |one: &Picture| folder.join(&one.name).is_file();
        assert_eq!((there(&all[0]), there(&all[1]), there(&all[2]), there(&all[3])), (true, false, true, true));
        assert!(folder.join("notes.txt").is_file());
        // With no room at all, the one just kept still stays.
        let last = picture(5);
        keep_in(&folder, &last, 0).unwrap();
        assert!(there(&last) && !there(&all[0]) && !there(&all[3]) && folder.join("notes.txt").is_file());
        fs::remove_dir_all(folder).unwrap();
    }
}
