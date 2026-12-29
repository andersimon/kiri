//! The images of a chat: which there are, in order, and opening one large.

use std::path::PathBuf;

use gpui_kit::component::StyledExt as _;
use gpui_kit::*;
use rust_i18n::t;

use super::enlaces::named_images;
use super::{Adjunto, Conversacion};
use super::pasos::imagen::{DeDonde, es_dibujo, es_imagen};
use crate::charla::{Paso, Pieza, Toque};
use crate::kept::{self, Picture};
use crate::local;
use crate::motor::{Aparte, Suceso};
use crate::tema::ConTintes as _;
use crate::motor::herramienta::{Clase, describe, nombre_de_archivo};
use crate::motor::texto;
use crate::viewer::{Shown, Source, Viewer, ViewerEvent};

/// Where an image of the chat is read from, by the name it goes by in the chat: that of its small one.
pub(super) struct Of {
    pub key: String,
    pub name: String,
    pub from: Source,
}

/// The small frames an answer has under it, at most.
const SHOWN: usize = 6;

/// Writes down the images a tool has answered with, its own or an agent's.
pub(super) fn write_down(event: &Suceso) {
    match event {
        Suceso::Pictures { pictures, .. } => pictures.iter().for_each(|picture| _ = kept::keep(picture)),
        Suceso::Aparte { que: Aparte::Hace(event), .. } => write_down(event),
        _ => {}
    }
}

fn result_key(id: &str, n: usize) -> String {
    format!("result:{id}:{n}")
}

fn named_key(ix: usize, n: usize) -> String {
    format!("named:{ix}:{n}")
}

fn sent_key(ix: usize, n: usize) -> String {
    format!("sent:{ix}:{n}")
}

impl Conversacion {
    /// The ones a step shows.
    fn of_step(&self, paso: &Paso) -> Option<Of> {
        let path = match texto(&paso.entrada, "file_path") {
            "" => texto(&paso.entrada, "notebook_path"),
            path => path,
        };
        let done = paso.resultado.as_ref().is_some_and(|end| !end.error);
        let name = nombre_de_archivo(path).to_string();
        let key = paso.id.clone();
        match describe(&paso.nombre, &paso.entrada).clase {
            Clase::Lectura if done && es_imagen(path) => {
                Some(Of { key, name, from: Source::File(self.hilo.proyecto.join(path)) })
            }
            Clase::Edicion if done && es_dibujo(path) && !texto(&paso.entrada, "content").is_empty() => {
                Some(Of { key, name, from: Source::Drawing(texto(&paso.entrada, "content").into()) })
            }
            _ => None,
        }
    }

    /// All those of what is on screen, in the order they are read.
    fn images(&self) -> Vec<Of> {
        let mut all = vec![];
        for (ix, piece) in self.la_charla().piezas.iter().enumerate() {
            match piece {
                Pieza::Persona { kept, .. } => all.extend(kept.iter().enumerate().filter_map(|(n, name)| {
                    let path = kept::path(name).filter(|path| path.is_file())?;
                    let name = t!("chat.one_image").into_owned();
                    Some(Of { key: sent_key(ix, n), name, from: Source::Kept(path) })
                })),
                Pieza::Paso(paso) => match self.of_step(paso) {
                    Some(image) => all.push(image),
                    None => all.extend(paso.kept.iter().enumerate().filter_map(|(n, name)| {
                        let path = kept::path(name).filter(|path| path.is_file())?;
                        let name = t!("chat.one_image").into_owned();
                        Some(Of { key: result_key(&paso.id, n), name, from: Source::Kept(path) })
                    })),
                },
                Pieza::Respuesta { texto, acabada: true } => {
                    all.extend(self.named_in(texto).into_iter().enumerate().map(|(n, path)| {
                        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        Of { key: named_key(ix, n), name, from: Source::File(path) }
                    }));
                }
                _ => {}
            }
        }
        all
    }

    /// The small ones of what a tool answered with. A step that shows its own file has that one already.
    pub(super) fn result_frames(&mut self, ix: usize, paso: &Paso, cx: &mut Context<Self>) -> Option<Div> {
        if paso.kept.is_empty() || self.of_step(paso).is_some() {
            return None;
        }
        let mut frames = vec![];
        for (n, name) in paso.kept.iter().enumerate() {
            let Some(path) = kept::path(name).filter(|path| path.is_file()) else { continue };
            let key = result_key(&paso.id, n);
            if let Some(mini) = self.miniatura(ix, &key, |_| DeDonde::Archivo(path), cx) {
                frames.push(self.frame(&key, &t!("chat.one_image"), &mini, cx));
            }
        }
        (!frames.is_empty()).then(|| div().h_flex().flex_wrap().items_end().gap_2().children(frames))
    }

    /// The image files an answer names that are there and may be looked at, each once.
    fn named_in(&self, answer: &str) -> Vec<PathBuf> {
        let mut all = vec![];
        for named in named_images(answer) {
            let Some(path) = local::file(&self.hilo.proyecto, &named) else { continue };
            if !all.contains(&path) {
                all.push(path);
            }
        }
        all
    }

    /// The small frames under an answer: six at most, and how many more there are.
    pub(super) fn named_frames(&mut self, ix: usize, answer: &str, cx: &mut Context<Self>) -> Option<Div> {
        let known = self.los_textos().get(&ix).and_then(|written| written.named.clone());
        let paths = known.unwrap_or_else(|| {
            let found = self.named_in(answer);
            if let Some(written) = self.los_textos().get_mut(&ix) {
                written.named = Some(found.clone());
            }
            found
        });
        if paths.is_empty() {
            return None;
        }
        let mut frames = vec![];
        for (n, path) in paths.iter().take(SHOWN).enumerate() {
            let key = named_key(ix, n);
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(mini) = self.miniatura(ix, &key, |_| DeDonde::Archivo(path.clone()), cx) {
                frames.push(self.frame(&key, &name, &mini, cx));
            }
        }
        let more = paths.len().saturating_sub(SHOWN);
        let faint = cx.t().lana_tenue();
        let more = (more > 0).then(|| div().text_sm().text_color(faint).child(t!("chat.more_images", count = more).into_owned()));
        Some(div().h_flex().flex_wrap().items_end().gap_2().py_1().children(frames).children(more))
    }

    /// Writes down what the person has just sent, for the chat to go on showing it.
    pub(super) fn keep_sent(&mut self, at: Toque, attached: &[Adjunto]) {
        let names = attached.iter().filter_map(|one| Picture::new(one.0.bytes())).filter_map(|one| kept::keep(&one));
        let names = names.collect();
        self.charla.keeps(at, names);
    }

    /// The small ones of a message of the person, and how many of them there are still to be seen.
    pub(super) fn sent_frames(&mut self, ix: usize, names: &[String], cx: &mut Context<Self>) -> (Vec<Stateful<Div>>, usize) {
        let mut frames = vec![];
        let mut there = 0;
        for (n, name) in names.iter().enumerate() {
            let Some(path) = kept::path(name).filter(|path| path.is_file()) else { continue };
            there += 1;
            let key = sent_key(ix, n);
            if let Some(mini) = self.miniatura(ix, &key, |_| DeDonde::Archivo(path), cx) {
                frames.push(self.frame(&key, &t!("chat.one_image"), &mini, cx));
            }
        }
        (frames, there)
    }

    /// Opens large the one that goes by that key.
    pub(super) fn see(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let images = self.images();
        let Some(at) = images.iter().position(|image| image.key == key) else { return };
        let shown = images
            .into_iter()
            .map(|image| {
                let small = self.miniaturas.0.get(&image.key).and_then(Option::as_ref);
                let small = small.map(|small| (small.imagen.clone(), small.mide));
                Shown { name: image.name.into(), from: image.from, small }
            })
            .collect();
        self.show_viewer(shown, at, window, cx);
    }

    pub(super) fn show_viewer(&mut self, shown: Vec<Shown>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = cx.new(|cx| Viewer::new(shown, at, window, cx));
        let hears = cx.subscribe_in(&viewer, window, |this, viewer, event, window, cx| {
            viewer.update(cx, |viewer, cx| viewer.leave(window, cx));
            this.viewer = None;
            // The `Esc` that closed it, held down, is not one of the two that stop the AI.
            this.tecla.nueva(std::time::Instant::now());
            this.armed.disarm();
            if let ViewerEvent::OpenInPane(path) = event {
                cx.emit(super::AvisoHilo::Archivo(path.clone(), None));
            }
            cx.notify();
        });
        self.viewer = Some((viewer, hears));
        cx.notify();
    }
}
