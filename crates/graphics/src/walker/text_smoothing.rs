//! The markers around what a node with `antialiased` or
//! `subpixel-antialiased` paints.

use mikui_runtime::Node;

use crate::types::{Primitive, Scene};
use crate::TextSmoothing;

/// Open the part of `node`, if its class names a setting. Give the result to
/// [`close`].
pub(super) fn open(scene: &mut Scene, node: Option<&Node>) -> Option<TextSmoothing> {
    let part = node.and_then(|node| node.resolved.text_smoothing);
    if let Some(part) = part {
        scene.primitives.push(Primitive::PushTextSmoothing(part));
    }
    part
}

pub(super) fn close(scene: &mut Scene, part: Option<TextSmoothing>) {
    if part.is_some() {
        scene.primitives.push(Primitive::PopTextSmoothing);
    }
}

/// Put a part around `painted`, which is painted later and elsewhere.
pub(super) fn around(painted: &mut Vec<Primitive>, part: Option<TextSmoothing>) {
    if let Some(part) = part {
        painted.insert(0, Primitive::PushTextSmoothing(part));
        painted.push(Primitive::PopTextSmoothing);
    }
}
