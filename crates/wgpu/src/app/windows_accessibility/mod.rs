//! HWND-specific half of the retained owner.
use super::retained_accessibility::{Admissions, Inbox, Owner, Providers, Surface};
use super::{WalkSnapshot, WgpuApp};
use mikui_a11y::native::{NativeAction, NativeNodeId, NativeSnapshot};

mod mapping;
mod subclass;
mod uia;
pub use uia::WindowsAccessibility;

#[cfg(test)]
mod mapping_tests;
