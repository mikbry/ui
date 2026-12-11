//! Headless one-time-code input (#582) — shadcn's `input-otp` library
//! (which `input-otp.tsx` wraps) is one hidden `<input>` under N painted
//! slots; this mirrors that shape rather than N separately-focused slots
//! with their own focus-juggling logic. State is just `value` (always
//! `<= length` characters) plus `length` — the active slot is implicitly
//! `value.len()`, so there is no separate per-slot focus index to keep in
//! sync with it.

/// A single digit (`0`-`9`) is the default, matching shadcn's own
/// canonical OTP demo (`inputmode="numeric"`) — not a configurable regex,
/// which would be unused generality for every caller this issue's
/// examples actually need.
fn accepts(ch: char) -> bool {
    ch.is_ascii_digit()
}

#[derive(Debug, Clone, Default)]
pub struct InputOtpState {
    pub value: String,
    pub length: usize,
}

pub struct InputOtp {
    state: InputOtpState,
}

impl InputOtp {
    pub fn new(length: usize) -> Self {
        Self {
            state: InputOtpState {
                value: String::new(),
                length,
            },
        }
    }

    pub fn from_value(value: impl Into<String>, length: usize) -> Self {
        let mut value: String = value.into();
        value.truncate(length);
        Self {
            state: InputOtpState { value, length },
        }
    }

    pub fn value(&self) -> &str {
        &self.state.value
    }

    pub fn length(&self) -> usize {
        self.state.length
    }

    pub fn is_complete(&self) -> bool {
        self.state.value.chars().count() >= self.state.length
    }

    /// Append `ch` if it's an accepted character and there's room.
    /// Returns `true` if the value changed.
    pub fn insert(&mut self, ch: char) -> bool {
        if self.is_complete() || !accepts(ch) {
            return false;
        }
        self.state.value.push(ch);
        true
    }

    /// Drop the last character. Returns `true` if the value changed.
    pub fn backspace(&mut self) -> bool {
        if self.state.value.is_empty() {
            return false;
        }
        self.state.value.pop();
        true
    }

    /// Filter `text` down to accepted characters, then insert as many as
    /// fit — a paste/SMS-autofill, not one `insert` per character (a
    /// paste that includes a rejected character, e.g. a dash in
    /// "123-456", must not stop filling at the dash).
    pub fn paste(&mut self, text: &str) -> bool {
        let before = self.state.value.len();
        for ch in text.chars().filter(|&c| accepts(c)) {
            if self.is_complete() {
                break;
            }
            self.state.value.push(ch);
        }
        self.state.value.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_appends_accepted_characters_up_to_length() {
        let mut otp = InputOtp::new(4);
        assert!(otp.insert('1'));
        assert!(otp.insert('2'));
        assert_eq!(otp.value(), "12");
        assert!(!otp.is_complete());
    }

    #[test]
    fn insert_rejects_non_digits() {
        let mut otp = InputOtp::new(4);
        assert!(!otp.insert('a'));
        assert_eq!(otp.value(), "");
    }

    #[test]
    fn insert_is_a_no_op_once_complete() {
        let mut otp = InputOtp::from_value("1234", 4);
        assert!(otp.is_complete());
        assert!(!otp.insert('5'));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn backspace_drops_the_last_character() {
        let mut otp = InputOtp::from_value("123", 4);
        assert!(otp.backspace());
        assert_eq!(otp.value(), "12");
    }

    #[test]
    fn backspace_on_an_empty_value_is_a_no_op() {
        let mut otp = InputOtp::new(4);
        assert!(!otp.backspace());
    }

    #[test]
    fn paste_filters_non_digits_and_truncates_to_length() {
        let mut otp = InputOtp::new(4);
        assert!(otp.paste("1a2-3456"));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn paste_into_a_partially_filled_value_fills_only_the_remaining_room() {
        let mut otp = InputOtp::from_value("12", 4);
        assert!(otp.paste("3456"));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn from_value_truncates_an_overlong_initial_value() {
        let otp = InputOtp::from_value("123456789", 4);
        assert_eq!(otp.value(), "1234");
    }
}
