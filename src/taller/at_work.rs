//! Taking up, on opening, the chats that were at work when kiri went away (`handoff/at_work.rs`), and saying that it was
//! the person who closed it. What each chat does is in `conversacion/at_work.rs`.

use std::time::Duration;

use gpui_kit::*;

use super::after_restart::opened_and_ready;
use super::{Taller, Vivo};
use crate::guardado;
use crate::handoff::at_work::{Book, goal_of};
use crate::piezas::ahora;

impl Taller {
    /// `named`: the chats `after-restart.json` tells, which get nothing else.
    pub(super) fn picks_up_what_was_cut(&mut self, named: &[u64], window: &mut Window, cx: &mut Context<Self>) {
        if !cx.has_global::<Book>() {
            return;
        }
        let site = guardado::sitio();
        let chat = |thread| {
            let hilo = self.guardado(thread).filter(|hilo| hilo.ia.conversa())?;
            // A chat with a persisted limit wait left before a restart is also taken up, so the one-shot
            // carry-on still happens after the reset.
            Some((hilo.cuando, hilo.clave_de.is_some() || crate::taller::carry::pending_limit_resume(hilo).is_some()))
        };
        let goal_there = |thread| goal_of(&site, thread).is_some();
        let go_on = cx.update_global::<Book, _>(|book, _| book.opens(chat, named, goal_there, ahora()));
        // A script that drives the window can make the wait long enough to do something first.
        let slow = std::env::var("KIRI_SLOW_TAKE_UP").ok().filter(|_| cfg!(feature = "manejo"));
        let slow = slow.and_then(|time| time.parse().ok()).map(Duration::from_millis);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(slow) = slow {
                cx.background_executor().timer(slow).await;
            }
            for thread in go_on {
                let Some(chat) = opened_and_ready(&this, thread, cx).await else { continue };
                chat.update(cx, |chat, cx| chat.takes_up_what_was_cut(cx));
            }
        })
        .detach();
    }

    /// The person has closed kiri, knowing what that cuts: nothing of it goes on by itself the next time.
    pub(super) fn closed_by_the_person(&mut self, cx: &mut Context<Self>) {
        for alive in self.vivos.values() {
            if let Vivo::Charla(chat) = alive {
                chat.update(cx, |chat, cx| chat.is_left_by_the_person(cx));
            }
        }
        if cx.has_global::<Book>() {
            cx.update_global::<Book, _>(|book, _| book.closed_by_the_person());
        }
    }
}
