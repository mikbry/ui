#![forbid(unsafe_code)]
//! # mikui-runtime — portable application-tree substrate
//!
//! `mikui-runtime` is the *contract-implementation* layer beneath every mikui
//! binding (Rust, web, console, C, Python). It owns the concrete data
//! structures the bindings agree on:
//!
//! - [`AppTree`] — arena-backed scene graph indexed by [`NodeId`].
//! - [`Node`] / [`NodeKind`] — the runtime form of `View` / `Text` / `Button`
//!   plus a [`NodeKind::Custom`] slot the extension registry plugs into.
//! - [`Transform`] (#267) — a node's static rotation/scale/opacity,
//!   independent of any animation system. A component declares its part with
//!   [`AppTree::declare_transform`], which follows the view; a host animates
//!   its own with [`AppTree::set_rotation`]/[`AppTree::set_scale`]/
//!   [`AppTree::set_opacity`], which survives a run. The two are combined.
//! - [`ActionRegistry`] / [`ActionId`] — single-threaded callback table.
//!   Action closures are stored once, referenced by id everywhere else
//!   (so C and Python can register callbacks across the FFI boundary
//!   without smuggling Rust closures through it).
//! - [`StyleClass`] — utility-class strings and the [`ResolvedStyle`] they
//!   parse to.
//! - [`diff_keyed`] — minimal add/remove/reorder/update operations for a
//!   shuffled keyed child list (#268); pairs with [`AppTree::reorder_children`]
//!   to apply the result.
//! - [`Animation`] / [`advance`] (#425) — a backend-agnostic
//!   `{duration, oneshot, easing}` state-transition value type plus the
//!   per-tick driver with shared [reduced motion](set_reduced_motion), e.g.
//!   [`caret_blink`]/[`caret_visible`] for the caret-blink timer #351/#444
//!   used to hand-roll per backend.
//! - JSON snapshots (feature `snapshot`) — canonical, key-sorted
//!   serializations used by the parity tests to prove Rust, C, and Python
//!   constructions all produce the same tree.
//! - [`interact`] (#577) — a declarative, selector-based interaction
//!   driver: resolve a node by label/placeholder/class/id, then press its
//!   button / set its text field's value / focus it, entirely through
//!   text, with no OS-level input simulation or real display required.
//! - [`semantics`] (#68) — [`AccessRole`]/[`AccessAction`] and
//!   [`access_semantics`], the backend-neutral accessibility vocabulary
//!   every `NodeKind` (and `Custom`'s reserved `"a11y"` props key) derives
//!   role/name/action metadata from. See
//!   `docs/architecture/0016-backend-neutral-accessibility-tree.md`.
//!
//! ## Why a separate crate
//!
//! See ADR 0005 (`docs/architecture/0005-mkui-runtime-portable-substrate.md`).
//! Short version: `mikui-core` remains a pure-contract crate (per ADR 0001).
//! Storage, action plumbing, and class parsing are *implementation* details —
//! they belong in a crate every binding can depend on without dragging the
//! Component trait machinery along. Crucially the runtime types are
//! `repr(Rust)` value types with no backend dependencies (`grep` verified:
//! zero `wgpu::*`, `web_sys::*`, `crossterm::*`).
//!
//! ## Single-threaded by default
//!
//! [`ActionRegistry`] is intentionally *not* `Send + Sync`. Today mikui has no
//! multi-threaded runtime; making the registry thread-safe would force every
//! binding to thread `Send + Sync` bounds through closures that never cross
//! threads. The bound can be added later when a real concurrent runtime
//! arrives.

pub mod actions;
pub mod animation;
pub mod conversation;
pub mod diff;
pub mod icon;
pub mod interact;
pub mod props;
#[doc(hidden)]
pub mod reconcile;
pub mod rich_text;
pub mod semantics;
#[doc(hidden)]
pub mod source;
pub mod style;
pub mod tree;
pub mod view_geometry;

/// Run application code and keep its panic. With `panic=abort` there is nothing
/// to keep: the panic ends the program, and in the browser nothing may resume
/// the stopped instance.
#[doc(hidden)]
pub fn contain<R>(run: impl FnOnce() -> R) -> Result<R, String> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    catch_unwind(AssertUnwindSafe(run)).map_err(|payload| {
        let text = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a value that is not text".to_string());
        // The payload's destructor is application code too.
        if let Err(again) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
            std::mem::forget(again);
        }
        text
    })
}

#[cfg(feature = "snapshot")]
pub mod snapshot;

pub use actions::{ActionId, ActionRegistry, ActionValue, LocalAction, RuntimeCtx, RuntimeSignal};
pub use animation::{
    advance, advance_decorative, caret_blink, caret_visible, ease_in_quad, ease_out_quad, linear,
    reduced_motion, set_reduced_motion, Animation, Easing, CARET_BLINK_HALF_PERIOD_MS,
};
pub use diff::{diff_keyed, DiffOp};
pub use icon::{status_circles, status_document, IconDocument, IconImage};
pub use props::{
    ButtonDetails, ButtonIconPosition, ButtonSize, ButtonVariant, ButtonVariantParseError,
    ImageFit, ImageFitParseError, ImageFormat, TableCellKind, TableCellKindParseError,
    TableSectionKind, TableSectionKindParseError, TextVariant, TextVariantParseError,
};
pub use semantics::{
    access_semantics, custom_has_explicit_access_hint, declared_access_semantics,
    explicit_accessible_name, table_caption_name, tree_access_semantics, AccessAction,
    AccessChecked, AccessRole, AccessSemantics,
};
pub use style::{
    ClassParseError, ColorRole, ResolvedStyle, ResponsiveOverride, StateStyle, StyleClass,
    BREAKPOINT_MD_PX, BREAKPOINT_SM_PX,
};
pub use tree::{
    table_row_columns, AppTree, AspectRatioValue, ButtonProps, Direction, FieldOrientation,
    FieldSlot, HeldText, IconColor, IconLabel, IconProps, ImageProps, ImageSource, Node, NodeId,
    NodeKind, TextFieldKind, TextFieldProps, TextProps, TextureHandle, Transform, ViewProps,
    MAX_COL_SPAN,
};

pub mod windowed;
pub use windowed::WindowedRows;
