//! `AppTree` and its slot-arena nodes.
//!
//! The tree is a single shared substrate every binding builds into:
//!
//! - **Rust** — the ergonomic `mikui_core::components` builder lowers into
//!   the tree behind the scenes via [`AppTree::push_view`] /
//!   [`AppTree::push_text`] / [`AppTree::push_button`].
//! - **C** — `mikui_c` exposes opaque handles for the app and node-id; FFI
//!   functions like `mikui_app_view_child(parent, "class")` mutate the tree
//!   in place.
//! - **Python** — `mikui_py` mirrors the C shape with `app.view_child(parent,
//!   class)` etc. on the same `AppTree`.
//!
//! Construction across all three frontends produces byte-identical JSON
//! snapshots (see [`crate::snapshot`]); that's the parity gate.

use serde::{Deserialize, Serialize};

use crate::actions::{ActionId, ActionRegistry, ActionValue, RuntimeCtx};
use crate::props::{
    ButtonVariant, ImageFit, ImageFormat, TableCellKind, TableSectionKind, TextVariant,
};
use crate::style::{ClassParseError, ColorRole, Leading, ResolvedStyle, StyleClass, TextSize};

/// Opaque handle to a node in the [`AppTree`].
///
/// The `(index, generation)` pair guards against use-after-free: removing a
/// node bumps the slot's generation, so a later lookup with the stale id
/// returns `None` instead of accidentally touching a recycled node (Codex
/// round-7 anti-pattern guard).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Build a `NodeId` from raw parts — used by FFI shims that need to
    /// reconstruct the handle from two `u32`s passed across the boundary.
    pub fn from_raw(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }
}

/// Static per-node transform (#267) — rotation, scale, and opacity set
/// directly on a node, independent of any animation system. The primitive
/// `#202`'s tweens animate (once written) rather than a separate value: a
/// host driving this every frame (a needle-style indicator with no
/// animation curve, just a value set from live state) writes it directly
/// through [`AppTree::set_rotation`] / [`AppTree::set_scale`] /
/// [`AppTree::set_opacity`], the same no-op-on-equal, no-per-frame-
/// allocation contract as every other `#177` setter.
///
/// `rotation` is radians, clockwise-positive (screen-space y-down, matching
/// `mikui_layout`'s coordinate system) around the node's own laid-out rect
/// center — there is no separate pivot field (CSS's `transform-origin`
/// equivalent); every renderer anchors to the rect center. `scale` is a
/// uniform factor around that same center (`1.0` is identity; `0.0` is a
/// legitimate scale-to-nothing tween endpoint, not rejected). `opacity` is
/// an alpha multiplier, clamped to `[0.0, 1.0]` by the setters.
///
/// What a component declares and what a host animates are two parts, kept
/// apart. A component declares with [`AppTree::declare_transform`], and that
/// follows the view from run to run. A host animates with
/// [`AppTree::set_rotation`], [`AppTree::set_scale`] and
/// [`AppTree::set_opacity`], and that survives a run. [`Node::transform`] is
/// what is drawn: rotations added, scales multiplied, opacities multiplied.
///
/// Manual `PartialEq`/`Eq` (bitwise, via `f32::to_bits`) rather than derived
/// — `f32` has no `Eq` impl, and [`Node`] needs to keep deriving it (every
/// other runtime value type does, and dropping it would be a public-API
/// break on the contract crate for a convenience most callers don't
/// exercise). The setters normalize `-0.0` to `0.0` and reject non-finite
/// input before this ever sees a value, so bitwise comparison never
/// disagrees with the value-level equality a caller expects.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub rotation: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Transform {
    /// `true` for the all-defaults value every node starts with — used by
    /// the setters' no-op check and by [`crate::snapshot::NodeSnapshot`] to
    /// skip serializing a node that never had a transform applied, so a
    /// pre-#267 snapshot stays byte-identical to today's (the issue #51
    /// cross-binding parity gate).
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }
}

/// The two parts of a node's drawn transform. Kept only while a component
/// declares something; without it `Node::transform` is the host's part.
#[derive(Clone, Copy, Debug)]
struct TransformParts {
    declared: Transform,
    animated: Transform,
}

impl TransformParts {
    fn drawn(&self) -> Transform {
        // Large finite parts can overflow to infinity.
        let finite = |value: f32| {
            let value = value.clamp(f32::MIN, f32::MAX);
            if value == 0.0 {
                0.0
            } else {
                value
            }
        };
        let Self { declared, animated } = self;
        Transform {
            rotation: finite(declared.rotation + animated.rotation),
            scale: finite(declared.scale * animated.scale),
            opacity: finite(declared.opacity * animated.opacity),
        }
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            rotation: 0.0,
            scale: 1.0,
            opacity: 1.0,
        }
    }
}

impl PartialEq for Transform {
    fn eq(&self, other: &Self) -> bool {
        self.rotation.to_bits() == other.rotation.to_bits()
            && self.scale.to_bits() == other.scale.to_bits()
            && self.opacity.to_bits() == other.opacity.to_bits()
    }
}

impl Eq for Transform {}

/// One node in the tree. `kind` carries variant-specific data; `class` +
/// `resolved` carry the layout/style projection; `transform` carries the
/// `#267` rotation/scale/opacity primitive, independent of both. It is what is
/// drawn; write it through the setters of [`AppTree`], which keep its parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub kind: NodeKind,
    pub class: StyleClass,
    pub resolved: ResolvedStyle,
    #[serde(default)]
    pub transform: Transform,
}

/// Layout of the label and control within a Field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldOrientation {
    #[default]
    Vertical,
    Horizontal,
    /// Stack below the medium container breakpoint (28rem).
    Responsive,
}

/// Semantic parts of the shared Field composition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldSlot {
    Set {
        disabled: bool,
    },
    Legend {
        compact: bool,
    },
    Group,
    Field {
        orientation: FieldOrientation,
        automatic_id: bool,
        disabled: bool,
        /// Effective state: declared invalidity or any validation message.
        invalid: bool,
        /// Invalidity the caller declared on the Field or its control, kept
        /// so clearing validation messages restores it.
        declared_invalid: bool,
        /// The control must be filled in. Independent of invalidity.
        required: bool,
    },
    Content,
    Control,
    Label,
    Title,
    Description,
    Error,
    ErrorList,
    Message,
    Separator,
}

/// The variant payload stored on a [`Node`].
///
/// `Root` is a synthetic top-level container the tree always carries —
/// keeping it explicit means every real node has a parent and the JSON
/// snapshot has a single deterministic entry point.
///
/// `Custom` is the registry-style extension slot: the binding stores a
/// type name + an opaque `serde_json::Value` of properties. The renderer
/// dispatches by `type_name`. The Sprint 4 `TestWidget` extension proof
/// uses this slot (see the parity test suite).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeKind {
    Root,
    View(ViewProps),
    Text(TextProps),
    Button(ButtonProps),
    /// A flex container with themed "card" chrome (bg/border/rounded
    /// corners), rendered by every backend through its own native
    /// surface primitive rather than through `mikui-graphics`'s `bg-card`
    /// class-sniffing escape hatch (#270 — the first component promoted
    /// beyond `Button` per ADR 0015). Carries no intrinsic data of its
    /// own, same as [`ViewProps`] — the chrome itself comes from each
    /// backend's theme, not from a field here.
    Card(CardProps),
    /// A single-line editable text input (#312) — promoted from
    /// `mikui-graphics`'s wgpu-local `components::text_field`/`TextEditState`
    /// (#185) into the shared contract, following the same promotion
    /// pattern `Card` proved (#270/#301, ADR 0015). `TextEditState` itself
    /// later made the same move, into `mikui-core::headless` (#449).
    /// Every backend renders this props type through its own native
    /// text-entry primitive (`mikui-web`: a real `<input>`; `mikui-graphics`:
    /// the existing caret/selection chrome; `mikui-console`: a bracketed
    /// row with its own caret, #449) rather than `mikui-graphics` staying the
    /// sole owner of the component's existence.
    TextField(TextFieldProps),
    /// Source from either a GPU texture already in VRAM (host-supplied
    /// handle) or decoded image bytes (PNG/WebP, #196). A leaf — measured by
    /// [`ImageProps::width`]/[`ImageProps::height`], never a children
    /// container. Corner radius/clip is the same "comes from each backend's
    /// own theme" story as [`Card`](NodeKind::Card)'s chrome, so it is not a
    /// field here either.
    Image(ImageProps),
    /// A square vector icon drawn from parsed vector data (#1199, #1250). A leaf — measured
    /// by [`IconProps::size`] on both axes, never a children container. Every
    /// renderer implements it: Graphics draws vector paths, Web an inline
    /// `<svg>`, Console the [`IconProps::fallback`] glyph.
    Icon(IconProps),
    /// A viewport-clipping container (#328) — promoted from `mikui-graphics`'s
    /// wgpu-local `components::scroll_area`/`scrollbar` (#194) into the
    /// shared contract, following the same promotion pattern `Card`/
    /// `TextField`/`Image` proved (ADR 0015). Unlike a `View`/`Card`
    /// column, a `ScrollArea`'s children always lay out at their own
    /// natural (unbounded) height regardless of this box's own height
    /// budget — that budget clamps only the box itself, so content taller
    /// than the box becomes overflow for the box to show/scroll, not
    /// something to compress. Carries no intrinsic data of its own, same
    /// as [`ViewProps`]/[`CardProps`] — scroll *offset* is deliberately
    /// not tree state: it's transient per-frame view state each backend
    /// owns on its own side (`mikui-graphics`'s existing `ScrollState`, a
    /// browser's native `overflow-y: auto`), not something every binding
    /// needs to round-trip. Interactive wheel/drag/keyboard/gamepad input
    /// on the *promoted* component (`ScrollState` itself already supports
    /// all four per #194) is deferred — see issue #328's PR for the
    /// tracking follow-up.
    ScrollArea(ScrollAreaProps),
    /// A table's root (#274) — promoted from nothing (this component had no
    /// prior `mikui-graphics`-local existence at all, unlike `Card`/`ScrollArea`/
    /// `TextField`) following the same checklist ADR 0015 lays out. A flex
    /// container, dispatched identically to `View`/`Card` in `mkui-layout`
    /// (block-stacking its [`NodeKind::TableSection`] children top to
    /// bottom) — there is no bespoke table-layout pass; see this variant's
    /// own module docs (`crates/core/src/components/table.rs`) for how
    /// column width is actually achieved. Carries no intrinsic data, same
    /// reason [`CardProps`] doesn't: chrome (border, caption text sizing)
    /// comes from each backend's own theme/recipe.
    Table(TableProps),
    /// One of a [`NodeKind::Table`]'s `<thead>`/`<tbody>`/`<tfoot>`-shaped
    /// sections (#274), tagged by [`TableSectionKind`] so a backend (and
    /// `mikui-web`'s real DOM emission) knows which semantic element and
    /// default chrome (a header's bottom border, a footer's muted fill) to
    /// use. A container, holding [`NodeKind::TableRow`] children, dispatched
    /// identically to `View` in `mkui-layout`.
    TableSection(TableSectionProps),
    /// A single row within a [`NodeKind::TableSection`] (#274) — a container
    /// holding [`NodeKind::TableCell`] children, laid out as a flex **row**
    /// (its `mikui-core` builder seeds the class string with `flex` by
    /// default, the same "block flow vs. row" switch every other container
    /// already keys off — see `crates/layout/src/flex.rs`'s module docs).
    /// Carries no intrinsic data — row striping/hover chrome is CSS-only on
    /// every backend that has CSS, and host-driven selection state (shadcn's
    /// `data-state="selected"`) is out of this issue's scope.
    TableRow(TableRowProps),
    /// A single cell within a [`NodeKind::TableRow`] (#274) — a container
    /// whose children are **arbitrary** component nodes (the issue's own
    /// "cell content as arbitrary child nodes, not just strings" framing),
    /// not a string field the way [`ButtonProps::label`] is. `header`
    /// mirrors shadcn/ui's distinct `TableHead`/`TableCell` components (`<th
    /// scope="col">` vs `<td>`) — set by the cell itself, not derived from
    /// which section it happens to sit in, matching how the two are
    /// genuinely different component calls in React.
    TableCell(TableCellProps),
    /// A [`NodeKind::Table`]'s caption, its first child and no section. Its
    /// children are arbitrary component nodes.
    TableCaption(TableCaptionProps),
    /// Extension slot. `type_name` identifies the component (`"test_widget"`,
    /// `"separator"`, …) and `props` is a renderer-readable JSON payload.
    Custom {
        type_name: String,
        props: serde_json::Value,
    },
}

/// Inline flow, independent of the flex axis or the script of any string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Ltr,
    Rtl,
}

impl Direction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
        }
    }
}

/// Payload for an ordinary layout container or a width-driven ratio frame.
/// Ratio frames contain a content View positioned to fill the frame, matching
/// the shadcn/Radix wrapper. Content cannot determine the frame's height.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewProps {
    /// Width-driven frame; descendants do not contribute to its height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<AspectRatioValue>,
    /// Connected Button children. An empty label denotes an unnamed group.
    /// The flex direction determines which edges join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button_group: Option<String>,
}

/// Positive width:height parts, valid even when deserialized from a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AspectRatioValue {
    pub width: std::num::NonZeroU32,
    pub height: std::num::NonZeroU32,
}

impl AspectRatioValue {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Some(Self {
            width: std::num::NonZeroU32::new(width)?,
            height: std::num::NonZeroU32::new(height)?,
        })
    }

    pub fn height_for_width(self, width: f32) -> f32 {
        width.max(0.0) * (self.height.get() as f32 / self.width.get() as f32)
    }
}

/// Payload for a `Card` node — a flex container with themed surface chrome.
/// Empty for the same reason [`ViewProps`] is: every backend's card chrome
/// (fill, border, corner radius) comes from its own theme, not from a field
/// on the node. Kept as a distinct (non-empty-tuple) struct, rather than
/// reusing `ViewProps`, so a future card-specific prop (e.g. a `selected`
/// state) can be added without a breaking `NodeKind` shape change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardProps {}

/// Payload for a `ScrollArea` node (#328). Empty for the same reason
/// [`CardProps`] is: a backend's scrollbar chrome and scroll offset are
/// its own transient view state, not tree-shared data — see
/// [`NodeKind::ScrollArea`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollAreaProps {}

/// Payload for a `Table` node (#274). Empty for the same reason
/// [`CardProps`] is — see [`NodeKind::Table`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableProps {}

/// Payload for a `TableCaption` node — see [`NodeKind::TableCaption`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCaptionProps {}

/// Payload for a `TableSection` node (#274) — see [`NodeKind::TableSection`].
/// Not `Default` (unlike `CardProps`/`ScrollAreaProps`): there is no
/// sensible default section, so every caller must say which one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSectionProps {
    pub kind: TableSectionKind,
}

/// Payload for a `TableRow` node (#274). Empty for the same reason
/// [`CardProps`] is — see [`NodeKind::TableRow`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRowProps {}

/// Payload for a `TableCell` node (#274) — see [`NodeKind::TableCell`].
/// `kind` replaced a plain `header: bool` in review round 2: a bool could
/// only ever say "column header or not", with no way to represent a row
/// header (`<th scope="row">`) even though this module's own doc always
/// documented that use case — see [`TableCellKind`]'s own doc.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCellProps {
    #[serde(default)]
    pub kind: TableCellKind,
    /// The columns the cell takes, from 1 to [`MAX_COL_SPAN`].
    #[serde(default = "one_column")]
    pub col_span: u16,
}

/// The most columns a cell takes, as in a browser.
pub const MAX_COL_SPAN: u16 = 1000;

fn one_column() -> u16 {
    1
}

impl Default for TableCellProps {
    fn default() -> Self {
        Self {
            kind: TableCellKind::default(),
            col_span: one_column(),
        }
    }
}

/// Each cell of a row with its first column and its number of columns. `cells`
/// are the row's cells that take part, in order.
pub fn table_row_columns<'a>(
    tree: &'a AppTree,
    cells: &'a [NodeId],
) -> impl Iterator<Item = (NodeId, usize, usize)> + 'a {
    cells.iter().scan(0, move |next, &cell| {
        let span = match tree.get(cell).map(|node| &node.kind) {
            Some(NodeKind::TableCell(props)) => props.col_span.clamp(1, MAX_COL_SPAN).into(),
            _ => 1,
        };
        let first = *next;
        *next += span;
        Some((cell, first, span))
    })
}

impl TableCellProps {
    /// `true` for either header kind — see [`TableCellKind::is_header`].
    pub fn is_header(&self) -> bool {
        self.kind.is_header()
    }
}

/// Payload for a `TextField` node (#312): a single-line editable text
/// input.
///
/// `caret`/`anchor` are byte offsets into `value`, always on a UTF-8 char
/// boundary — the same representation `mikui_core::headless::
/// TextEditState` (#185, promoted from `mikui-graphics` in #449) already uses
/// internally. Kept directional (an `anchor` rather than a
/// normalized `(start, end)` selection) so an extend-selection gesture
/// (Shift+Left/Right, or a native `<input>`'s `selectionDirection`) can
/// round-trip through the tree without losing which end is the moving one.
/// `anchor == None` means no selection; an `anchor` equal to `caret`
/// collapses to no visible selection too, same as `TextEditState`.
///
/// Clipboard contents and IME composition state are deliberately absent:
/// the issue scopes those as "platform concerns each backend implements
/// against its own primitives, not shared state" — only the *result* of
/// an edit (the new `value`/`caret`/`anchor`) crosses into the shared
/// contract. `NodeKind` derives `Eq`, ruling out a raw float the same way
/// `CardProps`/`ButtonProps` already do — nothing here needs one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFieldKind {
    #[default]
    Text,
    Email,
    Password,
    Time,
    Search,
    Url,
    Tel,
    /// A number. Typed and pasted text loses what a browser's number input
    /// refuses (see [`AppTree::number_edit`]).
    ///
    /// In the DOM the browser does the work: while the text is not a number,
    /// no change is reported and the application keeps its last value. The
    /// canvas and native windows hold and report the text as typed, such as
    /// `1-` or `1,5`, and have no step arrows or keys.
    Number,
    /// Selection is owned by a platform picker. Hosts must never assign a file path.
    File,
}

/// Serialization round trips the user's value, a password's included.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextFieldProps {
    pub value: String,
    #[serde(default)]
    pub kind: TextFieldKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub placeholder: String,
    pub caret: usize,
    #[serde(default)]
    pub anchor: Option<usize>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub invalid: bool,
    /// HTML `id` attribute for the rendered `<input>` (#405) — how a
    /// `<label for="...">` associates with this field, and how
    /// autofill/test automation targets it reliably. This is the same
    /// value `mikui-core`'s `TextField::id(...)` builder sets and that
    /// `TextField`'s `Component::id()` override returns (#564) — one
    /// value, not two separate concepts. `None` renders no `id` attribute
    /// at all (`mikui-web`'s `render_text_field` never calls `set_id`).
    /// The retained accessibility tree uses the same token to resolve
    /// the field's name from included labels.
    #[serde(default)]
    pub id: Option<String>,
}

impl TextFieldProps {
    /// Value suitable for presentation without disclosing password glyphs.
    pub fn display_value(&self) -> std::borrow::Cow<'_, str> {
        if self.kind == TextFieldKind::Password {
            "•".repeat(self.value.chars().count()).into()
        } else {
            self.value.as_str().into()
        }
    }

    /// Convert a byte offset in the actual field value to its visual offset.
    pub fn display_offset(&self, byte: usize) -> usize {
        if self.kind == TextFieldKind::Password {
            self.value
                .char_indices()
                .take_while(|(at, _)| *at < byte)
                .count()
                * '•'.len_utf8()
        } else {
            byte
        }
    }

    /// Convert a byte offset in the displayed value back to the field value.
    pub fn source_offset(&self, byte: usize) -> usize {
        if self.kind == TextFieldKind::Password {
            self.value
                .char_indices()
                .nth(byte / '•'.len_utf8())
                .map_or(self.value.len(), |(at, _)| at)
        } else {
            byte
        }
    }

    /// New props with `value`'s caret at its end (byte length) and no
    /// selection — mirrors `TextEditState::new`'s default, and strips line
    /// breaks the same way (#312 is a single-line field).
    pub fn new(value: impl Into<String>) -> Self {
        let value = strip_line_breaks(&value.into()).into_owned();
        let caret = value.len();
        Self {
            value,
            kind: TextFieldKind::Text,
            required: false,
            placeholder: String::new(),
            caret,
            anchor: None,
            disabled: false,
            invalid: false,
            id: None,
        }
    }
}

/// As derived, except that a password shows its masked value and offsets.
impl std::fmt::Debug for TextFieldProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            value: _,
            kind,
            required,
            placeholder,
            caret,
            anchor,
            disabled,
            invalid,
            id,
        } = self;
        f.debug_struct("TextFieldProps")
            .field("value", &self.display_value())
            .field("kind", kind)
            .field("required", required)
            .field("placeholder", placeholder)
            .field("caret", &self.display_offset(*caret))
            .field("anchor", &anchor.map(|at| self.display_offset(at)))
            .field("disabled", disabled)
            .field("invalid", invalid)
            .field("id", id)
            .finish()
    }
}

impl Default for TextFieldProps {
    fn default() -> Self {
        Self::new(String::new())
    }
}

/// Opaque handle to a GPU texture a host has already uploaded to VRAM
/// (#196). `mikui-runtime`/`mikui-core` never touch a real GPU resource —
/// this is just an id a renderer (e.g. `mikui-graphics::Renderer::register_texture`)
/// hands back and later resolves through its own registry. Two handles are
/// equal iff a single registration produced both — the host, not this
/// crate, owns uniqueness.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct TextureHandle(pub u64);

/// Where an `Image` node's pixels come from (#196).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageSource {
    /// Already in VRAM — a backend resolves `handle` through its own
    /// texture registry rather than decoding anything.
    Texture(TextureHandle),
    /// Still-encoded bytes in `format`, decoded by whichever backend needs
    /// raw pixels (`mikui-graphics`, via the `png`/`image-webp` crates it now
    /// depends on for exactly this). Kept encoded rather than pre-decoded so
    /// a backend with its own decoder (a browser's native `<img>`) never
    /// pays for a redundant decode.
    Encoded { format: ImageFormat, bytes: Vec<u8> },
}

/// Payload for an `Image` node (#196): its source, how it fits a box whose
/// aspect ratio may not match the image's own, and the intrinsic size
/// `mikui-layout` measures it by. `width`/`height` are always known at
/// construction time — [`ImageSource::Encoded`]'s are read from the decoded
/// header, [`ImageSource::Texture`]'s are supplied by the host alongside the
/// handle. Text-only backends may measure the alternative instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageProps {
    pub source: ImageSource,
    pub fit: ImageFit,
    pub width: u32,
    pub height: u32,
    /// Text alternative supplied by a composition such as Avatar.
    /// Older trees and standalone images carry no alternative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
}

/// Which colour an `Icon` element paints `currentColor` paints with (#1199).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconColor {
    /// The colour a `Text` node at the same place in the tree would get on
    /// the same renderer: the inherited foreground.
    #[default]
    Text,
    /// The theme token for this role, resolved exactly as a `text-*` class
    /// with that role resolves for text.
    Role(ColorRole),
}

/// How an `Icon` element is exposed to assistive technology (#1199).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconLabel {
    /// Purely visual: absent from every accessibility tree.
    Decorative,
    /// Exposed as an image with this accessible name.
    Named(String),
}

fn default_icon_fallback() -> char {
    '\u{2022}'
}

/// Payload for an `Icon` element (#1199).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconProps {
    /// What the icon draws: parsed vector data, or the built-in status icon.
    /// There is no SVG text in the tree (#1250).
    pub image: crate::icon::IconImage,
    /// Side of the square box in logical pixels. The document's viewBox is
    /// scaled to fit it, preserving aspect ratio, centred.
    pub size: u32,
    /// What colour the image's `currentColor` paints take.
    #[serde(default)]
    pub color: IconColor,
    /// The accessible name, or "decorative".
    pub label: IconLabel,
    /// The glyph the Console renderer shows in one cell.
    #[serde(default = "default_icon_fallback")]
    pub fallback: char,
}

/// Payload for a `Text` node: the string to render plus the semantic
/// [`TextVariant`] that drives the renderer's typographic scale.
///
/// `for_id` (#581 review round 9) is the caller-chosen token
/// [`crate::NodeKind::Custom`]'s own `"id"` prop convention mirrors — see
/// `mikui_core::components::Label::for_id`'s own doc for the full
/// rationale. `#[serde(default)]` so a tree serialized before this field
/// existed still deserializes (every other node kind with an
/// optional field added after its own first release follows the same
/// convention, e.g. [`ButtonProps::disabled`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextProps {
    pub content: String,
    pub variant: TextVariant,
    #[serde(default)]
    pub for_id: Option<String>,
}

/// Payload for a `Button` node: the visible `label`, its visual
/// [`ButtonVariant`], an optional `on_press` [`ActionId`] resolved against
/// the [`ActionRegistry`] when the button fires, and whether it is
/// `disabled` (#245 — folded into the shared `NodeKind` contract, not just
/// the low-level `mikui-graphics` `components::button` layer). A `focused` field
/// is deliberately not here yet: #245 scoped that half out until a real
/// focus-traversal manager (#203) exists to drive it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonProps {
    pub label: String,
    pub variant: ButtonVariant,
    /// What the button fires. In a live tree, change it with
    /// [`AppTree::set_button_props`]: a write through [`AppTree::get_mut`] is
    /// not supported as a way to share an action.
    pub on_press: Option<ActionId>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<crate::ButtonDetails>>,
}

/// Arena-backed scene graph. Every binding builds into this same shape.
///
/// `nodes` is indexed by `NodeId.index`. A node lives in `Some(_)` until it
/// is removed; the slot then becomes `None` and `free` records the index so
/// the next allocation can reuse it (bumping `generation`).
///
/// `actions` lives alongside the nodes so `ButtonProps::on_press` can hold
/// an [`ActionId`] that resolves through [`AppTree::actions`] /
/// [`AppTree::actions_mut`].
pub struct AppTree {
    identity: std::sync::Arc<()>,
    pub(crate) collections: std::collections::HashMap<NodeId, crate::windowed::Collection>,
    pub(crate) nodes: Vec<Slot>,
    free: Vec<u32>,
    root: NodeId,
    dirty: bool,
    /// Monotonic counter bumped by every fine-grained mutation routed
    /// through [`AppTree::touch`] (`push_*`, `set_text`, `set_button_label`)
    /// (#229). Each touched node's slot, and every ancestor up to the root,
    /// records the counter's new value as its `subtree_revision` — see
    /// [`AppTree::subtree_revision`] for what a caller does with that.
    next_revision: u64,
    /// The host draws the options of a Select from its props.
    inline_selects: bool,
    /// Bumped only by the coarse [`AppTree::mark_dirty`] escape hatch (the
    /// path an action closure uses to request a redraw after mutating state
    /// `touch` never sees — e.g. data a custom renderer reads from outside
    /// the tree). A per-subtree cache keyed on `subtree_revision` alone
    /// cannot see that kind of change, so it additionally gates on `epoch`
    /// (see [`AppTree::epoch`]): any bump invalidates every cached subtree,
    /// trading precision for safety on the untracked-mutation path.
    epoch: u64,
    pub(crate) actions: ActionRegistry,
    /// Rows that are built to be read and removed again. A change inside one
    /// stays inside it: no ancestor is stamped and the tree is not dirtied.
    pub(crate) temporary_rows: Vec<NodeId>,
    /// At most one `TextField` node is focused at a time (#312) — a
    /// singleton, same as a browser's own "one focused element" invariant,
    /// rather than a per-node `focused` flag every backend would have to
    /// remember to clear on every other node whenever one gains focus.
    /// `mikui-graphics`'s click-to-focus, `mikui-web`'s `onfocus`/`onblur`, and
    /// `mikui-console`'s Enter-to-edit all read/write this one slot so the
    /// caret-visibility decision (should `mikui-graphics` paint one this frame?)
    /// lives in the shared tree, not duplicated per backend.
    focused_text_field: Option<NodeId>,
    /// A component is being lowered, so what is attached is the view's.
    building: bool,
    /// Values waiting for a host to fire their handlers, oldest first.
    reports: std::collections::VecDeque<(ActionId, ActionValue)>,
    /// What each composing `TextField` or textarea had before its composition,
    /// and what waits for its end. Kept off the node, so its revision does not
    /// move. Never printed.
    compositions: std::collections::HashMap<NodeId, Composition>,
    /// How often the text of each `TextField` changed. A count only: a
    /// password's change is told apart without keeping or hashing the text.
    text_changes: std::collections::HashMap<NodeId, u64>,
    /// Held text that the end of a composition put on screen, until a
    /// component takes it. Never printed.
    shown_held: std::collections::HashMap<NodeId, String>,
    /// Held writes that the end of a composition dropped, with its start and
    /// ended texts, until [`AppTree::show_dropped_held_text`] is asked.
    dropped_held: std::collections::HashMap<NodeId, (String, String, HeldText)>,
    /// How far [`AppTree::position_among_unkeyed`] has counted under a parent.
    counted: std::cell::RefCell<std::collections::HashMap<NodeId, Counted>>,
}

/// The unkeyed children of one parent, counted by kind up to `next`.
#[derive(Default)]
struct Counted {
    skip: usize,
    next: usize,
    /// The child before `next`, to see whether the children have moved.
    last: Option<NodeId>,
    kinds: std::collections::HashMap<(std::mem::Discriminant<NodeKind>, Option<String>), usize>,
    seen: std::collections::HashSet<NodeId>,
}

/// The binding that names a `TextField`'s change handler.
#[derive(PartialEq)]
struct TextChange(ActionId);

impl crate::reconcile::RemapIds for TextChange {
    fn remap_ids(&self, ids: &crate::reconcile::Ids) -> Self {
        Self(ids.action(self.0))
    }
}

// Keep local bindings and resolved presentation independent. Most elements
// need neither. Values are shared across draft snapshots until replaced.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AttachmentKind {
    Binding,
    Presentation,
}

#[derive(Clone, Debug)]
pub(crate) struct Attachment {
    pub(crate) kind: AttachmentKind,
    pub(crate) value: std::rc::Rc<dyn std::any::Any>,
    pub(crate) meta: AttachmentMeta,
}

/// What a later comparison needs to know about an erased attachment.
#[derive(Clone)]
pub(crate) struct AttachmentMeta {
    pub(crate) type_name: &'static str,
    pub(crate) equal: fn(&dyn std::any::Any, &dyn std::any::Any) -> bool,
    /// Declared by a type that holds node or action ids.
    pub(crate) remap: Option<Remap>,
    /// The component's own state: a later run never overwrites it.
    pub(crate) own: bool,
    /// Set by a view's build, so a view that stops setting it removes it.
    pub(crate) from_view: bool,
}

pub(crate) type Remap =
    fn(&dyn std::any::Any, &crate::reconcile::Ids) -> std::rc::Rc<dyn std::any::Any>;

impl std::fmt::Debug for AttachmentMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.type_name)
    }
}

fn equal_values<T: PartialEq + 'static>(a: &dyn std::any::Any, b: &dyn std::any::Any) -> bool {
    a.downcast_ref::<T>() == b.downcast_ref::<T>()
}

fn remap_value<T: crate::reconcile::RemapIds + 'static>(
    value: &dyn std::any::Any,
    ids: &crate::reconcile::Ids,
) -> std::rc::Rc<dyn std::any::Any> {
    let value = value.downcast_ref::<T>().expect("declared for this type");
    std::rc::Rc::new(value.remap_ids(ids))
}

#[cfg(debug_assertions)]
#[derive(Clone, Debug)]
pub(crate) struct NodeMeta {
    /// The application line that created the node's component.
    source: Option<&'static std::panic::Location<'static>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Slot {
    generation: u32,
    node: Option<Node>,
    pub(crate) field: Option<FieldSlot>,
    // Only nodes with local bindings or resolved element properties allocate.
    pub(crate) attachments: Vec<Attachment>,
    // Keep scope metadata out of the exhaustive public ViewProps.
    pub(crate) direction: Option<Direction>,
    pub(crate) selectable: Option<bool>,
    pub(crate) rich_text: Option<Box<crate::rich_text::RichText>>,
    pub(crate) key: Option<crate::reconcile::NodeKey>,
    pub(crate) facts: Option<&'static crate::reconcile::Facts>,
    pub(crate) after: Option<crate::reconcile::AfterRun>,
    pub(crate) before: Option<crate::reconcile::BeforeCompare>,
    /// Added by a renderer, so a comparison of views has no say about it.
    pub(crate) added_by_renderer: bool,
    /// Inline, so that animating a declared value allocates nothing.
    transform_parts: Option<TransformParts>,
    /// Facts about the node that no renderer reads. Writing them does not mark
    /// it. Release builds have none yet.
    #[cfg(debug_assertions)]
    pub(crate) meta: Option<Box<NodeMeta>>,
    /// Revision this node's own content last changed at (#229). `0` until
    /// the node's first mutation.
    own_revision: u64,
    /// `max` of `own_revision` and every descendant's `subtree_revision`
    /// (#229) — the value [`AppTree::subtree_revision`] returns.
    subtree_revision: u64,
}

/// A tree in which a component is being lowered. Created by
/// [`AppTree::building`].
#[doc(hidden)]
pub struct Building<'a> {
    tree: &'a mut AppTree,
    before: bool,
}

impl std::ops::Deref for Building<'_> {
    type Target = AppTree;
    fn deref(&self) -> &AppTree {
        self.tree
    }
}

impl std::ops::DerefMut for Building<'_> {
    fn deref_mut(&mut self) -> &mut AppTree {
        self.tree
    }
}

impl Drop for Building<'_> {
    fn drop(&mut self) {
        self.tree.building = self.before;
    }
}

/// Application payloads whose destructors can re-enter a retained tree.
/// Keep this owner outside the mutable borrow. Nested operations use the
/// outer scope, so consuming a temporary builder cannot end it early.
///
/// For a retained tree, acquire the owner through [`Self::with_borrow`].
/// A temporary retirement owner created inside an existing mutable borrow
/// would release captures too early.
///
/// ```
/// use mikui_runtime::{AppTree, WindowedRows, tree::Retired};
/// use std::{cell::RefCell, num::NonZeroU32};
///
/// let mut tree = AppTree::new();
/// let area = tree.push_scroll_area(tree.root(), "").unwrap();
/// let rows = WindowedRows { count: 100, row_height: NonZeroU32::MIN };
/// tree.install_windowed_rows(area, rows, |_, _, _| Ok(()));
/// let owner = RefCell::new(tree);
/// Retired::with_borrow(&owner, |tree, retired| {
///     retired.scope(tree).sync_windowed_rows(area, 0..5)
/// }).unwrap();
/// assert_eq!(owner.borrow().mounted_windowed_rows(area).len(), 5);
/// ```
#[derive(Default)]
pub struct Retired(Vec<Box<dyn std::any::Any>>);

/// A tree whose discarded callbacks have an explicit retirement owner.
/// Created by [`Retired::scope`].
pub struct TreeScope<'a> {
    tree: &'a mut AppTree,
    owner: Option<&'a mut Retired>,
}

impl std::ops::Deref for TreeScope<'_> {
    type Target = AppTree;
    fn deref(&self) -> &AppTree {
        self.tree
    }
}

impl std::ops::DerefMut for TreeScope<'_> {
    fn deref_mut(&mut self) -> &mut AppTree {
        self.tree
    }
}

impl Drop for TreeScope<'_> {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            *owner = self.tree.actions.retired.take().unwrap();
        }
    }
}

impl Retired {
    /// Acquire the outer guard inside the operation. This also covers errors
    /// and temporary guards in tail expressions, which drop before return.
    pub fn with_borrow<T, R>(
        owner: &std::cell::RefCell<T>,
        operation: impl FnOnce(&mut T, &mut Self) -> R,
    ) -> R {
        let mut retired = Self::default();
        let mut guard = owner.borrow_mut();
        operation(&mut guard, &mut retired)
    }

    pub(crate) fn keep(&mut self, payload: impl std::any::Any) {
        self.0.push(Box::new(payload));
    }

    /// Scope in-place work (including lazy row reconciliation) without
    /// cloning the tree. Restore ownership even on an early return or unwind.
    pub fn scope<'a>(&'a mut self, tree: &'a mut AppTree) -> TreeScope<'a> {
        let owner = if tree.actions.retired.is_none() {
            tree.actions.retired = Some(std::mem::take(self));
            Some(self)
        } else {
            None
        };
        TreeScope { tree, owner }
    }

    /// A failed edit owns newly registered actions in the discarded draft.
    /// On success keep just the payloads consumed or removed during the edit,
    /// releasing the redundant snapshot of the old arena immediately.
    pub fn edit<T, E>(
        &mut self,
        tree: &mut AppTree,
        edit: impl FnOnce(&mut AppTree) -> Result<T, E>,
    ) -> Result<T, E> {
        let (result, mut draft) = tree.edit_nodes(edit);
        let owner = tree.actions.retired.as_mut().unwrap_or(self);
        if result.is_err() {
            owner.keep(draft);
        } else if let Some(mut retired) = draft.actions.retired.take() {
            owner.0.append(&mut retired.0);
        }
        result
    }
}

impl AppTree {
    /// Transfer a consumed builder or capture to the active edit/borrow.
    /// Ordinary owned construction still drops the value immediately.
    #[doc(hidden)]
    pub fn retire(&mut self, payload: impl std::any::Any) {
        if let Some(retired) = &mut self.actions.retired {
            retired.keep(payload);
        }
    }

    /// Renderer support for fallible, synchronous node construction.
    ///
    /// Edits an allocation-state draft, committing only on success. Existing
    /// node/action generations and local action objects retain identity. The
    /// live owner's remote dispatch hook is neither copied nor replaced; the
    /// edit must not dispatch actions or invoke application code. This copies
    /// the arena and is intended for bounded explicit edits, not a frame loop.
    ///
    /// The returned retired draft MUST be dropped after releasing the live
    /// tree's borrow: it can own application payloads even on failure.
    #[doc(hidden)]
    #[must_use = "release the live tree borrow before dropping the retired draft"]
    pub fn edit_nodes<T, E>(
        &mut self,
        edit: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> (Result<T, E>, Self) {
        let mut draft = Self {
            identity: std::sync::Arc::new(()),
            nodes: self.nodes.clone(),
            free: self.free.clone(),
            root: self.root,
            dirty: self.dirty,
            next_revision: self.next_revision,
            inline_selects: self.inline_selects,
            epoch: self.epoch,
            actions: self.actions.stage_allocations(),
            temporary_rows: self.temporary_rows.clone(),
            focused_text_field: self.focused_text_field,
            building: self.building,
            collections: self.collections.clone(),
            // The draft collects only its own reports.
            reports: Default::default(),
            compositions: self.compositions.clone(),
            text_changes: self.text_changes.clone(),
            shown_held: self.shown_held.clone(),
            dropped_held: self.dropped_held.clone(),
            counted: Default::default(),
        };
        let result = edit(&mut draft);
        if result.is_ok() {
            std::mem::swap(&mut self.nodes, &mut draft.nodes);
            std::mem::swap(&mut self.free, &mut draft.free);
            std::mem::swap(&mut self.dirty, &mut draft.dirty);
            std::mem::swap(&mut self.next_revision, &mut draft.next_revision);
            std::mem::swap(&mut self.epoch, &mut draft.epoch);
            std::mem::swap(&mut self.focused_text_field, &mut draft.focused_text_field);
            std::mem::swap(&mut self.collections, &mut draft.collections);
            self.actions.swap_allocations(&mut draft.actions);
            std::mem::swap(&mut self.compositions, &mut draft.compositions);
            std::mem::swap(&mut self.text_changes, &mut draft.text_changes);
            std::mem::swap(&mut self.shown_held, &mut draft.shown_held);
            std::mem::swap(&mut self.dropped_held, &mut draft.dropped_held);
            self.reports.append(&mut draft.reports);
        }
        (result, draft)
    }

    /// Create an empty tree with a synthetic [`NodeKind::Root`].
    pub fn new() -> Self {
        let mut tree = Self {
            identity: std::sync::Arc::new(()),
            collections: Default::default(),
            nodes: Vec::new(),
            free: Vec::new(),
            root: NodeId::from_raw(0, 0),
            dirty: false,
            next_revision: 0,
            inline_selects: false,
            epoch: 0,
            actions: ActionRegistry::new(),
            temporary_rows: Vec::new(),
            focused_text_field: None,
            building: false,
            reports: Default::default(),
            compositions: Default::default(),
            text_changes: Default::default(),
            shown_held: Default::default(),
            dropped_held: Default::default(),
            counted: Default::default(),
        };
        // The root is allocated like any other node so its NodeId follows the
        // same `(index, generation)` shape FFI handles use.
        let root = tree.alloc_node(None, NodeKind::Root, StyleClass::default());
        tree.root = root;
        tree
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// Opaque incarnation token for a host that caches IDs across frames.
    /// Moving this tree preserves its identity. Replacing it, even with an
    /// arena containing the same IDs and revisions, changes the token.
    #[doc(hidden)]
    pub fn identity(&self) -> std::sync::Weak<()> {
        std::sync::Arc::downgrade(&self.identity)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Mark the tree dirty so the next render frame redraws. Call sites:
    /// any fired action that itself sets `RuntimeCtx::mark_dirty`. Also
    /// bumps [`AppTree::epoch`] (#229) — this is the coarse, whole-tree
    /// escape hatch, so a per-subtree cache has no finer signal to key on
    /// and must invalidate everything. `push_*`/`set_*` do **not** call
    /// this; they route through the private fine-grained revision tracker
    /// instead, which sets `dirty` without bumping `epoch`.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.epoch += 1;
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// Say that this host draws the options of a Select itself.
    #[doc(hidden)]
    pub fn keep_selects_inline(&mut self) {
        self.inline_selects = true;
    }

    #[doc(hidden)]
    pub fn selects_are_inline(&self) -> bool {
        self.inline_selects
    }

    /// Bumped by [`AppTree::mark_dirty`] only (#229). A per-subtree render
    /// cache keyed on [`AppTree::subtree_revision`] must also invalidate
    /// everything whenever this changes — `mark_dirty` is the signal an
    /// action fires after mutating state outside the tracked setters, which
    /// `subtree_revision` cannot see.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The revision `id`'s subtree (the node itself plus every descendant)
    /// last changed at (#229), or `None` if `id` is stale/missing. `0`
    /// means untouched since construction. A caller that cached this
    /// subtree's rendered output tagged with a previous call's return value
    /// can treat an unchanged value as "nothing inside this subtree moved
    /// since" and reuse the cached output instead of re-walking — see
    /// `mikui-graphics`'s `walker::WalkCache`.
    pub fn subtree_revision(&self, id: NodeId) -> Option<u64> {
        let slot = self.nodes.get(id.index() as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.node.as_ref()?;
        Some(slot.subtree_revision)
    }

    /// Route a mutation to node `id` through the fine-grained revision
    /// tracker (#229): bump the global counter, stamp `id`'s slot as
    /// changed at the new revision, and propagate that same revision up
    /// through every ancestor's `subtree_revision` (parent links only — no
    /// subtree walk) so an ancestor's cached subtree can also tell it needs
    /// a re-walk. Also sets the coarse `dirty` flag, same as the old
    /// `mark_dirty` call sites this replaces, but — deliberately — does
    /// **not** bump `epoch`: that stays reserved for mutations `touch`
    /// never sees (see [`AppTree::mark_dirty`]).
    pub(crate) fn touch(&mut self, id: NodeId) {
        self.next_revision += 1;
        let revision = self.next_revision;
        if let Some(slot) = self.nodes.get_mut(id.index() as usize) {
            if slot.generation == id.generation {
                slot.own_revision = revision;
                slot.subtree_revision = revision;
            }
        }
        if self.temporary_rows.contains(&id) {
            return;
        }
        let mut current = self.get(id).and_then(|n| n.parent);
        while let Some(ancestor) = current {
            let Some(slot) = self.nodes.get_mut(ancestor.index() as usize) else {
                break;
            };
            if slot.generation != ancestor.generation {
                break;
            }
            slot.subtree_revision = revision;
            if self.temporary_rows.contains(&ancestor) {
                return;
            }
            current = slot.node.as_ref().and_then(|n| n.parent);
        }
        self.dirty = true;
    }

    /// [`Self::touch`] for many nodes under one revision, going up through each
    /// node above them once.
    fn touch_all(&mut self, ids: &[NodeId]) {
        self.next_revision += 1;
        let revision = self.next_revision;
        for &id in ids {
            if let Some(slot) = self.nodes.get_mut(id.index() as usize) {
                slot.own_revision = revision;
            }
            let mut current = Some(id);
            while let Some(at) = current {
                let slot = &mut self.nodes[at.index() as usize];
                if slot.subtree_revision == revision {
                    break;
                }
                slot.subtree_revision = revision;
                if self.temporary_rows.contains(&at) {
                    break;
                }
                current = slot.node.as_ref().and_then(|node| node.parent);
                if current.is_none() {
                    self.dirty = true;
                }
            }
        }
    }

    pub fn actions(&self) -> &ActionRegistry {
        &self.actions
    }

    pub fn actions_mut(&mut self) -> &mut ActionRegistry {
        &mut self.actions
    }

    /// Register a fresh local callback for the lifetime of a node. Removing
    /// the node or an ancestor retires the callback, even if its ID was
    /// replaced in custom props. A stale owner allocates nothing.
    pub fn register_node_action(
        &mut self,
        owner: NodeId,
        handler: impl FnMut(&mut RuntimeCtx) + 'static,
    ) -> Option<ActionId> {
        self.get(owner)?;
        let action = self.actions.register_local(handler);
        self.own_action(owner, action);
        Some(action)
    }

    /// Tie a component's private action to its node. Removing the node
    /// unregisters the action, even when the ID lives in custom JSON props.
    /// Explicit ownership replaces any previous owner, including a windowed
    /// row whose builder is still running.
    /// Use a separate registration for each owner.
    pub fn own_action(&mut self, node: NodeId, action: ActionId) -> bool {
        self.get(node).is_some() && self.actions.set_owner(action, node)
    }

    /// Fire `id` the way real interactive dispatch does (console
    /// `activate_selected` today — web/wgpu register every action locally
    /// and never reach the remote-hook branch below, so they still use
    /// plain [`ActionRegistry::fire`]): the local
    /// closure if one is registered, otherwise — for a live *remote*
    /// slot — the hook installed via [`ActionRegistry::set_remote_hook`],
    /// if any. Unlike [`ActionRegistry::fire`], this takes `&mut self` so
    /// the hook gets `&mut AppTree` too: a binding whose foreign-callback
    /// table lives outside the registry (mikui-c, mikui-py) needs that to
    /// give a *reentrant* FFI call (the callback calling back into
    /// `mikui_app_remove_node`, say) something live to operate on, instead
    /// of whatever placeholder its own handle is left holding once its
    /// `AppTree` has moved elsewhere (#562 follow-up) — see
    /// `mikui-c`'s `install_remote_console_hook` for the swap that relies
    /// on getting `&mut AppTree` here.
    ///
    /// The hook is taken out of the registry before it runs and restored
    /// after, so it can't try to fire through itself reentrantly (that
    /// reentrant call would just see no hook installed, not panic).
    pub fn fire_action(&mut self, id: ActionId) -> RuntimeCtx {
        self.fire_action_in(id, RuntimeCtx::default())
    }

    /// [`fire_action`](Self::fire_action) with a value for the handler. A
    /// remote slot does not receive the value yet.
    pub fn fire_action_with(&mut self, id: ActionId, value: ActionValue) -> RuntimeCtx {
        self.fire_action_in(id, RuntimeCtx::with_value(value))
    }

    fn fire_action_in(&mut self, id: ActionId, mut ctx: RuntimeCtx) -> RuntimeCtx {
        if let Some(action) = self.actions.get(id) {
            (action.borrow_mut())(&mut ctx);
        } else if self.actions.contains(id) {
            if let Some(mut hook) = self.actions.take_remote_hook() {
                hook(&mut *self, id);
                self.actions.restore_remote_hook(hook);
            }
        }
        ctx
    }

    /// The currently-focused `TextField` node, if any (#312). Automatically
    /// `None` once that node is removed ([`AppTree::remove_node`] clears
    /// the slot) — a caller never has to separately check staleness.
    pub fn focused_text_field(&self) -> Option<NodeId> {
        self.focused_text_field
    }

    /// Focus `id` as the one live `TextField` (#312), clearing whichever
    /// node (if any) was previously focused. Returns `false` (no-op, no
    /// touch) if `id` is stale/missing or already the focused node. Does
    /// **not** check `id` actually names a `TextField` node — a backend
    /// that only ever calls this from its own text-field click/Tab-focus
    /// path never passes anything else, and rejecting a non-`TextField` id
    /// here would just be a second place that invariant could drift out of
    /// sync with the first.
    pub fn focus_text_field(&mut self, id: NodeId) -> bool {
        if self.get(id).is_none()
            || self.inherits_disabled(id)
            || self.focused_text_field == Some(id)
            || self.in_temporary_row(id)
        {
            return false;
        }
        let previous = self.focused_text_field.replace(id);
        if let Some(previous) = previous {
            self.touch(previous);
        }
        self.touch(id);
        true
    }

    /// A temporary row cannot take the focus: it is gone before any use.
    fn in_temporary_row(&self, id: NodeId) -> bool {
        !self.temporary_rows.is_empty()
            && std::iter::successors(self.get(id), |node| self.get(node.parent?))
                .any(|node| self.temporary_rows.contains(&node.id))
    }

    /// Clear the focused `TextField` slot, if one is set (#312). Returns
    /// `false` (no-op) if nothing was focused.
    pub fn blur_text_field(&mut self) -> bool {
        let Some(previous) = self.focused_text_field.take() else {
            return false;
        };
        self.touch(previous);
        true
    }

    /// Whether `id`, or any of its ancestors up to the root, resolves to
    /// `hidden` at `viewport_width` (#473 review follow-up). `false` for a
    /// stale/missing `id`.
    ///
    /// A backend calls this before trusting [`Self::focused_text_field`]
    /// against a viewport that may have just changed — e.g. a resize that
    /// crosses an `sm:`/`md:` breakpoint can hide the currently-focused
    /// field (directly, or via a `hidden sm:block` ancestor) out from
    /// under a live edit session. The parser's own `hidden`/`sm:`/`md:`
    /// resolution (`crate::style::ResolvedStyle::at_viewport`) has no
    /// notion of focus itself; this is the one place the two meet.
    pub fn is_hidden_at_viewport(&self, id: NodeId, viewport_width: f32) -> bool {
        let mut current = Some(id);
        while let Some(node_id) = current {
            let Some(node) = self.get(node_id) else {
                return false;
            };
            if self.is_node_hidden_at(node, viewport_width) {
                return true;
            }
            current = node.parent;
        }
        false
    }

    /// Whether this node's own class or [`ShownAt`](crate::view_geometry::ShownAt)
    /// hides it at this viewport width, whatever its ancestors do.
    #[doc(hidden)]
    pub fn is_node_hidden_at(&self, node: &Node, viewport_width: f32) -> bool {
        node.resolved.at_viewport(viewport_width).hidden
            || self
                .presentation::<crate::view_geometry::ShownAt>(node.id)
                .is_some_and(|shown| !shown.at(viewport_width))
    }

    /// Look up a node by id. Returns `None` if the slot is empty or the id
    /// is stale (different generation).
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        let slot = self.nodes.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.node.as_ref()
    }

    /// Look up a local binding on a live node. Its type and behavior belong
    /// to the lowering layer. Like local actions it is never serialized.
    pub fn binding<T: 'static>(&self, id: NodeId) -> Option<&T> {
        self.attachment(id, AttachmentKind::Binding)
    }

    /// Replace the lowering layer's binding of type T. Staged edits share
    /// immutable values and replace them on write.
    pub fn set_binding<T: PartialEq + 'static>(&mut self, id: NodeId, value: T) {
        self.set_attachment(id, AttachmentKind::Binding, value);
    }

    /// Read resolved element properties independently of the local bindings.
    pub fn presentation<T: 'static>(&self, id: NodeId) -> Option<&T> {
        self.attachment(id, AttachmentKind::Presentation)
    }

    /// Replace this type of element properties, dirtying its subtree once
    /// when the resolved value changes.
    pub fn set_presentation<T: PartialEq + 'static>(&mut self, id: NodeId, value: T) {
        self.set_attachment(id, AttachmentKind::Presentation, value);
    }

    /// Take this type of element properties off, so that the element's own
    /// come back. Dirties its subtree once when there was one.
    #[doc(hidden)]
    pub fn clear_presentation<T: 'static>(&mut self, id: NodeId) {
        if self.presentation::<T>(id).is_none() {
            return;
        }
        let items = &mut self.nodes[id.index as usize].attachments;
        let index = items
            .iter()
            .position(|item| item.kind == AttachmentKind::Presentation && item.value.is::<T>());
        if let Some(index) = index {
            let old = items.remove(index);
            self.retire(old);
            self.touch(id);
        }
    }

    /// Identify a node among its siblings across runs of a view.
    #[doc(hidden)]
    pub fn set_key(&mut self, id: NodeId, key: crate::reconcile::NodeKey) {
        let Some(node) = self.get(id) else {
            return;
        };
        if let Some(parent) = node.parent {
            let counted = self.counted.get_mut();
            if counted.get(&parent).is_some_and(|c| c.seen.contains(&id)) {
                counted.remove(&parent);
            }
        }
        self.nodes[id.index as usize].key = Some(key);
    }

    /// Declare that a renderer added this node under one that a view made. It
    /// lives as long as that owner: a comparison of views neither matches it
    /// nor removes it, and keeps it behind the view's children.
    pub fn set_added_by_renderer(&mut self, id: NodeId) {
        let Some(node) = self.get(id) else {
            return;
        };
        if let Some(parent) = node.parent {
            self.counted.get_mut().remove(&parent);
        }
        self.nodes[id.index as usize].added_by_renderer = true;
    }

    /// Whether [`set_added_by_renderer`](Self::set_added_by_renderer) was
    /// called for this node.
    pub fn is_added_by_renderer(&self, id: NodeId) -> bool {
        self.get(id).is_some() && self.nodes[id.index as usize].added_by_renderer
    }

    /// How many children of `parent` before `id`, after its first `skip`, have
    /// no key and are of the kind of `id`. It counts on from the last call, so
    /// that asking for the children in turn does not count them each time.
    pub(crate) fn position_among_unkeyed(&self, parent: NodeId, id: NodeId, skip: usize) -> usize {
        let children = self.get(parent).map_or(&[][..], |node| &node.children);
        if children.get(skip) == Some(&id) {
            return 0;
        }
        let kind_of = |node: &Node| {
            let (kind, name) = crate::reconcile::kind_of(node);
            (kind, name.map(str::to_owned))
        };
        let mut all = self.counted.borrow_mut();
        let counted = all.entry(parent).or_default();
        let ahead = |from: usize| children.get(from..).is_some_and(|rest| rest.contains(&id));
        let moved = counted.next > 0 && children.get(counted.next - 1).copied() != counted.last;
        // `id` is usually at `next` or just after it.
        if counted.skip != skip || counted.next < skip || moved || !ahead(counted.next) {
            *counted = Counted {
                skip,
                next: skip,
                last: skip.checked_sub(1).and_then(|at| children.get(at).copied()),
                ..Counted::default()
            };
        }
        for &child in children.iter().skip(counted.next) {
            if child == id {
                break;
            }
            if let Some(found) = self.get(child) {
                let slot = &self.nodes[child.index as usize];
                if slot.key.is_none() && !slot.added_by_renderer {
                    *counted.kinds.entry(kind_of(found)).or_default() += 1;
                }
            }
            counted.seen.insert(child);
            counted.last = Some(child);
            counted.next += 1;
        }
        let wanted = self.get(id).map(kind_of);
        wanted
            .and_then(|kind| counted.kinds.get(&kind).copied())
            .unwrap_or(0)
    }

    /// Where building under `parent` stands, for
    /// [`discard_built`](Self::discard_built).
    #[doc(hidden)]
    pub fn built_mark(&self, parent: NodeId) -> (usize, u64) {
        let children = self.get(parent).map_or(0, |node| node.children.len());
        (children, self.actions.born())
    }

    /// Remove the children `parent` got after `mark`, and the actions
    /// registered since then, also those no node owns yet.
    #[doc(hidden)]
    pub fn discard_built(&mut self, parent: NodeId, mark: (usize, u64)) {
        let later = self.get(parent).map(|node| node.children.clone());
        let later: Vec<_> = later.into_iter().flatten().skip(mark.0).collect();
        self.remove_nodes(&later);
        self.actions.remove_born_after(mark.1);
    }

    /// Until the guard is dropped, what is attached belongs to the view, so a
    /// later comparison removes it when the view no longer sets it.
    #[doc(hidden)]
    pub fn building(&mut self) -> Building<'_> {
        let before = std::mem::replace(&mut self.building, true);
        Building { tree: self, before }
    }

    /// Keep track of the actions `id` names, for a comparison that reaches
    /// only some of the nodes that name one.
    pub(crate) fn note_names(&mut self, id: NodeId) {
        for action in crate::reconcile::named_actions(self, id) {
            self.actions.add_namer(action, id);
        }
    }

    /// Drop `id` from the namers of what it names, before that changes.
    pub(crate) fn forget_names(&mut self, id: NodeId) {
        for action in crate::reconcile::named_actions(self, id) {
            self.actions.forget_namer(action, id);
        }
    }

    /// Declare which parts of a node are its own state and which hold ids.
    #[doc(hidden)]
    pub fn set_facts(&mut self, id: NodeId, facts: &'static crate::reconcile::Facts) {
        if self.get(id).is_some() {
            self.nodes[id.index as usize].facts = Some(facts);
            self.note_names(id);
        }
    }

    /// Declare that the `T` attached to `id` holds node or action ids.
    #[doc(hidden)]
    pub fn declare_ids<T: crate::reconcile::RemapIds + 'static>(&mut self, id: NodeId) {
        self.declare::<T>(id, |meta| meta.remap = Some(remap_value::<T>));
    }

    /// Declare that the `T` attached to `id` is the component's own state.
    #[doc(hidden)]
    pub fn declare_own<T: 'static>(&mut self, id: NodeId) {
        self.declare::<T>(id, |meta| meta.own = true);
    }

    /// Declare what an action is for. A comparison pairs a node's actions by
    /// it, so an id never passes to a handler of another purpose. An action
    /// named by a `Button`'s `on_press` or by a declared custom property does
    /// not need it: that name is its purpose.
    #[doc(hidden)]
    pub fn set_action_purpose(&mut self, id: ActionId, purpose: &'static str) {
        self.actions.set_purpose(id, purpose);
    }

    /// Run `hook` once a comparison has applied this view's node. It receives
    /// the live tree, the live node and the translation of the view's ids.
    #[doc(hidden)]
    pub fn set_after_run(
        &mut self,
        id: NodeId,
        hook: impl Fn(&mut AppTree, NodeId, &crate::reconcile::Ids) + 'static,
    ) {
        if self.get(id).is_some() {
            self.nodes[id.index as usize].after =
                Some(crate::reconcile::AfterRun(std::rc::Rc::new(hook)));
        }
    }

    /// Run `hook` before a comparison compares this view's node with its live
    /// one. It receives the live tree, the live node and the view's kind, in
    /// which it can show the live node's own state. An inserted node has none.
    #[doc(hidden)]
    pub fn set_before_compare(
        &mut self,
        id: NodeId,
        hook: impl Fn(&AppTree, NodeId, &mut NodeKind) + 'static,
    ) {
        if self.get(id).is_some() {
            self.nodes[id.index as usize].before =
                Some(crate::reconcile::BeforeCompare(std::rc::Rc::new(hook)));
        }
    }

    fn declare<T: 'static>(&mut self, id: NodeId, set: impl Fn(&mut AttachmentMeta)) {
        if self.get(id).is_none() {
            return;
        }
        for item in &mut self.nodes[id.index as usize].attachments {
            if item.value.is::<T>() {
                set(&mut item.meta);
            }
        }
    }

    /// The type names of everything attached to `id`, for diagnostics.
    #[doc(hidden)]
    pub fn attachment_types(&self, id: NodeId) -> Vec<&'static str> {
        if self.get(id).is_none() {
            return Vec::new();
        }
        let items = &self.nodes[id.index as usize].attachments;
        items.iter().map(|item| item.meta.type_name).collect()
    }

    /// Whether `other_id` in `other` carries equal attachments, with its ids
    /// translated by `ids`. Own state is left out.
    #[doc(hidden)]
    pub fn attachments_match(
        &self,
        id: NodeId,
        other: &Self,
        other_id: NodeId,
        ids: &crate::reconcile::Ids,
    ) -> bool {
        if self.get(id).is_none() || other.get(other_id).is_none() {
            return false;
        }
        let mine = &self.nodes[id.index as usize].attachments;
        let theirs = &other.nodes[other_id.index as usize].attachments;
        mine.len() == theirs.len()
            && theirs.iter().all(|their| {
                let value = match their.meta.remap {
                    Some(remap) => remap(&*their.value, ids),
                    None => their.value.clone(),
                };
                mine.iter().any(|item| {
                    item.kind == their.kind
                        && item.meta.type_name == their.meta.type_name
                        && (their.meta.own || (item.meta.equal)(&*item.value, &*value))
                })
            })
    }

    fn attachment<T: 'static>(&self, id: NodeId, kind: AttachmentKind) -> Option<&T> {
        self.get(id)?;
        self.nodes[id.index as usize]
            .attachments
            .iter()
            .filter(|item| item.kind == kind)
            .find_map(|item| item.value.downcast_ref())
    }

    fn set_attachment<T: PartialEq + 'static>(
        &mut self,
        id: NodeId,
        kind: AttachmentKind,
        value: T,
    ) {
        if self.get(id).is_none() {
            self.retire(value);
            return;
        }
        let items = &mut self.nodes[id.index as usize].attachments;
        if let Some(item) = items
            .iter_mut()
            .find(|item| item.kind == kind && item.value.is::<T>())
        {
            if item.value.downcast_ref() == Some(&value) {
                self.retire(value);
                return;
            }
            let old = std::mem::replace(&mut item.value, std::rc::Rc::new(value));
            self.retire(old);
        } else {
            items.push(Attachment {
                kind,
                value: std::rc::Rc::new(value),
                meta: AttachmentMeta {
                    type_name: std::any::type_name::<T>(),
                    equal: equal_values::<T>,
                    remap: None,
                    own: false,
                    from_view: self.building,
                },
            });
        }
        self.touch(id);
    }

    /// The file, line and column of the application code that created the
    /// component `id` belongs to. Development builds only.
    #[cfg(debug_assertions)]
    pub fn source(&self, id: NodeId) -> Option<&'static std::panic::Location<'static>> {
        self.get(id)?;
        let meta = self.nodes[id.index as usize].meta.as_ref();
        meta.and_then(|meta| meta.source)
    }

    /// Composition belongs to the allocation, outside the public node and snapshot schemas.
    pub fn field_slot(&self, id: NodeId) -> Option<FieldSlot> {
        self.get(id)?;
        self.nodes[id.index as usize].field
    }

    /// Annotate a newly lowered part, including parts copied into a staged tree.
    pub fn set_field_slot(&mut self, id: NodeId, part: FieldSlot) {
        if self.get(id).is_some() && self.field_slot(id) != Some(part) {
            self.nodes[id.index as usize].field = Some(part);
            self.touch(id);
        }
    }

    /// An inherited constraint keeps descendants disabled across local state updates.
    pub fn inherits_disabled(&self, id: NodeId) -> bool {
        let mut parent = self.get(id).and_then(|node| node.parent);
        while let Some(id) = parent {
            if self
                .presentation::<crate::view_geometry::DisabledScope>(id)
                .is_some()
                || matches!(
                    self.field_slot(id),
                    Some(
                        FieldSlot::Set { disabled: true } | FieldSlot::Field { disabled: true, .. }
                    )
                )
            {
                return true;
            }
            parent = self.get(id).and_then(|node| node.parent);
        }
        false
    }

    /// Mutable lookup. Same staleness guard as [`AppTree::get`].
    ///
    /// Do not give a `Button` an action through it: writing
    /// [`ButtonProps::on_press`] here is not supported as a way to share an
    /// action, which would then not be kept for that button. Use
    /// [`set_button_props`](Self::set_button_props).
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        // The caller may change its list of children.
        self.counted.get_mut().remove(&id);
        self.node_mut(id)
    }

    /// [`get_mut`](Self::get_mut) for a write that leaves the list of children
    /// alone, or only adds to its end.
    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let slot = self.nodes.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.node.as_mut()
    }

    /// Iterate every live node in slot order. This is insertion order only
    /// until a [`AppTree::remove_node`] + reuse cycle recycles a
    /// lower-index slot (#83) — not load-bearing for parity: the byte-
    /// identical snapshot gate (`crate::snapshot::TreeSnapshot::of`) walks
    /// from the root through each node's `children` instead of this
    /// iterator, so a binding only needs to apply the same operations in
    /// the same order, not match this method's own order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter_map(|s| s.node.as_ref())
    }

    /// Number of live nodes (excludes the root from caller-visible counts
    /// nowhere — root is always counted; bindings looking for "nodes added
    /// by user code" should subtract 1).
    pub fn len(&self) -> usize {
        self.nodes.iter().filter(|s| s.node.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    // ---- builder-friendly helpers used by mikui-core's Rust lowering ----

    /// Append a `View` under `parent`. Parses `class` eagerly so the parse
    /// error surfaces at construction time, not first render.
    pub fn push_view(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_view_unchecked(parent, style))
    }

    /// `push_view` variant that skips the class parse. Used by FFI shims
    /// that already validated the class on the binding side, and by tests
    /// asserting structural shape independent of parse rules.
    pub fn push_view_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::View(ViewProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// The scope declared on this View, before inheritance. Like rich text,
    /// this lives in the arena and is omitted from structural node snapshots.
    pub fn local_direction(&self, id: NodeId) -> Option<Direction> {
        let slot = self.nodes.get(id.index() as usize)?;
        if slot.generation != id.generation
            || !matches!(slot.node.as_ref()?.kind, NodeKind::View(_))
        {
            return None;
        }
        slot.direction
    }

    /// Nearest explicit scope, including the node itself. An unscoped
    /// paragraph can still use its host's automatic bidi detection.
    pub fn direction_scope(&self, id: NodeId) -> Option<Direction> {
        let mut node = self.get(id)?;
        loop {
            if let Some(direction) = self.local_direction(node.id) {
                return Some(direction);
            }
            node = self.get(node.parent?)?;
        }
    }

    /// Resolve logical start/end placement. Unscoped trees start on the left.
    pub fn direction(&self, id: NodeId) -> Direction {
        self.direction_scope(id).unwrap_or_default()
    }

    /// Change a View's scope in place, or clear it to restore inheritance.
    pub fn set_direction(&mut self, id: NodeId, direction: Option<Direction>) -> bool {
        if !matches!(self.get(id).map(|node| &node.kind), Some(NodeKind::View(_))) {
            return false;
        }
        let slot = &mut self.nodes[id.index() as usize];
        if slot.direction == direction {
            return false;
        }
        slot.direction = direction;
        self.touch(id);
        true
    }

    /// The text selection setting declared on this Text or View, before
    /// inheritance. Like [`local_direction`](Self::local_direction), it is
    /// omitted from structural node snapshots.
    pub fn local_selectable(&self, id: NodeId) -> Option<bool> {
        self.get(id)?;
        self.nodes[id.index() as usize].selectable
    }

    /// The nearest explicit setting, including the node's own.
    pub fn selectable_scope(&self, id: NodeId) -> Option<bool> {
        let mut node = self.get(id)?;
        loop {
            if let Some(selectable) = self.local_selectable(node.id) {
                return Some(selectable);
            }
            node = self.get(node.parent?)?;
        }
    }

    /// Set whether the text of a Text or View can be selected, or clear the
    /// setting to restore inheritance. Returns `false` for another kind of
    /// node and when nothing changes.
    pub fn set_selectable(&mut self, id: NodeId, selectable: Option<bool>) -> bool {
        if !matches!(
            self.get(id).map(|node| &node.kind),
            Some(NodeKind::View(_) | NodeKind::Text(_))
        ) {
            return false;
        }
        let slot = &mut self.nodes[id.index() as usize];
        if slot.selectable == selectable {
            return false;
        }
        slot.selectable = selectable;
        self.touch(id);
        self.touch_selectable_heirs(id);
        true
    }

    /// Revise every node that inherits the selectable setting of `id`: what
    /// is painted for it, and kept by its revision, follows that setting.
    pub(crate) fn touch_selectable_heirs(&mut self, id: NodeId) {
        let children = |tree: &Self, id| tree.get(id).map(|node| node.children.clone());
        let mut pending = children(self, id).unwrap_or_default();
        while let Some(id) = pending.pop() {
            if self.local_selectable(id).is_none() {
                pending.extend(children(self, id).unwrap_or_default());
                self.touch(id);
            }
        }
    }

    /// Append a `Text` under `parent`.
    pub fn push_text(
        &mut self,
        parent: NodeId,
        content: impl Into<String>,
        variant: TextVariant,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_text_unchecked(parent, content, variant, style))
    }

    pub fn push_text_unchecked(
        &mut self,
        parent: NodeId,
        content: impl Into<String>,
        variant: TextVariant,
        class: StyleClass,
    ) -> NodeId {
        self.push_text_with_for_id_unchecked(parent, content, variant, class, None)
    }

    /// `push_text_unchecked` variant that also sets [`TextProps::for_id`]
    /// (#581 review round 9) — a separate function rather than growing
    /// `push_text_unchecked`'s own parameter list, mirroring
    /// [`AppTree::push_button`]/[`AppTree::push_button_with_disabled`]'s
    /// own precedent for adding an optional axis after the fact without
    /// breaking every existing caller.
    pub fn push_text_with_for_id_unchecked(
        &mut self,
        parent: NodeId,
        content: impl Into<String>,
        variant: TextVariant,
        class: StyleClass,
        for_id: Option<String>,
    ) -> NodeId {
        let kind = NodeKind::Text(TextProps {
            content: content.into(),
            variant,
            for_id,
        });
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append parsed inline text. The existing text payload carries its
    /// plain projection for consumers such as selectors and accessibility.
    pub fn push_rich_text_unchecked(
        &mut self,
        parent: NodeId,
        rich_text: crate::rich_text::RichText,
        variant: TextVariant,
        class: StyleClass,
    ) -> NodeId {
        let id = self.push_text_unchecked(parent, rich_text.as_str(), variant, class);
        self.nodes[id.index as usize].rich_text = Some(Box::new(rich_text));
        id
    }

    /// Get a text node's inline formatting, if it was created from markup.
    pub fn rich_text(&self, id: NodeId) -> Option<&crate::rich_text::RichText> {
        let NodeKind::Text(text) = &self.get(id)?.kind else {
            return None;
        };
        let rich_text = self.nodes[id.index as usize].rich_text.as_deref()?;
        // The raw mutable lookup also lets callers replace the payload.
        (rich_text.as_str() == text.content).then_some(rich_text)
    }

    /// Append an enabled `Button` under `parent` (original API).
    pub fn push_button(
        &mut self,
        parent: NodeId,
        label: impl Into<String>,
        variant: ButtonVariant,
        class: impl Into<String>,
        on_press: Option<ActionId>,
    ) -> Result<NodeId, ClassParseError> {
        self.push_button_with_disabled(parent, label, variant, class, on_press, false)
    }

    /// Append an enabled `Button` with an already-validated style.
    pub fn push_button_unchecked(
        &mut self,
        parent: NodeId,
        label: impl Into<String>,
        variant: ButtonVariant,
        class: StyleClass,
        on_press: Option<ActionId>,
    ) -> NodeId {
        self.push_button_with_disabled_unchecked(parent, label, variant, class, on_press, false)
    }

    /// Append a `Button` under `parent` with an explicit disabled state.
    #[allow(clippy::too_many_arguments)] // `disabled` (#245/#270) joins the existing load-bearing axes; splitting into a param struct would diverge from every other `push_*` builder in this file.
    pub fn push_button_with_disabled(
        &mut self,
        parent: NodeId,
        label: impl Into<String>,
        variant: ButtonVariant,
        class: impl Into<String>,
        on_press: Option<ActionId>,
        disabled: bool,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self
            .push_button_with_disabled_unchecked(parent, label, variant, style, on_press, disabled))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_button_with_disabled_unchecked(
        &mut self,
        parent: NodeId,
        label: impl Into<String>,
        variant: ButtonVariant,
        class: StyleClass,
        on_press: Option<ActionId>,
        disabled: bool,
    ) -> NodeId {
        let kind = NodeKind::Button(ButtonProps {
            label: label.into(),
            variant,
            on_press,
            disabled,
            details: None,
        });
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `Card` under `parent` — a flex container with themed card
    /// chrome (#270). Mirrors [`AppTree::push_view`] exactly; the only
    /// difference is the `NodeKind` tag a renderer dispatches on.
    pub fn push_card(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_card_unchecked(parent, style))
    }

    pub fn push_card_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::Card(CardProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `ScrollArea` under `parent` — a viewport-clipping container
    /// (#328). Mirrors [`AppTree::push_card`] exactly; the only difference
    /// is the `NodeKind` tag a renderer/layout engine dispatches on.
    pub fn push_scroll_area(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_scroll_area_unchecked(parent, style))
    }

    pub fn push_scroll_area_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::ScrollArea(ScrollAreaProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `Table` under `parent` (#274) — a flex container, same
    /// shape as [`AppTree::push_card`].
    pub fn push_table(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_table_unchecked(parent, style))
    }

    pub fn push_table_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::Table(TableProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `TableCaption` under the table `parent` — see
    /// [`NodeKind::TableCaption`].
    pub fn push_table_caption(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_table_caption_unchecked(parent, style))
    }

    pub fn push_table_caption_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::TableCaption(TableCaptionProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `TableSection` under `parent` (#274) — tagged `<thead>`/
    /// `<tbody>`/`<tfoot>`-equivalent container, see [`NodeKind::TableSection`].
    pub fn push_table_section(
        &mut self,
        parent: NodeId,
        kind: TableSectionKind,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_table_section_unchecked(parent, kind, style))
    }

    pub fn push_table_section_unchecked(
        &mut self,
        parent: NodeId,
        kind: TableSectionKind,
        class: StyleClass,
    ) -> NodeId {
        let node_kind = NodeKind::TableSection(TableSectionProps { kind });
        self.alloc_and_attach(parent, node_kind, class)
    }

    /// Append a `TableRow` under `parent` (#274) — see
    /// [`NodeKind::TableRow`].
    pub fn push_table_row(
        &mut self,
        parent: NodeId,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_table_row_unchecked(parent, style))
    }

    pub fn push_table_row_unchecked(&mut self, parent: NodeId, class: StyleClass) -> NodeId {
        let kind = NodeKind::TableRow(TableRowProps::default());
        self.alloc_and_attach(parent, kind, class)
    }

    /// Append a `TableCell` under `parent` (#274) — see
    /// [`NodeKind::TableCell`]. `kind` distinguishes a shadcn `TableHead`
    /// column header (`<th scope="col">`), a row header (`<th
    /// scope="row">`), and a plain `TableCell` (`<td>`) — see
    /// [`TableCellKind`]'s own doc.
    pub fn push_table_cell(
        &mut self,
        parent: NodeId,
        kind: TableCellKind,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_table_cell_unchecked(parent, kind, style))
    }

    pub fn push_table_cell_unchecked(
        &mut self,
        parent: NodeId,
        kind: TableCellKind,
        class: StyleClass,
    ) -> NodeId {
        let node_kind = NodeKind::TableCell(TableCellProps {
            kind,
            ..Default::default()
        });
        self.alloc_and_attach(parent, node_kind, class)
    }

    /// Set the columns a `TableCell` takes; 0 counts as 1 and more than
    /// [`MAX_COL_SPAN`] as that. Whether it changed.
    pub fn set_table_cell_col_span(&mut self, id: NodeId, col_span: u16) -> bool {
        let col_span = col_span.clamp(1, MAX_COL_SPAN);
        let changed = match self.node_mut(id).map(|node| &mut node.kind) {
            Some(NodeKind::TableCell(props)) if props.col_span != col_span => {
                props.col_span = col_span;
                true
            }
            _ => false,
        };
        if changed {
            self.touch(id);
        }
        changed
    }

    /// Append a `TextField` under `parent` (#312): a single-line editable
    /// text input, with its caret placed at `value`'s end. `id` (#405) is
    /// the HTML `id` attribute `mikui-web` sets on the rendered `<input>`
    /// when present — see [`TextFieldProps::id`].
    #[allow(clippy::too_many_arguments)] // mirrors `push_button_with_disabled`'s own escape hatch.
    pub fn push_text_field(
        &mut self,
        parent: NodeId,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        class: impl Into<String>,
        disabled: bool,
        invalid: bool,
        id: Option<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(
            self.push_text_field_unchecked(
                parent,
                value,
                placeholder,
                style,
                disabled,
                invalid,
                id,
            ),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_text_field_unchecked(
        &mut self,
        parent: NodeId,
        value: impl Into<String>,
        placeholder: impl Into<String>,
        class: StyleClass,
        disabled: bool,
        invalid: bool,
        id: Option<String>,
    ) -> NodeId {
        let mut props = TextFieldProps::new(value);
        props.placeholder = placeholder.into();
        props.disabled = disabled;
        props.invalid = invalid;
        props.id = id;
        self.alloc_and_attach(parent, NodeKind::TextField(props), class)
    }

    /// Append an `Image` under `parent` (#196). `width`/`height` are the
    /// intrinsic size `mikui-layout` measures the leaf by.
    pub fn push_image(
        &mut self,
        parent: NodeId,
        source: ImageSource,
        fit: ImageFit,
        width: u32,
        height: u32,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(self.push_image_unchecked(parent, source, fit, width, height, style))
    }

    pub fn push_image_unchecked(
        &mut self,
        parent: NodeId,
        source: ImageSource,
        fit: ImageFit,
        width: u32,
        height: u32,
        class: StyleClass,
    ) -> NodeId {
        self.push_image_props_unchecked(
            parent,
            ImageProps {
                source,
                fit,
                width,
                height,
                alt: None,
            },
            class,
        )
    }

    /// Append an image with its text alternative and a validated class.
    pub fn push_image_props_unchecked(
        &mut self,
        parent: NodeId,
        props: ImageProps,
        class: StyleClass,
    ) -> NodeId {
        self.alloc_and_attach(parent, NodeKind::Image(props), class)
    }

    /// Append an `Icon` element under `parent` (#1199). The payload carries
    /// parsed vector data (#1250), so there is nothing to validate here.
    pub fn push_icon_unchecked(
        &mut self,
        parent: NodeId,
        props: IconProps,
        class: StyleClass,
    ) -> NodeId {
        self.alloc_and_attach(parent, NodeKind::Icon(props), class)
    }

    /// Associate registrations created by a control with its node. Custom
    /// props may also reference actions owned by other nodes or the host.
    /// Only the builder knows which registrations it owns.
    #[doc(hidden)]
    pub fn own_actions(&mut self, node: NodeId, actions: impl IntoIterator<Item = ActionId>) {
        debug_assert!(self.get(node).is_some());
        for action in actions {
            self.own_action(node, action);
        }
    }

    /// Append a custom (registry-style) node under `parent`. Used by the
    /// `TestWidget` extension proof and any downstream component the
    /// binding's lowering registry exposes.
    pub fn push_custom(
        &mut self,
        parent: NodeId,
        type_name: impl Into<String>,
        props: serde_json::Value,
        class: impl Into<String>,
    ) -> Result<NodeId, ClassParseError> {
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let kind = NodeKind::Custom {
            type_name: type_name.into(),
            props,
        };
        Ok(self.alloc_and_attach(parent, kind, style))
    }

    /// Build a custom leaf whose newly registered callbacks are released
    /// with the leaf. Validate the class before allocating any callbacks.
    /// If the builder unwinds, retire the partial leaf and its callbacks.
    pub fn push_custom_with_actions(
        &mut self,
        parent: NodeId,
        type_name: impl Into<String>,
        class: impl Into<String>,
        props: impl FnOnce(&mut ActionRegistry) -> serde_json::Value,
    ) -> Result<NodeId, ClassParseError> {
        let id = self.push_custom(parent, type_name, serde_json::Value::Null, class)?;
        let value = self.with_owned_actions(id, |tree| props(tree.actions_mut()));
        if let NodeKind::Custom { props, .. } = &mut self.node_mut(id).expect("just inserted").kind
        {
            *props = value;
        }
        Ok(id)
    }

    // ---- in-place mutation for already-built nodes (#177) ----
    //
    // An embedding host that ticks the tree every frame (a HUD health
    // value, a score counter, …) writes the same value on most frames.
    // These setters compare before writing: an unchanged value returns
    // `false` and never touches `mark_dirty`, so a host can call them
    // unconditionally every frame without forcing a rebuild — and without
    // allocating, since `content: &str` (not `impl Into<String>`) keeps
    // the caller from allocating a `String` before the comparison runs.

    /// Overwrite a `Text` node's content in place. Returns `false` (no
    /// mutation, tree stays clean) when `content` already matches, `true`
    /// when it changed (the tree is now dirty). `false` is also returned
    /// if `id` is stale/missing or does not name a `Text` node.
    pub fn set_text(&mut self, id: NodeId, content: &str) -> bool {
        let changed = {
            let Some(node) = self.node_mut(id) else {
                return false;
            };
            let NodeKind::Text(text) = &mut node.kind else {
                return false;
            };
            if text.content == content {
                false
            } else {
                text.content.clear();
                text.content.push_str(content);
                true
            }
        };
        if changed {
            self.nodes[id.index as usize].rich_text = None;
            self.touch(id);
        }
        changed
    }

    /// [`AppTree::set_text`] for inline text, which keeps its formatting. The
    /// same words with another formatting are a change too.
    pub fn set_rich_text(&mut self, id: NodeId, rich_text: crate::rich_text::RichText) -> bool {
        if !matches!(self.get(id).map(|node| &node.kind), Some(NodeKind::Text(_)))
            || self.rich_text(id) == Some(&rich_text)
        {
            return false;
        }
        if !self.set_text(id, rich_text.as_str()) {
            self.touch(id);
        }
        self.nodes[id.index as usize].rich_text = Some(Box::new(rich_text));
        true
    }

    /// Overwrite a `Button` node's label in place. Same no-op-on-equal
    /// contract as [`AppTree::set_text`].
    pub fn set_button_label(&mut self, id: NodeId, label: &str) -> bool {
        let Some(NodeKind::Button(button)) = self.get(id).map(|node| &node.kind) else {
            return false;
        };
        self.set_button_state(id, label, button.disabled)
    }

    /// Set a Button's label and disabled state in one tracked mutation.
    /// Keeps the node, variant and action. Equal or invalid targets return false.
    pub fn set_button_state(&mut self, id: NodeId, label: &str, disabled: bool) -> bool {
        let changed = {
            let Some(node) = self.node_mut(id) else {
                return false;
            };
            let NodeKind::Button(button) = &mut node.kind else {
                return false;
            };
            let disabled = disabled || button.details.as_ref().is_some_and(|d| d.loading.is_some());
            if button.label == label && button.disabled == disabled {
                false
            } else {
                if button.label != label {
                    button.label.clear();
                    button.label.push_str(label);
                }
                button.disabled = disabled;
                true
            }
        };
        if changed {
            self.touch(id);
        }
        changed
    }

    /// The class of a node, with what plain text inherits from the nodes
    /// around it (see [`Self::inherited_text`]). The DOM gets it through CSS.
    pub(crate) fn resolve_style(
        &self,
        parent: Option<NodeId>,
        kind: &NodeKind,
        class: &StyleClass,
    ) -> Result<ResolvedStyle, ClassParseError> {
        let mut style = class.parse()?;
        drop_unused_aspect(kind, &mut style);
        if inherits_text(kind) {
            let (size, leading) = self.inherited_text(parent);
            style.inherit_text(size, leading);
        }
        Ok(style)
    }

    /// The text size and leading that `parent` passes on. Containers and the
    /// parts of a table pass on their own, up to the first size. A table gives
    /// its text 14px on the paired line. Any other node sets its own type.
    fn inherited_text(&self, parent: Option<NodeId>) -> InheritedText {
        let mut chain = Vec::new();
        let mut at = parent;
        while let Some(node) = at.and_then(|id| self.get(id)) {
            chain.push(node);
            if !passes_text(&node.kind) || node.resolved.text_size.is_some() || own_type(&node.kind)
            {
                break;
            }
            at = node.parent;
        }
        let outer_first = chain.into_iter().rev();
        outer_first.fold((None, None), |above, node| text_below(node, above))
    }

    /// Resolve again one node's own class, and stamp it if the style changed.
    fn restyle(&mut self, id: NodeId) {
        let Some(node) = self.get(id) else { return };
        let Ok(style) = self.resolve_style(node.parent, &node.kind, &node.class) else {
            return;
        };
        if node.resolved != style {
            if let Some(node) = self.node_mut(id) {
                node.resolved = style;
            }
            self.touch(id);
        }
    }

    /// Resolve again the text that inherits through `from`. What is inherited
    /// is carried down, so that a deep tree is gone through once.
    pub(crate) fn refresh_inherited_text(&mut self, from: NodeId) {
        let Some(node) = self.get(from) else { return };
        let below = text_below(node, self.inherited_text(node.parent));
        let mut pending = Vec::new();
        self.push_text_children(from, below, &mut pending);
        let mut changed = Vec::new();
        while let Some((id, above)) = pending.pop() {
            let Some(node) = self.get(id) else { continue };
            if inherits_text(&node.kind) {
                let Ok(mut style) = node.class.parse() else {
                    continue;
                };
                style.inherit_text(above.0, above.1);
                // Only the type: a host may have set the rest itself.
                let mut next = node.resolved.clone();
                next.text_size = style.text_size;
                next.leading = style.leading;
                next.leading_none = style.leading_none;
                if node.resolved != next {
                    if let Some(node) = self.node_mut(id) {
                        node.resolved = next;
                        changed.push(id);
                    }
                }
            } else if passes_text(&node.kind)
                // A nearer size hides everything further out, as a table does.
                && node.resolved.text_size.is_none()
                && !own_type(&node.kind)
            {
                let below = text_below(node, above);
                self.push_text_children(id, below, &mut pending);
            }
        }
        self.touch_all(&changed);
    }

    /// The children of `id`, and the rows that a windowed area holds aside.
    fn push_text_children(
        &self,
        id: NodeId,
        inherited: InheritedText,
        pending: &mut Vec<(NodeId, InheritedText)>,
    ) {
        let Some(node) = self.get(id) else { return };
        let children = node.children.iter().copied();
        let aside = self.parked_windowed_rows(id);
        pending.extend(children.chain(aside).map(|child| (child, inherited)));
    }

    /// Replace a node's class string in place, re-resolving its style —
    /// same no-op-on-equal, same-`NodeId`-survives contract as
    /// [`AppTree::set_text`] (#268). Returns `false` (no mutation) when
    /// `class` already matches `node.class.raw()`, when `id` is
    /// stale/missing, or on a parse error (never today — see
    /// [`StyleClass::parse`]).
    pub fn set_class(&mut self, id: NodeId, class: &str) -> Result<bool, ClassParseError> {
        let Some(node) = self.get(id) else {
            return Ok(false);
        };
        if node.class.raw() == class {
            return Ok(false);
        }
        let mut next = node.class.clone();
        next.set_raw(class);
        let resolved = self.resolve_style(node.parent, &node.kind, &next)?;
        let passed_on = |style: &ResolvedStyle| (style.text_size, style.leading_variant());
        let passes_other = passed_on(&node.resolved) != passed_on(&resolved);
        let repaints_cells =
            handed_down(&node.kind, &node.resolved) != handed_down(&node.kind, &resolved);
        if let Some(node) = self.node_mut(id) {
            node.class = next;
            node.resolved = resolved;
        }
        self.touch(id);
        if passes_other {
            self.refresh_inherited_text(id);
        }
        if repaints_cells {
            self.repaint_cells(id);
        }
        Ok(true)
    }

    /// A Table's texts take from above what [`handed_down`] names, so what is
    /// kept of their painting goes when a node above them changes it.
    pub(crate) fn repaint_cells(&mut self, id: NodeId) {
        let in_table = std::iter::successors(Some(id), |&at| self.get(at)?.parent)
            .any(|at| matches!(self.get(at).map(|n| &n.kind), Some(NodeKind::Table(_))));
        if !in_table {
            return;
        }
        let mut pending = Vec::new();
        let mut below = Vec::new();
        self.push_text_children(id, (None, None), &mut pending);
        while let Some((child, above)) = pending.pop() {
            below.push(child);
            self.push_text_children(child, above, &mut pending);
        }
        self.touch_all(&below);
    }

    /// Wholesale replace a `Text` node's content *and* variant in one
    /// touch — the "replace a node's props in place" half of #268, for
    /// callers that need to change more than [`AppTree::set_text`]'s
    /// single field without losing the node's identity. No-op-on-equal:
    /// returns `false` if both fields already match (and does not touch
    /// the tree), `false` if `id` is stale/missing or not a `Text` node.
    pub fn set_text_props(&mut self, id: NodeId, content: &str, variant: TextVariant) -> bool {
        let (content_changed, variant_changed) = {
            let Some(node) = self.node_mut(id) else {
                return false;
            };
            let NodeKind::Text(text) = &mut node.kind else {
                return false;
            };
            let content_changed = text.content != content;
            let variant_changed = text.variant != variant;
            if !content_changed && !variant_changed {
                return false;
            }
            if content_changed {
                text.content.clear();
                text.content.push_str(content);
            }
            text.variant = variant;
            (content_changed, variant_changed)
        };
        if content_changed {
            self.nodes[id.index as usize].rich_text = None;
        }
        self.touch(id);
        if variant_changed {
            self.restyle(id);
        }
        true
    }

    /// Wholesale replace a `Button` node's label, variant, and
    /// `on_press` action in one touch. Same no-op-on-equal contract as
    /// [`AppTree::set_text_props`].
    pub fn set_button_props(
        &mut self,
        id: NodeId,
        label: &str,
        variant: ButtonVariant,
        on_press: Option<ActionId>,
    ) -> bool {
        let before = crate::reconcile::named_actions(self, id);
        let changed = {
            let Some(node) = self.node_mut(id) else {
                return false;
            };
            let NodeKind::Button(button) = &mut node.kind else {
                return false;
            };
            if button.label == label && button.variant == variant && button.on_press == on_press {
                false
            } else {
                if button.label != label {
                    button.label.clear();
                    button.label.push_str(label);
                }
                button.variant = variant;
                button.on_press = on_press;
                true
            }
        };
        if changed {
            for action in before {
                self.actions.forget_namer(action, id);
            }
            self.note_names(id);
            self.touch(id);
        }
        changed
    }

    /// Apply a text-edit result (#312) to an existing `TextField` node:
    /// `value`/`caret`/`anchor` together, in one touch, the same
    /// no-op-on-equal contract as [`AppTree::set_text_props`]/
    /// [`AppTree::set_button_props`]. Every backend's live-edit path
    /// (`mikui-graphics`'s keyboard routing, `mikui-web`'s `oninput`/`onblur`,
    /// `mikui-console`'s typed-input loop) calls this rather than reaching
    /// into `NodeKind::TextField` directly, so caret/anchor clamping lives
    /// in one place instead of three.
    ///
    /// `value` is stripped of line breaks (single-line field, same as
    /// [`TextFieldProps::new`]); `caret`/`anchor` are clamped to
    /// `[0, value.len()]` and snapped down to the nearest UTF-8 char
    /// boundary. A byte offset computed against the text a backend *had*,
    /// just before replacing it with `value`, must never panic whatever
    /// later slices `value` at that offset (e.g.
    /// `mikui_graphics::components::text_field`'s caret-placement math) —
    /// clamping here means every caller gets that safety for free instead
    /// of re-deriving it three times.
    ///
    /// While the field composes, the write is held (see
    /// [`begin_text_composition`](Self::begin_text_composition)) and this
    /// returns `false`, as nothing on screen changes.
    pub fn set_text_field_value(
        &mut self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) -> bool {
        if self.refuses_text(id, value) {
            return false;
        }
        if self.is_composing(id) {
            self.hold_field_write(id, value, caret, anchor);
            return false;
        }
        // The last write wins, also when it repeats the text on screen.
        self.dropped_held.remove(&id);
        self.update_text_field(id, value, caret, anchor, None).0
    }

    fn refuses_text(&self, id: NodeId, value: &str) -> bool {
        let start = self.composition_start(id);
        self.get(id).is_some_and(|node| {
            matches!(&node.kind, NodeKind::TextField(field) if start.unwrap_or(&field.value) != value)
        }) && self.is_read_only(id)
    }

    pub(super) fn is_read_only(&self, id: NodeId) -> bool {
        self.get(id).is_some_and(|node| {
            node.class
                .raw()
                .split_whitespace()
                .any(|token| token == "readonly")
        })
    }

    /// A user's edit of a `TextField`. It writes like
    /// [`set_text_field_value`](Self::set_text_field_value) and, when the
    /// text changes, queues a report for the field's change handler. Hosts
    /// call this for user edits and then fire what
    /// [`take_action_report`](Self::take_action_report) returns. No handler
    /// runs inside this call.
    ///
    /// Nothing is queued for a disabled field, or during a composition (see
    /// [`begin_text_composition`](Self::begin_text_composition)). A field made
    /// read-only during a composition takes the user's edits until the end.
    pub fn edit_text_field(
        &mut self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) -> bool {
        // A composing text is filtered when it ends.
        let number = (!self.is_composing(id))
            .then(|| self.number_edit(id, value, caret, anchor))
            .flatten();
        let (value, caret, anchor) = number
            .as_ref()
            .map_or((value, caret, anchor), |(value, caret, anchor)| {
                (value.as_str(), *caret, *anchor)
            });
        // Made read-only meanwhile: refusing would lose the composed text.
        if !self.is_composing(id) && self.refuses_text(id, value) {
            return false;
        }
        let (changed, text_changed) = self.update_text_field(id, value, caret, anchor, None);
        if text_changed {
            if self.is_composing(id) {
                self.forget_preedit(id);
            } else {
                self.queue_text_report(id);
            }
        }
        changed
    }

    /// A user's edit of a textarea: `props` replace the node's, also during a
    /// composition. When the text changes, a report is queued as for
    /// [`edit_text_field`](Self::edit_text_field). Returns whether anything
    /// changed. A read-only textarea refuses a change of its text, as a
    /// `TextField` does.
    pub fn edit_textarea(&mut self, id: NodeId, props: &serde_json::Value) -> bool {
        let text = |tree: &Self| match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
                Some(props["value"].clone())
            }
            _ => None,
        };
        let Some(before) = text(self) else {
            return false;
        };
        // Made read-only meanwhile: refusing would lose the composed text.
        if !self.is_composing(id) && self.is_read_only(id) && props["value"] != before {
            return false;
        }
        let changed = self.write_custom_props(id, props);
        if text(self) != Some(before) {
            if self.is_composing(id) {
                self.forget_preedit(id);
            } else {
                self.queue_text_report(id);
            }
        }
        changed
    }

    /// The oldest queued report whose action still exists. Release every
    /// borrow of the tree the handler may need before firing it.
    pub fn take_action_report(&mut self) -> Option<(ActionId, ActionValue)> {
        while let Some((action, value)) = self.reports.pop_front() {
            if self.actions.contains(action) {
                return Some((action, value));
            }
        }
        None
    }

    /// Make `action` the change handler of a `TextField` or textarea. The node
    /// owns it,
    /// as with [`own_action`](Self::own_action), and a previous handler is
    /// removed.
    pub fn set_text_change_action(&mut self, id: NodeId, action: ActionId) -> bool {
        if !self.is_editor(id) || !self.own_action(id, action) {
            return false;
        }
        if let Some(previous) = self
            .text_change_action(id)
            .filter(|previous| *previous != action)
        {
            self.actions.remove(previous);
        }
        self.set_binding(id, TextChange(action));
        self.declare_ids::<TextChange>(id);
        self.set_action_purpose(action, "on_change");
        true
    }

    pub fn text_change_action(&self, id: NodeId) -> Option<ActionId> {
        self.binding::<TextChange>(id).map(|change| change.0)
    }

    /// Set a TextField's validation flag in place. Keeps identity, value,
    /// selection, focus and HTML id. Returns `false` when unchanged, stale or
    /// not a TextField.
    pub fn set_text_field_invalid(&mut self, id: NodeId, invalid: bool) -> bool {
        let changed = match self.node_mut(id).map(|node| &mut node.kind) {
            Some(NodeKind::TextField(props)) if props.invalid != invalid => {
                props.invalid = invalid;
                true
            }
            _ => false,
        };
        if changed {
            self.touch(id);
        }
        changed
    }

    /// Set a TextField's edit state, placeholder and disabled flag in one
    /// tracked mutation. Keeps its identity, HTML id and validation state.
    /// An enclosing disabled scope keeps the input disabled.
    /// Text and selection use the same normalization as [Self::set_text_field_value].
    /// While the field composes, they are held as there, and only the
    /// placeholder and disabled flag change now.
    pub fn set_text_field_state(
        &mut self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
        placeholder: &str,
        disabled: bool,
    ) -> bool {
        if self.is_composing(id) {
            self.hold_field_write(id, value, caret, anchor);
            return self.set_text_field_presentation(id, placeholder, disabled);
        }
        self.dropped_held.remove(&id);
        self.update_text_field(id, value, caret, anchor, Some((placeholder, disabled)))
            .0
    }

    /// Set a TextField's placeholder and disabled flag, and write no text. For
    /// a change that must not count as a write of the text while the field
    /// composes. Returns `false` when unchanged, stale or not a TextField.
    pub fn set_text_field_presentation(
        &mut self,
        id: NodeId,
        placeholder: &str,
        disabled: bool,
    ) -> bool {
        let Some(NodeKind::TextField(field)) = self.get(id).map(|node| &node.kind) else {
            return false;
        };
        let (value, caret, anchor) = (field.value.clone(), field.caret, field.anchor);
        self.update_text_field(id, &value, caret, anchor, Some((placeholder, disabled)))
            .0
    }

    /// Returns whether anything changed, and whether the text did.
    fn update_text_field(
        &mut self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
        presentation: Option<(&str, bool)>,
    ) -> (bool, bool) {
        let presentation = presentation
            .map(|(placeholder, disabled)| (placeholder, disabled || self.inherits_disabled(id)));
        let value = strip_line_breaks(value);
        let caret = clamp_to_char_boundary(&value, caret);
        let anchor = anchor
            .map(|a| clamp_to_char_boundary(&value, a))
            .filter(|a| *a != caret);
        let mut text_changed = false;
        let changed = {
            let Some(node) = self.node_mut(id) else {
                return (false, false);
            };
            let NodeKind::TextField(field) = &mut node.kind else {
                return (false, false);
            };
            let mut changed =
                field.value != *value || field.caret != caret || field.anchor != anchor;
            if field.value != *value {
                text_changed = true;
                field.value.clear();
                field.value.push_str(&value);
            }
            field.caret = caret;
            field.anchor = anchor;
            if let Some((placeholder, disabled)) = presentation {
                if field.placeholder != placeholder {
                    field.placeholder.clear();
                    field.placeholder.push_str(placeholder);
                    changed = true;
                }
                changed |= field.disabled != disabled;
                field.disabled = disabled;
            }
            changed
        };
        if changed {
            self.touch(id);
        }
        if text_changed {
            self.count_text_change(id);
        }
        (changed, text_changed)
    }

    pub(crate) fn count_text_change(&mut self, id: NodeId) {
        *self.text_changes.entry(id).or_default() += 1;
    }

    /// A number that moves each time the text of this `TextField` changes, by
    /// the user, a program or a view. It says nothing about the text: a host
    /// that may not read one, as of a password, compares it to know that the
    /// text is another.
    pub fn text_field_changes(&self, id: NodeId) -> u64 {
        self.text_changes.get(&id).copied().unwrap_or(0)
    }

    /// Wholesale replace a `Custom` node's `props` payload (`type_name`
    /// stays fixed — swapping it is a different node kind, not a props
    /// update). Same no-op-on-equal contract as [`AppTree::set_text_props`].
    ///
    /// Takes `props: &serde_json::Value` (not by value) for the same
    /// reason [`AppTree::set_text`] takes `content: &str`: a host ticking
    /// this every frame with an unchanged value must not pay for building
    /// (or cloning) a `Value` just to discover it matches. The clone only
    /// happens on the actually-changed path for ordinary nodes. A control
    /// inside a disabled Field or FieldSet must keep an object payload and
    /// its effective disabled flag, even if the replacement omits the flag.
    ///
    /// This is a program's write. While a textarea composes, `value`, `caret`,
    /// `anchor` and `preferred_column` are held (see
    /// [`begin_text_composition`](Self::begin_text_composition)) and every
    /// other property applies now. `props` with a `value` count as a write of
    /// the text even when it is the one on screen, so leave these out to
    /// change something else only.
    pub fn set_custom_props(&mut self, id: NodeId, props: &serde_json::Value) -> bool {
        match self.hold_props(id, props) {
            Some(now) => self.write_custom_props(id, &now),
            None => self.write_custom_props(id, props),
        }
    }

    fn write_custom_props(&mut self, id: NodeId, props: &serde_json::Value) -> bool {
        let mut effective;
        let props = if self.field_slot(id) == Some(FieldSlot::Control)
            && self.inherits_disabled(id)
            && props["disabled"] != true
        {
            if !props.is_object() {
                return false;
            }
            effective = props.clone();
            effective["disabled"] = true.into();
            &effective
        } else {
            props
        };
        let before = crate::reconcile::named_actions(self, id);
        let changed = {
            let Some(node) = self.node_mut(id) else {
                return false;
            };
            let NodeKind::Custom { props: current, .. } = &mut node.kind else {
                return false;
            };
            if current == props {
                false
            } else {
                *current = props.clone();
                true
            }
        };
        if changed {
            for action in before {
                self.actions.forget_namer(action, id);
            }
            self.note_names(id);
            self.touch(id);
        }
        changed
    }

    /// Set a node's rotation in place (#267), radians, independent of any
    /// animation system — see [`Transform`]'s own doc comment for the unit
    /// and pivot convention. Same no-op-on-equal, no-touch-on-unchanged
    /// contract as [`AppTree::set_text`]: a host ticking this every frame
    /// with the same value pays nothing beyond the comparison. Non-finite
    /// input (`NaN`/`±inf`) is rejected as a no-op rather than stored — a
    /// host computing a bad angle must not be able to dirty the tree every
    /// frame with it. `-0.0` normalizes to `0.0` so it compares as identity
    /// (see [`Transform`]'s bitwise `Eq`) and is omitted from the snapshot.
    ///
    /// This writes the host's part, which is added to what the component
    /// declares. What a view's build writes here stays in the tree it was
    /// built in and never reaches the live one; a component declares with
    /// [`AppTree::declare_transform`].
    ///
    /// Returns whether the drawn value changed: `false` if `id` is
    /// stale/missing, and also when the value is stored but draws the same.
    pub fn set_rotation(&mut self, id: NodeId, rotation: f32) -> bool {
        if !rotation.is_finite() {
            return false;
        }
        let rotation = if rotation == 0.0 { 0.0 } else { rotation };
        self.animate(id, |animated| animated.rotation = rotation)
    }

    /// Set a node's uniform scale in place (#267), around its own rect
    /// center. Same no-op-on-equal, no-allocation, non-finite-rejected
    /// contract as [`AppTree::set_rotation`], and like it the host's part,
    /// here multiplied by the declared one. `0.0` is accepted (a
    /// legitimate scale-to-nothing tween endpoint); negative values are
    /// accepted too — a renderer that cannot represent a flip documents
    /// that gap rather than this setter silently clamping it away. Returns
    /// whether the drawn value changed.
    pub fn set_scale(&mut self, id: NodeId, scale: f32) -> bool {
        if !scale.is_finite() {
            return false;
        }
        let scale = if scale == 0.0 { 0.0 } else { scale };
        self.animate(id, |animated| animated.scale = scale)
    }

    /// Set a node's opacity in place (#267), clamped to `[0.0, 1.0]`. Same
    /// no-op-on-equal, no-allocation contract as [`AppTree::set_rotation`];
    /// non-finite input is rejected as a no-op (clamping `NaN` has no
    /// sensible result). This is the host's part, multiplied by the declared
    /// one. Returns whether the drawn value changed: under a declared opacity
    /// of `0.0` the value is kept and the call returns `false`.
    pub fn set_opacity(&mut self, id: NodeId, opacity: f32) -> bool {
        if !opacity.is_finite() {
            return false;
        }
        let opacity = opacity.clamp(0.0, 1.0);
        let opacity = if opacity == 0.0 { 0.0 } else { opacity };
        self.animate(id, |animated| animated.opacity = opacity)
    }

    /// Declare what a component gives a node's transform, in place of what was
    /// declared before. It follows the view from run to run, and combines with
    /// what a host animates (see [`Transform`]). The identity declares nothing.
    ///
    /// The values are taken as the host's setters take them: a transform with
    /// a non-finite value is rejected whole, the opacity is clamped to
    /// `[0.0, 1.0]` and `-0.0` normalizes to `0.0`. Returns whether the drawn
    /// value changed, and only then marks the node.
    pub fn declare_transform(&mut self, id: NodeId, declared: Transform) -> bool {
        let Transform {
            rotation,
            scale,
            opacity,
        } = declared;
        if !(rotation.is_finite() && scale.is_finite() && opacity.is_finite()) {
            return false;
        }
        let normal = |value: f32| if value == 0.0 { 0.0 } else { value };
        let declared = Transform {
            rotation: normal(rotation),
            scale: normal(scale),
            opacity: normal(opacity.clamp(0.0, 1.0)),
        };
        let Some(animated) = self.animated_transform(id) else {
            return false;
        };
        let changed = self.write_transform(id, declared, animated);
        if changed {
            self.touch(id);
        }
        changed
    }

    /// [`AppTree::declare_transform`] for the opacity alone: the declared
    /// rotation and scale stay.
    pub fn declare_opacity(&mut self, id: NodeId, opacity: f32) -> bool {
        let Some(declared) = self.declared_transform(id) else {
            return false;
        };
        self.declare_transform(
            id,
            Transform {
                opacity,
                ..declared
            },
        )
    }

    /// What a component declares for `id`, the identity when it declares
    /// nothing. `None` if `id` is stale/missing.
    pub fn declared_transform(&self, id: NodeId) -> Option<Transform> {
        self.get(id)?;
        let parts = self.nodes[id.index() as usize].transform_parts;
        Some(parts.map_or_else(Transform::default, |parts| parts.declared))
    }

    /// What a host animates on `id`: what [`AppTree::set_rotation`],
    /// [`AppTree::set_scale`] and [`AppTree::set_opacity`] last wrote. A host
    /// that reads a value to write it back reads this one. `None` if `id` is
    /// stale/missing.
    pub fn animated_transform(&self, id: NodeId) -> Option<Transform> {
        let node = self.get(id)?;
        let parts = self.nodes[id.index() as usize].transform_parts;
        Some(parts.map_or(node.transform, |parts| parts.animated))
    }

    /// Change the host's part and mark the node if it then draws differently.
    fn animate(&mut self, id: NodeId, write: impl FnOnce(&mut Transform)) -> bool {
        let (Some(declared), Some(mut animated)) =
            (self.declared_transform(id), self.animated_transform(id))
        else {
            return false;
        };
        write(&mut animated);
        let changed = self.write_transform(id, declared, animated);
        if changed {
            self.touch(id);
        }
        changed
    }

    /// Keep both parts and draw them. Returns whether the drawn value changed,
    /// and marks nothing: that is the caller's to do.
    pub(crate) fn write_transform(
        &mut self,
        id: NodeId,
        declared: Transform,
        animated: Transform,
    ) -> bool {
        let parts = (!declared.is_identity()).then_some(TransformParts { declared, animated });
        let drawn = parts.map_or(animated, |parts| parts.drawn());
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        let changed = node.transform != drawn;
        node.transform = drawn;
        self.nodes[id.index() as usize].transform_parts = parts;
        changed
    }

    /// Reorder `parent`'s children in place: `order` must be a
    /// permutation of `parent`'s current children (same `NodeId`s, any
    /// sequence) — every child keeps its identity, no node is removed or
    /// re-added (#268). Returns `false` (no mutation) when `parent` is
    /// stale/missing, `order` is not a permutation of the current
    /// children (wrong length or a `NodeId` that doesn't belong), or
    /// `order` already matches the current sequence.
    ///
    /// Only `parent` is touched — not its children — so a child's own
    /// [`AppTree::subtree_revision`] is unaffected by its siblings moving
    /// around it, which lets a per-subtree render cache (keyed by
    /// `NodeId` + the child's own layout rect, e.g. `mikui-graphics`'s
    /// `WalkCache`) keep reusing that child's cached paint output after a
    /// reorder.
    pub fn reorder_children(&mut self, parent: NodeId, order: &[NodeId]) -> bool {
        let Some(node) = self.get(parent) else {
            return false;
        };
        if node.children == order {
            return false;
        }
        if order.len() != node.children.len() {
            return false;
        }
        // Validate `order` is a permutation of the current children
        // before mutating anything.
        let mut remaining: std::collections::HashSet<_> = node.children.iter().collect();
        if !order.iter().all(|id| remaining.remove(id)) {
            return false;
        }
        let Some(node) = self.get_mut(parent) else {
            return false;
        };
        node.children.clear();
        node.children.extend_from_slice(order);
        self.touch(parent);
        true
    }

    pub(crate) fn alloc_and_attach(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        class: StyleClass,
    ) -> NodeId {
        assert!(
            self.get(parent).is_some(),
            "AppTree::push_*: parent NodeId {parent:?} is stale or never existed"
        );
        let id = self.attach_new(parent, kind, class);
        self.touch(id);
        id
    }

    /// A new node under `parent`, not yet stamped as a change.
    fn attach_new(&mut self, parent: NodeId, kind: NodeKind, class: StyleClass) -> NodeId {
        let id = self.alloc_node(Some(parent), kind, class);
        #[cfg(debug_assertions)]
        {
            // Only the line passes from a parent to what is made under it.
            let source = crate::source::current().unwrap_or_else(|| self.source(parent));
            let meta = source.map(|source| {
                Box::new(NodeMeta {
                    source: Some(source),
                })
            });
            self.nodes[id.index as usize].meta = meta;
        }
        // Attach to parent in a second step so the borrow checker is happy.
        if let Some(parent_node) = self.node_mut(parent) {
            parent_node.children.push(id);
        }
        self.note_names(id);
        id
    }

    /// An empty View under `area` that is a temporary row from the start.
    pub(crate) fn push_temporary_row(&mut self, area: NodeId) -> NodeId {
        let kind = NodeKind::View(ViewProps::default());
        let row = self.attach_new(area, kind, StyleClass::default());
        self.temporary_rows.push(row);
        self.touch(row);
        row
    }

    /// Remove `id` and every descendant, releasing each freed slot's
    /// `NodeId` index back to `alloc_node`'s `free` pool and
    /// unregistering node-owned callbacks and removed buttons’ actions. Returns the
    /// removed node (the subtree root only, not its descendants), or `None`
    /// if `id` is stale/missing **or names the root** — the root has no
    /// parent to detach from and the tree always carries exactly one, so
    /// removing it is rejected the same way a stale id is.
    ///
    /// Each freed slot's generation is bumped here, at removal time (not
    /// deferred to the next `alloc_node` reuse) — see
    /// [`NodeId`]'s docs: a lookup against the pre-removal id must return
    /// `None` immediately, not only after the slot happens to be recycled.
    ///
    /// Two `Button`s may share one [`ActionId`] (the C and Python bindings'
    /// `register_callback` allow it: hand the same id to two `*_child` calls).
    /// An action of the removed nodes that a node outside them still names is
    /// kept, and then belongs to such a node, so it goes with the last one.
    pub fn remove_node(&mut self, id: NodeId) -> Option<Node> {
        let node = self.get(id)?;
        let parent = node.parent?;
        let mut actions = Vec::new();
        let removed = self.free_subtree(id, &mut actions);
        self.remove_windowed_row(parent, id);
        if let Some(parent_node) = self.get_mut(parent) {
            parent_node.children.retain(|child| *child != id);
        }
        if !self.temporary_rows.contains(&id) {
            self.touch(parent);
        }
        self.settle_actions(actions);
        removed
    }

    /// [`remove_node`](Self::remove_node) for many nodes. One that is gone,
    /// with a node above it, is skipped. Each parent's list of children is gone
    /// through once.
    #[doc(hidden)]
    pub fn remove_nodes(&mut self, ids: &[NodeId]) {
        let mut actions = Vec::new();
        let mut parents = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for &id in ids {
            let Some(parent) = self.get(id).and_then(|node| node.parent) else {
                continue;
            };
            self.free_subtree(id, &mut actions);
            self.remove_windowed_row(parent, id);
            if seen.insert(parent) {
                parents.push(parent);
            }
        }
        for parent in parents {
            let Some(node) = self.get(parent) else {
                continue;
            };
            let kept = node.children.iter().copied();
            let kept: Vec<_> = kept.filter(|&child| self.get(child).is_some()).collect();
            if let Some(node) = self.get_mut(parent) {
                node.children = kept;
            }
            self.touch(parent);
        }
        self.settle_actions(actions);
    }

    /// The nodes that owned or pressed `actions` are freed. Give each one that
    /// a live node still names to such a node, and remove the others. Handlers
    /// are dropped last, when the tree is whole: dropping one may panic.
    fn settle_actions(&mut self, actions: Vec<ActionId>) {
        let mut seen = std::collections::HashSet::new();
        let mut gone = Vec::new();
        for action in actions {
            // Many of the nodes may have named the same one.
            if !seen.insert(action) {
                continue;
            }
            let mut namers = self.actions.namers(action);
            let heir = namers.find(|&id| {
                self.get(id).is_some()
                    && crate::reconcile::named_actions(self, id).contains(&action)
            });
            drop(namers);
            match heir {
                Some(heir) => {
                    let owner = self.actions.owner(action);
                    if !owner.is_some_and(|owner| self.get(owner).is_some()) {
                        self.actions.set_owner(action, heir);
                    }
                }
                None => gone.extend(self.actions.remove(action)),
            }
        }
        // One by one, since a second panic during the first would end the
        // process. The caller gets the first.
        let mut first = None;
        for handler in gone {
            let dropping = std::panic::AssertUnwindSafe(|| drop(handler));
            if let Err(panic) = std::panic::catch_unwind(dropping) {
                if first.is_none() {
                    first = Some(panic);
                } else {
                    // Its destructor may panic too.
                    std::mem::forget(panic);
                }
            }
        }
        if let Some(panic) = first {
            std::panic::resume_unwind(panic);
        }
    }

    /// Retire callbacks allocated during construction with their owning
    /// subtree. Nested scopes (for example a checkbox in a windowed row)
    /// assign each new action to its innermost owner; borrowed ids are
    /// untouched. This also covers Custom controls whose action IDs are
    /// opaque to the runtime.
    pub fn with_owned_actions<T>(&mut self, node: NodeId, build: impl FnOnce(&mut Self) -> T) -> T {
        let previous = self.actions.allocation_owner.replace(node);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(self)));
        self.actions.allocation_owner = previous;
        match result {
            Ok(value) => {
                if self.get(node).is_none() {
                    // A builder can roll back its own subtree before returning.
                    // No future removal will drain actions for that generation.
                    self.actions.remove_owned(node);
                }
                value
            }
            Err(payload) => {
                // Restore the outer allocation scope before dropping user callbacks.
                self.remove_node(node);
                std::panic::resume_unwind(payload)
            }
        }
    }

    /// Post-order free of `id` and every descendant: children first, then
    /// `id`'s own slot. Does **not** touch `id`'s entry in its parent's
    /// `children` list — the caller ([`AppTree::remove_node`]) does that
    /// once, for the subtree root only; a freed descendant's parent is
    /// being freed in the same pass, so patching its `children` Vec would
    /// be wasted work. What the nodes owned or pressed is added to `actions`,
    /// for [`AppTree::settle_actions`].
    fn free_subtree(&mut self, id: NodeId, actions: &mut Vec<ActionId>) -> Option<Node> {
        let node = self.get(id)?.clone();
        for row in self.take_parked_windowed_rows(id) {
            self.free_subtree(row, actions);
        }
        self.forget_names(id);
        self.counted.get_mut().remove(&id);
        actions.extend(self.actions.take_owned(id));
        self.compositions.remove(&id);
        self.text_changes.remove(&id);
        self.shown_held.remove(&id);
        self.dropped_held.remove(&id);
        for child in node.children.clone() {
            self.free_subtree(child, actions);
        }
        if let NodeKind::Button(ButtonProps {
            on_press: Some(action_id),
            ..
        }) = &node.kind
        {
            actions.push(*action_id);
        }
        // #312: a removed `TextField` can't stay the focused one — leaving
        // a stale `NodeId` in `focused_text_field` would let a later
        // slot-index reuse (#83) silently hand focus to whatever
        // unrelated node gets allocated into the freed slot next.
        if self.focused_text_field == Some(id) {
            self.focused_text_field = None;
        }
        let slot = &mut self.nodes[id.index() as usize];
        slot.generation = slot.generation.wrapping_add(1);
        slot.node = None;
        slot.rich_text = None;
        slot.field = None;
        slot.key = None;
        slot.facts = None;
        slot.added_by_renderer = false;
        slot.transform_parts = None;
        #[cfg(debug_assertions)]
        {
            slot.meta = None;
        }
        let after = slot.after.take();
        let before = slot.before.take();
        let attachments = std::mem::take(&mut slot.attachments);
        slot.direction = None;
        slot.selectable = None;
        slot.own_revision = 0;
        slot.subtree_revision = 0;
        self.free.push(id.index());
        self.retire(after);
        self.retire(before);
        if !attachments.is_empty() {
            self.retire(attachments);
        }
        Some(node)
    }

    fn alloc_node(&mut self, parent: Option<NodeId>, kind: NodeKind, class: StyleClass) -> NodeId {
        let resolved = self
            .resolve_style(parent, &kind, &class)
            .unwrap_or_default();
        if let Some(idx) = self.free.pop() {
            let slot = &mut self.nodes[idx as usize];
            // Generation was already bumped by `free_subtree` when this slot
            // was freed — do not bump again here, or a lookup against the
            // id minted by *this* allocation would itself look one
            // generation too new relative to what `remove_node` guaranteed.
            slot.own_revision = 0;
            slot.subtree_revision = 0;
            let id = NodeId::from_raw(idx, slot.generation);
            slot.node = Some(Node {
                id,
                parent,
                children: Vec::new(),
                kind,
                class,
                resolved,
                transform: Transform::default(),
            });
            id
        } else {
            let index = self.nodes.len() as u32;
            let id = NodeId::from_raw(index, 0);
            self.nodes.push(Slot {
                generation: 0,
                field: None,
                key: None,
                facts: None,
                after: None,
                before: None,
                added_by_renderer: false,
                transform_parts: None,
                #[cfg(debug_assertions)]
                meta: None,
                attachments: Vec::new(),
                rich_text: None,
                direction: None,
                selectable: None,
                node: Some(Node {
                    id,
                    parent,
                    children: Vec::new(),
                    kind,
                    class,
                    resolved,
                    transform: Transform::default(),
                }),
                own_revision: 0,
                subtree_revision: 0,
            });
            id
        }
    }
}

/// The text size and leading that a node's children inherit.
type InheritedText = (Option<TextSize>, Option<Leading>);

/// Only plain text takes what is around it; other text has its own type.
fn inherits_text(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Text(text) if text.variant == TextVariant::Body)
}

fn passes_text(kind: &NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::View(_)
            | NodeKind::Card(_)
            | NodeKind::ScrollArea(_)
            | NodeKind::Table(_)
            | NodeKind::TableSection(_)
            | NodeKind::TableRow(_)
            | NodeKind::TableCell(_)
            | NodeKind::TableCaption(_)
    )
}

/// A Table and its caption give their texts a size, whatever is further out.
fn own_type(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Table(_) | NodeKind::TableCaption(_))
}

type HandedDown = (
    Option<TableSectionKind>,
    Option<TableCellKind>,
    [bool; 5],
    Option<crate::style::TextSide>,
    Option<crate::style::ColorRole>,
);

/// What of a node in a Table reaches the painting of the texts below it: its
/// cell or section kind and its weight, side and colour classes.
pub(crate) fn handed_down(kind: &NodeKind, style: &ResolvedStyle) -> HandedDown {
    let (section, cell) = match kind {
        NodeKind::TableSection(props) => (Some(props.kind), None),
        NodeKind::TableCell(props) => (None, Some(props.kind)),
        _ => (None, None),
    };
    let classes = [
        style.font_normal,
        style.font_medium,
        style.font_semibold,
        style.font_bold,
        style.text_center,
    ];
    (section, cell, classes, style.text_side, style.foreground)
}

/// What the children of `node` inherit, when `node` itself inherits `above`.
/// A size brings its paired line, so it hides a leading further out.
fn text_below(node: &Node, above: InheritedText) -> InheritedText {
    if !passes_text(&node.kind) {
        return (None, None);
    }
    let size = node.resolved.text_size;
    let leading = node.resolved.leading_variant();
    match node.kind {
        NodeKind::Table(_) | NodeKind::TableCaption(_) => (size.or(Some(TextSize::Sm)), leading),
        _ if size.is_some() => (size, leading),
        NodeKind::TableSection(_) | NodeKind::TableRow(_) | NodeKind::TableCell(_) => {
            (above.0.or(Some(TextSize::Sm)), leading.or(above.1))
        }
        _ => (above.0, leading.or(above.1)),
    }
}

/// `aspect-video` sizes a `View` or a skeleton only. Elsewhere it counts as
/// unknown, so it is never accepted and then ignored.
fn drop_unused_aspect(kind: &NodeKind, style: &mut ResolvedStyle) {
    let used = match kind {
        NodeKind::View(props) => props.aspect_ratio.is_none(),
        NodeKind::Custom { type_name, .. } => type_name == "skeleton",
        _ => false,
    };
    if style.aspect_video && !used {
        style.aspect_video = false;
        style.unknown_count += 1;
        eprintln!("mikui-runtime: `aspect-video` has no effect on this node — dropped");
    }
}

/// Strip `\r`/`\n` from `s` (#312's `TextField` is single-line, same
/// constraint `mikui_core::headless::TextEditState::new`/`insert_str`
/// already enforce). Borrows when there's nothing to strip.
fn strip_line_breaks(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains(['\r', '\n']) {
        std::borrow::Cow::Owned(s.chars().filter(|c| *c != '\r' && *c != '\n').collect())
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Clamp `pos` to `[0, s.len()]`, then snap down to the nearest UTF-8 char
/// boundary at or before it (#312). Used to sanitize a caret/anchor byte
/// offset a backend computed against text that may since have changed
/// shape underneath it.
pub(crate) fn clamp_to_char_boundary(s: &str, pos: usize) -> usize {
    let mut pos = pos.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

impl Default for AppTree {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for AppTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppTree")
            .field("len", &self.len())
            .field("root", &self.root)
            .field("dirty", &self.dirty)
            .field("actions", &self.actions)
            .finish()
    }
}

#[path = "tree_composition.rs"]
mod composition;
#[path = "tree_number.rs"]
mod tree_number;
use composition::Composition;
pub use composition::HeldText;

#[cfg(test)]
#[path = "tree_position_tests.rs"]
mod position_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_payloads_follow_the_outer_scope_and_never_the_live_tree() {
        use std::rc::Rc;
        let mut tree = AppTree::new();
        let other = AppTree::new();
        let mut outer = Retired::default();
        let payload = Rc::new(());
        let handler = Rc::new(());
        let weak_payload = Rc::downgrade(&payload);
        let weak_handler = Rc::downgrade(&handler);
        {
            let tree = &mut *outer.scope(&mut tree);
            let mut inner = Retired::default();
            inner.scope(tree).retire(payload);
            inner
                .edit(tree, |draft| {
                    let action = draft.actions_mut().register_local(move |_| {
                        let _keep = &handler;
                    });
                    let original = draft.actions().get(action).unwrap().clone();
                    let removed = draft.actions_mut().remove(action).unwrap();
                    assert!(Rc::ptr_eq(&original, &removed));
                    let next = draft.actions_mut().register_remote();
                    assert_eq!(action.index(), next.index());
                    assert_ne!(action.generation(), next.generation());
                    Ok::<_, ()>(())
                })
                .unwrap();
            drop(inner);
            assert!(other.actions.retired.is_none());
        }
        assert!(tree.actions.retired.is_none());
        assert_eq!(weak_payload.strong_count(), 1);
        assert_eq!(weak_handler.strong_count(), 1);
        drop(outer);
        assert_eq!(weak_payload.strong_count(), 0);
        assert_eq!(weak_handler.strong_count(), 0);
    }

    #[test]
    fn staged_node_edit_rolls_back_allocations_revisions_focus_and_dirty_state() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let text = tree.push_text(root, "keep", TextVariant::Body, "").unwrap();
        let removed = tree.push_view(root, "").unwrap();
        tree.remove_node(removed);
        let action = tree.actions_mut().register_local(|_| {});
        tree.actions_mut().remove(action);
        tree.clear_dirty();
        let snapshot: Vec<_> = tree.nodes().cloned().collect();
        let revision = tree.subtree_revision(root);
        let mut failed_id = None;
        let mut failed_action = None;
        let (result, retired) = tree.edit_nodes(|draft| {
            failed_id = Some(draft.push_view(root, "flex").unwrap());
            failed_action = Some(draft.actions_mut().register_local(|_| {}));
            draft.set_text(text, "changed");
            draft.mark_dirty();
            Err::<(), _>("native failure")
        });
        assert_eq!(result, Err("native failure"));
        assert_eq!(tree.nodes().cloned().collect::<Vec<_>>(), snapshot);
        assert_eq!(tree.subtree_revision(root), revision);
        assert!(!tree.is_dirty());
        assert_eq!(tree.epoch(), 0);
        assert_eq!(tree.push_view(root, "").unwrap(), failed_id.unwrap());
        assert_eq!(
            tree.actions_mut().register_local(|_| {}),
            failed_action.unwrap()
        );
        drop(retired);
    }

    #[test]
    fn staged_node_edit_preserves_actions_hooks_rich_text_and_collections() {
        use std::{cell::Cell, rc::Rc};
        let mut tree = AppTree::new();
        let root = tree.root();
        let rich = tree.push_rich_text_unchecked(
            root,
            crate::rich_text::RichText::from_markup("<b>keep</b>"),
            TextVariant::Body,
            StyleClass::default(),
        );
        let area = tree.push_scroll_area(root, "").unwrap();
        let spec = crate::windowed::WindowedRows {
            count: 4,
            row_height: std::num::NonZeroU32::new(1).unwrap(),
        };
        assert!(tree.install_windowed_rows(area, spec, |_, _, _| Ok(())));
        let called = Rc::new(Cell::new(0));
        let c = called.clone();
        let local = tree
            .actions_mut()
            .register_local(move |_| c.set(c.get() + 1));
        let original = tree.actions().get(local).unwrap().clone();
        let remote = tree.actions_mut().register_remote();
        let c = called.clone();
        tree.actions_mut().set_remote_hook(move |_, id| {
            assert_eq!(id, remote);
            c.set(c.get() + 10);
        });
        let revision = tree.subtree_revision(rich);
        let (result, retired) =
            tree.edit_nodes(|draft| Ok::<_, ()>(draft.push_view(root, "").unwrap()));
        assert!(tree.get(result.unwrap()).is_some());
        assert!(Rc::ptr_eq(&original, tree.actions().get(local).unwrap()));
        assert_eq!(tree.rich_text(rich).unwrap().as_str(), "keep");
        assert_eq!(tree.subtree_revision(rich), revision);
        assert_eq!(tree.windowed_rows(area), Some(spec));
        tree.fire_action(local);
        tree.fire_action(remote);
        assert_eq!(called.get(), 11);
        drop(retired);
    }

    #[test]
    fn new_tree_has_a_single_root_node() {
        let tree = AppTree::new();
        assert_eq!(tree.len(), 1);
        let root = tree.get(tree.root()).expect("root must exist");
        assert!(matches!(root.kind, NodeKind::Root));
        assert!(root.parent.is_none());
        assert!(root.children.is_empty());
    }

    #[test]
    fn view_wire_format_distinguishes_legacy_views_and_button_groups() {
        use serde_json::json;

        for (wire, label) in [
            (json!({"kind": "view"}), None),
            (
                json!({"kind": "view", "aspect_ratio": {"width": 16, "height": 9}}),
                None,
            ),
            (json!({"kind": "view", "button_group": ""}), Some("")),
            (
                json!({"kind": "view", "button_group": "Edit"}),
                Some("Edit"),
            ),
        ] {
            let kind: NodeKind = serde_json::from_value(wire.clone()).unwrap();
            let NodeKind::View(props) = &kind else {
                panic!("expected a View")
            };
            assert_eq!(props.button_group.as_deref(), label);
            assert_eq!(serde_json::to_value(kind).unwrap(), wire);
        }
    }

    #[test]
    fn push_view_attaches_to_parent() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "flex").unwrap();
        let parent = tree.get(root).unwrap();
        assert_eq!(parent.children, vec![view]);
        let child = tree.get(view).unwrap();
        assert_eq!(child.parent, Some(root));
        assert!(matches!(child.kind, NodeKind::View(_)));
        assert!(child.resolved.flex);
    }

    #[test]
    fn push_text_and_push_button_carry_variants() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let text = tree
            .push_text(root, "hi", TextVariant::Heading1, "")
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(root, "ok", ButtonVariant::Primary, "", Some(action))
            .unwrap();

        let NodeKind::Text(t) = &tree.get(text).unwrap().kind else {
            panic!("expected Text")
        };
        assert_eq!(t.content, "hi");
        assert_eq!(t.variant, TextVariant::Heading1);

        let NodeKind::Button(b) = &tree.get(button).unwrap().kind else {
            panic!("expected Button")
        };
        assert_eq!(b.label, "ok");
        assert_eq!(b.variant, ButtonVariant::Primary);
        assert_eq!(b.on_press, Some(action));
    }

    #[test]
    fn push_button_carries_the_disabled_flag() {
        // #245: `disabled` is a first-class field on `ButtonProps`, not
        // just a `mikui-graphics`-local `components::button` parameter.
        let mut tree = AppTree::new();
        let root = tree.root();
        let idle = tree
            .push_button(root, "Save", ButtonVariant::Primary, "", None)
            .unwrap();
        let disabled = tree
            .push_button_with_disabled(root, "Save", ButtonVariant::Primary, "", None, true)
            .unwrap();

        let NodeKind::Button(b) = &tree.get(idle).unwrap().kind else {
            panic!("expected Button")
        };
        assert!(!b.disabled);
        let unchecked = tree.push_button_unchecked(
            root,
            "Save",
            ButtonVariant::Primary,
            StyleClass::from_str(""),
            None,
        );
        assert_eq!(
            tree.get(idle).unwrap().kind,
            tree.get(unchecked).unwrap().kind
        );

        let NodeKind::Button(b) = &tree.get(disabled).unwrap().kind else {
            panic!("expected Button")
        };
        assert!(b.disabled);
    }

    #[test]
    fn push_card_attaches_to_parent_as_a_card_node() {
        // #270: `Card` is a real `NodeKind` variant, not `View` + a `bg-card`
        // class — a renderer dispatches on the tag, not on sniffing classes.
        let mut tree = AppTree::new();
        let root = tree.root();
        let card = tree.push_card(root, "p-6").unwrap();
        let parent = tree.get(root).unwrap();
        assert_eq!(parent.children, vec![card]);
        let child = tree.get(card).unwrap();
        assert_eq!(child.parent, Some(root));
        assert!(matches!(child.kind, NodeKind::Card(_)));
        assert_eq!(child.resolved.padding, Some(6));
    }

    #[test]
    fn push_card_is_a_container_children_attach_under_it() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let card = tree.push_card(root, "").unwrap();
        let text = tree
            .push_text(card, "inside the card", TextVariant::Body, "")
            .unwrap();
        assert_eq!(tree.get(card).unwrap().children, vec![text]);
        assert_eq!(tree.get(text).unwrap().parent, Some(card));
    }

    #[test]
    fn readme_justify_center_example_survives_the_unchecked_ffi_path() {
        // Regression for #63 acceptance criterion #7. `mikui-c` / `mikui-py`
        // call `push_view_unchecked` (they validate nothing themselves), and
        // `alloc_node` falls back to `ResolvedStyle::default()` on *any*
        // parse error via `unwrap_or_default()` — silently, no panic. Before
        // `justify-center` was a known token, the README's own
        // `"flex-1 items-center justify-center"` example would hit exactly
        // that path and come out with every field unset, including
        // `flex_grow` and `items_center`, which the string's own other
        // tokens set just fine on their own.
        let mut tree = AppTree::new();
        let root = tree.root();
        let style = StyleClass::from_str("flex-1 items-center justify-center");
        let view = tree.push_view_unchecked(root, style);
        let node = tree.get(view).unwrap();
        assert!(node.resolved.flex_grow);
        assert!(node.resolved.items_center);
        assert!(node.resolved.justify_center);
    }

    #[test]
    fn aspect_video_counts_as_unknown_where_it_sizes_nothing() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "aspect-video").unwrap();
        let text = tree
            .push_text(root, "a", TextVariant::Body, "aspect-video")
            .unwrap();
        let skeleton = tree
            .push_custom(root, "skeleton", serde_json::json!({}), "aspect-video")
            .unwrap();
        let counted = |tree: &AppTree, id| {
            let style = &tree.get(id).unwrap().resolved;
            (style.aspect_video, style.unknown_count)
        };
        assert_eq!(counted(&tree, view), (true, 0));
        assert_eq!(counted(&tree, skeleton), (true, 0));
        assert_eq!(counted(&tree, text), (false, 1));
        tree.set_class(text, "aspect-video w-4").unwrap();
        assert_eq!(counted(&tree, text), (false, 1));
    }

    #[test]
    fn push_view_accepts_unknown_class_and_drops_it() {
        // #269: an unrecognized class token no longer fails `push_view` — it
        // is dropped (and counted) while the node still gets created.
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree
            .push_view(root, "flex not-a-known-token items-center")
            .expect("unknown token must not fail construction");
        let node = tree.get(view).unwrap();
        assert!(node.resolved.flex);
        assert!(node.resolved.items_center);
        assert_eq!(node.resolved.unknown_count, 1);
    }

    #[test]
    #[should_panic(expected = "stale or never existed")]
    fn push_with_stale_parent_panics_loudly() {
        let mut tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        let _ = tree.push_view(stale, "");
    }

    #[test]
    fn mutation_marks_tree_dirty() {
        let mut tree = AppTree::new();
        assert!(!tree.is_dirty());
        tree.push_view(tree.root(), "").unwrap();
        assert!(tree.is_dirty());
        tree.clear_dirty();
        assert!(!tree.is_dirty());
    }

    #[test]
    fn node_ids_use_generation_counters() {
        // Smoke: a fresh allocation should have generation 0 (Codex Q6 sanity).
        let mut tree = AppTree::new();
        let id = tree.push_view(tree.root(), "").unwrap();
        // Root is 0,0; first user node should be 1,0.
        assert_eq!(id.index(), 1);
        assert_eq!(id.generation(), 0);
    }

    #[test]
    fn rich_text_metadata_follows_text_updates_and_slot_reuse() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let text = tree.push_rich_text_unchecked(
            root,
            crate::rich_text::RichText::from_markup("<b>label</b>"),
            TextVariant::Body,
            StyleClass::from_str(String::new()),
        );
        assert!(
            tree.rich_text(text)
                .unwrap()
                .runs()
                .next()
                .unwrap()
                .1
                .strong
        );
        assert!(!tree.set_text(text, "label"));
        assert!(tree.set_text_props(text, "label", TextVariant::Label));
        assert!(tree.rich_text(text).is_some());

        assert!(tree.set_text_props(text, "updated", TextVariant::Label));
        assert!(tree.set_text(text, "label"));
        assert!(tree.rich_text(text).is_none());

        let rich = tree.push_rich_text_unchecked(
            root,
            crate::rich_text::RichText::from_markup("<em>label</em>"),
            TextVariant::Body,
            StyleClass::from_str(String::new()),
        );
        tree.remove_node(rich).unwrap();
        let plain = tree
            .push_text(root, "label", TextVariant::Body, "")
            .unwrap();
        assert_eq!(rich.index(), plain.index());
        assert!(tree.rich_text(rich).is_none());
        assert!(tree.rich_text(plain).is_none());
    }

    #[test]
    fn the_same_words_formatted_anew_are_a_change() {
        let markup = |text| crate::rich_text::RichText::from_markup(text);
        let mut tree = AppTree::new();
        let id = tree.push_rich_text_unchecked(
            tree.root(),
            markup("<b>a</b> b"),
            TextVariant::Body,
            StyleClass::default(),
        );
        assert!(!tree.set_rich_text(id, markup("<b>a</b> b")));
        assert!(tree.set_rich_text(id, markup("a <b>b</b>")));
        assert_eq!(tree.rich_text(id), Some(&markup("a <b>b</b>")));
    }

    #[test]
    fn set_text_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hp: 100", TextVariant::Body, "")
            .unwrap();
        tree.clear_dirty();
        assert!(!tree.set_text(text, "hp: 100"));
        assert!(!tree.is_dirty());
        let NodeKind::Text(t) = &tree.get(text).unwrap().kind else {
            panic!("expected Text")
        };
        assert_eq!(t.content, "hp: 100");
    }

    #[test]
    fn set_text_with_new_value_marks_dirty_and_updates() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hp: 100", TextVariant::Body, "")
            .unwrap();
        tree.clear_dirty();
        assert!(tree.set_text(text, "hp: 90"));
        assert!(tree.is_dirty());
        let NodeKind::Text(t) = &tree.get(text).unwrap().kind else {
            panic!("expected Text")
        };
        assert_eq!(t.content, "hp: 90");
    }

    #[test]
    fn set_text_on_non_text_node_returns_false() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_text(view, "hp: 90"));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_text_on_stale_node_returns_false() {
        let mut tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        assert!(!tree.set_text(stale, "anything"));
    }

    #[test]
    fn set_button_label_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Pause", ButtonVariant::Primary, "", None)
            .unwrap();
        tree.clear_dirty();
        assert!(!tree.set_button_label(button, "Pause"));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_button_label_with_new_value_marks_dirty_and_updates() {
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Pause", ButtonVariant::Primary, "", None)
            .unwrap();
        tree.clear_dirty();
        assert!(tree.set_button_label(button, "Resume"));
        assert!(tree.is_dirty());
        let NodeKind::Button(b) = &tree.get(button).unwrap().kind else {
            panic!("expected Button")
        };
        assert_eq!(b.label, "Resume");
    }

    #[test]
    fn set_button_state_tracks_both_changes_in_one_revision() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_local(|_| {});
        let button = tree
            .push_button(
                root,
                "Pause",
                ButtonVariant::Secondary,
                "px-4",
                Some(action),
            )
            .unwrap();
        let sibling = tree.push_view(root, "").unwrap();
        let before = tree.subtree_revision(root).unwrap();
        let sibling_revision = tree.subtree_revision(sibling);
        let epoch = tree.epoch();
        tree.clear_dirty();
        assert!(tree.set_button_state(button, "Reprendre ▶", true));
        let node = tree.get(button).unwrap();
        let NodeKind::Button(props) = &node.kind else {
            panic!("expected Button");
        };
        assert_eq!(props.label, "Reprendre ▶");
        assert!(props.disabled);
        assert_eq!(props.variant, ButtonVariant::Secondary);
        assert_eq!(props.on_press, Some(action));
        assert_eq!(node.class.raw(), "px-4");
        assert_eq!(tree.subtree_revision(button), Some(before + 1));
        assert_eq!(tree.subtree_revision(root), Some(before + 1));
        assert_eq!(tree.subtree_revision(sibling), sibling_revision);
        assert!(tree.is_dirty());
        assert_eq!(tree.epoch(), epoch);
        assert!(!tree.set_button_state(button, "Reprendre ▶", true));
        assert!(!tree.set_button_state(sibling, "Reprendre ▶", true));
        assert!(!tree.set_button_state(NodeId::from_raw(99, 0), "", false));
        assert_eq!(tree.subtree_revision(root), Some(before + 1));
        assert!(tree.is_dirty());
    }

    // ---- per-subtree revision tracking (#229) ----

    #[test]
    fn set_text_bumps_the_nodes_own_subtree_revision_and_every_ancestors() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "").unwrap();
        let text = tree
            .push_text(row, "hp: 100", TextVariant::Body, "")
            .unwrap();

        let root_rev_before = tree.subtree_revision(root).unwrap();
        let row_rev_before = tree.subtree_revision(row).unwrap();
        let text_rev_before = tree.subtree_revision(text).unwrap();

        assert!(tree.set_text(text, "hp: 90"));

        assert!(tree.subtree_revision(text).unwrap() > text_rev_before);
        assert!(
            tree.subtree_revision(row).unwrap() > row_rev_before,
            "a child's mutation must bump its parent's subtree_revision too"
        );
        assert!(
            tree.subtree_revision(root).unwrap() > root_rev_before,
            "a child's mutation must propagate all the way to the root"
        );
    }

    #[test]
    fn set_text_on_unchanged_value_does_not_bump_any_subtree_revision() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let text = tree
            .push_text(root, "hp: 100", TextVariant::Body, "")
            .unwrap();
        let root_rev = tree.subtree_revision(root).unwrap();
        let text_rev = tree.subtree_revision(text).unwrap();

        assert!(!tree.set_text(text, "hp: 100"));

        assert_eq!(tree.subtree_revision(text).unwrap(), text_rev);
        assert_eq!(tree.subtree_revision(root).unwrap(), root_rev);
    }

    #[test]
    fn mutating_one_sibling_leaves_an_unrelated_siblings_subtree_revision_untouched() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let dirty_row = tree
            .push_text(root, "hp: 100", TextVariant::Body, "")
            .unwrap();
        let clean_row = tree
            .push_text(root, "level 3", TextVariant::Body, "")
            .unwrap();
        let clean_rev = tree.subtree_revision(clean_row).unwrap();

        assert!(tree.set_text(dirty_row, "hp: 90"));

        assert_eq!(
            tree.subtree_revision(clean_row).unwrap(),
            clean_rev,
            "an unrelated sibling's subtree_revision must not change"
        );
    }

    #[test]
    fn push_bumps_the_new_parents_subtree_revision() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let container = tree.push_view(root, "").unwrap();
        let before = tree.subtree_revision(container).unwrap();

        tree.push_text(container, "new row", TextVariant::Body, "")
            .unwrap();

        assert!(tree.subtree_revision(container).unwrap() > before);
    }

    #[test]
    fn mark_dirty_bumps_epoch_but_set_text_does_not() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hp: 100", TextVariant::Body, "")
            .unwrap();
        let epoch_after_push = tree.epoch();

        assert!(tree.set_text(text, "hp: 90"));
        assert_eq!(
            tree.epoch(),
            epoch_after_push,
            "a tracked setter must not bump epoch — only the coarse mark_dirty escape hatch does"
        );

        tree.mark_dirty();
        assert!(tree.epoch() > epoch_after_push);
    }

    // ---- reorder_children (#268) ----

    #[test]
    fn reorder_children_preserves_every_childs_identity() {
        // Acceptance criterion 1: reordering must not remove/re-add any
        // node — the same NodeIds come back, just in a new sequence.
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_text(root, "a", TextVariant::Body, "").unwrap();
        let b = tree.push_text(root, "b", TextVariant::Body, "").unwrap();
        let c = tree.push_text(root, "c", TextVariant::Body, "").unwrap();
        tree.clear_dirty();

        assert!(tree.reorder_children(root, &[c, a, b]));

        assert_eq!(tree.get(root).unwrap().children, vec![c, a, b]);
        // Every id is exactly the same (index, generation) pair — no
        // removal/recycle happened under the hood.
        for (id, content) in [(a, "a"), (b, "b"), (c, "c")] {
            let NodeKind::Text(t) = &tree.get(id).unwrap().kind else {
                panic!("expected Text")
            };
            assert_eq!(t.content, content);
        }
        assert!(tree.is_dirty());
    }

    #[test]
    fn reorder_children_to_the_same_order_is_a_no_op() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "").unwrap();
        let b = tree.push_view(root, "").unwrap();
        tree.clear_dirty();

        assert!(!tree.reorder_children(root, &[a, b]));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn reorder_children_only_touches_the_parent_not_the_children() {
        // A reordered child's own subtree_revision must not move — that's
        // what lets a per-subtree render cache keep reusing its cached
        // output after the reorder (see the method's docs).
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "").unwrap();
        let b = tree.push_view(root, "").unwrap();
        let a_rev_before = tree.subtree_revision(a).unwrap();
        let b_rev_before = tree.subtree_revision(b).unwrap();
        let root_rev_before = tree.subtree_revision(root).unwrap();

        assert!(tree.reorder_children(root, &[b, a]));

        assert_eq!(tree.subtree_revision(a).unwrap(), a_rev_before);
        assert_eq!(tree.subtree_revision(b).unwrap(), b_rev_before);
        assert!(tree.subtree_revision(root).unwrap() > root_rev_before);
    }

    #[test]
    fn reorder_children_rejects_a_foreign_node_id() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "").unwrap();
        let foreign = NodeId::from_raw(99, 0);
        tree.clear_dirty();

        assert!(!tree.reorder_children(root, &[a, foreign]));
        assert!(!tree.is_dirty());
        assert_eq!(tree.get(root).unwrap().children, vec![a]);
    }

    #[test]
    fn reorder_children_rejects_wrong_length() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "").unwrap();
        let _b = tree.push_view(root, "").unwrap();
        tree.clear_dirty();

        assert!(!tree.reorder_children(root, &[a]));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn reorder_children_on_stale_parent_returns_false() {
        let mut tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        assert!(!tree.reorder_children(stale, &[]));
    }

    // ---- set_class / set_*_props (#268) ----

    #[test]
    fn set_class_replaces_class_and_resolved_style_keeping_the_same_node_id() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "flex").unwrap();
        tree.clear_dirty();

        assert!(tree.set_class(view, "flex-col items-center").unwrap());

        let node = tree.get(view).unwrap();
        assert_eq!(node.id, view, "same NodeId must survive the class replace");
        assert_eq!(node.class.raw(), "flex-col items-center");
        assert!(node.resolved.flex_column);
        assert!(node.resolved.items_center);
        assert!(!node.resolved.flex, "old class's tokens must not linger");
        assert!(tree.is_dirty());
    }

    #[test]
    fn set_class_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "flex").unwrap();
        tree.clear_dirty();

        assert!(!tree.set_class(view, "flex").unwrap());
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_text_props_replaces_content_and_variant_keeping_the_same_node_id() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hp: 100", TextVariant::Body, "")
            .unwrap();
        tree.clear_dirty();

        assert!(tree.set_text_props(text, "GAME OVER", TextVariant::Heading1));

        let node = tree.get(text).unwrap();
        assert_eq!(node.id, text);
        let NodeKind::Text(t) = &node.kind else {
            panic!("expected Text")
        };
        assert_eq!(t.content, "GAME OVER");
        assert_eq!(t.variant, TextVariant::Heading1);
        assert!(tree.is_dirty());
    }

    #[test]
    fn set_text_props_with_unchanged_values_is_a_no_op() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hp: 100", TextVariant::Body, "")
            .unwrap();
        tree.clear_dirty();

        assert!(!tree.set_text_props(text, "hp: 100", TextVariant::Body));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_button_props_replaces_label_variant_and_action_keeping_the_same_node_id() {
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Pause", ButtonVariant::Primary, "", None)
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        tree.clear_dirty();

        assert!(tree.set_button_props(button, "Resume", ButtonVariant::Secondary, Some(action)));

        let node = tree.get(button).unwrap();
        assert_eq!(node.id, button);
        let NodeKind::Button(b) = &node.kind else {
            panic!("expected Button")
        };
        assert_eq!(b.label, "Resume");
        assert_eq!(b.variant, ButtonVariant::Secondary);
        assert_eq!(b.on_press, Some(action));
        assert!(tree.is_dirty());
    }

    #[test]
    fn set_button_props_with_unchanged_values_is_a_no_op() {
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Pause", ButtonVariant::Primary, "", None)
            .unwrap();
        tree.clear_dirty();

        assert!(!tree.set_button_props(button, "Pause", ButtonVariant::Primary, None));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn push_text_field_places_the_caret_at_the_values_end() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "hello", "", "", false, false, None)
            .unwrap();
        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.value, "hello");
        assert_eq!(props.caret, 5);
        assert_eq!(props.anchor, None);
        assert!(!props.disabled);
        assert!(!props.invalid);
        assert_eq!(props.id, None);
    }

    #[test]
    fn push_text_field_carries_placeholder_disabled_and_invalid() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "", "Email", "", true, true, None)
            .unwrap();
        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.placeholder, "Email");
        assert!(props.disabled);
        assert!(props.invalid);
    }

    #[test]
    fn push_text_field_carries_id() {
        // #405/#564: `id` plumbs through to the tree so `mikui-web` can
        // set the matching HTML attribute on the rendered `<input>`.
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(
                tree.root(),
                "",
                "",
                "",
                false,
                false,
                Some("email-field".to_string()),
            )
            .unwrap();
        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.id.as_deref(), Some("email-field"));
    }

    #[test]
    fn set_text_field_value_replaces_value_caret_and_anchor() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "ab", "", "", false, false, None)
            .unwrap();
        tree.clear_dirty();

        assert!(tree.set_text_field_value(field, "abc", 3, Some(1)));

        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.value, "abc");
        assert_eq!(props.caret, 3);
        assert_eq!(props.anchor, Some(1));
        assert!(tree.is_dirty());
    }

    #[test]
    fn set_text_field_state_normalizes_and_tracks_one_property_mutation() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(
                tree.root(),
                "old",
                "Before",
                "",
                false,
                true,
                Some("field".into()),
            )
            .unwrap();
        let revision = tree.subtree_revision(field).unwrap();
        tree.clear_dirty();
        assert!(tree.set_text_field_state(field, "a🦀\r\nb", 3, Some(99), "After", true));
        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField");
        };
        assert_eq!(
            (props.value.as_str(), props.caret, props.anchor),
            ("a🦀b", 1, Some(6))
        );
        assert_eq!(props.placeholder, "After");
        assert!(props.disabled && props.invalid);
        assert_eq!(props.id.as_deref(), Some("field"));
        assert_eq!(tree.subtree_revision(field), Some(revision + 1));
        assert!(tree.is_dirty());
        tree.clear_dirty();
        assert!(!tree.set_text_field_state(field, "a🦀b", 1, Some(6), "After", true));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_text_field_value_with_unchanged_values_is_a_no_op() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "ab", "", "", false, false, None)
            .unwrap();
        tree.clear_dirty();

        assert!(!tree.set_text_field_value(field, "ab", 2, None));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_text_field_value_clamps_an_out_of_range_caret_and_anchor() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "ab", "", "", false, false, None)
            .unwrap();
        // Move the caret away from the end first, so clamping 999 back down
        // to it is an observable change rather than a coincidental no-op.
        tree.set_text_field_value(field, "ab", 0, None);

        assert!(tree.set_text_field_value(field, "ab", 999, Some(999)));

        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.caret, 2);
        // Clamped anchor equals the clamped caret, so it collapses to `None`.
        assert_eq!(props.anchor, None);
    }

    #[test]
    fn set_text_field_value_snaps_a_mid_char_offset_down_to_a_char_boundary() {
        let mut tree = AppTree::new();
        // "é" is a 2-byte UTF-8 char; byte offset 1 lands inside it.
        let field = tree
            .push_text_field(tree.root(), "é", "", "", false, false, None)
            .unwrap();

        assert!(tree.set_text_field_value(field, "é", 1, None));

        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.caret, 0);
    }

    #[test]
    fn set_text_field_value_strips_line_breaks() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "", "", "", false, false, None)
            .unwrap();

        tree.set_text_field_value(field, "a\nb\rc", 5, None);

        let NodeKind::TextField(props) = &tree.get(field).unwrap().kind else {
            panic!("expected TextField")
        };
        assert_eq!(props.value, "abc");
    }

    #[test]
    fn set_text_field_value_on_a_non_text_field_node_returns_false() {
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Go", ButtonVariant::Primary, "", None)
            .unwrap();

        assert!(!tree.set_text_field_value(button, "x", 1, None));
    }

    #[test]
    fn focus_text_field_sets_and_replaces_the_singleton_focus() {
        let mut tree = AppTree::new();
        let a = tree
            .push_text_field(tree.root(), "a", "", "", false, false, None)
            .unwrap();
        let b = tree
            .push_text_field(tree.root(), "b", "", "", false, false, None)
            .unwrap();

        assert_eq!(tree.focused_text_field(), None);
        assert!(tree.focus_text_field(a));
        assert_eq!(tree.focused_text_field(), Some(a));

        assert!(tree.focus_text_field(b));
        assert_eq!(tree.focused_text_field(), Some(b));

        // Focusing the already-focused node is a no-op.
        assert!(!tree.focus_text_field(b));
    }

    #[test]
    fn blur_text_field_clears_focus() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "a", "", "", false, false, None)
            .unwrap();
        tree.focus_text_field(field);

        assert!(tree.blur_text_field());
        assert_eq!(tree.focused_text_field(), None);
        // Already blurred — no-op.
        assert!(!tree.blur_text_field());
    }

    #[test]
    fn is_hidden_at_viewport_reads_the_node_itself() {
        // #473 review follow-up: a `TextField` directly carrying
        // `hidden sm:block` is hidden below `sm:` (640px), visible at/
        // above it.
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "a", "", "hidden sm:block", false, false, None)
            .unwrap();

        assert!(tree.is_hidden_at_viewport(field, 600.0));
        assert!(!tree.is_hidden_at_viewport(field, 640.0));
        assert!(!tree.is_hidden_at_viewport(field, 1200.0));
    }

    #[test]
    fn is_hidden_at_viewport_reads_an_ancestors_override_too() {
        // The field itself carries no responsive class, but its parent
        // `View` does — "any ancestor" per the review's own wording.
        let mut tree = AppTree::new();
        let wrapper = tree.push_view(tree.root(), "hidden sm:block").unwrap();
        let field = tree
            .push_text_field(wrapper, "a", "", "", false, false, None)
            .unwrap();

        assert!(tree.is_hidden_at_viewport(field, 600.0));
        assert!(!tree.is_hidden_at_viewport(field, 640.0));
    }

    #[test]
    fn is_hidden_at_viewport_is_false_with_no_responsive_class_at_any_width() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "a", "", "", false, false, None)
            .unwrap();

        assert!(!tree.is_hidden_at_viewport(field, 0.0));
        assert!(!tree.is_hidden_at_viewport(field, 2000.0));
    }

    #[test]
    fn is_hidden_at_viewport_is_false_for_a_stale_id() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "a", "", "", false, false, None)
            .unwrap();
        tree.remove_node(field);

        assert!(!tree.is_hidden_at_viewport(field, 600.0));
    }

    #[test]
    fn removing_the_focused_text_field_clears_focus() {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "a", "", "", false, false, None)
            .unwrap();
        tree.focus_text_field(field);

        tree.remove_node(field);

        assert_eq!(tree.focused_text_field(), None);
    }

    #[test]
    fn set_custom_props_replaces_props_keeping_the_same_node_id_and_type_name() {
        let mut tree = AppTree::new();
        let custom = tree
            .push_custom(tree.root(), "badge", serde_json::json!({"count": 1}), "")
            .unwrap();
        tree.clear_dirty();

        assert!(tree.set_custom_props(custom, &serde_json::json!({"count": 2})));

        let node = tree.get(custom).unwrap();
        assert_eq!(node.id, custom);
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected Custom")
        };
        assert_eq!(type_name, "badge");
        assert_eq!(props, &serde_json::json!({"count": 2}));
        assert!(tree.is_dirty());
    }

    #[test]
    fn set_custom_props_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let custom = tree
            .push_custom(tree.root(), "badge", serde_json::json!({"count": 1}), "")
            .unwrap();
        tree.clear_dirty();

        assert!(!tree.set_custom_props(custom, &serde_json::json!({"count": 1})));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn subtree_revision_of_a_stale_node_is_none() {
        let tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        assert!(tree.subtree_revision(stale).is_none());
    }

    // ---- remove_node (#83) ----

    #[test]
    fn remove_node_detaches_from_its_parents_children() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "").unwrap();
        tree.clear_dirty();

        let removed = tree.remove_node(view);
        assert!(removed.is_some());
        assert!(tree.get(root).unwrap().children.is_empty());
        assert!(
            tree.get(view).is_none(),
            "removed id must no longer resolve"
        );
        assert!(tree.is_dirty());
    }

    #[test]
    fn remove_node_recursively_removes_children() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let parent = tree.push_view(root, "").unwrap();
        let child = tree.push_text(parent, "hi", TextVariant::Body, "").unwrap();
        let grandchild = tree.push_view(child, "").unwrap();

        tree.remove_node(parent);

        assert!(tree.get(parent).is_none());
        assert!(tree.get(child).is_none(), "child must be removed too");
        assert!(
            tree.get(grandchild).is_none(),
            "grandchild must be removed too"
        );
        // root itself and its direct children list survive.
        assert!(tree.get(root).unwrap().children.is_empty());
    }

    #[test]
    fn node_actions_follow_committed_removals_and_reject_stale_owners() {
        let mut tree = AppTree::new();
        let owner = tree.push_view(tree.root(), "").unwrap();
        let action = tree
            .register_node_action(owner, |ctx| ctx.mark_dirty())
            .unwrap();

        let (result, retired) = tree.edit_nodes(|draft| {
            draft.remove_node(owner).unwrap();
            Err::<(), _>("rollback")
        });
        assert!(result.is_err());
        drop(retired);
        assert!(tree.fire_action(action).is_dirty());

        let (result, retired) = tree.edit_nodes(|draft| {
            draft.remove_node(owner).unwrap();
            Ok::<_, ()>(())
        });
        result.unwrap();
        drop(retired);
        assert!(!tree.actions().contains(action));
        let replacement = tree.push_view(tree.root(), "").unwrap();
        assert_eq!(owner.index(), replacement.index());
        assert!(tree.register_node_action(owner, |_| {}).is_none());
        let fresh = tree.register_node_action(replacement, |_| {}).unwrap();
        assert_eq!(fresh.index(), action.index());
        assert!(!tree.actions().contains(action));
    }

    #[test]
    fn remove_node_unregisters_a_buttons_on_press_action() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(root, "ok", ButtonVariant::Primary, "", Some(action))
            .unwrap();

        tree.remove_node(button);

        assert!(
            tree.actions().get(action).is_none(),
            "the button's action must be unregistered on node removal"
        );
    }

    #[test]
    fn single_and_bulk_action_ownership_survive_rollback_and_reject_stale_ids() {
        let mut tree = AppTree::new();
        let node = tree.push_view(tree.root(), "").unwrap();
        let single = tree.actions_mut().register_remote();
        let other = tree.actions_mut().register_remote();
        assert!(tree.own_action(node, single));
        let previous = tree.push_view(tree.root(), "").unwrap();
        assert!(tree.own_action(previous, other));
        tree.own_actions(node, [other]);
        tree.remove_node(previous).unwrap();
        assert!(tree.actions().contains(other));

        let mut retired = Retired::default();
        let result = retired.edit(&mut tree, |draft| {
            draft.remove_node(node).unwrap();
            Err::<(), _>(())
        });
        assert!(result.is_err());
        assert!(tree.actions().contains(single));
        assert!(tree.actions().contains(other));
        tree.remove_node(node).unwrap();
        assert!(!tree.actions().contains(single));
        assert!(!tree.actions().contains(other));

        let replacement = tree.push_view(tree.root(), "").unwrap();
        let live = tree.actions_mut().register_remote();
        assert_eq!(node.index(), replacement.index());
        assert_eq!(other.index(), live.index());
        assert!(!tree.own_action(node, live));
        assert!(!tree.own_action(replacement, other));
        tree.remove_node(replacement).unwrap();
        assert!(tree.actions().contains(live));
    }

    #[test]
    fn remove_node_on_a_stale_id_returns_none() {
        let mut tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        assert!(tree.remove_node(stale).is_none());
    }

    #[test]
    fn remove_node_twice_on_the_same_id_is_idempotent() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        assert!(tree.remove_node(view).is_some());
        assert!(
            tree.remove_node(view).is_none(),
            "a second remove on the same (now-stale) id must be a no-op"
        );
    }

    #[test]
    fn remove_node_rejects_the_root() {
        let mut tree = AppTree::new();
        let root = tree.root();
        assert!(
            tree.remove_node(root).is_none(),
            "the root has no parent to detach from and must be protected"
        );
        assert!(tree.get(root).is_some(), "root must still be live");
    }

    #[test]
    fn removed_node_slot_is_recycled_with_a_bumped_generation() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let first = tree.push_view(root, "").unwrap();
        tree.remove_node(first);

        let second = tree.push_view(root, "").unwrap();
        assert_eq!(
            second.index(),
            first.index(),
            "the freed slot must be reused"
        );
        assert_ne!(
            second.generation(),
            first.generation(),
            "the recycled slot must carry a new generation"
        );
        assert!(tree.get(first).is_none());
        assert!(tree.get(second).is_some());
    }

    #[test]
    fn fire_action_routes_a_live_remote_slot_through_the_installed_hook() {
        // #562 follow-up: this is the dispatch real interactive activation
        // (console `activate_selected`) goes through, unlike
        // `ActionRegistry::fire` (see that method's own test). The hook
        // gets `&mut AppTree` — enough to actually mutate the tree it was
        // fired on, not just learn the id.
        let mut tree = AppTree::new();
        let root = tree.root();
        let action = tree.actions_mut().register_remote();
        let button = tree
            .push_button(root, "Remote", ButtonVariant::Primary, "", Some(action))
            .unwrap();

        tree.actions_mut()
            .set_remote_hook(move |live_tree, hooked_id| {
                assert_eq!(hooked_id, action);
                live_tree.remove_node(button);
            });

        let ctx = tree.fire_action(action);

        assert!(
            tree.get(button).is_none(),
            "the hook must see the SAME tree fire_action was called on"
        );
        assert!(
            !ctx.is_dirty(),
            "a remote hook has no RuntimeCtx to populate — the binding it \
             routes to owns its own dirty/redraw story"
        );
    }

    #[test]
    fn fire_action_does_not_invoke_the_hook_for_a_stale_remote_id() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_remote();
        tree.actions_mut().remove(action);
        let called = std::rc::Rc::new(std::cell::Cell::new(false));
        let called_in = std::rc::Rc::clone(&called);
        tree.actions_mut().set_remote_hook(move |_tree, _id| {
            called_in.set(true);
        });

        tree.fire_action(action);

        assert!(!called.get(), "a stale remote id must not reach the hook");
    }

    #[test]
    fn fire_action_restores_the_hook_so_a_second_fire_still_routes() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_remote();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let calls_in = std::rc::Rc::clone(&calls);
        tree.actions_mut().set_remote_hook(move |_tree, _id| {
            calls_in.set(calls_in.get() + 1);
        });

        tree.fire_action(action);
        tree.fire_action(action);

        assert_eq!(calls.get(), 2, "the hook must be restored after firing");
    }

    #[test]
    fn a_fresh_node_has_an_identity_transform() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        let transform = tree.get(view).unwrap().transform;
        assert!(transform.is_identity());
        assert_eq!(transform.rotation, 0.0);
        assert_eq!(transform.scale, 1.0);
        assert_eq!(transform.opacity, 1.0);
    }

    #[test]
    fn set_rotation_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_rotation(view, 0.0));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_rotation_with_new_value_marks_dirty_and_updates() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(tree.set_rotation(view, 1.5));
        assert!(tree.is_dirty());
        assert_eq!(tree.get(view).unwrap().transform.rotation, 1.5);

        tree.clear_dirty();
        assert!(!tree.set_rotation(view, 1.5), "same value is a no-op again");
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_rotation_rejects_non_finite_input() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_rotation(view, f32::NAN));
        assert!(!tree.set_rotation(view, f32::INFINITY));
        assert!(!tree.is_dirty());
        assert_eq!(tree.get(view).unwrap().transform.rotation, 0.0);
    }

    #[test]
    fn set_rotation_normalizes_negative_zero_to_identity() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.set_rotation(view, 2.0);
        tree.clear_dirty();
        assert!(tree.set_rotation(view, -0.0));
        assert!(tree.get(view).unwrap().transform.is_identity());
    }

    #[test]
    fn set_rotation_on_stale_node_returns_false() {
        let mut tree = AppTree::new();
        let stale = NodeId::from_raw(99, 0);
        assert!(!tree.set_rotation(stale, 1.0));
    }

    #[test]
    fn set_scale_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_scale(view, 1.0));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_scale_with_new_value_marks_dirty_and_updates() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(tree.set_scale(view, 2.0));
        assert!(tree.is_dirty());
        assert_eq!(tree.get(view).unwrap().transform.scale, 2.0);
    }

    #[test]
    fn set_scale_accepts_zero_and_negative_values() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        assert!(tree.set_scale(view, 0.0));
        assert_eq!(tree.get(view).unwrap().transform.scale, 0.0);
        assert!(tree.set_scale(view, -1.0));
        assert_eq!(tree.get(view).unwrap().transform.scale, -1.0);
    }

    #[test]
    fn set_scale_rejects_non_finite_input() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_scale(view, f32::NAN));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_opacity_with_unchanged_value_is_a_no_op() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_opacity(view, 1.0));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn set_opacity_with_new_value_marks_dirty_and_updates() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(tree.set_opacity(view, 0.5));
        assert!(tree.is_dirty());
        assert_eq!(tree.get(view).unwrap().transform.opacity, 0.5);
    }

    #[test]
    fn set_opacity_clamps_out_of_range_values() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        // Starting from a non-default opacity so the clamped `5.0` (-> `1.0`)
        // and clamped `-5.0` (-> `0.0`) are each a real change to detect.
        tree.set_opacity(view, 0.5);
        assert!(tree.set_opacity(view, 5.0));
        assert_eq!(tree.get(view).unwrap().transform.opacity, 1.0);
        assert!(tree.set_opacity(view, -5.0));
        assert_eq!(tree.get(view).unwrap().transform.opacity, 0.0);
    }

    #[test]
    fn set_opacity_rejects_non_finite_input() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        assert!(!tree.set_opacity(view, f32::NAN));
        assert!(!tree.is_dirty());
    }

    fn drawn(tree: &AppTree, id: NodeId) -> Transform {
        tree.get(id).unwrap().transform
    }

    fn of(rotation: f32, scale: f32, opacity: f32) -> Transform {
        Transform {
            rotation,
            scale,
            opacity,
        }
    }

    #[test]
    fn a_declared_and_an_animated_transform_are_kept_apart() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        assert!(tree.declare_transform(view, of(0.5, 3.0, 0.5)));
        assert!(tree.set_rotation(view, 0.25));
        assert!(tree.set_scale(view, 2.0));
        assert!(tree.set_opacity(view, 0.8));
        assert_eq!(drawn(&tree, view), of(0.75, 6.0, 0.4));
        assert_eq!(tree.declared_transform(view), Some(of(0.5, 3.0, 0.5)));
        assert_eq!(tree.animated_transform(view), Some(of(0.25, 2.0, 0.8)));

        // Declaring again replaces and never adds up.
        assert!(tree.declare_opacity(view, 0.25));
        assert_eq!(drawn(&tree, view), of(0.75, 6.0, 0.2));
        assert!(tree.declare_transform(view, Transform::default()));
        assert_eq!(drawn(&tree, view), of(0.25, 2.0, 0.8));
        assert_eq!(tree.animated_transform(view), Some(of(0.25, 2.0, 0.8)));
    }

    #[test]
    fn a_declaration_takes_values_as_the_setters_do() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.clear_dirty();
        for bad in [
            of(f32::NAN, 2.0, 0.5),
            of(1.0, f32::INFINITY, 0.5),
            of(1.0, 2.0, f32::NAN),
        ] {
            assert!(!tree.declare_transform(view, bad));
        }
        assert!(!tree.declare_transform(view, of(-0.0, 1.0, 7.0)));
        assert!(!tree.is_dirty());
        assert!(tree.declare_transform(view, of(-0.0, -0.0, -3.0)));
        assert_eq!(drawn(&tree, view), of(0.0, 0.0, 0.0));
        tree.clear_dirty();
        assert!(!tree.declare_opacity(view, 0.0));
        assert!(!tree.is_dirty());
    }

    #[test]
    fn an_animation_under_a_declared_zero_is_remembered() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.declare_opacity(view, 0.0);
        tree.clear_dirty();
        assert!(!tree.set_opacity(view, 0.5), "draws the same");
        assert!(!tree.is_dirty());
        assert_eq!(tree.animated_transform(view).unwrap().opacity, 0.5);
        assert!(tree.declare_opacity(view, 1.0));
        assert_eq!(drawn(&tree, view).opacity, 0.5);
    }

    #[test]
    fn combined_parts_stay_finite() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.declare_transform(view, of(f32::MAX, f32::MAX, 1.0));
        tree.set_rotation(view, f32::MAX);
        tree.set_scale(view, -2.0);
        assert_eq!(drawn(&tree, view), of(f32::MAX, f32::MIN, 1.0));
    }

    #[test]
    fn a_recycled_slot_and_a_missing_node_have_no_parts() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.declare_opacity(view, 0.5);
        tree.set_opacity(view, 0.5);
        tree.remove_node(view);
        assert_eq!(tree.declared_transform(view), None);
        assert_eq!(tree.animated_transform(view), None);
        assert!(!tree.declare_opacity(view, 0.5));
        let next = tree.push_view(tree.root(), "").unwrap();
        assert_eq!(next.index(), view.index());
        assert_eq!(tree.declared_transform(next), Some(Transform::default()));
        assert_eq!(tree.animated_transform(next), Some(Transform::default()));
    }

    #[test]
    fn a_draft_carries_both_parts() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.declare_opacity(view, 0.5);
        tree.set_opacity(view, 0.8);
        let (result, retired) = tree.edit_nodes(|draft| {
            draft.set_opacity(view, 0.6);
            Ok::<_, ()>(draft.declared_transform(view))
        });
        drop(retired);
        assert_eq!(result.unwrap().unwrap().opacity, 0.5);
        assert_eq!(tree.animated_transform(view).unwrap().opacity, 0.6);
        assert_eq!(drawn(&tree, view).opacity, 0.3);
    }

    #[test]
    fn transform_eq_is_bitwise() {
        assert_eq!(Transform::default(), Transform::default());
        assert_ne!(
            Transform {
                rotation: 0.0,
                scale: 1.0,
                opacity: 1.0
            },
            Transform {
                rotation: 0.1,
                scale: 1.0,
                opacity: 1.0
            }
        );
    }
}
