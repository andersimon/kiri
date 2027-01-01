//! Manual `@role` chat-jumping is disabled in favor of the single-owner loop with kiri's built-in
//! specialist broker tools. The entry points stay so older callers compile, but they never route.

use super::Role;

/// No message starts a separate visible role chat anymore.
pub fn typed(_message: &str) -> Option<(Role, &str)> {
    None
}

/// Work stays in the chat that owns the conversation, so a message reaches every open primary
/// chat only when it is the first recipient; other calls keep the previous fan-out behavior.
pub fn reaches(_message: &str, first: bool) -> bool {
    first || typed(_message).is_none()
}

#[cfg(test)]
mod tests {
    use super::{reaches, typed};

    #[test]
    fn manual_role_jumps_are_disabled() {
        for message in ["@plan x", "@review the login", "@code fix it", "@web", "plan x"] {
            assert_eq!(typed(message), None, "{message}");
        }
        assert!(reaches("plan x", true) && reaches("plan x", false));
    }
}
