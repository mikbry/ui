use mikui_color::{contrast_ratio, Srgb};

#[test]
fn black_on_white_is_21() {
    let black = Srgb::new(0.0, 0.0, 0.0, 1.0);
    let white = Srgb::new(1.0, 1.0, 1.0, 1.0);
    assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-4);
    assert_eq!(contrast_ratio(black, white), contrast_ratio(white, black));
    assert_eq!(contrast_ratio(white, white), 1.0);
}
