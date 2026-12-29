//! The studio: a pane like that of the changes, with the project's shots in a strip and, under it, the card of the one that is
//! chosen or of the next. Here the film is put together and the cast is kept.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::card::{ShotCard, how_it_goes};
use super::manifest::{Shot, State};
use super::reel::Reel;
use crate::piezas::{Pulsable as _, boton};
use crate::tema::ConTintes as _;

pub struct Studio {
    reel: Entity<Reel>,
    card: Entity<ShotCard>,
    strip: ScrollHandle,
    /// How many shots there were, to go to the end when there is one more.
    had: usize,
    _look: [Subscription; 2],
}

impl Focusable for Studio {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.card.focus_handle(cx)
    }
}

impl Studio {
    pub fn new(project: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reel = Reel::of(project, cx);
        let card = cx.new(|cx| ShotCard::new(reel.clone(), None, true, window, cx));
        let look = [
            cx.observe(&reel, |this: &mut Self, reel, cx| {
                let now = reel.read(cx).shots().len();
                if now > this.had {
                    this.strip.scroll_to_item(now - 1);
                }
                this.had = now;
                cx.notify();
            }),
            cx.observe(&card, |_, _, cx| cx.notify()),
        ];
        let had = reel.read(cx).shots().len();
        Self { reel, card, strip: ScrollHandle::new(), had, _look: look }
    }

    /// Starts a new shot, with this said. What was being written stays if there is nothing to say.
    pub fn writes(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.card.update(cx, |card, cx| {
            if !prompt.is_empty() || card.shot().is_some() {
                card.writes(prompt, window, cx);
            }
        });
    }

    /// Opens on that shot.
    pub fn shows(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.card.update(cx, |card, cx| card.shows(id, window, cx));
    }

    fn one(&self, n: usize, shot: &Shot, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.card.read(cx).shot() == Some(shot.id.as_str());
        let picture = shot.frames.first().and_then(|path| self.reel.update(cx, |reel, cx| reel.picture(path, cx)));
        let stopping = self.reel.read(cx).queue().is_stopping(&shot.id);
        let t = cx.t();
        let bad = matches!(shot.state, State::Failed { .. } | State::Unknown | State::NotSaved { .. });
        let state = (shot.state != State::Ready || picture.is_none()).then(|| how_it_goes(shot, stopping));
        let (id, kept, keeps) = (shot.id.clone(), shot.kept, shot.id.clone());
        let name = format!("{}: {}", shot.id, shot.prompt);
        div()
            .id(("shot", n))
            .pulsable(name)
            .tab_index(0)
            .v_flex()
            .flex_none()
            .w(px(148.))
            .gap_1()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .v_flex()
                    .items_center()
                    .justify_center()
                    .h(px(83.))
                    .rounded(px(7.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(if chosen { t.lana() } else { t.hebra() })
                    .bg(t.hondo())
                    .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain)))
                    .children(state.map(|state| {
                        div().px_2().text_center().text_xs().text_color(if bad { t.grana() } else { t.lana_media() }).child(state)
                    })),
            )
            .child(
                div()
                    .h_flex()
                    .gap_1()
                    .text_xs()
                    .child(div().text_color(if chosen { t.lana() } else { t.lana_media() }).child(shot.id.clone()))
                    .child(div().min_w_0().truncate().text_color(t.lana_tenue()).child(shot.size.clone()))
                    .child(div().flex_1())
                    .when(shot.state == State::Ready, |row| {
                        let label = if kept { t!("studio.film.unkeep") } else { t!("studio.film.keep") };
                        let color = if kept { t.lana() } else { t.lana_tenue() };
                        row.child(
                            boton(("keep", n), IconName::Check, label)
                                .xsmall()
                                .icon(Icon::new(if kept { IconName::CircleCheck } else { IconName::Circle }).text_color(color))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.reel.update(cx, |reel, cx| reel.keeps(&keeps, !kept, cx));
                                })),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.shows(&id, window, cx)))
            .into_any_element()
    }

    fn film(&self, shots: &[Shot], cx: &mut Context<Self>) -> Option<Div> {
        let reel = self.reel.read(cx);
        let kept = shots.iter().filter(|shot| shot.kept && shot.state == State::Ready).count();
        let film: Option<String> = reel.last_film().map(|film| film.clip).filter(|film| reel.clip(film).is_some());
        let (ffmpeg, stitching) = (reel.has_ffmpeg(), reel.is_stitching());
        if kept == 0 && film.is_none() {
            return None;
        }
        let said = match kept {
            _ if stitching => t!("studio.film.making"),
            0 => t!("studio.film.done"),
            1 => t!("studio.film.one"),
            _ if !ffmpeg => t!("studio.no_ffmpeg"),
            count => t!("studio.film.many", count = count),
        };
        let stitch = Button::new("stitch").small().outline().label(t!("studio.film.stitch")).disabled(kept < 2 || !ffmpeg || stitching);
        let row = div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .child(div().min_w_0().flex_1().text_sm().text_color(cx.t().lana_tenue()).child(said))
            .child(stitch.on_click(cx.listener(|this, _, _, cx| this.reel.update(cx, |reel, cx| reel.stitches(cx)))));
        Some(row.children(film.map(|film| {
            Button::new("play-film").small().ghost().icon(Icon::new(IconName::Play)).label(t!("studio.film.play")).on_click(cx.listener(
                move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.plays(&film, cx)),
            ))
        })))
    }

    fn cast(&self, cx: &mut Context<Self>) -> Div {
        let members = self.reel.read(cx).cast().to_vec();
        let faces: Vec<Div> = members
            .iter()
            .map(|member| {
                let picture = self.reel.update(cx, |reel, cx| reel.picture(&member.picture, cx));
                let face = div().size(px(24.)).rounded_full().overflow_hidden().bg(cx.t().realce());
                div()
                    .h_flex()
                    .gap_1p5()
                    .text_sm()
                    .child(face.children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover))))
                    .child(format!("@{}", member.name))
            })
            .collect();
        let add = Button::new("add-cast").small().ghost().icon(Icon::new(IconName::Plus)).label(t!("studio.cast.add"));
        let empty = members.is_empty().then(|| div().min_w_0().text_sm().text_color(cx.t().lana_tenue()).child(t!("studio.cast.empty")));
        div()
            .h_flex()
            .flex_wrap()
            .gap_3()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("studio.cast.title")))
            .children(empty)
            .children(faces)
            .child(add.on_click(cx.listener(|this, _, _, cx| this.adds_to_cast(cx))))
    }

    fn adds_to_cast(&mut self, cx: &mut Context<Self>) {
        // In the scripts nobody can work Windows' own dialog.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t!("studio.cast.add").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asks.await {
                this.update(cx, |this, cx| {
                    this.reel.update(cx, |reel, cx| paths.into_iter().for_each(|path| reel.adds_to_cast(path, cx)));
                })
                .ok();
            }
        })
        .detach();
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shots = self.reel.read(cx).shots();
        let notice = self.reel.read(cx).notice();
        let strip: Vec<AnyElement> = shots.iter().enumerate().map(|(n, shot)| self.one(n, shot, cx)).collect();
        let (film, cast) = (self.film(&shots, cx), self.cast(cx));
        let t = cx.t();
        div()
            .id("studio")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .gap_4()
            .p_4()
            .children(notice.map(|notice| div().text_sm().text_color(t.lana_media()).child(notice)))
            .map(|pane| match strip.is_empty() {
                true => pane.child(div().text_sm().text_color(t.lana_tenue()).child(t!("studio.none_yet"))),
                false => pane.child(
                    div().id("strip").flex().flex_row().flex_none().gap_3().pb_1().overflow_x_scroll().track_scroll(&self.strip).children(strip),
                ),
            })
            .children(film)
            .child(self.card.clone())
            .child(cast)
    }
}
