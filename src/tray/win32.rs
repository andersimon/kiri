//! What being in the notification area asks of Windows. The icon and its menu live on a thread of their own, with a
//! window that is never seen: that way a menu held open stops nothing else. While kiri's window is out of sight that
//! small one counts as visible, at no size, so that whatever closes kiri from outside (`CloseMainWindow`, as the script
//! that installs a new one does) still has a window to ask. Here too: the main window taken out of sight and brought
//! back, the second start of kiri that asks the first to show itself, and ending what a terminal has running.
//!
//! A driven run (`manejo`) puts no icon nor notification on the screen, and never takes the keyboard: it writes down in
//! `tray.log`, in its memory, what it would have shown, unless its script asks to see it.

use std::cell::Cell;
use std::collections::HashSet;
use std::io::Write as _;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use gpui_kit::Global;
use rust_i18n::t;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::DETACHED_PROCESS;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NINF_KEY,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, ChangeWindowMessageFilterEx, CopyIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, EnumWindows, FindWindowW, GA_ROOTOWNER, GWLP_USERDATA, GetAncestor, GetMessageW, GetWindowLongPtrW,
    GetWindowThreadProcessId, HICON, IDI_APPLICATION, IMAGE_ICON, IsIconic, IsWindowVisible, LR_DEFAULTCOLOR, LoadIconW,
    LoadImageW, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, PostMessageW, RegisterClassExW, RegisterWindowMessageW,
    SM_CXSMICON, SM_CYSMICON, SMTO_ABORTIFHUNG, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE,
    SendMessageTimeoutW, SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW, ShowWindow, ShowWindowAsync,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU, WM_NULL, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::{Desk, to_end};
use crate::sistema;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
    fn AttachConsole(process: u32) -> i32;
    fn FreeConsole() -> i32;
    fn GetConsoleWindow() -> HWND;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDpiForWindow(window: HWND) -> u32;
    fn GetSystemMetricsForDpi(metric: i32, dpi: u32) -> i32;
}

const CLASS: &str = "kiri.tray";
/// The first argument of a kiri opened only to say which of some processes have their console on screen. A process has one
/// console at a time: one opened for this has none to lose, and kiri itself stays out of other programs' consoles.
const LOOKS_AT_CONSOLES: &str = "--consoles-on-screen";
/// What Explorer says of the icon.
const ON_ICON: u32 = WM_APP + 1;
/// What is to be shown has changed.
const CHANGED: u32 = WM_APP + 2;
/// A script has clicked a notification, in a driven run: its thread, or 0 for the first one of all.
#[cfg(any(test, feature = "manejo"))]
const CLICKED: u32 = WM_APP + 3;
const OPEN: usize = 1;
const QUIT: usize = 2;
/// The number of kiri's one icon.
const ICON: u32 = 1;
/// The icon chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// What the person, or something outside, asks through the icon and its window.
#[derive(Debug, PartialEq)]
pub enum Event {
    Open,
    Quit,
    /// Something outside asks the hidden kiri to close.
    CloseAsked,
    /// The notification with that tag has been clicked, in a driven run.
    #[cfg(any(test, feature = "manejo"))]
    Clicked(String),
}

/// What the thread of the icon is to show.
struct Wanted {
    /// The window is out of sight: that is what the icon's tooltip says meanwhile.
    hidden: Option<String>,
    /// kiri is going: no icon comes back.
    leaving: bool,
    open: String,
    quit: String,
}

struct Shared {
    wanted: Mutex<Wanted>,
    events: smol::channel::Sender<Event>,
    with_icon: bool,
}

/// What the small window has, on its thread.
struct There {
    shared: Arc<Shared>,
    menu_open: Cell<bool>,
}

/// kiri's `Desk`: Windows.
pub struct WindowsDesk {
    /// The small window. 0 if it could not be made: then kiri is never hidden, as nothing would bring it back.
    helper: isize,
    shared: Arc<Shared>,
    events: smol::channel::Receiver<Event>,
    log: Option<PathBuf>,
    /// A driven run never takes the keyboard from the person.
    quiet: bool,
    toasts: bool,
}

impl Global for WindowsDesk {}

/// As Windows takes a text, with its zero at the end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// What the small window of the kiri with that memory is called: two with different ones do not answer for each other.
fn name_of(data: &Path) -> String {
    // FNV-1a: the same in every build, which a second start of another version needs.
    let folder = data.to_string_lossy().to_lowercase();
    let mark = folder.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |mark, byte| {
        (mark ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("kiri-{mark:016x}")
}

fn registered(name: &'static str, id: &'static OnceLock<u32>) -> u32 {
    // SAFETY: the text ends in zero and is only read.
    *id.get_or_init(|| unsafe { RegisterWindowMessageW(wide(name).as_ptr()) })
}

/// What Explorer tells every window when it starts again: the icons have gone with the one before.
fn taskbar_created() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    registered("TaskbarCreated", &ID)
}

/// What a second start of kiri tells the first.
fn shows_yourself() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    registered("kiri.show-yourself", &ID)
}

/// Asks the kiri that is open with that memory to show itself. Whether there was one to ask.
pub fn asks_to_open(data: &Path) -> bool {
    let (class, name) = (wide(CLASS), wide(&name_of(data)));
    // SAFETY: both texts end in zero; a window that has gone by then takes nothing.
    unsafe {
        let window = FindWindowW(class.as_ptr(), name.as_ptr());
        if window.is_null() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        // Only the program the person has just started may put a window in front: it lets the other one.
        AllowSetForegroundWindow(process);
        PostMessageW(window, shows_yourself(), 0, 0) != 0
    }
}

impl WindowsDesk {
    /// Makes the small window, with no icon yet, for the kiri whose memory is there.
    pub fn opens(data: &Path) -> Self {
        let driven = cfg!(any(test, feature = "manejo"));
        let asked = |name: &str| driven && std::env::var_os(name).is_some();
        let (events, hears) = smol::channel::unbounded();
        let (open, quit) = (t!("tray.open").into_owned(), t!("tray.quit").into_owned());
        let wanted = Wanted { hidden: None, leaving: false, open, quit };
        let with_icon = !driven || asked("KIRI_TRAY_ICON");
        let shared = Arc::new(Shared { wanted: Mutex::new(wanted), events, with_icon });
        let (name, for_thread) = (wide(&name_of(data)), shared.clone());
        let (tells, told) = mpsc::channel();
        let started = std::thread::Builder::new().name("tray".into()).spawn(move || runs(name, for_thread, tells));
        let helper = started.ok().and_then(|_| told.recv().ok()).unwrap_or(0);
        Self {
            helper,
            shared,
            events: hears,
            log: driven.then(|| data.join("tray.log")),
            quiet: asked("KIRI_VENTANA"),
            toasts: !driven || asked("KIRI_TOASTS"),
        }
    }

    pub fn events(&self) -> smol::channel::Receiver<Event> {
        self.events.clone()
    }

    /// Whether there is a way back from being hidden.
    pub fn can_hide(&self) -> bool {
        self.helper != 0
    }

    pub fn takes_the_keyboard(&self) -> bool {
        !self.quiet
    }

    /// Whether the person is to be shown notifications and have their taskbar flash.
    pub fn calls_the_person(&self) -> bool {
        self.toasts
    }

    /// A notification, written down in a driven run.
    pub fn writes_notice(&self, title: &str, body: &str) {
        self.writes(&format!("notice: {title} | {body}"));
    }

    /// The icon goes now, and not when its thread gets to it: kiri is leaving.
    pub fn gone(&self) {
        {
            let mut wanted = self.shared.wanted.lock().unwrap();
            (wanted.hidden, wanted.leaving) = (None, true);
        }
        // Whether Windows says there was one and it has taken it, which a script with the real icon looks for.
        let removed = self.asks() != 0;
        self.writes(if removed { "icon-removed" } else { "icon-gone" });
    }

    /// Has the thread of the icon show what is wanted now, and waits for what it says: see `shows`. Zero too if it does not
    /// answer: a window that has gone takes nothing, and one that is stuck is not waited for long.
    fn asks(&self) -> usize {
        let mut answer = 0;
        // SAFETY: it writes the answer in `answer`, which outlives the call.
        unsafe { SendMessageTimeoutW(self.helper as HWND, CHANGED, 0, 0, SMTO_ABORTIFHUNG, 2000, &raw mut answer) };
        answer
    }

    fn writes(&self, line: &str) {
        if let Some(log) = &self.log
            && let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(log)
        {
            writeln!(file, "{line}").ok();
        }
    }
}

impl Desk for WindowsDesk {
    fn window(&self, window: isize, seen: bool, in_front: bool) {
        if window == 0 {
            return;
        }
        self.writes(if seen { "shown" } else { "hidden" });
        let window = window as HWND;
        let in_front = in_front && !self.quiet;
        // SAFETY: a window that has gone takes nothing. Asked for and not done here and now: GPUI is in the middle of
        // something, and hears of it when it is over.
        unsafe {
            let how = match seen {
                false => SW_HIDE,
                // Back to what it was: maximised one that was, and not only its size from before.
                true if IsIconic(window) != 0 => {
                    if in_front { SW_RESTORE } else { SW_SHOWNOACTIVATE }
                }
                true => {
                    if in_front { SW_SHOW } else { SW_SHOWNA }
                }
            };
            ShowWindowAsync(window, how);
            if seen && in_front {
                SetForegroundWindow(window);
            }
        }
    }

    fn minimise(&self, window: isize) {
        if window == 0 {
            return;
        }
        self.writes("minimised");
        // SAFETY: a window that has gone takes nothing.
        unsafe { ShowWindowAsync(window as HWND, SW_SHOWMINNOACTIVE) };
    }

    fn icon(&self, tip: Option<&str>) -> bool {
        {
            let mut wanted = self.shared.wanted.lock().unwrap();
            if wanted.leaving {
                return true;
            }
            if wanted.hidden.as_deref() != tip {
                match tip {
                    Some(tip) => self.writes(&format!("icon: {tip}")),
                    None => self.writes("icon-gone"),
                }
                wanted.hidden = tip.map(Into::into);
            }
        }
        self.asks() != 0 || tip.is_none()
    }
}

/// The thread of the icon: its window, and what it is told, until kiri ends.
fn runs(name: Vec<u16>, shared: Arc<Shared>, tells: mpsc::Sender<isize>) {
    let class = wide(CLASS);
    // SAFETY: the texts end in zero and live as long as the thread; the window's own data is never freed, so it is there
    // for as long as the window can be told anything.
    unsafe {
        let program = GetModuleHandleW(std::ptr::null());
        let mut kind: WNDCLASSEXW = std::mem::zeroed();
        kind.cbSize = size_of::<WNDCLASSEXW>() as u32;
        kind.lpfnWndProc = Some(procedure);
        kind.hInstance = program;
        kind.lpszClassName = class.as_ptr();
        // It fails the second time, as in tests, where the first one still serves.
        RegisterClassExW(&kind);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            program,
            std::ptr::null(),
        );
        if window.is_null() {
            tells.send(0).ok();
            return;
        }
        let there = Box::leak(Box::new(There { shared, menu_open: Cell::new(false) }));
        SetWindowLongPtrW(window, GWLP_USERDATA, std::ptr::from_ref(there) as isize);
        // A kiri run as administrator would not hear Explorer, nor a second start without those rights.
        for message in [taskbar_created(), shows_yourself()] {
            ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, std::ptr::null_mut());
        }
        tells.send(window as isize).ok();
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: nothing, or what `runs` put there, which is never freed.
    let there = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const There).as_ref() };
    let Some(there) = there else {
        // SAFETY: passed on as it came.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    let says = |event| _ = there.shared.events.try_send(event);
    match message {
        ON_ICON => match lparam as u32 & 0xffff {
            NIN_SELECT | NIN_KEYSELECT => says(Event::Open),
            // Where to open it comes with it, as two numbers with a sign: a screen on the left has them below zero.
            WM_CONTEXTMENU => menu(window, there, i32::from(wparam as i16), i32::from((wparam >> 16) as i16)),
            _ => {}
        },
        CHANGED => return LRESULT::from(shows(window, there)),
        // What is chosen in the menu.
        WM_COMMAND => match wparam & 0xffff {
            OPEN => says(Event::Open),
            QUIT => says(Event::Quit),
            _ => {}
        },
        WM_CLOSE => says(Event::CloseAsked),
        #[cfg(any(test, feature = "manejo"))]
        CLICKED => says(Event::Clicked(if wparam == 0 { super::FIRST_TIME.into() } else { wparam.to_string() })),
        again if again == taskbar_created() => _ = shows(window, there),
        asked if asked == shows_yourself() => says(Event::Open),
        // SAFETY: passed on as it came.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// The icon's place, and its window, as they are wanted now. Whether the icon is there, when one is wanted; and whether one
/// has been taken away, when none is.
fn shows(window: HWND, there: &There) -> bool {
    let tip = there.shared.wanted.lock().unwrap().hidden.clone();
    // SAFETY: the window is this thread's own; the structure says how long it is, and its texts end in zero.
    unsafe {
        ShowWindow(window, if tip.is_some() { SW_SHOWNA } else { SW_HIDE });
        if !there.shared.with_icon {
            return tip.is_some();
        }
        let mut icon: NOTIFYICONDATAW = std::mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        icon.hWnd = window;
        icon.uID = ICON;
        let Some(tip) = tip else {
            return Shell_NotifyIconW(NIM_DELETE, &icon) != 0;
        };
        icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        icon.uCallbackMessage = ON_ICON;
        icon.hIcon = picture(window);
        let room = icon.szTip.len() - 1;
        for (at, letter) in icon.szTip.iter_mut().zip(tip.encode_utf16().take(room)) {
            *at = letter;
        }
        // It may be there already, also when Explorer says it has started again: it says so too when the size of the
        // screen's things changes.
        let mut there_is = Shell_NotifyIconW(NIM_MODIFY, &icon) != 0;
        if !there_is && Shell_NotifyIconW(NIM_ADD, &icon) != 0 {
            icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &icon);
            there_is = true;
        }
        // Explorer keeps a copy of its own.
        DestroyIcon(icon.hIcon);
        // Refused, this window does not stand for kiri's, which stays in the taskbar.
        if !there_is {
            ShowWindow(window, SW_HIDE);
        }
        there_is
    }
}

/// kiri's icon at the size the taskbar draws them on that screen, to be destroyed once given.
fn picture(window: HWND) -> HICON {
    // SAFETY: the program's own icon, number 1 in `recursos/kiri.rc`, or one Windows has.
    unsafe {
        let dpi = GetDpiForWindow(window);
        let (wide, high) = (GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi));
        let program = GetModuleHandleW(std::ptr::null());
        let own = LoadImageW(program, 1 as *const u16, IMAGE_ICON, wide, high, LR_DEFAULTCOLOR);
        // Windows' own one is shared: a copy of it is what may be destroyed.
        if own.is_null() { CopyIcon(LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)) } else { own }
    }
}

/// "Open kiri" and "Quit". What is chosen comes back as `WM_COMMAND`.
fn menu(window: HWND, there: &There, x: i32, y: i32) {
    if there.menu_open.replace(true) {
        return;
    }
    let (open, quit) = {
        let wanted = there.shared.wanted.lock().unwrap();
        (wide(&wanted.open), wide(&wanted.quit))
    };
    // SAFETY: the menu is made, shown and freed here, and its texts live until then.
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, open.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, QUIT, quit.as_ptr());
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        // Without this, and the message after it, the menu stays when one clicks elsewhere.
        SetForegroundWindow(window);
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, how, x, y, 0, window, std::ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if chosen != 0 {
            PostMessageW(window, WM_COMMAND, chosen as WPARAM, 0);
        }
    }
    there.menu_open.set(false);
}

/// The processes that have a window of their own on screen.
fn with_a_window() -> HashSet<u32> {
    unsafe extern "system" fn each(window: HWND, all: LPARAM) -> i32 {
        // SAFETY: `all` is the set below, which outlives the call that goes through the windows.
        unsafe {
            if IsWindowVisible(window) != 0 {
                let mut process = 0;
                GetWindowThreadProcessId(window, &mut process);
                (*(all as *mut HashSet<u32>)).insert(process);
            }
        }
        1
    }
    let mut all = HashSet::new();
    // SAFETY: it calls `each` with the set's address, and returns when it has gone through all.
    unsafe { EnumWindows(Some(each), (&raw mut all) as LPARAM) };
    all
}

/// Whether this kiri was opened only to look at consoles. It writes the numbers of those processes that have theirs on
/// screen, and is over.
pub fn answers_about_consoles() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(LOOKS_AT_CONSOLES) {
        return false;
    }
    for process in args.filter_map(|one| one.parse().ok()).filter(|one| console_on_screen(*one)) {
        println!("{process}");
    }
    true
}

/// Whether the console of that process is shown on screen. In Windows Terminal a console's own window is one never seen,
/// and the window that shows it owns that one: it is the owner that tells.
fn console_on_screen(process: u32) -> bool {
    // SAFETY: the console is left as soon as it has been looked at. A process that has gone, or has none, is not attached to.
    unsafe {
        FreeConsole();
        if AttachConsole(process) == 0 {
            return false;
        }
        let window = GetConsoleWindow();
        let seen = !window.is_null() && IsWindowVisible(GetAncestor(window, GA_ROOTOWNER)) != 0;
        FreeConsole();
        seen
    }
}

/// Those of them that have their console on screen, asked of a kiri of their own. None, if it cannot be asked or does not
/// answer in a moment.
fn with_a_console_on_screen(processes: impl Iterator<Item = u32>) -> HashSet<u32> {
    let Ok(kiri) = std::env::current_exe() else { return HashSet::new() };
    let mut look = Command::new(kiri);
    look.arg(LOOKS_AT_CONSOLES).args(processes.map(|one| one.to_string())).creation_flags(DETACHED_PROCESS);
    let Ok(mut looking) = look.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return HashSet::new();
    };
    for _ in 0..60 {
        if !matches!(looking.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    looking.kill().ok();
    let said = looking.wait_with_output().map(|done| done.stdout).unwrap_or_default();
    String::from_utf8_lossy(&said).lines().filter_map(|line| line.trim().parse().ok()).collect()
}

/// Ends what the shell of a terminal has running, and the shell, leaving what has a window of its own and what runs in a
/// console the person has on screen.
pub fn ends_what_runs_in(shell: u32) {
    let opened_by = |pid| sistema::hijos(pid).into_iter().map(|one| (one.pid, one.programa)).collect();
    let mut seen = with_a_window();
    let running = to_end(shell, opened_by, &seen);
    seen.extend(with_a_console_on_screen(running.into_iter().filter(|one| *one != shell)));
    // All of them are looked for before any goes: afterwards nobody knows whose they were.
    let all: Vec<(u32, u64)> =
        to_end(shell, opened_by, &seen).into_iter().filter_map(|pid| Some((pid, sistema::nacio(pid)?))).collect();
    for (pid, born) in all {
        sistema::closes_if_still(pid, born);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waits_until(is: impl Fn() -> bool) -> bool {
        (0..100).any(|_| is() || { std::thread::sleep(Duration::from_millis(50)); false })
    }

    fn next(events: &smol::channel::Receiver<Event>) -> Option<Event> {
        waits_until(|| !events.is_empty());
        events.try_recv().ok()
    }

    fn seen(desk: &WindowsDesk) -> bool {
        // SAFETY: it only asks.
        unsafe { IsWindowVisible(desk.helper as HWND) != 0 }
    }

    /// The window of the icon, with no icon: tests put nothing on the screen.
    #[test]
    fn what_reaches_the_window_of_the_icon_is_heard() {
        let folder = std::env::temp_dir().join(format!("kiri-tray-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let desk = WindowsDesk::opens(&folder);
        assert!(desk.can_hide() && !seen(&desk));
        let events = desk.events();
        let post = |message, wparam, lparam| {
            // SAFETY: the window is this test's own.
            unsafe { PostMessageW(desk.helper as HWND, message, wparam, lparam) };
        };
        // A second start of kiri, for this memory and for no other.
        assert!(!asks_to_open(&folder.join("another")));
        assert!(asks_to_open(&folder));
        assert_eq!(next(&events), Some(Event::Open));
        // The icon clicked, or chosen with the keyboard, as Explorer says it.
        for chosen in [NIN_SELECT, NIN_KEYSELECT] {
            post(ON_ICON, 0, chosen as LPARAM);
            assert_eq!(next(&events), Some(Event::Open));
        }
        // Its menu.
        post(WM_COMMAND, OPEN, 0);
        assert_eq!(next(&events), Some(Event::Open));
        post(WM_COMMAND, QUIT, 0);
        assert_eq!(next(&events), Some(Event::Quit));
        post(CLICKED, 4, 0);
        assert_eq!(next(&events), Some(Event::Clicked("4".into())));
        // Out of sight, this window counts as visible, for whatever asks kiri to close from outside.
        desk.icon(Some("kiri: 1 working"));
        assert!(waits_until(|| seen(&desk)));
        post(WM_CLOSE, 0, 0);
        assert_eq!(next(&events), Some(Event::CloseAsked));
        // Asked to close, it is still there: kiri says whether it goes.
        assert!(seen(&desk));
        desk.gone();
        assert!(!seen(&desk));
        // And it does not come back: what is still on its way changes nothing.
        desk.icon(Some("kiri: 1 working"));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!seen(&desk));
        std::fs::remove_dir_all(&folder).ok();
    }

    #[test]
    fn what_a_terminal_has_running_ends_with_what_it_opened() {
        let mut order = crate::motor::orden_sin_ventana("cmd".as_ref());
        order.args(["/c", "ping", "-n", "60", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::null());
        let mut shell = order.spawn().unwrap();
        let pid = shell.id();
        let behind = || sistema::hijos(pid).into_iter().find(|child| child.programa.eq_ignore_ascii_case("ping.exe"));
        assert!(waits_until(|| behind().is_some()), "it has not opened the other one");
        let child = behind().unwrap().pid;
        ends_what_runs_in(pid);
        shell.wait().unwrap();
        assert!(waits_until(|| sistema::nacio(child).is_none()), "what it had opened goes on");
    }
}
