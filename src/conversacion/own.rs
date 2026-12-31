//! What a chat does with the commands of kiri's own (`own_commands`). Nothing here reaches its AI or goes into what was said.

use gpui_kit::*;

use super::{Conversacion, FocusView};
use crate::own_commands::Own;

impl Conversacion {
    /// Does it at once, whether or not the AI is working.
    pub fn run_own(&mut self, own: Own, cx: &mut Context<Self>) {
        match own {
            // For the whole app: every open chat hears of it, and the workshop keeps it.
            Own::Focus => FocusView::switch(cx),
            Own::Freeze(typed) => self.freeze(&typed, cx),
            Own::Unfreeze => self.unfreeze(cx),
            Own::Away(typed) => self.away_command(&typed, cx),
        }
    }
}
