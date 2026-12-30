//! What is done to clips on this computer, with the ffmpeg the person has. Without it everything else works: what cannot be
//! done is to see a clip's frames here, start a shot where another ended, and put several together.
//!
//! All of this takes a while: never on the window's thread.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::manifest::Trim;
use crate::motor::orden_sin_ventana;

/// Pictures taken out of each clip, to look through it with the mouse.
pub const FRAMES: usize = 12;
const WIDE: u32 = 640;
/// How loud the backing audio is under the clips' own sound.
const BED: f64 = 0.35;

/// What is known of a clip to put it in a film.
#[derive(Debug, Clone, Copy)]
struct Part {
    seconds: f64,
    sound: bool,
    trim: Trim,
}

/// What an audio file is called for ffmpeg, which is told and not left to guess: a list of other files is not taken for one.
pub fn audio_kind(file: &Path) -> Option<&'static str> {
    let kind = file.extension()?.to_str()?.to_lowercase();
    ["wav", "mp3"].into_iter().find(|one| *one == kind)
}

/// What follows the options every command has: the clips, silence, the backing audio if there is one, and how they are put
/// together. None if a clip is cut to nothing.
fn film_arguments(clips: &[PathBuf], parts: &[Part], (width, height): (u32, u32), bed: Option<(&Path, &str)>) -> Option<Vec<OsString>> {
    let mut arguments: Vec<OsString> = vec![];
    let adds = |arguments: &mut Vec<OsString>, words: &[&str]| arguments.extend(words.iter().map(OsString::from));
    for clip in clips {
        adds(&mut arguments, &["-f", "mov", "-protocol_whitelist", "file", "-i"]);
        arguments.push(clip.into());
    }
    let silence = clips.len();
    adds(&mut arguments, &["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
    if let Some((file, kind)) = bed {
        adds(&mut arguments, &["-f", kind, "-protocol_whitelist", "file", "-i"]);
        arguments.push(file.into());
    }
    let mut plan = String::new();
    for (n, Part { seconds, sound, trim }) in parts.iter().enumerate() {
        let (from, to) = (f64::from(trim.start_ms) / 1000., seconds - f64::from(trim.end_ms) / 1000.);
        if to - from < 0.1 {
            return None;
        }
        let cut = if *trim == Trim::default() { String::new() } else { format!(",setpts=PTS-STARTPTS,trim=start={from}:end={to},setpts=PTS-STARTPTS") };
        plan += &format!(
            "[{n}:v]scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=24,format=yuv420p{cut}[v{n}];"
        );
        let heard = if *sound { format!("[{n}:a]") } else { format!("[{silence}:a]") };
        plan += &format!("{heard}aresample=48000,aformat=channel_layouts=stereo,apad,atrim={from}:{to},asetpts=PTS-STARTPTS[a{n}];");
    }
    for n in 0..parts.len() {
        plan += &format!("[v{n}][a{n}]");
    }
    let whole = if bed.is_some() { "own" } else { "a" };
    plan += &format!("concat=n={}:v=1:a=1[v][{whole}]", parts.len());
    if bed.is_some() {
        // It lasts what the film lasts: what goes over is cut, and a shorter one just ends.
        plan += &format!(
            ";[{}:a]aresample=48000,aformat=channel_layouts=stereo,volume={BED}[bed];[own][bed]amix=inputs=2:duration=first:dropout_transition=0:normalize=0[a]",
            silence + 1
        );
    }
    adds(&mut arguments, &["-filter_complex", &plan, "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-crf", "18", "-preset", "medium"]);
    adds(&mut arguments, &["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "mp4"]);
    Some(arguments)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ffmpeg(PathBuf);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// What it said, the last of it.
    Said(String),
    Disk(String),
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        Self::Disk(error.to_string())
    }
}

impl Ffmpeg {
    /// The one in the PATH. Never one in the project's folder, which could be anything.
    pub fn find() -> Option<Self> {
        let folders = std::env::var_os("PATH")?;
        let whole = std::env::split_paths(&folders).filter(|folder| folder.is_absolute());
        whole.map(|folder| folder.join("ffmpeg.exe")).find(|program| program.is_file()).map(Self)
    }

    pub(super) fn command(&self) -> Command {
        let mut command = orden_sin_ventana(&self.0);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]).stdin(Stdio::null());
        command
    }

    /// A clip to read. If it names others inside, nothing from the internet is opened.
    pub(super) fn reads<'a>(command: &'a mut Command, clip: &Path) -> &'a mut Command {
        command.args(["-protocol_whitelist", "file", "-i"]).arg(clip)
    }

    /// One of the studio's, which is an MP4 or nothing. Left to guess, ffmpeg would take a list of other files for a clip, and
    /// open what it names.
    fn reads_mp4<'a>(command: &'a mut Command, clip: &Path) -> &'a mut Command {
        Self::reads(command.args(["-f", "mov"]), clip)
    }

    pub(super) fn run(command: &mut Command) -> Result<(), Trouble> {
        let ended = command.output()?;
        if ended.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&ended.stderr);
        Err(Trouble::Said(said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default().trim().chars().take(300).collect()))
    }

    /// The first picture, some in between and, at the end, the very last one, at full size: the next shot can start from it.
    /// Returns how many there are.
    pub fn frames(&self, clip: &Path, seconds: u32, to: impl Fn(usize) -> PathBuf) -> Result<usize, Trouble> {
        let folder = to(1).parent().map(Path::to_path_buf).ok_or_else(|| Trouble::Disk(String::new()))?;
        fs::create_dir_all(&folder)?;
        // One more than fit, so that the rhythm covers it whole. What goes past is not kept.
        let rhythm = format!("fps={}/{},scale='min({WIDE},iw)':-2", FRAMES - 1, seconds.max(1));
        Self::run(Self::reads_mp4(&mut self.command(), clip).args(["-an", "-vf", &rhythm, "-frames:v", &(FRAMES - 1).to_string()]).arg(folder.join("%02d.png")))?;
        let taken = (1..FRAMES).take_while(|n| to(*n).is_file()).count();
        if taken == 0 {
            return Err(Trouble::Said(String::new()));
        }
        self.last_frame(clip, &to(taken + 1))?;
        Ok(taken + 1)
    }

    /// The very last picture, as it is. It goes through the last second writing each one over the one before.
    pub fn last_frame(&self, clip: &Path, to: &Path) -> Result<(), Trouble> {
        fs::remove_file(to).ok();
        let ended = Self::run(Self::reads_mp4(self.command().args(["-sseof", "-1"]), clip).args(["-an", "-update", "1"]).arg(to));
        ended.and_then(|()| if to.is_file() { Ok(()) } else { Err(Trouble::Said(String::new())) })
    }

    /// One clip after another in a new one, all at the size of the first and with sound even where one has none. Each is cut as
    /// `trims` says, those after it move up, and the backing audio goes under the whole. A clip with no trim said has none.
    pub fn stitch(&self, clips: &[PathBuf], trims: &[Trim], backing: Option<&Path>, to: &Path) -> Result<(), Trouble> {
        let Some(first) = clips.first() else { return Err(Trouble::Said(String::new())) };
        let size = self.size(first)?;
        let mut parts = vec![];
        for (n, clip) in clips.iter().enumerate() {
            let trim = trims.get(n).copied().unwrap_or_default();
            parts.push(Part { seconds: self.seconds(clip)?, sound: self.has_sound(clip), trim });
        }
        let bed = match backing {
            Some(file) => Some((file, audio_kind(file).ok_or_else(|| Trouble::Said(String::new()))?)),
            None => None,
        };
        let arguments = film_arguments(clips, &parts, size, bed).ok_or_else(|| Trouble::Said(String::new()))?;
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = to.with_extension("part");
        fs::remove_file(&part).ok();
        let mut command = self.command();
        command.args(arguments).arg(&part);
        let made = Self::run(&mut command).and_then(|()| Ok(fs::rename(&part, to)?));
        if made.is_err() {
            fs::remove_file(&part).ok();
        }
        made
    }

    /// What ffmpeg says of a file when it is only shown it. ffprobe says it better, but it is not always beside it.
    #[cfg(test)]
    pub(super) fn describe(&self, clip: &Path) -> Result<String, Trouble> {
        self.describes(clip, Self::reads)
    }

    fn describes(&self, clip: &Path, reads: for<'a> fn(&'a mut Command, &Path) -> &'a mut Command) -> Result<String, Trouble> {
        let mut command = orden_sin_ventana(&self.0);
        command.args(["-hide_banner", "-nostdin"]).stdin(Stdio::null());
        // It ends badly because it is not told what to make. What matters is what it says.
        Ok(String::from_utf8_lossy(&reads(&mut command, clip).output()?.stderr).into_owned())
    }

    pub(super) fn has_sound(&self, clip: &Path) -> bool {
        self.describes(clip, Self::reads_mp4).is_ok_and(|said| has_sound(&said))
    }

    pub(super) fn size(&self, clip: &Path) -> Result<(u32, u32), Trouble> {
        size(&self.describes(clip, Self::reads_mp4)?).ok_or_else(|| Trouble::Said(String::new()))
    }

    pub(super) fn seconds(&self, clip: &Path) -> Result<f64, Trouble> {
        seconds(&self.describes(clip, Self::reads_mp4)?).ok_or_else(|| Trouble::Said(String::new()))
    }
}

fn line<'a>(said: &'a str, kind: &str) -> Option<&'a str> {
    said.lines().map(str::trim).find(|line| line.starts_with("Stream #") && line.contains(kind))
}

fn has_sound(said: &str) -> bool {
    line(said, " Audio: ").is_some()
}

/// "1920x1080", between commas, in the line of the picture.
fn size(said: &str) -> Option<(u32, u32)> {
    line(said, " Video: ")?.split([',', ' ']).find_map(|word| {
        let (width, height) = word.split_once('x')?;
        let (width, height): (u32, u32) = (width.parse().ok()?, height.parse().ok()?);
        // An odd number of lines cannot be written.
        (width >= 16 && height >= 16).then_some((width & !1, height & !1))
    })
}

/// "Duration: 00:00:05.04,".
fn seconds(said: &str) -> Option<f64> {
    let clock = said.split_once("Duration: ")?.1.split(',').next()?;
    let mut parts = clock.trim().split(':').map(|part| part.parse::<f64>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    let whole = hours * 3600. + minutes * 60. + seconds;
    (whole > 0.).then_some(whole)
}

#[cfg(test)]
mod tests {
    use super::super::manifest::tests::Project;
    use super::*;

    const SAID: &str = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:00:05.04, start: 0.000000, bitrate: 1 kb/s\n  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(progressive), 1920x1080 [SAR 1:1 DAR 16:9], 24 fps\n  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz, stereo";

    #[test]
    fn what_it_says_of_a_clip_is_understood() {
        assert_eq!((size(SAID), seconds(SAID), has_sound(SAID)), (Some((1920, 1080)), Some(5.04), true));
        let mute = SAID.lines().take(3).collect::<Vec<_>>().join("\n");
        assert!(!has_sound(&mute));
        assert_eq!((size("nothing"), seconds("Duration: N/A, start")), (None, None));
    }

    #[test]
    fn a_film_is_asked_for_with_its_cuts_and_its_audio_under_it() {
        let clips = [PathBuf::from("a.mp4"), PathBuf::from("b.mp4")];
        let part = |trim| Part { seconds: 5., sound: true, trim };
        let parts = [part(Trim { start_ms: 500, end_ms: 1000 }), part(Trim::default())];
        let said = |arguments: Vec<OsString>| arguments.iter().map(|one| one.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
        let with = said(film_arguments(&clips, &parts, (640, 360), Some((Path::new("bed.mp3"), "mp3"))).unwrap());
        for piece in [
            "-f mp3 -protocol_whitelist file -i bed.mp3",
            "trim=start=0.5:end=4,setpts=PTS-STARTPTS[v0]",
            "apad,atrim=0.5:4,asetpts=PTS-STARTPTS[a0]",
            "format=yuv420p[v1]",
            "apad,atrim=0:5,asetpts=PTS-STARTPTS[a1]",
            "concat=n=2:v=1:a=1[v][own];[3:a]",
            "[own][bed]amix=inputs=2:duration=first",
        ] {
            assert!(with.contains(piece), "{piece} in {with}");
        }
        let without = said(film_arguments(&clips, &parts, (640, 360), None).unwrap());
        assert!(without.contains("concat=n=2:v=1:a=1[v][a]") && !without.contains("amix"));
        assert_eq!(film_arguments(&clips[..1], &[part(Trim { start_ms: 5000, end_ms: 0 })], (640, 360), None), None);
        let mut trim = Trim::default();
        trim.moves(true, 60_000, 5);
        trim.moves(false, 500, 5);
        assert_eq!(trim, Trim { start_ms: 4500, end_ms: 0 });
        assert_eq!((audio_kind(Path::new("a.WAV")), audio_kind(Path::new("list.m3u8"))), (Some("wav"), None));
    }

    /// Makes small clips and works on them. Where there is no ffmpeg there is nothing to try.
    #[test]
    fn a_shot_gives_its_frames_and_several_make_a_film() {
        let Some(ffmpeg) = Ffmpeg::find() else { return };
        let project = Project::new("ffmpeg");
        let make = |name: &str, size: &str, sound: bool| {
            let clip = project.0.join(name);
            let mut command = ffmpeg.command();
            // Red at the start and blue at the end, to know which frame is which.
            command.args(["-f", "lavfi", "-i", &format!("color=red:s={size}:d=1:r=24"), "-f", "lavfi", "-i", &format!("color=blue:s={size}:d=1:r=24")]);
            if sound {
                command.args(["-f", "lavfi", "-t", "2", "-i", "sine=440"]).args(["-map", "2:a"]);
            }
            command.args(["-filter_complex", "[0:v][1:v]concat=n=2[v]", "-map", "[v]", "-pix_fmt", "yuv420p"]).arg(&clip);
            Ffmpeg::run(&mut command).unwrap();
            clip
        };
        let one = make("one with 'quotes' ñ.mp4", "320x180", true);
        let other = make("other.mp4", "180x320", false);

        let to = |n: usize| project.0.join(format!("frames/{n:02}.png"));
        assert_eq!(ffmpeg.frames(&one, 2, to), Ok(FRAMES));
        let color = |n: usize| {
            let picture = image::open(to(n)).unwrap().to_rgb8();
            let middle = picture.get_pixel(picture.width() / 2, picture.height() / 2);
            (middle[0] > 200, middle[2] > 200)
        };
        assert_eq!((color(1), color(FRAMES)), ((true, false), (false, true)));

        let film = project.0.join("films/film-001.mp4");
        ffmpeg.stitch(&[one.clone(), other, one.clone()], &[], None, &film).unwrap();
        let said = ffmpeg.describe(&film).unwrap();
        assert_eq!((size(&said), has_sound(&said)), (Some((320, 180)), true));
        assert!((seconds(&said).unwrap() - 6.).abs() < 0.3, "{said}");
        assert!(super::super::clip::is_whole(&film));

        // Cut at both ends, and with an audio under it that is longer than the film.
        let bed = project.0.join("bed.wav");
        Ffmpeg::run(ffmpeg.command().args(["-f", "lavfi", "-t", "9", "-i", "sine=220"]).arg(&bed)).unwrap();
        let cut = project.0.join("films/film-002.mp4");
        let trims = [Trim { start_ms: 500, end_ms: 500 }];
        ffmpeg.stitch(&[one.clone(), one.clone()], &trims, Some(&bed), &cut).unwrap();
        assert!((seconds(&ffmpeg.describe(&cut).unwrap()).unwrap() - 3.).abs() < 0.3);

        // A list that names another file is not opened as one, though ffmpeg would know how.
        let list = format!("ffconcat version 1.0\nfile 'other.mp4'\n");
        project.put("list.mp4", list.as_bytes());
        assert!(ffmpeg.last_frame(&project.0.join("list.mp4"), &project.0.join("list.png")).is_err());

        // Something that is not a clip is said, and leaves nothing behind.
        project.put("bad.mp4", b"not a clip");
        assert!(ffmpeg.frames(&project.0.join("bad.mp4"), 2, |n| project.0.join(format!("bad/{n:02}.png"))).is_err());
        assert!(ffmpeg.stitch(&[project.0.join("bad.mp4")], &[], None, &project.0.join("bad-film.mp4")).is_err());
        assert!(!project.0.join("bad-film.mp4").exists());
    }
}
