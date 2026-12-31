//! What stands where the studio is (`studio/`) in a build without the `studio` feature, so that the rest of kiri reads the
//! same in both. Nothing here can be seen or done: no key is bound to these actions, no pane can be made and nothing is
//! watched, read or sent. What a build with the studio left behind (`.kiri/studio` in a project, the note of a rented
//! machine) is not looked at, so it stays as it was.

use gpui_kit::*;

actions!(studio, [NewShot, SeeStudio, SwitchGateway]);

pub fn watches_rig(_: &mut App) {}

/// There is none, and none can be made.
pub enum Studio {}

impl Focusable for Studio {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        match *self {}
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
