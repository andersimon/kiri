//! How many cards go in each row of the diagram and how wide each one is, given the room. Only sums, no drawing.

/// What the thread between two cards takes.
pub const THREAD: f32 = 34.;
/// And the one that leaves the last card, up to its mark.
pub const TAIL: f32 = 30.;
/// The narrowest and widest a card gets, with the usual font size.
const NARROWEST: f32 = 158.;
const WIDEST: f32 = 236.;

/// The start screen's column, its padding on each side and how far the diagram may reach out of it.
const COLUMN: f32 = 680.;
const SIDE: f32 = 24.;
const AT_MOST: f32 = 1040.;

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

/// In how many columns the six tasks go.
pub fn task_columns(width: f32, scale: f32) -> usize {
    const TASK: f32 = 168.;
    match ((width + 8.) / (TASK * scale + 8.)) as usize {
        3.. => 3,
        2 => 2,
        _ => 1,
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
    fn one_row_when_wide_and_several_when_narrow() {
        let wide = |steps, scale| layout(steps, 1040., 145., scale).per_row;
        assert_eq!(wide(5, 1.), 5);
        assert_eq!(wide(4, 1.), 4);
        // Six and seven do not fit in a line even at the widest: even rows.
        assert_eq!(wide(6, 1.), 3);
        assert_eq!(wide(7, 1.), 4);
        let narrow = |width| layout(5, width, SIDE, 1.).per_row;
        assert_eq!(narrow(632.), 3);
        assert_eq!(narrow(380.), 2);
        assert_eq!(narrow(300.), 1);
        // With big letters fewer fit.
        assert!(wide(5, 1.4) < 5);
    }

    #[test]
    fn cards_are_centred_never_overlap_and_the_last_hand_always_fits() {
        for steps in 1..=8 {
            for width in (200..=1100).step_by(7) {
                // The least there can be around it is the column's padding.
                for (spare, scale) in [(SIDE, 0.8), (SIDE, 1.), (SIDE, 1.4), (TAIL, 1.), (145., 1.)] {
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
        assert_eq!(layout(5, 1040., 145., 1.).width(), 1040.);
        assert_eq!(layout(5, 632., SIDE, 1.).width(), 632. - 2. * (TAIL - SIDE));
    }

    #[test]
    fn tasks_go_three_to_a_row_if_they_fit() {
        assert_eq!(task_columns(632., 1.), 3);
        assert_eq!(task_columns(420., 1.), 2);
        assert_eq!(task_columns(300., 1.), 1);
        assert_eq!(task_columns(632., 1.4), 2);
    }

    #[test]
    fn the_diagram_only_leaves_the_column_if_there_is_room() {
        assert_eq!(diagram_width(1330.), (1040., 204.));
        assert_eq!(diagram_width(800.), (752., 60.));
        assert_eq!(diagram_width(500.), (452., 0.));
    }
}
