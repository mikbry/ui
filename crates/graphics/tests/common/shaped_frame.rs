//! Shared byte-exact readback control from #773. No geometry construction.

pub fn assert_same_frame(actual: &[u8], expected: &[u8]) {
    assert_eq!(actual.len(), expected.len());
    let differences = actual.iter().zip(expected).filter(|(a, b)| a != b).count();
    let max_delta = actual
        .iter()
        .zip(expected)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert_eq!(
        differences, 0,
        "RGBA byte differences in placement readback (max channel delta {max_delta:?})"
    );
}
