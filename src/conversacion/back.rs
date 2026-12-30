//! Going back from the line of a refresh, or from the line of `/away`: the card that says what would happen, and doing
//! it. From a refresh the chat goes back too; from `/away`, only the files. What touches them, without the screen, is in
//! `crate::handoff::back`.

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::volver::tarjeta::caja;
use super::volver::RECIEN;
use super::{AvisoHilo, Conversacion, Recado, Volver, nota};
use crate::charla::Pieza;
use crate::copias::Copias;
use crate::handoff::back::{self, Change, Plan, Stays, Stop};
use crate::handoff::busy::{self, InTheWay, Restoring};
use crate::handoff::checkpoint::{Checkpoint, Why};
use crate::handoff::{Before, Line, away_files, note, prepare};
use crate::ias::Ia;
use crate::piezas::boton;
use crate::piezas::{ahora, nombre_de};
use crate::tema::ConTintes as _;
use crate::volver::punto;
use crate::sistema::de_aqui;
use crate::{guardado, historial, papelera, sistema};

/// What looking at the files and putting them back get: as long as `/away` has to save them: each of the two saves them first as they are now.
const LOOKS: Duration = away_files::BUDGET;
const DOES: Duration = away_files::BUDGET;
/// The most files that are listed one by one, and that the AI is told of.
const ROWS: usize = 300;
const TOLD: usize = 30;

/// Every chat there is, to ask whether any is at work where files are going back.
#[derive(Default)]
struct Chats(Vec<WeakEntity<Conversacion>>);

impl Global for Chats {}

/// A chat that has just been made.
pub(super) fn joins(cx: &mut Context<Conversacion>) {
    let me = cx.weak_entity();
    let chats = &mut cx.default_global::<Chats>().0;
    chats.retain(|one| one.upgrade().is_some());
    chats.push(me);
}

/// The folder of every other chat, and whether it is at a turn, in background work or with helpers.
fn the_others(cx: &Context<Conversacion>) -> Vec<(PathBuf, bool)> {
    let me = cx.entity_id();
    let all = cx.try_global::<Chats>().map(|chats| chats.0.iter()).into_iter().flatten();
    all.filter(|one| one.entity_id() != me)
        .filter_map(|one| one.upgrade())
        .map(|one| {
            let chat = one.read(cx);
            // With `/away` on it is at work though no turn is: it goes on by itself, at once or when the plan's limit
            // resets, and while its files are being kept it is reading them.
            let busy = chat.ocupada() || chat.agentes.trabajando() > 0 || chat.away.is_on();
            (chat.hilo.proyecto.clone(), busy)
        })
        .collect()
}

/// What going back would do, as it was found.
pub(super) struct Offer {
    of: Of,
    /// What would happen to the files, or why they stay as they are.
    files: Result<Plan, String>,
    seen: Instant,
}

/// Where going back was asked for from.
enum Of {
    /// The line of refresh `n`. Claude's session is cut after the message `until`, to be taken up as it was.
    Refresh { n: u32, until: Option<String> },
    /// What was kept before `/away`: of that folder, in a chat that then worked in `project`. `when` is said if there
    /// is more than one time to go back to.
    Away { folder: PathBuf, project: PathBuf, when: Option<String> },
}

pub(super) fn reason(why: Stays) -> Cow<'static, str> {
    match why {
        Stays::NotSaved => t!("handoff.back.not_saved"),
        Stays::Link => t!("handoff.back.link"),
        Stays::OtherGit => t!("handoff.back.other_git"),
        Stays::InTheWay => t!("handoff.back.in_the_way"),
        Stays::BadName => t!("handoff.back.bad_name"),
        Stays::InTheCommit => t!("handoff.back.in_the_commit"),
        Stays::SameName => t!("handoff.back.same_name"),
        Stays::ReadOnly => t!("handoff.back.read_only"),
        Stays::NotInIt(Why::TooBig) => t!("handoff.back.too_big"),
        Stays::NotInIt(Why::Secret) => t!("handoff.back.secret"),
        Stays::NotInIt(Why::Unread) => t!("handoff.back.unread"),
        Stays::NotInIt(Why::Link) => t!("handoff.back.link"),
        Stays::NotInIt(Why::OwnGit) => t!("handoff.back.own_git"),
        Stays::NotInIt(Why::Skipped) => t!("handoff.back.in_the_commit"),
    }
}

pub(super) fn said(stop: Stop) -> String {
    match stop {
        Stop::NoGit => t!("handoff.back.no_git"),
        Stop::Moved => t!("handoff.back.moved"),
        Stop::Gone => t!("handoff.back.gone"),
        Stop::Changed => t!("handoff.back.changed"),
        Stop::Git(why) => t!("handoff.back.git", why = why),
        Stop::Undone { why } => t!("handoff.back.undone", why = why),
        Stop::Half { why, saved, left } => {
            let files = left.join(", ");
            t!("handoff.back.half", why = why, files = files, commit = &saved[..saved.len().min(7)])
        }
    }
    .into_owned()
}

impl Conversacion {
    /// Only the last refresh can be gone back from.
    pub(super) fn can_go_back(&self, line: &Line) -> bool {
        line.back.is_none() && self.hilo.handoff.back.as_ref().is_some_and(|back| back.n == line.n)
    }

    fn too_busy_to_go_back(&mut self, cx: &mut Context<Self>) -> bool {
        self.la_tiene_otro(cx);
        let busy = self.ocupada()
            || self.agentes.trabajando() > 0
            || self.de_mudanza
            || self.cargando
            || Restoring::covers(&self.hilo.proyecto, cx)
            || self.abierta_en.is_some()
            || self.la_estan_cambiando(cx);
        if busy {
            self.say_of_going_back(t!("handoff.back.busy").into_owned(), false, cx);
        }
        busy
    }

    fn say_of_going_back(&mut self, what: String, wrong: bool, cx: &mut Context<Self>) {
        self.volver = Volver::Dice { que: what, mal: wrong };
        cx.notify();
    }

    /// "Go back" on the line: it looks at what would happen and says it, and touches nothing.
    pub(super) fn offers_going_back(&mut self, n: u32, cx: &mut Context<Self>) {
        if matches!(self.volver, Volver::EnEllo(_)) || self.too_busy_to_go_back(cx) {
            return;
        }
        let Some(back) = self.hilo.handoff.back.clone().filter(|back| back.n == n) else { return };
        let looking = format!("refresh-{n}");
        self.volver = Volver::Mirando(looking.clone());
        cx.notify();
        let (project, thread, ia) = (self.hilo.proyecto.clone(), self.hilo.id, self.hilo.ia);
        let data = guardado::sitio();
        let looks = cx.background_spawn(async move {
            // Its session has to be there to be taken up again.
            let session = back.session.as_deref()?;
            let until = match ia {
                Ia::Claude => {
                    let last = punto::el_ultimo(&historial::archivo_de(&project, session)?)?.0;
                    back.cut.is_none().then_some(last)
                }
                _ => None,
            };
            let record = fs::read(prepare::record(&data, thread, n)).ok();
            let record = record.and_then(|json| serde_json::from_slice::<Checkpoint>(&json).ok());
            let files = match record {
                Some(checkpoint) => back::plan(&project, thread, &checkpoint, LOOKS).map_err(said),
                None => Err(t!("handoff.back.no_checkpoint").into_owned()),
            };
            Some((until, files))
        });
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            this.update(cx, |this, cx| {
                // Closed meanwhile, or something was said.
                if !matches!(&this.volver, Volver::Mirando(what) if *what == looking) {
                    return;
                }
                match found {
                    Some((until, files)) => {
                        let offer = Offer { of: Of::Refresh { n, until }, files, seen: Instant::now() };
                        this.volver = Volver::Back(Box::new(offer));
                        cx.notify();
                    }
                    None => this.say_of_going_back(t!("handoff.back.no_session").into_owned(), true, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// "Go back" on the line of `/away`: the same, for the files of one of the folders kept before the run of it that
    /// was then. Never with a turn on.
    pub(super) fn offers_going_back_before_away(&mut self, made: u64, at: usize, cx: &mut Context<Self>) {
        if matches!(self.volver, Volver::EnEllo(_)) || self.away.is_on() || self.too_busy_to_go_back(cx) {
            return;
        }
        let Some(record) = &self.away.kept else { return };
        let now = ahora();
        let runs = record.runs(now);
        let Some(entry) = runs.iter().find(|run| run.0 == made).and_then(|run| run.1.get(at)).cloned() else { return };
        let when = (runs.len() > 1).then(|| away_files::when(de_aqui(made), de_aqui(now)));
        let project = record.project.clone();
        let looking = format!("away-{made}-{at}");
        self.volver = Volver::Mirando(looking.clone());
        cx.notify();
        let thread = self.hilo.id;
        let looks = cx.background_spawn(async move {
            (back::plan(&entry.folder, thread, &entry.checkpoint, LOOKS).map_err(said), entry.folder)
        });
        cx.spawn(async move |this, cx| {
            let (files, folder) = looks.await;
            this.update(cx, |this, cx| {
                if matches!(&this.volver, Volver::Mirando(what) if *what == looking) {
                    let offer = Offer { of: Of::Away { folder, project, when }, files, seen: Instant::now() };
                    this.volver = Volver::Back(Box::new(offer));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The yes, after having been shown what happens.
    fn goes_back(&mut self, with_files: bool, window: &mut Window, cx: &mut Context<Self>) {
        let read = matches!(&self.volver, Volver::Back(offer) if offer.seen.elapsed() >= RECIEN);
        if !read || self.too_busy_to_go_back(cx) {
            return;
        }
        let Volver::Back(offer) = std::mem::take(&mut self.volver) else { return };
        let Offer { of, files, .. } = *offer;
        let (n, until) = match of {
            Of::Refresh { n, until } => (n, until),
            Of::Away { project, .. } => return self.puts_back_before_away(project, files, window, cx),
        };
        let Some(back) = self.hilo.handoff.back.clone().filter(|back| back.n == n) else { return };
        // Going back is the person taking over.
        self.away_stopped_by_person(cx);
        // The button goes with the card: the keyboard goes to the box.
        self.entrada.update(cx, |input, cx| input.focus(window, cx));
        let Some(plan) = files.ok().filter(|_| with_files) else { return self.takes_up(back, until, None, cx) };
        if self.stands_in_the_way(plan.root(), plan.project(), cx) {
            return;
        }
        self.puts_files_back(plan, window, cx, move |this, plan, done, cx| match done {
            Ok(()) => {
                let kept = plan.stays.iter().take(TOLD).map(|(path, _)| path.clone()).collect();
                let more = plan.stays.len().saturating_sub(TOLD);
                this.takes_up(back, until, Some((kept, more)), cx);
            }
            // The chat stays as it was.
            Err(stop) => {
                this.se_queda_quieta(cx);
                this.say_of_going_back(said(stop), true, cx);
            }
        });
    }

    /// Only the files: the chat stays as it is.
    fn puts_back_before_away(
        &mut self,
        project: PathBuf,
        files: Result<Plan, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(plan) = files else { return };
        self.entrada.update(cx, |input, cx| input.focus(window, cx));
        if self.stands_in_the_way(plan.root(), &project, cx) {
            return;
        }
        // Going back is the person taking over: `/away`, turned on again under the card, goes off, and nothing is told
        // to carry on over the files put back.
        self.away_stopped_by_person(cx);
        self.limit.no_longer();
        self.no_carrying_on();
        self.puts_files_back(plan, window, cx, |this, _, done, cx| {
            this.se_queda_quieta(cx);
            match done {
                Ok(()) => {
                    // With something else to choose, another folder or another time, the line stays.
                    let runs = this.away.kept.as_ref().map(|record| record.runs(ahora()));
                    this.away.hidden = !runs.is_some_and(|runs| runs.len() > 1 || runs.iter().any(|run| run.1.len() > 1));
                    this.say_of_going_back(t!("away.back_done").into_owned(), false, cx);
                }
                Err(stop) => this.say_of_going_back(said(stop), true, cx),
            }
        });
    }

    /// Whether the files cannot be put back right now, which is said. `seen`: where the chat worked for what was shown.
    pub(super) fn stands_in_the_way(&mut self, root: &Path, seen: &Path, cx: &mut Context<Self>) -> bool {
        let why = match busy::in_the_way(seen, &self.hilo.proyecto, root, &the_others(cx)) {
            // Another chat is putting files back there, though it works somewhere else.
            None if Restoring::covers(root, cx) => t!("handoff.back.restoring"),
            Some(InTheWay::Moved) => t!("handoff.back.moved"),
            Some(InTheWay::Others) => t!("handoff.back.others"),
            None => return false,
        };
        self.say_of_going_back(why.into_owned(), false, cx);
        true
    }

    /// The files go back, off the window's thread, and no AI that sees them is sent anything meanwhile. `then` says what
    /// follows, before the other chats hear that they are back.
    fn puts_files_back(
        &mut self,
        plan: Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &Plan, Result<(), Stop>, &mut Context<Self>) + 'static,
    ) {
        self.suelta_el_motor();
        let root = plan.root().to_path_buf();
        self.restoring = true;
        Restoring::starts(&root, cx);
        self.volver = Volver::EnEllo(t!("back.returning").into_owned());
        self.de_mudanza = true;
        cx.notify();
        let handle = sistema::asa(window);
        let does = cx.background_spawn(async move {
            let done = back::apply(&plan, &|path, size| papelera::manda(path, size, handle), DOES);
            (plan, done)
        });
        cx.spawn(async move |this, cx| {
            let (plan, done) = does.await;
            // All in one go: what waited for the files is sent once the chat is where it ends up.
            let told = this.update(cx, |this, cx| {
                (this.de_mudanza, this.restoring) = (false, false);
                this.volver = Volver::Nada;
                then(this, &plan, done, cx);
                Restoring::ends(&root, cx);
            });
            // The chat was taken away meanwhile.
            if told.is_err() {
                cx.update(|cx| Restoring::ends(&root, cx));
            }
        })
        .detach();
    }

    /// The session from before the refresh takes the place of the one of now. `kept`: the files went back, all but
    /// those, and how many more.
    fn takes_up(&mut self, back: Before, until: Option<String>, kept: Option<(Vec<String>, usize)>, cx: &mut Context<Self>) {
        let waits = |line: &&Line| line.n == back.n && line.back.is_none();
        let on_screen = self.charla.piezas.iter().rev().find_map(|piece| match piece {
            Pieza::Refreshed(line) => Some(line).filter(waits),
            _ => None,
        });
        let line = Line { back: Some(kept.is_some()), ..on_screen.cloned().unwrap_or_default() };
        self.suelta_el_motor();
        self.de_fondo.clear();
        self.permisos.clear();
        self.agentes.de_nuevo();
        self.suggestion.forget();
        self.enviado = Recado::default();
        self.a_lo_hablado(cx);
        self.ya_no_se_deshace(cx);
        let copy = Copias::de(&self.hilo.proyecto, cx).map(nota::al_empezar_en);
        let told = note::back_note(
            &self.hilo.proyecto,
            kept.as_ref().map(|kept| kept.0.as_slice()),
            kept.as_ref().map_or(0, |kept| kept.1),
        );
        self.hilo.take_up(back, until, &line, copy, told);
        self.hilo.remind_of_lock();
        (self.desde, self.tardo) = (None, None);
        self.nueva_pieza(Pieza::Refreshed(line), cx);
        self.empieza_otro_archivo();
        self.medidor_al_dia(false);
        self.guarda(cx);
        self.se_queda_quieta(cx);
        self.lista.update(cx, |list, cx| list.scroll_to_end(cx));
        cx.emit(AvisoHilo::Cambia);
    }

    /// What would happen, and the two ways there are to say yes.
    pub(super) fn going_back_card(&self, offer: &Offer, fits: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.t();
        let away = match &offer.of {
            Of::Away { folder, .. } => Some(folder),
            Of::Refresh { .. } => None,
        };
        let heading = match &offer.of {
            Of::Away { when: Some(when), .. } => t!("away.back_title_when", when = when),
            Of::Away { .. } => t!("away.back_title"),
            Of::Refresh { .. } => t!("handoff.back.title"),
        };
        // The project by its name, so that the list keeps its room. Another folder, whole.
        let chat = match away {
            Some(folder) if *folder == self.hilo.proyecto => t!("away.back_chat", folder = nombre_de(folder)),
            Some(folder) => t!("away.back_chat", folder = folder.display().to_string()),
            None => t!("handoff.back.chat"),
        };
        let close = boton("close-go-back", IconName::X, t!("back.dont_touch"))
            .xsmall()
            .on_click(cx.listener(|this, _, window, cx| _ = this.deja_lo_de_volver(window, cx)));
        let title = div()
            .h_flex()
            .gap_2p5()
            .pl_3()
            .pr_1p5()
            .pt(px(6.))
            .child(Icon::new(IconName::Undo2).small())
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(heading))
            .child(close);
        let line = |text: Cow<'static, str>| div().text_color(t.lana_media()).child(text);
        // The name, and at its side, or below if it does not fit, what happens to it.
        let row = |path: &str, what: Cow<'static, str>| {
            div()
                .h_flex()
                .flex_wrap()
                .justify_between()
                .gap_x(px(12.))
                .child(div().min_w_0().child(path.to_string()))
                .child(div().text_color(t.lana_tenue()).child(what))
        };
        let more = |count: usize| {
            (count > ROWS).then(|| line(t!("handoff.back.more", count = count - ROWS)))
        };
        let mut body = div()
            .id("going-back")
            .v_flex()
            .gap_1()
            .max_h(fits)
            .overflow_y_scroll()
            .pl(px(33.))
            .pr_3()
            .py_1()
            .line_height(rems(1.3))
            .child(line(chat));
        let mut changes = false;
        match &offer.files {
            Err(why) => body = body.child(div().pt_2().child(why.clone())),
            Ok(plan) => {
                changes = !plan.steps.is_empty();
                let head = if changes { t!("handoff.back.files") } else { t!("handoff.back.same_files") };
                if changes && plan.head_moved {
                    body = body.child(div().pt_2().child(t!("handoff.back.head_moved")));
                }
                let rows = plan.steps.iter().take(ROWS).map(|step| {
                    let what = match step.change {
                        Change::Rewritten => t!("handoff.back.rewritten"),
                        Change::Returns => t!("handoff.back.returns"),
                        Change::Recycled => t!("handoff.back.recycled"),
                    };
                    row(&step.path, what)
                });
                body = body.child(div().pt_2().child(head)).children(rows).children(more(plan.steps.len()));
                if !plan.stays.is_empty() {
                    let rows = plan.stays.iter().take(ROWS).map(|(path, why)| row(path, reason(*why)));
                    body = body.child(div().pt_2().child(t!("handoff.back.stay"))).children(rows);
                    body = body.children(more(plan.stays.len()));
                }
                if plan.outside > 0 {
                    let outside = match plan.outside {
                        1 => t!("handoff.back.outside_one"),
                        count => t!("handoff.back.outside", count = count),
                    };
                    body = body.child(div().pt_2().child(line(outside)));
                }
            }
        }
        let keep = if changes { t!("handoff.back.keep") } else { t!("handoff.back.button") };
        // From `/away` there is no chat to go back with the files left as they are.
        let keep = away.is_none().then(|| {
            Button::new("go-back-keep")
                .small()
                .outline()
                .label(keep)
                .on_click(cx.listener(|this, _, window, cx| this.goes_back(false, window, cx)))
        });
        let files = if away.is_some() { t!("away.back_put") } else { t!("handoff.back.with_files") };
        let with_files = changes.then(|| {
            Button::new("go-back-files")
                .small()
                .primary()
                .label(files)
                .on_click(cx.listener(|this, _, window, cx| this.goes_back(true, window, cx)))
        });
        let buttons = div().h_flex().flex_wrap().justify_end().gap_2().px_3().py_2().children(keep).children(with_files);
        caja(cx).child(title).child(body).child(buttons).into_any_element()
    }
}
