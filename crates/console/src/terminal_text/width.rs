use super::{contains, tables};

const TEXT_SELECTOR: char = '\u{FE0E}';
const EMOJI_SELECTOR: char = '\u{FE0F}';
const JOINER: char = '\u{200D}';

fn emoji_modifier(ch: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&ch)
}

fn regional_indicator(ch: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
}

// A completed subdivision tag keeps the black flag eligible for a ZWJ
// join. Leave incomplete or malformed tags to the ordinary scalar path.
fn consume_flag_tag(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    let mut tag = chars.clone();
    let mut digits = 0;
    let mut letters = 0;
    while let Some(ch) = tag.next() {
        match ch {
            '\u{E0030}'..='\u{E0039}' if letters == 0 && digits < 3 => digits += 1,
            '\u{E0061}'..='\u{E007A}' if letters < 6 => letters += 1,
            '\u{E007F}' if matches!((digits, letters), (0, 3..=6) | (3, 0..=4)) => {
                *chars = tag;
                return;
            }
            _ => return,
        }
    }
}

// Subscript consonants formed by Khmer coeng add no column of their own.
fn khmer_subscript(ch: &char) -> bool {
    matches!(
        ch,
        '\u{1780}'..='\u{1782}' | '\u{1784}'..='\u{1787}' | '\u{1789}'..='\u{178C}'
        | '\u{178E}'..='\u{1793}' | '\u{1795}'..='\u{1798}' | '\u{179B}'..='\u{179D}'
        | '\u{17A0}' | '\u{17A2}' | '\u{17A7}' | '\u{17AB}'..='\u{17AC}' | '\u{17AF}'
    )
}

fn scalar_width(ch: char) -> usize {
    match ch {
        ' '..='~' => 1,
        '\u{115F}' | '\u{17A4}' => 2,
        '\u{17D8}' => 3,
        '\u{2D7F}' => 1,
        _ if ch.is_control() || contains(ch, tables::ZERO_WIDTH) => 0,
        _ if contains(ch, tables::WIDE) => 2,
        _ => 1,
    }
}

/// The legacy layout policy treats any trailing emoji selector, joiner,
/// modifier or regional indicator as a double-width join. Keep ordinary
/// spacing marks additive and preserve the explicit text-selector override.
pub(super) fn layout_cluster_width(cluster: &str) -> usize {
    let mut chars = cluster.chars();
    let Some(first) = chars.next() else {
        return 0;
    };
    if chars.as_str().is_empty() {
        return scalar_width(first);
    }
    if cluster.contains(TEXT_SELECTOR) {
        return 1;
    }
    if chars.any(|ch| {
        matches!(ch, EMOJI_SELECTOR | JOINER) || emoji_modifier(ch) || regional_indicator(ch)
    }) {
        return 2;
    }
    cluster.chars().map(scalar_width).sum()
}

/// Paint uses recognized emoji presentations and joins. Ordinary script
/// clusters generally add their constituent widths, including spacing marks.
pub(crate) fn cluster_width(cluster: &str) -> usize {
    if cluster.is_ascii() {
        return usize::from(!cluster.is_empty());
    }
    let mut chars = cluster.chars().peekable();
    let mut columns = 0;
    let mut previous_emoji = false;
    let mut joining_emoji = false;
    let mut previous_kirat_vowel = None;
    while let Some(ch) = chars.next() {
        if ch == JOINER {
            joining_emoji = previous_emoji;
            previous_emoji = false;
            continue;
        }
        let mut cells = if ch.is_control() { 1 } else { scalar_width(ch) };
        if ch == '\u{17D2}' {
            while chars
                .next_if(|&next| next == JOINER || contains(next, tables::IGNORABLE_MARKS))
                .is_some()
            {}
            chars.next_if(khmer_subscript);
        }
        // The decomposed forms of Kirat Rai AI, O and AU take the same
        // column as their precomposed vowels.
        match (previous_kirat_vowel, ch) {
            (Some('\u{16D63}'), '\u{16D67}') => {
                previous_kirat_vowel = Some('\u{16D69}');
                continue;
            }
            (Some('\u{16D67}' | '\u{16D69}'), '\u{16D67}') | (Some('\u{16D63}'), '\u{16D68}') => {
                previous_kirat_vowel = None;
                continue;
            }
            // AI is two E signs. After E or O it adds a column but leaves
            // the same opportunity for a following E to combine.
            (_, '\u{16D68}') => {}
            _ if !contains(ch, tables::IGNORABLE_MARKS) => previous_kirat_vowel = Some(ch),
            _ => {}
        }
        let mut emoji = contains(ch, tables::EMOJI_PRESENTATION) && !regional_indicator(ch);
        if ch == '\u{1F3F4}' {
            consume_flag_tag(&mut chars);
        } else if chars.peek().is_some_and(|&next| {
            (regional_indicator(ch) && regional_indicator(next))
                || (emoji_modifier(next) && contains(ch, tables::EMOJI_MODIFIER_BASE))
        }) {
            chars.next();
            cells = 2;
            emoji = true;
        } else {
            match chars.peek().copied() {
                Some(EMOJI_SELECTOR | TEXT_SELECTOR)
                    if contains(ch, tables::EMOJI_VARIATION_BASE) =>
                {
                    if chars.next() == Some(EMOJI_SELECTOR) {
                        cells = 2;
                        emoji = true;
                        if matches!(ch, '0'..='9' | '#' | '*') {
                            chars.next_if_eq(&'\u{20E3}');
                        }
                    } else if emoji && !('\u{1F200}'..='\u{1F2FF}').contains(&ch) {
                        cells = 1;
                        emoji = false;
                    }
                }
                Some('\u{FE01}') if matches!(ch, '‘' | '’' | '“' | '”') => {
                    chars.next();
                    cells = 2;
                }
                _ => {}
            }
        }
        if !(joining_emoji && emoji) {
            columns += cells;
        }
        previous_emoji = emoji;
        joining_emoji = false;
    }
    columns
}
