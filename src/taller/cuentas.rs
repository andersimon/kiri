//! The "Agents" window over everything: from it, or from a chat, an AI is installed, signed in to or updated. Its second
//! tab holds the keys and the local models, opened from Settings, `Ctrl K` or where the model is chosen.

use std::time::Duration;

use gpui_kit::*;
use rust_i18n::t;

use super::{Taller, Vivo};
use crate::cuentas::{AvisoPanel, Cuentas, Panel, Paso, Tab};
use crate::ias::{Ia, Instaladas};

/// Lo que tarda en cerrarse del todo el programa de una IA al soltarla: en uso, Windows no deja cambiarlo.
const SE_CIERRA: Duration = Duration::from_millis(2_500);
/// Al abrir kiri hay cosas más urgentes que mirar si se ha entrado.
const SIN_PRISA: Duration = Duration::from_secs(3);

impl Taller {
    /// Con `ia`, ya desplegada; y con `paso`, empezándolo.
    pub(super) fn abre_tus_ias(&mut self, ia: Option<Ia>, paso: Option<Paso>, window: &mut Window, cx: &mut Context<Self>) {
        let panel = cx.new(|cx| Panel::nuevo(ia, window, cx));
        let oye = cx.subscribe_in(&panel, window, |este, _, aviso, window, cx| match aviso {
            AvisoPanel::Pide(ia, paso) => este.da_el_paso(*ia, *paso, cx),
            AvisoPanel::Usa(ia) => {
                (este.tus_ias, este.ayuda) = (None, None);
                este.hilo_nuevo(window, cx);
                este.el_lanzador(window, cx).update(cx, |lanzador, cx| lanzador.solo_con(*ia, cx));
            }
            AvisoPanel::UseClaudeAccount(account) => {
                // Kept in kiri's own settings, keyed by project, never inside the repository.
                este.set_project_account(account, cx);
            }
            AvisoPanel::Cierra => {
                este.tus_ias = None;
                cx.notify();
                // It may have been opened from the writing help, which is still there under it.
                match &este.ayuda {
                    Some((panel, _)) => panel.focus_handle(cx).focus(window, cx),
                    None => este.vuelve(window, cx),
                }
            }
        });
        self.tus_ias = Some((panel, oye));
        // Si hace falta instalar algo más, antes se cuenta.
        let sin_preguntar = |ia: Ia| !(ia.pide_node() && Instaladas::npm(cx).is_none());
        if let (Some(ia), Some(paso)) = (ia, paso)
            && (paso != Paso::Instala || sin_preguntar(ia))
        {
            self.da_el_paso(ia, paso, cx);
        }
        cx.notify();
    }

    /// Saves a named Claude account as the current project's default, without touching the repository.
    pub(super) fn set_project_account(&mut self, account: &str, cx: &mut Context<Self>) {
        let Some(project) = self.memoria.proyecto.clone() else { return };
        self.memoria.set_project_account(&project, Some(account));
        // Threads not started yet pick it up; a new chat in this project opens with it.
        self.guarda(cx);
        cx.notify();
    }

    /// The same window, on the tab of the keys and the local models.
    pub(super) fn abre_las_claves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.abre_tus_ias(None, None, window, cx);
        if let Some((panel, _)) = &self.tus_ias {
            panel.clone().update(cx, |panel, cx| panel.show(Tab::Keys, window, cx));
        }
    }

    pub(super) fn da_el_paso(&mut self, ia: Ia, paso: Paso, cx: &mut Context<Self>) {
        // Lo que ha fallado se quita de en medio para volver a probar.
        if Cuentas::gestion(ia, cx).is_some_and(|gestion| gestion.fallo.is_some()) {
            Cuentas::cancela(ia, cx);
        }
        match paso {
            Paso::PonAlDia => self.pon_al_dia(ia, cx),
            paso => Cuentas::empieza(ia, paso, cx),
        }
    }

    /// Antes hay que cerrarla en todos los chats, y a la que está trabajando no se la corta.
    fn pon_al_dia(&mut self, ia: Ia, cx: &mut Context<Self>) {
        let charlas = self.vivos.values().filter_map(|vivo| if let Vivo::Charla(charla) = vivo { Some(charla.clone()) } else { None });
        let suyas: Vec<_> = charlas.filter(|charla| charla.read(cx).hilo.ia == ia).collect();
        if suyas.iter().any(|charla| charla.read(cx).ocupada()) {
            return Cuentas::no_puede(ia, Paso::PonAlDia, t!("accounts.busy_in_chat").into_owned(), cx);
        }
        let abiertas = suyas.iter().filter(|charla| charla.update(cx, |charla, _| charla.descansa())).count();
        Cuentas::pon_al_dia(ia, if abiertas > 0 { SE_CIERRA } else { Duration::ZERO }, cx);
    }

    /// Al abrir kiri, y sin prisa: en cuáles se ha entrado y de cuáles hay una más nueva.
    pub(super) fn mira_las_cuentas(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |este, cx| {
            while !cx.update(|cx| Instaladas::se_sabe(cx)) {
                cx.background_executor().timer(Duration::from_millis(500)).await;
            }
            cx.background_executor().timer(SIN_PRISA).await;
            este.update(cx, |_, cx| {
                Cuentas::pregunta_quien_esta(cx);
                Cuentas::mira_si_hay_nuevas(cx);
            })
            .ok();
        })
        .detach();
    }
}
