//! The one clock that looks for chats that have been idle long enough for their AI to be closed
//! (`conversacion/rest.rs`). It only repaints when it has closed one, to say so, and with no AI open it does nothing.

use gpui_kit::*;

use super::{Taller, Vivo};
use crate::conversacion::looks_every;

impl Taller {
    pub(super) fn watches_idle_chats(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(looks_every()).await;
                if this.update(cx, |this, cx| this.looks_for_idle_chats(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn looks_for_idle_chats(&mut self, cx: &mut Context<Self>) {
        let mut closed = false;
        for (id, alive) in &self.vivos {
            let Vivo::Charla(chat) = alive else { continue };
            if chat.read(cx).has_engine() {
                let (on_the_table, on_the_phone) = (self.hueco_de(*id).is_some(), self.movil.follows(*id));
                closed |= chat.update(cx, |chat, cx| {
                    chat.looks_for_rest(on_the_table, on_the_phone, cx);
                    !chat.has_engine()
                });
            }
        }
        // The header of its panel and the rail say that it hibernates.
        if closed {
            cx.notify();
        }
    }
}
