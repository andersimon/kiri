//! `/video` in a chat: a card with the shot, right above the box. The AI hears nothing of it: it is something between the
//! person and their video provider, and when there is a clip its file can be named to the AI like any other.

use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::piezas::ANCHO;
use super::{Adjunto, AvisoHilo, Conversacion};
use crate::copias::Copias;
use crate::piezas::ruta_corta;
use crate::studio::{CardEvent, NewShot, Reel, ShotCard};
use crate::sugerencias::nombrado;

/// What the card can take of the chat before it moves on the inside.
const TALLEST: Pixels = px(460.);

pub(super) type OpenCard = Option<(Entity<ShotCard>, Subscription)>;

/// What goes after `/video`, if that is what was written.
pub fn video_order(written: &str) -> Option<&str> {
    let rest = written.trim_start().strip_prefix("/video")?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

impl Conversacion {
    /// Whether the AI or the person has a command with the same name: then it is theirs.
    fn video_is_theirs(&self, cx: &App) -> bool {
        self.sabe(cx).ordenes.iter().any(|order| order.nombre == "video")
    }

    /// Takes what was going to be sent, if it was for the studio.
    pub(super) fn takes_for_the_studio(&mut self, written: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(prompt) = video_order(written).filter(|_| !self.video_is_theirs(cx)) else { return false };
        let pictures = std::mem::take(&mut self.adjuntos);
        self.vacia_el_cuadro(window, cx);
        self.opens_card(prompt, &pictures, window, cx);
        true
    }

    pub(super) fn new_shot(&mut self, _: &NewShot, window: &mut Window, cx: &mut Context<Self>) {
        self.opens_card("", &[], window, cx);
    }

    fn opens_card(&mut self, prompt: &str, pictures: &[Adjunto], window: &mut Window, cx: &mut Context<Self>) {
        let card = self.the_card(window, cx);
        card.update(cx, |card, cx| {
            // What was being written in it is not lost for having asked for it again with nothing.
            if !prompt.is_empty() || card.shot().is_some() || card.is_empty(cx) {
                card.writes(prompt, window, cx);
            }
            for (n, picture) in pictures.iter().take(2).enumerate() {
                card.takes_bytes(picture.0.bytes.clone(), n == 0, cx);
            }
            card.focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    }

    fn the_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<ShotCard> {
        if let Some((card, _)) = &self.shot_card {
            return card.clone();
        }
        // The shots are the project's, also from a copy of it: a copy is thrown away.
        let project = Copias::proyecto_de(&self.hilo.proyecto, cx).to_path_buf();
        let (reel, thread) = (Reel::of(&project, cx), self.hilo.id);
        let card = cx.new(|cx| ShotCard::new(reel, Some(thread), false, window, cx));
        let hears = cx.subscribe_in(&card, window, |this, card, event, window, cx| match event {
            CardEvent::Close => {
                this.shot_card = None;
                this.entrada.update(cx, |box_, cx| box_.focus(window, cx));
                cx.notify();
            }
            CardEvent::Studio => cx.emit(AvisoHilo::Studio(card.read(cx).shot().map(String::from))),
            // The shots of a chat are loose: they have no other limit than their price.
            CardEvent::Limit => {}
            CardEvent::Give(clip) => {
                let short = ruta_corta(&clip.to_string_lossy(), &this.hilo.proyecto);
                this.entrada.update(cx, |box_, cx| {
                    box_.focus(window, cx);
                    box_.insert(format!("{} ", nombrado(&short)), window, cx);
                });
            }
        });
        self.shot_card = Some((card.clone(), hears));
        card
    }

    /// If a shot of this chat is still being made, its card is there again.
    pub(super) fn brings_back_its_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = Copias::proyecto_de(&self.hilo.proyecto, cx).to_path_buf();
        let Some(going) = Reel::going_in(&project, self.hilo.id, cx) else { return };
        let card = self.the_card(window, cx);
        card.update(cx, |card, cx| card.shows(&going, window, cx));
    }

    /// Whether the keyboard is in the card. Then Enter, Esc and the rest are not for the chat: what is typed there must never
    /// answer the AI, give it permission nor stop it.
    pub(super) fn is_in_card(&self, window: &Window, cx: &App) -> bool {
        self.shot_card.as_ref().is_some_and(|(card, _)| card.read(cx).has_keyboard(window, cx))
    }

    pub(super) fn leaves_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // From here on the keyboard is the chat's: if Esc is held down, it does not also ask the AI to stop.
        self.tecla.nueva(Instant::now());
        self.armed.disarm();
        self.entrada.update(cx, |box_, cx| box_.focus(window, cx));
        cx.stop_propagation();
    }

    pub(super) fn shot_above_the_box(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (card, _) = self.shot_card.as_ref()?;
        let tall = self.hueco.map_or(TALLEST, |place| (place.size.height * 0.62).min(TALLEST));
        card.update(cx, |card, cx| card.fits_in(tall, cx));
        let place = div().id("shot-above").w_full().max_w(ANCHO).mx_auto().pb_2();
        Some(place.when(self.es_bajo(), |place| place.pb_1()).child(card.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::video_order;

    #[test]
    fn only_what_is_for_the_studio_is_taken_from_the_ai() {
        assert_eq!(video_order("/video a wolf in the snow "), Some("a wolf in the snow"));
        assert_eq!((video_order("/video"), video_order(" /video\ntwo\nlines")), (Some(""), Some("two\nlines")));
        for other in ["/videos", "/video-edit a", "make a /video", "video a", ""] {
            assert_eq!(video_order(other), None, "{other}");
        }
    }
}
