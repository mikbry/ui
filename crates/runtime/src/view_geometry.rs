//! Optional sizing and flex geometry for ordinary View nodes.

/// Pixel values for layouts that cannot be expressed by the class scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewGeometry {
    pub max_width: Option<u32>,
    pub height: Option<u32>,
    /// The height never goes below this, whatever the content takes.
    pub min_height: Option<u32>,
    pub gap: Option<u32>,
    pub padding: Option<u32>,
    /// Override horizontal padding without changing the block axis.
    pub padding_inline: Option<u32>,
    /// Allocate the available main axis evenly among visible children.
    pub equal_children: bool,
    /// Grow within a flex parent from a zero main-axis basis.
    pub fill: bool,
    /// Relative share of spare main-axis space for a filling view. Defaults to one.
    pub grow: Option<u16>,
    /// Use the available inline width up to the maximum width.
    pub full_width: bool,
    /// Clip content to the view bounds independently of input handling.
    pub clip: bool,
}

/// Independent inline padding for a View, overriding symmetric padding.
/// The layout engine resolves logical order before mirroring RTL children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlinePadding {
    pub start: u32,
    pub end: u32,
}

/// CSS `justify-content: flex-end` for a row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JustifyEnd;

/// Place a row's children from logical end to start while preserving source order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReverseRow;

/// The node's opacity fades it and what it holds as one group, as CSS
/// `opacity` does, over a backdrop of one colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupOpacity;

/// As CSS `height: 100%` with the content's height as the least: the whole
/// height of a parent that has one, else the content's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FullHeight;

/// Intrinsic cross-axis sizing in a column, capped by the available width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitContent {
    pub max_percent: u8,
    pub inline_end: bool,
}

/// The second child of a two-child column overlaps the first child's edge.
/// Offsets are measured in logical pixels and fractions of the second child's height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeOverlay {
    pub inline_end: bool,
    pub block_start: bool,
    pub inset: f32,
    pub outside: f32,
}

/// Center an overlapping child horizontally within its containing block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CenterInline;

/// A passive child sharing the inline flow of an element's own content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineEndContent {
    pub child: crate::NodeId,
    pub gap: u32,
    pub padding: u32,
    pub border: u32,
    pub padding_reduction: u32,
}

impl crate::reconcile::RemapIds for InlineEndContent {
    fn remap_ids(&self, ids: &crate::reconcile::Ids) -> Self {
        Self {
            child: ids.node(self.child),
            ..*self
        }
    }
}

/// Lay out the children as a row once the allocated inner width reaches the threshold.
/// Narrower allocations stack the children in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponsiveRow {
    pub min_width: u32,
}

/// Let an editable element grow to fit the height of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextContentHeight {
    pub minimum: u32,
}

/// Semantic and part attributes projected with the element that owns them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElementAttributes(pub Vec<(&'static str, String)>);

/// Prevent descendants from becoming interactive through local state updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisabledScope;

/// Extra space occupied by borders or other decorations inside a View.
/// Layout adds this to the element's normal padding before sizing children.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContentInsets {
    pub inline: f32,
    pub top: f32,
    pub bottom: f32,
}

/// A View without a box of its own in layout: its children are placed as its
/// parent's, as with CSS `display: contents`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contents;

/// A View whose bounds are supplied by a separate layout pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutOfFlow;

/// Omit the Graphics frame of a scrolling View while retaining its viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frameless;

/// A scrolling View that also draws a bar for its horizontal axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HorizontalScrollbar;

/// The accessible name of a scrolling View.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScrollAreaLabel(pub String);

/// A scrolling View that keeps no room for a border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unbordered;

/// A single-child structural wrapper occupies space only when its child does.
/// Read the child's current style at layout time so a class change or a new
/// viewport cannot leave a stale visibility override on the parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FollowChildVisibility;

impl FollowChildVisibility {
    pub fn source(tree: &crate::AppTree, id: crate::NodeId) -> Option<&crate::ResolvedStyle> {
        tree.presentation::<Self>(id)?;
        let [child] = tree.get(id)?.children.as_slice() else {
            return None;
        };
        Some(&tree.get(*child)?.resolved)
    }
}

/// Maximum inline extent of a separately positioned panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineLimit(pub u32);

/// Align items to the logical start of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlignStart;

/// Divide the action row into equal columns even in narrow layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqualActions;

/// Center overlapping content inside an explicitly sized box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayeredBox;

/// Square at the block and inline end of a layered box, sized in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CornerAdornment(pub u32);

/// Exact side length for a square cell in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Square(pub u32);

/// CSS `width: fit-content` for a View in a column: as wide as its content, up
/// to the column, and placed as the column aligns its children.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentWidth;

/// CSS `flex: 1` for a row's child: an equal share of what the other children
/// leave, but never less than its content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EqualShare;

/// The side that replaces [`Square`]'s from the viewport width `from`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WideSquare {
    pub from: f32,
    pub side: u32,
}

/// Space a View takes on one side of a viewport width, on top of its class.
/// `gap`, `height` and `ratio` replace what the class would give.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpacingAt {
    pub inline: f32,
    pub top: f32,
    pub bottom: f32,
    pub gap: f32,
    pub height: Option<f32>,
    /// Width over height.
    pub ratio: Option<f32>,
    /// Center the View's own text lines.
    pub center_text: bool,
}

/// A View's [`SpacingAt`] below and from the viewport width `from`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spacing {
    pub from: f32,
    pub narrow: SpacingAt,
    pub wide: SpacingAt,
}

impl Spacing {
    pub fn at(&self, viewport_width: f32) -> &SpacingAt {
        if viewport_width >= self.from {
            &self.wide
        } else {
            &self.narrow
        }
    }
}

/// Show a View only on the named sides of the viewport width `from`. Elsewhere
/// it takes no space, paint or focus and is not announced. Each renderer
/// applies this itself, so it needs no stylesheet. On the Web the width is the
/// one a media query sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownAt {
    pub from: f32,
    pub narrow: bool,
    pub wide: bool,
}

impl ShownAt {
    pub fn at(&self, viewport_width: f32) -> bool {
        if viewport_width >= self.from {
            self.wide
        } else {
            self.narrow
        }
    }
}

/// A child taken out of its parent's column and placed against the top and
/// inline end of the parent's content box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerPinned {
    pub end: f32,
    pub top: f32,
}

/// Grow to fill the column from this viewport width up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FillFrom(pub f32);

/// Give up height, down to none, in a column that is too short for its content.
/// Other Views keep the height of theirs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShrinkToFit;

/// An [`OutOfFlow`] child placed along its parent's main axis and centred
/// across it, such as a slider's thumb and filled range. The parent's inline
/// axis runs from its start edge, so right to left is mirrored, and a vertical
/// one from the bottom. Places are fractions of a scale, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    pub vertical: bool,
    pub part: AlongPart,
    /// The length of the point that travels the scale. Its centre stops half of
    /// this inside each end.
    pub point: f32,
    /// The child's size across the axis.
    pub across: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlongPart {
    /// The travelling point itself.
    Point(f32),
    /// From the start edge, or the point's centre at `from`, to its centre at `to`.
    Span { from: Option<f32>, to: f32 },
}

impl Along {
    /// The distance from the start of the axis to the child, and the child's
    /// length, on an axis `length` long.
    pub fn extent(&self, length: f32) -> (f32, f32) {
        let center = |at: f32| self.point / 2. + (length - self.point) * at;
        match self.part {
            AlongPart::Point(at) => (center(at) - self.point / 2., self.point),
            AlongPart::Span { from, to } => {
                let start = from.map_or(0., center);
                (start, (center(to) - start).max(0.))
            }
        }
    }

    /// [`extent`](Self::extent) as CSS lengths, where `100%` is the axis.
    pub fn css(&self) -> (String, String) {
        let half = self.point / 2.;
        let travel = format!("(100% - {}px)", self.point);
        match self.part {
            AlongPart::Point(at) => (
                format!("calc({travel} * {at})"),
                format!("{}px", self.point),
            ),
            AlongPart::Span { from: None, to } => {
                ("0px".into(), format!("calc({half}px + {travel} * {to})"))
            }
            AlongPart::Span {
                from: Some(from),
                to,
            } => (
                format!("calc({half}px + {travel} * {from})"),
                format!("calc({travel} * {})", (to - from).max(0.)),
            ),
        }
    }

    /// The fraction of the scale that has a point's centre `position` along an
    /// axis `length` long: the inverse of [`extent`](Self::extent). It is not
    /// clamped, so that a caller can first take off a grab offset.
    pub fn fraction_at(position: f32, length: f32, point: f32) -> f32 {
        let travel = length - point;
        if travel > 0. {
            (position - point / 2.) / travel
        } else {
            position / length
        }
    }
}

/// Whether `id` is an overlay: taken out of flow to lie on another layer. An
/// [`Along`] child is out of the column only, and belongs to its parent.
pub fn is_overlay(tree: &crate::AppTree, id: crate::NodeId) -> bool {
    tree.presentation::<OutOfFlow>(id).is_some() && tree.presentation::<Along>(id).is_none()
}

/// Paint and hit this element above its siblings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnTop(pub bool);
