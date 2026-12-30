//! The folder lock in a chat: `/freeze` and `/unfreeze`, the folder label's menu and the label that says what is locked.
//! Whether something is inside is `crate::lock`. A chat that was never locked shows and pays nothing.

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;
use rust_i18n::t;

use super::volver::Volver;
use super::{AvisoHilo, Conversacion};
use crate::guardado::HiloGuardado;
use crate::ias::{Habla, Ia};
use crate::lock::{Lock, NoLock};
use crate::motor::claude::HOOKED;
use crate::motor::{Orden, Respuesta, told};

/// Whether that AI can be held to a folder. Claude asks before each tool, whatever the mode.
pub(super) fn holds(ia: Ia) -> bool {
    ia.ficha().habla == Habla::Claude
}

impl HiloGuardado {
    /// For a conversation that starts, or goes back to before it was told, and so may know nothing of the lock: it is
    /// told with the next message.
    pub(crate) fn remind_of_lock(&mut self) {
        let folder = self.lock.as_deref().filter(|_| holds(self.ia));
        self.mudado = told::with_lock(self.mudado.take(), folder.map(Some));
    }
}

/// What was typed as the folder, without what only says it is one.
fn as_said(typed: &str) -> &str {
    typed.trim().trim_start_matches('@').trim_matches('"')
}

/// The menu of the label, and of the folder beside it.
fn lock_menu(menu: PopupMenu, chat: &WeakEntity<Conversacion>, holds: bool, locked: bool) -> PopupMenu {
    let item = |name, icon, does: fn(&mut Conversacion, &mut Context<Conversacion>)| {
        let chat = chat.clone();
        PopupMenuItem::new(name).icon(Icon::new(icon)).on_click(move |_, window, cx| {
            chat.update(cx, |this, cx| {
                does(this, cx);
                // The label it came from may be gone: the keyboard goes to the box.
                this.entrada.update(cx, |input, cx| input.focus(window, cx));
            })
            .ok();
        })
    };
    let choose = if locked { t!("lock.menu_other") } else { t!("lock.menu_lock") };
    let menu = match holds {
        true => menu.item(item(choose, IconName::FolderLock, Conversacion::pick_folder)),
        false => menu,
    };
    match locked {
        true => menu.item(item(t!("lock.menu_unlock"), IconName::LockOpen, Conversacion::unfreeze)),
        false => menu,
    }
}

impl Conversacion {
    /// The folder lock a new engine is held to, if the chat has one.
    pub(super) fn folder_lock(&self) -> Option<Lock> {
        let folder = self.hilo.lock.as_deref().filter(|_| holds(self.hilo.ia))?;
        Some(Lock::kept(&self.hilo.proyecto, folder))
    }

    /// What it can change, said to whoever has not written to it yet, if that is only a folder.
    pub(super) fn only_changes(&self) -> Option<Cow<'static, str>> {
        let folder = self.hilo.lock.as_deref().filter(|_| holds(self.hilo.ia))?;
        Some(t!("lock.can_change", folder = folder))
    }

    /// What is open holds it to something else than what is now asked for.
    pub(super) fn locked_otherwise(&self) -> bool {
        self.motor.is_some() && holds(self.hilo.ia) && self.abierta_lock != self.hilo.lock
    }

    /// A card of Lup's own that a hook is waiting on is answered no, as on stopping the turn, closing the engine or
    /// changing the lock. Returns whether there was one.
    pub(super) fn refuse_what_waits_on_the_lock(&mut self) -> bool {
        let Some(motor) = &self.motor else { return false };
        let (waiting, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.permisos).into_iter().partition(|card| card.para_contestar[HOOKED].is_string());
        self.permisos = rest.into();
        let any = !waiting.is_empty();
        for permiso in waiting {
            motor.dice(Orden::Responder { permiso, respuesta: Respuesta::No(String::new()) });
        }
        any
    }

    /// Closed, so that the next message opens it with the lock as it now is, and with `/away`'s limits if it is on.
    pub(super) fn drop_if_locked_otherwise(&mut self) {
        if self.locked_otherwise() || self.lacks_away_limits() {
            self.suelta_el_motor();
            self.de_fondo.clear();
            self.permisos.clear();
        }
    }

    /// Nothing of its own is going that closing it would cut.
    fn can_let_go(&self) -> bool {
        !self.ocupada() && self.de_camino.vacio() && self.agentes.en_corto().is_none()
    }

    /// Lets the engine go as soon as that cuts nothing: the lock holds from then on. Who follows it from the phone is
    /// not here to open it again.
    pub(super) fn lock_takes_hold(&mut self, cx: &mut Context<Self>) {
        // `/away` too, if closing it cuts nothing it left running.
        let away = self.lacks_away_limits() && self.de_fondo.is_empty();
        if !(self.locked_otherwise() || away) || !self.can_let_go() {
            return;
        }
        let on_phone = self.sigue_en_el_movil();
        self.suelta_el_motor();
        if on_phone {
            self.arranca(cx);
        }
    }

    /// `/freeze`, with what was typed behind it.
    pub(super) fn freeze(&mut self, typed: &str, cx: &mut Context<Self>) {
        if !holds(self.hilo.ia) {
            return self.say_of_the_lock(t!("lock.cant_ai", ai = self.hilo.ia.nombre()).into_owned(), false, cx);
        }
        if typed.is_empty() {
            return match &self.hilo.lock {
                Some(folder) => self.say_of_the_lock(t!("lock.already", folder = folder).into_owned(), false, cx),
                None => self.pick_folder(cx),
            };
        }
        self.lock_to(typed, cx);
    }

    fn lock_to(&mut self, typed: &str, cx: &mut Context<Self>) {
        match Lock::new(&self.hilo.proyecto, typed) {
            Ok(lock) => self.set_lock(Some(lock.folder().to_string()), cx),
            Err(why) => {
                let name = as_said(typed);
                let said = match why {
                    NoLock::Missing => t!("lock.missing", name = name),
                    NoLock::Outside => t!("lock.outside", name = name),
                    NoLock::Project => t!("lock.project"),
                    NoLock::File => t!("lock.file", name = name),
                };
                self.say_of_the_lock(said.into_owned(), true, cx);
            }
        }
    }

    /// The system's window to choose a folder.
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        // It would come out on the screen of whoever is running the tests.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("lock.pick").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asks.await else { return };
            let Some(path) = paths.first() else { return };
            let path = path.to_string_lossy().into_owned();
            this.update(cx, |this, cx| this.lock_to(&path, cx)).ok();
        })
        .detach();
    }

    pub(super) fn unfreeze(&mut self, cx: &mut Context<Self>) {
        match self.hilo.lock {
            Some(_) => self.set_lock(None, cx),
            None => self.say_of_the_lock(t!("lock.not_locked").into_owned(), false, cx),
        }
    }

    fn set_lock(&mut self, folder: Option<String>, cx: &mut Context<Self>) {
        if self.hilo.lock == folder {
            if let Some(folder) = &folder {
                self.say_of_the_lock(t!("lock.already", folder = folder).into_owned(), false, cx);
            }
            return;
        }
        self.hilo.lock = folder.clone();
        // It asked about the lock as it was.
        if self.refuse_what_waits_on_the_lock() {
            self.siguiente_permiso(cx);
        }
        // An AI that was never held to it has nothing to be told.
        if holds(self.hilo.ia) {
            // One that was never spoken to cannot have thought it was locked.
            let spoken = self.hilo.sesion.is_some() || self.hilo.mensajes > 0;
            let now = folder.as_deref().map(Some).or(spoken.then_some(None));
            self.hilo.mudado = told::with_lock(self.hilo.mudado.take(), now);
        }
        let at_once = self.can_let_go();
        self.lock_takes_hold(cx);
        let said = match (&folder, at_once) {
            (Some(folder), true) => t!("lock.locked_now", folder = folder),
            (Some(folder), false) => t!("lock.locked_next", folder = folder),
            (None, true) => t!("lock.unlocked_now"),
            (None, false) => t!("lock.unlocked_next"),
        };
        let closes = match !at_once && !self.de_fondo.is_empty() {
            true => format!(" {}", t!("chat.pay.closes_background")),
            false => String::new(),
        };
        // With an AI that cannot be held, taking it away only takes the label away.
        if holds(self.hilo.ia) {
            self.say_of_the_lock(format!("{said}{closes}"), false, cx);
        }
        cx.emit(AvisoHilo::Cambia);
        cx.notify();
    }

    /// One line by the box, which is not part of the chat.
    fn say_of_the_lock(&mut self, what: String, wrong: bool, cx: &mut Context<Self>) {
        // While files are going back, that line is the only thing that says so.
        if !matches!(self.volver, Volver::EnEllo(_)) {
            self.volver = Volver::Dice { que: what, mal: wrong };
        }
        cx.notify();
    }

    /// The right click on the folder label. With an AI that cannot be held, the label stays as it was.
    pub(super) fn with_lock_menu(&self, folder: Div, cx: &mut Context<Self>) -> AnyElement {
        if !holds(self.hilo.ia) {
            return folder.into_any_element();
        }
        let (chat, locked) = (cx.weak_entity(), self.hilo.lock.is_some());
        folder.context_menu(move |menu, _, _| lock_menu(menu, &chat, true, locked)).into_any_element()
    }

    /// "Only src/studio", beside the folder, with its menu. Nothing, in a chat that is not locked.
    pub(super) fn lock_label(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        /// The lock alone, when there is no room for more.
        const LEAST: Pixels = px(30.);
        let folder = self.hilo.lock.as_deref()?;
        let holds = holds(self.hilo.ia);
        let (text, explains, icon) = if !holds {
            let ai = self.hilo.ia.nombre();
            (t!("lock.label_off"), t!("lock.tip_off", ai = ai, folder = folder), IconName::LockOpen)
        } else if self.locked_otherwise() {
            (t!("lock.label", folder = folder), t!("lock.tip_next", folder = folder), IconName::Lock)
        } else {
            (t!("lock.label", folder = folder), t!("lock.tip", folder = folder), IconName::Lock)
        };
        // In a narrow column the icon says it, and the rest on coming near.
        let room = self.hueco.is_none_or(|room| room.size.width > px(520.));
        let chat = cx.weak_entity();
        let mut button = Button::new("lock")
            .ghost()
            .small()
            .flex_initial()
            .min_w(LEAST)
            .icon(Icon::new(icon))
            .tooltip(explains.clone().into_owned())
            .accessibility_label(explains.into_owned());
        if room {
            button = button.child(div().max_w(px(220.)).truncate().child(text.into_owned()));
        }
        // It gives way before the folder, the mode and the model.
        button.style().flex_shrink = Some(60.);
        let menu = button.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| lock_menu(menu, &chat, holds, true));
        Some(menu.into_any_element())
    }
}
