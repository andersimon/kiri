//! Closing the window without stopping the AIs, on the screen: what the close button does, hiding the window and bringing
//! it back, what the icon says meanwhile, the notifications of what happens in a thread, and quitting. What is decided is
//! in `tray/mod.rs`. Hidden, it is the same kiri, with everything going on as it was: only the window is out of sight.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::{DialogButtonProps, DialogId};
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::cambios;
use crate::conversacion::Conversacion;
use crate::cuentas::{Cuentas, Paso, Situacion};
use crate::motion;
use crate::handoff::busy::Restoring;
use crate::hilo::Estado;
use crate::ias::Ia;
use crate::sistema;
use crate::tray::{self, Asked, Does, Event, OnClose, Place, Stands, WindowsDesk};

/// How often the icon is brought up to date while the window is hidden: a program in a terminal says nothing as it ends.
const LOOKS: Duration = Duration::from_secs(if cfg!(feature = "manejo") { 1 } else { 3 });

#[derive(Default)]
pub(super) struct InTray {
    place: Place,
    /// The chats that had `/away` on when last heard of.
    away: HashSet<u64>,
    /// The question before leaving, so that asking twice does not open two.
    question: Option<DialogId>,
    /// While it is hidden.
    looks: Option<Task<()>>,
}

impl InTray {
    pub fn hidden(&self) -> bool {
        self.place.hidden()
    }
}

impl Taller {
    /// What the icon and its window ask for, for as long as kiri is open.
    pub(super) fn listens_to_the_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(events) = cx.try_global::<WindowsDesk>().map(WindowsDesk::events) else { return };
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let heard = this.update_in(cx, |this, window, cx| match event {
                    Event::Open => this.comes_back(true, window, cx),
                    Event::Quit => this.leaves_if_it_may(true, window, cx),
                    // Asked from outside: what there is to say is shown without taking the keyboard from anyone.
                    Event::CloseAsked => this.leaves_if_it_may(false, window, cx),
                    #[cfg(any(test, feature = "manejo"))]
                    Event::Clicked(tag) => this.opens_from_a_notice(&tag, window, cx),
                });
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether the window may close now, as Windows asks. If not, it has gone to the tray, or the person is being asked.
    pub(super) fn puede_cerrarse(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Hidden, it is not the person at the close button: something outside asks.
        match self.tray.hidden() {
            true => self.closes(Asked::Quit, false, window, cx),
            false => self.closes(Asked::Button, true, window, cx),
        }
    }

    fn leaves_if_it_may(&mut self, in_front: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.closes(Asked::Quit, in_front, window, cx) {
            window.remove_window();
        }
    }

    fn closes(&mut self, asked: Asked, in_front: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let can_hide = cx.try_global::<WindowsDesk>().is_some_and(WindowsDesk::can_hide);
        let on_close = if can_hide { self.memoria.on_close } else { OnClose::Ask };
        let does = tray::does(asked, on_close, self.stands(cx));
        if does == Does::Hide {
            self.goes_to_the_tray(window, cx);
            return false;
        }
        // Closing now would leave the files half way back. It is a moment.
        if self.files_go_back(cx) {
            self.shows_if_hidden(in_front, window, cx);
            window.push_notification(Notification::info(t!("handoff.back.closing")), cx);
            return false;
        }
        if does == Does::Ask {
            self.shows_if_hidden(in_front, window, cx);
            self.asks_before_leaving(window, cx);
            return false;
        }
        // Si no se ha podido guardar y aún no lo sabe, se queda abierta para que lo vea.
        if self.se_despide(cx) {
            self.shows_if_hidden(in_front, window, cx);
            return false;
        }
        self.ends_what_is_left(cx);
        true
    }

    fn stands(&self, cx: &App) -> Stands {
        Stands { under_way: self.is_under_way(cx), cuts: self.lo_que_se_corta(cx).is_some() }
    }

    /// Whether something goes on that closing would stop: a thread's turn or what it waits for, a program in a terminal,
    /// files being moved or put back, or something else of `other_work`.
    fn is_under_way(&self, cx: &App) -> bool {
        let (threads, terminals) = self.a_medias(|_| true, cx);
        !threads.is_empty()
            || !terminals.is_empty()
            || self.moviendo.is_some()
            || Restoring::any(cx)
            || !self.other_work(cx).is_empty()
    }

    /// Whether files are going back, which closing would leave half way: after a refresh, or from a message of a chat.
    fn files_go_back(&self, cx: &App) -> bool {
        let from_a_chat = |vivo: &Vivo| matches!(vivo, Vivo::Charla(chat) if chat.read(cx).is_putting_files_back());
        Restoring::any(cx) || self.vivos.values().any(from_a_chat)
    }

    /// What goes on outside the threads that closing would cut, each as the question says it.
    pub(super) fn other_work(&self, cx: &App) -> Vec<String> {
        let mut going = vec![];
        for ia in Ia::TODAS {
            match Cuentas::como_esta(ia, cx) {
                Situacion::EnMarcha(Paso::Instala) => going.push(t!("dialog.cut.installing", ai = ia.nombre())),
                Situacion::EnMarcha(Paso::PonAlDia) => going.push(t!("dialog.cut.updating", ai = ia.nombre())),
                // Waiting for the browser to sign in is waiting for the person: it is asked again another time.
                _ => {}
            }
        }
        if cambios::pushing() {
            going.push(t!("dialog.cut.pushing"));
        }
        if self.rastreo.as_ref().is_some_and(|(search, _)| search.read(cx).esta_escribiendo()) {
            going.push(t!("dialog.cut.replacing"));
        }
        for file in self.todos_los_archivos() {
            let file = file.read(cx);
            if file.se_esta_guardando() {
                going.push(t!("dialog.cut.saving", name = file.nombre()));
            }
        }
        going.into_iter().map(Into::into).collect()
    }

    /// How many work, threads and whatever else goes on, and how many wait for the person, as the icon says it.
    fn at_work(&self, cx: &App) -> (usize, usize) {
        let (mut working, mut waiting) = (0, 0);
        for hilo in &self.memoria.hilos {
            let waits = self.estado(hilo.id, cx) == Estado::Espera;
            let at_work = match self.vivos.get(&hilo.id) {
                Some(Vivo::Charla(_)) => waits || self.ocupado(hilo.id, cx),
                // A terminal that rang and has nothing running waits for nobody.
                Some(Vivo::Terminal { .. }) => self.en_marcha(hilo.id, cx).is_some(),
                None => false,
            };
            match (at_work, waits) {
                (true, true) => waiting += 1,
                (true, false) => working += 1,
                (false, _) => {}
            }
        }
        (working + self.other_work(cx).len(), waiting)
    }

    pub(super) fn goes_to_the_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Written as on closing, so that nothing is lost if kiri dies out of sight. If it cannot be, it stays to say so.
        if self.se_despide(cx) {
            return;
        }
        // A question left unanswered goes with the window: later it would name what is over by then.
        if let Some(question) = self.tray.question.take() {
            window.close_dialog_by_id(question, cx);
        }
        let (working, waiting) = self.at_work(cx);
        let Some(desk) = cx.try_global::<WindowsDesk>() else { return };
        // With the icon refused it is only minimised, and the clock goes on asking.
        self.tray.place.hides(desk, sistema::asa(window), tray::tip(working, waiting));
        if self.tray.hidden() {
            self.is_out_of_sight(cx);
        }
        self.tray.looks = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS).await;
                let goes_on = this.update(cx, |this, cx| {
                    this.tells_the_tray(cx);
                    this.tray.hidden() || this.tray.place.waits()
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// What goes with having gone to the notification area: nobody is looking, and the first time it is said.
    fn is_out_of_sight(&mut self, cx: &mut Context<Self>) {
        // What finishes is told, and nothing moves.
        self.activa = false;
        motion::in_front(false);
        if !self.memoria.told_of_tray {
            self.memoria.told_of_tray = true;
            self.guarda(cx);
            let said = t!("tray.first_time").into_owned();
            self.notice(tray::FIRST_TIME.into(), crate::NOMBRE.into(), said, cx);
        }
    }

    /// The icon's tooltip, while there is an icon; and while Windows refuses it, asking for it again.
    pub(super) fn tells_the_tray(&mut self, cx: &mut Context<Self>) {
        let was_hidden = self.tray.hidden();
        if !was_hidden && !self.tray.place.waits() {
            return;
        }
        let (working, waiting) = self.at_work(cx);
        if let Some(desk) = cx.try_global::<WindowsDesk>() {
            self.tray.place.says(desk, tray::tip(working, waiting));
        }
        if !was_hidden && self.tray.hidden() {
            self.is_out_of_sight(cx);
        }
    }

    /// The window is in front of the person again, also one that was only minimised for want of an icon.
    pub(super) fn is_back_in_front(&mut self, cx: &mut Context<Self>) {
        if let Some(desk) = cx.try_global::<WindowsDesk>() {
            self.tray.place.is_back(desk);
        }
    }

    /// The window as it was: for the icon, a notification or a second start of kiri. `in_front`: over what the person has.
    fn comes_back(&mut self, in_front: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(desk) = cx.try_global::<WindowsDesk>() else { return };
        let in_front = in_front && desk.takes_the_keyboard();
        let was_hidden = self.tray.place.shows(desk, sistema::asa(window), in_front);
        if in_front {
            window.activate_window();
        }
        if was_hidden {
            self.tray.looks = None;
            self.ventana_activa(window, cx);
            // What changed in the project was not looked at meanwhile.
            self.refresca(window, cx);
            cx.notify();
        }
    }

    fn shows_if_hidden(&mut self, in_front: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.tray.hidden() {
            self.comes_back(in_front, window, cx);
        }
    }

    /// The question before leaving: what stops or is lost, by name.
    fn asks_before_leaving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.lo_que_se_corta(cx) else { return };
        let (title, leave, stay) = match self.is_under_way(cx) {
            true => (t!("tray.quit_title"), t!("tray.quit"), t!("tray.keep_working")),
            // Nothing works: it is only what would be lost.
            false => (t!("dialog.close_title"), t!("dialog.close_ok"), t!("dialog.keep")),
        };
        let [title, detail, leave, stay] =
            [title.into_owned(), detail, leave.into_owned(), stay.into_owned()].map(SharedString::from);
        if let Some(before) = self.tray.question.take() {
            window.close_dialog_by_id(before, cx);
        }
        let this = cx.entity().downgrade();
        self.tray.question = Some(window.open_alert_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            let buttons = DialogButtonProps::default().ok_text(leave.clone()).cancel_text(stay.clone()).show_cancel(true);
            dialog.title(title.clone()).description(detail.clone()).button_props(buttons).on_ok(move |_, window, cx| {
                if this.update(cx, |this, cx| this.says_yes_to_leaving(cx)).unwrap_or(true) {
                    window.remove_window();
                }
                true
            })
        }));
    }

    /// Whether the window goes, the person having said yes: not while something cannot be saved, or files are going back.
    fn says_yes_to_leaving(&mut self, cx: &mut Context<Self>) -> bool {
        let goes = !self.se_despide(cx) && !self.files_go_back(cx);
        if goes {
            self.ends_what_is_left(cx);
        }
        goes
    }

    /// The person leaves, knowing what that cuts. The AIs' programs, and all they have opened, go with kiri, as they are
    /// tied to it. What a terminal has running is not, nor what git opens to push: they are ended here.
    pub(super) fn ends_what_is_left(&mut self, cx: &mut Context<Self>) {
        self.closed_by_the_person(cx);
        // A new version that was to go in as kiri closes goes in now.
        self.arms_the_update();
        cambios::cuts_pushes();
        for vivo in self.vivos.values() {
            if let Vivo::Terminal { ventana, .. } = vivo
                && let Some(shell) = ventana.read(cx).shell()
            {
                tray::ends_what_runs_in(shell);
            }
        }
        // Here, as the window that goes takes with it what would hear that kiri is quitting.
        if let Some(desk) = cx.try_global::<WindowsDesk>() {
            desk.gone();
        }
    }

    /// A Windows notification. A driven run only writes it down, unless its script asks to see it.
    fn notice(&mut self, tag: String, title: String, body: String, cx: &mut Context<Self>) {
        let Some(desk) = cx.try_global::<WindowsDesk>() else { return };
        desk.writes_notice(&title, &body);
        if desk.calls_the_person() {
            let (tag, title, body) = (tag.into(), title.into(), body.into());
            cx.show_system_notification(SystemNotification { tag, title, body, actions: vec![] });
        }
    }

    /// What has happened in a thread, for someone who does not have the window in front.
    pub(super) fn calls(&mut self, id: u64, what: String, window: &mut Window, cx: &mut Context<Self>) {
        let flashes = cx.try_global::<WindowsDesk>().is_some_and(WindowsDesk::calls_the_person);
        if flashes && !self.tray.hidden() {
            window.request_attention();
        }
        let title = self.titulo(id, cx);
        self.notice(id.to_string(), title, what, cx);
    }

    /// A notification has been clicked: the window, on the thread it was about.
    pub(super) fn opens_from_a_notice(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.comes_back(true, window, cx);
        if let Some(id) = tag.parse().ok().filter(|id| self.guardado(*id).is_some()) {
            self.abre_hilo(id, false, window, cx);
        }
    }

    /// The end of `/away` is told also when no change of state says it.
    pub(super) fn watches_away(&mut self, id: u64, chat: &Entity<Conversacion>, window: &mut Window, cx: &mut Context<Self>) {
        let (away, state) = {
            let chat = chat.read(cx);
            (chat.is_away(), chat.por_fuera())
        };
        let was = if away { !self.tray.away.insert(id) } else { self.tray.away.remove(&id) };
        if tray::ends_quietly(was, away, state) && !self.activa {
            self.calls(id, Estado::Lista.palabra().into_owned(), window, cx);
        }
    }

    pub(super) fn sets_on_close(&mut self, on_close: OnClose, cx: &mut Context<Self>) {
        self.memoria.on_close = on_close;
        self.guarda(cx);
    }
}
