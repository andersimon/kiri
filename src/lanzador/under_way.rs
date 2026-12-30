//! The card of a project that is already under way, under the box: where it was left and how to go on. What it knows
//! comes from `crate::under_way`. An empty folder has none, and starts as always. Its buttons send nothing: each leaves
//! the start of a first message in the box.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::*;
use rust_i18n::t;

use super::Lanzador;
use crate::efectos;
use crate::ias::Ia;
use crate::sugerencias::nombra;
use crate::tema::ConTintes as _;
use crate::under_way::Start;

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
                    this.under_way = found;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn where_it_is(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project = self.under_way.as_ref()?;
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
        let goes = |button: Button, start: Start, cx: &mut Context<Self>| {
            button.small().on_click(cx.listener(move |this, _, window, cx| this.starts_with(start, window, cx)))
        };
        let on = Button::new("carry-on").primary().label(t!("under_way.continue"));
        let add = Button::new("add-something").outline().icon(Icon::new(IconName::CodeXml)).label(t!("under_way.add"));
        let fix = Button::new("fix-something").outline().icon(Icon::new(IconName::Wrench)).label(t!("under_way.fix"));
        let other = Button::new("something-else").ghost().icon(Icon::new(IconName::Ellipsis)).label(t!("under_way.else"));
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .pt_1()
            .child(goes(on, Start::CarryOn, cx))
            .child(goes(add, Start::Add, cx))
            .child(goes(fix, Start::Fix, cx))
            .child(goes(other, Start::Else, cx));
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

    /// Leaves a first message in the box, for the person to finish, change and send. Pressing it again adds nothing.
    fn starts_with(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(project), Some(folder)) = (&self.under_way, &self.proyecto) else { return };
        let to_claude = self.quienes(cx).iter().all(|ia| *ia == Ia::Claude);
        let named: Vec<String> = project.notes.iter().map(|note| nombra(&folder.join(note), None, folder, to_claude)).collect();
        let message = project.message(start, &named);
        let written = self.escrito(cx);
        if !written.contains(&message) {
            // One of these left untouched makes way for this one. What the person wrote stays in front.
            let kept = Start::ALL.into_iter().find_map(|other| written.strip_suffix(&project.message(other, &named)));
            let kept = kept.unwrap_or(&written).trim_end();
            let all = if kept.is_empty() { message } else { format!("{kept}\n\n{message}") };
            self.entrada.update(cx, |entrada, cx| {
                // Put into an empty box, the cursor ends up after it, where the person goes on writing.
                entrada.set_value("", window, cx);
                entrada.insert(all, window, cx);
            });
            cx.notify();
        }
        self.entrada.focus_handle(cx).focus(window, cx);
    }
}
