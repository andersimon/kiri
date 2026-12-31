//! kiri: un sitio para trabajar con muchas IA a la vez.
#![recursion_limit = "512"]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agentes;
mod arbol;
mod archivo;
mod ayuda;
mod cambios;
mod capas;
mod charla;
mod chassis;
mod claves;
mod conversacion;
mod dicho;
mod disco;
mod discord;
mod copias;
mod crew;
mod cuentas;
mod motion;
mod enlace;
mod esfuerzo;
mod esquema;
mod flotante;
mod gasto;
mod guardado;
mod handoff;
mod hilo;
mod historial;
mod i18n;
mod ias;
mod lanzador;
mod listas;
mod lleno;
mod logos;
mod kept;
mod local;
mod lock;
mod brand;
mod marcar;
mod mascot;
mod memory;
mod mesa;
mod modelos;
mod motor;
mod own_commands;
mod paleta;
mod papelera;
mod pestanas;
mod picture;
mod piezas;
mod rastreo;
mod repo;
mod selector;
mod sistema;
mod startup;
#[cfg_attr(not(feature = "studio"), path = "no_studio.rs")]
mod studio;
mod sugerencias;
mod taller;
mod tema;
mod terminal;
mod tray;
mod trust;
mod tu_sistema;
mod under_way;
mod updates;
mod ventana;
mod viewer;
mod volver;

use std::path::PathBuf;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::cambios::{Revision, Turnos};
use crate::capas::Capas;
use crate::copias::Copias;
use crate::guardado::Cuaderno;
use crate::handoff::at_work::Book;
use crate::taller::Taller;
use crate::tema::Tintes;
use crate::updates::handover::{self, How, Start};
use crate::ventana::Ventana;

rust_i18n::i18n!("locales", fallback = "en");

const NOMBRE: &str = "kiri";

fn main() {
    // Opened by an AI, to remember: there is no window then, and nothing of it is touched.
    if memory::server::runs() {
        return;
    }
    // Opened by kiri itself, to look at the consoles of what a terminal has running.
    if tray::answers_about_consoles() {
        return;
    }
    // Opened by kiri to see a new version in, or to go back: no window of its own.
    let start = handover::start();
    if let Start::Watches { pid, version, how } = &start {
        return handover::watches(*pid, version, *how);
    }
    // SAFETY: es lo primero que se hace, sin más hilos en marcha.
    // Si kiri se abre desde un terminal de Claude, el Claude de dentro creería que ya hay otro.
    unsafe {
        for (variable, _) in std::env::vars_os() {
            let nombre = variable.to_string_lossy();
            if nombre == "CLAUDECODE" || nombre == "CLAUDE_PID" || nombre.starts_with("CLAUDE_CODE_") {
                std::env::remove_var(&variable);
            }
        }
    }
    let sitio = guardado::sitio();
    // How it comes back after an update, and, for the new one, where it says that it opened.
    let (comes_back, ready) = match start {
        Start::Proves { ready } => return handover::proves(&sitio, &ready),
        Start::Updated { how, ready } => (Some(how), Some(ready)),
        Start::Reopens { how } => (Some(how), None),
        Start::Usual | Start::Watches { .. } => (None, None),
    };
    // A new kiri that cannot read the settings goes before it touches them: the one from before comes back.
    if ready.is_some() && handover::gives_up(&sitio, false) {
        std::process::exit(1);
    }
    let abre: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|_| comes_back.is_none())
        .filter_map(|ruta| std::path::absolute(ruta).ok())
        .filter(|ruta| ruta.is_dir())
        .collect();

    // Dos a la vez se pisarían la memoria: si ya hay uno, se trae delante.
    std::fs::create_dir_all(&sitio).ok();
    let cerrojo = std::fs::File::create(sitio.join(guardado::ABIERTO)).ok();
    // After an update, the one that was open may still be going: it is waited for a while.
    let mut tries = if comes_back.is_some() { 150 } else { 0 };
    while cerrojo.as_ref().is_some_and(|cerrojo| cerrojo.try_lock().is_err()) {
        if tries > 0 {
            tries -= 1;
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        // Another kiri is open, which is this same new one: it has opened.
        if let Some(ready) = &ready {
            handover::says_ready(ready);
            return;
        }
        // In sight or in the notification area, the one that is open shows itself.
        if !tray::asks_to_open(&sitio) {
            sistema::trae_el_abierto(NOMBRE);
        }
        return;
    }

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        gpui_kit::init(cx);
        // The same language for kiri's texts and for gpui-kit's own ones.
        gpui_kit::component::set_locale(i18n::DEFAULT);
        cx.set_app_identity("kiri", NOMBRE);
        cx.set_reduce_motion(sistema::sin_animaciones());
        cx.bind_keys(taller::teclas());
        cx.bind_keys(terminal::teclas_de_la_app());
        cx.bind_keys(lanzador::teclas());
        cx.bind_keys(marcar::teclas());
        cx.bind_keys(archivo::teclas());
        cx.bind_keys(tu_sistema::teclas());
        cx.bind_keys(esquema::teclas());
        cx.bind_keys(viewer::keys());
        cx.bind_keys([
            KeyBinding::new("ctrl-enter", conversacion::Permitir, Some("Conversacion")),
            // Only where a request is written: not in the terminal nor in the editor.
            KeyBinding::new("ctrl-e", ayuda::Tidy, Some("Conversacion")),
            KeyBinding::new("ctrl-e", ayuda::Tidy, Some("Lanzador")),
            KeyBinding::new("escape", conversacion::Dejar, Some("Conversacion")),
            KeyBinding::new("alt-up", conversacion::AgenteAnterior, Some("Conversacion")),
            KeyBinding::new("alt-down", conversacion::AgenteSiguiente, Some("Conversacion")),
        ]);
        tema::letras(cx);
        // Una sola vez: si estaba rota, la segunda ya no lo sabría y no se avisaría a nadie.
        cx.set_global(Copias::abre(&sitio));
        cx.set_global(Revision::abre(&sitio));
        cx.set_global(Turnos::abre(&sitio));
        let program = std::env::current_exe().unwrap_or_default();
        cx.set_global(Book::open(&sitio, startup::of_this_person(), program));
        cx.set_global(tray::WindowsDesk::opens(&sitio));
        // A rented machine costs by the hour: it is watched from the start.
        studio::watches_rig(cx);
        let (cuaderno, memoria) = Cuaderno::abre(sitio);
        tema::pon(Tintes::de(memoria.tema, true), memoria.letra, cx);

        let de_prueba = de_prueba();
        // One that comes back as it was does not put itself in front of what the person is at.
        let in_sight = comes_back.is_none_or(|how| matches!(how, How::Front | How::Behind));
        let delante = de_prueba.is_none() && comes_back.is_none_or(|how| how == How::Front);
        if let Some(how) = comes_back {
            cx.set_global(taller::CameBack(how));
        }
        let (caja, pantalla) = donde_se_abre(memoria.ventana, cx);
        let mut opciones = WindowOptions {
            window_bounds: Some(caja),
            display_id: pantalla,
            focus: delante,
            show: de_prueba.is_none() && in_sight,
            window_min_size: Some(size(px(720.), px(480.))),
            app_id: Some(NOMBRE.into()),
            ..TitleBar::window_options()
        };
        if let Some(barra) = &mut opciones.titlebar {
            barra.title = Some(NOMBRE.into());
        }
        let abriendo = gpui_kit::open_window(opciones, cx, move |window, cx| {
            let taller = cx.new(|cx| Taller::nuevo(cuaderno, memoria, abre, window, cx));
            cx.new(|_| Capas::sobre(taller))
        });
        cx.spawn(async move |cx| {
            let (ventana, _) = abriendo.await?;
            if let Some(sitio) = de_prueba.filter(|_| in_sight) {
                let asa = ventana.update(cx, |_, window, _| sistema::asa(window))?;
                // Fuera de `update`: si no, la ventana no se entera de que ha cambiado de tamaño.
                sistema::aparta(asa, sitio);
            }
            // The window is there and the settings were read: it is said once it has lasted a moment.
            if let Some(ready) = ready {
                cx.background_executor().timer(handover::SETTLED).await;
                handover::says_ready(&ready);
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        if delante {
            cx.activate(true);
        }
    });
    drop(cerrojo);
    // Chosen in the window: the new version goes in once it has gone.
    handover::finishes_at_quit();
}

/// Para las pruebas: «x,y,ancho,alto», por ejemplo fuera de la pantalla. Así no se pone delante.
fn de_prueba() -> Option<[i32; 4]> {
    let sitio = std::env::var("KIRI_VENTANA").ok()?;
    let n: Vec<i32> = sitio.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    n.try_into().ok()
}

/// El sitio y en qué pantalla está: si no se le dice cuál, el motor gráfico solo mira en la principal.
fn donde_se_abre(guardada: Option<Ventana>, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let principal = cx.primary_display();
    let otras = cx.displays().into_iter().filter(|otra| principal.as_ref().is_none_or(|p| p.id() != otra.id()));
    let pantallas: Vec<_> = principal.iter().cloned().chain(otras).collect();
    let cajas: Vec<_> = pantallas.iter().map(|pantalla| pantalla.visible_bounds()).collect();
    let caja = ventana::donde(guardada, &cajas);
    let centro = caja.get_bounds().center();
    let cual = pantallas.iter().find(|pantalla| pantalla.bounds().contains(&centro));
    (caja, cual.map(|pantalla| pantalla.id()))
}
