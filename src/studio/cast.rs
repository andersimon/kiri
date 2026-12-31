//! The cast: pictures of someone or something that has to look the same in every shot. Each one is a file in
//! `.kiri/studio/cast/` (or Lup's folder, see `manifest::folder`), and is called by the file's name: `mira.png` is `@mira` in a prompt.
//!
//! Another outfit of theirs is another picture, `mira.damaged.png`, which is `@mira:damaged`; `@mira:base` is `mira.base.png` or,
//! without it, `mira.png`. What an outfit is, written out, is beside its picture (`mira.damaged.txt`), and goes into what is
//! sent when the outfit is named.

use std::path::Path;

use super::manifest::{Member, cast_folder, existing, folder};
use super::models::{MOST_CAST, Naming};

const KINDS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
/// What a written outfit can weigh. A prompt has its own limit, far under this.
const HEAVIEST_OUTFIT: u64 = 64 << 10;

/// Those there are, by name. Of two files with the same name, the first.
pub fn all(project: &Path) -> Vec<Member> {
    let files = std::fs::read_dir(cast_folder(project)).into_iter().flatten().flatten();
    let studio = folder(project);
    let mut cast: Vec<Member> = files.filter_map(|file| member(studio, &file.file_name().into_string().ok()?)).collect();
    cast.sort_by(|a, b| (&a.name, &a.picture).cmp(&(&b.name, &b.picture)));
    cast.dedup_by(|a, b| a.name == b.name);
    for one in &mut cast {
        one.outfit = outfit(project, &one.picture);
    }
    cast
}

/// Where the written outfit of that picture is.
pub fn outfit_file(picture: &str) -> String {
    format!("{}.txt", picture.rsplit_once('.').map_or(picture, |(stem, _)| stem))
}

/// Read only if it is inside the studio's folder: the project may be somebody else's.
fn outfit(project: &Path, picture: &str) -> Option<String> {
    let place = existing(project, &outfit_file(picture))?;
    if std::fs::metadata(&place).ok()?.len() > HEAVIEST_OUTFIT {
        return None;
    }
    let text = String::from_utf8_lossy(&std::fs::read(place).ok()?).trim_start_matches('\u{feff}').trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn member(studio: &str, file: &str) -> Option<Member> {
    let (stem, kind) = file.rsplit_once('.')?;
    let part = |part: &str| !part.is_empty() && part.chars().all(in_a_name);
    let name = match stem.split_once('.') {
        None => part(stem).then(|| stem.to_string()),
        Some((who, outfit)) => (part(who) && part(outfit)).then(|| format!("{who}:{outfit}")),
    }?;
    let fits = KINDS.contains(&kind.to_lowercase().as_str());
    fits.then(|| Member { name: name.to_lowercase(), picture: format!("{studio}/cast/{file}"), outfit: None })
}

fn in_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '-' | '_')
}

/// Where a new picture for the cast goes, as the manifest writes it, called after the file it comes from.
pub fn place_for(project: &Path, from: &Path) -> Option<String> {
    let kind = from.extension()?.to_str()?.to_lowercase();
    let name: String = from.file_stem()?.to_str()?.to_lowercase().chars().map(|letter| if in_a_name(letter) { letter } else { '-' }).collect();
    let name = name.trim_matches('-');
    if name.is_empty() || !KINDS.contains(&kind.as_str()) {
        return None;
    }
    let taken = all(project);
    let free = |name: &String| !taken.iter().any(|member| member.name == *name);
    let name = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name}-{n}"))).find(free)?;
    Some(format!("{}/cast/{name}.{kind}", folder(project)))
}

/// Every `@name` in a prompt, and where it is.
fn mentions(prompt: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut found = vec![];
    for (at, _) in prompt.match_indices('@') {
        // "someone@example.com" names nobody.
        let loose = prompt[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric());
        let word = |from: usize| prompt[from..].chars().take_while(|letter| in_a_name(*letter)).collect::<String>();
        let mut name = word(at + 1);
        // "@mira: she runs" names no outfit.
        if !name.is_empty() && prompt[at + 1 + name.len()..].starts_with(':') {
            let outfit = word(at + 2 + name.len());
            if !outfit.is_empty() {
                name = format!("{name}:{outfit}");
            }
        }
        if loose && !name.is_empty() {
            found.push((at..at + 1 + name.len(), name.to_lowercase()));
        }
    }
    found
}

/// Who a prompt names, each once and in the order they come out, and the names that are nobody's.
pub fn named(prompt: &str, cast: &[Member]) -> (Vec<Member>, Vec<String>) {
    let (mut known, mut unknown): (Vec<Member>, Vec<String>) = (vec![], vec![]);
    for (_, name) in mentions(prompt) {
        match find(cast, &name) {
            Some(member) if !known.contains(&member) => known.push(member),
            None if !unknown.contains(&name) => unknown.push(name),
            _ => {}
        }
    }
    (known, unknown)
}

/// Why a picture that is attached would not go with the shot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// The model takes no pictures of the cast.
    NoCast,
    /// One more than a shot can carry.
    TooMany,
    /// No model takes a first frame and the cast at once.
    WithFrame,
    /// An outfit that has no picture yet.
    NoPicture,
}

/// Those of the named whose pictures would not go, each with why. Nothing is ever left out quietly: with one of these the shot
/// is not sent.
pub fn unfit(named: &[Member], takes_cast: bool, has_frame: bool) -> Vec<(String, Unfit)> {
    let why = |n: usize| match () {
        _ if !takes_cast => Some(Unfit::NoCast),
        _ if has_frame => Some(Unfit::WithFrame),
        _ if n >= MOST_CAST => Some(Unfit::TooMany),
        _ => None,
    };
    named.iter().enumerate().filter_map(|(n, member)| Some((member.name.clone(), why(n)?))).collect()
}

/// Whom a name is. The plain one says nothing of what they wear.
fn find(cast: &[Member], name: &str) -> Option<Member> {
    let called = |name: &str| cast.iter().find(|member| member.name == name);
    let other = || match name.split_once(':') {
        None => called(&format!("{name}:base")),
        Some((who, "base")) => called(who),
        Some(_) => None,
    };
    let mut member = called(name).or_else(other)?.clone();
    member.name = name.to_string();
    if !name.contains(':') {
        member.outfit = None;
    }
    Some(member)
}

/// Of the names that are nobody's, the outfits of someone who is in the cast: a picture that was meant to go and is not there.
pub fn lacking<'a>(nobody: &'a [String], cast: &[Member]) -> Vec<&'a String> {
    let someone = |who: &str| cast.iter().any(|member| member.name.split(':').next() == Some(who));
    nobody.iter().filter(|name| name.split_once(':').is_some_and(|(who, _)| someone(who))).collect()
}

/// The words as they are sent: each name in the model's own, and then what each named outfit is.
pub fn sent_words(prompt: &str, named: &[Member], naming: Naming) -> String {
    let mut said = in_its_words(prompt, named, naming);
    for (n, member) in named.iter().enumerate() {
        if let Some(outfit) = &member.outfit {
            said.push_str(&format!("\n{} wears: {outfit}", word(n, naming)));
        }
    }
    said
}

/// How the model calls the picture that goes in that place.
fn word(n: usize, naming: Naming) -> String {
    match naming {
        Naming::Words => format!("Image {}", n + 1),
        Naming::At => format!("@Image{}", n + 1),
        Naming::Joined => format!("Image{}", n + 1),
        Naming::Under => format!("@image_{}", n + 1),
    }
}

/// The prompt with each name in the words the model knows its pictures by.
pub fn in_its_words(prompt: &str, named: &[Member], naming: Naming) -> String {
    let (mut said, mut from) = (String::with_capacity(prompt.len()), 0);
    for (place, name) in mentions(prompt) {
        let Some(n) = named.iter().position(|member| member.name == name) else { continue };
        said.push_str(&prompt[from..place.start]);
        said.push_str(&word(n, naming));
        from = place.end;
    }
    said.push_str(&prompt[from..]);
    said
}

#[cfg(test)]
mod tests {
    use super::super::manifest::tests::Project;
    use super::*;

    fn names(members: &[Member]) -> Vec<&str> {
        members.iter().map(|member| member.name.as_str()).collect()
    }

    #[test]
    fn the_cast_is_the_pictures_in_its_folder() {
        let project = Project::new("cast");
        for file in ["Mira.png", "red-fox.JPG", "notes.txt", "with space.png", ".png", "niño.webp"] {
            project.put(&format!(".kiri/studio/cast/{file}"), b"x");
        }
        assert_eq!(names(&all(&project.0)), ["mira", "niño", "red-fox"]);
        assert!(all(&project.0.join("nothing")).is_empty());
    }

    #[test]
    fn a_prompt_names_them_and_the_model_hears_its_own_words() {
        let cast: Vec<Member> = ["mira.png", "fox.png"].iter().filter_map(|file| member(".kiri/studio", file)).collect();
        let prompt = "@fox runs to @Mira, and @mira laughs. Write to ana@example.com, @nobody.";
        let (known, unknown) = named(prompt, &cast);
        assert_eq!((names(&known), unknown), (vec!["fox", "mira"], vec!["nobody".to_string()]));
        assert_eq!(in_its_words(prompt, &known, Naming::Words), "Image 1 runs to Image 2, and Image 2 laughs. Write to ana@example.com, @nobody.");
        assert_eq!(in_its_words("@mira", &known[1..], Naming::At), "@Image1");
        assert_eq!(in_its_words("ñ @fox ñ", &known, Naming::Words), "ñ Image 1 ñ");
    }

    #[test]
    fn an_outfit_goes_with_its_picture_and_its_words_and_the_plain_name_as_before() {
        let project = Project::new("outfits");
        for (file, inside) in [("hero.png", "x"), ("hero.txt", "a blue coat"), ("hero.damaged.png", "x"), ("hero.damaged.txt", " the coat torn \n")] {
            project.put(&format!(".kiri/studio/cast/{file}"), inside.as_bytes());
        }
        let cast = all(&project.0);
        let (known, unknown) = named("@hero:damaged waits for @hero: and @hero:wet", &cast);
        assert_eq!((names(&known), &unknown), (vec!["hero:damaged", "hero"], &vec!["hero:wet".to_string()]));
        assert!(known[0].picture.ends_with("hero.damaged.png") && known[1].picture.ends_with("hero.png"));
        assert_eq!(sent_words("@hero:damaged waits for @hero", &known, Naming::Words), "Image 1 waits for Image 2\nImage 1 wears: the coat torn");
        assert_eq!(sent_words("@hero:base", &named("@hero:base", &cast).0, Naming::At), "@Image1\n@Image1 wears: a blue coat");
        assert_eq!(lacking(&unknown, &cast), ["hero:wet"]);
    }

    #[test]
    fn what_does_not_fit_is_named_and_nothing_is_left_out() {
        let cast: Vec<Member> = (0..11).filter_map(|n| member(".kiri/studio", &format!("m{n}.png"))).collect();
        let prompt: String = cast.iter().map(|one| format!("@{} ", one.name)).collect();
        let named = named(&prompt, &cast).0;
        assert_eq!(named.len(), 11);
        assert_eq!(unfit(&named, true, false), [("m9".to_string(), Unfit::TooMany), ("m10".to_string(), Unfit::TooMany)]);
        assert_eq!(unfit(&named[..2], false, false), [("m0".to_string(), Unfit::NoCast), ("m1".to_string(), Unfit::NoCast)]);
        assert_eq!(unfit(&named[..1], true, true), [("m0".to_string(), Unfit::WithFrame)]);
        assert!(unfit(&named[..9], true, false).is_empty() && unfit(&[], false, true).is_empty());
    }

    #[test]
    fn a_new_one_is_called_after_its_file_and_writes_over_nobody() {
        let project = Project::new("newcast");
        let place = |from: &str| place_for(&project.0, Path::new(from));
        assert_eq!(place("C:/x/My Dog (1).PNG").as_deref(), Some(".kiri/studio/cast/my-dog--1.png"));
        project.put(".kiri/studio/cast/mira.png", b"x");
        assert_eq!(place("mira.jpg").as_deref(), Some(".kiri/studio/cast/mira-2.jpg"));
        assert_eq!((place("mira.exe"), place("???.png")), (None, None));
    }
}
