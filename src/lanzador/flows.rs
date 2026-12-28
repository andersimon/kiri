//! "What are you making?": the six tasks, how the person wants to work and the model each step goes with. The diagram
//! below is drawn in `diagram.rs`. For now it is only shown: "Empezar" does what it always did.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{TestSupportExt as _, *};

use super::{AvisoLanzador, Lanzador, cobro_de};
use crate::claves::Claves;
use crate::cuentas::{Cuentas, Situacion};
use crate::efectos;
use crate::flows::{self, ProjectFlow, Step, Task, Way, diagram_width, task_columns};
use crate::guardado::Gusto;
use crate::ias::{Ia, Instaladas};
use crate::listas::Listas;
use crate::modelos::Uso;
use crate::motor::Capacidades;
use crate::piezas::Pulsable as _;
use crate::selector::{AvisoSelector, Para};
use crate::tema::ConTintes as _;

/// How long the diagram takes to open, in seconds.
const OPENS: f32 = 0.22;

/// Something to press: Tab reaches it, and the mouse does not take the keyboard away from where one is typing (if it
/// did, the next Enter would press it again).
pub(super) fn pressable(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .pulsable(name)
        .tab_index(0)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

impl Lanzador {
    fn flow(&self) -> Option<&ProjectFlow> {
        flows::find(&self.flows, self.proyecto.as_deref()?)
    }

    /// What is being made in this project. With nothing, Lup works as usual.
    fn task(&self) -> Option<Task> {
        self.flow()?.task
    }

    pub(super) fn way(&self) -> Way {
        self.flow().map(|flow| flow.way).unwrap_or_default()
    }

    fn change_flow(&mut self, change: impl FnOnce(&mut ProjectFlow), cx: &mut Context<Self>) {
        let Some(project) = &self.proyecto else { return };
        change(flows::edit(&mut self.flows, project));
        cx.emit(AvisoLanzador::Flows);
        cx.notify();
    }

    /// Pressing the one already chosen removes it.
    fn choose_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let new = (self.task() != Some(task)).then_some(task);
        self.opening_since = new.filter(|_| !cx.reduce_motion()).map(|_| Instant::now());
        self.change_flow(|flow| flow.task = new, cx);
        self.pide_listas(cx);
    }

    /// The AIs whose models have to be known to show the diagram.
    pub(super) fn flow_ais(&self) -> Vec<Ia> {
        let Some(flow) = self.flow().filter(|flow| flow.task.is_some()) else { return vec![] };
        std::iter::once(Ia::Claude).chain(flow.changed.iter().map(|one| one.pick.ia)).collect()
    }

    pub(super) fn knows_for(&self, pick: &Gusto, cx: &App) -> Arc<Capacidades> {
        let folder = self.proyecto.as_deref();
        let own = folder.and_then(|folder| Listas::de(pick.ia, folder, cx)).unwrap_or_default();
        Claves::sabe(pick.ia, pick.clave_de.as_deref(), own, cx)
    }

    fn default_for(&self, step: &Step, cx: &App) -> Option<Gusto> {
        let here = Instaladas::de(Ia::Claude, cx).is_some();
        let usable = here && Cuentas::como_esta(Ia::Claude, cx) != Situacion::FaltaEntrar;
        let claude = usable.then(|| self.knows_for(&Gusto::de_serie(Ia::Claude), cx));
        let above = self.quienes(cx).first().map(|ia| Gusto::de(*ia, &self.gustos));
        let costs = |pick: &Gusto| cobro_de(pick, self.proyecto.as_deref(), cx).puede_costar();
        flows::default_pick(step.maker, claude.as_deref(), above.as_ref(), costs)
    }

    /// What a step goes with: what was changed, if its program is still here, or the default.
    pub(super) fn step_pick(&self, step: &Step, cx: &App) -> Option<Gusto> {
        let changed = self.flow().and_then(|flow| flow.pick(step.key));
        let changed = changed.filter(|pick| Instaladas::de(pick.ia, cx).is_some());
        changed.cloned().or_else(|| self.default_for(step, cx))
    }

    fn find_step(&self, key: &str) -> Option<&'static Step> {
        self.task()?.steps().iter().find(|step| step.key == key)
    }

    /// The usual model list, set on what that step has.
    pub(super) fn step_list(&self, key: &str, cx: &App) -> Option<Para> {
        let pick = self.step_pick(self.find_step(key)?, cx);
        let here = Instaladas::cuales(cx);
        let changes = pick.as_ref().map(|pick| pick.ia).or_else(|| here.first().copied())?;
        // For the others, the usual: a key set for one thread does not slip into a step.
        let usual = self.gustos_para_guardar();
        let pick_of = |ia: Ia| match &pick {
            Some(pick) if pick.ia == ia => pick.clone(),
            _ => Gusto::de(ia, &usual),
        };
        Some(Para::Todos {
            usos: here.into_iter().map(|ia| Uso::sin_empezar(pick_of(ia))).collect(),
            cambia: Some(changes),
            elegidas: pick.iter().map(|pick| pick.ia).collect(),
            carpeta: self.proyecto.clone(),
        })
    }

    pub(super) fn open_step(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.open_step == Some(key);
        self.cierra(window, cx);
        let Some(list) = self.step_list(key, cx).filter(|_| !was_open) else { return };
        self.open_step = Some(key);
        self.open_selector(list, "", window, cx);
    }

    /// What is chosen in a step's list changes that step, and nothing else.
    pub(super) fn on_step_list(
        &mut self,
        key: &'static str,
        event: &AvisoSelector,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // It stays open.
            AvisoSelector::Piensa(pick) | AvisoSelector::Paga(pick) => return self.change_step(key, pick, cx),
            AvisoSelector::Modelo(pick) => self.change_step(key, pick, cx),
            AvisoSelector::Claves => cx.emit(AvisoLanzador::Claves),
            AvisoSelector::Conecta(ia, what) => cx.emit(AvisoLanzador::Conecta(*ia, *what)),
            _ => {}
        }
        self.cierra(window, cx);
    }

    fn change_step(&mut self, key: &'static str, pick: &Gusto, cx: &mut Context<Self>) {
        let Some(step) = self.find_step(key) else { return };
        // Going back to the default is not having changed it.
        let changed = Some(pick.clone()).filter(|pick| Some(pick) != self.default_for(step, cx).as_ref());
        self.change_flow(|flow| flow.set_pick(key, changed), cx);
        self.pide_listas(cx);
    }

    /// The six cards or, with one chosen, all of them in a row with its diagram below. With no folder it is not offered.
    pub(super) fn what_are_you_making(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.proyecto.as_ref()?;
        let t = cx.t();
        let space = self.space.sitio().map_or(680., |place| f32::from(place.size.width));
        let (width, out) = diagram_width(space);
        // How much bigger than usual the font is.
        let scale = (f32::from(window.rem_size()) / 15.).clamp(0.8, 1.4);
        let entered = efectos::frena((self.hebras.read(cx).entrado() - 0.6) / 0.4);
        let question = div().font_weight(FontWeight::SEMIBOLD).child("What are you making?");
        let all = div().v_flex().gap_3().pt_2().opacity(entered).child(question);
        let Some(task) = self.task() else {
            let columns = task_columns(width - 2. * out, scale);
            return Some(all.child(self.task_cards(columns, cx)).into_any_element());
        };
        let so_far = self.opening_since.map_or(1., |since| efectos::frena(since.elapsed().as_secs_f32() / OPENS));
        if so_far < 1. {
            window.request_animation_frame();
        } else {
            self.opening_since = None;
        }
        let diagram = self.diagram(task, width, (space - width) / 2., scale, cx);
        let opened = div()
            .v_flex()
            .gap_3()
            .relative()
            .top(px(6. * (1. - so_far)))
            .opacity(so_far)
            .child(self.ways(task, cx))
            .child(div().flex_none().w(px(width)).ml(px(-out)).pt_1().child(diagram))
            .child(
                div()
                    .text_sm()
                    .text_color(t.lana_tenue())
                    .child("Just a preview for now: when you start, the model above does it all."),
            );
        Some(all.child(self.task_chips(task, cx)).child(opened).into_any_element())
    }

    fn task_cards(&self, columns: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let card = |n: usize, task: Task, cx: &mut Context<Self>| {
            pressable(("task", n), format!("{}. {}", task.name(), task.tagline()))
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .p_3()
                .rounded(px(10.))
                .border_1()
                .border_color(t.hebra())
                .bg(t.hondo())
                .hover(|card| card.bg(t.roce()).border_color(t.hebra_fuerte()))
                .focus_visible(|card| card.border_color(t.lana()))
                .child(Icon::new(task.icon()).size(px(18.)).text_color(t.lana_media()))
                .child(div().pt_1().font_weight(FontWeight::SEMIBOLD).child(task.name()))
                .child(div().text_sm().line_height(rems(1.2)).text_color(t.lana_tenue()).child(task.tagline()))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_task(task, cx)))
                .test_support()
        };
        let rows: Vec<_> = Task::ALL
            .chunks(columns)
            .enumerate()
            .map(|(row, tasks)| {
                let cards: Vec<_> =
                    tasks.iter().enumerate().map(|(n, task)| card(row * columns + n, *task, cx)).collect();
                div().flex().flex_row().gap_2().children(cards)
            })
            .collect();
        div().v_flex().gap_2().children(rows)
    }

    fn task_chips(&self, chosen: Task, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let chip = |(n, task): (usize, Task)| {
            let on = task == chosen;
            let name = task.name();
            let said = if on { format!("Remove {name} and work without steps") } else { name.to_string() };
            // The same id as its card: whoever came here with the keyboard stays on it.
            pressable(("task", n), said)
                .h_flex()
                .flex_none()
                .gap_1p5()
                .h(px(30.))
                .px_2p5()
                .rounded(px(8.))
                .border_1()
                .border_color(if on { t.lana_media() } else { t.hebra() })
                .text_sm()
                .text_color(if on { t.lana() } else { t.lana_media() })
                .map(|chip| match on {
                    true => chip.bg(t.pulsado()),
                    false => chip.hover(|chip| chip.bg(t.roce())),
                })
                .focus_visible(|chip| chip.border_color(t.lana()))
                .child(Icon::new(task.icon()).size(px(14.)))
                .child(name)
                .when(on, |chip| {
                    let tip = "Press again to remove it: Lup works as usual, without steps";
                    chip.child(Icon::new(IconName::X).size(px(12.)).text_color(t.lana_tenue()))
                        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose_task(task, cx)))
                .test_support()
        };
        div().flex().flex_row().flex_wrap().gap_1p5().children(Task::ALL.into_iter().enumerate().map(chip))
    }

    /// The task's line, the question of how to work and what will be checked.
    fn ways(&self, task: Task, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.t();
        let chosen = self.way();
        let choice = |(n, way): (usize, Way)| {
            let on = way == chosen;
            pressable(("way", n), way.name())
                .aria_selected(on)
                .h_flex()
                .h(px(26.))
                .px_2p5()
                .rounded(px(7.))
                .border_1()
                .border_color(transparent_black())
                .text_sm()
                .text_color(if on { t.lana() } else { t.lana_tenue() })
                .map(|button| match on {
                    true => button.bg(t.pulsado()),
                    false => button.hover(|button| button.bg(t.roce())),
                })
                .focus_visible(|button| button.border_color(t.lana()))
                .child(way.name())
                .on_click(cx.listener(move |this, _, _, cx| this.change_flow(|flow| flow.way = way, cx)))
                .test_support()
        };
        let choices = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.hebra())
            .children(Way::ALL.into_iter().enumerate().map(choice));
        div()
            .v_flex()
            .gap_2()
            .child(div().pt_1().text_lg().font_weight(FontWeight::SEMIBOLD).child(task.tagline()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_x_3()
                    .gap_y_1p5()
                    .child(div().text_sm().text_color(t.lana_media()).child("How do you want to work?"))
                    .child(choices),
            )
            .child(div().text_sm().text_color(t.lana_tenue()).child(chosen.summary(task)))
    }
}
