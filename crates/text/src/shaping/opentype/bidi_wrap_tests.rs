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
