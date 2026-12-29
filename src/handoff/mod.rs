//! Context refresh: one chat, several sessions behind it. The chat stays as it is and the AI behind it is changed for a
//! fresh one before it fills up, with a note of where things stood and a way back. What does it without the screen is
//! here; the screen's part is in `conversacion/refresh.rs`.

pub mod checkpoint;
mod git;
pub mod gather;
pub mod note;
