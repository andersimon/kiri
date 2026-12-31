//! The studio: a pane like that of the changes, with the project's shots in a strip and, under it, the card of the one that is
//! chosen or of the next. Here the film is put together and the cast is kept. It shows one video at a time, or the loose shots.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::card::{CardEvent, ShotCard, how_it_goes, is_low};
use super::manifest::{Shot, State, folder};
use super::price::typed;
use super::reel::Reel;
use super::rig_view::{RigEvent, RigView};
use super::stills::{StillsEvent, StillsView};
use super::videos::Form;
use crate::piezas::{Pulsable as _, boton};
use crate::tema::ConTintes as _;

pub struct Studio {
    pub(super) reel: Entity<Reel>,
    pub(super) card: Entity<ShotCard>,
    /// The video that is open. None for the loose shots.
    pub(super) video: Option<String>,
    pub(super) form: Option<Form>,
    pub(super) name: Entity<InputState>,
    pub(super) amount: Entity<InputState>,
    /// What is wrong with what the form says.
    pub(super) amiss: Option<SharedString>,
    pub(super) saving: bool,
    strip: ScrollHandle,
    /// The rented machine, when it is in front of the shots.
    rig: Option<(Entity<RigView>, Subscription)>,
    /// The still pictures, the same.
    stills: Option<(Entity<StillsView>, Subscription)>,
    /// How many shots there were, to go to the end when there is one more.
    pub(super) had: usize,
    _look: [Subscription; 5],
}

impl Focusable for Studio {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (&self.rig, &self.stills) {
            (Some((rig, _)), _) => rig.focus_handle(cx),
            (None, Some((stills, _))) => stills.focus_handle(cx),
            (None, None) => self.card.focus_handle(cx),
        }
    }
}

impl Studio {
    pub fn new(project: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let reel = Reel::of(project, cx);
        let card = cx.new(|cx| ShotCard::new(reel.clone(), None, true, window, cx));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.video.name")));
        let amount = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.video.amount")));
        let look = [
            cx.observe(&reel, |this: &mut Self, _, cx| {
                let now = this.shots(cx).len();
                if now > this.had {
                    this.strip.scroll_to_item(now - 1);
                }
                this.had = now;
                cx.notify();
            }),
            cx.observe(&card, |_, _, cx| cx.notify()),
            cx.subscribe_in(&card, window, |this, _, event, window, cx| {
                if matches!(event, CardEvent::Limit) {
                    this.asks(Form::Limit, window, cx);
                }
            }),
            cx.observe(&name, |_, _, cx| cx.notify()),
            // What it gives for is said while it is written, and what was wrong with the last one is no longer said.
            cx.observe(&amount, |this, amount, cx| {
                if typed(&amount.read(cx).value()).is_some() {
                    this.amiss = None;
                }
                cx.notify();
            }),
        ];
        let video = reel.read(cx).queue().manifest().last_video();
        card.update(cx, |card, cx| card.is_for(video.clone(), window, cx));
        let had = reel.read(cx).shots_of(video.as_deref()).len();
        Self { reel, card, video, form: None, name, amount, amiss: None, saving: false, strip: ScrollHandle::new(), rig: None, stills: None, had, _look: look }
    }

    pub(super) fn shots(&self, cx: &App) -> Vec<Shot> {
        self.reel.read(cx).shots_of(self.video.as_deref())
    }

    fn sees_rig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reel = self.reel.clone();
        let rig = cx.new(|cx| RigView::new(reel, window, cx));
        let back = cx.subscribe_in(&rig, window, |this, _, _: &RigEvent, window, cx| {
            this.rig = None;
            this.card.focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        rig.focus_handle(cx).focus(window, cx);
        self.rig = Some((rig, back));
        cx.notify();
    }

    fn sees_stills(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (reel, video) = (self.reel.clone(), self.video.clone());
        let stills = cx.new(|cx| StillsView::new(reel, video, window, cx));
        let hears = cx.subscribe_in(&stills, window, |this, _, event, window, cx| {
            this.stills = None;
            // A new one, so that the picture is not put where another shot is being looked at.
            if let StillsEvent::FirstFrame(bytes) = event {
                this.writes("", window, cx);
                this.card.update(cx, |card, cx| card.takes_bytes(bytes.clone(), true, cx));
            }
            this.card.focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        stills.focus_handle(cx).focus(window, cx);
        self.stills = Some((stills, hears));
        cx.notify();
    }

    /// Starts a new shot, with this said. What was being written stays if there is nothing to say.
    pub fn writes(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        (self.rig, self.stills) = (None, None);
        self.card.update(cx, |card, cx| {
            if !prompt.is_empty() || card.shot().is_some() {
                card.writes(prompt, window, cx);
            }
        });
    }

    /// Opens on that shot.
    pub fn shows(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        (self.rig, self.stills) = (None, None);
        let reel = self.reel.read(cx);
        let video = reel.shot(id).and_then(|shot| shot.video).filter(|video| reel.purse(video).is_some());
        self.opens(video, window, cx);
        self.card.update(cx, |card, cx| card.shows(id, window, cx));
    }

    fn one(&self, n: usize, shot: &Shot, low: bool, cx: &mut Context<Self>) -> AnyElement {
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
            .w(if low { px(108.) } else { px(148.) })
            .gap_1()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .v_flex()
                    .items_center()
                    .justify_center()
                    .h(if low { px(61.) } else { px(83.) })
                    .rounded(px(7.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(if chosen { t.ink() } else { t.line() })
                    .bg(t.well())
                    .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain)))
                    .children(state.map(|state| {
                        div().px_2().text_center().text_xs().text_color(if bad { t.error() } else { t.ink_soft() }).child(state)
                    })),
            )
            .child(
                div()
                    .h_flex()
                    .gap_1()
                    .text_xs()
                    .child(div().text_color(if chosen { t.ink() } else { t.ink_soft() }).child(shot.id.clone()))
                    .child(div().min_w_0().truncate().text_color(t.ink_muted()).child(shot.size.clone()))
                    .child(div().flex_1())
                    .when(shot.state == State::Ready, |row| {
                        let label = if kept { t!("studio.film.unkeep") } else { t!("studio.film.keep") };
                        let color = if kept { t.ink() } else { t.ink_muted() };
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
        let film: Option<String> = reel.last_film(self.video.as_deref()).map(|film| film.clip).filter(|film| reel.clip(film).is_some());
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
            .child(div().min_w_0().flex_1().text_sm().text_color(cx.t().ink_muted()).child(said))
            .child(stitch.on_click(cx.listener(|this, _, _, cx| {
                let video = this.video.clone();
                this.reel.update(cx, |reel, cx| reel.stitches(video, cx));
            })));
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
                let face = div().size(px(24.)).rounded_full().overflow_hidden().bg(cx.t().card());
                div()
                    .h_flex()
                    .gap_1p5()
                    .text_sm()
                    .child(face.children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover))))
                    .child(format!("@{}", member.name))
            })
            .collect();
        let add = Button::new("add-cast").small().ghost().icon(Icon::new(IconName::Plus)).label(t!("studio.cast.add"));
        let empty = members.is_empty().then(|| div().min_w_0().text_sm().text_color(cx.t().ink_muted()).child(t!("studio.cast.empty")));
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((rig, _)) = &self.rig {
            return div().id("studio").size_full().child(rig.clone());
        }
        if let Some((stills, _)) = &self.stills {
            return div().id("studio").size_full().child(stills.clone());
        }
        // What can be done with the shot has to stay in sight.
        let low = is_low(window);
        let shots = self.shots(cx);
        let shots_in = format!("{}/shots", folder(self.reel.read(cx).project()));
        let none = if self.reel.read(cx).videos().is_empty() { t!("studio.none_yet", folder = shots_in) } else { t!("studio.none_here") };
        let first_line = self.first_line(cx);
        let notice = self.reel.read(cx).notice();
        let strip: Vec<AnyElement> = shots.iter().enumerate().map(|(n, shot)| self.one(n, shot, low, cx)).collect();
        let (film, cast) = (self.film(&shots, cx), self.cast(cx));
        let backing = self.backing_line(cx);
        let t = cx.t();
        div()
            .id("studio")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .map(|pane| if low { pane.gap_2() } else { pane.gap_4() })
            .p_4()
            .children(notice.map(|notice| div().text_sm().text_color(t.ink_soft()).child(notice)))
            .child(first_line)
            .child(div().h_flex().flex_none().child(
                Button::new("stills").small().outline().icon(Icon::new(IconName::Image)).label(t!("studio.stills.open")).on_click(
                    cx.listener(|this, _, window, cx| this.sees_stills(window, cx)),
                ),
            ))
            .map(|pane| match strip.is_empty() {
                true => pane.child(div().text_sm().text_color(t.ink_muted()).child(none)),
                false => pane.child(
                    div().id("strip").flex().flex_row().flex_none().gap_3().pb_1().overflow_x_scroll().track_scroll(&self.strip).children(strip),
                ),
            })
            .children(film)
            .children(backing)
            .child(self.card.clone())
            .child(cast)
            .child(div().h_flex().flex_none().child(
                Button::new("rented").small().ghost().text_color(t.ink_muted()).label(t!("studio.rig.open")).on_click(
                    cx.listener(|this, _, window, cx| this.sees_rig(window, cx)),
                ),
            ))
    }
}
