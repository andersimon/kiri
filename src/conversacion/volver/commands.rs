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
    // The copy to undo with: the one `vuelve` made, or one of its own.
    let (mut back, copy) = match plan.quien.as_ref().filter(|_| !plan.archivos.is_empty()) {
        Some(who) => {
            let back = vuelve(who, &plan.archivos, &plan.se_quedan(), place)?;
            let copy = Copia::abre(&back.copia);
            (back, copy)
        }
        None => {
            let copy = Copia::haz(place.clone(), &[]).map_err(|error| t!("undo.no_backup", error = error).into_owned())?;
            (Vuelto { copia: place, ..Vuelto::default() }, Some(copy))
        }
    };
    let ByCommand::Found(found, ticked) = &plan.commands else { return Ok((back, None)) };
    if ticked.is_empty() {
        return Ok((back, None));
    }
    // The AI's are back already: without their copy the ticked ones are left, and the rest is still told.
    let Some(mut copy) = copy else {
        let why = t!("back.commands_failed", why = t!("back.copies_gone")).into_owned();
        return Ok((back, Some(why)));
    };
    let files = found.files(ticked);
    let done = match copy.also(&files) {
        Ok(()) => turns::put_back(found, ticked, recycle, DOES).map_err(said),
        Err(error) => Err(t!("undo.no_backup", error = error).into_owned()),
    };
    let (written, failed) = match done {
        Ok(written) => (written, None),
        // With nothing of the AI's gone back, nothing has: the chat stays as it was.
        Err(why) if back.archivos.is_empty() => return Err(why),
        Err(why) => (vec![], Some(t!("back.commands_failed", why = why).into_owned())),
    };
    // The disk is not looked at again: this has taken a while, and what was saved meanwhile is not kiri's to undo.
    copy.wrote(&back.archivos, &written)
        .map_err(|error| t!("undo.no_undo", saved = copy.carpeta().display(), error = error).into_owned())?;
    back.archivos.extend(written.into_iter().map(|(path, _)| path));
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::{ByCommand, LOOKS, TAKES, files_back};
    use super::super::plan::Plan;
    use crate::handoff::turns;
    use crate::volver::copia::{Copia, Deshecho};
    use crate::repo::en_bruto;
    use crate::repo::pruebas::{Carpeta, guarda_todo, pon, repo_de_usar_y_tirar};
    use crate::volver::Corte;
    use crate::volver::punto::Tocado;
    use crate::volver::vuelve::{Quien, los_de_kiri};

    /// The card for going back to "m1" in that repository, with every row ticked. `edited` are the AI's own files, with
    /// what each said before it (nothing, if it was not there) and what it left in it.
    fn card(base: &Path, data: &Path, edited: &[(&str, Option<&str>, &str)]) -> Plan {
        let touched: Vec<Tocado> = edited
            .iter()
            .enumerate()
            .map(|(ix, (name, was, left))| {
                let copy = was.map(|was| {
                    pon(data, &format!("{ix}@v1"), was);
                    format!("{ix}@v1")
                });
                let (dejo, exacto, con, parecidos) = (Some(left.to_string()), None, vec![], vec![]);
                Tocado { ruta: base.join(name), copia: copy, dejo, exacto, borro: false, cuando: None, otra_mano: false, con, parecidos }
            })
            .collect();
        let (files, unknown) = los_de_kiri(&touched, &[], data, base);
        assert!(unknown.is_empty() && files.len() == edited.len(), "{unknown:?}");
        let known: Vec<_> = touched.iter().map(|one| one.ruta.clone()).collect();
        let found = turns::changed(base, 7, data, "m1", &known, LOOKS).unwrap().unwrap();
        let ticked = (0..found.rows.len()).collect();
        let chat = serde_json::json!({"id": 7, "ia": "Claude", "proyecto": base, "titulo": "", "modo": "", "cuando": 0});
        let chat = serde_json::from_value(chat).unwrap();
        let mut plan = Plan::sin_archivos("m1".into(), "go".into(), 1, Corte::default(), &chat);
        (plan.archivos, plan.quien) = (files, Some(Quien::Kiri));
        plan.commands = ByCommand::Found(Box::new(found), ticked);
        plan
    }

    /// The AI edits `a.md`, and a command changes `menu.md` and makes `made.md`.
    fn a_turn(name: &str) -> (Carpeta, Carpeta, Plan) {
        let base = repo_de_usar_y_tirar(name);
        pon(&base, "a.md", "before\n");
        pon(&base, "menu.md", "bread\n");
        guarda_todo(&base, "first");
        let data = Carpeta::nueva(&format!("{name}-data"));
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, TAKES, None).unwrap().unwrap());
        pon(&base, "a.md", "after\n");
        pon(&base, "menu.md", "rye\n");
        pon(&base, "made.md", "by a command\n");
        let plan = card(&base, &data, &[("a.md", Some("before\n"), "after\n")]);
        (base, data, plan)
    }

    #[test]
    fn undo_gives_back_the_ais_file_in_a_folder_that_a_ticked_file_replaced() {
        let base = repo_de_usar_y_tirar("turn-undo-file-for-folder");
        pon(&base, "one", "a file\n");
        guarda_todo(&base, "first");
        let data = Carpeta::nueva("turn-undo-file-for-folder-data");
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, TAKES, None).unwrap().unwrap());
        // A command deletes the file, and the AI then writes inside a folder of that name.
        fs::remove_file(base.join("one")).unwrap();
        pon(&base, "one/x.md", "by the AI\n");
        let plan = card(&base, &data, &[("one/x.md", None, "by the AI\n")]);
        let (back, failed) = files_back(&plan, data.join("copy"), &|_, _| unreachable!()).unwrap();
        assert_eq!((failed, fs::read_to_string(base.join("one")).unwrap()), (None, "a file\n".into()));
        let undone = Copia::abre(&back.copia).unwrap().deshace();
        assert_eq!(undone, Deshecho { archivos: 2, ..Deshecho::default() });
        assert_eq!(fs::read_to_string(base.join("one/x.md")).unwrap(), "by the AI\n");
    }

    /// `readme.md`, added and not committed, is renamed with `git mv` to `README.md`, and that has gone back.
    fn a_rename_of_capitals_gone_back(name: &str, then: &str, now: &str) -> (Carpeta, Carpeta, Copia) {
        let base = repo_de_usar_y_tirar(name);
        pon(&base, "menu.md", "bread\n");
        guarda_todo(&base, "first");
        pon(&base, "readme.md", then);
        en_bruto(&base, &["add", "readme.md"], b"").unwrap();
        let data = Carpeta::nueva(&format!("{name}-data"));
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, TAKES, None).unwrap().unwrap());
        en_bruto(&base, &["mv", "readme.md", "README.md"], b"").unwrap();
        pon(&base, "README.md", now);
        let plan = card(&base, &data, &[]);
        let recycle = |path: &Path, _| fs::remove_file(path).map_err(|error| error.to_string());
        let (back, failed) = files_back(&plan, data.join("copy"), &recycle).unwrap();
        assert_eq!((failed, texts(&base)), (None, both(("menu.md", "bread\n"), ("readme.md", then))));
        let copy = Copia::abre(&back.copia).unwrap();
        (base, data, copy)
    }

    /// The files of a folder, by name and capitals as the disk has them, with what each says.
    fn texts(base: &Path) -> Vec<(String, String)> {
        let entries = fs::read_dir(base).unwrap().flatten().filter(|entry| entry.path().is_file());
        let read = |entry: fs::DirEntry| {
            (entry.file_name().to_string_lossy().into_owned(), fs::read_to_string(entry.path()).unwrap())
        };
        let mut texts: Vec<_> = entries.map(read).collect();
        texts.sort();
        texts
    }

    fn both(one: (&str, &str), other: (&str, &str)) -> Vec<(String, String)> {
        let mut both: Vec<_> = [one, other].map(|(name, says)| (name.to_string(), says.to_string())).into();
        both.sort();
        both
    }

    #[test]
    fn undo_gives_a_renamed_file_its_capitals_back() {
        for (name, then, now) in [("turn-capitals", "same\n", "same\n"), ("turn-capitals-changed", "then\n", "now\n")] {
            let (base, _data, copy) = a_rename_of_capitals_gone_back(name, then, now);
            assert_eq!(copy.deshace(), Deshecho { archivos: 1, ..Deshecho::default() });
            assert_eq!(texts(&base), both(("menu.md", "bread\n"), ("README.md", now)));
        }
    }

    #[test]
    fn a_renamed_file_that_undo_cannot_give_back_keeps_its_name_and_is_said_once() {
        // Saved since it went back: it is the person's.
        let (base, _data, copy) = a_rename_of_capitals_gone_back("turn-capitals-mine", "then\n", "now\n");
        pon(&base, "readme.md", "mine\n");
        let undone = copy.deshace();
        assert_eq!((undone.archivos, undone.tocados.len(), undone.no.len()), (0, 1, 0));
        assert_eq!(texts(&base), both(("menu.md", "bread\n"), ("readme.md", "mine\n")));
        // Read-only since: it cannot be written, and nor is its name left changed.
        let (base, _data, copy) = a_rename_of_capitals_gone_back("turn-capitals-locked", "then\n", "now\n");
        let locked = |locked| {
            let mut may = fs::metadata(base.join("readme.md")).unwrap().permissions();
            may.set_readonly(locked);
            fs::set_permissions(base.join("readme.md"), may).unwrap();
        };
        locked(true);
        let undone = copy.deshace();
        locked(false);
        assert_eq!((undone.archivos, undone.tocados.len(), undone.no.len()), (0, 0, 1));
        assert_eq!(texts(&base), both(("menu.md", "bread\n"), ("readme.md", "then\n")));
    }

    #[test]
    fn what_is_saved_while_the_files_go_back_is_not_written_over_by_undo() {
        let (base, data, plan) = a_turn("turn-undo-meanwhile");
        // The person saves while the ticked ones are going back: the AI's, written by then, and the one just recycled.
        let recycle = |path: &Path, _| {
            fs::remove_file(path).unwrap();
            pon(&base, "a.md", "mine\n");
            pon(&base, "made.md", "mine too\n");
            Ok(())
        };
        let (back, failed) = files_back(&plan, data.join("copy"), &recycle).unwrap();
        assert_eq!((failed, back.archivos.len()), (None, 3));
        let undone = Copia::abre(&back.copia).unwrap().deshace();
        let says = |name: &str| fs::read_to_string(base.join(name)).unwrap();
        assert_eq!(["a.md", "made.md", "menu.md"].map(says), ["mine\n", "mine too\n", "rye\n"]);
        assert_eq!(undone, Deshecho { archivos: 1, tocados: vec![base.join("a.md"), base.join("made.md")], no: vec![] });
    }

    #[test]
    fn what_is_saved_while_ticked_files_fail_to_go_back_is_not_written_over_either() {
        let (base, data, plan) = a_turn("turn-undo-meanwhile-failed");
        let recycle = |_: &Path, _| {
            pon(&base, "a.md", "mine\n");
            Err("the Recycle Bin is off".to_string())
        };
        let (back, failed) = files_back(&plan, data.join("copy"), &recycle).unwrap();
        assert!(failed.is_some() && back.archivos == [base.join("a.md")], "{failed:?}");
        let undone = Copia::abre(&back.copia).unwrap().deshace();
        assert_eq!(fs::read_to_string(base.join("a.md")).unwrap(), "mine\n");
        assert_eq!(undone, Deshecho { tocados: vec![base.join("a.md")], ..Deshecho::default() });
    }

    #[test]
    fn the_ticked_files_go_back_and_undo_leaves_them_as_they_were() {
        let base = repo_de_usar_y_tirar("turn-undo-card");
        pon(&base, "old name.md", "the recipe\n");
        pon(&base, "one", "a file\n");
        pon(&base, "mine.md", "as it was\n");
        guarda_todo(&base, "first");
        let data = Carpeta::nueva("turn-undo-card-data");
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, TAKES, None).unwrap().unwrap());
        fs::rename(base.join("old name.md"), base.join("new name.md")).unwrap();
        fs::remove_file(base.join("one")).unwrap();
        pon(&base, "one/now.md", "a folder now\n");
        pon(&base, "mine.md", "I wrote this\n");
        let found = turns::changed(&base, 7, &data, "m1", &[], LOOKS).unwrap().unwrap();
        // All but the person's own.
        let ticked: BTreeSet<usize> = (0..found.rows.len()).filter(|ix| found.rows[*ix].path != "mine.md").collect();
        let chat = serde_json::json!({"id": 7, "ia": "Claude", "proyecto": base.0, "titulo": "", "modo": "", "cuando": 0});
        let chat = serde_json::from_value(chat).unwrap();
        let mut plan = Plan::sin_archivos("m1".into(), "go".into(), 1, Corte::default(), &chat);
        plan.commands = ByCommand::Found(Box::new(found), ticked);
        let recycle = |path: &Path, _| fs::remove_file(path).map_err(|error| error.to_string());
        let (back, failed) = files_back(&plan, data.join("copy"), &recycle).unwrap();
        let says = |name: &str| fs::read_to_string(base.join(name)).ok();
        let all = ["old name.md", "new name.md", "one", "one/now.md", "mine.md"];
        assert_eq!((failed, back.archivos.len()), (None, 4));
        assert_eq!(all.map(says), [Some("the recipe\n".into()), None, Some("a file\n".into()), None, Some("I wrote this\n".into())]);
        let undone = Copia::abre(&back.copia).unwrap().deshace();
        assert_eq!((undone.archivos, undone.tocados.len(), undone.no.len()), (4, 0, 0));
        assert_eq!(all.map(says), [None, Some("the recipe\n".into()), None, Some("a folder now\n".into()), Some("I wrote this\n".into())]);
    }

    #[test]
    fn command_deleting_untracked_renaming_tracked_and_modifying_preserves_unchecked_user_edit() {
        let base = repo_de_usar_y_tirar("turn-cmd-combo");
        pon(&base, "tracked.md", "v1\n");
        pon(&base, "to-mod.md", "orig\n");
        pon(&base, "user.md", "before user\n");
        guarda_todo(&base, "first");
        pon(&base, "untracked.txt", "temp note\n");
        let data = Carpeta::nueva("turn-cmd-combo-data");
        turns::remember(&data, 7, "m1", turns::snapshot(&base, 7, TAKES, None).unwrap().unwrap());
        // Console command deletes untracked file, renames tracked file, and modifies another.
        fs::remove_file(base.join("untracked.txt")).unwrap();
        fs::rename(base.join("tracked.md"), base.join("renamed.md")).unwrap();
        pon(&base, "to-mod.md", "modified by cmd\n");
        // Concurrent user edit left unchecked.
        pon(&base, "user.md", "concurrent user edit\n");
        let found = turns::changed(&base, 7, &data, "m1", &[], LOOKS).unwrap().unwrap();
        let ticked: BTreeSet<usize> = (0..found.rows.len()).filter(|ix| found.rows[*ix].path != "user.md").collect();
        assert!(ticked.len() >= 3, "expected command rows for untracked, rename, and modified: {:?}", found.rows);
        let chat: crate::guardado::HiloGuardado =
            serde_json::from_value(serde_json::json!({"id": 7, "ia": "Claude", "proyecto": base.0, "titulo": "", "modo": "", "cuando": 0})).unwrap();
        let mut plan = Plan::sin_archivos("m1".into(), "go".into(), 1, Corte::default(), &chat);
        plan.commands = ByCommand::Found(Box::new(found), ticked);
        let recycle = |path: &Path, _| fs::remove_file(path).map_err(|error| error.to_string());
        let (_back, failed) = files_back(&plan, data.join("copy"), &recycle).unwrap();
        assert!(failed.is_none());
        assert_eq!(fs::read_to_string(base.join("untracked.txt")).unwrap(), "temp note\n");
        assert_eq!(fs::read_to_string(base.join("tracked.md")).unwrap(), "v1\n");
        assert!(!base.join("renamed.md").exists());
        assert_eq!(fs::read_to_string(base.join("to-mod.md")).unwrap(), "orig\n");
        assert_eq!(fs::read_to_string(base.join("user.md")).unwrap(), "concurrent user edit\n");
    }
}
