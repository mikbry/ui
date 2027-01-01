//! Cross-platform component model.
//!
//! `mikui-core` keeps a thin ergonomic builder layer (`View` / `Text` /
//! `Button`) so user code reads naturally:
//!
//! ```ignore
//! Mikui::new().child(
//!     View::new()
//!         .class("flex")
//!         .child(Text::new("hello").variant(TextVariant::Heading1))
//!         .child(Button::new("ok").on_press(|| println!("pressed"))),
//! );
//! ```
//!
//! Under the hood, `Mikui::child` *lowers* the builder values into an
//! [`mikui_runtime::AppTree`] via the [`LoweringRegistry`]. After lowering,
//! every backend walks the same `AppTree` (web / console / wgpu / C / Python)
//! and the parity gate (issue #51 §2) holds.
//!
//! ## Why both builders and the AppTree
//!
//! The Rust public API was load-bearing for v0.4.1 consumers — notably
//! `examples/showcase-common/src/lib.rs`, which must compile byte-unchanged
//! per acceptance criterion #9. The runtime tree is the *storage* layer;
//! the builders are *sugar on handles* (Codex Q2). One model, two
//! ergonomic frontends (Rust + FFI).
//!
//! ## Extending the registry
//!
//! Custom component types implement [`LowerToTree`] and register through
//! [`LoweringRegistry::register`]. Sprint 4 ships a `TestWidget` extension
//! proof in the parity test suite (`crates/runtime/tests/parity.rs`).
//! Real shadcn-parity components (Separator, Tabs, …) are deferred to
//! Sprint 6+ per the issue's "Out of scope" section.

use std::any::{Any, TypeId};
use std::collections::HashMap;

use mikui_runtime::reconcile::NodeKey;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};

pub mod accordion;
pub mod alert;
pub mod alert_dialog;
pub mod aspect_ratio;
pub mod avatar;
pub mod badge;
pub mod breadcrumb;
pub mod button;
pub mod button_group;
pub mod calendar;
pub mod card;
pub mod carousel;
pub mod chart;
pub mod checkbox;
pub mod code_block;
pub mod collapsible;
pub mod combobox;
pub mod command;
pub mod context_menu;
pub mod conversation;
pub mod data_table;
pub mod dialog;
pub mod direction;
pub mod disclosure;
pub mod drawer;
pub mod dropdown_menu;
#[doc(hidden)]
pub mod element_command;
pub mod empty;
pub mod field;
pub mod form;
pub mod hover_card;
pub mod icon;
pub mod image;
pub mod input_group;
pub mod input_otp;
pub mod item;
pub mod kbd;
pub mod label;
pub mod marker;
pub mod menu_list;
pub mod menubar;
pub mod message_scroller;
pub mod navigation_menu;
pub mod overlay;
pub mod pagination;
pub mod popover;
pub mod progress;
pub mod questionnaire;
pub mod radio_cards;
pub mod radio_group;
pub mod scroll_area;
pub mod scroll_projection;
pub mod segmented_select;
pub mod select;
pub mod separator;
pub mod skeleton;
pub mod slider;
pub mod spinner;
pub mod switch;
pub mod table;
pub mod tabs;
pub mod text;
pub mod text_field;
pub mod textarea;
pub mod toast;
pub mod toggle;
pub mod toggle_group;
pub mod tooltip;
pub mod view;
pub mod view_input;

pub use accordion::*;
pub use alert::*;
// Not a glob re-export: same reason `hover_card`'s own comment below
// gives — `alert_dialog::trigger_for`/`open_trigger_ids` share their
// names with `context_menu`'s own bare re-exports just below, and
// `open_alert_dialog`/`close_alert_dialog`/`is_alert_dialog_open` are
// generic enough to risk a future collision too. Every backend calls
// these through the fully-qualified `mikui_core::components::
// alert_dialog::` path.
pub use alert_dialog::{AlertDialog, AlertDialogSize};
pub use aspect_ratio::AspectRatio;
pub use avatar::*;
pub use badge::*;
pub use breadcrumb::*;
pub use button::*;
pub use button_group::*;
pub use calendar::{Calendar, CalendarPresets};
pub use card::*;
pub use carousel::Carousel;
pub use code_block::CodeBlock;
pub use data_table::DataTableView;
pub use direction::DirectionProvider;
// `checkbox`/`toggle` both name their write-back helper `activate`, and
// `radio_group`/`segmented_select`/`select`/`tabs` all name theirs
// `select`/`select_next`/`select_previous` (`select` additionally has
// `open`/`close`/`toggle`/`confirm`/`highlight_next`/`highlight_previous`)
// — every call site reaches these through the submodule path
// (`components::checkbox::activate`, `components::radio_group::select`,
// `components::tabs::select`, `components::select::open`, …), never the
// flat `components::` glob, so only each builder type itself needs
// re-exporting here.
pub use chart::{Chart, ChartTooltip};
pub use checkbox::Checkbox;
pub use collapsible::*;
pub use combobox::Combobox;
pub use command::*;
pub use conversation::*;
pub use dialog::{Dialog, DialogWidth};
pub use drawer::Drawer;
pub use dropdown_menu::{DropdownMenu, MenuEntry, MenuWidth};
// Not a glob re-export: `context_menu::move_highlight`/`confirm_highlighted`
// share their names with `command`'s own (by design — both are the
// backend-facing half of the shared `highlighted_button_id` dispatcher,
// see command.rs's own doc on that function) and every backend already
// calls both through the fully-qualified `mikui_core::components::
// command::`/`context_menu::` path, never through this crate's flat
// `components::` glob.
pub use context_menu::{
    apply_trigger_key, close_context_menu, is_context_menu_open, open_context_menu,
    open_trigger_ids, trigger_for, ContextMenu, ContextMenuItem, ContextMenuKey,
};
// Not a glob re-export: `hover_card::trigger_for` shares its name with
// `context_menu::trigger_for` above (and `pending_deadline`/
// `should_be_open` are generic enough to risk a future collision too) —
// every backend already calls these through the fully-qualified
// `mikui_core::components::hover_card::` path, same convention
// `context_menu`'s own comment above explains.
pub use hover_card::{
    all_trigger_ids as hover_card_trigger_ids, close_hover_card, hover_card_close_delay,
    hover_card_open_delay, is_hover_card_open, open_hover_card, HoverCard,
};
// Not a glob re-export, same convention as `context_menu`/`hover_card`
// above: `is_disclosure_open`/`toggle_disclosure` are generic enough
// names that every backend calls them through the fully-qualified
// `mikui_core::components::disclosure::` path instead.
pub use disclosure::{is_disclosure_open, toggle_disclosure};
pub use empty::Empty;
pub use field::*;
pub use form::Form;
pub use icon::{Icon, IconColor, IconLabel, IconStatus};
pub use image::*;
pub use input_group::{InputGroup, InputGroupAlign};
pub use input_otp::*;
pub use item::*;
pub use kbd::{Kbd, KbdGroup};
pub use label::*;
pub use marker::MarkerGroup;
pub use menu_list::*;
pub use menubar::{Menubar, MenubarMenu, MenubarPanel, MenubarSelection};
pub use message_scroller::MessageScroller;
pub use navigation_menu::{
    NavigationMenu, NavigationMenuGroup, NavigationMenuLink, NavigationPanel,
};
pub use pagination::*;
pub use popover::{Popover, PopoverAlign, PopoverContent};
pub use progress::{ControlledProgress, Progress};
pub use questionnaire::{Questionnaire, QuestionnaireLayout};
pub use radio_cards::RadioCards;
pub use radio_group::{RadioFields, RadioGroup, RadioItem};
pub use scroll_area::*;
pub use segmented_select::*;
pub use select::{Select, SelectOption};
pub use separator::*;
pub use skeleton::*;
pub use slider::{
    decrement, increment, jump_to_max, jump_to_min, page_decrement, page_increment, set_fraction,
    set_value, Orientation as SliderOrientation, RangeSlider, Slider, SliderReading,
};
pub use spinner::Spinner;
pub use switch::{Switch, SwitchSize};
pub use table::*;
pub use tabs::{
    Orientation as TabsOrientation, TabItem, Tabs, TabsReading, Variant as TabsVariant,
};
pub use text::*;
pub use text_field::{TextField, TextFieldKind};
pub use textarea::*;
pub use toast::{ToastPlacement, ToastViewport};
pub use toggle::Toggle;
pub use toggle_group::{ToggleGroup, ToggleGroupItem};
pub use tooltip::{ShortcutTooltip, Tooltip};
pub use view::*;

/// Marker trait for every renderable component.
///
/// `Component` is `Any` so the [`LoweringRegistry`] can dispatch by
/// [`TypeId`]. User-defined components implement
/// `Component` (the marker) plus [`LowerToTree`] (the lowering) and
/// register the type in the registry.
pub trait Component: Any {
    /// Optional stable identifier used by backends for diffing or focus
    /// tracking. The default implementation returns `None`.
    fn id(&self) -> Option<&str> {
        None
    }
}

/// Whether `list` is empty, or was before this run. Nothing was chosen from
/// it then, so what the view gives counts.
pub(crate) fn had_no_choice(live: &AppTree, id: NodeId, kind: &NodeKind, list: &str) -> bool {
    let filled = |kind: &NodeKind| match kind {
        NodeKind::Custom { props, .. } => {
            props[list].as_array().is_some_and(|list| !list.is_empty())
        }
        _ => false,
    };
    !filled(kind) || !live.get(id).is_some_and(|node| filled(&node.kind))
}

/// What tells an item of a list apart from the others across runs of a view.
#[derive(Clone, PartialEq)]
pub(crate) enum Identity {
    Key(NodeKey),
    Value(String),
    Label(String),
}

/// The items of a node's list, kept on the node for the next comparison.
#[derive(Clone, PartialEq)]
pub(crate) struct Identities(pub(crate) Vec<Identity>);

/// Move an index, which `kind` has from the live node, to where its item is in
/// the view's list. The index of an item that is gone stays.
pub(crate) fn follow_item(
    live: &AppTree,
    id: NodeId,
    kind: &mut NodeKind,
    index: &str,
    items: &Identities,
) {
    let (Some(old), NodeKind::Custom { props, .. }) = (live.binding::<Identities>(id), kind) else {
        return;
    };
    let Some(at) = props[index].as_u64().map(|at| at as usize) else {
        return;
    };
    if let Some(found) = find_item(old, at, items) {
        props[index] = serde_json::json!(found);
    }
}

/// Where the item at `at` of `old` is in `items`. Of equal items it takes the
/// one with as many equals before it, or the last of them.
pub(crate) fn find_item(old: &Identities, at: usize, items: &Identities) -> Option<usize> {
    let item = old.0.get(at)?;
    let before = old.0[..at].iter().filter(|&other| other == item).count();
    let equal = items
        .0
        .iter()
        .enumerate()
        .filter(|(_, other)| *other == item);
    equal.take(before + 1).last().map(|(found, _)| found)
}

/// A comparison keeps an index that the user chose. The view may have
/// shortened the list it points into: then `kind` gets the last item. Without
/// a choice, or when that item is disabled, it gets `given`, the index of the
/// view.
pub(crate) fn keep_in_range(
    live: &AppTree,
    id: NodeId,
    kind: &mut NodeKind,
    (index, given): (&str, &serde_json::Value),
    list: &str,
) {
    let no_choice = had_no_choice(live, id, kind, list);
    let NodeKind::Custom { props, .. } = kind else {
        return;
    };
    let count = props[list].as_array().map_or(0, Vec::len);
    if no_choice {
        props[index] = given.clone();
    } else if props[index].as_u64().is_some_and(|at| at >= count as u64) {
        let last = count - 1;
        let disabled =
            props["option_meta"][last]["disabled"] == true || props["item_disabled"][last] == true;
        props[index] = if disabled {
            given.clone()
        } else {
            serde_json::json!(last)
        };
    }
}

/// Lowering trait — converts a builder value into one or more nodes in an
/// [`AppTree`] and returns the id of the inserted root for that builder.
///
/// Implementations take `&mut self` so internal `Vec<Box<dyn Component>>`
/// children can be moved out via `std::mem::take` without consuming the box
/// — this avoids the trait-object upcast (`Box<dyn Component>` →
/// `Box<dyn Any>`) which is unstable on the workspace MSRV (Rust 1.84;
/// stabilised in 1.86).
///
/// Downstream components implement this on their own types and register
/// them through a [`LoweringRegistry`].
pub trait LowerToTree: Component {
    /// Lower `self` under `parent`, returning the id of the inserted root.
    ///
    /// When borrowing a retained tree, keep the builder alive until the
    /// borrow ends, on both success and failure. Composite builders can
    /// use [`mikui_runtime::tree::Retired::scope`] for their children and
    /// [`AppTree::retire`] for values consumed during lowering.
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError>;
}

// A shared handler can produce zero actions. Consume it once even then,
// keeping a reference in the enclosing edit until the live borrow ends.
fn take_handler<T: ?Sized + 'static>(
    tree: &mut AppTree,
    handler: &mut Option<std::rc::Rc<T>>,
) -> Option<std::rc::Rc<T>> {
    let handler = handler.take()?;
    tree.retire(handler.clone());
    Some(handler)
}

type LowerFn = std::rc::Rc<
    dyn Fn(
        &mut dyn Component,
        &mut AppTree,
        NodeId,
        &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError>,
>;

/// Registry of [`LowerToTree`] handlers keyed by [`TypeId`]. Mirrors the
/// `WebRendererRegistry` extension pattern at the lowering boundary so the
/// same shape works for every binding.
#[derive(Clone)]
pub struct LoweringRegistry {
    handlers: HashMap<TypeId, (&'static str, LowerFn)>,
}

impl LoweringRegistry {
    /// Empty registry. Prefer [`LoweringRegistry::with_defaults`].
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }

    /// Registry pre-populated with lowering for the built-in `mikui-core`
    /// component types ([`View`], [`Text`], [`Button`]).
    pub fn with_defaults() -> Self {
        let mut reg = Self::new();
        reg.register::<View>();
        reg.register::<crate::views::Placed>();
        reg.register::<Attachment>();
        reg.register::<AttachmentGroup>();
        reg.register::<Bubble>();
        reg.register::<BubbleGroup>();
        reg.register::<Marker>();
        reg.register::<MarkerGroup>();
        reg.register::<Message>();
        reg.register::<MessageGroup>();
        reg.register::<MessageThread>();
        reg.register::<MessageScroller>();
        reg.register::<AspectRatio>();
        reg.register::<Empty>();
        reg.register::<DirectionProvider>();
        reg.register::<Text>();
        reg.register::<Label>();
        reg.register::<Field>();
        reg.register::<FieldGroup>();
        reg.register::<FieldSet>();
        reg.register::<Form>();
        reg.register::<Button>();
        reg.register::<ButtonGroup>();
        reg.register::<InputButtonGroup>();
        reg.register::<Card>();
        reg.register::<Calendar>();
        reg.register::<calendar::CalendarPresets>();
        reg.register::<Carousel>();
        reg.register::<CodeBlock>();
        reg.register::<DataTableView>();
        reg.register::<ScrollArea>();
        reg.register::<TextField>();
        reg.register::<InputGroup>();
        reg.register::<Icon>();
        reg.register::<Image>();
        reg.register::<MenuList>();
        reg.register::<Menubar>();
        reg.register::<NavigationMenu>();
        reg.register::<Popover>();
        reg.register::<PopoverContent>();
        reg.register::<Badge>();
        reg.register::<Kbd>();
        reg.register::<KbdGroup>();
        reg.register::<Switch>();
        reg.register::<Toggle>();
        reg.register::<ToggleGroup>();
        reg.register::<Tooltip>();
        reg.register::<tooltip::ShortcutTooltip>();
        reg.register::<ToastViewport>();
        reg.register::<Chart>();
        reg.register::<chart::ChartTooltip>();
        reg.register::<Checkbox>();
        reg.register::<Slider>();
        reg.register::<RangeSlider>();
        reg.register::<SegmentedSelect>();
        reg.register::<RadioCards>();
        reg.register::<RadioFields>();
        reg.register::<RadioGroup>();
        reg.register::<Separator>();
        reg.register::<Item>();
        reg.register::<ItemGroup>();
        reg.register::<Textarea>();
        reg.register::<Tabs>();
        reg.register::<Select>();
        reg.register::<Combobox>();
        reg.register::<Table>();
        reg.register::<Alert>();
        reg.register::<Progress>();
        reg.register::<ControlledProgress>();
        reg.register::<Questionnaire>();
        reg.register::<Skeleton>();
        reg.register::<Spinner>();
        reg.register::<Breadcrumb>();
        reg.register::<Avatar>();
        reg.register::<AvatarGroup>();
        reg.register::<Collapsible>();
        reg.register::<CollapsibleTrigger>();
        reg.register::<CollapsibleContent>();
        reg.register::<Accordion>();
        reg.register::<Pagination>();
        reg.register::<PaginationLinks>();
        reg.register::<InputOtp>();
        reg.register::<Command>();
        reg.register::<ContextMenu>();
        reg.register::<HoverCard>();
        reg.register::<AlertDialog>();
        reg.register::<Dialog>();
        reg.register::<Drawer>();
        reg.register::<DropdownMenu>();
        reg
    }

    /// Register `T` so the registry can lower it. Re-registering overwrites.
    pub fn register<T: LowerToTree + 'static>(&mut self) -> &mut Self {
        let lower: LowerFn = std::rc::Rc::new(
            |comp: &mut dyn Component,
             tree: &mut AppTree,
             parent: NodeId,
             registry: &LoweringRegistry| {
                // Same downcast pattern `mikui-web`'s `WebRendererRegistry`
                // uses: cast `&mut dyn Component` to `&mut dyn Any` (works
                // because `Component: Any`) and then downcast to the
                // concrete type the handler was registered for.
                let any: &mut dyn Any = comp;
                let typed = any
                    .downcast_mut::<T>()
                    .expect("LoweringRegistry: TypeId matched but downcast failed");
                // An application's own component keeps no line, and takes
                // none from a composite around it.
                #[cfg(debug_assertions)]
                let _foreign = {
                    let library = ["mikui_core::", "mikui_graphics::", "mikui_console::"];
                    let name = std::any::type_name::<T>();
                    (!library.iter().any(|own| name.starts_with(own)))
                        .then(|| mikui_runtime::source::enter(None))
                };
                typed.lower_to_tree(tree, parent, registry)
            },
        );
        let name = std::any::type_name::<T>();
        self.handlers.insert(TypeId::of::<T>(), (name, lower));
        self
    }

    /// The type names of the registered components, for coverage tests.
    #[doc(hidden)]
    pub fn registered(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.handlers.values().map(|&(name, _)| name)
    }

    pub fn has_lowering_for<T: 'static>(&self) -> bool {
        self.handlers.contains_key(&TypeId::of::<T>())
    }

    /// Consume successful children, leaving the failed child and unvisited
    /// siblings on their owner. Even successful children may still own
    /// captures (for example a control with no actionable items).
    fn lower_children(
        &self,
        children: &mut Vec<Box<dyn Component>>,
        tree: &mut AppTree,
        parent: NodeId,
    ) -> Result<(), ClassParseError> {
        for (index, child) in children.iter_mut().enumerate() {
            if let Err(error) = self.lower(child.as_mut(), tree, parent) {
                for child in children.drain(..index) {
                    tree.retire(child);
                }
                return Err(error);
            }
        }
        if !children.is_empty() {
            tree.retire(std::mem::take(children));
        }
        Ok(())
    }

    /// Lower a boxed builder value into `tree` under `parent`.
    ///
    /// This consumes the builder even on error. An active edit or retirement
    /// scope owns it until release. Otherwise it drops here, so use
    /// [`Self::lower`] when the caller holds a retained tree borrow.
    ///
    /// The handler downcasts `&mut dyn Component` to the concrete type, so
    /// the box can move data out of internal fields (e.g. `View::children`)
    /// via `std::mem::take` rather than consuming the box itself.
    ///
    /// Errors:
    /// - The component's type was never registered → returns a
    ///   `ClassParseError::UnknownToken` carrying the missing type-id. We
    ///   surface as a class-parse-shaped error so callers have a single
    ///   error type to handle. Future sprints may add a richer `LowerError`
    ///   if extension volume grows.
    ///
    /// An unrecognized utility in the component's class string is *not* an
    /// error (#269) — it is dropped (and logged) by `StyleClass::parse`,
    /// which never fails on it.
    pub fn lower_boxed(
        &self,
        mut boxed: Box<dyn Component>,
        tree: &mut AppTree,
        parent: NodeId,
    ) -> Result<NodeId, ClassParseError> {
        let result = self.lower(&mut *boxed, tree, parent);
        tree.retire(boxed);
        result
    }

    /// Lower a type-erased builder without taking ownership of it.
    ///
    /// When lowering into a retained tree, keep the builder alive until the
    /// mutable borrow ends. Even successful lowering can leave discarded
    /// callbacks whose destructors read that same tree. As with [`Self::lower_boxed`],
    /// lowering may consume builder fields even on error.
    pub fn lower(
        &self,
        component: &mut dyn Component,
        tree: &mut AppTree,
        parent: NodeId,
    ) -> Result<NodeId, ClassParseError> {
        let any_ref: &dyn Any = component;
        let type_id = any_ref.type_id();
        let _lowering = crate::views::lowering(type_id);
        if let Some((_, handler)) = self.handlers.get(&type_id) {
            handler(component, &mut tree.building(), parent, self)
        } else {
            Err(ClassParseError::UnknownToken(format!(
                "<unregistered component type {type_id:?}>"
            )))
        }
    }
}

impl Default for LoweringRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// Lower `children`, in order, under the root of a new tree.
pub(crate) fn lower_tree(
    registry: &LoweringRegistry,
    children: Vec<Box<dyn Component>>,
) -> Result<AppTree, ClassParseError> {
    let mut tree = AppTree::new();
    let root = tree.root();
    for child in children {
        registry.lower_boxed(child, &mut tree, root)?;
    }
    Ok(tree)
}

/// Top-level app container. Holds the [`AppTree`] and the
/// [`LoweringRegistry`] used to convert builder values into nodes.
pub struct Mikui {
    tree: AppTree,
    registry: LoweringRegistry,
}

impl Mikui {
    pub fn new() -> Self {
        Self {
            tree: AppTree::new(),
            registry: LoweringRegistry::with_defaults(),
        }
    }

    /// Build a `Mikui` around a pre-existing [`AppTree`]. Used by FFI
    /// bindings (`mikui-c`, `mikui-py`) that own their `AppTree` directly
    /// and need to hand it to a backend's `run` loop without losing it
    /// in the process.
    ///
    /// The lowering registry resets to defaults — any custom registrations
    /// the caller wants must be re-applied via [`Mikui::register`].
    pub fn with_tree(tree: AppTree) -> Self {
        Self {
            tree,
            registry: LoweringRegistry::with_defaults(),
        }
    }

    /// A tree of `children` that owns `registry`.
    pub(crate) fn from_registry(
        registry: LoweringRegistry,
        children: Vec<Box<dyn Component>>,
    ) -> Result<Self, ClassParseError> {
        let tree = lower_tree(&registry, children)?;
        Ok(Self { tree, registry })
    }

    /// Append a child to this UI tree.
    ///
    /// `.child()` keeps the user-facing builder API infallible (matching the
    /// v0.4.1 surface). Since #269, an unrecognized utility class in the
    /// child's class string is *not* a reason to panic — `StyleClass::parse`
    /// drops it (logging a warning) and every other class on the string
    /// still applies. The panic below is `#[track_caller]`, so on the rare
    /// genuine error it still blames your `.child(...)` call site instead of
    /// mikui-core internals.
    ///
    /// # Panics
    ///
    /// Panics only if `child`'s concrete type was never registered with this
    /// `Mikui`'s [`LoweringRegistry`] (see [`Mikui::register`]) — a
    /// programming error, not a class-string typo. For the fallible variant
    /// that surfaces [`ClassParseError`] instead of panicking, use
    /// [`Mikui::try_child`].
    ///
    /// # Examples
    ///
    /// ```
    /// use mikui_core::prelude::{Mikui, View};
    ///
    /// let app = Mikui::new().child(View::new().class("flex-col gap-4"));
    /// assert_eq!(app.children_len(), 1);
    /// ```
    #[track_caller]
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        let boxed: Box<dyn Component> = Box::new(child);
        let root = self.tree.root();
        if let Err(err) = self.registry.lower_boxed(boxed, &mut self.tree, root) {
            panic!("mikui-core: failed to append child — {err}");
        }
        self
    }

    /// Fallible variant of [`Mikui::child`] that returns an error instead of
    /// panicking. Since #269 the only remaining error source is
    /// `child`'s type not being registered with this `Mikui` — an
    /// unrecognized utility class is never an error (see [`Mikui::child`]).
    pub fn try_child(mut self, child: impl Component + 'static) -> Result<Self, ClassParseError> {
        let boxed: Box<dyn Component> = Box::new(child);
        let root = self.tree.root();
        self.registry.lower_boxed(boxed, &mut self.tree, root)?;
        Ok(self)
    }

    /// Register a custom component type with the lowering registry.
    pub fn register<T: LowerToTree + 'static>(mut self) -> Self {
        self.registry.register::<T>();
        self
    }

    /// Read access to the constructed tree. Backends consume this.
    pub fn tree(&self) -> &AppTree {
        &self.tree
    }

    /// Mutable tree access. Backends that need to fire actions or rebuild
    /// nodes after construction use this.
    pub fn tree_mut(&mut self) -> &mut AppTree {
        &mut self.tree
    }

    /// Read access to the lowering registry.
    pub fn registry(&self) -> &LoweringRegistry {
        &self.registry
    }

    /// Consume `self` and yield (tree, registry) — used by backend bridges
    /// that want to take ownership and append more nodes themselves.
    pub fn into_parts(self) -> (AppTree, LoweringRegistry) {
        (self.tree, self.registry)
    }

    /// Number of children directly under the root. Kept for backwards
    /// compatibility with tests that asserted on the old `.children().len()`
    /// shape; new code should walk `tree()` instead.
    pub fn children_len(&self) -> usize {
        self.tree
            .get(self.tree.root())
            .map(|n| n.children.len())
            .unwrap_or(0)
    }
}

impl Default for Mikui {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod hover_presentation_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::ButtonVariant;

    #[test]
    fn lowering_consumes_only_successful_children() {
        struct Unsupported;
        impl Component for Unsupported {}

        let registry = LoweringRegistry::with_defaults();
        let mut tree = AppTree::new();
        let root = tree.root();
        let mut card = Card::new()
            .child(Text::new("First"))
            .child(Unsupported)
            .child(Button::new("Last"));
        assert!(card.lower_to_tree(&mut tree, root, &registry).is_err());
        assert_eq!(card.children_len(), 2);

        let mut card = Card::new().child(Button::new("Save").on_press(|| {}));
        let mut scroll = ScrollArea::new().child(Text::new("Row"));
        let mut table = Table::new().row(TableRow::new().cell(TableCell::text("Cell")));
        card.lower_to_tree(&mut tree, root, &registry).unwrap();
        scroll.lower_to_tree(&mut tree, root, &registry).unwrap();
        table.lower_to_tree(&mut tree, root, &registry).unwrap();
        assert_eq!(card.children_len(), 0);
        assert_eq!(scroll.children_len(), 0);
        assert_eq!(table.row_count(), 0);
        assert_eq!(tree.actions().len(), 1);
    }

    #[test]
    fn component_tree_is_constructible_without_any_backend() {
        let app = Mikui::new().child(
            View::new()
                .class("flex")
                .child(Text::new("hello"))
                .child(Button::new("ok").variant(ButtonVariant::Primary)),
        );

        // Root + outer View + Text + Button = 4 live nodes.
        assert_eq!(app.tree().len(), 4);
        assert_eq!(app.children_len(), 1);
    }

    #[test]
    fn try_child_succeeds_on_an_unknown_class() {
        // #269: an unrecognized utility class is dropped, not an error.
        let app = Mikui::new()
            .try_child(View::new().class("totally-bogus-utility"))
            .expect("try_child must not reject an unknown class");
        assert_eq!(app.children_len(), 1);
    }

    #[test]
    fn child_does_not_panic_on_unknown_class() {
        // #269 acceptance criterion: an unrecognized token does not panic —
        // the component still gets appended.
        let app = Mikui::new().child(View::new().class("totally-bogus-utility"));
        assert_eq!(app.children_len(), 1);
    }

    #[test]
    fn child_still_applies_every_other_class_around_an_unknown_token() {
        // #269 acceptance criterion: the component still renders with its
        // other classes applied, regardless of where the unknown token sits
        // in the string.
        let app = Mikui::new().child(View::new().class("flex-col totally-bogus-utility gap-4"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let view = app.tree().get(root.children[0]).unwrap();
        assert!(view.resolved.flex_column);
        assert_eq!(view.resolved.gap, Some(4));
        assert_eq!(view.resolved.unknown_count, 1);
    }
}
