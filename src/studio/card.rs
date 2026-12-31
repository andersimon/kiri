//! The card of a shot: first what it will be, with its price on the button, and then how it goes and how it came out. It is
//! what `/video` opens in a chat, right above the box, and also what the studio has under its strip.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Input, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::SwitchGateway;
use super::cast::{self, Unfit};
use super::choose;
use super::clip::NotSaved;
use super::manifest::{Member, Shot, State};
use super::models::{DEAR_SECOND, MODELS, MOST_CAST, Model, Provider, Quality, Rate, Route, Shape};
use super::preview::Preview;
use super::choose::Wants;
use super::price::{self, Price, shown, shown_down};
use super::provider::{Kind, Trouble};
use super::queue::{NotShot, Order};
use super::reel::{Picture, Reel};
use crate::piezas::{Pulsable as _, ahora, boton, duracion, peso_en};
use crate::tema::ConTintes as _;

/// The model it starts with: the only one that has both a real 480p and a real 1080p, and takes pictures of every kind.
const FIRST_MODEL: &str = "wan-3.0";
const FIRST_LENGTH: u32 = 5;
/// How many of the last shots are offered to go on from.
const OFFERED: usize = 6;

pub enum CardEvent {
    Close,
    /// See all the project's shots.
    Studio,
    /// Change what the video may cost. Only the studio has videos.
    Limit,
    /// Name this file in the chat's box.
    Give(PathBuf),
}

pub struct ShotCard {
    reel: Entity<Reel>,
    /// What it will be. Its prompt is the box's.
    order: Order,
    /// Who makes it, if the person has chosen. None is the cheapest there is a key for.
    chosen: Option<Provider>,
    /// The order that finishes a draft, and its words, as they were made ready: if any of it changes it is a new take again.
    finishing: Option<(Order, String)>,
    prompt: Entity<TextareaState>,
    key: Entity<InputState>,
    /// The provider whose key is being written, though it may have one.
    changes_key: Option<Provider>,
    /// What will be sent is open.
    shows_sent: bool,
    /// What an outfit is, and the picture of the one that is being written.
    outfit: Entity<InputState>,
    outfit_of: Option<String>,
    /// The shot it shows. None while one is being written.
    shot: Option<String>,
    /// It has been pressed, and is being written down: it cannot be pressed again.
    leaving: bool,
    wrong: Option<SharedString>,
    /// How it went with one that was sent from here for another video, which the person has left meanwhile.
    elsewhere: Option<SharedString>,
    preview: Entity<Preview>,
    /// The video its shots are for. None for loose ones, as those of a chat are.
    video: Option<String>,
    /// It is the studio's, which has its own way to close.
    in_studio: bool,
    /// What it can take of the chat before it moves on the inside.
    tallest: Option<Pixels>,
    /// The window has little height: a big picture would leave what can be done with the shot out of sight.
    low: bool,
    ticks: Task<()>,
    focus: FocusHandle,
    _looks: Subscription,
}

impl EventEmitter<CardEvent> for ShotCard {}

impl Focusable for ShotCard {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.focus_handle(cx)
    }
}

/// Of 31 bits, which every model here takes. It is drawn before the press, so that what is shown is what goes.
fn fresh_seed() -> u64 {
    u64::from(uuid::Uuid::new_v4().as_u128() as u32 >> 1)
}

/// What the person liked last time: the last shot's settings, without its pictures.
fn like_the_last(reel: &Reel, video: Option<String>, thread: Option<u64>) -> Order {
    let first = Order {
        model: FIRST_MODEL,
        provider: Provider::Fal,
        quality: Quality::Draft,
        seconds: FIRST_LENGTH,
        shape: Shape::Wide,
        prompt: String::new(),
        cast: 0,
        seed: Some(fresh_seed()),
        first_frame: None,
        last_frame: None,
        follows: None,
        master_of: None,
        finishes: None,
        take_of: None,
        video,
        thread,
    };
    let shots = reel.shots();
    let last = shots.last().and_then(|shot| Some((shot, Model::of(&shot.model)?)));
    match last {
        Some((shot, model)) => Order {
            model: model.id,
            provider: shot.provider,
            seconds: model.nearest_length(shot.seconds),
            shape: shot.shape,
            ..first
        },
        None => first,
    }
}

pub(super) fn why_not(why: &NotShot, provider: Provider) -> SharedString {
    match why {
        NotShot::NotOffered => t!("studio.wrong.not_offered"),
        NotShot::Empty => t!("studio.wrong.empty"),
        NotShot::TooLong(over) => t!("studio.wrong.too_long", count = over),
        NotShot::NothingToChange => t!("studio.stills.needs_picture"),
        NotShot::NoCast => t!("studio.wrong.no_cast"),
        NotShot::TooManyCast(over) => t!("studio.wrong.too_many_cast", count = over),
        NotShot::FrameAndCast => t!("studio.wrong.frame_and_cast"),
        NotShot::Picture(name) => t!("studio.wrong.picture", name = name),
        NotShot::TurnedOff => t!("studio.wrong.turned_off", who = provider.name()),
        NotShot::NeedsFirst => t!("studio.wrong.needs_first"),
        NotShot::NoKey => t!("studio.key.needed", who = provider.name()),
        NotShot::NoPrice => t!("studio.wrong.no_price", who = provider.name()),
        NotShot::PriceUp(price) => t!("studio.wrong.price_up", price = price.shown()),
        NotShot::OverLimit(purse) => t!("studio.wrong.over_limit", left = shown_down(purse.left()), limit = shown(purse.limit)),
        NotShot::NoVideo => t!("studio.wrong.no_video"),
        NotShot::Disk(why) => t!("studio.wrong.disk", why = why),
    }
    .into_owned()
    .into()
}

/// The same of one that is over, or of the account: the stills say it too.
pub(super) fn how_it_fails(why: &Trouble, provider: Provider) -> String {
    trouble_said(why, provider, false)
}

/// What went wrong, and what it said if it said something. `going`: the shot is there, and this only keeps it from being asked
/// for, so nothing is said of whether it was charged.
fn trouble_said(why: &Trouble, provider: Provider, going: bool) -> String {
    let who = provider.name();
    let what = match why.kind {
        Kind::Key if going => t!("studio.trouble.key_going", who = who),
        Kind::Key => t!("studio.trouble.key", who = who),
        Kind::Balance if going => t!("studio.trouble.balance_going", who = who),
        Kind::Balance => t!("studio.trouble.balance", who = who),
        Kind::Membership => t!("studio.trouble.membership", who = who),
        Kind::Price => t!("studio.trouble.price", who = who),
        Kind::Invalid => t!("studio.trouble.invalid", who = who),
        Kind::Refused => t!("studio.trouble.refused", who = who),
        Kind::Failed => t!("studio.trouble.failed", who = who),
        Kind::Busy => t!("studio.trouble.busy", who = who),
        Kind::Offline => return format!("{} {}", why.said, t!("studio.trouble.offline")),
    };
    if why.said.is_empty() { what.into_owned() } else { t!("studio.trouble.said", what = what, said = why.said).into_owned() }
}

/// How a shot is going, in a few words. The strip says it too.
pub fn how_it_goes(shot: &Shot, stopping: bool) -> Cow<'static, str> {
    match &shot.state {
        _ if stopping => t!("studio.state.stopping"),
        State::Sending => t!("studio.state.sending"),
        State::Unknown => t!("studio.state.unknown"),
        State::Waiting { ahead: Some(ahead) } if *ahead > 0 => t!("studio.state.in_line", count = ahead),
        State::Waiting { .. } => t!("studio.state.waiting"),
        State::Making => t!("studio.state.making"),
        State::Saving => t!("studio.state.saving"),
        State::NotSaved { .. } => t!("studio.state.not_saved"),
        State::Ready => t!("studio.state.ready"),
        State::Failed { .. } => t!("studio.state.failed"),
        State::Cancelled => t!("studio.state.cancelled"),
    }
}

impl ShotCard {
    pub fn new(reel: Entity<Reel>, thread: Option<u64>, in_studio: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let prompt = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).placeholder(t!("studio.describe")));
        let key = cx.new(|cx| InputState::new(window, cx).placeholder(t!("keys.paste")).masked(true));
        let outfit = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.outfit.describe")));
        let looks = cx.observe_in(&reel, window, |this, _, window, cx| this.reel_changed(window, cx));
        let order = like_the_last(reel.read(cx), None, thread);
        let preview = cx.new(|cx| Preview::new(reel.clone(), cx));
        reel.update(cx, |reel, cx| reel.looks_around(cx));
        cx.observe(&prompt, |_, _, cx| cx.notify()).detach();
        Self {
            reel,
            order,
            chosen: None,
            finishing: None,
            prompt,
            key,
            changes_key: None,
            shows_sent: false,
            outfit,
            outfit_of: None,
            shot: None,
            leaving: false,
            wrong: None,
            elsewhere: None,
            preview,
            video: None,
            in_studio,
            tallest: None,
            low: false,
            ticks: Task::ready(()),
            focus: cx.focus_handle(),
            _looks: looks,
        }
    }

    /// The shot it shows, if it is not writing one.
    pub fn shot(&self) -> Option<&str> {
        self.shot.as_deref()
    }

    pub fn fits_in(&mut self, tallest: Pixels, cx: &mut Context<Self>) {
        if self.tallest != Some(tallest) {
            self.tallest = Some(tallest);
            cx.notify();
        }
    }

    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// Whether closing it would lose something written.
    pub fn is_empty(&self, cx: &App) -> bool {
        self.prompt.read(cx).value().trim().is_empty()
    }

    /// From now on its shots are for that video. What is being written stays, and one that is shown is of another.
    pub fn is_for(&mut self, video: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        (self.video, self.order.video, self.wrong, self.elsewhere) = (video.clone(), video, None, None);
        // Takes of one shot are of one video.
        self.order.take_of = None;
        if self.shot.is_some() {
            self.writes("", window, cx);
        }
        cx.notify();
    }

    /// What a draft like the one being written costs, and how long it lasts.
    pub fn draft_price(&self, cx: &mut Context<Self>) -> Option<(Price, u32)> {
        let order = Order { quality: Quality::Draft, cast: 0, first_frame: None, last_frame: None, finishes: None, ..self.order.clone() };
        Some((self.reel.update(cx, |reel, cx| reel.price(&order, cx))?, order.seconds))
    }

    pub fn shows(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        (self.shot, self.wrong) = (Some(id.to_string()), None);
        self.reel_changed(window, cx);
    }

    /// Starts another, with this written.
    pub fn writes(&mut self, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.order.thread;
        let order = like_the_last(self.reel.read(cx), self.video.clone(), thread);
        self.starts(order, prompt, window, cx);
    }

    fn starts(&mut self, order: Order, prompt: &str, window: &mut Window, cx: &mut Context<Self>) {
        (self.order, self.shot, self.wrong, self.elsewhere) = (order, None, None, None);
        (self.chosen, self.finishing) = (None, None);
        self.prompt.update(cx, |box_, cx| {
            box_.set_value(prompt.to_string(), window, cx);
            box_.set_selected_range(prompt.len()..prompt.len(), cx);
            box_.focus(window, cx);
        });
        cx.notify();
    }

    fn reel_changed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let shot = self.shot.as_ref().and_then(|id| self.reel.read(cx).shot(id));
        if let Some(shot) = &shot {
            self.preview.update(cx, |preview, _| preview.shows(&shot.frames));
        }
        // The seconds go by while it is being made.
        self.ticks = if shot.is_some_and(|shot| shot.state.is_going()) {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        } else {
            Task::ready(())
        };
        cx.notify();
    }

    // -----------------------------------------------------------------------------------------
    // What can be done

    fn changes(&mut self, change: impl FnOnce(&mut Order), cx: &mut Context<Self>) {
        change(&mut self.order);
        (self.wrong, self.elsewhere) = (None, None);
        cx.notify();
    }

    /// Before anything of it is drawn: who makes it now, by what it asks for, and whether it still finishes a draft.
    fn settles(&mut self, cx: &mut Context<Self>) {
        let written = self.prompt.read(cx).value().to_string();
        self.order.cast = cast::named(&written, self.reel.read(cx).cast()).0.len();
        let as_it_was = self.finishing.as_ref().is_some_and(|(order, words)| {
            let now = Order { cast: order.cast, take_of: order.take_of.clone(), video: order.video.clone(), ..self.order.clone() };
            *order == now && *words == written
        });
        if !as_it_was {
            (self.finishing, self.order.finishes) = (None, None);
        }
        self.order.provider = self.reel.read(cx).settles(&self.order, self.chosen);
    }

    /// Who makes it. None is the cheapest.
    fn picks_provider(&mut self, provider: Option<Provider>, cx: &mut Context<Self>) {
        (self.chosen, self.changes_key) = (provider, None);
        self.changes(|_| {}, cx);
    }

    fn picks_model(&mut self, model: &'static Model, cx: &mut Context<Self>) {
        (self.changes_key, self.chosen) = (None, None);
        self.changes(
            |order| {
                order.model = model.id;
                order.seconds = model.nearest_length(order.seconds);
                if model.routes.iter().all(Route::one_size) {
                    // And then it is nobody's master, also if the person goes on to another model from there.
                    (order.quality, order.master_of) = (Quality::Draft, None);
                }
            },
            cx,
        );
    }

    /// The only place from where something that costs money starts: the button, with its price in sight.
    fn shoots(&mut self, agreed: Price, window: &mut Window, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        (self.leaving, self.wrong, self.elsewhere) = (true, None, None);
        cx.notify();
        let order = Order { prompt: self.prompt.read(cx).value().to_string(), ..self.order.clone() };
        let (provider, video, words) = (order.provider, order.video.clone(), order.prompt.clone());
        let leaves = self.reel.update(cx, |reel, cx| reel.shoots(order, agreed, cx));
        cx.spawn_in(window, async move |this, cx| {
            let left = leaves.await;
            this.update_in(cx, |this, window, cx| {
                this.leaving = false;
                match left {
                    // The person has gone to another video meanwhile, and what was written came along.
                    left if this.video != video => this.went_elsewhere(left.is_ok(), video.as_deref(), &words, window, cx),
                    Ok(id) => {
                        this.shot = Some(id);
                        // Told by the shot from now on.
                        this.reel.update(cx, |_, cx| cx.notify());
                    }
                    Err(why) => this.wrong = Some(why_not(&why, provider)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The shot is seen in its own video, and here it is only told. If it was sent, its words go away: they would be one press
    /// away from being paid again.
    fn went_elsewhere(&mut self, sent: bool, video: Option<&str>, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let videos = self.reel.read(cx).videos();
        let name = videos.into_iter().find(|one| Some(one.id.as_str()) == video);
        let name = name.map_or_else(|| t!("studio.video.loose").into_owned(), |one| one.name);
        if sent && self.prompt.read(cx).value().as_ref() == words {
            // Nor its pictures, its seed or its size: the next one is not its master.
            self.order = like_the_last(self.reel.read(cx), self.video.clone(), self.order.thread);
            self.prompt.update(cx, |prompt, cx| prompt.set_value("", window, cx));
        }
        let told = if sent { t!("studio.video.sent_there", video = name) } else { t!("studio.video.not_sent_there", video = name) };
        self.elsewhere = Some(told.into_owned().into());
        self.reel.update(cx, |_, cx| cx.notify());
    }

    /// The same shot at full size, with its seed and its pictures. It is only made ready: its price is another.
    fn makes_master(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(order) = again(shot, self.video.clone(), self.order.thread) else { return };
        let take_of = Some(self.reel.read(cx).root(shot));
        let route = Model::of(&shot.model).and_then(|model| Some((model, model.route(shot.provider)?)));
        // Where a draft can be finished it is that same take, for what is left of its price.
        let finishes = route.and_then(|(_, route)| route.finishes).and(shot.remote.clone());
        // A seed only says something to the one that made the draft.
        let stays = finishes.is_some() || route.is_some_and(|(model, route)| route.seeded(model));
        let order = Order { quality: Quality::Master, seed: Some(shot.seed), master_of: Some(shot.id.clone()), finishes, take_of, ..order };
        self.starts(order.clone(), &shot.prompt, window, cx);
        self.chosen = stays.then_some(shot.provider);
        self.finishing = order.finishes.is_some().then(|| (order, shot.prompt.clone()));
    }

    /// Another that starts where this one ends.
    fn makes_next(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(order) = again(shot, self.video.clone(), self.order.thread) else { return };
        let order = Order { first_frame: shot.frames.last().cloned(), last_frame: None, follows: Some(shot.id.clone()), ..order };
        self.starts(order, "", window, cx);
    }

    fn makes_again(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(order) = again(shot, self.video.clone(), self.order.thread) else { return };
        let take_of = Some(self.reel.read(cx).root(shot));
        self.starts(Order { master_of: shot.master_of.clone(), take_of, ..order }, &shot.prompt, window, cx);
    }

    /// Another take of the same shot, with a new seed. It is only made ready: it is another shot to pay for, and it is its
    /// button, with its price, that sends it.
    fn makes_take(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(order) = again(shot, self.video.clone(), self.order.thread) else { return };
        let take_of = Some(self.reel.read(cx).root(shot));
        self.starts(Order { take_of, ..order }, &shot.prompt, window, cx);
    }

    fn starts_from(&mut self, shot: &Shot, cx: &mut Context<Self>) {
        let (frame, id) = (shot.frames.last().cloned(), shot.id.clone());
        self.changes(|order| (order.first_frame, order.follows) = (frame, Some(id)), cx);
    }

    pub fn takes_bytes(&mut self, bytes: Vec<u8>, first: bool, cx: &mut Context<Self>) {
        self.takes_picture(Picture::Pasted(bytes), first, cx);
    }

    fn takes_picture(&mut self, from: Picture, first: bool, cx: &mut Context<Self>) {
        let brings = self.reel.update(cx, |reel, cx| reel.brings_picture(from, cx));
        cx.spawn(async move |this, cx| {
            let brought = brings.await;
            this.update(cx, |this, cx| match brought {
                Ok(path) if first => this.changes(|order| (order.first_frame, order.follows) = (Some(path), None), cx),
                Ok(path) => this.changes(|order| order.last_frame = Some(path), cx),
                Err(why) => {
                    this.wrong = Some(why.into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn chooses_picture(&mut self, first: bool, cx: &mut Context<Self>) {
        // In the scripts nobody can work Windows' own dialog, and it would come out on the screen of whoever is working.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("studio.choose_picture").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asks.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.takes_picture(Picture::File(path), first, cx)).ok();
            }
        })
        .detach();
    }

    /// The first picture dropped on it starts the shot and, if it already has one, ends it.
    fn drops(&mut self, paths: &ExternalPaths, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.shot.is_some() {
            return;
        }
        let mut paths = paths.paths().iter().cloned();
        if self.order.first_frame.is_none()
            && let Some(first) = paths.next()
        {
            self.takes_picture(Picture::File(first), true, cx);
        }
        if let Some(last) = paths.next() {
            self.takes_picture(Picture::File(last), false, cx);
        }
    }

    fn puts_key(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.key.read(cx).value().to_string();
        match self.reel.update(cx, |reel, cx| reel.puts_key(provider, &written, cx)) {
            Ok(()) => (self.changes_key, self.wrong) = (None, None),
            Err(why) => self.wrong = Some(why.into()),
        }
        self.key.update(cx, |key, cx| key.set_value("", window, cx));
        cx.notify();
    }

    fn removes_key(&mut self, provider: Provider, cx: &mut Context<Self>) {
        self.wrong = self.reel.update(cx, |reel, cx| reel.removes_key(provider, cx)).err().map(Into::into);
        self.changes_key = None;
        cx.notify();
    }
}

/// A model in a list: under its name, what it is best at.
pub(super) fn model_item(name: String, hint: String) -> PopupMenuItem {
    let said = format!("{name}. {hint}");
    PopupMenuItem::element(move |_, cx| {
        let hint = div().text_xs().text_color(cx.t().lana_tenue()).child(hint.clone());
        div().v_flex().py(px(3.)).child(name.clone()).child(hint)
    })
    .accessibility_label(said)
}

/// What a minute costs, by its provider's published prices.
fn a_minute(route: &Route) -> String {
    let price = |quality| price::listed(route, &Wants { quality, seconds: 60, cast: 0, first: false, last: false }, ahora());
    let (from, to) = (shown(price(Quality::Draft)), shown(price(Quality::Master)));
    if from == to { t!("studio.a_minute", price = from).into_owned() } else { t!("studio.a_minute_between", from = from, to = to).into_owned() }
}

/// What has to be known of who makes it, before pressing and while it is made.
fn beware(provider: Provider) -> Option<Cow<'static, str>> {
    match provider {
        Provider::Replicate => Some(t!("studio.keeps_an_hour", who = provider.name())),
        Provider::Kie => Some(t!("studio.gateway.what")),
        _ => None,
    }
}

/// The line that turns the unofficial one on and off, for the lists of providers.
pub(super) fn gateway_item() -> PopupMenuItem {
    let item = model_item(t!("studio.gateway.use", who = Provider::Kie.name()).into_owned(), t!("studio.gateway.what").into_owned());
    item.checked(choose::allowed(Provider::Kie)).on_click(|_, window, cx| window.dispatch_action(Box::new(SwitchGateway), cx))
}

/// A warning about money, before pressing. Nothing has failed, so it is not red.
pub(super) fn dear_line(text: impl Into<SharedString>, cx: &App) -> Div {
    let icon = Icon::new(IconName::TriangleAlert).xsmall().text_color(cx.t().lana());
    div().h_flex().gap_1p5().child(icon).child(div().min_w_0().flex_1().text_sm().font_semibold().child(text.into()))
}

/// An order for the same as a shot. None if this Lup no longer has its model.
fn again(shot: &Shot, video: Option<String>, thread: Option<u64>) -> Option<Order> {
    let model = Model::of(&shot.model)?;
    model.route(shot.provider)?;
    Some(Order {
        model: model.id,
        provider: shot.provider,
        quality: shot.quality,
        seconds: model.nearest_length(shot.seconds),
        shape: shot.shape,
        prompt: String::new(),
        cast: 0,
        seed: Some(fresh_seed()),
        first_frame: shot.first_frame.clone(),
        last_frame: shot.last_frame.clone(),
        follows: shot.follows.clone(),
        master_of: None,
        finishes: None,
        take_of: None,
        video,
        thread,
    })
}

// ---------------------------------------------------------------------------------------------
// How it is seen

/// The window has little height.
pub(super) fn is_low(window: &Window) -> bool {
    window.viewport_size().height < px(760.)
}

pub(super) fn quiet(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_sm().text_color(cx.t().lana_tenue()).child(text.into())
}

pub(super) fn wrong_line(text: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.t();
    div()
        .flex()
        .items_start()
        .gap_2()
        .text_sm()
        .line_height(rems(1.35))
        .child(Icon::new(IconName::CircleAlert).size(px(15.)).mt(px(2.)).flex_none().text_color(t.grana()))
        .child(div().min_w_0().child(text.into()))
}

impl ShotCard {
    /// Two or three choices side by side, of which one is on.
    fn switch<T: Copy + PartialEq + 'static>(
        &self,
        name: &'static str,
        now: T,
        choices: Vec<(T, SharedString)>,
        change: fn(&mut Order, T),
        cx: &mut Context<Self>,
    ) -> Div {
        let t = cx.t();
        let one = |(n, (value, label)): (usize, (T, SharedString))| {
            let on = value == now;
            div()
                .id((name, n))
                .pulsable(label.clone())
                .aria_selected(on)
                .tab_index(0)
                .h_flex()
                .h(px(22.))
                .px_2()
                .rounded(px(5.))
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .text_sm()
                .text_color(if on { t.lana() } else { t.lana_tenue() })
                .map(|one| if on { one.bg(t.pulsado()) } else { one.hover(|one| one.bg(t.roce())) })
                .focus_visible(|one| one.border_color(t.lana()))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.changes(|order| change(order, value), cx)))
        };
        div()
            .h_flex()
            .flex_none()
            .p(px(1.))
            .gap(px(1.))
            .rounded(px(7.))
            .border_1()
            .border_color(t.hebra())
            .children(choices.into_iter().enumerate().map(one))
    }

    fn model_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = Model::of(self.order.model);
        let label = model.map_or(self.order.model, |model| model.name);
        let (this, now) = (cx.entity().downgrade(), self.order.model);
        // Each one once, with the sizes and the price of whoever would make it.
        let reel = self.reel.read(cx);
        let bare = |model: &Model| Order { model: model.id, cast: 0, first_frame: None, last_frame: None, finishes: None, seconds: model.nearest_length(self.order.seconds), ..self.order.clone() };
        let models = MODELS.iter().filter(|model| model.routes.iter().any(|route| choose::allowed(route.provider)));
        let models: Vec<_> = models.filter_map(|model| Some((model, model.route(reel.settles(&bare(model), None))?))).collect();
        let button = Button::new("model").ghost().small().label(label).tooltip(t!("studio.model_tip")).dropdown_caret(true);
        button.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            models.iter().fold(menu.scrollable(true).max_h(px(440.)), |menu, (model, route)| {
                let (this, model) = (this.clone(), *model);
                let sizes = if route.one_size() { route.draft.name.to_string() } else { format!("{} / {}", route.draft.name, route.master.name) };
                let hint = format!("{} · {} · {}", model.hint(), a_minute(route), route.provider.name());
                let item = model_item(format!("{}  {sizes}", model.name), hint).checked(model.id == now);
                menu.item(item.on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| this.picks_model(model, cx)).ok();
                }))
            })
        })
    }

    /// Who makes it: by itself the cheapest, and any other if the person says so.
    fn provider_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let model = Model::of(self.order.model)?;
        let (this, now, chosen) = (cx.entity().downgrade(), self.order.provider, self.chosen);
        let reel = self.reel.read(cx);
        let wants = self.order.wants();
        let mut routes: Vec<_> = model.routes.iter().filter(|route| choose::allowed(route.provider)).map(|route| {
            (route.provider, reel.queue().costs(&self.order, route), choose::does(model, route, &wants), reel.has_key(route.provider) == Some(true))
        }).collect();
        routes.sort_by_key(|(_, cost, does, _)| (!*does, *cost));
        let button = Button::new("provider").ghost().small().label(now.name()).tooltip(t!("studio.provider.tip")).dropdown_caret(true);
        Some(button.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            let picks = this.clone();
            let cheapest = model_item(t!("studio.provider.cheapest").into_owned(), t!("studio.provider.cheapest_tip").into_owned());
            let cheapest = cheapest.checked(chosen.is_none()).on_click(move |_, _, cx| {
                picks.update(cx, |this, cx| this.picks_provider(None, cx)).ok();
            });
            let menu = routes.iter().fold(menu.scrollable(true).max_h(px(440.)).item(cheapest).separator(), |menu, (provider, cost, does, has_key)| {
                let (this, provider) = (this.clone(), *provider);
                let hint = match (does, has_key) {
                    (false, _) => t!("studio.provider.cannot"),
                    (_, false) => t!("studio.provider.no_key"),
                    _ if !provider.official() => t!("studio.gateway.what"),
                    _ => t!("studio.provider.your_key"),
                };
                let item = model_item(format!("{}  {}", provider.name(), shown(*cost)), hint.into_owned());
                menu.item(item.checked(chosen == Some(provider)).disabled(!does).on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| this.picks_provider(Some(provider), cx)).ok();
                }))
            });
            let this = this.clone();
            let key = PopupMenuItem::new(t!("studio.key.change", who = now.name())).icon(Icon::new(IconName::KeyRound));
            menu.separator().item(gateway_item()).item(key.on_click(move |_, _, cx| {
                this.update(cx, |this, cx| {
                    this.changes_key = Some(now);
                    cx.notify();
                })
                .ok();
            }))
        }))
    }

    fn length_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let model = Model::of(self.order.model)?;
        let (this, now) = (cx.entity().downgrade(), self.order.seconds);
        let button = Button::new("length").ghost().small().label(t!("studio.seconds", count = now)).tooltip(t!("studio.length_tip"));
        Some(button.dropdown_caret(true).dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            model.lengths().fold(menu.scrollable(true).max_h(px(260.)), |menu, seconds| {
                let this = this.clone();
                let item = PopupMenuItem::new(t!("studio.seconds", count = seconds)).checked(seconds == now);
                menu.item(item.on_click(move |_, _, cx| {
                    this.update(cx, |this, cx| this.changes(|order| order.seconds = seconds, cx)).ok();
                }))
            })
        }))
    }

    /// One of the pictures the shot has, with its way out.
    fn attached(&self, id: &'static str, path: &str, label: Cow<'static, str>, remove: fn(&mut Order), cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let picture = self.reel.update(cx, |reel, cx| reel.picture(path, cx));
        div()
            .h_flex()
            .gap_2()
            .h(px(36.))
            .pl(px(4.))
            .pr_1()
            .rounded(px(7.))
            .border_1()
            .border_color(t.hebra())
            .child(
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(t.realce())
                    .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover))),
            )
            .child(div().text_sm().child(label))
            .child(boton(id, IconName::X, t!("studio.remove_picture")).xsmall().on_click(cx.listener(move |this, _, _, cx| {
                this.changes(remove, cx);
            })))
    }

    /// Where the shot starts and ends, and who of the cast is in it.
    fn pictures(&self, cx: &mut Context<Self>) -> Div {
        let (written, reel) = (self.prompt.read(cx).value().to_string(), self.reel.read(cx));
        let (named, nobody) = cast::named(&written, reel.cast());
        let before: Vec<Shot> = reel.shots().into_iter().rev().filter(|shot| shot.frames.len() > 1).take(OFFERED).collect();
        let row = div().h_flex().flex_wrap().gap_2();
        let row = match (&self.order.first_frame, &self.order.follows) {
            (Some(path), from) => {
                let label = from.as_ref().map_or_else(|| t!("studio.starts_here"), |id| t!("studio.starts_after", shot = id));
                let row = row.child(self.attached("no-first", path, label, |order| (order.first_frame, order.last_frame, order.follows) = (None, None, None), cx));
                match &self.order.last_frame {
                    Some(path) => row.child(self.attached("no-last", path, t!("studio.ends_here"), |order| order.last_frame = None, cx)),
                    None if Model::of(self.order.model).is_some_and(|model| !model.ends) => row,
                    None => row.child(
                        Button::new("last").ghost().small().icon(Icon::new(IconName::Plus)).label(t!("studio.last_frame")).on_click(cx.listener(|this, _, _, cx| this.chooses_picture(false, cx))),
                    ),
                }
            }
            (None, _) if named.is_empty() => {
                let this = cx.entity().downgrade();
                let button = Button::new("first").ghost().small().icon(Icon::new(IconName::Plus)).label(t!("studio.first_frame"));
                row.child(button.tooltip(t!("studio.first_frame_tip")).dropdown_menu_with_anchor(Anchor::BottomLeft, move |mut menu, _, _| {
                    for shot in &before {
                        let (this, shot) = (this.clone(), shot.clone());
                        menu = menu.item(PopupMenuItem::new(t!("studio.end_of", shot = shot.id)).on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.starts_from(&shot, cx)).ok();
                        }));
                    }
                    let this = this.clone();
                    let choose = PopupMenuItem::new(t!("studio.choose_picture")).icon(Icon::new(IconName::Image));
                    menu.when(!before.is_empty(), |menu| menu.separator()).item(choose.on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.chooses_picture(true, cx)).ok();
                    }))
                }))
            }
            _ => row,
        };
        let members = named.iter().map(|member| {
            let picture = self.reel.update(cx, |reel, cx| reel.picture(&member.picture, cx));
            let t = cx.t();
            let face = div().size(px(20.)).rounded_full().overflow_hidden().bg(t.realce());
            div()
                .h_flex()
                .gap_1p5()
                .text_sm()
                .child(face.children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover))))
                .child(format!("@{}", member.name))
        });
        let members: Vec<Div> = members.collect();
        let lacking: Vec<String> = cast::lacking(&nobody, self.reel.read(cx).cast()).into_iter().cloned().collect();
        let strangers = nobody.iter().filter(|name| !lacking.contains(name)).map(|name| format!("@{name}")).collect::<Vec<_>>().join(", ");
        let row = row.children(members).when(!strangers.is_empty(), |row| row.child(quiet(t!("studio.not_in_cast", names = strangers), cx)));
        let adds = lacking.into_iter().enumerate().map(|(n, name)| {
            let label = t!("studio.outfit.add", name = name);
            let button = Button::new(("add-outfit", n)).ghost().small().icon(Icon::new(IconName::Plus)).label(label);
            button.on_click(cx.listener(move |this, _, _, cx| this.chooses_outfit(name.clone(), cx)))
        });
        let row = row.children(adds.collect::<Vec<_>>());
        let outfits: Vec<Div> = named.iter().filter(|member| member.name.contains(':')).enumerate().map(|(n, member)| self.outfit_line(n, member, cx)).collect();
        div().v_flex().gap_2().child(row).children(outfits)
    }

    /// What a named outfit is, as it will go, and the place to write it.
    fn outfit_line(&self, n: usize, member: &Member, cx: &mut Context<Self>) -> Div {
        let (picture, written) = (member.picture.clone(), member.outfit.clone().unwrap_or_default());
        if self.outfit_of.as_ref() == Some(&picture) {
            let saves = picture.clone();
            let save = Button::new(("save-outfit", n)).xsmall().primary().label(t!("studio.outfit.save"));
            let save = save.on_click(cx.listener(move |this, _, _, cx| this.writes_outfit(&saves, cx)));
            let box_ = div()
                .flex_1()
                .min_w(px(180.))
                .capture_action(cx.listener(move |this, _: &Enter, _, cx| {
                    this.writes_outfit(&picture, cx);
                    cx.stop_propagation();
                }))
                .child(Input::new(&self.outfit).small());
            return div().h_flex().flex_wrap().gap_2().child(div().text_sm().child(format!("@{}", member.name))).child(box_).child(save);
        }
        let said = match written.as_str() {
            "" => t!("studio.outfit.none", name = member.name),
            written => t!("studio.outfit.wears", name = member.name, outfit = written),
        };
        let change = Button::new(("change-outfit", n)).xsmall().ghost().label(t!("studio.outfit.change"));
        let change = change.on_click(cx.listener(move |this, _, window, cx| {
            this.outfit_of = Some(picture.clone());
            this.outfit.update(cx, |box_, cx| {
                box_.set_value(written.clone(), window, cx);
                box_.focus(window, cx);
            });
            cx.notify();
        }));
        div().h_flex().flex_wrap().gap_2().child(quiet(said.into_owned(), cx).min_w_0()).child(change)
    }

    fn writes_outfit(&mut self, picture: &str, cx: &mut Context<Self>) {
        let outfit = self.outfit.read(cx).value().to_string();
        self.reel.update(cx, |reel, cx| reel.wears(picture, outfit, cx));
        self.outfit_of = None;
        cx.notify();
    }

    fn chooses_outfit(&mut self, name: String, cx: &mut Context<Self>) {
        // In the scripts nobody can work Windows' own dialog.
        if cfg!(feature = "manejo") {
            return;
        }
        let asks = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t!("studio.choose_picture").into()) });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asks.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| this.reel.update(cx, |reel, cx| reel.adds_outfit(name, path, cx))).ok();
            }
        })
        .detach();
    }

    /// The place for a key, when there is none or it is being changed.
    fn key_form(&self, provider: Provider, has_one: bool, cx: &mut Context<Self>) -> Div {
        let page = provider.keys_page();
        let form = div().v_flex().gap_2().child(quiet(t!("studio.key.why", who = provider.name()), cx));
        let puts = cx.listener(move |this, _: &ClickEvent, window, cx| this.puts_key(provider, window, cx));
        form.child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .w(px(260.))
                        .capture_action(cx.listener(move |this, _: &Enter, window, cx| {
                            this.puts_key(provider, window, cx);
                            cx.stop_propagation();
                        }))
                        .child(Input::new(&self.key).small()),
                )
                .child(Button::new("save-key").small().primary().label(t!("studio.key.save")).on_click(puts))
                .child(Button::new("get-key").small().ghost().label(t!("studio.key.get")).on_click(move |_, _, cx| cx.open_url(page)))
                .when(has_one, |row| {
                    row.child(Button::new("remove-key").small().ghost().label(t!("studio.key.remove")).on_click(cx.listener(
                        move |this, _, _, cx| this.removes_key(provider, cx),
                    )))
                    .child(Button::new("leave-key").small().ghost().label(t!("studio.key.leave")).on_click(cx.listener(|this, _, _, cx| {
                        this.changes_key = None;
                        cx.notify();
                    })))
                }),
        )
    }

    /// The pictures that would not go with what is written, told by name and reason.
    fn unfit_lines(unfit: &[(String, Unfit)], cx: &App) -> Vec<Div> {
        let said = |why: Unfit, names: String| match why {
            Unfit::NoCast => t!("studio.unfit.no_cast", names = names),
            Unfit::TooMany => t!("studio.unfit.too_many", names = names, most = MOST_CAST),
            Unfit::WithFrame => t!("studio.unfit.with_frame", names = names),
            Unfit::NoPicture => t!("studio.unfit.no_picture", names = names),
        };
        [Unfit::NoCast, Unfit::TooMany, Unfit::WithFrame, Unfit::NoPicture]
            .into_iter()
            .filter_map(|why| {
                let names: Vec<String> = unfit.iter().filter(|(_, one)| *one == why).map(|(name, _)| format!("@{name}")).collect();
                (!names.is_empty()).then(|| wrong_line(said(why, names.join(", ")).into_owned(), cx))
            })
            .collect()
    }

    /// Exactly what the provider will receive: the model, the words as sent, each picture and what it is there for, the size,
    /// the length, the seed and the price.
    fn sent(&self, price: Option<Price>, cx: &mut Context<Self>) -> Div {
        let toggle = Button::new("sent").xsmall().ghost().label(t!("studio.sent.title"));
        let toggle = toggle.icon(Icon::new(if self.shows_sent { IconName::ChevronDown } else { IconName::ChevronRight }));
        let toggle = toggle.on_click(cx.listener(|this, _, _, cx| {
            this.shows_sent = !this.shows_sent;
            // The cast is read again: what is shown is what is on the disk now.
            this.reel.update(cx, |reel, cx| reel.looks_around(cx));
            cx.notify();
        }));
        let section = div().v_flex().gap_1().child(div().h_flex().child(toggle));
        let Some((model, route)) = self.order.route().filter(|_| self.shows_sent) else { return section };
        // Only which draft it is and the size leave then.
        if let Some(draft) = self.order.master_of.as_ref().filter(|_| self.order.finishes.is_some()) {
            return section.child(quiet(t!("studio.sent.finishes", shot = draft, size = route.master.name), cx));
        }
        let written = self.prompt.read(cx).value().to_string();
        let named = cast::named(&written, self.reel.read(cx).cast()).0;
        let size = route.size(self.order.quality);
        let size = match self.order.first_frame {
            Some(_) => t!("studio.sent.size_of_picture", size = size.name).into_owned(),
            // Most are told the name of the size, and only the model knows how many pixels it is.
            None if route.provider != Provider::Runware => size.name.to_string(),
            None => {
                let (width, height) = size.pixels(self.order.shape);
                format!("{}, {width}×{height}", size.name)
            }
        };
        let seed = self.order.seed.filter(|_| route.seeded(model)).map_or_else(|| t!("studio.sent.no_seed").into_owned(), |seed| seed.to_string());
        let price = price.map_or_else(|| t!("studio.asking_price", who = self.order.provider.name()).into_owned(), |price| price.shown());
        let facts = [
            (t!("studio.sent.model"), format!("{}, {}", model.name, self.order.provider.name())),
            (t!("studio.sent.size"), size),
            (t!("studio.sent.length"), t!("studio.seconds", count = self.order.seconds).into_owned()),
            (t!("studio.sent.seed"), seed),
            (t!("studio.sent.price"), price),
            (t!("studio.sent.words"), cast::sent_words(written.trim(), &named, route.naming(model))),
        ];
        let mut pictures: Vec<(String, String)> = vec![];
        if let Some(first) = &self.order.first_frame {
            pictures.push((first.clone(), t!("studio.sent.first").into_owned()));
        }
        if let Some(last) = &self.order.last_frame {
            pictures.push((last.clone(), t!("studio.sent.last").into_owned()));
        }
        for (n, member) in named.iter().enumerate() {
            let role = t!("studio.sent.cast", n = n + 1, name = member.name);
            pictures.push((member.picture.clone(), role.into_owned()));
        }
        let pictures: Vec<Div> = pictures
            .into_iter()
            .map(|(path, role)| {
                let picture = self.reel.update(cx, |reel, cx| reel.picture(&path, cx));
                let small = div().flex_none().w(px(48.)).h(px(32.)).rounded(px(4.)).overflow_hidden().bg(cx.t().realce());
                let small = small.children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain)));
                div().h_flex().gap_2().child(small).child(div().min_w_0().text_sm().child(role))
            })
            .collect();
        let facts: Vec<Div> = facts
            .into_iter()
            .map(|(label, value)| {
                let label = quiet(label.into_owned(), cx).flex_none().w(px(90.));
                div().flex().gap_2().child(label).child(div().min_w_0().flex_1().text_sm().child(value))
            })
            .collect();
        section.children(facts).children(pictures)
    }

    /// What it will be and, apart, the button with its price, which never goes out of sight.
    fn writing(&self, cx: &mut Context<Self>) -> (Div, AnyElement) {
        let provider = self.order.provider;
        let (has_key, usable) = (self.reel.read(cx).has_key(provider), self.reel.read(cx).is_usable());
        let (named, nobody) = cast::named(&self.prompt.read(cx).value(), self.reel.read(cx).cast());
        let lacking = cast::lacking(&nobody, self.reel.read(cx).cast()).into_iter().map(|name| (name.clone(), Unfit::NoPicture));
        let lacking: Vec<(String, Unfit)> = lacking.collect();
        let takes_cast = self.order.route().is_some_and(|(_, route)| route.cast);
        let unfit = [cast::unfit(&named, takes_cast, self.order.first_frame.is_some()), lacking].concat();
        let price = self.reel.update(cx, |reel, cx| reel.price(&Order { cast: named.len(), ..self.order.clone() }, cx));
        // Seen before pressing. When it is pressed it is seen again, with the list held.
        let purse = self.order.video.as_ref().and_then(|video| self.reel.read(cx).purse(video));
        let over = purse.filter(|purse| price.is_some_and(|price| !purse.fits(price)));
        let sizes = self.order.route().filter(|(_, route)| !route.one_size()).map(|(_, route)| (route.draft.name, route.master.name));
        let model = Model::of(self.order.model);
        let ends = model.is_none_or(|model| model.ends);
        let seeded = self.order.route().is_none_or(|(model, route)| route.seeded(model));
        let needs_first = model.is_some_and(|model| model.starts_from_picture) && self.order.first_frame.is_none();
        let frameless = self.order.first_frame.is_some() && self.order.route().is_some_and(|(_, route)| route.frameless);
        let finishes = self.order.finishes.is_some();
        let no_end = !ends && self.order.last_frame.is_some();
        let mut row = div().h_flex().flex_wrap().gap_1p5().child(self.model_button(cx));
        if let Some((draft, master)) = sizes {
            let choices = vec![
                (Quality::Draft, SharedString::from(t!("studio.draft", size = draft))),
                (Quality::Master, SharedString::from(t!("studio.master", size = master))),
            ];
            row = row.child(self.switch("quality", self.order.quality, choices, |order, quality| order.quality = quality, cx));
        }
        row = row.children(self.provider_button(cx)).children(self.length_button(cx));
        // With a first picture, the clip has the shape of the picture.
        if self.order.first_frame.is_none() {
            let choices = vec![(Shape::Wide, "16:9".into()), (Shape::Tall, "9:16".into())];
            row = row.child(self.switch("shape", self.order.shape, choices, |order, shape| order.shape = shape, cx));
        }
        let t = cx.t();
        let foot = if self.changes_key == Some(provider) || has_key == Some(false) {
            self.key_form(provider, has_key == Some(true), cx).into_any_element()
        } else {
            let label = match price {
                Some(price) => t!("studio.shoot_for", price = price.shown()),
                None => t!("studio.shoot"),
            };
            let shoot = Button::new("shoot")
                .small()
                .primary()
                .label(if self.leaving { t!("studio.leaving") } else { label })
                .disabled(self.leaving || price.is_none() || over.is_some() || no_end || needs_first || frameless || !unfit.is_empty() || !usable || self.is_empty(cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(price) = price {
                        this.shoots(price, window, cx);
                    }
                }));
            let saves = price.filter(|_| !finishes).and_then(|price| self.reel.read(cx).saves(&Order { cast: named.len(), ..self.order.clone() }, price));
            let beside = match price {
                None if finishes && !self.reel.read(cx).queue().needs_price(&self.order) => Some(t!("studio.no_finish", who = provider.name())),
                None => Some(t!("studio.asking_price", who = provider.name())),
                Some(price) if price.about => Some(t!("studio.about_note", who = provider.name())),
                Some(_) => None,
            };
            let beside = beside.map(|text| quiet(text, cx).min_w_0().flex_1());
            // Without its price the draft may be gone there: it can still be made anew.
            let anew = (finishes && price.is_none()).then(|| {
                Button::new("anew").small().outline().label(t!("studio.make_anew")).on_click(cx.listener(|this, _, _, cx| {
                    (this.finishing, this.order.finishes) = (None, None);
                    cx.notify();
                }))
            });
            let saves = saves.map(|(who, less)| quiet(t!("studio.save_with", price = shown_down(less), who = who.name()), cx).text_xs());
            let line = div().h_flex().flex_wrap().justify_end().gap_3().children(beside).children(anew).child(shoot);
            div().v_flex().gap_1().child(line).children(saves.map(|saves| div().h_flex().justify_end().child(saves))).into_any_element()
        };
        let master_of = self.order.master_of.as_ref().map(|id| {
            quiet(if finishes { t!("studio.finishes", shot = id) } else if seeded { t!("studio.master_of", shot = id) } else { t!("studio.master_of_no_seed", shot = id) }, cx)
        });
        let take_of = self.order.take_of.as_ref().map(|id| quiet(t!("studio.take.of", shot = id), cx));
        let next_seed = self.order.seed.filter(|_| seeded && !finishes).map(|seed| quiet(t!("studio.take.next_seed", seed = seed), cx));
        let rewrites = Model::of(self.order.model).filter(|model| model.rewrites);
        let rewrites = rewrites.map(|model| quiet(t!("studio.rewrites", model = model.name), cx));
        // By the price that is on the button or the one published, whichever is more: a low guess does not take it away.
        let published = self.order.route().and_then(|(_, route)| match route.size(self.order.quality).rate {
            Rate::Written(micro) => Some(micro),
            Rate::Card(..) => None,
        });
        let second = price.map(|price| price.micro / u64::from(self.order.seconds.max(1))).max(published).filter(|second| *second >= DEAR_SECOND);
        let dear = second.map(|second| dear_line(t!("studio.dear", price = shown(second * 60)), cx));
        let no_end = no_end.then(|| wrong_line(t!("studio.wrong.no_end"), cx));
        let no_end = no_end.or_else(|| needs_first.then(|| quiet(t!("studio.wrong.needs_first"), cx)));
        let no_end = no_end.or_else(|| frameless.then(|| wrong_line(t!("studio.wrong.frameless"), cx)));
        let beware = beware(provider).map(|text| quiet(text, cx));
        let elsewhere = self.elsewhere.clone().map(|told| quiet(told, cx));
        let wrong = match over {
            Some(purse) => {
                let line = wrong_line(t!("studio.video.over", left = shown_down(purse.left()), limit = shown(purse.limit)), cx);
                let change = Button::new("change-limit").small().outline().label(t!("studio.video.change"));
                let change = change.on_click(cx.listener(|_, _, _, cx| cx.emit(CardEvent::Limit)));
                Some(div().h_flex().flex_wrap().gap_2().child(line.min_w_0().flex_1()).child(change))
            }
            None => self.wrong.clone().map(|wrong| wrong_line(wrong, cx)),
        };
        let unfit = Self::unfit_lines(&unfit, cx);
        let foot = div().v_flex().flex_none().gap_2().children(elsewhere).children(beware).children(unfit).children(no_end).children(dear).children(wrong).child(foot).into_any_element();
        let body = div()
            .v_flex()
            .gap_2()
            .child(row)
            .child(
                div()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.hebra())
                    .bg(t.hondo())
                    .px_1p5()
                    .py_1()
                    .child(Textarea::new(&self.prompt).appearance(false)),
            )
            .children(take_of)
            .children(master_of)
            .children(next_seed)
            .children(rewrites)
            .child(self.pictures(cx))
            .child(self.sent(price, cx));
        (body, foot)
    }

    /// Bringing it can be measured. Making it cannot: nobody says how far it is.
    fn how_much(&self, shot: &Shot, cx: &App) -> Option<Div> {
        let (come, whole) = self.reel.read(cx).queue().coming(&shot.id)?;
        let part = whole.filter(|whole| *whole > 0).map(|whole| come as f32 / whole as f32);
        let t = cx.t();
        let bar = part.map(|part| div().h(px(3.)).w(px(120.)).rounded_full().bg(t.hebra()).child(div().h_full().rounded_full().bg(t.lana_media()).w(relative(part.min(1.)))));
        let weighs = peso_en(come, &crate::i18n::current());
        Some(div().h_flex().gap_2().children(bar).child(quiet(weighs, cx)))
    }

    fn going(&self, shot: &Shot, cx: &mut Context<Self>) -> Div {
        let (id, stopping) = (shot.id.clone(), self.reel.read(cx).queue().is_stopping(&shot.id));
        let spent = duracion(ahora().saturating_sub(shot.created));
        let account = self.reel.read(cx).queue().account(shot.provider);
        let line = div()
            .h_flex()
            .flex_wrap()
            .gap_3()
            .child(div().text_sm().child(how_it_goes(shot, stopping)))
            .child(quiet(spent, cx))
            .children(self.how_much(shot, cx))
            .child(div().flex_1())
            .when(shot.provider.can_stop() && !stopping && shot.remote.is_some() && shot.state != State::Saving, |row| {
                row.child(Button::new("stop").small().ghost().label(t!("studio.stop")).on_click(cx.listener(move |this, _, _, cx| {
                    this.reel.update(cx, |reel, cx| reel.stops(&id, cx));
                })))
            });
        let can_close = match shot.provider {
            Provider::Replicate => t!("studio.keeps_an_hour", who = shot.provider.name()),
            // It does not say for how long it keeps them.
            Provider::Pika => t!("studio.can_close_soon", who = shot.provider.name()),
            _ => t!("studio.can_close"),
        };
        div().v_flex().gap_2().child(line).child(quiet(can_close, cx)).children(account.map(|why| {
            wrong_line(trouble_said(&why, shot.provider, true), cx)
        }))
    }

    fn ready(&self, shot: &Shot, cx: &mut Context<Self>) -> Div {
        let reel = self.reel.read(cx);
        let (clip, ffmpeg) = (shot.clip.as_deref().and_then(|clip| reel.clip(clip)), reel.has_ffmpeg());
        let Some(clip) = clip else { return div().child(wrong_line(t!("studio.clip_gone"), cx)) };
        let button = |id: &'static str, label: Cow<'static, str>| Button::new(id).small().outline().label(label);
        let (plays, gives, shows) = (shot.clip.clone().unwrap_or_default(), clip.clone(), clip);
        let has_frames = shot.frames.len() > 1;
        let mut row = div().h_flex().flex_wrap().gap_2().child(
            Button::new("play").small().primary().icon(Icon::new(IconName::Play)).label(t!("studio.play")).tooltip(t!("studio.play_tip")).on_click(cx.listener(
                move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.plays(&plays, cx)),
            )),
        );
        let one_size = Model::of(&shot.model).and_then(|model| model.route(shot.provider)).is_some_and(Route::one_size);
        if shot.quality == Quality::Draft && !one_size {
            let shot = shot.clone();
            row = row.child(button("master", t!("studio.make_master")).tooltip(t!("studio.make_master_tip")).on_click(cx.listener(
                move |this, _, window, cx| this.makes_master(&shot, window, cx),
            )));
        }
        let take = shot.clone();
        row = row.child(button("take", t!("studio.take.another")).tooltip(t!("studio.take.another_tip")).on_click(cx.listener(
            move |this, _, window, cx| this.makes_take(&take, window, cx),
        )));
        let next = shot.clone();
        row = row
            .child(button("next", t!("studio.next")).tooltip(t!("studio.next_tip")).disabled(!has_frames).on_click(cx.listener(
                move |this, _, window, cx| this.makes_next(&next, window, cx),
            )))
            .when(!self.in_studio, |row| {
                row.child(button("give", t!("studio.give")).tooltip(t!("studio.give_tip")).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(CardEvent::Give(gives.clone()));
                })))
            })
            .child(boton("folder", IconName::FolderOpen, t!("studio.in_folder")).on_click(move |_, _, cx| cx.reveal_path(&shows)));
        let id = shot.id.clone();
        let no_frames = (!has_frames).then(|| {
            let line = quiet(if ffmpeg { t!("studio.no_frames") } else { t!("studio.no_ffmpeg") }, cx);
            div().h_flex().flex_wrap().gap_2().child(line.min_w_0()).child(
                Button::new("frames").small().ghost().label(t!("studio.look_again")).on_click(cx.listener(move |this, _, _, cx| {
                    this.reel.update(cx, |reel, cx| {
                        reel.looks_around(cx);
                        reel.takes_frames(&id, cx);
                    });
                })),
            )
        });
        // What can be done goes beside the picture, where there is room: under it, on a low window, it would not be seen.
        let (wide, tall) = if self.in_studio && !self.low { (px(480.), px(270.)) } else { (px(256.), px(144.)) };
        let picture = has_frames.then(|| div().flex_none().w(wide).max_w_full().h(tall).child(self.preview.clone()));
        let takes = self.takes(shot, cx);
        let trim = self.trim(shot, cx);
        let rest = div().v_flex().gap_3().min_w(px(200.)).flex_1().children(no_frames).child(takes).child(trim).child(row);
        div().flex().flex_row().flex_wrap().items_start().gap_3().children(picture).child(rest)
    }

    /// How much of each end is left out of the film.
    fn trim(&self, shot: &Shot, cx: &mut Context<Self>) -> Div {
        let mut row = div().h_flex().flex_wrap().gap_1p5();
        for (n, at_start, ms) in [(0, true, shot.trim.start_ms), (1, false, shot.trim.end_ms)] {
            let seconds = format!("{:.1}", f64::from(ms) / 1000.);
            let label = if at_start { t!("studio.trim.start", seconds = seconds) } else { t!("studio.trim.end", seconds = seconds) };
            let step = |id: &'static str, sign: &'static str, by_ms: i64, tip: Cow<'static, str>, cx: &mut Context<Self>| {
                let id_of_shot = shot.id.clone();
                let button = Button::new((id, n as usize)).xsmall().ghost().label(sign).tooltip(tip);
                button.on_click(cx.listener(move |this, _, _, cx| {
                    this.reel.update(cx, |reel, cx| reel.trims(&id_of_shot, at_start, by_ms, cx));
                }))
            };
            let less = step("trim-less", "−", -500, t!("studio.trim.less"), cx).disabled(ms == 0);
            let more = step("trim-more", "+", 500, t!("studio.trim.more"), cx);
            row = row.child(quiet(label.into_owned(), cx)).child(less).child(more);
        }
        row
    }

    /// The takes of a shot that has one here: which one is seen, which one is in the film and, when the master of an approved
    /// draft has arrived, the choice between them.
    fn takes(&self, shot: &Shot, cx: &mut Context<Self>) -> Div {
        let (takes, choose) = (self.reel.read(cx).takes(&shot.id), self.reel.read(cx).to_choose(&shot.id));
        let mut row = div().h_flex().flex_wrap().gap_1p5();
        if takes.len() > 1 {
            row = row.child(quiet(t!("studio.take.all"), cx));
            for (n, take) in takes.iter().enumerate() {
                let id = take.id.clone();
                let button = Button::new(("take-of", n)).xsmall().label(format!("{} · {}", n + 1, take.size));
                let button = if take.id == shot.id { button.outline() } else { button.ghost() };
                let button = button.when(take.kept, |button| button.icon(Icon::new(IconName::CircleCheck)));
                row = row.child(button.on_click(cx.listener(move |this, _, window, cx| this.shows(&id, window, cx))));
            }
        }
        let (id, kept) = (shot.id.clone(), shot.kept);
        let label = if kept { t!("studio.film.unkeep") } else { t!("studio.film.keep") };
        row = row.child(Button::new("keep-take").xsmall().ghost().label(label).on_click(cx.listener(move |this, _, _, cx| {
            this.reel.update(cx, |reel, cx| reel.keeps(&id, !kept, cx));
        })));
        let seeded = Model::of(&shot.model).is_none_or(|model| model.seeded);
        let seed = seeded.then(|| quiet(t!("studio.take.seed", seed = shot.seed), cx));
        let choice = choose.map(|(draft, master)| {
            let line = quiet(t!("studio.take.choose", draft = draft, master = master), cx);
            let declines = master.clone();
            let keep = Button::new("keep-draft").small().outline().label(t!("studio.take.keep_draft"));
            let keep = keep.on_click(cx.listener(move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.keeps_draft(&declines, cx))));
            let uses = Button::new("use-master").small().outline().label(t!("studio.take.use_master"));
            let uses = uses.on_click(cx.listener(move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.keeps(&master, true, cx))));
            div().v_flex().gap_1().child(line).child(div().h_flex().flex_wrap().gap_2().child(keep).child(uses))
        });
        div().v_flex().gap_1p5().children(seed).child(row).children(choice)
    }

    fn told(&self, shot: &Shot, cx: &mut Context<Self>) -> Div {
        let id = shot.id.clone();
        let body = match &shot.state {
            State::Ready => return self.ready(shot, cx),
            state if state.is_going() => return self.going(shot, cx),
            State::Failed { why } => wrong_line(trouble_said(why, shot.provider, false), cx),
            State::Unknown if shot.can_be_looked_for() => {
                wrong_line(t!("studio.unknown_end", who = shot.provider.name(), price = shown(shot.estimate_micro_usd)), cx)
            }
            State::Unknown => wrong_line(t!("studio.unknown_why", who = shot.provider.name(), price = shown(shot.estimate_micro_usd)), cx),
            State::NotSaved { why } => {
                let why = match why {
                    NotSaved::Lost => t!("studio.not_saved.lost"),
                    NotSaved::Gone => t!("studio.not_saved.gone"),
                    NotSaved::Disk(why) => t!("studio.not_saved.disk", why = why),
                };
                wrong_line(why, cx)
            }
            _ => quiet(how_it_goes(shot, false), cx),
        };
        // It gave no clip and takes money from its video. Only the person can see whether it was charged.
        let of_one = shot.video.as_ref().is_some_and(|video| self.reel.read(cx).purse(video).is_some());
        let doubt = of_one && shot.is_in_doubt();
        let body = div().v_flex().gap_2().child(body).when(doubt, |body| {
            body.child(quiet(t!("studio.video.counts", price = shown(shot.costs()), who = shot.provider.name()), cx))
        });
        let mut row = div().h_flex().flex_wrap().gap_2();
        if matches!(shot.state, State::NotSaved { .. }) {
            row = row.child(Button::new("save-again").small().primary().label(t!("studio.save_again")).on_click(cx.listener(move |this, _, _, cx| {
                this.reel.update(cx, |reel, cx| reel.saves_again(&id, cx));
            })));
        } else {
            let (again, page, looked, free) = (shot.clone(), shot.provider.keys_page(), id.clone(), id.clone());
            row = row
                .when(shot.can_be_looked_for(), |row| {
                    row.child(Button::new("look-for-it").small().primary().label(t!("studio.look_for_it")).on_click(cx.listener(
                        move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.looks_again(&looked, cx)),
                    )))
                })
                .child(Button::new("again").small().outline().label(t!("studio.change_it")).on_click(cx.listener(
                    move |this, _, window, cx| this.makes_again(&again, window, cx),
                )))
                .when(doubt, |row| {
                    row.child(Button::new("not-charged").small().outline().label(t!("studio.video.not_charged")).on_click(cx.listener(
                        move |this, _, _, cx| this.reel.update(cx, |reel, cx| reel.was_not_charged(&free, cx)),
                    )))
                })
                .when(shot.state == State::Unknown || doubt, |row| {
                    row.child(Button::new("panel").small().ghost().label(t!("studio.open_panel", who = shot.provider.name())).on_click(move |_, _, cx| cx.open_url(page)))
                })
                .child(Button::new("forget").small().ghost().label(t!("studio.forget")).on_click(cx.listener(move |this, _, window, cx| {
                    this.reel.update(cx, |reel, cx| reel.forgets(&id, cx));
                    this.writes("", window, cx);
                    if !this.in_studio {
                        cx.emit(CardEvent::Close);
                    }
                })));
        }
        div().v_flex().gap_2().child(body).child(row)
    }

    fn head(&self, shot: Option<&Shot>, cx: &mut Context<Self>) -> Div {
        let t = cx.t();
        let title = shot.map_or_else(|| t!("studio.new_shot").into_owned(), |shot| shot.id.clone());
        let about = shot.map(|shot| {
            let model = Model::of(&shot.model).map_or(shot.model.clone(), |model| model.name.to_string());
            let seconds = t!("studio.seconds", count = shot.seconds);
            let cost = shot.charged_micro_usd.map_or_else(
                || Price { micro: shot.estimate_micro_usd, about: shot.estimate_is_approximate }.shown(),
                shown,
            );
            format!("{model}, {}, {seconds}, {cost}", shot.size)
        });
        div()
            .h_flex()
            .gap_2()
            .child(Icon::new(IconName::Clapperboard).small().text_color(t.lana_tenue()))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title))
            .children(about.map(|about| quiet(about, cx).min_w_0().truncate()))
            .child(div().flex_1())
            .when(shot.is_some(), |row| {
                row.child(Button::new("another").xsmall().ghost().label(t!("studio.new_shot")).on_click(cx.listener(|this, _, window, cx| this.writes("", window, cx))))
            })
            .when(!self.in_studio, |row| {
                row.child(boton("studio", IconName::GalleryHorizontalEnd, t!("studio.see_all")).xsmall().on_click(cx.listener(|_, _, _, cx| cx.emit(CardEvent::Studio))))
                    .child(boton("close-card", IconName::X, t!("studio.close_card")).xsmall().on_click(cx.listener(|_, _, _, cx| cx.emit(CardEvent::Close))))
            })
    }
}

impl Render for ShotCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.low = is_low(window);
        let shot = self.shot.as_ref().and_then(|id| self.reel.read(cx).shot(id));
        let notice = self.reel.read(cx).notice().filter(|_| !self.in_studio);
        let head = self.head(shot.as_ref(), cx);
        let (body, foot) = match &shot {
            Some(shot) => {
                let prompt = quiet(shot.prompt.clone(), cx).line_clamp(2);
                (div().v_flex().gap_2().child(prompt).child(self.told(shot, cx)), None)
            }
            None => {
                self.settles(cx);
                let (body, foot) = self.writing(cx);
                (body, Some(foot))
            }
        };
        let t = cx.t();
        div()
            .id("shot-card")
            .track_focus(&self.focus)
            .v_flex()
            .w_full()
            .when_some(self.tallest, |card, tallest| card.max_h(tallest))
            .gap_2()
            .p_3()
            .rounded(px(11.))
            .border_1()
            .border_color(t.hebra())
            .bg(t.realce())
            .on_drop(cx.listener(Self::drops))
            .child(head.flex_none())
            .children(notice.map(|notice| wrong_line(notice, cx).flex_none()))
            .child(div().id("shot-body").v_flex().min_h_0().overflow_y_scroll().child(body.flex_none()))
            .children(foot)
    }
}
