//! The name and the mark of kiri. For now the name is plain letters and the mark a square with its first one: a place kept
//! for a mark of its own. The files are in `assets/brand/`, and `make.mjs` there says how to change them.

use std::sync::{Arc, LazyLock};

use gpui_kit::*;

use crate::tema::ConTintes as _;

/// Where kiri's code and releases are. The owner fills in the user name of their GitHub before publishing.
pub const REPOSITORY: &str = "https://github.com/[TU_USUARIO_GITHUB]/kiri";

const MARK: &str = include_str!("../assets/brand/mark.svg");
const WORDMARK: &str = include_str!("../assets/brand/wordmark.svg");

/// How wide each drawing is for one of height.
static WIDE: LazyLock<[f32; 2]> = LazyLock::new(|| [MARK, WORDMARK].map(|drawing| proportion(drawing).unwrap_or(1.)));

/// From its `viewBox`: "0 0 128 64" is 2.
fn proportion(drawing: &str) -> Option<f32> {
    let (_, from) = drawing.split_once("viewBox=\"")?;
    let sides: Vec<f32> = from.split_once('"')?.0.split_whitespace().filter_map(|side| side.parse().ok()).collect();
    match sides[..] {
        [_, _, wide, high] if wide > 0. && high > 0. => Some(wide / high),
        _ => None,
    }
}

/// The small mark, in the ink of the theme.
pub fn mark(side: f32, cx: &App) -> Img {
    painted(MARK, WIDE[0], side, cx)
}

/// The name, in the ink of the theme.
pub fn wordmark(high: f32, cx: &App) -> Img {
    painted(WORDMARK, WIDE[1], high, cx)
}

fn painted(drawing: &str, wide: f32, high: f32, cx: &App) -> Img {
    // Drawn at twice its size, to be shrunk when painted: the edges come out finer.
    let size = format!("<svg width=\"{}\" height=\"{}\" ", high * wide * 2., high * 2.);
    let drawing = drawing.replacen("<svg ", &size, 1).replace("currentColor", &format!("#{:06X}", cx.t().ink));
    img(Arc::new(Image::from_bytes(ImageFormat::Svg, drawing.into_bytes()))).w(px(high * wide)).h(px(high)).flex_none()
}

#[cfg(test)]
mod tests {
    use super::{MARK, WORDMARK, proportion};

    /// Whoever changes the drawings: without this they would not take the color of the theme, or would come out stretched.
    #[test]
    fn the_drawings_take_the_ink_of_the_theme_and_say_their_size() {
        for drawing in [MARK, WORDMARK] {
            assert!(drawing.contains("currentColor") && drawing.contains("<svg "));
            assert!(proportion(drawing).is_some());
        }
        assert_eq!(proportion(MARK), Some(1.));
    }
}
