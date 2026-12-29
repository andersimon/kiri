//! The images of a chat: which there are, in order, and opening one large.

use gpui_kit::*;

use super::Conversacion;
use super::pasos::imagen::{es_dibujo, es_imagen};
use crate::charla::{Paso, Pieza};
use crate::motor::herramienta::{Clase, describe, nombre_de_archivo};
use crate::motor::texto;
use crate::viewer::{Shown, Source, Viewer, ViewerEvent};

/// Where an image of the chat is read from, by the name it goes by in the chat: that of its small one.
pub(super) struct Of {
    pub key: String,
    pub name: String,
    pub from: Source,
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
        let pieces = self.la_charla().piezas.iter();
        pieces
            .filter_map(|piece| match piece {
                Pieza::Paso(paso) => self.of_step(paso),
                _ => None,
            })
            .collect()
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
