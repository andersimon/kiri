//! The panel of still pictures, in the studio's place while it is open: what to make, with its price on the button, and
//! under it those there are, each with what can be done with it.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::super::card::{dear_line, gateway_item, how_it_fails, model_item, quiet, why_not, wrong_line};
use super::super::choose;
use super::super::manifest::{State, existing};
use super::super::models::{Aspect, DEAR_STILL, MOST_REFERENCES, Provider, Resolution, STILL_MODELS, StillModel};
use super::super::price::{exactly, shown, shown_down};
use super::super::queue::NotShot;
use super::super::reel::{Picture, Reel};
use super::{Still, StillOrder};
use crate::piezas::{boton, segmentos};
use crate::tema::ConTintes as _;

pub enum StillsEvent {
    Back,
    /// These bytes, of one of the stills, are to start the next shot.
    FirstFrame(Vec<u8>),
}

pub struct StillsView {
    reel: Entity<Reel>,
    /// What the next one will be. Its words are the box's.
    order: StillOrder,
    /// Who makes it, if the person has chosen. None is the cheapest there is a key for.
    chosen: Option<Provider>,
    prompt: Entity<TextareaState>,
    key: Entity<InputState>,
    changes_key: bool,
    /// It has been pressed, and is being written down: it cannot be pressed again.
    leaving: bool,
    wrong: Option<SharedString>,
    said: Option<SharedString>,
    scroll: ScrollHandle,
    _looks: Subscription,
}

impl EventEmitter<StillsEvent> for StillsView {}

impl Focusable for StillsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.focus_handle(cx)
    }
}

impl StillsView {
    pub fn new(reel: Entity<Reel>, video: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prompt = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).placeholder(t!("studio.stills.describe")));
        let key = cx.new(|cx| InputState::new(window, cx).placeholder(t!("keys.paste")).masked(true));
        let looks = cx.observe(&reel, |_, _, cx| cx.notify());
        cx.observe(&prompt, |_, _, cx| cx.notify()).detach();
        reel.update(cx, |reel, cx| reel.looks_around(cx));
        // As the last one was.
        let last = reel.read(cx).queue().stills().pop();
        let model = last.as_ref().and_then(|still| StillModel::of(&still.model)).unwrap_or(&STILL_MODELS[0]);
        let order = StillOrder {
            model: model.id,
            provider: last.as_ref().map(|still| still.provider).filter(|provider| model.route(*provider).is_some()).unwrap_or(model.routes[0].provider),
            prompt: String::new(),
            references: vec![],
            resolution: last.as_ref().map_or(Resolution::One, |still| still.resolution),
            aspect: last.as_ref().map_or(Aspect::Wide, |still| still.aspect),
            transparent: false,
            video,
        };
        Self { reel, order, chosen: None, prompt, key, changes_key: false, leaving: false, wrong: None, said: None, scroll: ScrollHandle::new(), _looks: looks }
    }

    fn model(&self) -> &'static StillModel {
        StillModel::of(self.order.model).unwrap_or(&STILL_MODELS[0])
    }

    fn changes(&mut self, change: impl FnOnce(&mut StillOrder), cx: &mut Context<Self>) {
        change(&mut self.order);
        (self.wrong, self.said) = (None, None);
        cx.notify();
    }

    /// The only place from where a still that costs money starts: the button, with its price in sight.
    fn makes(&mut self, agreed: super::super::price::Price, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        (self.leaving, self.wrong, self.said) = (true, None, None);
        cx.notify();
        let order = StillOrder { prompt: self.prompt.read(cx).value().to_string(), ..self.order.clone() };
        let (queue, provider) = (self.reel.read(cx).queue().clone(), order.provider);
        let (says, hears) = smol::channel::bounded(1);
        // It goes on whether or not anyone is looking.
        cx.background_spawn(async move {
            match queue.write_down_still(order, agreed).await {
                Err(why) => {
                    says.send(Some(why)).await.ok();
                }
                Ok(written) => {
                    says.send(None).await.ok();
                    queue.shoot_still(written).await;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let why = hears.recv().await.unwrap_or(Some(NotShot::Disk(String::new())));
            this.update(cx, |this, cx| {
                this.leaving = false;
                this.wrong = why.map(|why| match why {
                    NotShot::Empty => t!("studio.stills.empty").into_owned().into(),
                    NotShot::PriceUp(price) => t!("studio.wrong.price_up", price = price.shown_exactly()).into_owned().into(),
                    why => why_not(&why, provider),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refers_to(&mut self, path: String, cx: &mut Context<Self>) {
        self.changes(
            |order| {
                if !order.references.contains(&path) && order.references.len() < MOST_REFERENCES {
                    order.references.push(path);
                }
            },
            cx,
        );
    }

    /// Pictures from outside are copied into the project first.
    fn brings(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths.into_iter().take(MOST_REFERENCES) {
            let brings = self.reel.update(cx, |reel, cx| reel.brings_picture(Picture::File(path), cx));
            cx.spawn(async move |this, cx| {
                let brought = brings.await;
                this.update(cx, |this, cx| match brought {
                    Ok(path) => this.refers_to(path, cx),
                    Err(why) => {
                        this.wrong = Some(why.into());
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn chooses(&mut self, cx: &mut Context<Self>) {
        // In the scripts nobody can work Windows' own dialog.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t!("studio.choose_picture").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asks.await {
                this.update(cx, |this, cx| this.brings(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// The form again, to change that one: it is the picture to start from, with its words.
    fn iterates(&mut self, still: &Still, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picture) = still.picture(self.reel.read(cx).project()) else { return };
        let (model, resolution, aspect, picture) = (StillModel::of(&still.model), still.resolution, still.aspect, picture.to_string());
        self.changes(
            |order| {
                // One that only makes them from words cannot change this one.
                let model = model.filter(|model| model.routes.iter().any(|route| route.from_pictures.is_some()));
                order.model = model.map_or(order.model, |model| model.id);
                order.transparent &= model.is_some_and(StillModel::transparent);
                (order.resolution, order.aspect, order.references) = (resolution, aspect, vec![picture]);
            },
            cx,
        );
        let words = still.prompt.clone();
        self.prompt.update(cx, |box_, cx| {
            box_.set_value(words.clone(), window, cx);
            box_.set_selected_range(words.len()..words.len(), cx);
            box_.focus(window, cx);
        });
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    fn first_frame(&mut self, picture: &str, cx: &mut Context<Self>) {
        let Some(place) = existing(self.reel.read(cx).project(), picture) else { return };
        let reads = cx.background_spawn(async move { std::fs::read(place) });
        cx.spawn(async move |this, cx| {
            if let Ok(bytes) = reads.await {
                this.update(cx, |_, cx| cx.emit(StillsEvent::FirstFrame(bytes))).ok();
            }
        })
        .detach();
    }

    fn to_cast(&mut self, picture: &str, cx: &mut Context<Self>) {
        let Some(place) = existing(self.reel.read(cx).project(), picture) else { return };
        self.reel.update(cx, |reel, cx| reel.adds_to_cast(place, cx));
        self.said = Some(t!("studio.stills.in_cast").into_owned().into());
        cx.notify();
    }

    fn puts_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (written, provider) = (self.key.read(cx).value().to_string(), self.order.provider);
        match self.reel.update(cx, |reel, cx| reel.puts_key(provider, &written, cx)) {
            Ok(()) => (self.changes_key, self.wrong) = (false, None),
            Err(why) => self.wrong = Some(why.into()),
        }
        self.key.update(cx, |key, cx| key.set_value("", window, cx));
        cx.notify();
    }

    // -----------------------------------------------------------------------------------------
    // What is drawn

    fn model_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, now) = (cx.entity().downgrade(), self.order.model);
        let button = Button::new("still-model").ghost().small().label(self.model().name).tooltip(t!("studio.model_tip")).dropdown_caret(true);
        // Each one once, with the price of whoever would make it.
        let reel = self.reel.read(cx);
        let models = STILL_MODELS.iter().filter(|model| model.routes.iter().any(|route| choose::allowed(route.provider)));
        let models: Vec<_> = models.filter_map(|model| {
            let bare = StillOrder { model: model.id, references: if model.only_changes() { vec![String::new()] } else { vec![] }, resolution: Resolution::One, ..self.order.clone() };
            Some((model, model.route(reel.settles_still(&bare, None))?))
        }).collect();
        let aspect = self.order.aspect;
        button.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            models.iter().fold(menu.scrollable(true).max_h(px(440.)), |menu, (model, route)| {
                let (this, model) = (this.clone(), *model);
                let name = format!("{}  {}", model.name, exactly(route.micro(Resolution::One, aspect)));
                let item = model_item(name, format!("{} · {}", model.hint(), route.provider.name())).checked(model.id == now);
                menu.item(item.on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| {
                        (this.chosen, this.changes_key) = (None, false);
                        this.changes(
                            |order| {
                                order.model = model.id;
                                order.transparent &= model.transparent();
                            },
                            cx,
                        );
                    })
                    .ok();
                }))
            })
        })
    }

    /// Who makes it: by itself the cheapest, and any other if the person says so.
    fn provider_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, now, chosen) = (cx.entity().downgrade(), self.order.provider, self.chosen);
        let reel = self.reel.read(cx);
        let routes = self.model().routes.iter().filter(|route| choose::allowed(route.provider));
        let mut routes: Vec<_> = routes.map(|route| {
            let price = reel.queue().still_price(&StillOrder { provider: route.provider, ..self.order.clone() });
            (route.provider, price.map(|price| price.micro), reel.has_key(route.provider) == Some(true))
        }).collect();
        routes.sort_by_key(|(_, micro, _)| micro.unwrap_or(u64::MAX));
        let button = Button::new("still-provider").ghost().small().label(now.name()).tooltip(t!("studio.provider.tip")).dropdown_caret(true);
        button.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            let picks = |provider: Option<Provider>| {
                let this = this.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| {
                        (this.chosen, this.changes_key) = (provider, false);
                        this.changes(|_| {}, cx);
                    })
                    .ok();
                }
            };
            let cheapest = model_item(t!("studio.provider.cheapest").into_owned(), t!("studio.provider.cheapest_tip").into_owned());
            let cheapest = cheapest.checked(chosen.is_none()).on_click(picks(None));
            let menu = routes.iter().fold(menu.scrollable(true).max_h(px(440.)).item(cheapest).separator(), |menu, (provider, micro, has_key)| {
                let hint = match (micro, has_key) {
                    (None, _) => t!("studio.provider.cannot"),
                    (_, false) => t!("studio.provider.no_key"),
                    _ if !provider.official() => t!("studio.gateway.what"),
                    _ => t!("studio.provider.your_key"),
                };
                let name = micro.map_or_else(|| provider.name().to_string(), |micro| format!("{}  {}", provider.name(), exactly(micro)));
                let item = model_item(name, hint.into_owned()).checked(chosen == Some(*provider)).disabled(micro.is_none());
                menu.item(item.on_click(picks(Some(*provider))))
            });
            let this = this.clone();
            let key = PopupMenuItem::new(t!("studio.key.change", who = now.name())).icon(Icon::new(IconName::KeyRound));
            menu.separator().item(gateway_item()).item(key.on_click(move |_, _, cx| {
                this.update(cx, |this, cx| {
                    this.changes_key = true;
                    cx.notify();
                })
                .ok();
            }))
        })
    }

    fn choices(&self, cx: &mut Context<Self>) -> Div {
        let aspects = Aspect::ALL.map(|aspect| (SharedString::from(aspect.name()), aspect == self.order.aspect)).to_vec();
        let sizes = [Resolution::One, Resolution::Two];
        let shown = sizes.map(|size| (SharedString::from(size.name().to_uppercase()), size == self.order.resolution)).to_vec();
        let (this, other) = (cx.entity().downgrade(), cx.entity().downgrade());
        let aspects = segmentos("still-aspect", aspects, move |n, _, cx| {
            this.update(cx, |this, cx| this.changes(|order| order.aspect = Aspect::ALL[n], cx)).ok();
        }, cx);
        let sizes = segmentos("still-size", shown, move |n, _, cx| {
            other.update(cx, |this, cx| this.changes(|order| order.resolution = sizes[n], cx)).ok();
        }, cx);
        let row = div().h_flex().flex_wrap().gap_2().child(self.model_button(cx)).child(self.provider_button(cx)).child(aspects).child(sizes);
        row.when(self.model().transparent(), |row| {
            let on = self.order.transparent;
            let button = Button::new("see-through").ghost().small().label(t!("studio.stills.transparent")).tooltip(t!("studio.stills.transparent_tip"));
            let button = button.icon(Icon::new(if on { IconName::CircleCheck } else { IconName::Circle }));
            row.child(button.on_click(cx.listener(move |this, _, _, cx| this.changes(|order| order.transparent = !on, cx))))
        })
    }

    /// A picture of the project, small.
    fn thumbnail(&self, path: &str, size: f32, cx: &mut Context<Self>) -> Div {
        let picture = self.reel.update(cx, |reel, cx| reel.picture(path, cx));
        let box_ = div().size(px(size)).flex_none().rounded(px(6.)).overflow_hidden().bg(cx.t().well());
        box_.children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover)))
    }

    fn references(&self, cx: &mut Context<Self>) -> Div {
        let references: Vec<Div> = self
            .order
            .references
            .iter()
            .enumerate()
            .map(|(n, path)| {
                let drop = boton(("drop-reference", n), IconName::X, t!("studio.remove_picture")).xsmall();
                div().h_flex().gap_0p5().child(self.thumbnail(path, 40., cx)).child(drop.on_click(cx.listener(move |this, _, _, cx| {
                    this.changes(
                        |order| {
                            if n < order.references.len() {
                                order.references.remove(n);
                            }
                        },
                        cx,
                    );
                })))
            })
            .collect();
        let cast: Vec<Button> = self
            .reel
            .read(cx)
            .cast()
            .iter()
            .filter(|member| !self.order.references.contains(&member.picture))
            .enumerate()
            .map(|(n, member)| {
                let path = member.picture.clone();
                let button = Button::new(("cast-reference", n)).ghost().xsmall().label(format!("@{}", member.name));
                button.tooltip(t!("studio.stills.from_cast")).on_click(cx.listener(move |this, _, _, cx| this.refers_to(path.clone(), cx)))
            })
            .collect();
        let add = Button::new("add-reference").small().outline().icon(Icon::new(IconName::Plus)).label(t!("studio.stills.add_reference"));
        let add = add.disabled(self.order.references.len() >= MOST_REFERENCES).on_click(cx.listener(|this, _, _, cx| this.chooses(cx)));
        div().h_flex().flex_wrap().gap_2().children(references).child(add).children(cast)
    }

    fn key_form(&self, has_one: bool, cx: &mut Context<Self>) -> Div {
        let (who, page) = (self.order.provider.name(), self.order.provider.keys_page());
        let puts = cx.listener(|this, _: &ClickEvent, window, cx| this.puts_key(window, cx));
        let field = div()
            .w(px(260.))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                this.puts_key(window, cx);
                cx.stop_propagation();
            }))
            .child(Input::new(&self.key).small());
        let get = Button::new("still-get-key").small().ghost().label(t!("studio.key.get"));
        let row = div().h_flex().flex_wrap().gap_2().child(field);
        let row = row
            .child(Button::new("still-save-key").small().primary().label(t!("studio.key.save")).on_click(puts))
            .child(get.on_click(move |_, _, cx| cx.open_url(page)))
            .when(has_one, |row| {
                let leave = Button::new("still-leave-key").small().ghost().label(t!("studio.key.leave"));
                row.child(leave.on_click(cx.listener(|this, _, _, cx| {
                    this.changes_key = false;
                    cx.notify();
                })))
            });
        div().v_flex().gap_2().child(quiet(t!("studio.stills.key_why", who = who), cx)).child(row)
    }

    /// The button with its price, or the place for a key.
    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let reel = self.reel.read(cx);
        let (has_key, usable) = (reel.has_key(self.order.provider), reel.is_usable());
        // With its words, which some models charge for: it is what is agreed to on the button.
        let order = StillOrder { prompt: self.prompt.read(cx).value().to_string(), ..self.order.clone() };
        let price = reel.queue().still_price(&order);
        let saves = price.and_then(|price| reel.saves_still(&order, price));
        let saves = saves.map(|(who, less)| quiet(t!("studio.save_with", price = exactly(less), who = who.name()), cx).text_xs());
        let purse = self.order.video.as_ref().and_then(|video| reel.purse(video));
        let over = purse.filter(|purse| price.is_some_and(|price| !purse.fits(price)));
        let wrong = match over {
            Some(purse) => Some(wrong_line(t!("studio.video.over", left = shown_down(purse.left()), limit = shown(purse.limit)), cx)),
            None => self.wrong.clone().map(|wrong| wrong_line(wrong, cx)),
        };
        let dear = price.filter(|price| price.micro >= DEAR_STILL).map(|price| dear_line(t!("studio.stills.dear", price = exactly(price.micro)), cx));
        let lacks = self.model().only_changes() && self.order.references.is_empty();
        let needs = lacks.then(|| quiet(t!("studio.stills.needs_picture"), cx));
        let needs = needs.or_else(|| price.is_none().then(|| quiet(t!("studio.stills.not_so"), cx)));
        let foot = div().v_flex().flex_none().gap_2().children(needs).children(dear).children(wrong);
        if self.changes_key || has_key == Some(false) {
            return foot.child(self.key_form(has_key == Some(true), cx));
        }
        let label = match price {
            _ if self.leaving => t!("studio.leaving"),
            Some(price) => t!("studio.stills.make_for", price = price.shown_exactly()),
            None => t!("studio.stills.make"),
        };
        let empty = self.prompt.read(cx).value().trim().is_empty();
        let make = Button::new("make-still").small().primary().label(label);
        let make = make.disabled(self.leaving || price.is_none() || over.is_some() || !usable || empty || lacks);
        let make = make.on_click(cx.listener(move |this, _, _, cx| {
            if let Some(price) = price {
                this.makes(price, cx);
            }
        }));
        let guessed = price.filter(|price| price.about).map(|_| t!("studio.about_note", who = order.provider.name()));
        let beside = guessed.map(|text| quiet(text, cx).min_w_0().flex_1());
        let foot = foot.child(div().h_flex().flex_wrap().justify_end().gap_3().children(beside).child(make));
        foot.children(saves.map(|saves| div().h_flex().justify_end().child(saves)))
    }

    fn one(&self, n: usize, still: &Still, cx: &mut Context<Self>) -> Div {
        let picture = still.picture(self.reel.read(cx).project()).map(|path| (path.to_string(), self.reel.update(cx, |reel, cx| reel.picture(path, cx))));
        let failed = match &still.state {
            State::Failed { why } => Some(how_it_fails(why, still.provider)),
            _ => None,
        };
        let state: SharedString = match &still.state {
            State::Sending => t!("studio.state.sending"),
            State::Unknown => t!("studio.state.unknown"),
            State::Waiting { .. } => t!("studio.state.waiting"),
            State::Making => t!("studio.state.making"),
            State::Saving => t!("studio.state.saving"),
            State::NotSaved { .. } => t!("studio.state.not_saved"),
            State::Ready => t!("studio.state.ready"),
            State::Failed { .. } => t!("studio.state.failed"),
            State::Cancelled => t!("studio.state.cancelled"),
        }
        .into_owned()
        .into();
        let model = StillModel::of(&still.model).map_or(still.model.as_str(), |model| model.name).to_string();
        let price = exactly(still.micro_usd);
        let t = cx.t();
        let frame = div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(128.))
            .w_full()
            .rounded(px(7.))
            .overflow_hidden()
            .border_1()
            .border_color(t.line())
            .bg(t.well());
        let frame = match picture.as_ref().and_then(|(_, picture)| picture.clone()) {
            Some(picture) => frame.child(img(picture).size_full().object_fit(ObjectFit::Contain)),
            None => frame.child(div().px_2().text_center().text_xs().text_color(t.ink_soft()).child(state)),
        };
        let words = div().text_xs().truncate().text_color(t.ink_soft()).child(still.prompt.clone());
        let facts = format!("{}, {model}, {}, {price}", still.id, still.provider.name());
        let facts = div().text_xs().truncate().text_color(t.ink_muted()).child(facts);
        let mut actions = div().h_flex().flex_wrap().gap_1();
        if let Some((path, _)) = picture.filter(|_| still.state == State::Ready) {
            let (edit, first, cast) = (still.clone(), path.clone(), path);
            actions = actions
                .child(Button::new(("iterate", n)).xsmall().outline().label(t!("studio.stills.iterate")).on_click(cx.listener(
                    move |this, _, window, cx| this.iterates(&edit, window, cx),
                )))
                .child(Button::new(("first", n)).xsmall().ghost().label(t!("studio.stills.first_frame")).on_click(cx.listener(
                    move |this, _, _, cx| this.first_frame(&first, cx),
                )))
                .child(Button::new(("cast", n)).xsmall().ghost().label(t!("studio.stills.to_cast")).on_click(cx.listener(
                    move |this, _, _, cx| this.to_cast(&cast, cx),
                )));
        }
        let free = still.remote.is_some() && matches!(still.state, State::NotSaved { .. }) || still.state == State::Unknown && still.remote.is_some();
        if free {
            let id = still.id.clone();
            let look = Button::new(("look", n)).xsmall().outline().label(t!("studio.stills.look_again"));
            actions = actions.child(look.on_click(cx.listener(move |this, _, _, cx| {
                let (queue, id) = (this.reel.read(cx).queue().clone(), id.clone());
                cx.background_spawn(async move { queue.look_for_still(&id).await }).detach();
            })));
        }
        if still.is_in_doubt() {
            let id = still.id.clone();
            let free = Button::new(("not-charged", n)).xsmall().ghost().label(t!("studio.video.not_charged"));
            actions = actions.child(free.on_click(cx.listener(move |this, _, _, cx| {
                let (queue, id) = (this.reel.read(cx).queue().clone(), id.clone());
                cx.background_spawn(async move { queue.still_was_not_charged(&id) }).detach();
            })));
        }
        let why = match &still.state {
            State::Unknown => Some(t!("studio.stills.unknown_why", price = price).into_owned()),
            _ if still.is_in_doubt() => failed.map(|why| format!("{why} {}", t!("studio.video.counts", price = price, who = still.provider.name()))),
            _ => failed,
        };
        div()
            .v_flex()
            .w(px(220.))
            .flex_none()
            .gap_1()
            .child(frame)
            .child(words)
            .child(facts)
            .children(why.map(|why| quiet(why, cx).text_xs()))
            .child(actions)
    }
}

impl Render for StillsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stills = self.reel.read(cx).queue().stills();
        let notice = self.reel.read(cx).notice();
        let written = StillOrder { prompt: self.prompt.read(cx).value().to_string(), ..self.order.clone() };
        self.order.provider = self.reel.read(cx).settles_still(&written, self.chosen);
        let provider = self.order.provider;
        let account = self.reel.read(cx).queue().account(provider);
        let account = account.map(|why| wrong_line(how_it_fails(&why, provider), cx));
        let form = (self.choices(cx), self.references(cx), self.foot(cx));
        let tiles: Vec<Div> = stills.iter().enumerate().rev().map(|(n, still)| self.one(n, still, cx)).collect();
        let said = self.said.clone().map(|said| quiet(said, cx));
        let t = cx.t();
        let back = Button::new("stills-back").small().ghost().icon(Icon::new(IconName::ArrowLeft)).label(t!("studio.rig.back"));
        let header = div()
            .h_flex()
            .gap_3()
            .child(back.on_click(cx.listener(|_, _, _, cx| cx.emit(StillsEvent::Back))))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("studio.stills.title")));
        let box_ = div().rounded(px(8.)).border_1().border_color(t.line()).bg(t.well()).px_1p5().py_1();
        let stills_in = super::folder(self.reel.read(cx).project());
        let none = tiles.is_empty().then(|| div().text_sm().text_color(t.ink_muted()).child(t!("studio.stills.none", folder = stills_in)));
        div()
            .id("stills")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_3()
            .p_4()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                this.brings(paths.paths().to_vec(), cx);
            }))
            .child(header)
            .children(notice.map(|notice| div().text_sm().text_color(t.ink_soft()).child(notice)))
            .child(form.0)
            .child(box_.child(Textarea::new(&self.prompt).appearance(false)))
            .child(form.1)
            .children(account)
            .child(form.2)
            .children(said)
            .children(none)
            .child(div().flex().flex_row().flex_wrap().flex_none().gap_3().children(tiles))
    }
}
