//! The studio among the panes: it opens beside what there is, as the changes do, and goes away with the same keys. Nothing of
//! it is seen by whoever does not ask for it.

use std::path::{Path, PathBuf};

use gpui_kit::*;

use super::{Puesto, Taller};
use crate::copias::Copias;
use crate::mesa::Donde;
use crate::studio::{NewShot, Reel, SeeStudio, Studio};

impl Taller {
    fn studio_of(&self, project: &Path) -> Option<(u64, Entity<Studio>)> {
        self.mesa.huecos().find_map(|hueco| match &hueco.cosa {
            Puesto::Studio(other, studio) if other == project => Some((hueco.id, studio.clone())),
            _ => None,
        })
    }

    fn new_studio(&self, project: &Path, window: &mut Window, cx: &mut Context<Self>) -> Entity<Studio> {
        cx.new(|cx| Studio::new(project, window, cx))
    }

    /// The pane that a saved layout had.
    pub(super) fn saved_studio(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Option<Puesto> {
        let studio = self.new_studio(&project, window, cx);
        Some(Puesto::Studio(project, studio))
    }

    /// Only a build without the studio has panes to keep that are not on the table (`no_studio.rs`).
    pub(super) fn keeps_unshown_studios(&mut self, _: &App) {}

    /// The studio of that project, in front.
    fn opens_studio(&mut self, project: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Entity<Studio> {
        if let Some((hueco, studio)) = self.studio_of(&project) {
            self.enfoca(hueco, window, cx);
            return studio;
        }
        let studio = self.new_studio(&project, window, cx);
        self.pone(Puesto::Studio(project, studio.clone()), Donde::AlLado, window, cx);
        studio
    }

    pub(super) fn sees_studio(&mut self, _: &SeeStudio, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.memoria.proyecto.clone() else { return };
        let in_front = self.mesa.delante().map(|hueco| hueco.id);
        match self.studio_of(&project) {
            Some((hueco, _)) if in_front == Some(hueco) => self.quita_hueco(hueco, window, cx),
            _ => drop(self.opens_studio(project, window, cx)),
        }
    }

    /// From outside a chat, where there is no card to write it in.
    pub(super) fn writes_shot(&mut self, _: &NewShot, window: &mut Window, cx: &mut Context<Self>) {
        self.writes_shot_saying("", window, cx);
    }

    pub(super) fn writes_shot_saying(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.memoria.proyecto.clone() else { return };
        self.opens_studio(project, window, cx).update(cx, |studio, cx| studio.writes(prompt, window, cx));
    }

    /// From a chat, on the shot it says.
    pub(super) fn studio_from_a_chat(&mut self, thread: u64, shot: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.guardado(thread).map(|hilo| hilo.proyecto.clone()) else { return };
        let project = Copias::proyecto_de(&folder, cx).to_path_buf();
        let studio = self.opens_studio(project, window, cx);
        if let Some(shot) = shot {
            studio.update(cx, |studio, cx| studio.shows(shot, window, cx));
        }
    }

    /// What was being made when kiri was closed is asked for again.
    pub(super) fn wakes_the_shots(&self, cx: &mut Context<Self>) {
        for project in &self.memoria.proyectos {
            Reel::wakes(project, cx);
        }
    }
}
