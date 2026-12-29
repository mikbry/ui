//! What the canvas says of a character that no font of the application has.

/// The canvas cannot read the fonts of the system, so the application has to
/// register one for the script.
pub(crate) fn missing_font_message(script: &str) -> String {
    format!(
        "mikui: no font for {script} text. The canvas cannot read the system's fonts: \
         register one with CompositeTextSystem::register_sfnt_face and add it with \
         set_fallback_chain."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_names_the_script_and_what_to_call() {
        let message = missing_font_message("Japanese kana");
        assert!(message.contains("no font for Japanese kana text"));
        assert!(message.contains("CompositeTextSystem::register_sfnt_face"));
        assert!(message.contains("set_fallback_chain"));
    }
}
