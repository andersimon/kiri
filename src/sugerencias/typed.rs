//! The grey of one box while it is typed in: whether it is there, and putting it in. The rules are in `ahead.rs`.

use std::path::Path;

use gpui_kit::component::input::TextareaState;
use gpui_kit::*;

use super::ahead::Sent;
use super::{Gris, Sugerencias};
use crate::ayuda::Ayuda;

#[derive(Default)]
pub struct Typed {
    /// What was written when Esc took the grey away: it stays away until that changes.
    muted: Option<SharedString>,
}

impl Typed {
    /// The text has changed.
    pub fn changed(&mut self) {
        self.muted = None;
    }

    /// The grey to draw, if it is due: with the cursor at the very end of one line, and nothing else showing there.
    pub fn grey(
        &self,
        entrada: &Entity<TextareaState>,
        sugerencias: &Entity<Sugerencias>,
        project: &Path,
        window: &Window,
        cx: &App,
    ) -> Option<SharedString> {
        let typing = entrada.focus_handle(cx).is_focused(window);
        let state = entrada.read(cx);
        let written = state.value();
        let at_the_end = state.cursor() == written.len() && state.selected_range().is_empty();
        if !typing || !at_the_end || state.is_composing() || written.contains('\n') {
            return None;
        }
        let off = !Ayuda::puesta(cx).type_ahead || self.muted.as_ref() == Some(&written);
        if off || sugerencias.read(cx).ocupa(window, cx) {
            return None;
        }
        let rest = cx.try_global::<Sent>()?.offer(&written, project)?;
        Some(rest.to_string().into())
    }

    /// Esc: that grey away until the text changes. Returns whether there was one to be seen.
    pub fn hide(
        &mut self,
        grey: Option<SharedString>,
        entrada: &Entity<TextareaState>,
        window: &mut Window,
        cx: &App,
    ) -> bool {
        let seen = grey.is_some_and(|grey| Gris::fits(entrada, &grey, window, cx));
        if seen {
            self.muted = Some(entrada.read(cx).value());
        }
        seen
    }
}

/// Puts some of the grey after what is typed, which is not touched. With no room to see it, nothing is taken.
pub fn take(
    text: &str,
    entrada: &Entity<TextareaState>,
    sugerencias: &Entity<Sugerencias>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !Gris::fits(entrada, &text.to_string().into(), window, cx) {
        return false;
    }
    entrada.update(cx, |entrada, cx| entrada.insert(text.to_string(), window, cx));
    // What was taken may end like a name: the list is for what is typed by hand.
    sugerencias.update(cx, |list, cx| list.calla(cx));
    true
}
