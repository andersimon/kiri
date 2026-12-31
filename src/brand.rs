//! The name and the mark of kiri. The name is a drawing in the ink of the theme. The mark is `mark.png` or `icon.png`, in
//! its own colors, as they were at compile time (`build.rs`); with neither, a `mark.svg` in the ink of the theme, or the
//! name. The files are in `assets/brand/`, and `make.mjs` there says how to change them.

use std::sync::{Arc, LazyLock};

use gpui_kit::*;

use crate::picture::{self, Picture};
use crate::tema::ConTintes as _;

/// Where kiri's code and releases are. The owner fills in the user name of their GitHub before publishing.
pub const REPOSITORY: &str = "https://github.com/andersimon/kiri";

/// What the mark is: the build writes which.
#[allow(dead_code)]
enum Mark {
    Picture(&'static [u8]),
    Drawing(&'static str),
}

const MARK: Mark = include!(concat!(env!("OUT_DIR"), "/mark.rs"));
const WORDMARK: &str = include_str!("../assets/brand/wordmark.svg");

/// How high the mark is in the title bar. A picture brings no square around it, and at the size of the drawing it looks
/// small.
pub const MARK_IN_BAR: f32 = match MARK {
    Mark::Picture(_) => 28.,
    Mark::Drawing(_) => 24.,
};

/// How wide the name is for one of height.
static WIDE: LazyLock<f32> = LazyLock::new(|| proportion(WORDMARK).unwrap_or(1.));

/// From its `viewBox`: "0 0 128 64" is 2.
fn proportion(drawing: &str) -> Option<f32> {
    let (_, from) = drawing.split_once("viewBox=\"")?;
    let sides: Vec<f32> = from.split_once('"')?.0.split_whitespace().filter_map(|side| side.parse().ok()).collect();
    match sides[..] {
        [_, _, wide, high] if wide > 0. && high > 0. => Some(wide / high),
        _ => None,
    }
}

/// The small mark, in a square of that side.
pub fn mark(side: f32, cx: &App) -> AnyElement {
    match MARK {
        Mark::Picture(png) => picture::picture(Picture::Whole(png), px(side)).into_any_element(),
        Mark::Drawing(drawing) => {
            let wide = proportion(drawing).unwrap_or(1.);
            painted(drawing, wide, side / wide.max(1.), cx).into_any_element()
        }
    }
}

/// The PNG the mark is, when it is one.
pub fn picture() -> Option<&'static [u8]> {
    match MARK {
        Mark::Picture(png) => Some(png),
        Mark::Drawing(_) => None,
    }
}

/// The name, in the ink of the theme.
pub fn wordmark(high: f32, cx: &App) -> Img {
    painted(WORDMARK, *WIDE, high, cx)
}

fn painted(drawing: &str, wide: f32, high: f32, cx: &App) -> Img {
    // Drawn at twice its size, to be shrunk when painted: the edges come out finer.
    let size = format!("<svg width=\"{}\" height=\"{}\" ", high * wide * 2., high * 2.);
    let drawing = drawing.replacen("<svg ", &size, 1).replace("currentColor", &format!("#{:06X}", cx.t().ink));
    img(Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.into_bytes()))).w(px(high * wide)).h(px(high)).flex_none()
}

#[cfg(test)]
mod tests {
    use super::{MARK, Mark, WORDMARK, proportion};

    /// Whoever changes the drawings: without this they would not take the color of the theme, or would come out stretched.
    #[test]
    fn the_drawings_take_the_ink_of_the_theme_and_say_their_size() {
        let mark = match MARK {
            Mark::Drawing(drawing) => Some(drawing),
            Mark::Picture(_) => None,
        };
        for drawing in mark.into_iter().chain([WORDMARK]) {
            assert!(drawing.contains("currentColor") && drawing.contains("<svg "));
            assert!(proportion(drawing).is_some());
        }
    }

    /// A mark that is a picture has to be one that can be read, and square.
    #[test]
    fn a_mark_that_is_a_picture_is_a_square_png() {
        let Mark::Picture(png) = MARK else { return };
        let picture = image::load_from_memory_with_format(png, image::ImageFormat::Png).expect("a PNG");
        assert_eq!(picture.width(), picture.height());
    }
}
