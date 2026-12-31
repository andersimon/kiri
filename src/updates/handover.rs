//! The change itself, and what the old kiri and the new one say to each other. The order of the files is in `replace.rs`.
//!
//! "Restart now", in this order:
//!
//! 1. The running kiri, away from its window, checks the download again and writes the new program as `kiri-next.exe`,
//!    which it holds so that nobody can write or move it.
//! 2. It runs that one only to prove that it can open (`--proves-update`): it reads the settings, opens a window nobody
//!    sees, says so and goes. If it does not, nothing is changed.
//! 3. If nothing is under way by then, it saves, copies the settings aside (`guardado::keeps_aside`), lets the new one go
//!    to put it in place, checks that what has the name is what proved itself, starts itself (now `kiri-previous.exe`) as
//!    a watcher, and quits.
//! 4. The watcher waits until it has gone, copies the settings again, opens the new one and waits 30 s at most for it to
//!    say that its window has opened and its settings were read. If it does not, or it dies, the watcher puts the old one
//!    and its settings back, opens it, and leaves a note for it to tell the person. If it cannot put it back, it opens it
//!    as `kiri-previous.exe` and says so. If Windows is shutting down or signing out, it does nothing: that says nothing
//!    about the new one.
//!
//! At a quit ("When I close kiri") it is the same, but the settings are copied only once, and the watcher asks the new one
//! again only to prove that it can open: its window is never seen.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Context, IntoElement, Render, Window, WindowOptions, div};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_SHARE_READ, GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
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
    // `repartir/hacer.mjs` looks for these bytes and does not give out a program that has them: one built for driving the
    // window listens to variables of the environment, the key of the updates among them.
    #[cfg(feature = "manejo")]
    std::hint::black_box(b"kiri-build-for-driving-the-window");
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
    /// The new one did not prove that it can open.
    DoesNotOpen,
}

/// A new program written beside the one there is, that has proved that it opens. Nobody can write or move it while this is
/// held.
pub struct Proven {
    beside: Beside,
    held: fs::File,
    sha256: String,
}

/// Opens it sharing it only to be read, and checks through that handle that it is those bytes.
fn holds(program: &Path, sha256: &str) -> Result<fs::File, Refused> {
    let mut how = fs::OpenOptions::new();
    how.read(true).share_mode(FILE_SHARE_READ);
    let mut held = guardado::insiste(10, || how.open(program)).map_err(|_| Refused::Disk)?;
    let mut bytes = vec![];
    held.read_to_end(&mut bytes).map_err(|_| Refused::Disk)?;
    if signed::sha256(&bytes) != sha256 {
        return Err(Refused::Mismatch);
    }
    Ok(held)
}

/// Holds the staged one and asks whether it will do. If not, it is removed.
fn proven(beside: Beside, sha256: String, asks: impl FnOnce(&Path) -> Result<(), Refused>) -> Result<Proven, Refused> {
    match holds(&beside.next(), &sha256).and_then(|held| asks(&beside.next()).map(|()| held)) {
        Ok(held) => Ok(Proven { beside, held, sha256 }),
        Err(why) => {
            fs::remove_file(beside.next()).ok();
            Err(why)
        }
    }
}

impl Proven {
    /// Copies the settings aside and gives it the program's name. It has to be let go to be renamed, so what has the name
    /// afterwards is checked again. If anything fails, the program is as it was.
    pub fn swaps_in(self, site: &Path) -> Result<Beside, Refused> {
        let Self { beside, held, sha256 } = self;
        let kept = guardado::keeps_aside(site);
        drop(held);
        if kept.and_then(|()| replace::puts_in_place(&Windows, &beside)).is_err() {
            fs::remove_file(beside.next()).ok();
            return Err(Refused::Disk);
        }
        if let Err(why) = holds(&beside.program(), &sha256) {
            replace::puts_back(&Windows, &beside).ok();
            return Err(why);
        }
        Ok(beside)
    }
}

/// Checks the download once more, writes its program beside `program` and proves that it opens. The bytes checked are the
/// ones unpacked: the file is read once. It takes as long as the new one takes to open: never on the window's thread while
/// the window is there.
pub fn prepares(
    program: &Path,
    release: &Release,
    zip: &Path,
    key: Option<&PublicKey>,
    running: Version,
) -> Result<Proven, Refused> {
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
    proven(beside, signed::sha256(&new), |next| match () {
        // What the program says of itself is the version that was signed, or it is some other program.
        _ if file_version(next) != Some(version.numbers()) => Err(Refused::Mismatch),
        _ if !proves_itself(next) => Err(Refused::DoesNotOpen),
        _ => Ok(()),
    })
}

/// All of the change at once, as at a quit, where nothing waits on it.
pub fn apply(
    program: &Path,
    release: &Release,
    zip: &Path,
    key: Option<&PublicKey>,
    running: Version,
) -> Result<Beside, Refused> {
    prepares(program, release, zip, key, running)?.swaps_in(&guardado::sitio())
}

/// Runs it only to prove that it can open.
fn proves_itself(program: &Path) -> bool {
    fs::create_dir_all(folder()).ok();
    let ready = folder().join(format!("ready-{}", uuid::Uuid::new_v4()));
    let opened = command(program).arg(PROVES).arg(&ready).spawn().is_ok_and(|mut child| {
        let opened = says_it_opened(&mut child, &ready, WAITS);
        // It goes by itself once it has said it. One that stays is ended, so that it holds no file.
        let said = Instant::now();
        while matches!(child.try_wait(), Ok(None)) && said.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(100));
        }
        child.kill().ok();
        child.wait().ok();
        opened
    });
    fs::remove_file(&ready).ok();
    opened
}

/// What is left for the next kiri that opens to tell the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// The new one did not open, and the old one is back.
    WentBack(String),
    /// It could not be put in place as kiri closed.
    NotInstalled(String),
    /// As kiri closed, it did not prove that it opens: it was not put in place.
    DidNotOpen(String),
    /// The new one did not open, and the old one could not take the program's name again.
    NotBack(String),
}

const NOTE: &str = "note";

fn leaves_note(folder: &Path, note: &Note) {
    let (what, version) = match note {
        Note::WentBack(version) => ("went-back", version),
        Note::NotInstalled(version) => ("not-installed", version),
        Note::DidNotOpen(version) => ("did-not-open", version),
        Note::NotBack(version) => ("not-back", version),
    };
    fs::create_dir_all(folder).ok();
    fs::write(folder.join(NOTE), format!("{what} {version}")).ok();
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
        "did-not-open" => Some(Note::DidNotOpen(version.into())),
        "not-back" => Some(Note::NotBack(version.into())),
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

/// Puts the old one back, and says whether it could. An antivirus, or the new one still going, may hold a file a moment.
fn goes_back(beside: &Beside) -> bool {
    for _ in 0..40 {
        match replace::puts_back(&Windows, beside) {
            Ok(()) => return true,
            // There is none to put back: waiting brings none.
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    false
}

#[derive(Debug, PartialEq)]
enum End {
    Opened,
    /// Windows is closing: it is left as it is, with nothing said against the new one.
    Cut,
    /// The new one did not open. With what is to be opened instead, and whether it has the program's name again.
    Reopens { program: PathBuf, back: bool },
}

/// What the watcher does once it knows whether the new one opened. The note goes in `notes`.
fn ends_the_watch(beside: &Beside, site: &Path, notes: &Path, version: &str, opened: bool, closing: bool) -> End {
    if opened {
        return End::Opened;
    }
    if closing {
        return End::Cut;
    }
    let back = goes_back(beside);
    // If the settings cannot be put back, the old one reads the new one's: nothing is lost either way.
    guardado::takes_back(site, version).ok();
    let note = if back { Note::WentBack(version.into()) } else { Note::NotBack(version.into()) };
    leaves_note(notes, &note);
    End::Reopens { program: if back { beside.program() } else { beside.previous() }, back }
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
    let site = guardado::sitio();
    // The old one has gone and the new one has not run: this is how the old one left the settings. At a quit they were
    // already copied after its last save.
    if how.is_some() {
        guardado::keeps_aside(&site).ok();
    }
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
    match ends_the_watch(&beside, &site, &folder(), version, opened, sistema::is_shutting_down()) {
        End::Opened => net::forgets_downloads(&folder()),
        End::Cut => {}
        End::Reopens { program, back } => {
            // After a quit nothing is opened, unless the program there is does not open: that has to be told.
            if let Some(how) = how.or((!back).then_some(How::Front)) {
                command(&program).args([REOPENS, how.word()]).spawn().ok();
            }
        }
    }
}

/// Whether the new kiri is to go before it touches anything: it cannot read the settings, or a test says it does not
/// open. With `in-place`, a test lets it prove itself and fail only once it is in place.
pub fn gives_up(site: &Path, proving: bool) -> bool {
    for_tests("KIRI_UPDATE_BROKEN").is_some_and(|when| !(proving && when == "in-place")) || !settings_read(site)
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
    if gives_up(site, true) {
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
        Err(Refused::Mismatch) => {
            net::forgets_downloads(&folder());
            leaves_note(&folder(), &Note::NotInstalled(version.clone()));
        }
        Err(Refused::Disk) => leaves_note(&folder(), &Note::NotInstalled(version.clone())),
        // A Windows that is closing ends the proof too: that says nothing about the new one.
        Err(Refused::DoesNotOpen) => {
            if !sistema::is_shutting_down() {
                leaves_note(&folder(), &Note::DidNotOpen(version.clone()));
            }
        }
        // Without a watcher nobody would know whether it opens once in place.
        Ok(beside) => {
            if starts_watcher(&beside, version, None).is_err() && goes_back(&beside) {
                leaves_note(&folder(), &Note::NotInstalled(version.clone()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::signed::tests::{NOTES, OURS, SHA, SIGNATURE, ZIP};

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
            notes: NOTES.into(),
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
    fn only_a_new_one_that_opens_and_that_nobody_can_change_takes_the_programs_name() {
        let temp = Temp::new();
        let beside = || Beside::of(&temp.0.join("kiri.exe")).unwrap();
        let [program, next] = [beside().program(), beside().next()];
        let tried = |sha: &[u8], asks: &dyn Fn(&Path) -> Result<(), Refused>| {
            fs::write(&next, b"new").unwrap();
            proven(beside(), signed::sha256(sha), asks)
        };
        fs::write(&program, b"old").unwrap();
        for (sha, why) in [(&b"new"[..], Refused::DoesNotOpen), (b"other", Refused::Mismatch)] {
            assert_eq!(tried(sha, &|_| Err(Refused::DoesNotOpen)).err(), Some(why));
            assert_eq!(fs::read(&program).unwrap(), b"old");
            assert!(!next.exists() && !beside().previous().exists());
        }
        let cannot_change = |next: &Path| {
            assert!(fs::write(next, b"bad").is_err() && fs::remove_file(next).is_err(), "it is not held");
            Ok(())
        };
        let new = tried(b"new", &cannot_change).ok().unwrap();
        assert!(fs::write(&next, b"bad").is_err(), "let go before the change");
        assert_eq!(fs::read(&program).unwrap(), b"old");
        assert_eq!(new.swaps_in(&temp.0).map(drop), Ok(()));
        assert_eq!(fs::read(&program).unwrap(), b"new");
    }

    #[test]
    fn a_watch_that_windows_cuts_as_it_closes_changes_and_says_nothing() {
        let temp = Temp::new();
        let beside = Beside::of(&temp.0.join("kiri.exe")).unwrap();
        fs::write(beside.program(), b"new").unwrap();
        fs::write(beside.previous(), b"old").unwrap();
        assert_eq!(ends_the_watch(&beside, &temp.0, &temp.0, "0.6.0", false, true), End::Cut);
        assert_eq!(fs::read(beside.program()).unwrap(), b"new");
        assert!(!temp.0.join(NOTE).exists());
    }

    #[test]
    fn if_the_old_one_cannot_go_back_it_is_opened_where_it_is_and_that_is_said() {
        let temp = Temp::new();
        let beside = Beside::of(&temp.0.join("kiri.exe")).unwrap();
        fs::write(beside.program(), b"new").unwrap();
        // With no previous one, nothing can take the name again.
        let end = ends_the_watch(&beside, &temp.0, &temp.0, "0.6.0", false, false);
        assert_eq!(end, End::Reopens { program: beside.previous(), back: false });
        assert_eq!(fs::read_to_string(temp.0.join(NOTE)).unwrap(), "not-back 0.6.0");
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
