//! In a build without the `studio` feature there is no `/video` (`shot.rs`): these do nothing, so what is written goes to
//! the AI like anything else.

use std::convert::Infallible;

use gpui_kit::*;

use super::Conversacion;
use crate::studio::NewShot;

/// There is never a card open.
pub(super) type OpenCard = Option<Infallible>;

pub fn video_order(_: &str) -> Option<&str> {
    None
}

impl Conversacion {
    pub(super) fn takes_for_the_studio(&mut self, _: &str, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    pub(super) fn new_shot(&mut self, _: &NewShot, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn brings_back_its_card(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn is_in_card(&self, _: &Window, _: &App) -> bool {
        self.shot_card.is_some()
    }

    pub(super) fn leaves_card(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn shot_above_the_box(&self, _: &mut Context<Self>) -> Option<Empty> {
        None
    }
}
