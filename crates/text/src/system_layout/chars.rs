//! The character properties that system layout needs.

/// Characters that draw nothing by themselves (Unicode
/// `Default_Ignorable_Code_Point`).
pub(super) fn is_ignorable(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// The language that the text's own characters name.
pub(super) fn language_of(text: &str) -> Option<&'static str> {
    for c in text.chars() {
        match c {
            '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30fa}' | '\u{ff66}'..='\u{ff9f}' => {
                return Some("ja")
            }
            '\u{1100}'..='\u{11ff}' | '\u{3131}'..='\u{318e}' | '\u{ac00}'..='\u{d7a3}' => {
                return Some("ko")
            }
            '\u{3105}'..='\u{312f}' | '\u{31a0}'..='\u{31bf}' => return Some("zh-Hant"),
            _ => {}
        }
    }
    None
}

/// Thai, Lao, Myanmar and Khmer put no space between words.
pub(super) fn is_spaceless(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}')
}

/// Ideographs, kana, hangul and their punctuation: a line may break around
/// them without a space.
pub(super) fn breaks_around(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{312f}' | '\u{31a0}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}'
        | '\u{ff01}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// Closing punctuation and small kana never start a line.
pub(super) fn never_starts_line(c: char) -> bool {
    "、。，．・：；？！）」』】〕〉》｝］’”)]}.,:;!?％‥…ー々ゝゞヽヾ\
     ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ｡｣､･ｧｨｩｪｫｬｭｮｯｰ"
        .contains(c)
        || matches!(c, '\u{31f0}'..='\u{31ff}')
}

/// Opening punctuation never ends a line.
pub(super) fn never_ends_line(c: char) -> bool {
    "（「『【〔〈《｛［‘“([{｢".contains(c)
}

pub(super) fn script_name(c: char) -> &'static str {
    match c as u32 {
        0..=0x24f | 0x1e00..=0x1eff => "Latin",
        0x370..=0x3ff | 0x1f00..=0x1fff => "Greek",
        0x400..=0x52f => "Cyrillic",
        0x530..=0x58f => "Armenian",
        0x590..=0x5ff => "Hebrew",
        0x600..=0x6ff | 0x750..=0x77f | 0x8a0..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff => {
            "Arabic"
        }
        0x900..=0x97f => "Devanagari",
        0x980..=0x9ff => "Bengali",
        0xa00..=0xa7f => "Gurmukhi",
        0xa80..=0xaff => "Gujarati",
        0xb00..=0xb7f => "Oriya",
        0xb80..=0xbff => "Tamil",
        0xc00..=0xc7f => "Telugu",
        0xc80..=0xcff => "Kannada",
        0xd00..=0xd7f => "Malayalam",
        0xd80..=0xdff => "Sinhala",
        0xe00..=0xe7f => "Thai",
        0xe80..=0xeff => "Lao",
        0x1000..=0x109f => "Myanmar",
        0x10a0..=0x10ff => "Georgian",
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => "Hangul",
        0x1200..=0x139f => "Ethiopic",
        0x1780..=0x17ff => "Khmer",
        0x3040..=0x30ff | 0x31f0..=0x31ff | 0xff66..=0xff9f => "Japanese kana",
        0x2e80..=0x303f | 0x3100..=0x312f | 0x3400..=0x9fff | 0xf900..=0xfaff => "Han",
        0x20000..=0x3ffff => "Han",
        0x2190..=0x2bff => "symbol",
        0x1f000..=0x1faff => "emoji",
        _ => "unlisted script",
    }
}
