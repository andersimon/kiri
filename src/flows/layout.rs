//! How many cards go in each row of the diagram and how wide each one is, given the room. Only sums, no drawing.

/// What the thread between two cards takes.
pub const THREAD: f32 = 28.;
/// And the one that leaves the last card, up to its mark.
pub const TAIL: f32 = 30.;
/// The narrowest and widest a card gets, with the usual font size.
const NARROWEST: f32 = 144.;
const WIDEST: f32 = 200.;

/// The start screen's column, its padding on each side and how far the diagram may reach out of it.
const COLUMN: f32 = 680.;
const SIDE: f32 = 24.;
const AT_MOST: f32 = 1200.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub per_row: usize,
    pub card: f32,
}

impl Layout {
    /// What the cards of a full row take. The last hand hangs outside, to their right.
    pub fn width(&self) -> f32 {
        self.per_row as f32 * self.card + (self.per_row - 1) as f32 * THREAD
    }

    /// Where the middle of the card in that column is.
    pub fn center(&self, column: usize) -> f32 {
        column as f32 * (self.card + THREAD) + self.card / 2.
    }
}

/// `spare` is the free room outside `width` on each side, and `scale` how much bigger than usual the font is. The cards
/// go centred, and the last hand needs `TAIL` to their right: what `spare` does not give is kept free on both sides.
pub fn layout(steps: usize, width: f32, spare: f32, scale: f32) -> Layout {
    let steps = steps.max(1);
    let width = width - 2. * (TAIL - spare).max(0.);
    let fit = (((width + THREAD) / (NARROWEST * scale + THREAD)).floor() as usize).max(1);
    // With several rows they are shared evenly: three and two beats four and one.
    let per_row = steps.div_ceil(steps.div_ceil(fit));
    let free = (width - (per_row - 1) as f32 * THREAD) / per_row as f32;
    Layout { per_row, card: free.min(WIDEST * scale).max(0.) }
}

/// Whether a card is wide enough for the little arrow beside its model. Without it, "Sonnet 5.6 High" stays on one
/// line in the narrowest cards; the whole card is the button anyway.
pub fn fits_arrow(card: f32, scale: f32) -> bool {
    card >= 164. * scale
}

/// How many task cards go in each row, from the top. There are seven, so the rows are not all alike: with room for four,
/// the three about code are on top and the other four below.
pub fn task_rows(width: f32, scale: f32) -> Vec<usize> {
    // Whether that many cards, each at least this wide, go side by side.
    let fit = |cards: f32, card: f32| width + 8. >= cards * (card * scale + 8.);
    if fit(4., 144.) {
        vec![3, 4]
    } else if fit(3., 168.) {
        vec![3, 2, 2]
    } else if fit(2., 168.) {
        vec![2, 2, 2, 1]
    } else {
        vec![1; 7]
    }
}

/// With a space this wide: how wide the diagram can be, and how far it reaches out of the column on each side.
pub fn diagram_width(space: f32) -> (f32, f32) {
    let column = (space.min(COLUMN) - 2. * SIDE).max(0.);
    let width = (space - 2. * SIDE).min(AT_MOST).max(column);
    (width, (width - column) / 2.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flows::Task;

    /// Where each card lands: its row, where it starts and where it ends.
    fn places(steps: usize, laid: Layout) -> Vec<(usize, f32, f32)> {
        (0..steps)
            .map(|n| {
                let start = laid.center(n % laid.per_row) - laid.card / 2.;
                (n / laid.per_row, start, start + laid.card)
            })
            .collect()
    }

    #[test]
    fn every_step_in_one_row_when_wide_and_even_rows_when_narrow() {
        let wide = |steps, scale| layout(steps, AT_MOST, 65., scale).per_row;
        for steps in 4..=7 {
            assert_eq!(wide(steps, 1.), steps, "all in one row");
        }
        let narrow = |steps, width| layout(steps, width, SIDE, 1.).per_row;
        assert_eq!(narrow(5, 632.), 3);
        // Seven that do not fit in a line go four and three.
        assert_eq!(narrow(7, 1000.), 4);
        assert_eq!(narrow(5, 380.), 2);
        assert_eq!(narrow(5, 300.), 1);
        // With big letters fewer fit.
        assert!(wide(7, 1.4) < 7);
    }

    #[test]
    fn cards_are_centred_never_overlap_and_the_last_hand_always_fits() {
        for steps in 1..=8 {
            for width in (200..=1200).step_by(7) {
                // The least there can be around it is the column's padding.
                for (spare, scale) in [(SIDE, 0.8), (SIDE, 1.), (SIDE, 1.4), (TAIL, 1.), (284., 1.)] {
                    let width = width as f32;
                    let laid = layout(steps, width, spare, scale);
                    // The block is centred in the width: this is where it starts.
                    let left = (width - laid.width()) / 2.;
                    assert!(left >= -0.01, "{steps} in {width}: {laid:?}");
                    assert!(left + laid.width() + TAIL <= width + spare + 0.01, "{steps} in {width}: {laid:?}");
                    let places = places(steps, laid);
                    for (n, (row, start, end)) in places.iter().enumerate() {
                        assert!(*start >= 0. && *end <= laid.width() + 0.01);
                        if let Some((above, from, to)) = n.checked_sub(1).map(|n| places[n]) {
                            assert!(*row > above || *start >= to + THREAD - 0.01, "{from} {to} {start}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn with_room_around_it_nothing_is_kept_free_for_the_hand() {
        assert_eq!(layout(6, AT_MOST, 65., 1.).width(), AT_MOST);
        assert_eq!(layout(5, 632., SIDE, 1.).width(), 632. - 2. * (TAIL - SIDE));
        // Few steps do not blow up: the cards stop growing.
        assert_eq!(layout(4, AT_MOST, 65., 1.).card, WIDEST);
    }

    #[test]
    fn seven_in_a_row_leave_no_room_for_the_arrow_but_six_do() {
        assert!(!fits_arrow(layout(7, AT_MOST, 65., 1.).card, 1.));
        assert!(fits_arrow(layout(6, AT_MOST, 65., 1.).card, 1.));
    }

    #[test]
    fn every_task_card_has_a_place_in_the_rows() {
        for scale in [0.8, 1., 1.4] {
            for width in (100..=1200).step_by(3) {
                let rows = task_rows(width as f32, scale);
                assert_eq!(rows.iter().sum::<usize>(), Task::ALL.len(), "{width} at {scale}: {rows:?}");
            }
        }
    }

    #[test]
    fn task_cards_go_three_and_four_if_four_fit() {
        assert_eq!(task_rows(632., 1.), [3, 4]);
        assert_eq!(task_rows(560., 1.), [3, 2, 2]);
        assert_eq!(task_rows(420., 1.), [2, 2, 2, 1]);
        assert_eq!(task_rows(300., 1.), [1; 7]);
        assert_eq!(task_rows(632., 1.4), [2, 2, 2, 1]);
    }

    #[test]
    fn the_diagram_only_leaves_the_column_if_there_is_room() {
        assert_eq!(diagram_width(1330.), (1200., 284.));
        assert_eq!(diagram_width(800.), (752., 60.));
        assert_eq!(diagram_width(500.), (452., 0.));
    }
}
