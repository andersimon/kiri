//! Buscar en lo que se dijo: en qué conversaciones se busca, y abrir la que se elige por el mensaje que es.

use gpui_kit::{AppContext as _, BorrowAppContext as _, Context, Window};

use super::{Taller, Vivo};
use crate::copias::{Copia, Copias};
use crate::dicho::{self, De, Hallazgo};
use crate::hilo::Estado;
use crate::guardado::HiloGuardado;
use crate::paleta::LoDicho;
use crate::sugerencias::ahead::Sent;

impl Taller {
    /// What was sent before, for the grey that finishes what is typed. It is read once, behind the window.
    pub(super) fn reads_what_was_sent(&self, cx: &mut Context<Self>) {
        let threads = self.memoria.hilos.iter().map(|hilo| (hilo.clone(), Estado::Duerme)).collect();
        let copies = Copias::todas(cx).to_vec();
        let folders = copies.iter().map(Copia::carpeta);
        let projects: Vec<_> = self.memoria.proyectos.iter().cloned().chain(folders).collect();
        let read = cx.background_spawn(async move {
            let mut before = Sent::default();
            for said in dicho::sent(threads, &projects) {
                // What was said in a copy of a project is of that project.
                let copy = copies.iter().find(|copy| said.project.starts_with(&copy.raiz));
                before.before(copy.map_or(&said.project, |copy| &copy.proyecto), &said.text);
            }
            before
        });
        cx.spawn(async move |_, cx| {
            let before = read.await;
            cx.update(|cx| {
                cx.default_global::<Sent>();
                cx.update_global(|sent: &mut Sent, _| sent.older(before));
            });
        })
        .detach();
    }

    pub(super) fn donde_buscar(&self, cx: &Context<Self>) -> LoDicho {
        let como_se_ve = |hilo: &HiloGuardado| {
            let hilo = HiloGuardado { titulo: self.titulo(hilo.id, cx), ..hilo.clone() };
            let estado = self.estado(hilo.id, cx);
            (hilo, estado)
        };
        let hilos = self.memoria.hilos.iter().map(como_se_ve).collect();
        // En una copia queda lo que se habló antes de empezar de nuevo.
        let copias = Copias::todas(cx).iter().map(Copia::carpeta);
        LoDicho::en(self.leido.clone(), hilos, self.memoria.proyectos.iter().cloned().chain(copias).collect())
    }

    pub(super) fn abre_lo_dicho(&mut self, hallado: &Hallazgo, window: &mut Window, cx: &mut Context<Self>) {
        let id = match &hallado.fuente.de {
            De::Hilo(id) => {
                self.abre_hilo(*id, false, window, cx);
                *id
            }
            De::Suelta { proyecto, vieja } => self.sigue_en(proyecto.clone(), vieja, window, cx),
        };
        if let Some(Vivo::Charla(charla)) = self.vivos.get(&id) {
            charla.clone().update(cx, |charla, cx| charla.ve_a(hallado.sitio.clone(), cx));
        }
    }
}
