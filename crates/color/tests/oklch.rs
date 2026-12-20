use mikui_color::{Oklch, Srgb};

#[test]
fn new_defaults_to_opaque() {
    assert_eq!(Oklch::new(0.5, 0.1, 10.0).alpha, 1.0);
}

#[test]
fn with_alpha_keeps_the_given_alpha() {
    let value = Oklch::with_alpha(1.0, 0.0, 0.0, 0.1);
    assert_eq!(
        value,
        Oklch {
            l: 1.0,
            c: 0.0,
            h: 0.0,
            alpha: 0.1
        }
    );
}

fn assert_channel_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.002,
        "got {actual}, expected ~{expected}"
    );
}

#[test]
fn matches_historical_achromatic_conversions() {
    // oklch(0.922 0 0) -> 0.898 (dark --primary / light --border, --input)
    let c = Oklch::new(0.922, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.898);
    assert_channel_close(c.g, 0.898);
    assert_channel_close(c.b, 0.898);
    assert_eq!(c.a, 1.0);

    // oklch(0.205 0 0) -> 0.0905 (dark --primary-foreground / light --primary)
    let c = Oklch::new(0.205, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.0905);

    // oklch(0.556 0 0) -> 0.4515 (dark --ring)
    let c = Oklch::new(0.556, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.4515);

    // oklch(0.708 0 0) -> 0.6302 (dark --muted-foreground / light --ring)
    let c = Oklch::new(0.708, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.6302);

    // oklch(0.985 0 0) -> 0.9803 (dark --foreground / light --primary-foreground)
    let c = Oklch::new(0.985, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.9803);

    // oklch(0.145 0 0) -> 0.0394 (dark --background)
    let c = Oklch::new(0.145, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.0394);

    // oklch(0.269 0 0) -> 0.1494 (dark --secondary / --muted / --accent)
    let c = Oklch::new(0.269, 0.0, 0.0).to_srgb();
    assert_channel_close(c.r, 0.1494);
}

#[test]
fn matches_historical_destructive_conversions() {
    // oklch(0.704 0.191 22.216) -> (1.0, 0.3912, 0.4039) (dark --destructive)
    let c = Oklch::new(0.704, 0.191, 22.216).to_srgb();
    assert_channel_close(c.r, 1.0);
    assert_channel_close(c.g, 0.3912);
    assert_channel_close(c.b, 0.4039);

    // oklch(0.577 0.245 27.325) -> (0.9065, 0.0, 0.0422) (light --destructive)
    let c = Oklch::new(0.577, 0.245, 27.325).to_srgb();
    assert_channel_close(c.r, 0.9065);
    assert_channel_close(c.g, 0.0);
    assert_channel_close(c.b, 0.0422);
}

#[test]
fn preserves_the_oklch_values_own_alpha() {
    let c = Oklch::with_alpha(1.0, 0.0, 0.0, 0.10).to_srgb();
    assert_eq!(c.a, 0.10);
}

#[test]
fn black_and_white_anchors_are_fixed_points() {
    let black = Oklch::new(0.0, 0.0, 0.0).to_srgb();
    assert_eq!((black.r, black.g, black.b), (0.0, 0.0, 0.0));
    let white = Oklch::new(1.0, 0.0, 0.0).to_srgb();
    for ch in [white.r, white.g, white.b] {
        assert!((ch - 1.0).abs() < 1e-6, "{ch}");
    }
}

/// Largest channel error and hue error seen, printed by `--nocapture`.
#[test]
fn srgb_to_oklch_to_srgb_round_trips_a_byte_grid() {
    let mut worst = 0.0f32;
    // Every 5th byte value plus both ends, in all three channels.
    let steps: Vec<u8> = (0..=255u8).step_by(5).chain([255]).collect();
    for &r in &steps {
        for &g in &steps {
            for &b in &steps {
                let c = |v: u8| f32::from(v) / 255.0;
                let input = Srgb::new(c(r), c(g), c(b), 0.75);
                let lch = Oklch::from_srgb(input);
                assert!((0.0..360.0).contains(&lch.h), "{r},{g},{b}: hue {}", lch.h);
                assert_eq!(lch.alpha, 0.75);
                let out = lch.to_srgb();
                assert_eq!(out.a, 0.75);
                for (a, e) in [(out.r, input.r), (out.g, input.g), (out.b, input.b)] {
                    worst = worst.max((a - e).abs());
                }
            }
        }
    }
    eprintln!("worst srgb round-trip channel error: {worst:e}");
    assert!(worst < 5e-5, "worst {worst:e}");
}

#[test]
fn every_gray_byte_is_achromatic_with_hue_zero() {
    for byte in 0..=255u8 {
        let v = f32::from(byte) / 255.0;
        let lch = Oklch::from_srgb(Srgb::new(v, v, v, 1.0));
        assert_eq!((lch.c, lch.h), (0.0, 0.0), "byte {byte}");
    }
}

#[test]
fn anchors_round_trip_oklch_to_srgb_to_oklch() {
    // The in-gamut anchors from the tokens (the achromatic ones, and the
    // chromatic destructive reds are checked separately for their gamut).
    let anchors = [
        Oklch::new(0.922, 0.0, 0.0),
        Oklch::new(0.205, 0.0, 0.0),
        Oklch::new(0.556, 0.0, 0.0),
        Oklch::new(0.708, 0.0, 0.0),
        Oklch::new(0.985, 0.0, 0.0),
        Oklch::new(0.145, 0.0, 0.0),
        Oklch::new(0.269, 0.0, 0.0),
        Oklch::new(0.0, 0.0, 0.0),
        Oklch::new(1.0, 0.0, 0.0),
        // Chromatic and well inside the sRGB gamut.
        Oklch::new(0.6, 0.1, 30.0),
        Oklch::new(0.7, 0.1, 150.0),
        Oklch::new(0.5, 0.1, 260.0),
        Oklch::new(0.8, 0.08, 330.0),
        Oklch::new(0.65, 0.12, 95.0),
    ];
    let mut worst_l = 0.0f32;
    let mut worst_c = 0.0f32;
    let mut worst_h = 0.0f32;
    for a in anchors {
        let back = Oklch::from_srgb(a.to_srgb());
        worst_l = worst_l.max((back.l - a.l).abs());
        worst_c = worst_c.max((back.c - a.c).abs());
        if a.c > 0.0 {
            let dh = (back.h - a.h).abs();
            worst_h = worst_h.max(dh.min(360.0 - dh));
        } else {
            assert_eq!((back.c, back.h), (0.0, 0.0), "{a:?}");
        }
    }
    eprintln!("worst anchor errors: L {worst_l:e} C {worst_c:e} H {worst_h:e}");
    assert!(worst_l < 1e-6, "L {worst_l:e}");
    assert!(worst_c < 1e-6, "C {worst_c:e}");
    assert!(worst_h < 5e-4, "H {worst_h:e}");
}

#[test]
fn hue_is_in_degrees_in_the_half_open_range() {
    // Pure red, green, blue sit near oklch hues 29, 142, 264 degrees.
    let red = Oklch::from_srgb(Srgb::new(1.0, 0.0, 0.0, 1.0));
    let green = Oklch::from_srgb(Srgb::new(0.0, 1.0, 0.0, 1.0));
    let blue = Oklch::from_srgb(Srgb::new(0.0, 0.0, 1.0, 1.0));
    assert!((red.h - 29.23).abs() < 0.1, "{}", red.h);
    assert!((green.h - 142.5).abs() < 0.1, "{}", green.h);
    assert!((blue.h - 264.05).abs() < 0.1, "{}", blue.h);
    assert!((red.l - 0.628).abs() < 0.001 && (red.c - 0.2577).abs() < 0.001);
}
