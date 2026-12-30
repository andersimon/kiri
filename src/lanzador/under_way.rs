//! The card of a project that is already under way, above "What are you making?": where it was left and how to go on.
//! What it knows comes from `crate::under_way`. An empty folder has none, and starts as always.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Lanzador;
use crate::efectos;
use crate::flows::Task;
use crate::ias::Ia;
use crate::sugerencias::nombra;
use crate::tema::ConTintes as _;
use crate::under_way::UnderWay;

/// What is known of the folder that is chosen.
#[derive(Default)]
pub(super) enum Stands {
    /// It is being looked at: nothing is offered yet, so that nothing jumps.
    #[default]
    Looking,
    /// There is nothing to carry on with.
    New,
    UnderWay {
        project: UnderWay,
        /// The person has asked for the seven cards.
        something_else: bool,
    },
}

impl Stands {
    /// It has been looked at, now or again: what the person had asked for stays.
    pub fn known(&mut self, found: Option<UnderWay>) {
        let asked = matches!(self, Self::UnderWay { something_else: true, .. });
        *self = found.map_or(Self::New, |project| Self::UnderWay { project, something_else: asked });
    }

    /// Whether the seven cards are to be seen when none is chosen.
    pub fn offers_all(&self) -> bool {
        matches!(self, Self::New | Self::UnderWay { something_else: true, .. })
    }
}

impl Lanzador {
    /// Looks at the folder, on its own: git can take a while in a big one, and nothing else waits for it.
    pub(super) fn sees_where_it_is(&self, cx: &mut Context<Self>) {
        let Some(folder) = self.proyecto.clone() else { return };
        let looks = cx.background_spawn({
            let folder = folder.clone();
            async move { crate::under_way::look(&folder) }
        });
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            this.update(cx, |this, cx| {
                if this.proyecto.as_ref() == Some(&folder) {
                    this.stands.known(found);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn where_it_is(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Stands::UnderWay { project, something_else } = &self.stands else { return None };
        self.proyecto.as_ref().filter(|_| self.runs.is_empty())?;
        let t = cx.t();
        let entered = efectos::frena((self.hebras.read(cx).entrado() - 0.6) / 0.4);
        let line = |said: String| div().text_sm().line_height(rems(1.3)).text_color(t.lana_media()).line_clamp(2).child(said);
        let what = project.what().map(|what| div().text_sm().text_color(t.lana_tenue()).child(what));
        let title = div()
            .h_flex()
            .flex_wrap()
            .gap_x_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("under_way.title").into_owned()))
            .children(what);
        let on = Button::new("carry-on")
            .primary()
            .small()
            .label(t!("under_way.continue"))
            .on_click(cx.listener(|this, _, window, cx| this.carries_on(window, cx)));
        let does = |id: &'static str, task: Task, label: String, cx: &mut Context<Self>| {
            Button::new(id)
                .outline()
                .small()
                .icon(Icon::new(task.icon()))
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.goes_for(task, window, cx)))
        };
        let other = (!something_else && self.task().is_none()).then(|| {
            Button::new("something-else")
                .ghost()
                .small()
                .icon(Icon::new(IconName::Ellipsis))
                .label(t!("under_way.else"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Stands::UnderWay { something_else, .. } = &mut this.stands {
                        *something_else = true;
                    }
                    cx.notify();
                }))
        });
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .pt_1()
            .child(on)
            .child(does("add-something", Task::Code, t!("under_way.add").into_owned(), cx))
            .child(does("fix-something", Task::Fix, t!("under_way.fix").into_owned(), cx))
            .children(other);
        let card = div()
            .v_flex()
            .gap_2()
            .p_4()
            .rounded(px(10.))
            .border_1()
            .border_color(t.hebra())
            .bg(t.hondo())
            .opacity(entered)
            .child(title)
            .children(project.lines().into_iter().map(line))
            .child(buttons);
        Some(card.into_any_element())
    }

    /// Leaves the first message in the box, for the person to read, change and send. Pressing it again adds nothing.
    fn carries_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Stands::UnderWay { project, .. }, Some(folder)) = (&self.stands, &self.proyecto) else { return };
        let to_claude = self.quienes(cx).iter().all(|ia| *ia == Ia::Claude);
        let named: Vec<String> = project.notes.iter().map(|note| nombra(&folder.join(note), None, folder, to_claude)).collect();
        let message = project.message(&named);
        if !self.escrito(cx).contains(&message) {
            self.deja_escrito(&message, window, cx);
        }
        self.entrada.focus_handle(cx).focus(window, cx);
    }

    fn goes_for(&mut self, task: Task, window: &mut Window, cx: &mut Context<Self>) {
        if self.task() != Some(task) {
            self.choose_task(task, cx);
        }
        self.entrada.focus_handle(cx).focus(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::Stands;
    use crate::under_way::UnderWay;

    #[test]
    fn the_seven_cards_wait_until_it_is_known_and_stay_once_asked_for() {
        let mut stands = Stands::default();
        assert!(!stands.offers_all(), "nothing jumps while it is looked at");
        stands.known(None);
        assert!(stands.offers_all());
        stands.known(Some(UnderWay::default()));
        assert!(!stands.offers_all());
        if let Stands::UnderWay { something_else, .. } = &mut stands {
            *something_else = true;
        }
        // It is looked at again each time a turn ends.
        stands.known(Some(UnderWay { changed: 3, ..Default::default() }));
        assert!(stands.offers_all());
    }
}
