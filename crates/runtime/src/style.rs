//! Class-string parser and the [`ResolvedStyle`] it produces.
//!
//! mikui uses Tailwind-shaped utility class strings (`"flex items-center px-4"`).
//! Until Sprint 4 the parser lived nowhere — `mikui-web` passed strings straight
//! to the DOM, the console backend ignored them, and `mikui-graphics` was about to
//! grow a third parallel implementation. The runtime now owns the parse so
//! every binding sees the same `ResolvedStyle`, and parity tests can compare
//! the resolved structure across Rust / C / Python construction.
//!
//! ## From an allowlist to scales (#269)
//!
//! The parser used to accept exactly 39 (then 44) literal tokens and reject
//! everything else — including the README's own `justify-center` example,
//! and any typo, with a hard panic at `Mikui::child`. #269 replaces that with:
//!
//! - **Scale-based matching** — a numeric utility (`gap-*`, `p-*`, `px-*`,
//!   `py-*`, `mb-*`, `mt-*`, `my-*`, `h-*`, `w-*`, `max-w-*` (#380), `space-x-*`,
//!   `space-y-*`) is valid for *any* non-negative integer suffix, not just
//!   the handful of literals the showcase happened to use. `justify-*` is
//!   valid for any value in a
//!   defined set (`start`/`center`/`between`/`end`/`around`/`evenly`), not
//!   just the two the showcase used.
//! - **State variants** — `hover:`/`focus:`/`disabled:`/`active:` prefix a
//!   normal color utility and resolve into a per-state override (cva-style
//!   composition) rather than being tolerated as an inert no-op. See
//!   [`StateStyle`] and [`ResolvedStyle::hover_colors`].
//! - **Non-panicking fallback** — a token that still matches nothing is
//!   dropped (logged, and counted in [`ResolvedStyle::unknown_count`])
//!   instead of failing the parse. Every *other* token on the same class
//!   string still resolves normally — `StyleClass::parse` no longer
//!   fails-fast on the first typo.
//!
//! ## Widths a parent resolves
//!
//! `max-w-xs` to `max-w-3xl` are Tailwind's container scale and set the
//! same [`ResolvedStyle::max_width`] as `max-w-N`, so the last of them wins.
//! `max-w-4xl` keeps its own field and the smaller cap applies.
//! `w-full` and `w-a/b` set [`ResolvedStyle::width_fraction`], not
//! `width`, which stays a length: the layout engine resolves the share once,
//! against the parent's inner width. The last width utility wins.
//! `size-N` sets width and height; a `w-*` or `h-*` utility wins over it for
//! its own side, whatever the order. Whole units only.
//! `aspect-video` makes the height follow the width of a `View` or a
//! `Skeleton`; the tree drops and counts it on any other node.
//!
//! `transition-colors` remains a documented no-op: it parses cleanly and
//! contributes nothing to `ResolvedStyle`, same as before #269. `sm:*`/
//! `md:*` were a no-op through #269 too, but #473 (below) moved them off
//! this list the same way #269 moved `hover:` etc. off it — they now
//! resolve structurally.
//!
//! ## Backend wiring of state variants (#294)
//!
//! `hover:`/`focus:`/`disabled:`/`active:` parse into [`StateStyle`] here,
//! but parsing is not consuming — each backend decides for itself whether
//! and how its own interaction-state signal feeds [`ResolvedStyle::hover_colors`]
//! / [`ResolvedStyle::disabled_colors`]:
//!
//! - **`mikui-console`** (#269) applies `hover_colors()` while a `Button` is
//!   the current keyboard selection — a terminal's closest equivalent to
//!   mouse hover — and (#294) `disabled_colors()` while a `Button` is
//!   disabled.
//! - **`mikui-graphics`** (#294) feeds its real pointer-hover `NodeId`
//!   (`crate::pointer::PointerState::hovered` in that crate) into the paint
//!   walker as host-side view state — see `crate::walker::WalkOptions::hovered_node`
//!   there, the same "not tree data" treatment #328 gave `ScrollArea`
//!   offsets — and applies `hover_colors()`/`disabled_colors()` in
//!   `render_button`, mirroring the console precedent above.
//! - **`mikui-web` needs no wiring at all.** `crates/web/src/render.rs`
//!   forwards `node.class.raw()` straight into `set_class_name` (it never
//!   consumes `ResolvedStyle`), so `hover:`/`focus:`/`disabled:`/`active:`
//!   classes already get real state-variant behavior for free from the
//!   browser's own `:hover`/`:focus`/`:disabled`/`:active` pseudo-classes
//!   plus a Tailwind build step — orthogonal to this parser. This is a
//!   **documentation-only closure**: there is nothing here for `mikui-web`
//!   to consume. One caveat worth tracking: a class recognised by *this*
//!   parser is not automatically real CSS — Tailwind's JIT still needs the
//!   literal class text somewhere under its `content` globs, or in its
//!   `safelist` (`examples/web-showcase/tailwind.config.js` today
//!   safelists `hover:bg-accent` etc. but not every `ResolvedStyle`-parsed
//!   state-variant/role pairing).
//!
//! ## `active:`/`focus:` backend wiring (#359)
//!
//! #294 shipped `hover:`/`disabled:` as the load-bearing minimum and left
//! `active:`/`focus:` undriven everywhere. #366 landed in between and gave
//! `mikui-graphics` a real "currently pressed" signal
//! (`crate::walker::WalkOptions::armed_node`) for an unrelated reason (the
//! built-in pressed look), which incidentally unblocked `active:` as a
//! mechanical copy of the `hover:` pattern rather than the "new design
//! model" #359 originally assumed it would need:
//!
//! - **`mikui-graphics`** applies `active_colors()` in `render_button` while
//!   `armed_node` names the button — taking precedence over the `hover:`
//!   override per #366's existing rule that a button can only be armed
//!   while the cursor is already over it.
//! - **`mikui-graphics`** applies `focus_colors()` in `render_text_field` while
//!   `AppTree::focused_text_field` (#312) names the field — the same
//!   "existing real state, just not yet read through `ResolvedStyle`" gap
//!   `hover:`/`disabled:` closed for `Button` in #294.
//!
//! Two scopes stay deferred, each for a concrete reason named in #359's
//! follow-up:
//!
//! - **`focus:` on a `Button`** needs an actual keyboard/gamepad
//!   focus-traversal model (Tab lands on a `Button`, not just a
//!   `TextField`) — tracked separately per #203; no such model exists in
//!   `mikui-graphics`'s live event loop today (confirmed: zero `KeyCode::Tab`
//!   handling in `crates/graphics/src/app.rs`, and `crate::input_router::InputRouter`'s
//!   own Tab-trap has zero live call sites outside its own tests).
//! - **`mikui-graphics` hover on a non-`Button` leaf** stays deferred because
//!   no non-`Button` node is hit-tested at all today — only `Button` and
//!   `TextField` push a `HitTestEntry` in `crate::walker`, so there is no
//!   `NodeId` a non-`Button` hover could ever observe. Widening hit-testing
//!   to a non-interactive node like `Card` is its own design question, not
//!   a mechanical copy of this pattern.
//!
//! ## `sm:`/`md:` responsive variants (#473)
//!
//! #437 threaded a real viewport width into `mikui-graphics`'s `WgpuTheme`, but
//! scoped it to `Input`'s font-size resolution only
//! (`WgpuTheme::input_for_viewport`) — it left this parser's own `sm:*`
//! documented no-op exactly as it was pre-#437, even though that no-op
//! covers every component, not just `Input` (see the `## From an allowlist
//! to scales (#269)` section above). This closes that gap the way #269
//! closed it for `hover:`/`focus:`/`disabled:`/`active:`: `sm:`/`md:` now
//! parse into [`ResponsiveOverride`] (see [`ResolvedStyle::sm`] /
//! [`ResolvedStyle::md`]) instead of being silently dropped, and
//! [`ResolvedStyle::at_viewport`] resolves the base style against them —
//! the general twin of `WgpuTheme::input_for_viewport`'s width-conditional
//! resolution, generalized from Input to any node.
//!
//! Breakpoints can override visibility, flex direction, numeric container
//! width and `gap-*`. Each property is optional so a later tier can keep an
//! earlier value.
//! Layout resolves these properties using the same viewport for intrinsic
//! measurement and final placement. Graphics uses it for visibility too.
//!
//! `mikui-console` has no real pixel viewport (a terminal's "width" is a
//! column count the showcase's breakpoints were never designed against),
//! so it stays genuinely unwired — same category as `focus:` on a
//! `Button` above. `mikui-web` needs nothing: `crates/web/src/render.rs`
//! already forwards `node.class.raw()` straight into `set_class_name`, so
//! `sm:`/`md:` get real CSS media-query behavior from the browser itself,
//! for free, the same documentation-only closure #294 gave it for
//! `hover:`/`focus:`/`disabled:`/`active:`.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fmt;

/// Raw utility-class string.
///
/// Parses lazily via [`StyleClass::parse`]; the unparsed form is preserved so
/// backends (notably web) that still forward classes to a native CSS engine
/// can do so without round-tripping through the typed form.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct StyleClass {
    raw: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    conversation: Option<crate::conversation::ConversationSlot>,
}

impl StyleClass {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(clippy::should_implement_trait)] // accepts `impl Into<String>`, not just `&str`
    pub fn from_str(s: impl Into<String>) -> Self {
        Self {
            raw: s.into(),
            ..Self::default()
        }
    }

    pub fn scrolls_horizontally(&self) -> bool {
        self.raw
            .split_whitespace()
            .any(|token| token == "overflow-x-auto")
    }

    pub fn conversation(&self) -> Option<crate::conversation::ConversationSlot> {
        self.conversation
    }

    pub fn with_conversation(mut self, slot: crate::conversation::ConversationSlot) -> Self {
        self.conversation = Some(slot);
        self
    }

    /// Raw class string in source order, whitespace-separated. Backends may
    /// forward this to a native CSS engine; parity tests compare parsed
    /// [`ResolvedStyle`] instead, so renderers are free to layer their own
    /// transformations on the raw form.
    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn is_empty(&self) -> bool {
        self.raw.trim().is_empty()
    }

    /// Overwrite the raw class string in place, reusing the existing
    /// buffer's capacity (`clear` + `push_str`) instead of allocating a
    /// fresh `String` — mirrors `AppTree::set_text`'s no-alloc-on-write
    /// discipline. Used by [`crate::tree::AppTree::set_class`], which
    /// compares against [`Self::raw`] *before* calling this, so this
    /// method itself never needs to check for a no-op.
    pub(crate) fn set_raw(&mut self, s: &str) {
        self.raw.clear();
        self.raw.push_str(s);
    }

    /// Parse every whitespace-separated token into a [`ResolvedStyle`].
    ///
    /// This never fails (#269): a token that matches nothing recognised is
    /// dropped — logged, and counted in [`ResolvedStyle::unknown_count`] —
    /// rather than aborting the parse, so one typo on a class string can no
    /// longer swallow every other utility on the same element. The `Result`
    /// return type is kept for source compatibility with callers that
    /// propagate `ClassParseError` from elsewhere (e.g. an unregistered
    /// component type).
    pub fn parse(&self) -> Result<ResolvedStyle, ClassParseError> {
        let mut resolved = ResolvedStyle::default();
        let mut margin_y = None;
        let mut size = None;
        let mut width_max = false;
        for token in self.raw.split_whitespace() {
            if let Some(n) = scale_suffix(token, "my-") {
                margin_y = Some(n);
            } else if let Some(n) = scale_suffix(token, "size-") {
                size = Some(n);
            } else {
                width_max |= token == "w-max";
                apply_token(token, &mut resolved);
            }
        }
        // `size-*` sets what no width or height utility does, in either order.
        if resolved.width_fraction.is_none() && !width_max {
            resolved.width = resolved.width.or(size);
        }
        if !resolved.height_auto {
            resolved.height = resolved.height.or(size);
        }
        // As in Tailwind's stylesheet, `mt-*` and `mb-*` win over `my-*` in
        // either order.
        if !resolved.mt_auto {
            resolved.margin_top = resolved.margin_top.or(margin_y);
        }
        resolved.margin_bottom = resolved.margin_bottom.or(margin_y);
        Ok(resolved)
    }
}

impl fmt::Display for StyleClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

/// Background/foreground delta applied by a state variant (`hover:`,
/// `focus:`, `disabled:`, `active:`) on top of a node's base colors.
///
/// Kept deliberately small — the showcase's state variants only ever swap
/// `bg-*`/`text-*` roles — rather than a full nested `ResolvedStyle`, so a
/// state override can't recursively carry its own state overrides.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct StateStyle {
    pub background: Option<ColorRole>,
    pub foreground: Option<ColorRole>,
}

/// Tailwind's default `sm:` breakpoint — `40rem` at the 16px root, i.e.
/// 640px. The same constant family #437's `WgpuTheme::INPUT_MD_BREAKPOINT_PX`
/// belongs to; that one stays wgpu-local (it's Input-specific, not general),
/// but both name the same Tailwind default.
pub const BREAKPOINT_SM_PX: f32 = 640.0;

/// Tailwind's default `md:` breakpoint — `48rem` at the 16px root, i.e.
/// 768px. #437 pinned this exact value as `WgpuTheme::INPUT_MD_BREAKPOINT_PX`
/// before this general mechanism existed; keep the two in sync if Tailwind's
/// own default ever changes.
pub const BREAKPOINT_MD_PX: f32 = 768.0;

/// Structural override applied by an `sm:`/`md:` width-conditional variant
/// on top of a node's base [`ResolvedStyle`] (#473) — see this module's
/// `## sm:/md: responsive variants` doc section for why the field set is
/// this small and why each field is optional.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ResponsiveOverride {
    /// Numeric container width in the same units as the base width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Explicit display override for a responsive flex container.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex: Option<bool>,
    /// `sm:hidden` (`Some(true)`) or a visible display utility like
    /// `sm:block` (`Some(false)`) — read by `mikui_layout::flex::is_visible`
    /// and `mikui-graphics`'s own paint-time hidden check.
    pub hidden: Option<bool>,
    /// `sm:flex-row` (`Some(false)`) or `sm:flex-col` (`Some(true)`) — main-
    /// axis direction override, read by `mikui_layout::flex::direction`.
    pub flex_column: Option<bool>,
    /// `sm:gap-*`, in the same units as the base gap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<u32>,
    /// The half step of `gap`; read only when `gap` is set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gap_half: bool,
}

impl ResponsiveOverride {
    /// Apply this override's `Some` fields onto `out`, leaving any `None`
    /// field of `self` untouched on `out`.
    fn apply(&self, out: &mut ResolvedStyle) {
        if let Some(width) = self.width {
            out.width = Some(width);
            out.width_fraction = None;
        }
        if let Some(flex) = self.flex {
            out.flex = flex;
        }
        if let Some(hidden) = self.hidden {
            out.hidden = hidden;
        }
        if let Some(flex_column) = self.flex_column {
            out.flex_column = flex_column;
        }
        if let Some(gap) = self.gap {
            out.gap = Some(gap);
            out.gap_half = self.gap_half;
        }
    }
}

/// A `leading-*` line height, as a multiple of the font size.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum Leading {
    None,
    Tight,
    Snug,
    Normal,
    Relaxed,
}

impl Leading {
    pub fn factor(self) -> f32 {
        match self {
            Self::None => 1.0,
            Self::Tight => 1.25,
            Self::Snug => 1.375,
            Self::Normal => 1.5,
            Self::Relaxed => 1.625,
        }
    }
}

/// Parsed structural view of a class string.
///
/// Every field is `Option` / `bool` / small numeric — the renderer reads
/// these without re-parsing the string. The shape is intentionally flat:
/// future tokens that introduce nested groups (e.g. responsive variants)
/// will extend the struct rather than nest it, so JSON snapshots stay
/// stable.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ResolvedStyle {
    /// `flex`. Container becomes a flex container.
    pub flex: bool,
    /// `flex-col`. Main axis switches to column.
    pub flex_column: bool,
    /// `flex-wrap`. Children wrap.
    pub flex_wrap: bool,
    /// `flex-1`. Item grows.
    pub flex_grow: bool,
    /// `items-center`. Cross-axis center alignment.
    pub items_center: bool,
    /// `justify-between`. Main-axis space-between distribution.
    pub justify_between: bool,
    /// `justify-center`. Main-axis centering (added for #63 — the README's
    /// own `justify-center` example previously hit `ClassParseError`, which
    /// `push_view_unchecked`'s FFI path (`alloc_node`'s
    /// `unwrap_or_default()`) swallows silently, dropping every other class
    /// on the same string with no panic and no error).
    pub justify_center: bool,
    /// `justify-around`. Main-axis space-around distribution (#295): each
    /// child gets equal space on both sides, so the gap between children
    /// ends up twice the gap at the row/column's own edges.
    pub justify_around: bool,
    /// `justify-evenly`. Main-axis space-evenly distribution (#295): every
    /// gap — including the two edges — is equal.
    pub justify_evenly: bool,
    /// `container` / `mx-auto`. Layout-container hints.
    pub container: bool,
    pub mx_auto: bool,
    pub mt_auto: bool,
    /// `hidden`. Element is removed from layout.
    pub hidden: bool,
    /// `shrink-0` (#374). Opts a `ScrollArea` out of its own column/row
    /// shrink-to-zero floor (`mikui-layout`'s `ChildPlan::shrink_to_zero`,
    /// #328): with this set, the area never shrinks below its own
    /// natural/explicit size when its flex siblings don't fit the
    /// available budget — same contract as a plain `View`/`Card` sibling
    /// already has, and the same semantic as the real Tailwind `shrink-0`
    /// utility. A no-op on any other node kind (every other container
    /// already never shrinks). Without it, a `ScrollArea` given an
    /// explicit `h-*` can be squeezed all the way to a zero-height,
    /// unreachable box by unshrinkable siblings in a short viewport — the
    /// pre-#374 default (no explicit height at all) accidentally avoided
    /// this by giving the area a large natural-height shrink budget to
    /// absorb the deficit from instead of hitting zero outright.
    pub shrink_0: bool,
    /// gap-* / space-x-* / space-y-* in tailwind half-rem units. Any
    /// non-negative integer scale value is accepted (#269), not just the
    /// literals the showcase happens to use.
    pub gap: Option<u32>,
    /// Half-step in addition to the integer gap scale (e.g. gap-2.5).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gap_half: bool,
    pub space_x: Option<u32>,
    /// A negative space-x utility overlaps adjacent inline children.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub space_x_negative: bool,
    pub space_y: Option<u32>,
    /// mb-* / mt-* / my-* — vertical margin in tailwind half-rem units.
    pub margin_bottom: Option<u32>,
    pub margin_top: Option<u32>,
    /// Padding in Tailwind quarter-rem units.
    pub padding: Option<u32>,
    pub padding_x: Option<u32>,
    pub padding_y: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding_top: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding_bottom: Option<u32>,
    /// h-* — height: `Some(n)` for h-N, `None` for h-auto (default).
    /// `height_auto = true` distinguishes `h-auto` from "not set".
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<u32>,

    pub height_auto: bool,
    /// w-* — explicit width in tailwind quarter-rem units (#380), same
    /// scale/convention as `gap-*`/`h-*`. `None` means content-driven
    /// (no explicit width class present).
    pub width: Option<u32>,
    /// `w-full` / `w-a/b`: a share of the parent's inner width, in
    /// sixtieths (60 is `w-full`). Never set together with `width`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_fraction: Option<u8>,
    /// `aspect-video`: a 16 / 9 box whose height follows its width.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aspect_video: bool,
    /// max-w-* — numeric max-width scale (#380), same units as `width`
    /// above. Generalizes beyond the single named `max_w_4xl` literal
    /// below; a container with both set is clamped to whichever is
    /// smaller (`flex::max_width_px`).
    pub max_width: Option<u32>,
    /// max-w-4xl — the one named limit with its own field.
    pub max_w_4xl: bool,
    /// Text size + weight + alignment.
    pub text_size: Option<TextSize>,
    pub font_medium: bool,
    /// `font-normal`: the regular weight, where a component has a heavier one
    /// of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub font_normal: bool,
    pub font_semibold: bool,
    pub font_bold: bool,
    /// `antialiased` / `subpixel-antialiased`, for the node and its children.
    /// `None` keeps what is around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_smoothing: Option<TextSmoothing>,
    pub text_center: bool,
    pub tracking_tight: bool,
    /// `text-[0.8rem]`: 12.8 px text. It has no line height of its own, so
    /// it keeps the ratio around it: `text_size` and `leading` still inherit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_rem_08: bool,
    /// Whether `leading-none` is the winning `leading-*` token.
    pub leading_none: bool,
    /// The winning `leading-*` token; read it through [`Self::leading_variant`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading: Option<Leading>,
    /// Borders. `border` is all-sides, `border_top` / `border_bottom` directional.
    pub border: bool,
    pub border_top: bool,
    pub border_bottom: bool,
    pub rounded_lg: bool,
    /// `rounded-full`. Corners as round as the box allows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rounded_full: bool,
    pub shadow_sm: bool,
    /// Color tokens — keep as `Option<ColorRole>` so renderers map to themed
    /// values, not raw hex.
    pub background: Option<ColorRole>,
    pub foreground: Option<ColorRole>,
    /// Raw count of Tier 2 (no-op) tokens encountered — `transition-colors`
    /// today (`sm:`/`md:` moved off this list in #473: they resolve into
    /// [`Self::sm`]/[`Self::md`] instead of being tolerated as inert). Lets
    /// parity tests assert that T2 was tolerated, not silently dropped.
    pub tier2_count: u32,
    /// Count of tokens that matched neither a literal, a scale pattern, nor
    /// a state-variant color — dropped rather than panicking (#269). A
    /// backend or test can check this to notice a typo without parsing
    /// stderr.
    pub unknown_count: u32,
    /// `hover:*` state-variant color override. `None` unless the class
    /// string carried at least one recognised `hover:` token.
    pub hover: Option<StateStyle>,
    /// `focus:*` state-variant color override.
    pub focus: Option<StateStyle>,
    /// `disabled:*` state-variant color override.
    pub disabled: Option<StateStyle>,
    /// `active:*` state-variant color override.
    pub active: Option<StateStyle>,
    /// `sm:*` width-conditional override (#473) — `None` unless the class
    /// string carried at least one recognised `sm:` token. See
    /// [`Self::at_viewport`].
    pub sm: Option<ResponsiveOverride>,
    /// `md:*` width-conditional override (#473) — `None` unless the class
    /// string carried at least one recognised `md:` token. See
    /// [`Self::at_viewport`].
    pub md: Option<ResponsiveOverride>,
}

impl ResolvedStyle {
    /// The requested line height, also honouring a style that only sets
    /// [`Self::leading_none`].
    pub fn leading_variant(&self) -> Option<Leading> {
        self.leading
            .or_else(|| self.leading_none.then_some(Leading::None))
    }

    /// Fill in what the node's own class leaves open, as CSS inheritance does.
    /// A size brings its paired line, so it also stops an inherited leading.
    pub(crate) fn inherit_text(&mut self, size: Option<TextSize>, leading: Option<Leading>) {
        if self.text_size.is_some() {
            return;
        }
        self.text_size = size;
        if let (None, Some(leading)) = (self.leading_variant(), leading) {
            set_leading(self, leading);
        }
    }

    /// Background/foreground override declared by a `hover:` state variant,
    /// if the class string carried one. `None` when no `hover:` token was
    /// present.
    ///
    /// A backend with no pointer device (e.g. `mikui-console`, a terminal)
    /// may treat its own equivalent interaction state — the current
    /// keyboard selection — as "hovered" and apply this override only while
    /// that state holds, rather than needing real mouse-hover tracking.
    pub fn hover_colors(&self) -> Option<(Option<ColorRole>, Option<ColorRole>)> {
        self.hover.as_ref().map(|h| (h.background, h.foreground))
    }

    /// Background/foreground override declared by a `disabled:` state
    /// variant, if the class string carried one. `None` when no
    /// `disabled:` token was present — see [`Self::hover_colors`], which
    /// this mirrors. A backend only consults this while its own `disabled`
    /// flag is already `true`; this method itself does not know whether
    /// the node is disabled (#294 — `mikui-graphics`'s `render_button` and
    /// `mikui-console`'s `button_styled_content` are its first consumers).
    pub fn disabled_colors(&self) -> Option<(Option<ColorRole>, Option<ColorRole>)> {
        self.disabled.as_ref().map(|d| (d.background, d.foreground))
    }

    /// Background/foreground override declared by an `active:` state
    /// variant, if the class string carried one. `None` when no `active:`
    /// token was present — see [`Self::hover_colors`], which this mirrors.
    /// A backend only consults this while its own "currently pressed"
    /// signal already holds; this method itself does not know whether the
    /// node is pressed (#359 — `mikui-graphics`'s `render_button`, reading
    /// `crate::walker::WalkOptions::armed_node` from #366, is its first
    /// consumer).
    pub fn active_colors(&self) -> Option<(Option<ColorRole>, Option<ColorRole>)> {
        self.active.as_ref().map(|a| (a.background, a.foreground))
    }

    /// Background/foreground override declared by a `focus:` state
    /// variant, if the class string carried one. `None` when no `focus:`
    /// token was present — see [`Self::hover_colors`], which this mirrors.
    /// A backend only consults this while its own "currently focused"
    /// signal already holds; this method itself does not know whether the
    /// node is focused (#359 — `mikui-graphics`'s `render_text_field`, reading
    /// `AppTree::focused_text_field` from #312, is its first consumer).
    pub fn focus_colors(&self) -> Option<(Option<ColorRole>, Option<ColorRole>)> {
        self.focus.as_ref().map(|f| (f.background, f.foreground))
    }

    /// This style as it resolves at `viewport_width_px` (#473) — the general
    /// twin of `WgpuTheme::input_for_viewport`'s width-conditional
    /// resolution (#437), generalized from `Input` to any node.
    ///
    /// Applies [`Self::sm`] at and above [`BREAKPOINT_SM_PX`], then
    /// [`Self::md`] at and above [`BREAKPOINT_MD_PX`] on top of whatever
    /// `sm:` already changed — fixed precedence regardless of token order
    /// in the source class string, mirroring real CSS: a `min-width` media
    /// query that also matches at a wider viewport doesn't get undone by a
    /// narrower one that matches too. Returns a borrowed `self` with no
    /// allocation when neither variant is present — the common case for
    /// every class string that carries no `sm:`/`md:` token at all.
    pub fn at_viewport(&self, viewport_width_px: f32) -> Cow<'_, ResolvedStyle> {
        if self.sm.is_none() && self.md.is_none() {
            return Cow::Borrowed(self);
        }
        let mut effective = self.clone();
        if viewport_width_px >= BREAKPOINT_SM_PX {
            if let Some(sm) = &self.sm {
                sm.apply(&mut effective);
            }
        }
        if viewport_width_px >= BREAKPOINT_MD_PX {
            if let Some(md) = &self.md {
                md.apply(&mut effective);
            }
        }
        Cow::Owned(effective)
    }
}

/// How heavy text is drawn, like CSS `-webkit-font-smoothing`.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum TextSmoothing {
    /// `auto`: the weight the system gives text. macOS widens glyphs by up to
    /// 0.6 device pixels, more for lighter colours; other systems draw the
    /// plain outline.
    #[default]
    Auto,
    /// `antialiased`: the plain outline.
    Antialiased,
}

/// Subset of Tailwind text-size scale used in the showcase.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Xs,
    Sm,
    Base,
    Xl,
    Xl2,
    Xl4,
    Lg,
    Xl3,
}

/// Theme-role color tokens — renderers map these to their palette.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum ColorRole {
    Card,
    CardForeground,
    Foreground,
    MutedForeground,
    Muted,
    MutedHalf,
    Transparent,
    Accent,
    AccentForeground,
    Destructive,
    /// The success status token (the status icon's `Ok` state). Set by
    /// `IconColor::Role`; no style class selects it.
    Success,
    /// The warning status token (the status icon's `Warn` state). Set by
    /// `IconColor::Role`; no style class selects it.
    Warning,
}

/// Parse failure surfaced by [`StyleClass::parse`]'s `Result` signature.
///
/// Since #269, an unrecognised *class* token no longer produces this error —
/// it is dropped instead (see [`ResolvedStyle::unknown_count`]). The one
/// remaining source is [`crate`]-external: `mikui-core`'s `LoweringRegistry`
/// reuses this type for "no handler registered for this component type",
/// an unrelated, genuinely fatal construction error.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClassParseError {
    /// No `LowerToTree` handler is registered for a component type. Carries
    /// a debug-formatted description of the offending type.
    UnknownToken(String),
}

impl fmt::Display for ClassParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownToken(t) => write!(
                f,
                "no LowerToTree handler registered for component type {t} — register it via \
                 `Mikui::register::<T>()` before calling `.child()`",
            ),
        }
    }
}

impl std::error::Error for ClassParseError {}

/// Defined value set for `justify-*` (#269 acceptance criterion: a scale
/// example). `center`/`between`/`around`/`evenly` resolve to a
/// `ResolvedStyle` field — `mikui-layout`'s flex engine implements
/// start/center/between/around/evenly (#295) — `start`/`end` do not: `start`
/// is already the implicit default and `end` has no engine support yet.
/// Every value here is still accepted as a *valid* utility rather than an
/// unknown token, which is the generalization the issue asks for.
const JUSTIFY_VALUES: &[&str] = &["start", "center", "between", "end", "around", "evenly"];

fn apply_token(token: &str, out: &mut ResolvedStyle) {
    // State variants — cva-style composition (#269). The suffix after the
    // prefix is itself a normal color utility; it resolves into a per-state
    // override rather than the base `ResolvedStyle`.
    if let Some(rest) = token.strip_prefix("hover:") {
        apply_state_variant(token, rest, &mut out.hover, &mut out.unknown_count);
        return;
    }
    if let Some(rest) = token.strip_prefix("focus:") {
        apply_state_variant(token, rest, &mut out.focus, &mut out.unknown_count);
        return;
    }
    if let Some(rest) = token.strip_prefix("disabled:") {
        apply_state_variant(token, rest, &mut out.disabled, &mut out.unknown_count);
        return;
    }
    if let Some(rest) = token.strip_prefix("active:") {
        apply_state_variant(token, rest, &mut out.active, &mut out.unknown_count);
        return;
    }

    // Responsive variants (#473) — a width-conditional twin of the state
    // variants above. The suffix resolves into a [`ResponsiveOverride`]
    // rather than the base `ResolvedStyle`; [`ResolvedStyle::at_viewport`]
    // applies it later, against a real viewport width a backend supplies.
    if let Some(rest) = token.strip_prefix("sm:") {
        apply_responsive_variant(token, rest, &mut out.sm, &mut out.unknown_count);
        return;
    }
    if let Some(rest) = token.strip_prefix("md:") {
        apply_responsive_variant(token, rest, &mut out.md, &mut out.unknown_count);
        return;
    }

    // Tier 2 — documented no-op tokens. Recognised so the parser does not
    // drop them as unknown; renderers (notably web) may still emit them as
    // raw CSS classes via `StyleClass::raw`.
    if matches!(
        token,
        "transition-colors"
            | "input-group"
            | "input-group-row"
            | "input-group-start"
            | "input-group-end"
            | "input-group-disabled"
            | "input-group-nova"
            | "select-trigger"
            | "select-content"
            | "select-viewport"
            | "select-group"
            | "select-label"
            | "select-item"
            | "select-item-text"
            | "select-item-check"
            | "select-separator"
            | "slider-root"
            | "slider-control"
            | "slider-track"
            | "slider-range"
            | "slider-thumb"
            | "h-full"
    ) {
        out.tier2_count += 1;
        return;
    }

    match token {
        "overflow-x-auto" => {}
        // Layout reads it from the class string.
        "w-max" => {}
        "flex" => out.flex = true,
        "flex-1" => out.flex_grow = true,
        "flex-col" => out.flex_column = true,
        "flex-wrap" => out.flex_wrap = true,
        "items-center" => out.items_center = true,
        "container" => out.container = true,
        "mx-auto" => out.mx_auto = true,
        "mt-auto" => out.mt_auto = true,
        "hidden" | "sr-only" => out.hidden = true,
        "shrink-0" => out.shrink_0 = true,
        "h-auto" => out.height_auto = true,
        "max-w-xs" => out.max_width = Some(80),
        "max-w-sm" => out.max_width = Some(96),
        "max-w-md" => out.max_width = Some(112),
        "max-w-lg" => out.max_width = Some(128),
        "max-w-xl" => out.max_width = Some(144),
        "max-w-2xl" => out.max_width = Some(168),
        "max-w-3xl" => out.max_width = Some(192),
        "max-w-4xl" => out.max_w_4xl = true,
        "w-full" => set_width_fraction(out, 60),
        "aspect-video" => out.aspect_video = true,
        "text-[0.8rem]" => out.text_rem_08 = true,
        "text-xs" => out.text_size = Some(TextSize::Xs),
        "text-sm" => out.text_size = Some(TextSize::Sm),
        "text-base" => out.text_size = Some(TextSize::Base),
        "text-lg" => out.text_size = Some(TextSize::Lg),
        "text-3xl" => out.text_size = Some(TextSize::Xl3),
        "text-xl" => out.text_size = Some(TextSize::Xl),
        "text-2xl" => out.text_size = Some(TextSize::Xl2),
        "text-4xl" => out.text_size = Some(TextSize::Xl4),
        "font-medium" => out.font_medium = true,
        "font-normal" => out.font_normal = true,
        "font-semibold" => out.font_semibold = true,
        "font-bold" => out.font_bold = true,
        "antialiased" => out.text_smoothing = Some(TextSmoothing::Antialiased),
        "subpixel-antialiased" => out.text_smoothing = Some(TextSmoothing::Auto),
        "text-center" => out.text_center = true,
        "tracking-tight" => out.tracking_tight = true,
        "leading-none" => set_leading(out, Leading::None),
        "leading-tight" => set_leading(out, Leading::Tight),
        "leading-snug" => set_leading(out, Leading::Snug),
        "leading-normal" => set_leading(out, Leading::Normal),
        "leading-relaxed" => set_leading(out, Leading::Relaxed),
        "border" => out.border = true,
        "border-b" => out.border_bottom = true,
        "border-t" => out.border_top = true,
        "rounded-lg" => out.rounded_lg = true,
        "rounded-full" => out.rounded_full = true,
        "bg-muted" => out.background = Some(ColorRole::Muted),
        "bg-muted/50" => out.background = Some(ColorRole::MutedHalf),
        "bg-transparent" => out.background = Some(ColorRole::Transparent),
        // Structural markers consumed by the DOM and terminal projections.
        "avatar"
        | "avatar-fallback"
        | "mikui-item-sm"
        | "mikui-item-outline"
        | "mikui-item-muted"
        | "mikui-item-body"
        | "mikui-item-art"
        | "mikui-item"
        | "mikui-item-group"
        | "mikui-item-separator"
        | "mikui-item-media"
        | "mikui-item-icon"
        | "mikui-item-image"
        | "mikui-item-content"
        | "mikui-item-title"
        | "mikui-item-description"
        | "mikui-item-actions"
        | "mikui-item-header"
        | "mikui-item-footer" => out.tier2_count += 1,
        "bg-card" => out.background = Some(ColorRole::Card),
        "text-card-foreground" => out.foreground = Some(ColorRole::CardForeground),
        "text-destructive" => out.foreground = Some(ColorRole::Destructive),
        "text-foreground" => out.foreground = Some(ColorRole::Foreground),
        "text-muted-foreground" => out.foreground = Some(ColorRole::MutedForeground),
        "bg-accent" => out.background = Some(ColorRole::Accent),
        "text-accent-foreground" => out.foreground = Some(ColorRole::AccentForeground),
        "shadow-sm" => out.shadow_sm = true,
        other => {
            if !try_apply_scale(other, out) {
                out.unknown_count += 1;
                eprintln!(
                    "mikui-runtime: unrecognized class token `{other}` — dropped; the \
                     element's other classes still apply (#269)"
                );
            }
        }
    }
}

fn set_leading(out: &mut ResolvedStyle, leading: Leading) {
    out.leading = Some(leading);
    out.leading_none = leading == Leading::None;
}

/// Resolve the suffix of a `hover:`/`focus:`/`disabled:`/`active:` token
/// into the given state slot. Unrecognised suffixes fall back to the same
/// non-panicking drop-and-log policy as a top-level unknown token.
fn apply_state_variant(
    full_token: &str,
    rest: &str,
    slot: &mut Option<StateStyle>,
    unknown_count: &mut u32,
) {
    let delta = match rest {
        "bg-card" => StateStyle {
            background: Some(ColorRole::Card),
            foreground: None,
        },
        "text-card-foreground" => StateStyle {
            background: None,
            foreground: Some(ColorRole::CardForeground),
        },
        "text-foreground" => StateStyle {
            background: None,
            foreground: Some(ColorRole::Foreground),
        },
        "text-muted-foreground" => StateStyle {
            background: None,
            foreground: Some(ColorRole::MutedForeground),
        },
        "bg-accent" => StateStyle {
            background: Some(ColorRole::Accent),
            foreground: None,
        },
        "text-accent-foreground" => StateStyle {
            background: None,
            foreground: Some(ColorRole::AccentForeground),
        },
        _ => {
            *unknown_count += 1;
            eprintln!(
                "mikui-runtime: unrecognized class token `{full_token}` — dropped; the \
                 element's other classes still apply (#269)"
            );
            return;
        }
    };
    let state = slot.get_or_insert_with(StateStyle::default);
    if delta.background.is_some() {
        state.background = delta.background;
    }
    if delta.foreground.is_some() {
        state.foreground = delta.foreground;
    }
}

/// Resolve the suffix of an `sm:`/`md:` token into the given responsive
/// slot (#473) — the width-conditional twin of [`apply_state_variant`]
/// above. Unrecognised suffixes fall back to the same non-panicking
/// drop-and-log policy as a top-level unknown token.
fn apply_responsive_variant(
    full_token: &str,
    rest: &str,
    slot: &mut Option<ResponsiveOverride>,
    unknown_count: &mut u32,
) {
    if let Some(width) = scale_suffix(rest, "w-") {
        slot.get_or_insert_with(ResponsiveOverride::default).width = Some(width);
        return;
    }
    if let Some((gap, half)) = gap_scale(rest) {
        let override_ = slot.get_or_insert_with(ResponsiveOverride::default);
        override_.gap = Some(gap);
        override_.gap_half = half;
        return;
    }
    let delta = match rest {
        "hidden" => ResponsiveOverride {
            hidden: Some(true),
            ..Default::default()
        },
        // A visible display utility cancels a base hidden class. Flex
        // also enables row layout when no base display was specified.
        "block" | "flex" => ResponsiveOverride {
            flex: (rest == "flex").then_some(true),
            hidden: Some(false),
            ..Default::default()
        },
        "flex-row" => ResponsiveOverride {
            flex_column: Some(false),
            ..Default::default()
        },
        "flex-col" => ResponsiveOverride {
            flex_column: Some(true),
            ..Default::default()
        },
        _ => {
            *unknown_count += 1;
            eprintln!(
                "mikui-runtime: unrecognized class token `{full_token}` — dropped; the \
                 element's other classes still apply (#269)"
            );
            return;
        }
    };
    let override_ = slot.get_or_insert_with(ResponsiveOverride::default);
    if delta.flex.is_some() {
        override_.flex = delta.flex;
    }
    if delta.hidden.is_some() {
        override_.hidden = delta.hidden;
    }
    if delta.flex_column.is_some() {
        override_.flex_column = delta.flex_column;
    }
}

/// Scale-based matching (#269): a token is valid if it matches a known
/// *pattern* rather than an exact string in a fixed list. Returns `false`
/// when nothing matches, so the caller can fall back to the unknown-token
/// policy.
fn try_apply_scale(token: &str, out: &mut ResolvedStyle) -> bool {
    if let Some(value) = token.strip_prefix("justify-") {
        return if JUSTIFY_VALUES.contains(&value) {
            match value {
                "center" => out.justify_center = true,
                "between" => out.justify_between = true,
                "around" => out.justify_around = true,
                "evenly" => out.justify_evenly = true,
                // start/end: a recognised scale value with no
                // resolved-field effect yet — start is already the implicit
                // default, and end has no engine support yet — valid, not
                // unknown.
                _ => {}
            }
            true
        } else {
            false
        };
    }

    if let Some((gap, half)) = gap_scale(token) {
        out.gap = Some(gap);
        out.gap_half = half;
        return true;
    }
    if let Some(n) = scale_suffix(token, "space-x-") {
        out.space_x = Some(n);
        out.space_x_negative = false;
        return true;
    }
    if let Some(n) = scale_suffix(token, "-space-x-") {
        out.space_x = Some(n);
        out.space_x_negative = true;
        return true;
    }
    if let Some(n) = scale_suffix(token, "space-y-") {
        out.space_y = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "mb-") {
        out.margin_bottom = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "mt-") {
        out.margin_top = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "px-") {
        out.padding_x = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "py-") {
        out.padding_y = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "pt-") {
        out.padding_top = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "pb-") {
        out.padding_bottom = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "p-") {
        out.padding = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "max-h-") {
        out.max_height = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "h-") {
        out.height = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "max-w-") {
        out.max_width = Some(n);
        return true;
    }
    if let Some(n) = scale_suffix(token, "w-") {
        out.width = Some(n);
        out.width_fraction = None;
        return true;
    }
    if let Some(sixtieths) = token.strip_prefix("w-").and_then(width_fraction) {
        set_width_fraction(out, sixtieths);
        return true;
    }

    false
}

/// `gap-N` or `gap-N.5`: the whole steps, and whether a half follows.
fn gap_scale(token: &str) -> Option<(u32, bool)> {
    let whole = token.strip_suffix(".5");
    let steps = scale_suffix(whole.unwrap_or(token), "gap-")?;
    Some((steps, whole.is_some()))
}

fn set_width_fraction(out: &mut ResolvedStyle, sixtieths: u8) {
    out.width_fraction = Some(sixtieths);
    out.width = None;
}

/// `a/b` in sixtieths, for the fractions Tailwind has.
fn width_fraction(value: &str) -> Option<u8> {
    let (part, whole) = value.split_once('/')?;
    let part: u8 = part.parse().ok()?;
    let whole: u8 = whole.parse().ok()?;
    (matches!(whole, 2..=6 | 12) && part > 0 && part < whole).then(|| 60 / whole * part)
}

/// `token.strip_prefix(prefix)` followed by a non-negative-integer parse —
/// the common shape behind every numeric scale (`gap-*`, `p-*`, `h-*`, …).
fn scale_suffix(token: &str, prefix: &str) -> Option<u32> {
    token.strip_prefix(prefix)?.parse::<u32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const T1_TOKENS: &[&str] = &[
        "flex",
        "flex-1",
        "flex-col",
        "flex-wrap",
        "items-center",
        "justify-between",
        "justify-center",
        "container",
        "mx-auto",
        "mt-auto",
        "hidden",
        "gap-4",
        "space-x-4",
        "space-y-8",
        "mb-4",
        "mb-6",
        "mb-12",
        "mt-2",
        "p-0",
        "p-6",
        "px-4",
        "py-6",
        "py-8",
        "h-16",
        "h-auto",
        "max-w-4xl",
        "text-sm",
        "text-xl",
        "text-2xl",
        "text-4xl",
        "font-semibold",
        "font-bold",
        "text-center",
        "tracking-tight",
        "leading-none",
        "border",
        "border-b",
        "border-t",
        "rounded-lg",
        "bg-card",
        "text-card-foreground",
        "text-foreground",
        "text-muted-foreground",
        "shadow-sm",
    ];

    #[test]
    fn t1_token_count_matches_acceptance_criterion() {
        // Acceptance criterion #5 names 39 Tier 1 tokens. Drifting from that
        // count means either the showcase grew a new token (add it to T1)
        // or we lost coverage (regression). #269 generalized *how* several
        // of these resolve (scale patterns instead of literal match arms),
        // but every one of them must still parse and still resolve — this
        // list, and the behavioral guarantee below, are unchanged.
        assert_eq!(
            T1_TOKENS.len(),
            44,
            "T1_TOKENS list above contains the 44 utility classes used in the showcase \
             (43 pre-#63, plus `justify-center` — the README's own example)"
        );
    }

    #[test]
    fn leading_tokens_are_known_and_the_last_one_wins() {
        for (token, leading) in [
            ("leading-none", Leading::None),
            ("leading-tight", Leading::Tight),
            ("leading-snug", Leading::Snug),
            ("leading-normal", Leading::Normal),
            ("leading-relaxed", Leading::Relaxed),
        ] {
            for class in [
                format!("{token} text-sm"),
                format!("leading-none leading-tight {token}"),
            ] {
                let style = StyleClass::from_str(class).parse().unwrap();
                assert_eq!(style.unknown_count, 0, "{token}");
                assert_eq!(style.leading, Some(leading));
                assert_eq!(style.leading_variant(), Some(leading));
                assert_eq!(style.leading_none, leading == Leading::None);
            }
        }
        assert_eq!(
            StyleClass::from_str("text-sm").parse().unwrap().leading,
            None
        );
        let flag_only = ResolvedStyle {
            leading_none: true,
            ..Default::default()
        };
        assert_eq!(flag_only.leading_variant(), Some(Leading::None));
    }

    #[test]
    fn typography_sizes_preserve_existing_tokens_and_last_size_wins() {
        for (class, size) in [
            ("text-sm", TextSize::Sm),
            ("text-lg", TextSize::Lg),
            ("text-xl", TextSize::Xl),
            ("text-2xl", TextSize::Xl2),
            ("text-3xl", TextSize::Xl3),
            ("text-4xl", TextSize::Xl4),
        ] {
            let style =
                StyleClass::from_str(format!("text-3xl text-sm {class} text-muted-foreground"))
                    .parse()
                    .unwrap();
            assert_eq!(style.text_size, Some(size));
            assert_eq!(style.unknown_count, 0);
        }
    }

    #[test]
    fn the_last_text_smoothing_class_wins() {
        use TextSmoothing::{Antialiased, Auto};

        for (class, smoothing) in [
            ("p-1", None),
            ("antialiased", Some(Antialiased)),
            ("subpixel-antialiased", Some(Auto)),
            ("subpixel-antialiased antialiased", Some(Antialiased)),
            ("antialiased subpixel-antialiased", Some(Auto)),
        ] {
            let style = StyleClass::from_str(class).parse().unwrap();
            assert_eq!(style.text_smoothing, smoothing, "{class}");
            assert_eq!(style.unknown_count, 0, "{class}");
        }
    }

    #[test]
    fn every_t1_token_parses() {
        for token in T1_TOKENS {
            let style = StyleClass::from_str(*token);
            let resolved = style.parse().unwrap_or_else(|e| {
                panic!("T1 token {token:?} failed to parse: {e}");
            });
            // Each T1 token must contribute at least one resolved field — a
            // no-op resolution would let an unknown class through silently.
            assert_ne!(
                resolved,
                ResolvedStyle::default(),
                "T1 token {token:?} parsed as default — it must set at least one field",
            );
            assert_eq!(
                resolved.unknown_count, 0,
                "T1 token {token:?} must not be counted as unknown",
            );
        }
    }

    #[test]
    fn t1_token_resolves_to_expected_field() {
        // Spot-check the typed mapping for the trickier tokens. The full
        // mapping is covered by the by-token table above plus the
        // round-trip property in `every_t1_token_parses`.
        let s = StyleClass::from_str("flex flex-col items-center");
        let r = s.parse().unwrap();
        assert!(r.flex);
        assert!(r.flex_column);
        assert!(r.items_center);

        let s = StyleClass::from_str("p-6 px-4 py-8 mb-4 mt-2");
        let r = s.parse().unwrap();
        assert_eq!(r.padding, Some(6));
        assert_eq!(r.padding_x, Some(4));
        assert_eq!(r.padding_y, Some(8));
        assert_eq!(r.margin_bottom, Some(4));
        assert_eq!(r.margin_top, Some(2));

        let s = StyleClass::from_str("text-4xl font-bold text-foreground");
        let r = s.parse().unwrap();
        assert_eq!(r.text_size, Some(TextSize::Xl4));
        assert!(r.font_bold);
        assert_eq!(r.foreground, Some(ColorRole::Foreground));

        // #440: `font-medium` must parse distinctly from `font-semibold`/
        // `font-bold` — it previously fell into `unknown_count` instead of
        // setting a dedicated field.
        let s = StyleClass::from_str("font-medium");
        let r = s.parse().unwrap();
        assert!(r.font_medium);
        assert!(!r.font_semibold);
        assert!(!r.font_bold);
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn readme_justify_center_example_parses_with_every_token_resolved() {
        // Regression for #63 acceptance criterion #7: the README's own
        // `"flex-1 items-center justify-center"` example (README.md's Rust /
        // C++ / C / Python quickstarts) must parse cleanly, and every token
        // on the string must resolve — not just the last one checked.
        let s = StyleClass::from_str("flex-1 items-center justify-center");
        let r = s.parse().unwrap();
        assert!(r.flex_grow);
        assert!(r.items_center);
        assert!(r.justify_center);
    }

    #[test]
    fn gap_and_padding_scales_accept_any_integer_not_just_the_showcase_literals() {
        // #269: `gap-4` isn't special-cased anymore — any `gap-{n}` is.
        let s = StyleClass::from_str("gap-7 p-13 mb-100 h-42 space-x-9 space-y-3");
        let r = s.parse().unwrap();
        assert_eq!(r.gap, Some(7));
        assert_eq!(r.padding, Some(13));
        assert_eq!(r.margin_bottom, Some(100));
        assert_eq!(r.height, Some(42));
        assert_eq!(r.space_x, Some(9));
        assert_eq!(r.space_y, Some(3));
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn my_sets_both_vertical_margins_and_yields_to_mt_and_mb() {
        let margins = |class: &str| {
            let r = StyleClass::from_str(class).parse().unwrap();
            assert_eq!(r.unknown_count, 0, "{class}");
            (r.margin_top, r.margin_bottom)
        };
        assert_eq!(margins("my-2"), (Some(2), Some(2)));
        assert_eq!(margins("my-2 my-3"), (Some(3), Some(3)));
        for class in ["my-2 mt-4", "mt-4 my-2"] {
            assert_eq!(margins(class), (Some(4), Some(2)), "{class}");
        }
        for class in ["my-2 mb-0", "mb-0 my-2"] {
            assert_eq!(margins(class), (Some(2), Some(0)), "{class}");
        }
        for class in ["my-2 mt-auto", "mt-auto my-2"] {
            assert_eq!(margins(class), (None, Some(2)), "{class}");
        }
    }

    #[test]
    fn width_and_max_width_scales_accept_any_integer() {
        // #380: `w-*`/`max-w-*` follow the same quarter-rem scale convention
        // as `gap-*`/`h-*` — any non-negative integer, not a fixed literal
        // set — and `max-w-4xl` keeps resolving as its own named literal
        // alongside the new numeric scale.
        let s = StyleClass::from_str("w-80 max-w-96 max-w-4xl");
        let r = s.parse().unwrap();
        assert_eq!(r.width, Some(80));
        assert_eq!(r.max_width, Some(96));
        assert!(r.max_w_4xl);
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn justify_value_set_accepts_values_beyond_center_and_between() {
        // #269's scale example: `justify-*` is valid for any value in a
        // defined set, not just the two literals the showcase used.
        // start/end are accepted (not unknown) even though `mikui-layout`
        // doesn't resolve them to a distinct field yet; around/evenly (#295)
        // now resolve to their own dedicated fields, same as center/between.
        for value in ["start", "end", "around", "evenly"] {
            let s = StyleClass::from_str(format!("justify-{value}"));
            let r = s.parse().unwrap();
            assert_eq!(
                r.unknown_count, 0,
                "justify-{value} must be a recognised scale value, not unknown",
            );
        }

        let r = StyleClass::from_str("justify-around").parse().unwrap();
        assert!(r.justify_around);
        let r = StyleClass::from_str("justify-evenly").parse().unwrap();
        assert!(r.justify_evenly);

        let r = StyleClass::from_str("justify-nonsense").parse().unwrap();
        assert_eq!(
            r.unknown_count, 1,
            "a value outside the defined set must still be dropped as unknown",
        );
    }

    #[test]
    fn t2_tokens_parse_but_do_not_change_resolved() {
        // Tier 2 — documented no-ops. Must parse cleanly and bump the
        // tier2_count counter so parity tests can assert tolerance.
        // `hover:*` moved off this list in #269, `sm:*`/`md:*` in #473 —
        // both now resolve structurally (see
        // `hover_state_variant_resolves_to_a_color_override` and
        // `sm_hidden_block_resolves_to_a_responsive_override` below) rather
        // than being tolerated as inert.
        let cases = ["transition-colors", "input-group"];
        for token in cases {
            let style = StyleClass::from_str(token);
            let resolved = style.parse().expect("T2 token must parse");
            assert_eq!(resolved.tier2_count, 1, "T2 token {token:?} not counted");
            assert_eq!(resolved.unknown_count, 0);
            // After zeroing the counter, the rest of ResolvedStyle must be
            // default — T2 contributes nothing to resolved structure.
            let mut zeroed = resolved.clone();
            zeroed.tier2_count = 0;
            assert_eq!(
                zeroed,
                ResolvedStyle::default(),
                "T2 token {token:?} altered resolved"
            );
        }
    }

    #[test]
    fn hover_state_variant_resolves_to_a_color_override() {
        // #269 acceptance criterion: at least one state variant is parsed
        // into structure a backend can apply conditionally (see
        // `mikui-console`'s selected-row rendering).
        let s = StyleClass::from_str("flex hover:bg-card hover:text-foreground");
        let r = s.parse().unwrap();
        assert!(r.flex, "a hover: token must not block its sibling tokens");
        assert_eq!(
            r.hover_colors(),
            Some((Some(ColorRole::Card), Some(ColorRole::Foreground))),
        );
        // The base (non-hover) colors are untouched by the state variant.
        assert_eq!(r.background, None);
        assert_eq!(r.foreground, None);
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn focus_disabled_active_variants_also_parse_structurally() {
        let s = StyleClass::from_str(
            "focus:text-foreground disabled:text-muted-foreground active:bg-card",
        );
        let r = s.parse().unwrap();
        assert_eq!(
            r.focus,
            Some(StateStyle {
                background: None,
                foreground: Some(ColorRole::Foreground),
            })
        );
        assert_eq!(
            r.disabled,
            Some(StateStyle {
                background: None,
                foreground: Some(ColorRole::MutedForeground),
            })
        );
        assert_eq!(
            r.active,
            Some(StateStyle {
                background: Some(ColorRole::Card),
                foreground: None,
            })
        );
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn sm_hidden_block_resolves_to_a_responsive_override() {
        // #473: the showcase header caption's real class string
        // (`examples/showcase-common/src/lib.rs`) — `hidden` as the base
        // (mobile-first) utility, `sm:block` overriding it at/above `sm:`.
        let s = StyleClass::from_str("hidden sm:block");
        let r = s.parse().unwrap();
        assert!(r.hidden, "the base `hidden` token must still resolve");
        assert_eq!(
            r.sm,
            Some(ResponsiveOverride {
                flex: None,
                width: None,
                hidden: Some(false),
                flex_column: None,
                ..Default::default()
            })
        );
        assert_eq!(r.md, None);
        assert_eq!(r.unknown_count, 0);
        assert_eq!(r.tier2_count, 0, "sm: no longer counts as Tier 2 (#473)");

        // Below `sm:`, the base `hidden` wins.
        assert!(r.at_viewport(BREAKPOINT_SM_PX - 0.01).hidden);
        // At and above `sm:`, the override wins.
        assert!(!r.at_viewport(BREAKPOINT_SM_PX).hidden);
        assert!(!r.at_viewport(1200.0).hidden);
    }

    #[test]
    fn responsive_flex_reveals_a_hidden_row_only_at_its_breakpoint() {
        let style = StyleClass::from_str("hidden md:flex flex-col md:flex-row")
            .parse()
            .unwrap();
        assert_eq!(style.unknown_count, 0);
        let narrow = style.at_viewport(BREAKPOINT_MD_PX - 1.);
        assert!(narrow.hidden && narrow.flex_column);
        let wide = style.at_viewport(BREAKPOINT_MD_PX);
        assert!(wide.flex && !wide.hidden && !wide.flex_column);
    }

    #[test]
    fn sm_flex_row_resolves_to_a_responsive_override() {
        // #473: the showcase footer's real class string — `flex-col` as
        // the base (mobile-first) direction, `sm:flex-row` overriding it
        // at/above `sm:`.
        let s = StyleClass::from_str("flex flex-col sm:flex-row");
        let r = s.parse().unwrap();
        assert!(r.flex_column);
        assert_eq!(
            r.sm,
            Some(ResponsiveOverride {
                flex: None,
                width: None,
                hidden: None,
                flex_column: Some(false),
                ..Default::default()
            })
        );

        assert!(r.at_viewport(BREAKPOINT_SM_PX - 0.01).flex_column);
        assert!(!r.at_viewport(BREAKPOINT_SM_PX).flex_column);
    }

    #[test]
    fn md_overrides_take_precedence_over_sm_above_the_md_breakpoint() {
        // A node carrying both `sm:` and `md:` overrides on the same
        // property: `md:` must win at/above its own breakpoint regardless
        // of which token came first in the source string — fixed cascade
        // precedence, not source order.
        let s = StyleClass::from_str("md:flex-row sm:flex-col flex");
        let r = s.parse().unwrap();

        // Below `sm:`: neither override applies, base `flex` (Row) stands.
        assert!(!r.at_viewport(BREAKPOINT_SM_PX - 0.01).flex_column);
        // At `sm:` but below `md:`: `sm:flex-col` applies.
        assert!(r.at_viewport(BREAKPOINT_SM_PX).flex_column);
        assert!(r.at_viewport(BREAKPOINT_MD_PX - 0.01).flex_column);
        // At/above `md:`: `md:flex-row` wins over `sm:flex-col`, even
        // though `md:` appeared first in the source string.
        assert!(!r.at_viewport(BREAKPOINT_MD_PX).flex_column);
        assert!(!r.at_viewport(2000.0).flex_column);
    }

    #[test]
    fn at_viewport_borrows_when_no_responsive_override_is_present() {
        // The common case — no `sm:`/`md:` token at all — must not clone.
        let r = StyleClass::from_str("flex items-center").parse().unwrap();
        assert!(matches!(
            r.at_viewport(1024.0),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn responsive_variant_with_unrecognised_suffix_is_dropped_not_panicking() {
        let s = StyleClass::from_str("sm:not-a-real-utility md:not-a-real-utility");
        let r = s.parse().unwrap();
        assert_eq!(r.sm, None);
        assert_eq!(r.md, None);
        assert_eq!(r.unknown_count, 2);
    }

    #[test]
    fn responsive_gap_overrides_the_base_gap_and_its_half_step() {
        let gap = |class: &str, width: f32| {
            let style = parsed(class);
            assert_eq!(style.unknown_count, 0, "{class}");
            let style = style.at_viewport(width);
            (style.gap, style.gap_half)
        };
        for (tier, from) in [("sm", BREAKPOINT_SM_PX), ("md", BREAKPOINT_MD_PX)] {
            let clears = format!("gap-2.5 {tier}:gap-4");
            assert_eq!(gap(&clears, from - 0.01), (Some(2), true));
            assert_eq!(gap(&clears, from), (Some(4), false));
            let sets = format!("gap-2 {tier}:gap-2.5");
            assert_eq!(gap(&sets, from - 0.01), (Some(2), false));
            assert_eq!(gap(&sets, from), (Some(2), true));
        }
        let both = "md:gap-4 sm:gap-2.5 gap-1";
        assert_eq!(gap(both, BREAKPOINT_SM_PX), (Some(2), true));
        assert_eq!(gap(both, BREAKPOINT_MD_PX), (Some(4), false));
        assert_eq!(
            gap("sm:gap-3 md:hidden", BREAKPOINT_MD_PX),
            (Some(3), false)
        );
        assert_eq!(
            gap("md:gap-2.5 md:gap-4", BREAKPOINT_MD_PX),
            (Some(4), false)
        );
    }

    #[test]
    fn responsive_gap_with_an_unknown_suffix_is_dropped() {
        let style = parsed("md:gap-px sm:gap-x-2 md:gap-1.25");
        assert_eq!((style.sm.as_ref(), style.md.as_ref()), (None, None));
        assert_eq!(style.unknown_count, 3);
    }

    #[test]
    fn accent_hover_variant_resolves_to_a_color_override() {
        // #352: showcase-common's GitHub button declares
        // `hover:bg-accent hover:text-accent-foreground` (a ghost/link
        // button's canonical hover feedback) — both tokens must resolve
        // rather than fall through to the unknown-token path.
        let s = StyleClass::from_str("hover:bg-accent hover:text-accent-foreground");
        let r = s.parse().unwrap();
        assert_eq!(
            r.hover_colors(),
            Some((Some(ColorRole::Accent), Some(ColorRole::AccentForeground))),
        );
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn accent_base_tokens_also_resolve() {
        // #352 acceptance criterion: `apply_token`'s base match arm (not
        // just the `hover:` suffix) recognizes `bg-accent` /
        // `text-accent-foreground` too.
        let s = StyleClass::from_str("bg-accent text-accent-foreground");
        let r = s.parse().unwrap();
        assert_eq!(r.background, Some(ColorRole::Accent));
        assert_eq!(r.foreground, Some(ColorRole::AccentForeground));
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn state_variant_with_unrecognised_suffix_is_dropped_not_panicking() {
        let s = StyleClass::from_str("hover:not-a-real-utility");
        let r = s.parse().unwrap();
        assert_eq!(r.hover, None);
        assert_eq!(r.unknown_count, 1);
    }

    fn parsed(class: &str) -> ResolvedStyle {
        StyleClass::from_str(class).parse().unwrap()
    }

    #[test]
    fn named_max_widths_follow_the_container_scale() {
        for (name, px) in [
            ("xs", 320),
            ("sm", 384),
            ("md", 448),
            ("lg", 512),
            ("xl", 576),
            ("2xl", 672),
            ("3xl", 768),
        ] {
            let style = parsed(&format!("max-w-{name}"));
            assert_eq!(style.max_width, Some(px / 4), "max-w-{name}");
            assert_eq!(style.unknown_count, 0);
        }
        assert_eq!(parsed("max-w-20 max-w-xs").max_width, Some(80));
        assert_eq!(parsed("max-w-xs max-w-20").max_width, Some(20));
        let both = parsed("max-w-4xl max-w-xs");
        assert!(both.max_w_4xl && both.max_width == Some(80));
    }

    #[test]
    fn size_sets_both_sides_and_yields_to_width_and_height() {
        let sides = |class: &str| {
            let style = StyleClass::from_str(class).parse().unwrap();
            (style.width, style.width_fraction, style.height)
        };
        // The units are the scale's, as for `w-` and `h-`.
        assert_eq!(sides("size-8"), (Some(8), None, Some(8)));
        assert_eq!(sides("size-4 size-8"), (Some(8), None, Some(8)));
        for class in ["size-8 w-4", "w-4 size-8"] {
            assert_eq!(sides(class), (Some(4), None, Some(8)), "{class}");
        }
        for class in ["size-8 h-4", "h-4 size-8"] {
            assert_eq!(sides(class), (Some(8), None, Some(4)), "{class}");
        }
        for class in ["w-full size-8", "size-8 w-full"] {
            assert_eq!(sides(class), (None, Some(60), Some(8)), "{class}");
        }
        for class in ["w-1/2 size-8", "size-8 w-1/2"] {
            assert_eq!(sides(class), (None, Some(30), Some(8)), "{class}");
        }
        for class in ["h-auto size-8", "size-8 h-auto"] {
            assert_eq!(sides(class), (Some(8), None, None), "{class}");
        }
        for class in ["w-max size-8", "size-8 w-max"] {
            assert_eq!(sides(class), (None, None, Some(8)), "{class}");
        }
        for class in ["size-3.5", "size-full", "size-"] {
            let style = StyleClass::from_str(class).parse().unwrap();
            assert_eq!((style.width, style.height), (None, None), "{class}");
            assert_eq!(style.unknown_count, 1, "{class}");
        }
    }

    #[test]
    fn width_fractions_and_aspect_video_parse() {
        for (token, sixtieths) in [
            ("w-full", 60),
            ("w-1/2", 30),
            ("w-1/3", 20),
            ("w-2/3", 40),
            ("w-3/4", 45),
            ("w-2/5", 24),
            ("w-5/6", 50),
            ("w-7/12", 35),
        ] {
            let style = parsed(token);
            assert_eq!(style.width_fraction, Some(sixtieths), "{token}");
            assert_eq!((style.width, style.unknown_count), (None, 0), "{token}");
        }
        let video = parsed("aspect-video");
        assert!(video.aspect_video && video.unknown_count == 0);
    }

    #[test]
    fn the_last_width_utility_wins() {
        let full = parsed("w-48 w-full");
        assert_eq!((full.width, full.width_fraction), (None, Some(60)));
        let fixed = parsed("w-full w-48");
        assert_eq!((fixed.width, fixed.width_fraction), (Some(48), None));

        let responsive = parsed("w-full sm:w-64");
        let narrow = responsive.at_viewport(BREAKPOINT_SM_PX - 1.0);
        assert_eq!((narrow.width, narrow.width_fraction), (None, Some(60)));
        let wide = responsive.at_viewport(BREAKPOINT_SM_PX);
        assert_eq!((wide.width, wide.width_fraction), (Some(64), None));
    }

    #[test]
    fn other_fractions_stay_unknown() {
        for token in ["w-1/7", "w-2/2", "w-3/2", "w-0/3", "w-1/0", "w-a/b"] {
            let style = parsed(token);
            assert_eq!(style.width_fraction, None, "{token}");
            assert_eq!(style.unknown_count, 1, "{token}");
        }
    }

    #[test]
    fn a_style_without_a_share_serializes_as_before() {
        let json = serde_json::to_string(&parsed("flex w-4")).unwrap();
        assert!(!json.contains("width_fraction") && !json.contains("aspect_video"));
        let json = serde_json::to_string(&parsed("w-full")).unwrap();
        assert!(json.contains("width_fraction"));
    }

    #[test]
    fn unknown_token_is_dropped_with_other_tokens_still_resolved() {
        // #269: the single highest-priority change. An unrecognized token
        // no longer fails the parse — it's dropped (counted), and every
        // other token on the same string still resolves, regardless of
        // whether it comes before or after the unknown one.
        let s = StyleClass::from_str("flex definitely-not-a-known-utility items-center");
        let r = s
            .parse()
            .expect("parse must never fail on an unknown token");
        assert!(r.flex, "token before the unknown one must still resolve");
        assert!(
            r.items_center,
            "token after the unknown one must still resolve"
        );
        assert_eq!(r.unknown_count, 1);
    }

    #[test]
    fn multiple_unknown_tokens_are_each_counted() {
        let s = StyleClass::from_str("nope-one flex nope-two nope-three");
        let r = s.parse().unwrap();
        assert!(r.flex);
        assert_eq!(r.unknown_count, 3);
    }

    #[test]
    fn shrink_0_resolves_and_is_not_unknown() {
        // #374: opts a `ScrollArea` out of `mikui-layout`'s shrink-to-zero
        // floor — see `ResolvedStyle::shrink_0`'s own doc.
        let r = StyleClass::from_str("h-48 shrink-0").parse().unwrap();
        assert!(r.shrink_0);
        assert_eq!(r.height, Some(48));
        assert_eq!(r.unknown_count, 0);
    }

    #[test]
    fn empty_string_parses_to_default() {
        let resolved = StyleClass::from_str("").parse().unwrap();
        assert_eq!(resolved, ResolvedStyle::default());

        let resolved = StyleClass::from_str("   \t  ").parse().unwrap();
        assert_eq!(resolved, ResolvedStyle::default());
    }
}
