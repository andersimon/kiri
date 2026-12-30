//! In a build without the `studio` feature, what `studio.rs` does is done by nothing. A saved layout that had the studio's
//! pane opens without it, and is saved with it still there, at the end, so that a build with the studio finds it.

use std::path::PathBuf;

use gpui_kit::*;

use super::{Puesto, Taller};
use crate::guardado::HuecoGuardado;
use crate::studio::{NewShot, SeeStudio};

/// The projects whose studio was on the table in what was saved.
#[derive(Default)]
struct Unshown(Vec<PathBuf>);

impl Global for Unshown {}

impl Taller {
    pub(super) fn saved_studio(&mut self, project: PathBuf, _: &mut Window, cx: &mut Context<Self>) -> Option<Puesto> {
        cx.default_global::<Unshown>().0.push(project);
        None
    }

    pub(super) fn keeps_unshown_studios(&mut self, cx: &App) {
        let unshown = cx.try_global::<Unshown>().into_iter().flat_map(|unshown| &unshown.0);
        self.memoria.mesa.extend(unshown.map(|project| vec![HuecoGuardado::Studio(project.clone())]));
    }

    pub(super) fn sees_studio(&mut self, _: &SeeStudio, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn writes_shot(&mut self, _: &NewShot, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn writes_shot_saying(&mut self, _: &str, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn studio_from_a_chat(&mut self, _: u64, _: Option<&str>, _: &mut Window, _: &mut Context<Self>) {}

    pub(super) fn wakes_the_shots(&self, _: &mut Context<Self>) {}
}
