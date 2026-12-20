//! Affine composition. Moved from `mikui-svg` (#1250); `parse_transform_list`
//! stays there.

use crate::path::Affine2;

/// Compose two SVG-space transforms as `outer ∘ inner`: a point is mapped by
/// `inner` first, then by `outer` — i.e. `outer.transform_point(inner.transform_point(p))`.
/// This is the standard 2×3 affine composition; [`Affine2`] has no built-in
/// multiply since the general path lane never needs to compose two of its
/// own transforms.
pub fn compose(outer: Affine2, inner: Affine2) -> Affine2 {
    Affine2 {
        a: outer.a * inner.a + outer.c * inner.b,
        b: outer.b * inner.a + outer.d * inner.b,
        c: outer.a * inner.c + outer.c * inner.d,
        d: outer.b * inner.c + outer.d * inner.d,
        tx: outer.a * inner.tx + outer.c * inner.ty + outer.tx,
        ty: outer.b * inner.tx + outer.d * inner.ty + outer.ty,
    }
}
