//! "Rented machine", in the studio: what will be made on it and what that adds up to. On the left the profiles and what can be
//! added, on the right the sum, and under both one line with all of it, which is always in sight. What is chosen is kept with
//! the project. The figures are the engine's (`rig`): here they are only said, and one that is not known is said so.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use super::card::{quiet, wrong_line};
use super::price::{shown, shown_down, typed};
use super::reel::Reel;
use super::rig::{
    Addon, CONSOLE_PAGE, Catalog, Client, Commercial, Gpu, KEY_ID, KEYS_PAGE, Keeper, Lease, Machine, NotRented, Notice, Plan, Profile, Rig, Sum, Typed,
    is_repo, per_hour, phrase, seconds_that_fit,
};
use crate::claves::almacen;
use crate::claves::clave::Clave;
use crate::piezas::{Pulsable as _, ahora, duracion};
use crate::tema::ConTintes as _;

pub enum RigEvent {
    /// Back to the shots.
    Back,
}

/// From this width the list and the sum go side by side.
const TWO_COLUMNS: Pixels = px(628.);

pub struct RigView {
    reel: Entity<Reel>,
    rig: Rig,
    repo: Entity<InputState>,
    limit: Entity<InputState>,
    key: Entity<InputState>,
    phrase: Entity<InputState>,
    /// None until the Credential Manager has been looked at.
    has_key: Option<bool>,
    /// The phrase is being asked for, to rent for at most this.
    asking: Option<u64>,
    /// The machine is being asked for, or told to stop.
    busy: bool,
    /// The last rental there has been, on or gone.
    lease: Option<Lease>,
    wrong: Option<SharedString>,
    /// Why the rental could not be read. It is not taken to mean that there is none.
    unread: Option<SharedString>,
    /// How wide the pane is, as it was last drawn.
    width: Pixels,
    ticks: Task<()>,
    focus: FocusHandle,
    _looks: [Subscription; 3],
}

impl EventEmitter<RigEvent> for RigView {}

impl Focusable for RigView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn gb_said(amount: impl std::fmt::Display) -> String {
    t!("studio.rig.gb", amount = amount).into_owned()
}

/// "0.4 GB", "72 GB". Up, so that no more room is needed than what was read.
fn gigas(gb: f64) -> String {
    let tenths = (gb * 10. - 1e-6).ceil().max(0.) as u64;
    let amount = match tenths {
        0..=99 if tenths % 10 != 0 => format!("{}{}{}", tenths / 10, t!("units.decimal"), tenths % 10),
        _ => tenths.div_ceil(10).to_string(),
    };
    gb_said(amount)
}

/// "14 min", "1 h 05 min".
fn minutes_said(minutes: u64) -> String {
    match minutes {
        0..=59 => format!("{minutes} min"),
        _ if minutes % 60 == 0 => format!("{} h", minutes / 60),
        _ => format!("{} h {:02} min", minutes / 60, minutes % 60),
    }
}

/// "+4 GB · +3 min".
fn adds(addon: &Addon) -> String {
    let size = addon.gb.map_or_else(|| t!("studio.rig.size_unknown").into_owned(), |gb| format!("+{}", gigas(gb)));
    let time = addon.prep_minutes.map_or_else(|| t!("studio.rig.time_unknown").into_owned(), |m| format!("+{}", minutes_said(m.into())));
    format!("{size} · {time}")
}

/// The weights of a profile, with its room to work. None if a figure is missing.
fn profile_gb(profile: &Profile) -> Option<f64> {
    let weights: Option<f64> = profile.weights.iter().map(|weight| weight.gb).sum();
    Some(weights? + f64::from(profile.disk_extra_gb?))
}

/// The licences of its weights, each once.
fn licenses(profile: &Profile) -> String {
    let mut all: Vec<&str> = vec![];
    for weight in &profile.weights {
        let license = weight.license.as_deref();
        if let Some(license) = license.filter(|license| !all.contains(license)) {
            all.push(license);
        }
    }
    if all.is_empty() || profile.weights.iter().any(|weight| weight.license.is_none()) {
        return t!("studio.rig.sell_unknown").into_owned();
    }
    all.join(", ")
}

/// One line for each thing chosen: its name and what it takes on the disk.
fn lines(catalog: &Catalog, rig: &Rig) -> Vec<(String, String)> {
    let Some(profile) = catalog.profile(&rig.profile) else { return vec![] };
    let size = |gb: Option<f64>| gb.map_or_else(|| t!("studio.rig.not_known").into_owned(), gigas);
    let mut lines = vec![(profile.name.clone(), size(profile_gb(profile)))];
    for addon in rig.addons.iter().filter_map(|id| catalog.addon(id)).filter(|addon| addon.goes_with(&profile.id)) {
        let repo = rig.repo.as_deref().filter(|repo| addon.asks_for_repo() && is_repo(repo));
        lines.push((repo.map_or_else(|| addon.name.clone(), str::to_string), size(addon.gb)));
    }
    lines
}

/// Which figures of the sum are only the least it can be, because one of its parts does not say its own.
#[derive(Debug, Default, PartialEq)]
struct Least {
    disk: bool,
    minutes: bool,
    memory: bool,
}

fn least(catalog: &Catalog, rig: &Rig) -> Least {
    let Some(profile) = catalog.profile(&rig.profile) else { return Least::default() };
    let added: Vec<&Addon> = rig.addons.iter().filter_map(|id| catalog.addon(id)).filter(|addon| addon.goes_with(&profile.id)).collect();
    Least {
        disk: profile_gb(profile).is_none() || added.iter().any(|addon| addon.gb.is_none()),
        minutes: profile.prep_minutes.is_none() || added.iter().any(|addon| addon.prep_minutes.is_none()),
        memory: profile.min_vram_gb.is_none() || added.iter().any(|addon| addon.min_vram_gb.is_none()),
    }
}

/// A figure that is only the least it can be is said so.
fn at_least(said: String, is: bool) -> String {
    if is { t!("studio.rig.at_least", amount = said).into_owned() } else { said }
}

fn may_be_sold(commercial: Option<Commercial>) -> String {
    match commercial {
        Some(Commercial::Yes) => t!("studio.rig.sell_yes"),
        Some(Commercial::No) => t!("studio.rig.sell_no"),
        Some(Commercial::Conditions) => t!("studio.rig.sell_if"),
        None => t!("studio.rig.sell_unknown"),
    }
    .into_owned()
}

fn card_said(gpu: &Gpu) -> String {
    gpu.vram_gb.map_or_else(|| gpu.name.clone(), |gb| t!("studio.rig.card_said", name = gpu.name, gb = gb).into_owned())
}

/// The cards that can be rented and have the memory, the cheapest first.
fn that_fit(catalog: &Catalog, needed: u32) -> Vec<(&Gpu, u64)> {
    let mut fit: Vec<(&Gpu, u64)> = catalog
        .gpus
        .iter()
        .filter(|gpu| gpu.runpod.is_some() && gpu.vram_gb.is_some_and(|has| has >= needed))
        .filter_map(|gpu| Some((gpu, gpu.per_hour_micro()?)))
        .collect();
    fit.sort_by_key(|(_, micro)| *micro);
    fit
}

/// How long a limit gives. `per_hour` has the disk in it, which is charged too.
fn gives(limit: u64, per_hour: u64) -> String {
    minutes_said(seconds_that_fit(limit, per_hour) / 60)
}

/// "about 14 min, once". One that is only the least it can be is not also "about".
fn prep_said(minutes: u32, least: bool) -> String {
    let time = minutes_said(minutes.into());
    if least { t!("studio.rig.once_least", time = time) } else { t!("studio.rig.once", time = time) }.into_owned()
}

/// Everything in one line.
fn whole_line(catalog: &Catalog, rig: &Rig, sum: &Sum, limit: Option<u64>) -> String {
    let least = least(catalog, rig);
    let mut said = vec![
        at_least(gb_said(sum.disk_gb), least.disk),
        t!("studio.rig.line_prep", time = at_least(minutes_said(sum.prep_minutes.into()), least.minutes)).into_owned(),
        sum.gpu.map_or_else(|| t!("studio.rig.no_card").into_owned(), card_said),
        sum.per_hour_micro
            .map_or_else(|| t!("studio.rig.price_unknown").into_owned(), |micro| t!("studio.rig.an_hour", price = shown(micro)).into_owned()),
    ];
    said.extend(limit.map(|limit| t!("studio.rig.line_limit", price = shown(limit)).into_owned()));
    said.join(" · ")
}

impl RigView {
    pub fn new(reel: Entity<Reel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rig = reel.read(cx).rig();
        let written = rig.repo.clone().unwrap_or_default();
        let repo = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.rig.repo_shape")).default_value(written));
        let limit = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.video.amount")));
        let key = cx.new(|cx| InputState::new(window, cx).placeholder(t!("keys.paste")).masked(true));
        let phrase = cx.new(|cx| InputState::new(window, cx).placeholder(t!("studio.rig.phrase_field")));
        let looks = [
            cx.subscribe(&repo, |this: &mut Self, repo, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let written = repo.read(cx).value().trim().to_string();
                    let written = (!written.is_empty()).then_some(written);
                    this.changes(|rig| rig.repo = written, cx);
                }
            }),
            cx.observe(&limit, |_, _, cx| cx.notify()),
            cx.observe(&phrase, |_, _, cx| cx.notify()),
        ];
        let mut view = Self {
            reel,
            rig,
            repo,
            limit,
            key,
            phrase,
            has_key: None,
            asking: None,
            busy: false,
            lease: None,
            wrong: None,
            unread: None,
            width: px(0.),
            ticks: Task::ready(()),
            focus: cx.focus_handle(),
            _looks: looks,
        };
        view.looks_around(cx);
        view.ticks = Self::keeps_watch(cx);
        view
    }

    /// Whether there is a key, and how the last rental is.
    fn looks_around(&mut self, cx: &mut Context<Self>) {
        let looks = cx.background_spawn(async { (almacen::lee(KEY_ID).is_some(), Keeper::of_lup().lease()) });
        cx.spawn(async move |this, cx| {
            let (has_key, lease) = looks.await;
            this.update(cx, |this, cx| {
                this.has_key = Some(has_key);
                this.hears(lease, cx);
            })
            .ok();
        })
        .detach();
    }

    fn hears(&mut self, lease: Result<Option<Lease>, NotRented>, cx: &mut Context<Self>) {
        match lease {
            Ok(lease) => {
                // What was said of one that is gone has no more to say.
                if self.lease.as_ref().is_some_and(Lease::is_running) && !lease.as_ref().is_some_and(Lease::is_running) {
                    self.wrong = None;
                }
                (self.lease, self.unread) = (lease, None);
            }
            Err(why) => self.unread = Some(why.said().into()),
        }
        cx.notify();
    }

    /// While the screen is open, what is written down is read again: the watch over the machine writes there what it finds.
    /// While one is on, the seconds that are left go by too.
    fn keeps_watch(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            for second in 1_u64.. {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticks = this.update(cx, |this, cx| {
                    if this.lease.as_ref().is_some_and(Lease::is_running) {
                        cx.notify();
                    }
                });
                if ticks.is_err() {
                    return;
                }
                if second % 5 == 0 {
                    let lease = cx.background_spawn(async { Keeper::of_lup().lease() }).await;
                    this.update(cx, |this, cx| this.hears(lease, cx)).ok();
                }
            }
        })
    }

    fn puts_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.key.read(cx).value().to_string();
        let saved = Clave::nueva(&written).ok_or_else(|| t!("keys.odd_key").into_owned()).and_then(|key| almacen::guarda(KEY_ID, &key));
        match saved {
            Ok(()) => {
                self.key.update(cx, |key, cx| key.set_value("", window, cx));
                self.wrong = None;
                self.looks_around(cx);
            }
            Err(why) => self.wrong = Some(why.into()),
        }
        cx.notify();
    }

    fn asks(&mut self, limit: u64, window: &mut Window, cx: &mut Context<Self>) {
        (self.asking, self.wrong) = (Some(limit), None);
        self.phrase.update(cx, |phrase, cx| {
            phrase.set_value("", window, cx);
            phrase.focus(window, cx);
        });
        cx.notify();
    }

    /// The only place from where a machine is asked for: with the phrase written for this price.
    fn rents(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let Some(typed) = Typed::from(&self.phrase.read(cx).value(), &plan) else { return };
        if self.busy {
            return;
        }
        (self.busy, self.asking, self.wrong) = (true, None, None);
        cx.notify();
        let rents = cx.background_spawn(smol::unblock(move || {
            let keeper = Keeper::of_lup();
            let rented = Client::from_store().map(|client| keeper.rent(&client, &plan, typed, ahora()));
            (rented, keeper.lease())
        }));
        cx.spawn(async move |this, cx| {
            let (rented, lease) = rents.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.has_key = Some(rented.is_some());
                this.hears(lease, cx);
                if let Some(Err(why)) = rented {
                    this.wrong = Some(why.said().into());
                }
            })
            .ok();
        })
        .detach();
    }

    /// Never held back: while the machine is being asked for, or told to go, the engine takes the wish down.
    fn turns_off(&mut self, cx: &mut Context<Self>) {
        self.wrong = None;
        cx.notify();
        let off = cx.background_spawn(smol::unblock(|| {
            let keeper = Keeper::of_lup();
            match Client::from_store() {
                Some(client) => keeper.turn_off(&client, ahora()),
                None => keeper.lease(),
            }
        }));
        cx.spawn(async move |this, cx| {
            let lease = off.await;
            this.update(cx, |this, cx| match lease {
                Ok(lease) => this.hears(Ok(lease), cx),
                // What it says of the wish stays on screen, though the rental itself can be read.
                Err(why) => {
                    this.wrong = Some(why.said().into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn changes(&mut self, change: impl FnOnce(&mut Rig), cx: &mut Context<Self>) {
        let before = self.rig.clone();
        change(&mut self.rig);
        if self.rig != before {
            self.keeps(cx);
            cx.notify();
        }
    }

    fn keeps(&self, cx: &mut Context<Self>) {
        let rig = self.rig.clone();
        self.reel.update(cx, |reel, cx| reel.keeps_rig(rig, cx));
    }

    fn title(text: impl Into<SharedString>) -> Div {
        div().text_sm().font_weight(FontWeight::SEMIBOLD).child(text.into())
    }

    fn profile_row(&self, n: usize, profile: &'static Profile, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.rig.profile == profile.id;
        let license = licenses(profile);
        let t = cx.t();
        div()
            .id(("profile", n))
            .pulsable(profile.name.clone())
            .aria_selected(on)
            .tab_index(0)
            .v_flex()
            .gap_1()
            .px_3()
            .py_2()
            .rounded(px(8.))
            .border_1()
            .border_color(if on { t.lana() } else { t.hebra() })
            .cursor_pointer()
            .map(|row| if on { row.bg(t.pulsado()) } else { row.hover(|row| row.bg(t.roce())) })
            .focus_visible(|row| row.border_color(t.lana()))
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(profile.name.clone()))
            .child(div().text_sm().text_color(t.lana_media()).child(profile.line.clone()))
            .child(div().text_xs().text_color(t.lana_tenue()).child(license))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.changes(
                    |rig| {
                        rig.profile = profile.id.clone();
                        rig.addons.retain(|id| Catalog::built_in().addon(id).is_some_and(|addon| addon.goes_with(&profile.id)));
                    },
                    cx,
                );
            }))
    }

    fn addon_row(&self, n: usize, addon: &'static Addon, cx: &mut Context<Self>) -> Div {
        let on = self.rig.addons.contains(&addon.id);
        let this = cx.entity().downgrade();
        let switch = Switch::new(("addon", n)).small().checked(on).accessibility_label(addon.name.clone()).on_click(
            move |on: &bool, _, cx| {
                let on = *on;
                this.update(cx, |this, cx| {
                    this.changes(
                        |rig| {
                            if on {
                                rig.addons.insert(addon.id.clone());
                            } else {
                                rig.addons.remove(&addon.id);
                            }
                        },
                        cx,
                    )
                })
                .ok();
            },
        );
        let written = self.rig.repo.as_deref().unwrap_or_default();
        let field = (on && addon.asks_for_repo()).then(|| {
            let odd = !written.is_empty() && !is_repo(written);
            div()
                .v_flex()
                .gap_1()
                .child(div().w(px(260.)).max_w_full().child(Input::new(&self.repo).small()))
                .children(odd.then(|| wrong_line(t!("studio.rig.repo_odd"), cx)))
        });
        let t = cx.t();
        div()
            .h_flex()
            .items_start()
            .gap_3()
            .py_1p5()
            .child(div().flex_none().pt(px(2.)).child(switch))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap_x_2()
                            .child(div().text_sm().child(addon.name.clone()))
                            .child(div().text_xs().text_color(t.lana_tenue()).child(adds(addon))),
                    )
                    .child(div().text_sm().text_color(t.lana_tenue()).child(addon.line.clone()))
                    .children(field),
            )
    }

    fn choices(&self, cx: &mut Context<Self>) -> Div {
        let catalog = Catalog::built_in();
        let (rented, home): (Vec<_>, Vec<_>) = catalog.profiles.iter().enumerate().partition(|(_, profile)| profile.local_vram_gb.is_none());
        let mut left = div().v_flex().gap_2().child(Self::title(t!("studio.rig.what")));
        for (n, profile) in rented {
            left = left.child(self.profile_row(n, profile, cx));
        }
        let addons: Vec<&'static Addon> = catalog.addons.iter().filter(|addon| addon.goes_with(&self.rig.profile)).collect();
        if !addons.is_empty() {
            left = left.child(div().pt_2().child(Self::title(t!("studio.rig.add"))));
            for (n, addon) in addons.into_iter().enumerate() {
                left = left.child(self.addon_row(n, addon, cx));
            }
        }
        // Apart and last: what can be done without renting, which none of the above is for.
        for (n, profile) in home {
            let gb = profile.local_vram_gb.unwrap_or_default();
            let apart = div().mt_4().pt_3().border_t_1().border_color(cx.t().hebra()).child(quiet(t!("studio.rig.at_home", gb = gb), cx));
            left = left.child(apart).child(self.profile_row(n, profile, cx));
        }
        left.child(Self::known(catalog, cx))
    }

    /// The models that cannot be run here: words and the address of each one, and nothing that rents, sends or spends.
    fn known(catalog: &'static Catalog, cx: &App) -> Div {
        let t = cx.t();
        let head = div()
            .v_flex()
            .gap_2()
            .mt_4()
            .pt_3()
            .border_t_1()
            .border_color(t.hebra())
            .child(Self::title(t!("studio.rig.known")))
            .child(quiet(t!("studio.rig.known_why", day = catalog.known_checked), cx));
        catalog.known.iter().enumerate().fold(head, |all, (n, model)| {
            let address = div()
                .id(("known", n))
                .pulsable(model.link.clone())
                .tab_index(0)
                .cursor_pointer()
                .border_1()
                .border_color(transparent_black())
                .text_xs()
                .text_color(t.lana_media())
                .underline()
                .hover(|address| address.text_color(t.lana()))
                .focus_visible(|address| address.border_color(t.lana()))
                .child(model.link.trim_start_matches("https://").to_string())
                .on_click(move |_, _, cx| cx.open_url(&model.link));
            all.child(
                div()
                    .v_flex()
                    .gap_1()
                    .pt_2()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(model.name.clone()))
                    .child(div().text_sm().text_color(t.lana_media()).child(model.line.clone()))
                    .child(Self::pair(t!("studio.rig.licence"), model.license.clone(), cx))
                    .child(Self::pair(t!("studio.rig.size_price"), model.size_or_price.clone(), cx))
                    .child(address),
            )
        })
    }

    fn pair(label: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .h_flex()
            .items_start()
            .gap_3()
            .text_sm()
            .child(div().flex_none().w(px(110.)).text_color(cx.t().lana_tenue()).child(label.into()))
            .child(div().flex_1().min_w_0().child(value.into()))
    }

    /// The card, with a small menu for another that fits.
    fn card_menu(&self, sum: &Sum<'static>, cx: &mut Context<Self>) -> AnyElement {
        let Some(gpu) = sum.gpu else { return div().child(t!("studio.rig.no_card").into_owned()).into_any_element() };
        let fit = that_fit(Catalog::built_in(), sum.min_vram_gb);
        let disk_gb = sum.disk_gb;
        let (this, chosen) = (cx.entity().downgrade(), self.rig.gpu.clone().filter(|id| *id == gpu.id));
        let button = Button::new("rig-card").ghost().small().label(card_said(gpu)).tooltip(t!("studio.rig.card_tip")).dropdown_caret(true);
        let menu = button.dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
            let picks = |id: Option<String>, label: String| {
                let this = this.clone();
                let item = PopupMenuItem::new(label).checked(id == chosen);
                item.on_click(move |_, _, cx| {
                    let id = id.clone();
                    this.update(cx, |this, cx| this.changes(|rig| rig.gpu = id, cx)).ok();
                })
            };
            let cheapest = menu.scrollable(true).max_h(px(320.)).item(picks(None, t!("studio.rig.cheapest").into_owned()));
            fit.iter().fold(cheapest.separator(), |menu, (gpu, micro)| {
                let label = format!("{}  {}", card_said(gpu), t!("studio.rig.an_hour", price = shown(per_hour(*micro, disk_gb))));
                menu.item(picks(Some(gpu.id.clone()), label))
            })
        });
        div().h_flex().child(menu).into_any_element()
    }

    fn summary(&self, sum: &Sum<'static>, cx: &mut Context<Self>) -> Div {
        let catalog = Catalog::built_in();
        let card = div()
            .v_flex()
            .gap_2()
            .p_3()
            .rounded(px(11.))
            .border_1()
            .border_color(cx.t().hebra())
            .bg(cx.t().realce())
            .child(Self::title(t!("studio.rig.summary")));
        let Some(profile) = catalog.profile(&self.rig.profile) else { return card.child(quiet(t!("rig_engine.no_profile"), cx)) };
        let least = least(catalog, &self.rig);
        let mut card = card;
        for (name, size) in lines(catalog, &self.rig) {
            card = card.child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_3()
                    .text_sm()
                    .child(div().flex_1().min_w_0().child(name))
                    .child(div().flex_none().text_color(cx.t().lana_media()).child(size)),
            );
        }
        card = card
            .child(div().h(px(1.)).bg(cx.t().hebra()))
            .child(Self::pair(t!("studio.rig.disk"), at_least(gb_said(sum.disk_gb), least.disk), cx))
            .child(Self::pair(
                t!("studio.rig.prep"),
                prep_said(sum.prep_minutes, least.minutes),
                cx,
            ))
            .child(Self::pair(t!("studio.rig.memory"), at_least(gb_said(sum.min_vram_gb), least.memory), cx))
            .child(
                div()
                    .h_flex()
                    .gap_3()
                    .text_sm()
                    .child(div().flex_none().w(px(110.)).text_color(cx.t().lana_tenue()).child(t!("studio.rig.card").into_owned()))
                    .child(div().flex_1().min_w_0().child(self.card_menu(sum, cx))),
            )
            .child(Self::pair(t!("studio.rig.licence"), may_be_sold(sum.commercial), cx))
            .children(profile.license_note.clone().map(|note| quiet(note, cx)))
            .child(Self::pair(
                t!("studio.rig.hourly"),
                sum.per_hour_micro.map_or_else(|| t!("studio.rig.not_known").into_owned(), shown),
                cx,
            ))
            .children(sum.per_hour_micro.map(|_| quiet(t!("studio.rig.with_disk"), cx)));
        // What a licence of an add-on asks is said too, when it is not a plain yes.
        for addon in self.rig.addons.iter().filter_map(|id| catalog.addon(id)).filter(|addon| addon.goes_with(&profile.id)) {
            if addon.commercial != Some(Commercial::Yes) {
                card = card.children(addon.license_note.clone().map(|note| quiet(note, cx)));
            }
        }
        for notice in &sum.notices {
            // The repository's is said beside its field.
            if !matches!(notice, Notice::NoProfile | Notice::NoRepo(_)) {
                card = card.child(quiet(notice.said(), cx));
            }
        }
        card.child(self.at_most(sum, cx))
    }

    /// The most this rental may cost, and how long that gives.
    fn at_most(&self, sum: &Sum, cx: &mut Context<Self>) -> Div {
        let written = self.limit.read(cx).value().trim().to_string();
        let limit = typed(&written);
        let gives = match (limit, sum.per_hour_micro) {
            (Some(limit), Some(an_hour)) => Some(quiet(t!("studio.rig.gives", time = gives(limit, an_hour)), cx)),
            _ if limit.is_none() && !written.is_empty() => Some(wrong_line(t!("studio.video.odd_amount"), cx)),
            _ => None,
        };
        div()
            .v_flex()
            .gap_1()
            .child(
                div()
                    .h_flex()
                    .gap_3()
                    .text_sm()
                    .child(div().flex_none().w(px(110.)).text_color(cx.t().lana_tenue()).child(t!("studio.rig.at_most").into_owned()))
                    .child(div().w(px(130.)).child(Input::new(&self.limit).small())),
            )
            .children(gives)
    }
}

impl RigView {
    fn key_form(&self, cx: &mut Context<Self>) -> Div {
        let puts = cx.listener(|this, _: &ClickEvent, window, cx| this.puts_key(window, cx));
        div().v_flex().gap_2().child(quiet(t!("studio.rig.key_why"), cx)).child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .w(px(260.))
                        .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                            this.puts_key(window, cx);
                            cx.stop_propagation();
                        }))
                        .child(Input::new(&self.key).small()),
                )
                .child(Button::new("rig-save-key").small().primary().label(t!("studio.key.save")).on_click(puts))
                .child(Button::new("rig-get-key").small().ghost().label(t!("studio.key.get")).on_click(|_, _, cx| cx.open_url(KEYS_PAGE))),
        )
    }

    /// How the one that may be on goes, with its way out, which is always there.
    fn running(&self, cx: &mut Context<Self>) -> Div {
        let lease = self.lease.as_ref().filter(|lease| lease.is_running());
        let now = ahora();
        let said = match lease {
            // Lup did not have it written down: neither its limit nor the time it has left is known, so neither is said.
            Some(lease) if lease.found => t!("studio.rig.found", name = lease.shown_name()),
            Some(lease) => t!(
                "studio.rig.running",
                card = lease.card_name,
                left = duracion(lease.seconds_left(now).unwrap_or(0)),
                spent = shown(lease.spent_micro(now))
            ),
            None => t!("studio.rig.asking"),
        };
        // One whose name Lup did not give is never deleted from here.
        let off = lease.is_none_or(Lease::is_lups).then(|| {
            let off = Button::new("rig-off").small().primary().label(t!("studio.rig.turn_off"));
            off.on_click(cx.listener(|this, _, _, cx| this.turns_off(cx)))
        });
        let console = lease.is_some_and(|lease| lease.found).then(|| {
            let console = Button::new("rig-console").small().ghost().label(t!("studio.rig.console"));
            console.on_click(|_, _, cx| cx.open_url(CONSOLE_PAGE))
        });
        let doubt = lease.and_then(|lease| match lease.state {
            _ if lease.off => Some(quiet(t!("studio.rig.going_off"), cx)),
            Machine::Asked | Machine::Unknown => Some(quiet(t!("studio.rig.doubt"), cx)),
            Machine::On | Machine::Gone => None,
        });
        div()
            .v_flex()
            .gap_2()
            .child(div().text_sm().child(said.into_owned()))
            .children(doubt)
            .child(div().h_flex().flex_wrap().gap_2().children(off).children(console))
            // Without a key nothing can be asked of RunPod: here is where it is put back.
            .when(self.has_key == Some(false), |body| body.child(self.key_form(cx)))
    }

    /// The phrase to write, and the last button.
    fn confirm(&self, plan: Plan, cx: &mut Context<Self>) -> Div {
        let written = self.phrase.read(cx).value().to_string();
        let right = Typed::from(&written, &plan).is_some();
        let (entered, pressed) = (plan.clone(), plan.clone());
        let rent = Button::new("rig-rent").small().primary().label(t!("studio.rig.rent")).disabled(!right);
        div()
            .v_flex()
            .gap_2()
            .child(quiet(t!("studio.rig.does_nothing"), cx))
            .child(div().text_sm().child(t!("studio.rig.write", phrase = phrase(plan.limit_micro)).into_owned()))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .w(px(300.))
                            .max_w_full()
                            .capture_action(cx.listener(move |this, _: &Enter, _, cx| {
                                this.rents(entered.clone(), cx);
                                cx.stop_propagation();
                            }))
                            .child(Input::new(&self.phrase).small()),
                    )
                    .child(rent.on_click(cx.listener(move |this, _, _, cx| this.rents(pressed.clone(), cx))))
                    .child(Button::new("rig-cancel").small().ghost().label(t!("studio.video.cancel")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.asking = None;
                            cx.notify();
                        },
                    ))),
            )
    }

    /// Step 1's button: a trial of 15 minutes, or how the one that is on goes.
    fn trial(&self, sum: &Sum, limit: Option<u64>, cx: &mut Context<Self>) -> Div {
        let wrong = self.unread.iter().chain(self.wrong.iter()).map(|wrong| wrong_line(wrong.clone(), cx));
        let body = div().v_flex().gap_2().children(wrong);
        if self.busy || self.unread.is_some() || self.lease.as_ref().is_some_and(Lease::is_running) {
            return body.child(self.running(cx));
        }
        let over = self.lease.as_ref().map(|lease| quiet(t!("studio.rig.last", spent = shown(lease.spent_micro(ahora()))), cx));
        let body = body.children(over);
        match self.has_key {
            None => return body,
            Some(false) => return body.child(self.key_form(cx)),
            Some(true) => {}
        }
        let Some(plan) = Plan::trial(sum) else { return body };
        // The phrase was for a price: with another choice it is asked for again.
        if self.asking == Some(plan.limit_micro) {
            return body.child(self.confirm(plan, cx));
        }
        let most = plan.limit_micro;
        let over = limit.is_some_and(|limit| most > limit);
        let button = Button::new("rig-try").small().primary().label(t!("studio.rig.try")).disabled(over);
        body.child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_3()
                .child(button.on_click(cx.listener(move |this, _, window, cx| this.asks(most, window, cx))))
                .child(quiet(t!("studio.rig.trial_most", price = shown_down(most)), cx)),
        )
        .children(over.then(|| quiet(t!("studio.rig.over_limit"), cx)))
        .child(quiet(t!("studio.rig.does_nothing"), cx))
    }
}

impl Render for RigView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let catalog = Catalog::built_in();
        let sum = catalog.sum(&self.rig);
        let chosen = catalog.profile(&self.rig.profile).is_some();
        let limit = typed(&self.limit.read(cx).value());
        let line = chosen.then(|| whole_line(catalog, &self.rig, &sum, limit));
        let choices = self.choices(cx);
        let summary = self.summary(&sum, cx);
        let trial = self.trial(&sum, limit, cx);
        // A machine that is on is seen whatever is chosen.
        let foot = chosen || self.lease.as_ref().is_some_and(Lease::is_running);
        let back = Button::new("rig-back").small().ghost().icon(Icon::new(IconName::ArrowLeft)).label(t!("studio.rig.back"));
        let head = div()
            .h_flex()
            .flex_none()
            .gap_3()
            .px_4()
            .pt_3()
            .child(back.on_click(cx.listener(|_, _, _, cx| cx.emit(RigEvent::Back))))
            .child(Self::title(t!("studio.rig.title")));
        let notice = self.reel.read(cx).notice().map(|notice| quiet(notice, cx));
        // Wide: the list scrolls and the sum stays whole in sight. Narrow: one under the other.
        let wide = self.width >= TWO_COLUMNS;
        let body = if wide {
            let column = |id: &'static str| div().id(id).flex_1().h_full().min_h_0().overflow_y_scroll().py_4();
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .gap_4()
                .px_4()
                .children(notice)
                .child(column("rig-left").min_w(px(300.)).child(choices))
                .child(column("rig-right").min_w(px(280.)).child(summary))
                .into_any_element()
        } else {
            let both = div().v_flex().gap_4().children(notice).child(choices).child(summary);
            div().id("rig-body").flex_1().min_h_0().overflow_y_scroll().p_4().child(both).into_any_element()
        };
        let view = cx.entity();
        let measures = canvas(
            move |bounds, window, cx| {
                if view.read(cx).width != bounds.size.width {
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |view, cx| {
                            view.width = bounds.size.width;
                            cx.notify();
                        })
                    });
                }
            },
            |_, _, _, _| {},
        );
        let foot = foot.then(|| {
            div()
                .v_flex()
                .flex_none()
                .gap_2()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(cx.t().hebra())
                .children(line.map(|line| div().text_sm().font_weight(FontWeight::SEMIBOLD).child(line)))
                .child(trial)
        });
        let measures = measures.absolute().size_full();
        div().id("rig").track_focus(&self.focus).relative().v_flex().size_full().child(measures).child(head).child(body).children(foot)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    // Not all of the file: gpui brings a `test` of its own, which would take the place of Rust's.
    use super::{Catalog, Least, Rig, adds, gigas, gives, least, lines, minutes_said, per_hour, prep_said, that_fit, whole_line};

    fn catalog() -> Catalog {
        let addon = |id: &str, gb: Option<f64>, asks: Option<&str>| {
            json!({"id": id, "name": id, "line": "x", "gb": gb, "min_vram_gb": gb.map(|_| 0), "prep_minutes": gb.map(|_| 3), "license": null,
                "commercial": null, "license_note": null, "for_profiles": ["film"], "asks_for": asks, "source": null})
        };
        serde_json::from_value(json!({
            "checked": "2026-12-29",
            "gpus": [
                {"id": "dear", "name": "Dear", "runpod": "d", "vram_gb": 48, "usd_per_hour": "2.00", "source": null},
                {"id": "cheap", "name": "Cheap", "runpod": "c", "vram_gb": 24, "usd_per_hour": "0.89", "source": null},
                {"id": "unpriced", "name": "Unpriced", "runpod": "u", "vram_gb": 96, "usd_per_hour": null, "source": null}
            ],
            "profiles": [{"id": "film", "name": "Film", "line": "x",
                "weights": [{"name": "w", "repo": "org/w", "gb": 41.5, "license": null, "gated": false, "source": null}],
                "min_vram_gb": 24, "disk_extra_gb": 20, "prep_minutes": 11, "commercial": "yes", "license_note": null, "local_vram_gb": null}],
            "addons": [addon("blocking", Some(0.38), None), addon("mine", None, Some("repo"))],
        }))
        .unwrap()
    }

    fn rig(addons: &[&str], repo: Option<&str>) -> Rig {
        Rig { profile: "film".into(), addons: addons.iter().map(|one| one.to_string()).collect(), repo: repo.map(Into::into), gpu: None }
    }

    #[test]
    fn each_thing_chosen_has_its_line_and_what_is_not_known_is_said() {
        let catalog = catalog();
        let lines = lines(&catalog, &rig(&["blocking", "mine", "gone"], Some("someone/style")));
        let expected = [("Film", "62 GB"), ("blocking", "0.4 GB"), ("someone/style", "not known")];
        assert_eq!(lines, expected.map(|(name, size)| (name.to_string(), size.to_string())));
        assert_eq!(least(&catalog, &rig(&["blocking"], None)), Least::default());
        assert_eq!(least(&catalog, &rig(&["mine"], None)), Least { disk: true, minutes: true, memory: true });
        assert_eq!(adds(catalog.addon("blocking").unwrap()), "+0.4 GB · +3 min");
        assert_eq!(adds(catalog.addon("mine").unwrap()), "size not known · time not known");
    }

    #[test]
    fn the_preparation_is_about_or_at_least_never_both() {
        assert_eq!([prep_said(14, false), prep_said(19, true)], ["about 14 min, once", "at least 19 min, once"]);
    }

    #[test]
    fn the_one_line_says_all_of_it() {
        let catalog = catalog();
        let chosen = rig(&[], None);
        let line = whole_line(&catalog, &chosen, &catalog.sum(&chosen), Some(5_000_000));
        assert_eq!(line, "62 GB · 11 min to prepare, once · Cheap 24 GB · $0.90 an hour · at most $5.00");
        let chosen = rig(&["mine"], None);
        let line = whole_line(&catalog, &chosen, &catalog.sum(&chosen), None);
        assert_eq!(line, "at least 62 GB · at least 11 min to prepare, once · Cheap 24 GB · $0.90 an hour");
    }

    #[test]
    fn sizes_and_times_are_said_short() {
        assert_eq!([0.38, 8.84, 4.0, 71.83, 62.].map(gigas), ["0.4 GB", "8.9 GB", "4 GB", "72 GB", "62 GB"]);
        assert_eq!([0, 14, 60, 65, 400].map(minutes_said), ["0 min", "14 min", "1 h", "1 h 05 min", "6 h 40 min"]);
        // $5 at $0.89 an hour, plus the disk of 62 GB.
        assert_eq!(gives(5_000_000, per_hour(890_000, 62)), "5 h 33 min");
    }

    #[test]
    fn only_the_cards_that_fit_and_have_a_price_are_offered() {
        let catalog = catalog();
        let named = |needed| that_fit(&catalog, needed).iter().map(|(gpu, _)| gpu.id.as_str()).collect::<Vec<_>>();
        assert_eq!(named(24), ["cheap", "dear"]);
        assert_eq!(named(48), ["dear"]);
        assert!(named(96).is_empty());
    }
}
