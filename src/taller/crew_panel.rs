//! "Agent crew": who does each role, with which model, and the profile of `@review`. Opened from Ctrl K and the gear menu.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Escape;
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::Taller;
use crate::claves::Claves;
use crate::crew::{self, Profile, Role};
use crate::cuentas::{Cuentas, Situacion};
use crate::flotante::Junto;
use crate::guardado::Gusto;
use crate::ias::{Ia, Instaladas};
use crate::listas::Listas;
use crate::modelos::Uso;
use crate::selector::{AvisoSelector, Cual, Para, Selector, colgador};
use crate::tema::ConTintes as _;

pub(super) struct CrewPanel {
    foco: FocusHandle,
    /// The list of models, while it is open, and whose slot it is for.
    selector: Option<(Role, Entity<Selector>, Subscription)>,
    decepticon: bool,
    /// What the modal is editing. Saving copies it to the project's memory.
    draft: crew::Crew,
    dirty: bool,
}

impl Taller {
    pub(super) fn open_crew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let foco = cx.focus_handle();
        foco.focus(window, cx);
        let folder = self.memoria.proyecto.clone();
        if let Some(folder) = &folder {
            Listas::recuerda(Ia::Claude, folder, cx);
        }
        let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
        let files = [home.map(|home| home.join(".claude.json")), folder.map(|folder| folder.join(".mcp.json"))];
        let decepticon = files.into_iter().flatten().any(|file| std::fs::read_to_string(file).is_ok_and(|read| crew::has_decepticon(&read)));
        let draft = self.memoria.crew.clone();
        self.crew_panel = Some(CrewPanel { foco, selector: None, decepticon, draft, dirty: false });
        cx.notify();
    }

    pub(super) fn close_crew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What was changed is kept, as it was before the Save button existed.
        self.crew_commit(cx);
        self.crew_panel = None;
        self.vuelve(window, cx);
        cx.notify();
    }

    fn crew_commit(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.crew_panel else { return };
        if !panel.dirty {
            return;
        }
        self.memoria.crew = panel.draft.clone();
        panel.dirty = false;
        self.guarda(cx);
        cx.notify();
    }

    fn crew_edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut crew::Crew)) {
        let Some(panel) = &mut self.crew_panel else { return };
        let before = panel.draft.clone();
        change(&mut panel.draft);
        if panel.draft != before {
            panel.dirty = true;
        }
        cx.notify();
    }

    fn crew_models(&self, ia: Ia, slot: Option<&Gusto>, cx: &App) -> Option<String> {
        let folder = self.memoria.proyecto.clone().unwrap_or_default();
        let own = Listas::de(ia, &folder, cx).unwrap_or_default();
        let known = Claves::sabe(ia, slot.and_then(|slot| slot.clave_de.as_deref()), own, cx);
        slot.and_then(|slot| Uso::sin_empezar(slot.clone()).nombre(&known))
    }

    /// The real supported effort levels for the slot's chosen model.
    fn crew_efforts(&self, slot: Option<&Gusto>, cx: &App) -> Vec<&'static str> {
        let Some(slot) = slot else { return vec![] };
        let folder = self.memoria.proyecto.clone().unwrap_or_default();
        let own = Listas::de(slot.ia, &folder, cx).unwrap_or_default();
        let known = Claves::sabe(slot.ia, slot.clave_de.as_deref(), own, cx);
        Uso::sin_empezar(slot.clone())
            .regla(&known)
            .map(|rule| rule.pasos.into_iter().map(|step| step.valor).collect())
            .unwrap_or_default()
    }

    /// Claude's models, if there is an account of Claude's here to suggest them for.
    fn crew_suggestion(&self, cx: &App) -> std::collections::BTreeMap<Role, Gusto> {
        let here = Instaladas::cuales(cx).contains(&Ia::Claude) && Cuentas::como_esta(Ia::Claude, cx) != Situacion::FaltaEntrar;
        let folder = self.memoria.proyecto.clone().unwrap_or_default();
        let known = Listas::de(Ia::Claude, &folder, cx).filter(|_| here).unwrap_or_default();
        crew::suggested(&known.modelos)
    }

    fn crew_list(&self, role: Role, cx: &App) -> Para {
        let slot = self.crew_panel.as_ref().and_then(|panel| panel.draft.slots.get(&role));
        let usos: Vec<Uso> = Instaladas::cuales(cx)
            .into_iter()
            .filter(|ia| ia.conversa())
            .map(|ia| {
                let chosen = slot.filter(|slot| slot.ia == ia).or_else(|| self.memoria.gustos.iter().find(|gusto| gusto.ia == ia));
                Uso::sin_empezar(chosen.cloned().unwrap_or(Gusto { ia, modelo: None, esfuerzo: None, clave_de: None }))
            })
            .collect();
        let ia = slot.map(|slot| slot.ia).or_else(|| usos.first().map(|uso| uso.gusto.ia)).unwrap_or(Ia::Claude);
        Para::Todos { usos, cambia: Some(ia), elegidas: vec![ia], carpeta: self.memoria.proyecto.clone() }
    }

    fn crew_slot(&mut self, role: Role, gusto: Option<Gusto>, cx: &mut Context<Self>) {
        self.crew_edit(cx, |crew| {
            match gusto {
                Some(gusto) => crew.slots.insert(role, gusto),
                None => crew.slots.remove(&role),
            };
        });
    }

    fn crew_effort(&mut self, role: Role, effort: Option<&str>, cx: &mut Context<Self>) {
        self.crew_edit(cx, |crew| {
            crew.efforts.insert(role, effort.map(String::from));
        });
    }

    fn crew_profile(&mut self, profile: Profile, cx: &mut Context<Self>) {
        self.crew_edit(cx, |crew| crew.profile = profile);
    }

    fn crew_chooses(&mut self, role: Role, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.crew_panel.as_ref().and_then(|panel| panel.selector.as_ref()).is_some_and(|(open, ..)| *open == role);
        if open {
            return self.crew_list_closes(window, cx);
        }
        let para = self.crew_list(role, cx);
        let selector = cx.new(|cx| Selector::nuevo(para, "", window, cx));
        let hears = cx.subscribe_in(&selector, window, move |this, _, said, window, cx| {
            match said {
                AvisoSelector::Marca(ia) => this.crew_slot(role, Some(Gusto { ia: *ia, modelo: None, esfuerzo: None, clave_de: None }), cx),
                AvisoSelector::Modelo(gusto) => this.crew_slot(role, Some(gusto.clone()), cx),
                // The list stays open: how much it thinks, or what it is paid with.
                AvisoSelector::Piensa(gusto) | AvisoSelector::Paga(gusto) => return this.crew_slot(role, Some(gusto.clone()), cx),
                AvisoSelector::Claves => this.abre_las_claves(window, cx),
                AvisoSelector::Conecta(ia, paso) => {
                    this.crew_panel = None;
                    return this.abre_tus_ias(*ia, *paso, window, cx);
                }
                _ => {}
            }
            this.crew_list_closes(window, cx);
        });
        if let Some(panel) = &mut self.crew_panel {
            panel.selector = Some((role, selector, hears));
        }
        cx.notify();
    }

    fn crew_list_closes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.crew_panel {
            panel.selector = None;
            panel.foco.focus(window, cx);
        }
        cx.notify();
    }

    /// The list of models over the panel.
    pub(super) fn crew_list_shown(&self, cx: &mut Context<Self>) -> Option<Deferred> {
        let (role, selector, _) = self.crew_panel.as_ref()?.selector.as_ref()?;
        let para = self.crew_list(*role, cx);
        Selector::flota(selector, para, |button| Junto::a(button), cx).map(|list| list.with_priority(2))
    }

    fn crew_row(&self, role: Role, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let panel = self.crew_panel.as_ref();
        let draft = panel.map(|panel| &panel.draft);
        let slot = draft.and_then(|crew| crew.slots.get(&role)).cloned();
        let effort = draft.and_then(|crew| crew.shown_effort(role));
        let levels = self.crew_efforts(slot.as_ref(), cx);
        let label = match &slot {
            None => t!("crew.same").into_owned(),
            Some(slot) => {
                let mut said = slot.ia.nombre().to_string();
                let shown = draft.and_then(|crew| crew.shown_effort(role));
                for more in [self.crew_models(slot.ia, Some(slot), cx), shown].into_iter().flatten() {
                    said = format!("{said} · {more}");
                }
                said
            }
        };
        let percha = panel.and_then(|panel| panel.selector.as_ref()).and_then(|(open, selector, _)| {
            let selector = selector.read(cx);
            let cual: Cual = selector.cual();
            selector.percha(cual).filter(|_| *open == role)
        });
        let mut button = Button::new(("crew-model", role as usize))
            .outline()
            .small()
            .min_w_0()
            .child(div().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _, window, cx| this.crew_chooses(role, window, cx)));
        button.style().flex_shrink = Some(1.);
        let picker = colgador(percha, button).flex().flex_1().min_w_0();
        let off_on = effort.is_none();
        let off_button = Button::new(SharedString::from(format!("crew-effort-{}-off", role as usize)))
            .xsmall()
            .when(off_on, |button| button.primary())
            .when(!off_on, |button| button.ghost())
            .label(t!("crew.effort.off"))
            .on_click(cx.listener(move |this, _, _, cx| this.crew_effort(role, None, cx)));
        let level_buttons = levels.into_iter().map(|level| {
            let on = effort.as_deref() == Some(level);
            let label = crate::modelos::nombre_del_nivel(level).unwrap_or(level);
            Button::new(SharedString::from(format!("crew-effort-{}-{level}", role as usize)))
                .xsmall()
                .when(on, |button| button.primary())
                .when(!on, |button| button.ghost())
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.crew_effort(role, Some(level), cx)))
        });
        let effort_pill = div()
            .h_flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(9.))
            .border_1()
            .border_color(t.line())
            .child(off_button)
            .children(level_buttons);
        let paid = slot.as_ref().is_some_and(|slot| slot.clave_de.is_some());
        let unguarded = slot.as_ref().is_some_and(|slot| !crate::conversacion::guards(role, slot.ia));
        // The limits are kept when the AI asks. These have not been seen to ask before everything.
        let trusts = |slot: &Gusto| matches!(slot.ia, Ia::Antigravity | Ia::Copilot | Ia::Grok | Ia::Gemini);
        let trusted = slot.as_ref().filter(|slot| role != Role::Code && trusts(slot)).map(|slot| slot.ia.nombre());
        let clear = slot.map(|_| {
            Button::new(("crew-clear", role as usize))
                .ghost()
                .xsmall()
                .label("×")
                .accessibility_label(t!("crew.same"))
                .on_click(cx.listener(move |this, _, _, cx| this.crew_slot(role, None, cx)))
        });
        let profiles = (role == Role::Review).then(|| {
            div().h_flex().gap(px(2.)).p(px(2.)).rounded(px(9.)).border_1().border_color(t.line()).children(Profile::ALL.map(|profile| {
                let on = draft.is_some_and(|crew| crew.profile == profile);
                Button::new(("crew-profile", profile as usize))
                    .xsmall()
                    .when(on, |button| button.primary())
                    .when(!on, |button| button.ghost())
                    .label(t!(format!("crew.profile.{}", profile.name())))
                    .on_click(cx.listener(move |this, _, _, cx| this.crew_profile(profile, cx)))
            }))
        });
        div()
            .v_flex()
            .gap(px(6.))
            .py(px(10.))
            .border_b_1()
            .border_color(t.line())
            .child(
                div()
                    .h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(58.)).flex_none().font_weight(FontWeight::SEMIBOLD).child(role.sign()))
                    .child(picker)
                    .child(effort_pill)
                    .children(clear),
            )
            .child(div().w_full().text_sm().text_color(t.ink_muted()).child(t!(role.does())))
            .children(paid.then(|| div().text_xs().text_color(t.waits()).child(t!("crew.paid_row"))))
            .children(unguarded.then(|| div().text_xs().text_color(t.waits()).child(t!("crew.unguarded"))))
            .children(trusted.map(|ai| div().text_xs().text_color(t.waits()).child(t!("crew.as_it_asks", ai = ai))))
            .children(profiles.map(|profiles| div().h_flex().child(profiles)))
    }

    pub(super) fn crew_panel_shown(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.crew_panel.as_ref()?;
        let t = cx.t();
        let suggestion = self.crew_suggestion(cx);
        let rows: Vec<Div> = Role::ALL.into_iter().map(|role| self.crew_row(role, cx)).collect();
        let head = div()
            .h_flex()
            .items_start()
            .gap(px(12.))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().text_size(rems(1.25)).font_weight(FontWeight::SEMIBOLD).child(t!("crew.title")))
                    .child(div().text_sm().text_color(t.ink_muted()).child(t!("crew.how"))),
            )
            .child(
                Button::new("crew-close")
                    .ghost()
                    .small()
                    .label("×")
                    .accessibility_label(t!("crew.close"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_crew(window, cx))),
            );
        let foot = div()
            .h_flex()
            .items_center()
            .gap(px(12.))
            .pt(px(12.))
            .child(
                Button::new("crew-suggested")
                    .small()
                    .outline()
                    .label(t!("crew.suggested"))
                    .tooltip(t!("crew.suggested_help"))
                    .disabled(suggestion.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.crew_edit(cx, |crew| {
                            crew.slots.extend(suggestion.clone());
                            crew.efforts.clear();
                        });
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(if panel.dirty { t.waits() } else { t.good() })
                    .child(if panel.dirty { t!("crew.unsaved").into_owned() } else { t!("crew.saved").into_owned() }),
            )
            .child(
                Button::new("crew-save")
                    .small()
                    .primary()
                    .label(t!("crew.save"))
                    .disabled(!panel.dirty)
                    .on_click(cx.listener(|this, _, _, cx| this.crew_commit(cx))),
            )
            .children(panel.decepticon.then(|| div().text_sm().text_color(t.ink_muted()).child(t!("crew.decepticon"))));
        let veil = div()
            .id("crew-veil")
            .absolute()
            .inset_0()
            .occlude()
            .bg(black().opacity(if t.oscuro { 0.35 } else { 0.18 }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_crew(window, cx)))
            .child(
                div()
                    .id("crew-panel")
                    .v_flex()
                    .mx_auto()
                    .mt(px(64.))
                    .w(px(660.))
                    .max_w(relative(0.94))
                    .max_h(relative(0.86))
                    .overflow_y_scroll()
                    .p(px(20.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(t.line_strong())
                    .bg(t.card())
                    .shadow_lg()
                    .track_focus(&panel.foco)
                    .key_context("Input")
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        cx.stop_propagation();
                        this.close_crew(window, cx);
                    }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(head)
                    .children(rows)
                    .child(foot),
            );
        Some(veil.into_any_element())
    }
}
