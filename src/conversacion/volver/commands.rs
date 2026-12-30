//! What commands changed, on the screen: a checkpoint before and after each turn, the list on the "Go back here" card
//! and putting back what is ticked. What works it out, without the screen, is in `crate::handoff::turns`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::*;
use rust_i18n::t;
use serde_json::Value;
use smol::channel::Sender;

use super::super::Conversacion;
use super::super::back::said;
use super::Volver;
use super::plan::Plan;
use crate::guardado;
use crate::handoff::checkpoint::Checkpoint;
use crate::handoff::{away_files, git, turns};
use crate::motor::Suceso;
use crate::motor::herramienta::{Clase, describe};
use crate::volver::copia::Copia;
use crate::volver::vuelve::{Vuelto, vuelve};

/// What a checkpoint of a turn gets, and looking at what changed. Both are done apart: nothing waits for them.
const TAKES: Duration = Duration::from_secs(60);
const LOOKS: Duration = Duration::from_secs(60);
const DOES: Duration = away_files::BUDGET;

const PENDING: u8 = 0;
const TAKEN: u8 = 1;
/// The AI got to the files first: what there is would pass off its changes as how things were.
const TOO_LATE: u8 = 2;

/// The checkpoint from before the turn that is on.
#[derive(Default)]
struct Shot {
    state: AtomicU8,
    stop: AtomicBool,
    before: Mutex<Option<Checkpoint>>,
}

impl Shot {
    fn taken(&self) -> Option<Checkpoint> {
        let before = self.before.lock().ok()?.clone();
        before.filter(|_| self.state.load(Ordering::SeqCst) == TAKEN)
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// Takes them one after another, off the window's thread.
#[derive(Default)]
pub(in crate::conversacion) struct TurnFiles {
    worker: Option<Sender<Job>>,
    on: Option<On>,
}

struct On {
    shot: Arc<Shot>,
    /// The number of the message that started the turn, once it has one.
    message: Option<String>,
}

impl TurnFiles {
    fn does(&mut self, cx: &App, job: impl FnOnce() + Send + 'static) {
        let worker = self.worker.get_or_insert_with(|| {
            let (send, arrive) = smol::channel::unbounded::<Job>();
            let works = async move {
                while let Ok(job) = arrive.recv().await {
                    job();
                }
            };
            cx.background_executor().spawn(works).detach();
            send
        });
        worker.try_send(Box::new(job)).ok();
    }

    pub fn begins(&mut self, project: PathBuf, thread: u64, cx: &App) {
        let shot = Arc::new(Shot::default());
        self.on = Some(On { shot: shot.clone(), message: None });
        self.does(cx, move || {
            if shot.state.load(Ordering::SeqCst) != PENDING {
                return;
            }
            // One that cannot be taken is not an error of the turn's: going back says there is none.
            if let Ok(Some(checkpoint)) = turns::snapshot(&project, thread, TAKES, Some(&shot.stop))
                && let Ok(mut before) = shot.before.lock()
            {
                *before = Some(checkpoint);
                shot.state.compare_exchange(PENDING, TAKEN, Ordering::SeqCst, Ordering::SeqCst).ok();
            }
        });
    }

    pub fn hears(&mut self, event: &Suceso, thread: u64, cx: &App) {
        let Some(on) = &mut self.on else { return };
        match event {
            Suceso::Numero(number) if on.message.is_none() => {
                on.message = Some(number.clone());
                let (shot, message) = (on.shot.clone(), number.clone());
                self.does(cx, move || {
                    if let Some(before) = shot.taken() {
                        turns::remember(&guardado::sitio(), thread, &message, before);
                    }
                });
            }
            Suceso::Herramienta { nombre, entrada, .. } if may_change_files(nombre, entrada) => {
                let late = on.shot.state.compare_exchange(PENDING, TOO_LATE, Ordering::SeqCst, Ordering::SeqCst);
                if late.is_ok() {
                    on.shot.stop.store(true, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }

    pub fn ends(&mut self, project: PathBuf, thread: u64, cx: &App) {
        let Some(On { shot, message: Some(message) }) = self.on.take() else { return };
        self.does(cx, move || {
            if shot.taken().is_some()
                && let Ok(Some(after)) = turns::snapshot(&project, thread, TAKES, None)
            {
                turns::ends(&guardado::sitio(), thread, &message, after);
            }
        });
    }
}

/// Whether that step could write to a file: what only reads, searches or takes note cannot.
fn may_change_files(name: &str, input: &Value) -> bool {
    match describe(name, input).clase {
        Clase::Lectura | Clase::Busqueda | Clase::Web | Clase::Lista => false,
        _ => !matches!(name, "ToolSearch" | "Skill" | "AskUserQuestion" | "ExitPlanMode"),
    }
}

/// What the card knows of what changed besides the AI's own edits. It is looked for once the card is up.
#[derive(Default)]
pub(in crate::conversacion) enum ByCommand {
    #[default]
    Looking,
    /// With the rows the person has ticked. None is, to begin with.
    Found(Box<turns::Commands>, BTreeSet<usize>),
    NotListed(String),
}

impl ByCommand {
    pub fn files(&self) -> Vec<PathBuf> {
        match self {
            ByCommand::Found(found, ticked) => found.files(ticked),
            _ => vec![],
        }
    }

    /// The folders it is about, if anything is ticked.
    pub fn folders(&self) -> Option<(PathBuf, PathBuf)> {
        match self {
            ByCommand::Found(found, ticked) if !ticked.is_empty() => {
                Some((found.root().to_path_buf(), found.project().to_path_buf()))
            }
            _ => None,
        }
    }
}

fn look_for(project: &Path, thread: u64, message: &str, known: &[PathBuf]) -> ByCommand {
    if matches!(git::root(project), Ok(None)) {
        return ByCommand::NotListed(t!("handoff.back.no_git").into_owned());
    }
    match turns::changed(project, thread, &guardado::sitio(), message, known, LOOKS) {
        Ok(Some(found)) => ByCommand::Found(Box::new(found), BTreeSet::new()),
        Ok(None) => ByCommand::NotListed(t!("back.commands_no_checkpoint").into_owned()),
        Err(stop) => ByCommand::NotListed(said(stop)),
    }
}

/// The AI's files go back first, as always, and then the ticked ones, all of them in one copy so that it can be undone.
/// If the ticked ones fail after the AI's are back, that is said and the rest stands.
pub(super) fn files_back(
    plan: &Plan,
    place: PathBuf,
    recycle: crate::handoff::back::Recycle,
) -> Result<(Vuelto, Option<String>), String> {
    let none = || t!("undo.no_backup", error = "").into_owned();
    let (mut back, mut copy) = match plan.quien.as_ref().filter(|_| !plan.archivos.is_empty()) {
        Some(who) => {
            let back = vuelve(who, &plan.archivos, &plan.se_quedan(), place)?;
            let copy = Copia::abre(&back.copia).ok_or_else(none)?;
            (back, copy)
        }
        None => {
            let copy = Copia::haz(place.clone(), &[]).map_err(|error| t!("undo.no_backup", error = error).into_owned())?;
            (Vuelto { copia: place, ..Vuelto::default() }, copy)
        }
    };
    let ByCommand::Found(found, ticked) = &plan.commands else { return Ok((back, None)) };
    if ticked.is_empty() {
        return Ok((back, None));
    }
    let files = found.files(ticked);
    let done = match copy.also(&files) {
        Ok(()) => turns::put_back(found, ticked, recycle, DOES).map_err(said),
        Err(error) => Err(t!("undo.no_backup", error = error).into_owned()),
    };
    let failed = match done {
        Ok(()) => {
            back.archivos.extend(files);
            None
        }
        // With nothing of the AI's gone back, nothing has: the chat stays as it was.
        Err(why) if back.archivos.is_empty() => return Err(why),
        Err(why) => Some(t!("back.commands_failed", why = why).into_owned()),
    };
    copy.han_vuelto(&back.archivos)
        .map_err(|error| t!("undo.no_undo", saved = copy.carpeta().display(), error = error).into_owned())?;
    Ok((back, failed))
}

impl Conversacion {
    pub(super) fn looks_for_commands(&mut self, cx: &mut Context<Self>) {
        let Volver::Ensena(plan) = &self.volver else { return };
        let message = plan.numero.clone();
        // What the AI is known to have edited is in the list above, or is said there.
        let listed = plan.archivos.iter().map(|file| file.ruta.clone());
        let known: Vec<PathBuf> = listed.chain(plan.hecho.archivos.clone()).chain(plan.hecho.linked.clone()).collect();
        let (project, thread, asked) = (self.hilo.proyecto.clone(), self.hilo.id, message.clone());
        let looks = cx.background_spawn(async move { look_for(&project, thread, &asked, &known) });
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            this.update(cx, |this, cx| {
                let plan = match &mut this.volver {
                    Volver::Ensena(plan) => Some(&mut **plan),
                    Volver::Writes(writing) => Some(writing.plan_mut()),
                    _ => None,
                };
                if let Some(plan) = plan.filter(|plan| plan.numero == message) {
                    plan.commands = found;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
