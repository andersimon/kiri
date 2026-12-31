//! The studio's first line: which video is open, what is gone of the most it may cost, and the small form to start one or to
//! change its limit. The amount is always the person's: the form opens empty, or with the limit there is.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Input};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::budget::Purse;
use super::card::{quiet, wrong_line};
use super::pane::Studio;
use super::price::{Price, shown, typed};

/// In letters. It is only read by the person.
const LONGEST_NAME: usize = 60;

#[derive(Clone, Copy, PartialEq)]
pub enum Form {
    New,
    Limit,
}

/// "$1.25 of $10.00, $0.25 on its way".
fn money(purse: Purse) -> String {
    let spent = Price { micro: purse.spent, about: purse.about }.shown();
    let limit = shown(purse.limit);
    match purse.held {
        0 => t!("studio.video.money", spent = spent, limit = limit),
        held => t!("studio.video.money_held", spent = spent, limit = limit, held = Price { micro: held, about: purse.held_about }.shown()),
    }
    .into_owned()
}

impl Studio {
    /// Goes to that video, or to the loose shots. What was being written goes along, and from then on is for that one.
    pub(super) fn opens(&mut self, video: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.video != video {
            self.video = video;
            self.had = self.shots(cx).len();
            let video = self.video.clone();
            self.card.update(cx, |card, cx| card.is_for(video, window, cx));
        }
        (self.form, self.amiss) = (None, None);
        cx.notify();
    }

    pub(super) fn asks(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        let purse = self.purse(cx);
        // With the limit there is, to change it. Of a new one kiri says nothing.
        let limit = purse.filter(|_| form == Form::Limit).map(|purse| shown(purse.limit).replace('$', "")).unwrap_or_default();
        self.name.update(cx, |name, cx| name.set_value("", window, cx));
        self.amount.update(cx, |amount, cx| amount.set_value(limit, window, cx));
        match form {
            Form::New => self.name.update(cx, |name, cx| name.focus(window, cx)),
            Form::Limit => self.amount.update(cx, |amount, cx| amount.focus(window, cx)),
        }
        (self.form, self.amiss) = (Some(form), None);
        cx.notify();
    }

    fn purse(&self, cx: &App) -> Option<Purse> {
        self.reel.read(cx).purse(self.video.as_deref()?)
    }

    fn says_yes(&mut self, form: Form, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(limit) = typed(&self.amount.read(cx).value()) else {
            self.amiss = Some(t!("studio.video.odd_amount").into_owned().into());
            return cx.notify();
        };
        let name: String = self.name.read(cx).value().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_NAME).collect();
        let reel = self.reel.read(cx);
        let saves = match (form, self.video.clone()) {
            (Form::New, _) => {
                let nth = t!("studio.video.nth", n = reel.videos().len() + 1);
                reel.starts_video(if name.is_empty() { nth.into_owned() } else { name }, limit, cx)
            }
            (Form::Limit, Some(video)) => reel.limits(video, limit, cx),
            (Form::Limit, None) => return,
        };
        (self.saving, self.amiss) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = saves.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match saved {
                    Ok(video) => {
                        this.opens(Some(video), window, cx);
                        this.card.focus_handle(cx).focus(window, cx);
                    }
                    Err(why) => this.amiss = Some(t!("studio.video.not_saved", why = why).into_owned().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What the amount that is written gives for, at the price of the shot that is in the card.
    fn gives(&self, form: Form, cx: &mut Context<Self>) -> Option<SharedString> {
        let limit = typed(&self.amount.read(cx).value())?;
        let (price, seconds) = self.card.update(cx, |card, cx| card.draft_price(cx))?;
        let gone = self.purse(cx).filter(|_| form == Form::Limit).map_or(0, |purse| purse.spent.saturating_add(purse.held));
        let count = limit.saturating_sub(gone).checked_div(price.micro)?;
        let said = match count {
            0 => t!("studio.video.gives_none", seconds = seconds),
            _ => t!("studio.video.gives", seconds = seconds, count = count),
        };
        Some(said.into_owned().into())
    }

    fn form(&self, form: Form, cx: &mut Context<Self>) -> Div {
        let yes = cx.listener(move |this, _: &ClickEvent, window, cx| this.says_yes(form, window, cx));
        let label = if form == Form::New { t!("studio.video.start") } else { t!("studio.video.save") };
        let fields = div()
            .h_flex()
            .flex_wrap()
            .gap_2()
            .capture_action(cx.listener(move |this, _: &Enter, window, cx| {
                this.says_yes(form, window, cx);
                cx.stop_propagation();
            }))
            .when(form == Form::New, |row| row.child(div().w(px(220.)).child(Input::new(&self.name).small())))
            .child(div().w(px(130.)).child(Input::new(&self.amount).small()))
            .child(Button::new("video-yes").small().primary().label(label).disabled(self.saving).on_click(yes))
            .child(Button::new("video-no").small().ghost().label(t!("studio.video.cancel")).on_click(cx.listener(|this, _, _, cx| {
                (this.form, this.amiss) = (None, None);
                cx.notify();
            })));
        let gives = self.gives(form, cx);
        div()
            .v_flex()
            .gap_2()
            .child(quiet(t!("studio.video.ask"), cx))
            .child(fields)
            .children(gives.map(|gives| quiet(gives, cx)))
            .children(self.amiss.clone().map(|amiss| wrong_line(amiss, cx)))
    }

    /// The audio under the film: which it is, and the way to choose one or to take it away. Nothing until there is a film to
    /// put it under.
    pub(super) fn backing_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let reel = self.reel.read(cx);
        let backing = reel.backing(self.video.as_deref());
        if backing.is_none() && !reel.shots_of(self.video.as_deref()).iter().any(|shot| shot.kept) {
            return None;
        }
        let chosen = Button::new("backing").small().ghost().icon(Icon::new(IconName::Plus));
        let chosen = chosen.label(if backing.is_some() { t!("studio.backing.change") } else { t!("studio.backing.add") });
        let chosen = chosen.tooltip(t!("studio.backing.tip")).on_click(cx.listener(|this, _, _, cx| this.chooses_backing(cx)));
        let said = backing.as_deref().map(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            quiet(t!("studio.backing.under", name = name).into_owned(), cx).min_w_0()
        });
        let removes = backing.is_some().then(|| {
            let button = Button::new("no-backing").small().ghost().label(t!("studio.backing.remove"));
            button.on_click(cx.listener(|this, _, _, cx| {
                let video = this.video.clone();
                this.reel.update(cx, |reel, cx| reel.removes_backing(video, cx));
            }))
        });
        Some(div().h_flex().flex_none().flex_wrap().gap_2().children(said).child(chosen).children(removes))
    }

    fn chooses_backing(&mut self, cx: &mut Context<Self>) {
        // In the scripts nobody can work Windows' own dialog.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t!("studio.backing.add").into()) });
        let video = self.video.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asks.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.reel.update(cx, |reel, cx| reel.brings_backing(video, path, cx))).ok();
            }
        })
        .detach();
    }

    pub(super) fn first_line(&self, cx: &mut Context<Self>) -> Div {
        let reel = self.reel.read(cx);
        let (videos, usable) = (reel.videos(), reel.is_usable());
        let line = div().v_flex().flex_none().gap_2();
        if videos.is_empty() {
            return match self.form {
                Some(form) => line.child(self.form(form, cx)),
                None => line.child(div().h_flex().child(
                    Button::new("new-video").small().ghost().icon(Icon::new(IconName::Plus)).label(t!("studio.video.new")).tooltip(t!("studio.video.new_tip")).disabled(!usable).on_click(
                        cx.listener(|this, _, window, cx| this.asks(Form::New, window, cx)),
                    ),
                )),
            };
        }
        let loose = || SharedString::from(t!("studio.video.loose"));
        let all = videos.iter().rev().map(|one| (SharedString::from(one.name.clone()), Some(one.id.clone())));
        let all: Vec<_> = all.chain([(loose(), None)]).collect();
        let now = all.iter().find(|(_, id)| *id == self.video).map_or_else(loose, |(name, _)| name.clone());
        let (this, open) = (cx.entity().downgrade(), self.video.clone());
        let picks = Button::new("videos").ghost().small().label(now).tooltip(t!("studio.video.pick_tip")).dropdown_caret(true);
        let picks = picks.dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
            let menu = all.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, (name, id)| {
                let (this, id) = (this.clone(), id.clone());
                let item = PopupMenuItem::new(name.clone()).checked(id == open);
                menu.item(item.on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| this.opens(id.clone(), window, cx)).ok();
                }))
            });
            let this = this.clone();
            let new = PopupMenuItem::new(t!("studio.video.new")).icon(Icon::new(IconName::Plus)).disabled(!usable);
            menu.separator().item(new.on_click(move |_, window, cx| {
                this.update(cx, |this, cx| this.asks(Form::New, window, cx)).ok();
            }))
        });
        let money = self.purse(cx).map(|purse| {
            let button = Button::new("video-money").ghost().small().label(money(purse)).tooltip(t!("studio.video.change"));
            button.on_click(cx.listener(|this, _, window, cx| this.asks(Form::Limit, window, cx)))
        });
        let form = self.form.map(|form| self.form(form, cx));
        line.child(div().h_flex().flex_wrap().gap_2().child(picks).children(money)).children(form)
    }
}
