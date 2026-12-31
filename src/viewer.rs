//! An image seen large, over the whole window, without leaving where one was. The wheel and `+` `-` bring it closer,
//! dragging moves it, the arrows go through the others and `Esc` closes it.

mod zoom;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;

use crate::conversacion::imagen::{self, Full};
use crate::tema::ConTintes as _;
use zoom::{Zoom, step};

actions!(viewer, [Close, Previous, Next, Closer, Farther, Fit, Onward, Backward, Nothing]);

const CONTEXT: &str = "Viewer";
/// What one press of `+`, or one notch of the wheel, brings it closer.
const NOTCH: f32 = 1.25;

pub fn keys() -> Vec<KeyBinding> {
    let here = Some(CONTEXT);
    // The shortcuts that would act on what is behind, where it cannot be seen.
    let behind = [
        "ctrl-enter", "ctrl-e", "ctrl-k", "ctrl-shift-p", "ctrl-p", "ctrl-shift-f", "ctrl-n", "ctrl-shift-n", "ctrl-shift-t",
        "ctrl-w", "ctrl-shift-w", "ctrl-b", "ctrl-shift-b", "ctrl-shift-g", "ctrl-shift-e", "ctrl-tab", "ctrl-shift-tab",
        "ctrl-j", "ctrl-shift-j", "alt-home", "ctrl-alt-left", "ctrl-alt-right", "alt-up", "alt-down", "ctrl-1", "ctrl-2",
        "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
    ];
    let mut keys = vec![
        KeyBinding::new("escape", Close, here),
        // `Tab` goes round its own buttons.
        KeyBinding::new("tab", Onward, here),
        KeyBinding::new("shift-tab", Backward, here),
        KeyBinding::new("left", Previous, here),
        KeyBinding::new("right", Next, here),
        KeyBinding::new("+", Closer, here),
        KeyBinding::new("=", Closer, here),
        KeyBinding::new("-", Farther, here),
        KeyBinding::new("0", Fit, here),
    ];
    keys.extend(behind.map(|key| KeyBinding::new(key, Nothing, here)));
    keys
}

/// Where the real image is read from.
#[derive(Clone)]
pub enum Source {
    /// A file of the person's, or of the project.
    File(PathBuf),
    /// One kiri keeps in its own folder: it has no folder of the person's to be shown in.
    Kept(PathBuf),
    /// An svg drawing as the AI wrote it.
    Drawing(Arc<str>),
    /// One already in memory, as an attachment is.
    Memory(Arc<Image>),
}

/// One of the images that can be gone through.
#[derive(Clone)]
pub struct Shown {
    pub name: SharedString,
    pub from: Source,
    /// The small one already on screen, and what the real one measures: it is stretched while the real one opens.
    pub small: Option<(Arc<Image>, (u32, u32))>,
}

enum Load {
    Opening,
    Ready(Full),
    Failed,
}

pub enum ViewerEvent {
    Close,
    OpenInPane(PathBuf),
}

pub struct Viewer {
    items: Vec<Shown>,
    at: usize,
    /// The one open and the ones beside it, at most.
    loaded: HashMap<usize, Load>,
    zoom: Zoom,
    /// The room the image has, known once it has been placed.
    room: Option<Bounds<Pixels>>,
    /// Where the pointer was at the last step of a drag, and whether it has moved.
    drag: Option<(Point<Pixels>, bool)>,
    focus: FocusHandle,
    /// Who had the keyboard.
    back: Option<FocusHandle>,
    said: Option<SharedString>,
}

impl EventEmitter<ViewerEvent> for Viewer {}

fn pair(point: Point<Pixels>) -> (f32, f32) {
    (point.x.as_f32(), point.y.as_f32())
}

impl Viewer {
    pub fn new(items: Vec<Shown>, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let back = window.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut viewer = Self {
            at: at.min(items.len().saturating_sub(1)),
            items,
            loaded: HashMap::new(),
            zoom: Zoom::default(),
            room: None,
            drag: None,
            focus,
            back,
            said: None,
        };
        viewer.load(cx);
        viewer
    }

    /// Gives the keyboard back and lets go of what was read.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (_, load) in self.loaded.drain() {
            if let Load::Ready(full) = load {
                full.image.remove_asset(cx);
            }
        }
        if let Some(back) = self.back.take() {
            back.focus(window, cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let near = |ix: usize| ix.abs_diff(self.at) <= 1;
        let gone: Vec<usize> = self.loaded.keys().copied().filter(|ix| !near(*ix)).collect();
        for ix in gone {
            if let Some(Load::Ready(full)) = self.loaded.remove(&ix) {
                full.image.remove_asset(cx);
            }
        }
        for ix in [Some(self.at), step(self.at, self.items.len(), 1), step(self.at, self.items.len(), -1)] {
            let Some(ix) = ix.filter(|ix| !self.loaded.contains_key(ix)) else { continue };
            let Some(from) = self.items.get(ix).map(|item| item.from.clone()) else { continue };
            self.loaded.insert(ix, Load::Opening);
            let opens = cx.background_spawn(async move { imagen::full(&from) });
            cx.spawn(async move |this, cx| {
                let full = opens.await;
                this.update(cx, |this, cx| {
                    // Gone past it while it was opening.
                    if let Some(load @ Load::Opening) = this.loaded.get_mut(&ix) {
                        *load = full.map_or(Load::Failed, Load::Ready);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn go(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(at) = step(self.at, self.items.len(), by) else { return };
        // A very large one is not kept decoded once it is out of sight.
        if let Some(full) = self.full().filter(|full| full.is_large()) {
            full.image.clone().remove_asset(cx);
        }
        (self.at, self.zoom, self.drag, self.said) = (at, Zoom::default(), None, None);
        self.load(cx);
        cx.notify();
    }

    fn full(&self) -> Option<&Full> {
        match self.loaded.get(&self.at) {
            Some(Load::Ready(full)) => Some(full),
            _ => None,
        }
    }

    /// What the real one measures.
    fn measures(&self) -> Option<(f32, f32)> {
        let small = || self.items.get(self.at)?.small.as_ref().map(|(_, measures)| *measures);
        let (wide, tall) = self.full().map(|full| full.measures).or_else(small)?;
        Some((wide as f32, tall as f32))
    }

    fn room_size(&self) -> (f32, f32) {
        self.room.map_or((1., 1.), |room| (room.size.width.as_f32(), room.size.height.as_f32()))
    }

    /// From the centre of the room.
    fn from_centre(&self, at: Point<Pixels>) -> (f32, f32) {
        self.room.map_or((0., 0.), |room| pair(at - room.center()))
    }

    fn zoom_by(&mut self, factor: f32, pointer: (f32, f32), cx: &mut Context<Self>) {
        let Some(image) = self.measures() else { return };
        self.zoom = self.zoom.at(factor, pointer, image, self.room_size());
        cx.notify();
    }

    fn on_image(&self, at: Point<Pixels>) -> bool {
        let (Some(image), Some(room)) = (self.measures(), self.room) else { return false };
        let (left, top, wide, tall) = self.zoom.place(image, self.room_size());
        let (x, y) = pair(at - room.origin);
        (left..=left + wide).contains(&x) && (top..=top + tall).contains(&y)
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.on_image(event.position) {
            return self.press_veil(event, cx);
        }
        if event.click_count == 2 {
            if let Some(image) = self.measures() {
                self.zoom = self.zoom.flipped(self.from_centre(event.position), image, self.room_size());
            }
            self.drag = None;
        } else {
            self.drag = Some((event.position, false));
        }
        cx.notify();
    }

    /// The second press of a double click on the small one lands here, on the veil: it does not close it.
    fn press_veil(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 1 {
            cx.emit(ViewerEvent::Close);
        }
    }

    fn go_round(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Past everything behind, until it is one of its own again.
        for _ in 0..400 {
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if self.focus.contains_focused(window, cx) && !self.focus.is_focused(window) {
                return;
            }
        }
        self.focus.focus(window, cx);
    }

    fn moves(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let Some((last, _)) = self.drag else { return };
        let Some(image) = self.measures() else { return };
        self.zoom = self.zoom.dragged(pair(event.position - last), image, self.room_size());
        self.drag = Some((event.position, true));
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let turned = event.delta.pixel_delta(px(20.)).y.as_f32();
        if turned != 0. {
            self.zoom_by(if turned > 0. { NOTCH } else { 1. / NOTCH }, self.from_centre(event.position), cx);
        }
    }

    /// The image itself, or what says why it is not there.
    fn picture(&self, cx: &App) -> Vec<AnyElement> {
        let Some(image) = self.measures() else {
            let opening = matches!(self.loaded.get(&self.at), Some(Load::Opening));
            let text = if opening { t!("viewer.opening") } else { t!("viewer.cannot") };
            let note = div().size_full().flex().items_center().justify_center().text_color(cx.t().on_veil_faint());
            return vec![note.child(text).into_any_element()];
        };
        let (left, top, wide, tall) = self.zoom.place(image, self.room_size());
        let drawn = |source: Arc<Image>| {
            img(source).absolute().left(px(left)).top(px(top)).w(px(wide)).h(px(tall)).into_any_element()
        };
        let small = self.items.get(self.at).and_then(|item| item.small.as_ref());
        let mut both: Vec<AnyElement> = small.map(|(small, _)| drawn(small.clone())).into_iter().collect();
        if let Some(full) = self.full() {
            // Over the small one, which shows until this one is decoded.
            both.push(drawn(full.image.clone()));
        }
        both
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        // Nobody can drive that window of Windows in the tests, and it would come out on the person's screen.
        let Some(item) = self.items.get(self.at).filter(|_| !cfg!(feature = "manejo")) else { return };
        let Some(full) = self.full() else { return };
        let (from, image) = (item.from.clone(), full.image.clone());
        let name = imagen::name_to_save(&item.name, image.format);
        let folder = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads");
        let asks = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asks.await else { return };
            let saves = cx.background_spawn(async move {
                match from {
                    Source::File(path) | Source::Kept(path) => std::fs::copy(path, to).map(drop),
                    Source::Drawing(text) => std::fs::write(to, text.as_bytes()),
                    Source::Memory(image) => std::fs::write(to, image.bytes()),
                }
            });
            let failed = saves.await.is_err();
            this.update(cx, |this, cx| {
                this.said = Some(if failed { t!("viewer.not_saved") } else { t!("viewer.saved") }.into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(full) = self.full() else { return };
        // In the tests it goes to a file: the clipboard belongs to whoever is using the computer.
        if cfg!(feature = "manejo") {
            let noted = format!("image {} × {}", full.measures.0, full.measures.1);
            std::fs::write(crate::guardado::sitio().join("copiado.txt"), noted).ok();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_image(&full.image));
        }
        self.said = Some(t!("viewer.copied").into());
        cx.notify();
    }

    fn words(&self, cx: &mut Context<Self>) -> Div {
        let item = self.items.get(self.at);
        let t = cx.t();
        let ready = self.full().is_some();
        let file = item.and_then(|item| match &item.from {
            Source::File(path) => Some(path.clone()),
            _ => None,
        });
        let measures = self.measures().map(|(wide, tall)| format!("{} × {}", wide as u32, tall as u32));
        let count = (self.items.len() > 1).then(|| t!("viewer.count", at = self.at + 1, many = self.items.len()));
        let about = div()
            .h_flex()
            .min_w_0()
            .gap_3()
            .text_sm()
            .text_color(t.on_veil_faint())
            .children(item.map(|item| div().min_w_0().truncate().text_color(t.on_veil()).child(item.name.clone())))
            .children(measures.map(|measures| div().flex_none().child(measures)))
            .children(count.map(|count| div().flex_none().child(count)))
            .children(self.said.clone().map(|said| div().flex_none().text_color(t.on_veil()).child(said)));
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .justify_center()
            .gap_1()
            .when(ready, |row| {
                row.child(word("viewer-copy", t!("viewer.copy"), cx).on_click(cx.listener(|this, _, _, cx| this.copy(cx))))
                    .child(word("viewer-save", t!("viewer.save"), cx).on_click(cx.listener(|this, _, _, cx| this.save(cx))))
            })
            .when_some(file, |row, path| {
                let shown = path.clone();
                row.child(word("viewer-folder", t!("viewer.folder"), cx).on_click(move |_, _, cx| {
                    if !cfg!(feature = "manejo") {
                        cx.reveal_path(&shown);
                    }
                }))
                .child(word("viewer-pane", t!("viewer.pane"), cx).on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(ViewerEvent::OpenInPane(path.clone()));
                })))
            });
        div().v_flex().flex_none().items_center().gap_2().px_4().py_3().child(about).child(buttons)
    }

    /// An arrow at one side, if there is something that way.
    fn arrow(&self, by: isize, cx: &mut Context<Self>) -> Option<Div> {
        step(self.at, self.items.len(), by)?;
        let (id, icon, name) = match by {
            -1 => ("viewer-previous", IconName::ChevronLeft, t!("viewer.previous")),
            _ => ("viewer-next", IconName::ChevronRight, t!("viewer.next")),
        };
        let button = mark(id, icon, name, cx).on_click(cx.listener(move |this, _, _, cx| this.go(by, cx)));
        let side = div().absolute().top_0().bottom_0().flex().items_center();
        let side = if by < 0 { side.left_2() } else { side.right_2() };
        Some(side.child(button))
    }
}

/// What can be opened large: a pointer, a light on passing over it, and `Enter` or the space bar with the keyboard.
pub fn openable(id: impl Into<ElementId>, name: &str, cx: &App) -> Stateful<Div> {
    let t = cx.t();
    div()
        .id(id)
        .flex_none()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(SharedString::from(t!("viewer.open", name = name)))
        .cursor_pointer()
        .rounded(px(6.))
        .border_1()
        .border_color(t.line())
        .hover(move |style| style.border_color(t.ink_soft()).opacity(0.88))
        .focus_visible(move |style| style.border_color(t.accent()))
}

/// A button on the veil: light in both themes.
fn pressable(id: &'static str, name: SharedString, cx: &App) -> Stateful<Div> {
    let t = cx.t();
    div()
        .id(id)
        .tab_index(0)
        .role(Role::Button)
        .aria_label(name)
        .cursor_pointer()
        .rounded(px(7.))
        .border_1()
        .border_color(transparent_black())
        .text_color(t.on_veil())
        .hover(move |style| style.bg(t.on_veil().opacity(0.14)))
        .focus_visible(move |style| style.border_color(t.on_veil()))
        // A press here is not a press on the veil.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn word(id: &'static str, text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let text = text.into();
    pressable(id, text.clone(), cx).px_2p5().py_1().text_sm().child(text)
}

fn mark(id: &'static str, icon: IconName, name: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let button = pressable(id, name.into(), cx).bg(black().opacity(0.5));
    button.size(px(34.)).flex().items_center().justify_center().child(Icon::new(icon).small())
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let measure = move |room: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                if this.room != Some(room) {
                    this.room = Some(room);
                    if let Some(image) = this.measures() {
                        this.zoom = this.zoom.held(image, this.room_size());
                    }
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
            })
            .ok();
        };
        let size = window.viewport_size();
        let close = mark("viewer-close", IconName::X, t!("viewer.close"), cx);
        let picture = div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .child(canvas(measure, |_, _, _, _| {}).absolute().size_full())
            .children(self.picture(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_move(cx.listener(Self::moves))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.drag = None))
            .on_scroll(cx.listener(Self::wheel))
            .children(self.arrow(-1, cx))
            .children(self.arrow(1, cx));
        let veil = div()
            .id("viewer")
            .w(size.width)
            .h(size.height)
            .v_flex()
            .occlude()
            .bg(cx.t().veil())
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(ViewerEvent::Close)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.go(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.go(1, cx)))
            .on_action(cx.listener(|this, _: &Closer, _, cx| this.zoom_by(NOTCH, (0., 0.), cx)))
            .on_action(cx.listener(|this, _: &Farther, _, cx| this.zoom_by(1. / NOTCH, (0., 0.), cx)))
            .on_action(cx.listener(|this, _: &Fit, _, cx| {
                this.zoom = Zoom::default();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Onward, window, cx| this.go_round(false, window, cx)))
            .on_action(cx.listener(|this, _: &Backward, window, cx| this.go_round(true, window, cx)))
            .on_action(|_: &Nothing, _, _| {})
            // Nothing typed here reaches what is behind.
            .on_key_down(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.press_veil(event, cx)))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            // Under the title bar, where the window's own buttons are.
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .justify_end()
                    .pt(px(42.))
                    .px_3()
                    .child(close.on_click(cx.listener(|_, _, _, cx| cx.emit(ViewerEvent::Close)))),
            )
            .child(picture)
            .child(self.words(cx).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        let veil = if cx.reduce_motion() {
            veil.into_any_element()
        } else {
            let fades = Animation::new(Duration::from_millis(120));
            veil.with_animation("viewer-in", fades, |veil, delta| veil.opacity(delta)).into_any_element()
        };
        anchored().position(point(px(0.), px(0.))).child(veil)
    }
}
