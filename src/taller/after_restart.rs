//! Taking up, on opening, what Lup was asked to before it was closed (`handoff/after_restart.rs`): once the chats on the
//! table are back, those it names are opened and each is told its part.

use std::time::Duration;

use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::guardado;
use crate::handoff::after_restart::{self, Order, Why};
use crate::ias::Instaladas;
use crate::piezas::ahora;

/// How often, and how many times, it is looked whether a chat can be told anything yet: a minute in all.
const LOOKS: Duration = Duration::from_millis(200);
const TIMES: u32 = 300;

impl Taller {
    pub(super) fn picks_up_after_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = match after_restart::take(&guardado::sitio(), ahora()) {
            None => return,
            Some(Ok(asked)) => asked,
            Some(Err(why)) => {
                let why = match why {
                    Why::NotPutAway => t!("restart.not_put_away"),
                    Why::Unreadable => t!("restart.unreadable"),
                    Why::TooOld => t!("restart.too_old"),
                };
                return self.says_of_restart(why.into_owned(), cx);
            }
        };
        let orders = after_restart::orders(asked, |thread| {
            self.guardado(thread).filter(|hilo| hilo.ia.conversa()).map(|hilo| hilo.clave_de.is_some())
        });
        cx.spawn_in(window, async move |this, cx| {
            for (thread, order) in orders {
                if order == Order::Unknown {
                    let said = t!("restart.no_chat", id = thread).into_owned();
                    this.update(cx, |this, cx| this.says_of_restart(said, cx)).ok();
                    continue;
                }
                let opened = this.update_in(cx, |this, window, cx| {
                    this.abre_hilo(thread, true, window, cx);
                    match this.vivos.get(&thread) {
                        Some(Vivo::Charla(chat)) => Some(chat.clone()),
                        _ => None,
                    }
                });
                let Ok(Some(chat)) = opened else { continue };
                // Which AIs are on this computer is looked at apart, and so is what was said in the chat.
                for _ in 0..TIMES {
                    let ready = chat.update(cx, |chat, cx| Instaladas::se_sabe(cx) && chat.is_ready_after_restart(cx));
                    if ready {
                        break;
                    }
                    cx.background_executor().timer(LOOKS).await;
                }
                chat.update(cx, |chat, cx| chat.picks_up(order, cx));
            }
        })
        .detach();
    }

    /// On the screen until it is closed, and in the log.
    fn says_of_restart(&mut self, said: String, cx: &mut Context<Self>) {
        eprintln!("{said}");
        self.avisa(Notification::error(said).autohide(false), cx);
    }
}
