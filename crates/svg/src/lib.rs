#![forbid(unsafe_code)]
//! # mikui-svg — sanitized-subset SVG parser + `mikui-vector` lowering
//!
//! Renders host-supplied vector art (icons, portraits, ...) through
//! [`mikui_vector`], limited to a deliberately small, explicit SVG subset
//! (#201, extended by #326): shapes (`path circle ellipse rect line polyline
//! polygon g defs`), linear/radial gradients with stops (now with
//! `stop-opacity`), and the presentation attributes `fill stroke
//! stroke-width stroke-linecap stroke-linejoin fill-rule opacity transform`
//! (#1198 added the caps and joins). `fill`/`stroke` accept a
//! hex/`rgb()`/`rgba()` color, the full standard CSS named-color keyword
//! table (see [`color`]), or `currentColor`, which parses to
//! [`Paint::CurrentColor`] for the renderer to resolve (the `color` attribute
//! itself is outside the subset). Parsing is restricted to *exactly* that subset —
//! an element or attribute outside it is a typed [`SvgError`], never a
//! best-effort guess or a silent pass-through.
//!
//! This builds on the Slug/vector substrate (`mikui-vector`, #137-#143,
//! #157) already in flight for component rendering; this crate is
//! specifically the sanitized-subset *parser*, not the component-level
//! vector migration.
//!
//! ## Parsing libraries
//!
//! - **XML tokenization** goes entirely through [`roxmltree`] — no
//!   hand-rolled XML lexer anywhere in this crate.
//! - **Value parsing** (numbers, the `d` path-data grammar, `transform`
//!   functions, color) is hand-written against exactly the subset's
//!   grammar in [`number`], [`path_data`], [`arc`], [`transform`], and
//!   [`color`] — this crate depends on neither `svgtypes` nor `usvg` (see
//!   the workspace `deny.toml`'s `[bans]` list, which makes that a
//!   machine-enforced invariant, not just a convention).
//!
//! ## No code execution surface
//!
//! The subset has no `<script>`, no `<image>`/`<use>`/external `href`, no
//! `<style>`/CSS, and no DTD/entity expansion
//! (`roxmltree::ParsingOptions::allow_dtd` stays `false`, and [`parse_svg`]
//! additionally pre-screens for a literal `<!DOCTYPE` token). See
//! [`document`]'s module docs for the full list of what is rejected and why.
//!
//! ## What this crate does not do
//!
//! This crate only *parses* (XML walk, allowlist, value parsers). The data
//! types it produces — [`Color`], [`Gradient`], [`Paint`], [`Document`],
//! [`Shape`], [`ViewBox`] — live in `mikui-vector` (#1250) and are re-exported
//! here at their old paths. Rendering is handled by consumers such as
//! `mikui_vector2d_wgpu::svg_path_paints`.

pub mod arc;
pub mod color;
pub mod document;
pub mod error;
pub mod gradient;
pub mod icon;
pub mod number;
pub mod paint;
pub mod path_data;
pub mod transform;

pub use color::Color;
pub use document::{parse_svg, Document, Shape, ViewBox};
pub use error::SvgError;
pub use gradient::{Gradient, GradientKind, Stop};
pub use icon::{icon_document, read_icon_document, IconFileError};
pub use paint::Paint;
