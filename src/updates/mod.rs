//! kiri updates itself from its releases on GitHub. What installs a program is only this code, and only what the owner has
//! signed, of a higher version than the one running.
//!
//! - `net.rs`: looking at the latest release and downloading it, https and GitHub's own hosts only.
//! - `signed.rs`: whether a release is one of kiri's (`public.key`). `zip.rs`: the one file taken out of `kiri.zip`.
//! - `replace.rs`: the order in which the program is changed, so that there is always one that opens.
//! - `handover.rs`: checking once more and replacing, the new one saying that it has opened, and going back if not.
//! - Here: what is saved and what is shown. The card and the rest of the screen are in `taller/updates.rs`.
//!
//! Nothing about the person or the computer is sent: GitHub sees which version asks, and from where, as any site does.

pub mod handover;
pub mod net;
pub mod replace;
pub mod signed;
mod zip;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::guardado::si_se_conoce;

/// How often, at most, GitHub is asked by itself.
const EVERY: u64 = 24 * 60 * 60;
/// How long "Later" puts the card away for.
pub const LATER: u64 = 24 * 60 * 60;

/// A variable that only a build for driving the window (`manejo`) listens to: in any other, none of them is read.
pub fn for_tests(name: &str) -> Option<String> {
    #[cfg(feature = "manejo")]
    return std::env::var(name).ok();
    #[cfg(not(feature = "manejo"))]
    {
        let _ = name;
        None
    }
}

/// Where what is downloaded and the notes of a change go: with this computer's own data, not with what Windows may take to
/// others. Scripts and tests have their own.
pub fn folder() -> PathBuf {
    if let Some(data) = std::env::var_os("KIRI_DATOS") {
        return PathBuf::from(data).join("updates");
    }
    if cfg!(any(test, feature = "manejo")) {
        return std::env::temp_dir().join(format!("kiri-updates-{}", std::process::id()));
    }
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    local.join("kiri").join("updates")
}

/// Three numbers. Anything else, such as `1.0.0-beta`, is not a version kiri takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split('.').map(|number| {
            let digits = !number.is_empty() && number.len() <= 6 && number.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| number.parse::<u32>().ok()).flatten()
        });
        let version = Self([numbers.next()??, numbers.next()??, numbers.next()??]);
        numbers.next().is_none().then_some(version)
    }

    pub fn numbers(self) -> [u32; 3] {
        self.0
    }

    pub fn running() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }
}

/// A release that can be installed, as it came from the internet. It is checked again each time it is used.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    /// Of `kiri.zip`, in lowercase hexadecimal.
    pub sha256: String,
    pub size: u64,
    pub signature: String,
    /// Where `kiri.zip` is.
    pub url: String,
    /// The first lines of what is new, as plain text, as they were signed.
    pub notes: String,
}

impl Release {
    /// Whether it is signed with that key and higher than the one running: never the same, never a lower one.
    pub fn is_for(&self, key: Option<&signed::PublicKey>, running: Version) -> bool {
        let higher = Version::parse(&self.version).is_some_and(|version| version > running);
        let signed = |key| {
            signed::is_signed(key, &self.version, &self.sha256, self.size, &self.notes, &self.signature)
        };
        higher && key.is_some_and(signed)
    }
}

/// What the person has chosen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// A card says there is a new one.
    #[default]
    Tell,
    /// Downloaded without asking, and put in place when kiri is closed or nobody is at it.
    Itself,
    /// GitHub is not asked, unless "Look now".
    Never,
}

/// What is saved, with the rest of what kiri remembers. A file from before this has all of it as it starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    #[serde(deserialize_with = "si_se_conoce")]
    pub mode: Mode,
    /// When GitHub last answered, in seconds.
    pub looked: u64,
    #[serde(deserialize_with = "si_se_conoce")]
    pub found: Option<Release>,
    /// "Later": no card until then.
    pub later_until: u64,
    /// A version that did not open: it is not offered again by itself.
    pub failed: String,
    /// "When I close kiri" has been chosen.
    pub at_quit: bool,
}

impl Saved {
    pub fn is_due(&self, now: u64) -> bool {
        // A clock that has been put back does not stop it for good.
        self.mode != Mode::Never && (now >= self.looked.saturating_add(EVERY) || self.looked > now.saturating_add(EVERY))
    }
}

/// How the release found is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Nothing,
    /// Only a line in the rail. `at_close`: it will be put in place when kiri closes.
    Line { at_close: bool },
    Card,
}

/// What is shown of the release found, which is signed and higher. `replaceable`: this copy of kiri can change itself.
/// `asked`: the person has asked to see it. `downloaded`: it is here, ready to be put in place.
pub fn shows(saved: &Saved, replaceable: bool, asked: bool, downloaded: bool, now: u64) -> Shows {
    let Some(release) = &saved.found else { return Shows::Nothing };
    let by_itself = saved.mode == Mode::Itself && replaceable;
    let at_close = downloaded && (saved.at_quit || by_itself);
    match () {
        _ if asked => Shows::Card,
        _ if saved.mode == Mode::Never || saved.failed == release.version => Shows::Nothing,
        _ if at_close => Shows::Line { at_close },
        _ if by_itself || now < saved.later_until => Shows::Line { at_close: false },
        _ => Shows::Card,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_three_numbers_compared_as_numbers() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert!(version("0.5.1") > version("0.5.0"));
        assert_eq!(version("0.5.0"), version("0.5.0"));
        for odd in ["0.5", "0.5.0.1", "v0.5.0", "0.5.0-beta", "0.5.0+1", "", "0..0", " 0.5.0", "0.5.x", "-1.0.0", "1234567.0.0"] {
            assert!(Version::parse(odd).is_none(), "{odd}");
        }
        assert!(Version::parse(env!("CARGO_PKG_VERSION")).is_some());
    }

    /// The version of the program's card for Windows is what an update is checked against (`handover.rs`).
    #[test]
    fn the_card_of_the_program_says_the_same_version() {
        let card = include_str!("../../recursos/kiri.rc");
        let version = env!("CARGO_PKG_VERSION");
        let numbers = version.replace('.', ",");
        for line in [format!("FILEVERSION {numbers},0"), format!("VALUE \"FileVersion\", \"{version}\"")] {
            assert!(card.contains(&line), "recursos/kiri.rc has no {line}");
        }
    }

    #[test]
    fn only_a_signed_release_higher_than_the_one_running_is_for_it() {
        let key = signed::PublicKey::parse(signed::tests::OURS);
        let release = Release {
            version: "0.6.0".into(),
            sha256: signed::tests::SHA.into(),
            size: 35,
            signature: signed::tests::SIGNATURE.into(),
            notes: signed::tests::NOTES.into(),
            ..Release::default()
        };
        let running = |text| Version::parse(text).unwrap();
        assert!(release.is_for(key.as_ref(), running("0.5.0")));
        assert!(!release.is_for(key.as_ref(), running("0.6.0")), "the same one");
        assert!(!release.is_for(key.as_ref(), running("0.7.0")), "a lower one");
        assert!(!release.is_for(None, running("0.5.0")), "with no key");
    }

    #[test]
    fn what_is_shown_follows_what_was_chosen() {
        let release = Release { version: "0.6.0".into(), ..Release::default() };
        let saved = Saved { found: Some(release), ..Saved::default() };
        let at = |saved: &Saved, replaceable, asked, downloaded| shows(saved, replaceable, asked, downloaded, 1_000);
        assert_eq!(at(&Saved::default(), true, true, false), Shows::Nothing);
        assert_eq!(at(&saved, true, false, false), Shows::Card);
        assert_eq!(at(&saved, false, false, false), Shows::Card);
        let later = Saved { later_until: 1_001, ..saved.clone() };
        assert_eq!(at(&later, true, false, false), Shows::Line { at_close: false });
        assert_eq!(at(&later, true, true, false), Shows::Card);
        let at_quit = Saved { at_quit: true, ..saved.clone() };
        assert_eq!(at(&at_quit, true, false, true), Shows::Line { at_close: true });
        // Chosen, but what was downloaded is gone: it is offered again.
        assert_eq!(at(&at_quit, true, false, false), Shows::Card);
        let itself = Saved { mode: Mode::Itself, ..saved.clone() };
        assert_eq!(at(&itself, true, false, false), Shows::Line { at_close: false });
        assert_eq!(at(&itself, true, false, true), Shows::Line { at_close: true });
        // A copy that cannot change itself is told of it.
        assert_eq!(at(&itself, false, false, false), Shows::Card);
        let never = Saved { mode: Mode::Never, ..saved.clone() };
        assert_eq!((at(&never, true, false, false), at(&never, true, true, false)), (Shows::Nothing, Shows::Card));
        let failed = Saved { failed: "0.6.0".into(), ..saved.clone() };
        assert_eq!((at(&failed, true, false, false), at(&failed, true, true, false)), (Shows::Nothing, Shows::Card));
    }

    #[test]
    fn github_is_asked_once_a_day_at_most_and_never_if_so_chosen() {
        let saved = Saved { looked: 1_000_000, ..Saved::default() };
        assert!(!saved.is_due(1_000_000 + EVERY - 1));
        assert!(saved.is_due(1_000_000 + EVERY));
        assert!(Saved::default().is_due(1_000_000));
        assert!(Saved { looked: 9_000_000, ..Saved::default() }.is_due(1_000_000), "a clock put back");
        assert!(!Saved { mode: Mode::Never, ..Saved::default() }.is_due(1_000_000));
    }

    /// Nothing but a build for driving the window may change where kiri looks or which key it trusts: each variable for
    /// that is read through `for_tests`, which reads nothing otherwise.
    #[test]
    fn only_a_build_for_tests_can_change_the_address_or_the_key() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                match entry.path() {
                    path if path.is_dir() => sources(&path, found),
                    path => found.push(path),
                }
            }
        }
        let mut files = vec![];
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut asked = 0;
        // Not the list of words that are not translated (`i18n.rs`), which reads nothing.
        let code = |file: &&std::path::PathBuf| file.extension().is_some_and(|ext| ext == "rs") && !file.ends_with("i18n.rs");
        for file in files.iter().filter(code) {
            for line in std::fs::read_to_string(file).unwrap().lines() {
                // Written in two pieces, so that this line is not one of them.
                if line.contains(concat!("\"KIRI_", "UPDATE_")) {
                    asked += 1;
                    assert!(line.contains("for_tests(\""), "{}: {line}", file.display());
                }
            }
        }
        assert!(asked > 0);
        let here = include_str!("mod.rs").replace("\r\n", "\n");
        assert!(here.contains("    #[cfg(feature = \"manejo\")]\n    return std::env::var(name).ok();"));
        // The address is GitHub's, written in the code. What sends a driven build elsewhere is gated the same way.
        let network = include_str!("../claves/red.rs").replace("\r\n", "\n");
        assert!(network.contains("#[cfg(feature = \"manejo\")]\nfn a_donde("));
        assert_eq!(network.matches("\"KIRI_INTERNET\"").count(), 1);
    }
}
