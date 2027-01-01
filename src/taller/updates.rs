//! The updates of kiri on the screen: asking GitHub a while after opening and once a day, the card in the bottom right and
//! its line in the rail, waiting while something is under way, and restarting. What is decided and done with files is in
//! `src/updates/`.
//!
//! The card takes room of its own, under the last column of the table or under what there is instead of it: it covers
//! nothing, and takes no keyboard.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

use super::{Taller, Vivo};
use crate::chassis;
use crate::guardado;
use crate::handoff::busy::Restoring;
use crate::hilo::Estado;
use crate::mascot::{MascotState, MascotStatus};
use crate::motion::spring;
use crate::piezas::{ahora, key_action};
use crate::sistema;
use crate::tema::ConTintes as _;
use crate::tray::{Desk as _, WindowsDesk};
use crate::updates::handover::{self, AtQuit, How, Note, Proven, Refused};
use crate::updates::net::{self, Looked, Problem};
use crate::updates::replace::{self, Beside};
use crate::updates::{self, LATER, Mode, Release, Shows, Version, for_tests, signed};

/// How this kiri comes back after an update, said before the window is made.
pub struct CameBack(pub How);

impl Global for CameBack {}

/// How long after opening GitHub is first asked, and how often it is looked whether it is time again.
const FIRST_LOOK: Duration = Duration::from_secs(if cfg!(feature = "manejo") { 1 } else { 10 });
const TICK: Duration = Duration::from_secs(if cfg!(feature = "manejo") { 1 } else { 60 });
/// How long before GitHub is asked again when it did not answer: not every minute, which it would take badly.
const AGAIN: Duration = Duration::from_secs(60 * 60);
/// How long out of sight, or with nobody at the computer, before "Update by itself" restarts it.
const UNUSED: Duration = Duration::from_secs(30 * 60);
/// Narrower than this, the card is a single line.
const NARROW: f32 = 900.;
const WIDE: f32 = 320.;
/// How far the card rises as it comes in.
const RISE: f32 = 12.;

/// What keeps kiri from restarting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Answer,
    Ai,
    Terminal,
    File,
    Pictures,
    Other,
}

impl Busy {
    fn said(self) -> SharedString {
        match self {
            Self::Answer => t!("update.waits_answer"),
            Self::Ai => t!("update.waits_ai"),
            Self::Terminal => t!("update.waits_terminal"),
            Self::File => t!("update.waits_file"),
            Self::Pictures => t!("update.waits_pictures"),
            Self::Other => t!("update.waits_other"),
        }
        .into_owned()
        .into()
    }
}

#[derive(Default)]
enum Phase {
    /// Nothing under way: what was found is offered.
    #[default]
    Rest,
    /// With how much has come.
    Downloading(Arc<AtomicU64>),
    Downloaded,
    Waiting(Busy),
    /// The new one is being written and proved, since then.
    Preparing(Instant),
    Restarting,
    Failed(Problem),
}

#[derive(Default)]
pub(super) struct Updater {
    phase: Phase,
    /// This program, if it may change itself (`handover::where_it_can`).
    program: Option<PathBuf>,
    /// The person has asked to see the card.
    asked: bool,
    /// The download, the wait or the restart.
    working: Option<Task<()>>,
    looking: Option<Task<()>>,
    /// When GitHub last did not answer.
    unanswered: Option<Instant>,
    clock: Option<Task<()>>,
    /// Since when the window is out of sight.
    out_of_sight: Option<Instant>,
}

/// How long nobody has touched the keyboard or the mouse.
fn nobody_for() -> Duration {
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: it writes into the structure, which says how long it is; the other only reads the clock.
    let (known, now) = unsafe { (GetLastInputInfo(&raw mut last) != 0, GetTickCount()) };
    Duration::from_millis(if known { u64::from(now.wrapping_sub(last.dwTime)) } else { 0 })
}

/// The one of a release already downloaded, whole. It is checked when it is put in place.
/// Paints the card again while something that moves its meter is under way.
fn paints_while_it_goes(taller: WeakEntity<Taller>, cx: &mut AsyncWindowContext) -> Task<()> {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            if taller.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    })
}

fn is_downloaded(release: &Release) -> bool {
    let zip = net::zip_of(&updates::folder(), &release.version);
    std::fs::metadata(zip).is_ok_and(|file| file.len() == release.size)
}

impl Taller {
    /// As kiri opens: what an earlier update left, how this one comes back, and the clock that looks for the next.
    pub(super) fn starts_updating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(CameBack(how)) = cx.try_global::<CameBack>() {
            let how = *how;
            cx.defer_in(window, move |this, window, cx| this.settles_back(how, window, cx));
        }
        // A driven window looks only with a key of its own: the others do not go looking.
        if cfg!(feature = "manejo") && for_tests("KIRI_UPDATE_KEY").is_none() {
            return;
        }
        self.updater.program = handover::where_it_can();
        if let Some(beside) = self.updater.program.as_deref().and_then(Beside::of) {
            replace::tidies(&replace::Windows, &beside);
        }
        let did_not_open = match handover::takes_note() {
            Some(Note::WentBack(version)) => Some((t!("update.went_back", version = version).into_owned(), version)),
            Some(Note::DidNotOpen(version)) => Some((t!("update.did_not_open", version = version).into_owned(), version)),
            Some(Note::NotBack(version)) => Some((t!("update.not_back", version = version).into_owned(), version)),
            Some(Note::NotInstalled(version)) => {
                self.says_of_update(t!("update.not_installed", version = version).into_owned(), cx);
                self.memoria.updates.at_quit = false;
                self.guarda(cx);
                None
            }
            None => None,
        };
        // If what runs is that version after all, it did open.
        if let Some((said, version)) = did_not_open.filter(|(_, its)| Version::parse(its) != Some(Version::running())) {
            self.sets_aside(version, said, cx);
        }
        // What was saved is checked again: it may be what is running by now, or have been changed by hand.
        let key = signed::kiri_key();
        let saved = &mut self.memoria.updates;
        if saved.found.as_ref().is_some_and(|release| !release.is_for(key.as_ref(), Version::running())) {
            (saved.found, saved.at_quit) = (None, false);
            self.guarda(cx);
        }
        // With nothing found, nothing downloaded is of any use.
        if self.memoria.updates.found.is_none() {
            net::forgets_downloads(&updates::folder());
        }
        let downloaded = self.memoria.updates.found.as_ref().is_some_and(is_downloaded);
        if downloaded && self.updater.program.is_some() {
            self.updater.phase = Phase::Downloaded;
        }
        self.gets_it_by_itself(window, cx);
        self.updater.clock = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(FIRST_LOOK).await;
            while this.update_in(cx, |this, window, cx| this.ticks_for_updates(window, cx)).is_ok() {
                cx.background_executor().timer(TICK).await;
            }
        }));
    }

    fn says_of_update(&mut self, said: String, cx: &mut Context<Self>) {
        self.avisa(Notification::warning(said).autohide(false), cx);
    }

    /// Out of sight as it was, if it was.
    fn settles_back(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        match how {
            How::Tray => self.goes_to_the_tray(window, cx),
            How::Minimised => {
                if let Some(desk) = cx.try_global::<WindowsDesk>() {
                    desk.minimise(sistema::asa(window));
                }
            }
            How::Front | How::Behind => {}
        }
    }

    fn ticks_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waited = self.updater.unanswered.is_none_or(|since| since.elapsed() >= AGAIN);
        if self.memoria.updates.is_due(ahora()) && self.updater.looking.is_none() && waited {
            self.looks_for_updates(false, window, cx);
        }
        self.restarts_if_unused(window, cx);
    }

    /// Asks GitHub. `by_hand`: "Look now", which also answers when there is nothing.
    pub(super) fn looks_for_updates(&mut self, by_hand: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (key, running) = (signed::kiri_key(), Version::running());
        let asked = cx.background_executor().spawn(async move { net::looks(key.as_ref(), running) });
        self.updater.looking = Some(cx.spawn_in(window, async move |this, cx| {
            let found = asked.await;
            this.update_in(cx, |this, window, cx| this.looked(found, by_hand, window, cx)).ok();
        }));
    }

    fn looked(&mut self, found: Result<Looked, Problem>, by_hand: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.updater.looking = None;
        let answer = |said: std::borrow::Cow<'static, str>, window: &mut Window, cx: &mut Context<Self>| {
            if by_hand {
                use gpui_kit::component::WindowExt as _;
                window.push_notification(Notification::info(said.into_owned()), cx);
            }
        };
        let Ok(found) = found else {
            self.updater.unanswered = Some(Instant::now());
            return answer(t!("update.unreachable"), window, cx);
        };
        self.updater.unanswered = None;
        self.memoria.updates.looked = ahora();
        let release = match found {
            Looked::Found(release) => Some(release),
            Looked::Unsigned(version) => {
                answer(t!("update.unsigned", version = version), window, cx);
                None
            }
            Looked::Nothing => {
                answer(t!("update.newest", version = env!("CARGO_PKG_VERSION")), window, cx);
                None
            }
        };
        let before = self.memoria.updates.found.as_ref().map(|release| &release.sha256);
        if before != release.as_ref().map(|release| &release.sha256) && !matches!(self.updater.phase, Phase::Restarting) {
            (self.updater.phase, self.updater.working, self.memoria.updates.at_quit) = (Phase::Rest, None, false);
        }
        // A try that failed is offered afresh, and by itself tried again.
        if matches!(self.updater.phase, Phase::Failed(_)) {
            self.updater.phase = Phase::Rest;
        }
        if by_hand && release.is_some() {
            self.updater.asked = true;
            (self.memoria.updates.later_until, self.memoria.updates.failed) = (0, String::new());
        }
        self.memoria.updates.found = release;
        self.gets_it_by_itself(window, cx);
        self.guarda(cx);
    }

    /// With "Update by itself", what is found is downloaded without asking.
    fn gets_it_by_itself(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = &self.memoria.updates;
        let wanted = saved.mode == Mode::Itself
            && saved.found.as_ref().is_some_and(|release| release.version != saved.failed)
            && self.updater.program.is_some()
            && matches!(self.updater.phase, Phase::Rest);
        if wanted {
            self.downloads_update(window, cx);
        }
    }

    fn downloads_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(release) = self.memoria.updates.found.clone() else { return };
        let come = Arc::new(AtomicU64::new(0));
        self.updater.phase = Phase::Downloading(come.clone());
        let download = cx.background_executor().spawn(async move { net::downloads(&release, &updates::folder(), &come) });
        self.updater.working = Some(cx.spawn_in(window, async move |this, cx| {
            // The meter moves while it comes.
            let moves = paints_while_it_goes(this.clone(), cx);
            let done = download.await;
            drop(moves);
            this.update(cx, |this, cx| {
                this.updater.phase = match done {
                    Ok(_) => Phase::Downloaded,
                    Err(problem) => Phase::Failed(problem),
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The main button of the card, also from `Ctrl K`.
    pub(super) fn acts_on_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.memoria.updates.found.is_none() {
            return;
        }
        match self.updater.phase {
            Phase::Rest | Phase::Failed(_) if self.updater.program.is_none() => cx.open_url(&net::page()),
            Phase::Rest | Phase::Failed(_) => {
                self.updater.asked = true;
                self.downloads_update(window, cx);
            }
            Phase::Downloaded => self.restarts_when_free(How::Front, window, cx),
            Phase::Downloading(_) | Phase::Waiting(_) | Phase::Preparing(_) | Phase::Restarting => self.updater.asked = true,
        }
        self.vuelve(window, cx);
    }

    /// "Later": no card until tomorrow, only the line in the rail.
    fn puts_update_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.updates.later_until = ahora() + LATER;
        self.updater.asked = false;
        if matches!(self.updater.phase, Phase::Waiting(_)) {
            (self.updater.phase, self.updater.working) = (Phase::Downloaded, None);
        }
        self.guarda(cx);
        self.vuelve(window, cx);
    }

    fn updates_on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.updates.at_quit = true;
        self.updater.asked = false;
        if matches!(self.updater.phase, Phase::Waiting(_)) {
            (self.updater.phase, self.updater.working) = (Phase::Downloaded, None);
        }
        self.guarda(cx);
        self.vuelve(window, cx);
    }

    /// What closing would cut or lose, or what is in the middle of being done: kiri does not restart over any of it.
    fn keeps_it_waiting(&self, cx: &App) -> Option<Busy> {
        let chats = || {
            self.vivos.values().filter_map(|alive| match alive {
                Vivo::Charla(chat) => Some(chat.read(cx)),
                Vivo::Terminal { .. } => None,
            })
        };
        let pictures = chats().map(|chat| chat.imagenes()).sum::<usize>()
            + self.lanzador.as_ref().map_or(0, |start| start.read(cx).imagenes());
        match () {
            _ if chats().any(|chat| chat.por_fuera() == Estado::Espera) => Some(Busy::Answer),
            _ if chats().any(|chat| chat.is_under_way() || chat.is_away()) => Some(Busy::Ai),
            _ if self.vivos.keys().any(|id| self.en_marcha(*id, cx).is_some()) => Some(Busy::Terminal),
            _ if !self.sin_guardar_donde(|_| true, cx).is_empty() => Some(Busy::File),
            _ if pictures > 0 => Some(Busy::Pictures),
            _ if self.moviendo.is_some() || Restoring::any(cx) || !self.other_work(cx).is_empty() => Some(Busy::Other),
            _ => None,
        }
    }

    /// "Restart now": when nothing is under way, the new one is written and proved, away from the window. If still nothing
    /// is, it goes in place and kiri restarts.
    fn restarts_when_free(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        self.updater.phase = match self.keeps_it_waiting(cx) {
            Some(busy) => Phase::Waiting(busy),
            None => Phase::Preparing(Instant::now()),
        };
        self.updater.working = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                // A moment for the card to say what it is doing, or before looking again.
                let waiting = this.update(cx, |this, _| matches!(this.updater.phase, Phase::Waiting(_)));
                let pause = if matches!(waiting, Ok(true)) { 1000 } else { 150 };
                cx.background_executor().timer(Duration::from_millis(pause)).await;
                let Ok(getting_ready) = this.update(cx, |this, cx| this.gets_ready(cx)) else { return };
                let Some(getting_ready) = getting_ready else { continue };
                let moves = paints_while_it_goes(this.clone(), cx);
                let proven = getting_ready.await;
                drop(moves);
                let goes_on = this.update_in(cx, |this, window, cx| this.restarts(proven, how, window, cx));
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// If nothing is under way, starts writing and proving the new one.
    fn gets_ready(&mut self, cx: &mut Context<Self>) -> Option<Task<Result<Proven, Refused>>> {
        cx.notify();
        if let Some(busy) = self.keeps_it_waiting(cx) {
            self.updater.phase = Phase::Waiting(busy);
            return None;
        }
        let (release, program) = (self.memoria.updates.found.clone()?, self.updater.program.clone()?);
        self.updater.phase = Phase::Preparing(Instant::now());
        let zip = net::zip_of(&updates::folder(), &release.version);
        let (key, running) = (signed::kiri_key(), Version::running());
        let work = async move { handover::prepares(&program, &release, &zip, key.as_ref(), running) };
        Some(cx.background_executor().spawn(work))
    }

    /// A version that did not open is said, its download goes, and it is not tried again by itself.
    fn sets_aside(&mut self, version: String, said: String, cx: &mut Context<Self>) {
        self.says_of_update(said, cx);
        net::forgets_downloads(&updates::folder());
        (self.memoria.updates.failed, self.memoria.updates.at_quit) = (version, false);
        self.guarda(cx);
    }

    /// The new one has proved itself, or not. If something started meanwhile, it waits again (true). If not, what there is
    /// is saved, the new one goes in place, and this kiri leaves to a watcher that opens it, all at once, so that nothing
    /// starts halfway through.
    fn restarts(&mut self, proven: Result<Proven, Refused>, how: How, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(release) = self.memoria.updates.found.clone() else { return false };
        let proven = match proven {
            Ok(proven) => proven,
            Err(refused) => {
                self.could_not_restart(refused, release.version, cx);
                return false;
            }
        };
        if let Some(busy) = self.keeps_it_waiting(cx) {
            self.updater.phase = Phase::Waiting(busy);
            return true;
        }
        // If it cannot be saved, it says so and stays.
        if self.se_despide(cx) {
            self.updater.phase = Phase::Downloaded;
            return false;
        }
        // It may have been sent out of sight, or brought back, meanwhile.
        let how = match how {
            _ if self.tray.hidden() => How::Tray,
            How::Tray => How::Front,
            how => how,
        };
        let started = proven.swaps_in(&guardado::sitio()).and_then(|beside| {
            handover::starts_watcher(&beside, &release.version, Some(how)).map_err(|_| {
                replace::puts_back(&replace::Windows, &beside).ok();
                Refused::Disk
            })
        });
        if let Err(refused) = started {
            self.could_not_restart(refused, release.version, cx);
            return false;
        }
        self.updater.phase = Phase::Restarting;
        (self.memoria.updates.at_quit, self.memoria.updates.failed) = (false, String::new());
        self.escribe(cx);
        self.ends_what_is_left(cx);
        window.remove_window();
        false
    }

    fn could_not_restart(&mut self, refused: Refused, version: String, cx: &mut Context<Self>) {
        self.updater.phase = match refused {
            Refused::Mismatch => {
                net::forgets_downloads(&updates::folder());
                Phase::Failed(Problem::Mismatch)
            }
            Refused::Disk => Phase::Failed(Problem::Disk),
            // Windows, closing, ended the proof: that says nothing about the new one.
            Refused::DoesNotOpen if sistema::is_shutting_down() => Phase::Downloaded,
            Refused::DoesNotOpen => {
                let said = t!("update.did_not_open", version = version).into_owned();
                self.sets_aside(version, said, cx);
                Phase::Rest
            }
        };
        self.updater.asked = matches!(self.updater.phase, Phase::Failed(_));
    }

    /// "Update by itself", with it downloaded: restarts once kiri has been out of sight, or nobody at the computer, for a
    /// good while, and nothing goes on. It comes back as it was.
    fn restarts_if_unused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let minimised = {
            // SAFETY: it only asks.
            unsafe { IsIconic(sistema::asa(window) as _) != 0 }
        };
        let hidden = self.tray.hidden();
        self.updater.out_of_sight = match hidden || minimised {
            true => self.updater.out_of_sight.or_else(|| Some(Instant::now())),
            false => None,
        };
        let saved = &self.memoria.updates;
        let ready = saved.mode == Mode::Itself && matches!(self.updater.phase, Phase::Downloaded);
        if !ready || saved.found.as_ref().is_none_or(|release| release.version == saved.failed) {
            return;
        }
        let limit = for_tests("KIRI_UPDATE_IDLE").and_then(|time| time.parse().ok()).map_or(UNUSED, Duration::from_secs);
        let unused = self.updater.out_of_sight.is_some_and(|since| since.elapsed() >= limit) || nobody_for() >= limit;
        // Someone may be using it from their phone.
        if unused && !self.movil.is_on() && self.keeps_it_waiting(cx).is_none() {
            let how = match () {
                _ if hidden => How::Tray,
                _ if minimised => How::Minimised,
                _ if self.activa => How::Front,
                _ => How::Behind,
            };
            self.restarts_when_free(how, window, cx);
        }
    }

    /// As the person quits: whether the new one goes in once the window has gone. It does if they chose that, or "Restart
    /// now" and it was still waiting, or by itself.
    pub(super) fn arms_the_update(&self) {
        let saved = &self.memoria.updates;
        let armed = self.updater.program.clone().zip(saved.found.clone()).filter(|(_, release)| {
            let by_itself = saved.mode == Mode::Itself && release.version != saved.failed;
            match self.updater.phase {
                Phase::Waiting(_) => true,
                Phase::Downloaded => saved.at_quit || by_itself,
                _ => false,
            }
        });
        handover::at_quit(armed.map(|(program, release)| {
            let zip = net::zip_of(&updates::folder(), &release.version);
            AtQuit { program, release, zip }
        }));
    }

    pub(super) fn sets_updates(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.memoria.updates.mode = mode;
        self.updater.asked = false;
        match mode {
            Mode::Never => {
                if !matches!(self.updater.phase, Phase::Restarting) {
                    (self.updater.phase, self.updater.working) = (Phase::Rest, None);
                }
                (self.memoria.updates.found, self.memoria.updates.at_quit) = (None, false);
                net::forgets_downloads(&updates::folder());
            }
            Mode::Itself => self.gets_it_by_itself(window, cx),
            Mode::Tell => {}
        }
        self.guarda(cx);
    }

    fn shown(&self) -> Shows {
        let downloaded = matches!(self.updater.phase, Phase::Downloaded | Phase::Waiting(_) | Phase::Preparing(_) | Phase::Restarting);
        let replaceable = self.updater.program.is_some();
        updates::shows(&self.memoria.updates, replaceable, self.updater.asked, downloaded, ahora())
    }

    /// The line in the rail that says there is a new one, while the card does not.
    pub(super) fn update_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Shows::Line { at_close } = self.shown() else { return None };
        let version = self.memoria.updates.found.as_ref()?.version.clone();
        let said = match at_close {
            true => t!("update.at_close", version = version),
            false => t!("update.available", version = version),
        };
        // A button of the kit, so that the keyboard reaches it and a screen reader names it.
        let line = Button::new("update-line").ghost().xsmall().label(said.into_owned()).text_color(cx.t().ink_muted());
        let line = line.on_click(cx.listener(|this, _, window, cx| {
            this.updater.asked = true;
            this.vuelve(window, cx);
        }));
        Some(line.into_any_element())
    }

    /// The card, in a row of its own that is put under what is on the right of the window.
    pub(super) fn update_shelf(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.shown() != Shows::Card {
            return None;
        }
        let release = self.memoria.updates.found.clone()?;
        let t = cx.t();
        let version = release.version.as_str();
        let downloaded = t!("update.downloaded", version = version);
        let (title, said): (_, Option<SharedString>) = match &self.updater.phase {
            Phase::Rest => (t!("update.ready", version = version), None),
            Phase::Downloading(_) => (t!("update.getting", version = version), None),
            Phase::Downloaded => (downloaded, None),
            Phase::Waiting(busy) => (downloaded, Some(busy.said())),
            Phase::Preparing(_) => (t!("update.preparing", version = version), None),
            Phase::Restarting => (t!("update.restarting"), None),
            Phase::Failed(problem) => {
                let why = match problem {
                    Problem::Unreachable => t!("update.failed_download"),
                    Problem::Mismatch => t!("update.failed_mismatch"),
                    Problem::Disk => t!("update.failed_disk"),
                };
                (t!("update.ready", version = version), Some(why.into_owned().into()))
            }
        };
        let title = SharedString::from(title.into_owned());
        let narrow = window.viewport_size().width < px(NARROW);
        let part = match &self.updater.phase {
            Phase::Downloading(come) => Some(come.load(Ordering::Relaxed) as f32 / release.size.max(1) as f32),
            // How long the new one takes to open is not known: it fills more slowly the longer it goes, and never ends.
            Phase::Preparing(since) => Some(since.elapsed().as_secs_f32()).map(|seconds| seconds / (seconds + 2.)),
            _ => None,
        };
        let meter = part.map(|part| {
            let come = div().h_full().rounded_full().w(relative(part.clamp(0., 1.))).bg(t.accent());
            div().h(px(2.)).w_full().rounded_full().bg(t.line_strong()).child(come)
        });
        let main = |label: std::borrow::Cow<'static, str>, cx: &mut Context<Self>| {
            let button = Button::new("update-main").small().label(label.into_owned());
            key_action(button, true, cx).on_click(cx.listener(|this, _, window, cx| this.acts_on_update(window, cx)))
        };
        let other = |id: &'static str, label: std::borrow::Cow<'static, str>| Button::new(id).ghost().small().label(label.into_owned());
        let later = |label, cx: &mut Context<Self>| {
            other("update-later", label).on_click(cx.listener(|this, _, window, cx| this.puts_update_off(window, cx)))
        };
        let on_close = |cx: &mut Context<Self>| {
            let button = other("update-on-close", t!("update.on_close"));
            button.on_click(cx.listener(|this, _, window, cx| this.updates_on_close(window, cx)))
        };
        let buttons: Vec<Button> = match &self.updater.phase {
            Phase::Rest => {
                let label = match self.updater.program {
                    Some(_) => t!("update.update"),
                    None => t!("update.get_it"),
                };
                vec![main(label, cx), later(t!("update.later"), cx)]
            }
            Phase::Downloading(_) => vec![later(t!("update.later"), cx)],
            Phase::Downloaded => vec![main(t!("update.restart_now"), cx), on_close(cx)],
            Phase::Waiting(_) => vec![on_close(cx), later(t!("update.not_now"), cx)],
            Phase::Preparing(_) | Phase::Restarting => vec![],
            Phase::Failed(_) => vec![main(t!("update.try_again"), cx), later(t!("update.later"), cx)],
        };
        let buttons = div().h_flex().flex_none().flex_wrap().gap_2().children(buttons);
        let name = match &said {
            Some(said) => SharedString::from(format!("{title}. {said}")),
            None => title.clone(),
        };
        let card = div()
            .id("update-card")
            .role(Role::Status)
            .aria_label(name)
            .flex_none()
            .max_w_full()
            .rounded(px(10.))
            .border_1()
            .border_color(t.line_strong())
            .bg(t.raised())
            .text_color(t.ink());
        let crow = |side: f32| MascotStatus::new("update-crow", MascotState::Idle, px(side));
        let title = div().min_w_0().flex_1().truncate().font_semibold().child(title);
        let card = if narrow {
            // One line, so that it takes as little as it can from what is above.
            let said = said.map(|said| div().min_w_0().flex_1().truncate().text_sm().text_color(t.ink_soft()).child(said));
            let head = div().h_flex().w_full().gap_2().child(crow(16.)).child(title.text_sm()).children(said);
            card.w_full().h_flex().gap_2().px_3().py_1().child(head.child(buttons))
        } else {
            let notes = matches!(self.updater.phase, Phase::Rest) && !release.notes.is_empty();
            let notes = notes.then(|| {
                let lines = release.notes.lines().take(4).map(|line| div().truncate().child(line.to_string()));
                div().v_flex().text_xs().text_color(t.ink_soft()).children(lines)
            });
            let said = said.map(|said| div().text_sm().text_color(t.ink_soft()).child(said));
            card.w(px(WIDE))
                .v_flex()
                .gap_2()
                .p_3()
                .child(div().h_flex().gap_2().child(crow(24.)).child(title))
                .children(notes)
                .children(said)
                .children(meter)
                .child(buttons)
        };
        let arrived = spring::comes_in("update-card-in", true, window, cx);
        let card = card.when(arrived < 1., |card| card.relative().top(px(RISE * (1. - arrived))).opacity(arrived));
        let shelf = div().flex().flex_none().justify_end().w_full().p(chassis::HALF_GAP).child(card);
        Some(shelf.into_any_element())
    }
}
