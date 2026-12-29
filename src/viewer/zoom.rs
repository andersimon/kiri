//! The sums of the image viewer: how big the image is drawn and where, and which one comes next.
//! Sizes and places are in pixels. A place is measured from the centre of the room the image has.

/// As far as it can be brought closer.
const MOST: f32 = 16.;

/// Where the image is: `scale` of its real size, and how far its centre is from the centre of the room.
/// With no scale of its own it is fitted, and follows the window.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Zoom {
    pub scale: Option<f32>,
    pub pan: (f32, f32),
}

/// What makes it fit the room. Never more than its real size.
pub fn fit(image: (f32, f32), room: (f32, f32)) -> f32 {
    let scale = (room.0 / image.0).min(room.1 / image.1).min(1.);
    if scale.is_finite() && scale > 0. { scale } else { 1. }
}

impl Zoom {
    pub fn scale(self, image: (f32, f32), room: (f32, f32)) -> f32 {
        self.scale.unwrap_or_else(|| fit(image, room))
    }

    /// Times `factor`, keeping still what is under `pointer`. Back at the fitted size it is fitted again.
    pub fn at(self, factor: f32, pointer: (f32, f32), image: (f32, f32), room: (f32, f32)) -> Self {
        let before = self.scale(image, room);
        self.to(before * factor, pointer, image, room)
    }

    pub fn to(self, scale: f32, pointer: (f32, f32), image: (f32, f32), room: (f32, f32)) -> Self {
        let (before, fitted) = (self.scale(image, room), fit(image, room));
        let scale = scale.clamp(fitted, MOST.max(fitted));
        if scale <= fitted {
            return Self::default();
        }
        let ratio = scale / before;
        let pan = |pointer: f32, pan: f32| pointer - (pointer - pan) * ratio;
        let zoom = Self { scale: Some(scale), pan: (pan(pointer.0, self.pan.0), pan(pointer.1, self.pan.1)) };
        zoom.held(image, room)
    }

    /// Dragged that far.
    pub fn dragged(self, by: (f32, f32), image: (f32, f32), room: (f32, f32)) -> Self {
        Self { pan: (self.pan.0 + by.0, self.pan.1 + by.1), ..self }.held(image, room)
    }

    /// A side that fits stays in the middle; one that does not never leaves a gap at its end.
    pub fn held(self, image: (f32, f32), room: (f32, f32)) -> Self {
        let scale = self.scale(image, room);
        let hold = |pan: f32, image: f32, room: f32| {
            let spare = ((image * scale - room) / 2.).max(0.);
            pan.clamp(-spare, spare)
        };
        Self { pan: (hold(self.pan.0, image.0, room.0), hold(self.pan.1, image.1, room.1)), ..self }
    }

    /// Double click: from fitted to real size, and back.
    pub fn flipped(self, pointer: (f32, f32), image: (f32, f32), room: (f32, f32)) -> Self {
        match self.scale {
            Some(_) => Self::default(),
            None => self.to(1., pointer, image, room),
        }
    }

    /// Left, top, width and height, from the top left corner of the room.
    pub fn place(self, image: (f32, f32), room: (f32, f32)) -> (f32, f32, f32, f32) {
        let scale = self.scale(image, room);
        let (wide, tall) = (image.0 * scale, image.1 * scale);
        ((room.0 - wide) / 2. + self.pan.0, (room.1 - tall) / 2. + self.pan.1, wide, tall)
    }
}

/// The one `by` steps away, without going round: at an end there is nowhere to go.
pub fn step(at: usize, many: usize, by: isize) -> Option<usize> {
    at.checked_add_signed(by).filter(|next| *next < many)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: (f32, f32) = (1000., 600.);

    #[test]
    fn it_fits_and_is_never_blown_up() {
        assert_eq!(fit((4000., 600.), ROOM), 0.25);
        assert_eq!(fit((500., 1200.), ROOM), 0.5);
        assert_eq!(fit((24., 24.), ROOM), 1.);
        assert_eq!(fit((0., 0.), ROOM), 1.);
        assert_eq!(Zoom::default().place((24., 24.), ROOM), (488., 288., 24., 24.));
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let image = (2000., 1200.);
        let pointer = (200., -100.);
        let zoom = Zoom::default().at(2., pointer, image, ROOM);
        assert_eq!(zoom, Zoom { scale: Some(1.), pan: (-200., 100.) });
        // The point of the image under the pointer, before and after.
        let under = |zoom: Zoom| {
            let scale = zoom.scale(image, ROOM);
            ((pointer.0 - zoom.pan.0) / scale, (pointer.1 - zoom.pan.1) / scale)
        };
        assert_eq!(under(Zoom::default()), under(zoom));
        assert_eq!(zoom.at(0.1, pointer, image, ROOM), Zoom::default());
        assert_eq!(zoom.at(1000., (0., 0.), image, ROOM).scale, Some(MOST));
    }

    #[test]
    fn dragging_stops_at_the_edges_and_a_side_that_fits_stays_centred() {
        let image = (2000., 400.);
        let close = Zoom { scale: Some(1.), pan: (0., 0.) };
        assert_eq!(close.dragged((9000., 9000.), image, ROOM).pan, (500., 0.));
        assert_eq!(close.dragged((-9000., -50.), image, ROOM).pan, (-500., 0.));
        assert_eq!(Zoom::default().dragged((30., 30.), image, ROOM).pan, (0., 0.));
    }

    #[test]
    fn a_double_click_goes_to_real_size_and_back() {
        let image = (4000., 2400.);
        let real = Zoom::default().flipped((0., 0.), image, ROOM);
        assert_eq!(real.scale, Some(1.));
        assert_eq!(real.flipped((5., 5.), image, ROOM), Zoom::default());
        // A small one is already at its real size.
        assert_eq!(Zoom::default().flipped((0., 0.), (9., 9.), ROOM), Zoom::default());
    }

    #[test]
    fn the_arrows_stop_at_both_ends() {
        assert_eq!((step(0, 3, 1), step(2, 3, 1), step(0, 3, -1), step(2, 3, -1)), (Some(1), None, None, Some(1)));
        assert_eq!(step(0, 0, 1), None);
    }
}
