//! A [`PlatformHost`]'s clipboard as the platforms of the owned windows give it.

use mikui_core::error::MikuiError;
use mikui_core::platform::{PlatformError, PlatformHost};

pub fn no_clipboard() -> PlatformError {
    PlatformError::Unsupported("clipboard")
}

fn failed(error: MikuiError) -> PlatformError {
    PlatformError::Failed(error.to_string())
}

/// Read the clipboard of `host`. Without a host there is none.
pub fn read_from(
    host: Option<&dyn PlatformHost>,
    done: Box<dyn FnOnce(Result<String, PlatformError>)>,
) {
    match host {
        Some(host) => {
            host.paste_from_clipboard(Box::new(move |result| done(result.map_err(failed))));
        }
        None => done(Err(no_clipboard())),
    }
}

/// Write `text` to the clipboard of `host`.
pub fn write_to(
    host: Option<&dyn PlatformHost>,
    text: &str,
    done: Box<dyn FnOnce(Result<(), PlatformError>)>,
) {
    match host {
        Some(host) => {
            host.copy_to_clipboard_then(text, Box::new(move |result| done(result.map_err(failed))))
        }
        None => done(Err(no_clipboard())),
    }
}
