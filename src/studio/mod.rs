//! The studio: making video clips from inside Lup, with the person's own key at fal.ai or Runware.
//!
//! What it does comes from Aura, an earlier program of ours that was never finished, written again here without its window. The
//! parts without a screen: `models` (what can be asked for), `price`, `provider` with `fal` and `runware` (how they are
//! spoken to), `clip` (bringing it), `ffmpeg`, `cast` and `manifest` (what is kept in the project).

mod cast;
mod clip;
mod fal;
mod ffmpeg;
mod manifest;
mod models;
mod price;
mod provider;
mod runware;
