//! A deterministic transcript with locally scripted replies.
//!
//! Timing is supplied by the caller. The chat advances visible rows and text,
//! while the enclosing scroller interprets changes in measured content.

use std::rc::Rc;

const RESPONSE_WAIT_MS: u32 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Exchange {
    prompt: String,
    reply: String,
    start: usize,
    delta_ends: Vec<usize>,
}

impl Exchange {
    fn new((prompt, reply): (String, String)) -> Self {
        // Match a word plus its trailing whitespace in the scripted transport.
        // Leading whitespace is skipped if the text contains a word. An empty
        // or wholly whitespace reply is still a single delta.
        let start = reply
            .char_indices()
            .find_map(|(index, ch)| (!transport_whitespace(ch)).then_some(index))
            .unwrap_or(0);
        let mut delta_ends = Vec::new();
        let mut after_whitespace = false;
        for (index, ch) in reply[start..].char_indices() {
            let whitespace = transport_whitespace(ch);
            if after_whitespace && !whitespace {
                delta_ends.push(start + index);
            }
            after_whitespace = whitespace;
        }
        delta_ends.push(reply.len());
        Self {
            prompt,
            reply,
            start,
            delta_ends,
        }
    }

    fn prefix(&self, deltas: usize) -> &str {
        let end = if deltas == 0 {
            self.start
        } else {
            self.delta_ends[deltas - 1]
        };
        &self.reply[self.start..end]
    }
}

fn transport_whitespace(ch: char) -> bool {
    // ECMAScript whitespace includes BOM and excludes the next-line control.
    ch == '\u{feff}' || (ch != '\u{0085}' && ch.is_whitespace())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Ready,
    Submitted {
        remaining_ms: u32,
    },
    Streaming {
        deltas: usize,
        remaining_ms: u32,
    },
}

/// A finite sequence of prompt/reply pairs using the sample chat transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptedChat {
    exchanges: Rc<[Exchange]>,
    delay_ms: u32,
    reset_when_empty: bool,
    sent: usize,
    phase: Phase,
}

impl ScriptedChat {
    /// `delay_ms` is the interval before each reply delta. The assistant row
    /// first appears after a one-second wait. `reset_when_empty` controls
    /// whether the reset action is available before a prompt has been sent.
    pub fn new(exchanges: Vec<(String, String)>, delay_ms: u32, reset_when_empty: bool) -> Self {
        Self {
            exchanges: exchanges.into_iter().map(Exchange::new).collect(),
            delay_ms,
            reset_when_empty,
            sent: 0,
            phase: Phase::Ready,
        }
    }

    /// Whether a submitted prompt is waiting or its reply is still streaming.
    pub fn busy(&self) -> bool {
        self.phase != Phase::Ready
    }

    /// Next unsent prompt, including while the previous reply is busy.
    pub fn next_prompt(&self) -> Option<&str> {
        self.exchanges
            .get(self.sent)
            .map(|turn| turn.prompt.as_str())
    }

    pub fn can_send(&self) -> bool {
        !self.busy() && self.next_prompt().is_some()
    }

    /// Whether Reset is enabled. It is unavailable while a reply is busy.
    pub fn can_reset(&self) -> bool {
        !self.busy() && (self.reset_when_empty || self.sent != 0)
    }

    /// Restore the first prompt and clear the transcript if Reset is enabled.
    pub fn reset(&mut self) -> bool {
        if !self.can_reset() {
            return false;
        }
        self.sent = 0;
        true
    }

    /// Immediately reveal the next user row and start its reply timer.
    pub fn send(&mut self) -> bool {
        if !self.can_send() {
            return false;
        }
        self.sent += 1;
        self.phase = Phase::Submitted {
            remaining_ms: RESPONSE_WAIT_MS,
        };
        true
    }

    /// Number of transcript rows visible so far, alternating user and assistant.
    pub fn visible_count(&self) -> usize {
        self.sent * 2 - usize::from(matches!(self.phase, Phase::Submitted { .. }))
    }

    /// Zero-based exchange index and visible reply prefix. The finished reply
    /// remains here until another prompt is sent or the chat is reset.
    pub fn active_reply(&self) -> Option<(usize, &str)> {
        let index = self.sent.checked_sub(1)?;
        let turn = &self.exchanges[index];
        let deltas = match self.phase {
            Phase::Ready => turn.delta_ends.len(),
            Phase::Submitted { .. } => return None,
            Phase::Streaming { deltas, .. } => deltas,
        };
        Some((index, turn.prefix(deltas)))
    }

    /// Remaining delay before the next row, delta, or completion.
    pub fn next_tick_ms(&self) -> Option<u32> {
        match self.phase {
            Phase::Ready => None,
            Phase::Submitted { remaining_ms } | Phase::Streaming { remaining_ms, .. } => {
                Some(remaining_ms)
            }
        }
    }

    /// Advance by elapsed milliseconds since the previous tick. Reports a
    /// visible row, text, or busy-state change. Late ticks can deliver several
    /// deltas, and time is never carried into the next exchange.
    pub fn tick(&mut self, elapsed_ms: u32) -> bool {
        let (deltas, remaining_ms, elapsed_ms, started) = match &mut self.phase {
            Phase::Ready => return false,
            Phase::Submitted { remaining_ms } if elapsed_ms < *remaining_ms => {
                *remaining_ms -= elapsed_ms;
                return false;
            }
            Phase::Submitted { remaining_ms } => {
                (0, self.delay_ms, elapsed_ms - *remaining_ms, true)
            }
            Phase::Streaming {
                deltas,
                remaining_ms,
            } => (*deltas, *remaining_ms, elapsed_ms, false),
        };
        if self.delay_ms == 0 {
            self.phase = Phase::Ready;
            return true;
        }
        if elapsed_ms < remaining_ms {
            self.phase = Phase::Streaming {
                deltas,
                remaining_ms: remaining_ms - elapsed_ms,
            };
            return started;
        }
        let overdue = elapsed_ms - remaining_ms;
        let next = deltas.saturating_add(1 + (overdue / self.delay_ms) as usize);
        self.phase = if next >= self.exchanges[self.sent - 1].delta_ends.len() {
            Phase::Ready
        } else {
            Phase::Streaming {
                deltas: next,
                remaining_ms: self.delay_ms - overdue % self.delay_ms,
            }
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchanges() -> Vec<(String, String)> {
        vec![
            ("First prompt".into(), "one two three".into()),
            ("Second prompt".into(), "finished".into()),
        ]
    }

    #[test]
    fn send_and_ticks_follow_the_transport_boundaries() {
        let mut chat = ScriptedChat::new(exchanges(), 20, true);
        assert_eq!(chat.visible_count(), 0);
        assert_eq!(chat.next_tick_ms(), None);
        assert_eq!(chat.next_prompt(), Some("First prompt"));
        assert!(chat.send());
        assert!(!chat.send());
        assert!(!chat.can_reset());
        assert!(!chat.reset());
        assert_eq!(chat.visible_count(), 1);
        assert_eq!(chat.active_reply(), None);
        assert_eq!(chat.next_prompt(), Some("Second prompt"));
        assert_eq!(chat.next_tick_ms(), Some(1_000));
        assert!(!chat.tick(999));
        assert_eq!(chat.next_tick_ms(), Some(1));
        assert!(chat.tick(1));
        assert_eq!(chat.visible_count(), 2);
        assert_eq!(chat.active_reply(), Some((0, "")));
        assert!(chat.busy());
        assert!(!chat.tick(19));
        assert_eq!(chat.next_tick_ms(), Some(1));
        assert!(chat.tick(1));
        assert_eq!(chat.active_reply(), Some((0, "one ")));
        assert!(chat.tick(25));
        assert_eq!(chat.active_reply(), Some((0, "one two ")));
        assert_eq!(chat.next_tick_ms(), Some(15));
        assert!(chat.tick(15));
        assert_eq!(chat.active_reply(), Some((0, "one two three")));
        assert!(!chat.busy());
        assert_eq!(chat.next_tick_ms(), None);

        assert!(chat.send());
        assert_eq!(chat.visible_count(), 3);
        assert_eq!(chat.next_prompt(), None);
        assert_eq!(chat.active_reply(), None);
        assert!(chat.tick(u32::MAX));
        assert_eq!(chat.visible_count(), 4);
        assert_eq!(chat.active_reply(), Some((1, "finished")));
        assert!(!chat.can_send());
        assert!(!chat.tick(20));
        assert!(chat.reset());
        assert_eq!(chat.visible_count(), 0);
        assert_eq!(chat.active_reply(), None);
        assert!(chat.send());
        assert_eq!(chat.next_tick_ms(), Some(1_000));
    }

    #[test]
    fn word_deltas_keep_unicode_and_trailing_whitespace() {
        let text = "\u{feff}\u{2003}鋼\u{00a0}\t👩‍💻  café\u{0085}ok\n\n";
        let mut chat = ScriptedChat::new(vec![("Prompt".into(), text.into())], 20, true);
        assert!(chat.send());
        assert!(chat.tick(1_020));
        assert_eq!(chat.active_reply(), Some((0, "鋼\u{00a0}\t")));
        assert!(chat.tick(20));
        assert_eq!(chat.active_reply(), Some((0, "鋼\u{00a0}\t👩‍💻  ")));
        assert!(chat.tick(20));
        assert_eq!(
            chat.active_reply(),
            Some((0, "鋼\u{00a0}\t👩‍💻  café\u{0085}ok\n\n"))
        );
        assert!(!chat.busy());
    }

    #[test]
    fn instant_and_empty_deltas_finish_without_leaving_busy_set() {
        let mut instant = ScriptedChat::new(exchanges(), 0, true);
        assert!(instant.send());
        assert!(!instant.tick(999));
        assert!(instant.tick(1));
        assert_eq!(instant.active_reply(), Some((0, "one two three")));
        assert!(!instant.busy());
        for reply in ["", "\t\n\u{feff}"] {
            let mut chat = ScriptedChat::new(vec![("Prompt".into(), reply.into())], 20, true);
            assert!(chat.send());
            assert!(chat.tick(1_000));
            assert_eq!(chat.active_reply(), Some((0, "")));
            assert!(!chat.can_reset());
            assert!(chat.tick(20));
            assert_eq!(chat.active_reply(), Some((0, reply)));
            assert!(!chat.busy());
        }
    }

    #[test]
    fn reset_availability_is_configured_independently_of_playback() {
        for reset_when_empty in [false, true] {
            let mut empty = ScriptedChat::new(Vec::new(), 20, reset_when_empty);
            assert!(!empty.can_send());
            assert!(!empty.send());
            assert_eq!(empty.can_reset(), reset_when_empty);
            assert_eq!(empty.reset(), reset_when_empty);

            let mut chat = ScriptedChat::new(exchanges(), 20, reset_when_empty);
            assert_eq!(chat.can_reset(), reset_when_empty);
            assert!(chat.send());
            assert!(!chat.can_reset());
            assert!(!chat.reset());
            assert!(chat.tick(1_060));
            assert!(chat.can_reset());
            assert!(chat.reset());
            assert_eq!(chat.can_reset(), reset_when_empty);
        }
    }
}
