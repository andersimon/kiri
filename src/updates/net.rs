//! Looking at kiri's latest release and downloading it. What comes is from the internet: none of it is trusted until its
//! signature has been checked (`signed.rs`).
//!
//! Only https, and only GitHub's own hosts: the latest release is asked of its API, which is not followed anywhere else,
//! and a download may be sent on only to `github.com` or `*.githubusercontent.com`. Everything has a top on its size. The
//! request says which version of kiri asks, and nothing else.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;

use super::signed::{self, PublicKey};
use super::{Release, Version};
use crate::brand;
use crate::claves::direccion::Direccion;
use crate::claves::red::{self, Fallo, Peticion};

/// How many times a download may be sent on.
const HOPS: usize = 5;
const MOST_ANSWER: usize = 1 << 20;
const MOST_SIGNATURE: usize = 4 << 10;
/// Waiting for an answer, and for the whole of a download.
const PATIENCE: Duration = Duration::from_secs(30);
const WHOLE: Duration = Duration::from_secs(30 * 60);
/// A download that goes this long without a byte has stopped.
const SILENCE: Duration = Duration::from_secs(60);
/// What of the notes of a release is shown.
const LINES: usize = 4;
const LINE: usize = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No network, or GitHub did not answer as it should.
    Unreachable,
    /// What came is not what was signed.
    Mismatch,
    /// It could not be written on this computer.
    Disk,
}

/// What there is in the latest release.
#[derive(Debug, Clone, PartialEq)]
pub enum Looked {
    /// Nothing higher than what is running.
    Nothing,
    /// A higher one, of that version, that is not signed as kiri's are: it is left alone.
    Unsigned(String),
    Found(Release),
}

fn latest() -> String {
    let repository = brand::REPOSITORY.trim_start_matches("https://github.com/");
    format!("https://api.github.com/repos/{repository}/releases/latest")
}

/// Where a person downloads it, for a copy of kiri that cannot change itself.
pub fn page() -> String {
    format!("{}/releases/latest", brand::REPOSITORY)
}

fn headers(accept: &str) -> Vec<(&'static str, String)> {
    vec![("User-Agent", format!("kiri/{}", env!("CARGO_PKG_VERSION"))), ("Accept", accept.into())]
}

/// An address a download may be asked of.
fn allowed(url: &str) -> Option<Direccion> {
    let address = Direccion::de(url).ok()?;
    let host = &address.servidor;
    let plain = host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'));
    let githubs = host == "github.com" || host.ends_with(".githubusercontent.com");
    (address.cifrada && address.puerto == 443 && plain && githubs).then_some(address)
}

/// Asks, going where it is sent, as long as that is allowed.
fn follows(url: &str, mut ask: impl FnMut(&Direccion) -> Result<(u16, Option<String>), Fallo>) -> Result<(), Problem> {
    let mut at = allowed(url).ok_or(Problem::Unreachable)?;
    for _ in 0..=HOPS {
        let (status, moved) = ask(&at).map_err(|why| match why {
            // More than was said it would be.
            Fallo::Enorme => Problem::Mismatch,
            _ => Problem::Unreachable,
        })?;
        match status {
            200 => return Ok(()),
            301 | 302 | 303 | 307 | 308 => at = moved.as_deref().and_then(allowed).ok_or(Problem::Unreachable)?,
            _ => return Err(Problem::Unreachable),
        }
    }
    Err(Problem::Unreachable)
}

fn fetches(url: &str, most: usize, patience: Duration, progress: impl Fn(u64)) -> Result<Vec<u8>, Problem> {
    let mut bytes = vec![];
    follows(url, |at| {
        bytes.clear();
        let cabeceras = headers("application/octet-stream");
        let request = Peticion { a: at.clone(), cabeceras, cuerpo: None, paciencia: patience, tope: most };
        red::downloads_or_moved(&request, SILENCE, &mut bytes, |come, _| progress(come))
    })?;
    Ok(bytes)
}

/// What is new, as plain text: no markup, no addresses, nothing that turns the letters around, and short.
pub fn notes(body: &str) -> String {
    let mut kept: Vec<String> = vec![];
    let mut fenced = false;
    for line in body.lines().map(str::trim) {
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if line.contains("Full Changelog") || kept.len() == LINES {
            break;
        }
        let plain = plain(line);
        if !fenced && plain.chars().any(char::is_alphanumeric) {
            kept.push(match plain.char_indices().nth(LINE) {
                Some((cut, _)) => format!("{}…", plain[..cut].trim_end()),
                None => plain,
            });
        }
    }
    kept.join("\n")
}

fn plain(line: &str) -> String {
    let unseen = |letter: char| {
        letter.is_control() || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let mut text: String = line.chars().map(|letter| if letter == '\t' { ' ' } else { letter }).filter(|l| !unseen(*l)).collect();
    text = text.trim_start_matches(['#', '>', ' ']).to_string();
    let bullet = ["- ", "* ", "+ "].iter().find_map(|mark| text.strip_prefix(mark));
    if let Some(rest) = bullet {
        text = format!("• {rest}");
    }
    // A link says only its words; a picture, nothing.
    while let Some(middle) = text.find("](") {
        let (Some(open), Some(length)) = (text[..middle].rfind('['), text[middle + 2..].find(')')) else { break };
        let words = text[open + 1..middle].to_string();
        let (from, words) = match text[..open].ends_with('!') {
            true => (open - 1, String::new()),
            false => (open, words),
        };
        text.replace_range(from..middle + 3 + length, &words);
    }
    // Who and where, as GitHub writes it after each change.
    if let Some(by) = text.find(" by @") {
        text.truncate(by);
    }
    let mut inside = false;
    let without_tags: String = text
        .chars()
        .filter(|&letter| match letter {
            '<' => std::mem::replace(&mut inside, true) && false,
            '>' => std::mem::replace(&mut inside, false) && false,
            '*' | '`' => false,
            _ => !inside,
        })
        .collect();
    let words = without_tags.split_whitespace().filter(|word| !word.contains("://") && !word.starts_with("www."));
    words.collect::<Vec<_>>().join(" ")
}

#[derive(Debug, PartialEq)]
enum Listed {
    Nothing,
    Unsigned(String),
    /// With where the signature and the zip are.
    Offered { version: String, notes: String, signature: String, zip: String },
}

/// The answer of GitHub's API. Drafts, early versions and odd ones say nothing.
fn reads(answer: &Value, running: Version) -> Listed {
    if answer["draft"] != Value::Bool(false) || answer["prerelease"] != Value::Bool(false) {
        return Listed::Nothing;
    }
    let tag = answer["tag_name"].as_str().unwrap_or_default();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if !Version::parse(version).is_some_and(|theirs| theirs > running) {
        return Listed::Nothing;
    }
    let asset = |name: &str| {
        let found = answer["assets"].as_array()?.iter().find(|asset| asset["name"] == name)?;
        let url = found["browser_download_url"].as_str()?;
        allowed(url).map(|_| url.to_string())
    };
    match (asset("update.json"), asset("kiri.zip")) {
        (Some(signature), Some(zip)) => {
            let notes = notes(answer["body"].as_str().unwrap_or_default());
            Listed::Offered { version: version.into(), notes, signature, zip }
        }
        _ => Listed::Unsigned(version.into()),
    }
}

/// `update.json`, if it is kiri's signature of that version.
fn signed_release(file: &[u8], version: &str, key: Option<&PublicKey>) -> Option<Release> {
    let said: Value = serde_json::from_slice(file).ok()?;
    let (sha, size, signature) = (said["sha256"].as_str()?, said["size"].as_u64()?, said["signature"].as_str()?);
    let signed = said["version"] == version && signed::is_signed(key?, version, sha, size, signature);
    signed.then(|| Release {
        version: version.into(),
        sha256: sha.into(),
        size,
        signature: signature.into(),
        ..Release::default()
    })
}

/// Asks GitHub what there is. It takes as long as the network does: never on the window's thread.
pub fn looks(key: Option<&PublicKey>, running: Version) -> Result<Looked, Problem> {
    let address = Direccion::de(&latest()).map_err(|_| Problem::Unreachable)?;
    let cabeceras = headers("application/vnd.github+json");
    let request = Peticion { a: address, cabeceras, cuerpo: None, paciencia: PATIENCE, tope: MOST_ANSWER };
    let answer = red::pide(&request).map_err(|_| Problem::Unreachable)?;
    match answer.estado {
        200 => {}
        // No release yet.
        404 => return Ok(Looked::Nothing),
        _ => return Err(Problem::Unreachable),
    }
    Ok(match reads(&answer.json(), running) {
        Listed::Nothing => Looked::Nothing,
        Listed::Unsigned(version) => Looked::Unsigned(version),
        Listed::Offered { version, notes, signature, zip } => {
            let file = match fetches(&signature, MOST_SIGNATURE, PATIENCE, |_| {}) {
                Ok(file) => file,
                Err(Problem::Mismatch) => return Ok(Looked::Unsigned(version)),
                Err(problem) => return Err(problem),
            };
            match signed_release(&file, &version, key) {
                Some(release) => Looked::Found(Release { url: zip, notes, ..release }),
                None => Looked::Unsigned(version),
            }
        }
    })
}

/// Where the zip of that version is kept once downloaded.
pub fn zip_of(folder: &Path, version: &str) -> PathBuf {
    folder.join(format!("kiri-{version}.zip"))
}

/// What was downloaded before, of any version, and what was left half.
pub fn forgets_downloads(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else { return };
    for file in files.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.starts_with("kiri-") && (name.ends_with(".zip") || name.ends_with(".part")) {
            std::fs::remove_file(file.path()).ok();
        }
    }
}

/// Whole and on the disk before it has its name.
fn keeps(folder: &Path, version: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write as _;
    std::fs::create_dir_all(folder)?;
    forgets_downloads(folder);
    let kept = zip_of(folder, version);
    let part = kept.with_extension("part");
    let mut file = std::fs::File::create(&part)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&part, &kept)?;
    Ok(kept)
}

/// Brings `kiri.zip`, saying in `come` how much has arrived. Nothing is written unless it is all there and is what was
/// signed.
pub fn downloads(release: &Release, folder: &Path, come: &AtomicU64) -> Result<PathBuf, Problem> {
    Version::parse(&release.version).ok_or(Problem::Mismatch)?;
    if release.size == 0 || release.size > signed::MOST_ZIP {
        return Err(Problem::Mismatch);
    }
    let most = usize::try_from(release.size).map_err(|_| Problem::Mismatch)?;
    let bytes = fetches(&release.url, most, WHOLE, |arrived| come.store(arrived, Ordering::Relaxed))?;
    if !signed::are_those(&bytes, &release.sha256, release.size) {
        return Err(Problem::Mismatch);
    }
    keeps(folder, &release.version, &bytes).map_err(|_| Problem::Disk)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_download_is_asked_only_of_githubs_hosts_and_encrypted() {
        for good in [
            "https://github.com/andersimon/kiri/releases/download/v0.6.0/kiri.zip",
            "https://objects.githubusercontent.com/a/b?sig=%2F&sp=r",
            "https://release-assets.githubusercontent.com/x",
        ] {
            assert!(allowed(good).is_some(), "{good}");
        }
        for bad in [
            "http://github.com/a",
            "https://github.com:8443/a",
            "https://github.com.evil.example/a",
            "https://evilgithubusercontent.com/a",
            "https://githubusercontent.com.evil.example/a",
            "https://evil.example%2F.githubusercontent.com/a",
            "https://github.com@evil.example/a",
            "https://api.github.com/a",
            "https://127.0.0.1/a",
            "file:///C:/a",
            "github.com/a",
            "",
        ] {
            assert!(allowed(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn it_goes_where_it_is_sent_only_if_that_is_allowed_and_not_for_ever() {
        let first = "https://github.com/andersimon/kiri/releases/download/v0.6.0/kiri.zip";
        let through = |answers: &[(u16, Option<&str>)]| {
            let mut asked = vec![];
            let done = follows(first, |at| {
                let (status, moved) = answers[asked.len().min(answers.len() - 1)];
                asked.push(at.servidor.clone());
                Ok((status, moved.map(Into::into)))
            });
            (done, asked)
        };
        let cdn = "https://release-assets.githubusercontent.com/x";
        let (done, asked) = through(&[(302, Some(cdn)), (200, None)]);
        assert_eq!((done, asked), (Ok(()), vec!["github.com".to_string(), "release-assets.githubusercontent.com".into()]));
        for elsewhere in ["http://release-assets.githubusercontent.com/x", "https://evil.example/kiri.zip", "/relative"] {
            let (done, asked) = through(&[(302, Some(elsewhere)), (200, None)]);
            assert_eq!((done, asked.len()), (Err(Problem::Unreachable), 1), "{elsewhere}");
        }
        assert_eq!(through(&[(302, None)]).0, Err(Problem::Unreachable));
        assert_eq!(through(&[(404, None)]).0, Err(Problem::Unreachable));
        let (done, asked) = through(&[(302, Some(cdn))]);
        assert_eq!((done, asked.len()), (Err(Problem::Unreachable), HOPS + 1));
        assert_eq!(follows("https://evil.example/kiri.zip", |_| panic!("asked")), Err(Problem::Unreachable));
        assert_eq!(follows(first, |_| Err(Fallo::Enorme)), Err(Problem::Mismatch));
    }

    #[test]
    fn a_draft_an_early_version_an_odd_one_or_no_higher_one_says_nothing() {
        let running = Version::parse("0.5.0").unwrap();
        let release = |tag: &str, draft: bool, early: bool| {
            let url = |name| json!({"name": name, "browser_download_url": format!("https://github.com/a/b/{name}")});
            json!({"tag_name": tag, "draft": draft, "prerelease": early, "body": "New", "assets": [url("kiri.zip"), url("update.json")]})
        };
        assert!(matches!(reads(&release("v0.6.0", false, false), running), Listed::Offered { version, .. } if version == "0.6.0"));
        assert!(matches!(reads(&release("0.6.0", false, false), running), Listed::Offered { .. }));
        for silent in [
            release("v0.6.0", true, false),
            release("v0.6.0", false, true),
            release("v0.6.0-beta", false, false),
            release("nightly", false, false),
            release("v0.5.0", false, false),
            release("v0.4.9", false, false),
            json!({"message": "Not Found"}),
            json!({"tag_name": "v9.0.0"}),
            Value::Null,
        ] {
            assert_eq!(reads(&silent, running), Listed::Nothing, "{silent}");
        }
        // Without its signature, or with a file somewhere else, it is not offered.
        for assets in [
            json!([{"name": "kiri.zip", "browser_download_url": "https://github.com/a"}]),
            json!([{"name": "kiri.zip", "browser_download_url": "http://evil.example/a"},
                   {"name": "update.json", "browser_download_url": "https://github.com/b"}]),
        ] {
            let mut answer = release("v0.6.0", false, false);
            answer["assets"] = assets;
            assert_eq!(reads(&answer, running), Listed::Unsigned("0.6.0".into()));
        }
    }

    #[test]
    fn the_signature_file_counts_only_for_its_own_version_and_key() {
        let key = PublicKey::parse(signed::tests::OURS);
        let file = |version: &str, size: u64| {
            json!({"version": version, "sha256": signed::tests::SHA, "size": size, "signature": signed::tests::SIGNATURE})
                .to_string()
                .into_bytes()
        };
        assert_eq!(signed_release(&file("0.6.0", 35), "0.6.0", key.as_ref()).unwrap().size, 35);
        // The file of 0.6.0 on a release that calls itself 0.7.0.
        assert!(signed_release(&file("0.6.0", 35), "0.7.0", key.as_ref()).is_none());
        assert!(signed_release(&file("0.7.0", 35), "0.7.0", key.as_ref()).is_none());
        assert!(signed_release(&file("0.6.0", 36), "0.6.0", key.as_ref()).is_none());
        assert!(signed_release(&file("0.6.0", 35), "0.6.0", None).is_none());
        assert!(signed_release(b"<html>", "0.6.0", key.as_ref()).is_none());
    }

    #[test]
    fn the_notes_are_plain_short_text_with_no_addresses() {
        let body = "## What's new\n\n- **Faster** [start](https://evil.example/x) <b>now</b>\n* See https://evil.example or www.evil.example\n![a picture](https://evil.example/p.png)\n```\nrm -rf\n```\n- a\u{202e}b by @someone in https://github.com/a/b/pull/1\n- five\n- six\n";
        assert_eq!(notes(body), "What's new\n• Faster start now\n• See or\n• ab");
        assert_eq!(notes("**Full Changelog**: https://github.com/a/b"), "");
        let long = notes(&"word ".repeat(100));
        assert!(long.chars().count() <= LINE + 1 && long.ends_with('…'));
        assert!(notes(&"line\n".repeat(50)).lines().count() == LINES);
        assert_eq!(notes("](x) [a](b"), "](x) [a](b");
    }

    #[test]
    fn it_says_only_which_version_of_kiri_asks() {
        let (server, asked) = red::de_mentira::servidor(vec![(200, "{}")]);
        let request = Peticion {
            a: Direccion::de(&server).unwrap(),
            cabeceras: headers("application/vnd.github+json"),
            cuerpo: None,
            paciencia: Duration::from_secs(5),
            tope: 100,
        };
        red::pide(&request).unwrap();
        let said = asked.recv().unwrap();
        let agents: Vec<&str> = said.lines().filter(|line| line.to_ascii_lowercase().starts_with("user-agent")).collect();
        assert_eq!(agents, [format!("User-Agent: kiri/{}", env!("CARGO_PKG_VERSION"))], "{said}");
        assert_eq!(latest(), "https://api.github.com/repos/andersimon/kiri/releases/latest");
    }
}
