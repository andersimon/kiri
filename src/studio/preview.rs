//! A shot's picture, that is looked through by moving the mouse over it. Lup has no video player inside: to see the clip moving
//! and hear it, it opens in the one the person has.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::StyledExt as _;
use gpui_kit::*;

use super::reel::Reel;
use crate::tema::ConTintes as _;

pub struct Preview {
    reel: Entity<Reel>,
    frames: Vec<String>,
    /// The one that is seen. With the mouse out, the first.
    at: usize,
    place: Rc<Cell<Bounds<Pixels>>>,
    _looks: Subscription,
}

/// Which of so many frames is under the mouse, from the left side to the right.
fn under(x: Pixels, place: Bounds<Pixels>, frames: usize) -> usize {
    if frames == 0 || place.size.width <= px(0.) {
        return 0;
    }
    let part = ((x - place.left()) / place.size.width).clamp(0., 1.);
    ((part * frames as f32) as usize).min(frames - 1)
}

impl Preview {
    pub fn new(reel: Entity<Reel>, cx: &mut Context<Self>) -> Self {
        let looks = cx.observe(&reel, |_, _, cx| cx.notify());
        Self { reel, frames: vec![], at: 0, place: Rc::default(), _looks: looks }
    }

    pub fn shows(&mut self, frames: &[String]) {
        if self.frames != frames {
            (self.frames, self.at) = (frames.to_vec(), 0);
        }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // All of them are opened, so that none is missing when the mouse gets there.
        let pictures: Vec<_> = self.reel.update(cx, |reel, cx| self.frames.iter().map(|path| reel.picture(path, cx)).collect());
        let shown = pictures.get(self.at).cloned().flatten().or_else(|| pictures.iter().flatten().next().cloned());
        let t = cx.t();
        let (measures, many) = (self.place.clone(), self.frames.len());
        let along = if many > 1 { (self.at as f32 + 1.) / many as f32 } else { 0. };
        div()
            .id("preview")
            .relative()
            .v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(8.))
            .bg(t.hondo())
            .child(canvas(move |place, _, _| measures.set(place), |_, _, _, _| {}).absolute().inset_0())
            .children(shown.map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain)))
            .children((self.at > 0).then(|| div().absolute().left_0().bottom_0().h(px(2.)).w(relative(along)).bg(t.lana_media())))
            .on_mouse_move(cx.listener(|this, mouse: &MouseMoveEvent, _, cx| {
                let at = under(mouse.position.x, this.place.get(), this.frames.len());
                if at != this.at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over && this.at != 0 {
                    this.at = 0;
                    cx.notify();
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::under;

    #[test]
    fn the_mouse_goes_through_the_frames_from_side_to_side() {
        let place = Bounds { origin: point(px(100.), px(0.)), size: size(px(120.), px(60.)) };
        let at = [0., 100., 109., 110., 160., 219., 220., 900.].map(|x| under(px(x), place, 12));
        assert_eq!(at, [0, 0, 0, 1, 6, 11, 11, 11]);
        assert_eq!((under(px(5.), Bounds::default(), 12), under(px(150.), place, 0)), (0, 0));
    }
}
