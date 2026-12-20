//! Elliptical-arc → cubic conversion. The geometry moved to `mikui-vector` (#1250);
//! this module re-exports it at its old path.

pub use mikui_vector::arc::{arc_to_cubics, CubicSegment};
