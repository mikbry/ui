use mikui_color::*;

/// The pre-move formulas, kept verbatim as the oracle.
fn old_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
fn old_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[test]
fn constants_are_the_literals_the_shaders_write() {
    assert_eq!(SRGB_DECODE_THRESHOLD.to_bits(), 0.04045f32.to_bits());
    assert_eq!(SRGB_ENCODE_THRESHOLD.to_bits(), 0.0031308f32.to_bits());
    assert_eq!(SRGB_LINEAR_SLOPE.to_bits(), 12.92f32.to_bits());
    assert_eq!(SRGB_OFFSET.to_bits(), 0.055f32.to_bits());
    assert_eq!(SRGB_SCALE.to_bits(), 1.055f32.to_bits());
    assert_eq!(SRGB_GAMMA.to_bits(), 2.4f32.to_bits());
}

#[test]
fn fixed_points() {
    assert_eq!(srgb_to_linear(0.0), 0.0);
    assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
    assert_eq!(linear_to_srgb(0.0), 0.0);
    assert!((linear_to_srgb(1.0) - 1.0).abs() < 1e-6);
    assert!((srgb_to_linear(0.5) - 0.21404114).abs() < 1e-5);
}

#[test]
fn byte_sweep_matches_the_pre_move_formulas_bit_for_bit() {
    for byte in 0..=255u8 {
        let c = f32::from(byte) / 255.0;
        assert_eq!(srgb_to_linear(c).to_bits(), old_to_linear(c).to_bits());
        assert_eq!(linear_to_srgb(c).to_bits(), old_to_srgb(c).to_bits());
    }
}

/// The SVG solid-paint decoder's old body, verbatim (it never clamped).
fn old_svg_decode(c: f32) -> f32 {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    linear(c)
}

#[test]
fn unclamped_decode_matches_the_old_svg_body_over_bytes_and_out_of_range() {
    for byte in 0..=255u8 {
        let c = f32::from(byte) / 255.0;
        assert_eq!(
            srgb_to_linear_unclamped(c).to_bits(),
            old_svg_decode(c).to_bits()
        );
        // In range, clamping changes nothing.
        assert_eq!(
            srgb_to_linear_unclamped(c).to_bits(),
            srgb_to_linear(c).to_bits()
        );
    }
    for c in [
        -1.0,
        -0.01,
        1.01,
        2.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ] {
        let (new, old) = (srgb_to_linear_unclamped(c), old_svg_decode(c));
        assert!(
            new.to_bits() == old.to_bits() || (new.is_nan() && old.is_nan()),
            "{c}: {new} vs {old}"
        );
    }
    // The clamped one differs outside the range, which is why both exist.
    assert_eq!(srgb_to_linear(2.0), 1.0);
    assert!(srgb_to_linear_unclamped(2.0) > 1.0);
}

#[test]
fn srgb_round_trips_every_byte() {
    for byte in 0..=255u8 {
        let c = f32::from(byte) / 255.0;
        let round = linear_to_srgb(srgb_to_linear(c));
        assert!((round - c).abs() < 1e-6, "byte {byte}: {c} -> {round}");
    }
}

#[test]
fn linear_round_trips() {
    for i in 0..=1000 {
        let c = i as f32 / 1000.0;
        let round = srgb_to_linear(linear_to_srgb(c));
        assert!((round - c).abs() < 1e-6, "{c} -> {round}");
    }
}

#[test]
fn struct_conversions_copy_alpha() {
    let s = Srgb::new(0.2, 0.5, 0.8, 0.3);
    let l = s.to_linear();
    assert_eq!(l.a, 0.3);
    assert_eq!(l.r, srgb_to_linear(0.2));
    let back = l.to_srgb();
    assert_eq!(back.a, 0.3);
    assert!((back.g - 0.5).abs() < 1e-6);
}

#[test]
fn blend_alpha_is_identity_at_zero_and_full_coverage() {
    let fg = Srgb::new(1.0, 1.0, 1.0, 1.0);
    let bg = Srgb::new(0.1, 0.1, 0.1, 1.0);
    assert!(linear_alpha_for_srgb_blend(fg, bg, 0.0).abs() < 1e-5);
    assert!((linear_alpha_for_srgb_blend(fg, bg, 1.0) - 1.0).abs() < 1e-5);
}

#[test]
fn srgb_over_is_opaque_and_mixes_encoded_channels() {
    let out = srgb_over(Srgb::new(1.0, 0.0, 0.5, 0.5), Srgb::new(0.0, 0.0, 0.5, 1.0));
    assert_eq!(out, Srgb::new(0.5, 0.0, 0.5, 1.0));
}

#[test]
fn srgb_over_ignores_the_backdrop_alpha() {
    let fg = Srgb::new(1.0, 0.0, 0.5, 0.5);
    let opaque = srgb_over(fg, Srgb::new(0.0, 0.0, 0.5, 1.0));
    let translucent = srgb_over(fg, Srgb::new(0.0, 0.0, 0.5, 0.2));
    assert_eq!(opaque, translucent);
}

#[test]
fn surface_space_maps_to_the_blend_space_it_is_painted_in() {
    assert_eq!(
        BlendSpace::from(SurfaceColorSpace::Linear),
        BlendSpace::Linear
    );
    assert_eq!(
        BlendSpace::from(SurfaceColorSpace::EncodedUnorm),
        BlendSpace::SrgbDirect
    );
}
