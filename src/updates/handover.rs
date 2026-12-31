//! The change itself, and what the old kiri and the new one say to each other. The order of the files is in `replace.rs`.
//!
//! "Restart now": the running kiri checks the download again and puts the new one in place, starts itself (now
//! `kiri-previous.exe`) as a watcher, and quits. The watcher waits until it has gone, opens the new one and waits 30 s at
//! most for it to say that its window has opened and its settings were read. If it does not, or it dies, the watcher puts
//! the old one back, opens it, and leaves a note for it to tell the person.
//!
//! At a quit ("When I close kiri") it is the same, but the new one is only asked to prove that it can open: its window is
//! never seen and it closes by itself.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read as _};
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Context, IntoElement, Render, Window, WindowOptions, div};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::replace::{self, Beside, Windows};
use super::signed::{self, PublicKey};
use super::{Release, Version, folder, for_tests, net, zip};
use crate::guardado::{self, Memoria};
use crate::sistema;

/// How long the new one has to say that it has opened.
const WAITS: Duration = Duration::from_secs(30);
/// How long after its window opens it says so: what hangs or dies as it starts does it before that.
pub const SETTLED: Duration = Duration::from_millis(1500);
/// The most the program may be once out of the zip.
const MOST_PROGRAM: u64 = 400 << 20;
/// What the program is called: any other name is never changed.
const PROGRAM: &str = "kiri.exe";

const FINISHES: &str = "--finishes-update";
const PROVES: &str = "--proves-update";
const UPDATED: &str = "--updated";
const REOPENS: &str = "--reopens";
/// The word for a change at a quit, where nothing is shown.
const UNSEEN: &str = "unseen";

/// How kiri was when it closed to change, which is how it comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// In front of the person.
    Front,
    /// In sight, but not the window they were at.
    Behind,
    Minimised,
    /// In the notification area.
    Tray,
}

impl How {
    const WORDS: [(How, &str); 4] =
        [(How::Front, "front"), (How::Behind, "behind"), (How::Minimised, "minimised"), (How::Tray, "tray")];

    fn word(self) -> &'static str {
        Self::WORDS.iter().find(|(how, _)| *how == self).map_or("front", |(_, word)| word)
    }

    fn of(word: &str) -> Option<Self> {
        Self::WORDS.iter().find(|(_, its)| *its == word).map(|(how, _)| *how)
    }
}

/// What this kiri was opened for.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    Usual,
    /// To open the new one and go back if it does not open. Without `how`, it is only asked to prove that it can.
    Watches { pid: u32, version: String, how: Option<How> },
    Proves { ready: PathBuf },
    Updated { how: How, ready: PathBuf },
    /// The one from before, back.
    Reopens { how: How },
}

pub fn start() -> Start {
    start_of(std::env::args_os().skip(1).collect())
}

fn start_of(args: Vec<OsString>) -> Start {
    let word = |at: usize| args.get(at).and_then(|arg| arg.to_str()).unwrap_or_default();
    let path = |at: usize| args.get(at).map(PathBuf::from);
    let start = match word(0) {
        FINISHES => word(1).parse().ok().map(|pid| Start::Watches { pid, how: How::of(word(2)), version: word(3).into() }),
        PROVES => path(1).map(|ready| Start::Proves { ready }),
        UPDATED => How::of(word(1)).zip(path(2)).map(|(how, ready)| Start::Updated { how, ready }),
        REOPENS => How::of(word(1)).map(|how| Start::Reopens { how }),
        _ => None,
    };
    start.unwrap_or(Start::Usual)
}

/// Whether a file can be made in that folder.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!("kiri-write-{}.tmp", uuid::Uuid::new_v4()));
    let made = fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    if made {
        fs::remove_file(&probe).ok();
    }
    made
}

fn may_change(program: &Path, never: bool) -> bool {
    !never
        && program.file_name().is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM))
        && program.parent().is_some_and(writable)
}

/// The program that is running, if it may change itself. Not one with the studio, which is not given out; nor one with
/// another name; nor one in a folder that cannot be written; nor a build for development. A build for driving the window
/// only with a key of its own.
pub fn where_it_can() -> Option<PathBuf> {
    let driven = cfg!(feature = "manejo");
    let without_a_key = driven && for_tests("KIRI_UPDATE_KEY").is_none();
    let for_development = cfg!(debug_assertions) && !driven;
    let program = std::env::current_exe().ok()?;
    may_change(&program, cfg!(feature = "studio") || without_a_key || for_development).then_some(program)
}

/// The three numbers on the card Windows keeps of a program.
fn file_version(program: &Path) -> Option<[u32; 3]> {
    let wide: Vec<u16> = program.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends in zero. The block is as long as Windows says it needs, and what `VerQueryValueW` points to is
    // inside it and is only read while it lives, after checking that it measures what it is read as.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut block = vec![0_u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let (mut fixed, mut length) = (std::ptr::null_mut(), 0_u32);
        let root: [u16; 2] = [u16::from(b'\\'), 0];
        let found = VerQueryValueW(block.as_ptr().cast(), root.as_ptr(), &raw mut fixed, &raw mut length);
        if found == 0 || (length as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let card: VS_FIXEDFILEINFO = std::ptr::read_unaligned(fixed.cast());
        Some([card.dwFileVersionMS >> 16, card.dwFileVersionMS & 0xFFFF, card.dwFileVersionLS >> 16])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// What is there is not what was signed, or not a higher version.
    Mismatch,
    /// This computer would not let it be written or renamed.
    Disk,
}

/// Checks the download once more and puts its program in place of `program`. The bytes checked are the ones unpacked: the
/// file is read once. If anything fails, `program` is as it was.
pub fn apply(
    program: &Path,
    release: &Release,
    zip: &Path,
    key: Option<&PublicKey>,
    running: Version,
) -> Result<Beside, Refused> {
    if !release.is_for(key, running) {
        return Err(Refused::Mismatch);
    }
    let version = Version::parse(&release.version).ok_or(Refused::Mismatch)?;
    let mut bytes = vec![];
    let file = fs::File::open(zip).map_err(|_| Refused::Disk)?;
    file.take(release.size + 1).read_to_end(&mut bytes).map_err(|_| Refused::Disk)?;
    if !signed::are_those(&bytes, &release.sha256, release.size) {
        return Err(Refused::Mismatch);
    }
    let entry = format!("kiri-{}/{PROGRAM}", release.version);
    let new = zip::takes(&bytes, &entry, MOST_PROGRAM).map_err(|_| Refused::Mismatch)?;
    if !new.starts_with(b"MZ") {
        return Err(Refused::Mismatch);
    }
    let beside = Beside::of(program).ok_or(Refused::Disk)?;
    replace::stages(&Windows, &beside, &new).map_err(|_| Refused::Disk)?;
    // What the program says of itself is the version that was signed, or it is some other program.
    if file_version(&beside.next()) != Some(version.numbers()) {
        fs::remove_file(beside.next()).ok();
        return Err(Refused::Mismatch);
    }
    replace::puts_in_place(&Windows, &beside).map_err(|_| {
        fs::remove_file(beside.next()).ok();
        Refused::Disk
    })?;
    Ok(beside)
}

/// What is left for the next kiri that opens to tell the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The new one did not open, and the old one is back.
    WentBack(String),
    /// It could not be put in place as kiri closed.
    NotInstalled(String),
}

const NOTE: &str = "note";

fn leaves_note(note: &Note) {
    let (what, version) = match note {
        Note::WentBack(version) => ("went-back", version),
        Note::NotInstalled(version) => ("not-installed", version),
    };
    fs::create_dir_all(folder()).ok();
    fs::write(folder().join(NOTE), format!("{what} {version}")).ok();
}

/// The note, once.
pub fn takes_note() -> Option<Note> {
    let path = folder().join(NOTE);
    let said = fs::read_to_string(&path).ok()?;
    fs::remove_file(path).ok();
    let (what, version) = said.trim().split_once(' ')?;
    Version::parse(version)?;
    match what {
        "went-back" => Some(Note::WentBack(version.into())),
        "not-installed" => Some(Note::NotInstalled(version.into())),
        _ => None,
    }
}

/// Another kiri, with this one's memory and no window of a console. A driven run hands its own pipes on.
fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    if !cfg!(feature = "manejo") {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    }
    command
}

/// Lets that process put its window in front, if this one could.
fn may_come_in_front(child: &Child) {
    // SAFETY: it only says which process.
    unsafe { AllowSetForegroundWindow(child.id()) };
}

/// Starts the watcher: the program from before, which outlives this one.
pub fn starts_watcher(beside: &Beside, version: &str, how: Option<How>) -> io::Result<()> {
    let pid = std::process::id().to_string();
    let how_word = how.map_or(UNSEEN, How::word);
    let watcher = command(&beside.previous()).args([FINISHES, &pid, how_word, version]).spawn()?;
    if how == Some(How::Front) {
        may_come_in_front(&watcher);
    }
    Ok(())
}

/// Puts the old one back, and says so. An antivirus, or the new one still going, may hold a file a moment.
pub fn goes_back(beside: &Beside, version: &str) {
    for _ in 0..40 {
        if replace::puts_back(&Windows, beside).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    leaves_note(&Note::WentBack(version.into()));
}

fn waits_for_the_end_of(pid: u32, at_most: Duration) {
    // SAFETY: the handle is closed here; a process that has already gone cannot be opened, and there is nothing to wait for.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, at_most.as_millis() as u32);
            CloseHandle(process);
        }
    }
}

/// Whether the new one has said that it opened, within that time. If not, it is ended.
fn says_it_opened(child: &mut Child, ready: &Path, within: Duration) -> bool {
    let started = Instant::now();
    loop {
        if ready.exists() {
            return true;
        }
        if !matches!(child.try_wait(), Ok(None)) {
            // It may have said it and gone, as one that only proves it can open does.
            return ready.exists();
        }
        if started.elapsed() > within {
            child.kill().ok();
            child.wait().ok();
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The new one says that it has opened.
pub fn says_ready(ready: &Path) {
    fs::write(ready, env!("CARGO_PKG_VERSION")).ok();
}

/// What the watcher does, from the start to the end of it.
pub fn watches(pid: u32, version: &str, how: Option<How>) {
    waits_for_the_end_of(pid, Duration::from_secs(60));
    // This is the one from before, under its other name: the program is beside it.
    let Some(beside) = std::env::current_exe().ok().and_then(|me| Beside::of(&me.with_file_name(PROGRAM))) else {
        return;
    };
    fs::create_dir_all(folder()).ok();
    let ready = folder().join(format!("ready-{}", uuid::Uuid::new_v4()));
    let mut new = command(&beside.program());
    match how {
        Some(how) => new.args([UPDATED, how.word()]).arg(&ready),
        None => new.arg(PROVES).arg(&ready),
    };
    let opened = new.spawn().is_ok_and(|mut child| {
        if how == Some(How::Front) {
            may_come_in_front(&child);
        }
        says_it_opened(&mut child, &ready, WAITS)
    });
    fs::remove_file(&ready).ok();
    if opened {
        return net::forgets_downloads(&folder());
    }
    goes_back(&beside, version);
    if let Some(how) = how {
        command(&beside.program()).args([REOPENS, how.word()]).spawn().ok();
    }
}

/// Whether the new kiri is to go before it touches anything: it cannot read the settings, or a test says it does not
/// open.
pub fn gives_up(site: &Path) -> bool {
    for_tests("KIRI_UPDATE_BROKEN").is_some() || !settings_read(site)
}

/// Whether the settings can be read as they are, without touching them. A new kiri that cannot must go before it sets
/// them aside as broken.
fn settings_read(site: &Path) -> bool {
    match guardado::insiste(10, || fs::read(site.join("memoria.json"))) {
        Ok(bytes) => serde_json::from_slice::<Memoria>(&bytes).is_ok(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// The window nobody sees of a kiri that only proves it can open.
struct Unseen;

impl Render for Unseen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Reads the settings, opens a window that is never shown, says so and goes. Nothing is written but that.
pub fn proves(site: &Path, ready: &Path) {
    if gives_up(site) {
        std::process::exit(1);
    }
    let ready = ready.to_path_buf();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        let options = WindowOptions { show: false, focus: false, ..Default::default() };
        let opening = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Unseen));
        cx.spawn(async move |cx| {
            if opening.await.is_ok() {
                cx.background_executor().timer(SETTLED).await;
                says_ready(&ready);
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// What to put in place once kiri has quit, if the person chose that, or chose to be updated by itself.
pub struct AtQuit {
    pub program: PathBuf,
    pub release: Release,
    pub zip: PathBuf,
}

static AT_QUIT: Mutex<Option<AtQuit>> = Mutex::new(None);

/// Said as the person quits. A Windows that shuts down does not say it: what is half done then is left as it is.
pub fn at_quit(what: Option<AtQuit>) {
    *AT_QUIT.lock().unwrap() = what;
}

/// Once the window has gone and the memory is let go.
pub fn finishes_at_quit() {
    let Some(armed) = AT_QUIT.lock().unwrap().take() else { return };
    if sistema::is_shutting_down() {
        return;
    }
    let version = &armed.release.version;
    let key = signed::kiri_key();
    match apply(&armed.program, &armed.release, &armed.zip, key.as_ref(), Version::running()) {
        Err(_) => leaves_note(&Note::NotInstalled(version.clone())),
        // Without a watcher nobody would know whether it opens.
        Ok(beside) => {
            if starts_watcher(&beside, version, None).is_err() {
                goes_back(&beside, version);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::signed::tests::{OURS, SHA, SIGNATURE, ZIP};

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("kiri-handover-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn what_it_was_opened_for_is_in_its_arguments() {
        let start = |args: &[&str]| start_of(args.iter().map(OsString::from).collect());
        assert_eq!(start(&[]), Start::Usual);
        assert_eq!(start(&["C:\\project"]), Start::Usual);
        assert_eq!(
            start(&[FINISHES, "42", "tray", "0.6.0"]),
            Start::Watches { pid: 42, how: Some(How::Tray), version: "0.6.0".into() }
        );
        assert_eq!(start(&[FINISHES, "42", UNSEEN, "0.6.0"]), Start::Watches { pid: 42, how: None, version: "0.6.0".into() });
        assert_eq!(start(&[UPDATED, "front", "r"]), Start::Updated { how: How::Front, ready: "r".into() });
        assert_eq!(start(&[REOPENS, "behind"]), Start::Reopens { how: How::Behind });
        assert_eq!(start(&[PROVES, "r"]), Start::Proves { ready: "r".into() });
        assert_eq!(start(&[UPDATED, "sideways", "r"]), Start::Usual);
        for (how, word) in How::WORDS {
            assert_eq!((how.word(), How::of(word)), (word, Some(how)));
        }
    }

    #[test]
    fn only_a_program_called_kiri_in_a_folder_that_can_be_written_may_change() {
        let temp = Temp::new();
        assert!(may_change(&temp.0.join("kiri.exe"), false));
        assert!(may_change(&temp.0.join("KIRI.EXE"), false));
        for other in ["kiri-studio.exe", "kiri-previous.exe", "kiri-prueba.exe"] {
            assert!(!may_change(&temp.0.join(other), false), "{other}");
        }
        assert!(!may_change(&temp.0.join("kiri.exe"), true), "a build that never changes");
        assert!(!may_change(&temp.0.join("gone").join("kiri.exe"), false), "a folder that cannot be written");
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0, "the probe is left");
    }

    #[test]
    fn a_download_that_is_not_what_was_signed_changes_nothing() {
        let temp = Temp::new();
        let program = temp.0.join("kiri.exe");
        fs::write(&program, b"the old program").unwrap();
        let zip = temp.0.join("kiri-0.6.0.zip");
        let key = PublicKey::parse(OURS);
        let release = Release {
            version: "0.6.0".into(),
            sha256: SHA.into(),
            size: ZIP.len() as u64,
            signature: SIGNATURE.into(),
            ..Release::default()
        };
        let running = Version::parse("0.5.0").unwrap();
        let tried = |release: &Release, bytes: &[u8], running| {
            fs::write(&zip, bytes).unwrap();
            let done = apply(&program, release, &zip, key.as_ref(), running).map(drop);
            assert_eq!(fs::read(&program).unwrap(), b"the old program");
            assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2, "something was left beside it");
            done
        };
        let mut changed = ZIP.to_vec();
        changed[0] ^= 1;
        assert_eq!(tried(&release, &changed, running), Err(Refused::Mismatch));
        assert_eq!(tried(&release, &[ZIP, b"and more"].concat(), running), Err(Refused::Mismatch));
        assert_eq!(tried(&release, &ZIP[..10], running), Err(Refused::Mismatch));
        assert_eq!(tried(&Release { version: "0.7.0".into(), ..release.clone() }, ZIP, running), Err(Refused::Mismatch));
        assert_eq!(tried(&release, ZIP, Version::parse("0.6.0").unwrap()), Err(Refused::Mismatch), "no going down");
        // Signed, but not a zip with kiri in it.
        assert_eq!(tried(&release, ZIP, running), Err(Refused::Mismatch));
    }

    #[test]
    fn the_new_one_has_to_say_it_opened_in_time() {
        let temp = Temp::new();
        let ready = temp.0.join("ready");
        let started = |command: &str, args: &[&str]| {
            crate::motor::orden_sin_ventana(command.as_ref()).args(args).stdout(Stdio::null()).spawn().unwrap()
        };
        let mut dies = started("cmd", &["/c", "exit", "1"]);
        assert!(!says_it_opened(&mut dies, &ready, Duration::from_secs(20)));
        let mut hangs = started("ping", &["-n", "30", "127.0.0.1"]);
        assert!(!says_it_opened(&mut hangs, &ready, Duration::from_millis(300)));
        assert!(hangs.try_wait().unwrap().is_some(), "one that hangs is ended");
        let mut opens = started("ping", &["-n", "30", "127.0.0.1"]);
        says_ready(&ready);
        assert!(says_it_opened(&mut opens, &ready, Duration::from_secs(20)));
        opens.kill().ok();
        opens.wait().ok();
    }

    #[test]
    fn a_program_says_its_version_and_broken_settings_are_not_read() {
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("PING.EXE");
        assert!(file_version(&ping).is_some_and(|version| version[0] >= 10));
        let temp = Temp::new();
        assert_eq!(file_version(&temp.0.join("nothing.exe")), None);
        assert!(settings_read(&temp.0), "with none yet");
        fs::write(temp.0.join("memoria.json"), "{}").unwrap();
        assert!(settings_read(&temp.0));
        fs::write(temp.0.join("memoria.json"), "{\"hilos\":").unwrap();
        assert!(!settings_read(&temp.0));
        assert_eq!(fs::read(temp.0.join("memoria.json")).unwrap(), b"{\"hilos\":", "it was touched");
    }
}
