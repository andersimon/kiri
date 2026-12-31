//! The entrance of the start screen: everything on it fades in at once, the first time and each time one comes back.

use std::time::Instant;

use super::{SETTLE, frena};

#[derive(Debug, Default, Clone, Copy)]
pub struct Entrance(Option<Instant>);

impl Entrance {
    /// Starts over. With less motion, everything is simply there.
    pub fn begin(&mut self, still: bool) {
        self.0 = (!still).then(Instant::now);
    }

    /// Whether frames are still needed.
    pub fn entering(&self) -> bool {
        self.0.is_some_and(|since| since.elapsed() < SETTLE)
    }

    /// How much of the screen is seen, from 0 to 1.
    pub fn entered(&self) -> f32 {
        self.0.map_or(1., |since| frena(since.elapsed().as_secs_f32() / SETTLE.as_secs_f32()))
    }
}

#[cfg(test)]
mod tests {
    use super::Entrance;

    #[test]
    fn it_starts_unseen_and_with_less_motion_it_is_simply_there() {
        let mut entrance = Entrance::default();
        assert_eq!((entrance.entered(), entrance.entering()), (1., false));
        entrance.begin(false);
        assert!(entrance.entered() < 0.5 && entrance.entering());
        entrance.begin(true);
        assert_eq!((entrance.entered(), entrance.entering()), (1., false));
    }
}
