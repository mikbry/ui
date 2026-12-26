use super::word_breaks;

fn breaks(text: &str) -> Vec<usize> {
    word_breaks(text, 0, text.len(), true)
}

#[test]
fn a_hebrew_letter_and_hyphen_break_only_before_hebrew() {
    // LB21a: "ה-SMS" stays whole, "אב-גד" breaks after the hyphen.
    assert_eq!(breaks("ה-SMS"), [6]);
    assert_eq!(breaks("אב-גד"), [5, 9]);
}

#[test]
fn whole_input_wrapping_still_breaks_after_spaces_alone() {
    let text = "well-known and\u{2014}so";
    assert_eq!(word_breaks(text, 0, text.len(), false), [11, text.len()]);
    assert_eq!(breaks(text), [5, 11, 14, 17, text.len()]);
}

#[test]
fn a_sign_stays_with_a_number_that_starts_with_an_arabic_separator() {
    // LB25: U+066B and U+066C are of the numbers' class, as the digits are.
    for text in [
        "xx -\u{661}\u{662}",
        "xx -\u{66b}\u{661}\u{662}",
        "xx -\u{66c}\u{661}",
    ] {
        assert_eq!(breaks(text), [3, text.len()], "{text}");
    }
}
