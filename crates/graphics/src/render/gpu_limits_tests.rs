//! The limits asked of a GPU, and the size of a window it has no texture for.

use super::device_loss::fitted_size;
use super::limits_to_ask;

#[test]
fn lower_limits_are_asked_for_as_they_are() {
    let small = wgpu::Limits {
        max_color_attachments: 4,
        max_inter_stage_shader_variables: 15,
        max_texture_dimension_1d: 4096,
        max_texture_dimension_2d: 4096,
        ..wgpu::Limits::default()
    };
    assert_eq!(limits_to_ask(&small), small);
}

#[test]
fn no_more_than_the_defaults_is_asked_for() {
    let defaults = wgpu::Limits::default();
    assert_eq!(limits_to_ask(&defaults), defaults);
    // A smaller alignment is the better one.
    let better = wgpu::Limits {
        max_color_attachments: 16,
        max_inter_stage_shader_variables: 32,
        max_texture_dimension_1d: 32768,
        max_texture_dimension_2d: 32768,
        min_uniform_buffer_offset_alignment: 16,
        min_storage_buffer_offset_alignment: 16,
        ..defaults.clone()
    };
    assert_eq!(limits_to_ask(&better), defaults);
}

#[test]
fn a_window_that_fits_keeps_its_size() {
    for size in [(1, 1), (320, 200), (4096, 4096), (4095, 7), (4092, 12)] {
        for scale in [1.0, 1.5, 2.0, 8.0] {
            assert_eq!(fitted_size(size, scale, 4096), size);
        }
    }
}

#[test]
fn a_larger_window_is_fitted_in_whole_steps_of_its_scale() {
    for scale in 1..=10 {
        for (width, height) in [(3000, 500), (500, 3000), (2049, 1025), (9000, 1)] {
            let window = (width * scale, height * scale);
            for largest in [2048, 4096, 8192] {
                let (w, h) = fitted_size(window, scale.into(), largest);
                assert!(w % scale == 0 && h % scale == 0, "{window:?}: {w} x {h}");
                assert!(
                    w > 0 && h > 0 && w.max(h) <= largest,
                    "{window:?}: {w} x {h}"
                );
                if window.0.max(window.1) > largest {
                    assert!(w.max(h) > largest - scale, "{window:?}: {w} x {h}");
                }
            }
        }
    }
    assert_eq!(fitted_size((6144, 384), 8.0, 4096), (4096, 256));
    // 683 rows would not be whole rows of a window with scale 2.
    assert_eq!(fitted_size((6000, 1000), 2.0, 4096), (4096, 682));
}

#[test]
fn a_larger_window_with_scale_one_or_a_fraction_loses_no_pixel_to_steps() {
    for scale in [1.0, 1.25, 2.5] {
        assert_eq!(fitted_size((384, 6144), scale, 4096), (256, 4096));
        assert_eq!(fitted_size((6000, 1000), scale, 4096), (4096, 683));
    }
}

#[test]
fn a_scale_larger_than_the_largest_texture_gives_no_step() {
    assert_eq!(fitted_size((6000, 1000), 4096.0, 4096), (4096, 4096));
    assert_eq!(fitted_size((6000, 1000), 5000.0, 4096), (4096, 683));
}
