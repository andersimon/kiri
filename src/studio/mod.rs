//! The studio: making video clips from inside kiri, with the person's own keys.
//!
//! What it does comes from Aura, an earlier program of ours that was never finished, written again here without its window.
//!
//! Without a screen: `models` (what can be asked for), `choose` (which provider makes it),
//! `price`, `budget` (what a video may cost), `provider` with a file for each one (how they are spoken to),
//! `queue` (the order that keeps a shot from being paid twice), `clip` (bringing it), `ffmpeg`, `cast` and `manifest` (what is
//! kept in the project). With one: `reel` (the project's shots), `card`, `preview`,
//! `pane`, `videos` (its first line, with the limit of the one that is open) and `stills` (still pictures: keyframes and cast).

mod budget;
mod card;
mod cast;
mod choose;
mod clip;
mod fal;
mod ffmpeg;
mod kie;
mod manifest;
mod models;
mod pane;
mod pika;
mod preview;
mod price;
mod provider;
mod queue;
mod reel;
mod replicate;
mod rig;
mod rig_view;
mod runware;
mod stills;
mod vercel;
mod videos;

use gpui_kit::actions;

pub use choose::allows as allows_gateway;
pub use card::{CardEvent, ShotCard};
pub use pane::Studio;
pub use reel::Reel;
pub use rig::watches as watches_rig;

actions!(
    studio,
    [
        /// Write a new shot: in the chat's card or, outside a chat, in the studio.
        NewShot,
        /// The project's shots, or away with them if they are in front.
        SeeStudio,
        /// Turn the unofficial provider on or off. The window keeps it.
        SwitchGateway,
    ]
);
