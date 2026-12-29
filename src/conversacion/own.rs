//! What a chat does with the commands of Lup's own (`own_commands`). Nothing here reaches its AI or goes into what was said.

use gpui_kit::*;
use rust_i18n::t;

use super::{Conversacion, FocusView};
use super::volver::Volver;
use crate::own_commands::Own;

impl Conversacion {
    /// Does it at once, whether or not the AI is working.
    pub fn run_own(&mut self, own: Own, cx: &mut Context<Self>) {
        match own {
            // For the whole app: every open chat hears of it, and the workshop keeps it.
            Own::Focus => FocusView::switch(cx),
            // A line by the box, which is not part of the chat.
            Own::Freeze(_) | Own::Unfreeze => {
                self.volver = Volver::Dice { que: t!("own.freeze_not_yet").into_owned(), mal: false };
                cx.notify();
            }
        }
    }
}
