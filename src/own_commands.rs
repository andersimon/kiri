//! What is typed with `/` and kiri does itself, with any AI. None of it is ever sent to one.
//!
//! What each one does in a chat is in `conversacion/own.rs`, and their entries in the `/` list are in `sugerencias/busca.rs`.

/// Whether `/freeze` and `/unfreeze` come out in the `/` list.
pub const FREEZE_IS_LISTED: bool = true;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Own {
    Focus,
    /// What was typed behind it, as typed and trimmed. It may be empty.
    Freeze(String),
    Unfreeze,
    /// What was typed behind it, as with `Freeze`: only nothing and "off" are asked for.
    Away(String),
}

impl Own {
    /// Only when the whole message is one of them, on one line. A message with images is never one: whoever asks looks.
    /// But `/away`, which would leave an AI working on those words, is never a message: whatever follows it.
    pub fn typed(text: &str) -> Option<Self> {
        let text = text.trim();
        let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let rest = rest.trim();
        if name == "/away" {
            return Some(Self::Away(rest.into()));
        }
        if text.contains(['\n', '\r']) {
            return None;
        }
        match name {
            "/focus" if rest.is_empty() => Some(Self::Focus),
            "/unfreeze" if rest.is_empty() => Some(Self::Unfreeze),
            "/freeze" if rest == "off" => Some(Self::Unfreeze),
            "/freeze" => Some(Self::Freeze(rest.into())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Own;

    #[test]
    fn only_a_message_that_is_the_command_and_nothing_else_is_one() {
        assert_eq!(Own::typed("/focus"), Some(Own::Focus));
        assert_eq!(Own::typed("  /focus  "), Some(Own::Focus));
        assert_eq!(Own::typed("/freeze"), Some(Own::Freeze(String::new())));
        assert_eq!(Own::typed("/freeze  src/My Folder "), Some(Own::Freeze("src/My Folder".into())));
        assert_eq!(Own::typed("/freeze off"), Some(Own::Unfreeze));
        assert_eq!(Own::typed("/unfreeze"), Some(Own::Unfreeze));
        assert_eq!(Own::typed(" /away "), Some(Own::Away(String::new())));
        assert_eq!(Own::typed("/away off"), Some(Own::Away("off".into())));
        // Never sent to an AI, also with something behind: the chat says how it is typed.
        assert_eq!(Own::typed("/away 8h"), Some(Own::Away("8h".into())));
        assert_eq!(Own::typed("/away\nbuild the shop"), Some(Own::Away("build the shop".into())));
        assert_eq!(Own::typed("/awayday"), None);
        assert_eq!(Own::typed("what does /away do"), None);
        for other in ["", "focus", "/focused", "/focus on", "what does /focus do", "/focus\nplease", "/freeze src\nand go on", "/freezer", "/unfreeze all"] {
            assert_eq!(Own::typed(other), None, "{other}");
        }
    }
}
