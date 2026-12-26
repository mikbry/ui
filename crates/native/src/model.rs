//! Platform-agnostic menu/tray model. Every type here compiles and is
//! fully testable on every target — the macOS backend (a private `macos`
//! module) reads these values to build real `NSMenu`/`NSStatusItem`
//! objects; the non-macOS stub (a private `stub` module) reads nothing
//! (its functions are no-ops) but still takes the same types, so caller
//! code never needs a `#[cfg(target_os = "macos")]` of its own just to
//! build a menu it may or may not get to install.

/// Caller-assigned identity for a [`MenuItem`]. Deliberately not
/// allocated by this crate (no global counter, no builder-side id
/// generation): the caller already has its own notion of "which action is
/// this" (a command enum discriminant, an existing id space, …), and a
/// second id authority layered on top of that would just be one more
/// thing to keep in sync. [`crate::poll_actions`] reports exactly the
/// ids the caller assigned.
pub type MenuItemId = u64;

/// The top-level native menu bar: an ordered list of top-level [`Menu`]s,
/// each rendered as one `NSMenu`-backed submenu (on macOS) attached to
/// the real menu bar via [`crate::install_menu_bar`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuBar {
    pub menus: Vec<Menu>,
}

impl MenuBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Append a top-level menu, builder-style.
    pub fn menu(mut self, menu: Menu) -> Self {
        self.menus.push(menu);
        self
    }

    /// The top-level menu titled exactly `"Window"`, if any — the one
    /// [`crate::install_menu_bar`] additionally wires (on macOS) via
    /// `NSApplication::setWindowsMenu:` so macOS auto-populates the
    /// standard open-window list into it.
    pub fn windows_menu(&self) -> Option<&Menu> {
        self.menus.iter().find(|menu| menu.title == "Window")
    }
}

/// One menu: a title (shown on the menu bar, or on the parent item when
/// nested as a submenu) plus an ordered list of entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    pub title: String,
    pub entries: Vec<MenuEntry>,
}

impl Menu {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            entries: Vec::new(),
        }
    }

    /// Append an actionable item, builder-style.
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    /// Append a visual separator, builder-style.
    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    /// Append a nested submenu, builder-style.
    pub fn submenu(mut self, menu: Menu) -> Self {
        self.entries.push(MenuEntry::Submenu(menu));
        self
    }
}

/// One row in a [`Menu`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
    Submenu(Menu),
}

/// An actionable (leaf) menu row. Clicking it reports [`Self::id`] through
/// [`crate::poll_actions`] — see that function's own doc for the delivery
/// contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub id: MenuItemId,
    pub title: String,
    pub key_equivalent: Option<KeyEquivalent>,
    /// A disabled item is still visible but un-clickable (greyed out) and
    /// never delivers its id. Defaults to `true` via [`MenuItem::new`].
    pub enabled: bool,
    /// Draws the checkmark glyph macOS uses for a toggled-on item (e.g. a
    /// selected "View > Appearance" choice). Purely visual — this crate
    /// does not toggle it automatically on click; the caller re-builds
    /// and re-installs the menu with the field flipped once it decides
    /// the click changed the checked state.
    pub checked: bool,
}

impl MenuItem {
    /// The id of a standard Copy item: see [`MenuItem::copy`].
    pub const COPY: MenuItemId = 0x6d69_6b75_6900_0001;

    /// The id of a standard Select all item: see [`MenuItem::select_all`].
    pub const SELECT_ALL: MenuItemId = 0x6d69_6b75_6900_0002;

    /// The platform's Copy command, with Command+C. On macOS the item has no
    /// target: it sends `copy:` down the responder chain, whoever answers
    /// enables it, and [`crate::poll_actions`] never reports it. An owned
    /// AppKit window answers it. It is recognised by its id, [`Self::COPY`].
    pub fn copy(title: impl Into<String>) -> Self {
        Self::new(Self::COPY, title)
            .key_equivalent(KeyEquivalent::with_modifiers('c', Modifiers::command()))
    }

    /// The platform's Select all command (`selectAll:`), with Command+A. It
    /// behaves like [`MenuItem::copy`].
    pub fn select_all(title: impl Into<String>) -> Self {
        Self::new(Self::SELECT_ALL, title)
            .key_equivalent(KeyEquivalent::with_modifiers('a', Modifiers::command()))
    }

    /// `enabled: true`, `checked: false`, no key equivalent — the common
    /// case. Chain [`MenuItem::key_equivalent`]/[`MenuItem::enabled`]/
    /// [`MenuItem::checked`] to change any of those.
    pub fn new(id: MenuItemId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            key_equivalent: None,
            enabled: true,
            checked: false,
        }
    }

    pub fn key_equivalent(mut self, key_equivalent: KeyEquivalent) -> Self {
        self.key_equivalent = Some(key_equivalent);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

/// A menu item's keyboard shortcut: a single character plus the modifier
/// keys held with it (e.g. `Command` for "Cmd+Q").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEquivalent {
    pub key: char,
    pub modifiers: Modifiers,
}

impl KeyEquivalent {
    /// No modifiers held — just `key` on its own.
    pub fn new(key: char) -> Self {
        Self {
            key,
            modifiers: Modifiers::default(),
        }
    }

    pub fn with_modifiers(key: char, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }
}

/// Modifier keys held alongside a [`KeyEquivalent`]'s `key`. Plain
/// booleans, not a bitflag type — the macOS backend is the only place
/// that needs to turn these into AppKit's `NSEventModifierFlags` bits,
/// and doing that conversion there keeps this platform-agnostic model
/// free of any AppKit-specific constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub command: bool,
    pub shift: bool,
    pub option: bool,
    pub control: bool,
}

impl Modifiers {
    pub fn command() -> Self {
        Self {
            command: true,
            ..Self::default()
        }
    }

    pub fn shift() -> Self {
        Self {
            shift: true,
            ..Self::default()
        }
    }

    pub fn option() -> Self {
        Self {
            option: true,
            ..Self::default()
        }
    }

    pub fn control() -> Self {
        Self {
            control: true,
            ..Self::default()
        }
    }

    /// Combine with another set of modifiers (e.g.
    /// `Modifiers::command().and(Modifiers::shift())` for "Cmd+Shift").
    pub fn and(self, other: Modifiers) -> Self {
        Self {
            command: self.command || other.command,
            shift: self.shift || other.shift,
            option: self.option || other.option,
            control: self.control || other.control,
        }
    }
}

/// Tray/menu-bar status item configuration, installed via
/// [`crate::install_status_item`].
///
/// There is no image/icon field: synthesizing `NSImage` bitmap data from
/// scratch (the only option under this crate's zero-external-deps
/// constraint — no image-decoding crate, no bundled asset loader) is a
/// large amount of additional hand-written FFI for a cosmetic difference.
/// `title` alone — a short string or a single glyph/emoji — is a fully
/// supported, commonly-shipped look for a real macOS status item (clocks,
/// battery/network meters, …) and is what this crate's macOS backend
/// renders via the status item's button `title`, not a deprecated
/// top-level setter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusItem {
    pub title: Option<String>,
    pub menu: Option<Menu>,
}

impl StatusItem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn menu(mut self, menu: Menu) -> Self {
        self.menu = Some(menu);
        self
    }
}

/// Material for a vibrant (translucent, blurred) window background —
/// `NSVisualEffectView.Material` (`AppKit/NSVisualEffectView.h`,
/// macOS 10.10+). See [`crate::install_vibrancy`].
///
/// This is the modern, non-deprecated subset only: `appearanceBased`/
/// `light`/`dark`/`mediumLight`/`ultraDark` (all deprecated since
/// macOS 10.14, with Apple's own docs recommending one of the materials
/// below instead) are deliberately left out rather than carried as
/// dead weight in a brand-new API.
///
/// Forward-looking note (do not implement yet — #558's own scope note):
/// the newer Liquid Glass material (macOS 26+) is a different AppKit
/// type entirely, `NSGlassEffectView`, not a `Material` variant of this
/// view — see [`crate::install_vibrancy`]'s own doc for the pointer to
/// it. Nothing here extends to that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VibrancyMaterial {
    /// A default window's own ordinary titlebar.
    Titlebar,
    /// Menu item highlight/selection.
    Selection,
    /// A menu's own background.
    Menu,
    /// A popover's own background.
    Popover,
    /// A sidebar/source-list pane's own background.
    Sidebar,
    /// A header/toolbar-adjacent view's own background.
    HeaderView,
    /// A sheet's own background.
    Sheet,
    /// A window's ordinary content background.
    WindowBackground,
    /// A HUD-style floating panel's own background.
    HudWindow,
    /// Full-screen UI chrome.
    FullScreenUi,
    /// A tooltip's own background.
    Tooltip,
    /// General-purpose content-area background.
    ContentBackground,
    /// The area directly under a window's own background — a
    /// general-purpose "frost the whole window" choice, and this
    /// crate's own default (matching the issue's own description of
    /// "a translucent, frosted-glass background that samples and
    /// blurs whatever is behind the window").
    #[default]
    UnderWindowBackground,
    /// The area under a full-page/full-window content pane.
    UnderPageBackground,
}

/// Whether a vibrancy view's blur tracks the window's key/active state —
/// `NSVisualEffectView.State` (`AppKit/NSVisualEffectView.h`). See
/// [`crate::install_vibrancy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VibrancyState {
    /// Blur dims when the window isn't key/active — matches every
    /// other standard AppKit chrome (titlebar, sidebar, …), and is
    /// this crate's own default.
    #[default]
    FollowsWindowActiveState,
    /// Always blur at full strength, active or not.
    Active,
    /// Never blur (effectively transparent), active or not.
    Inactive,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_builder_preserves_order() {
        let bar = MenuBar::new()
            .menu(Menu::new("File"))
            .menu(Menu::new("Edit"))
            .menu(Menu::new("Window"));
        let titles: Vec<&str> = bar.menus.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles, ["File", "Edit", "Window"]);
    }

    #[test]
    fn windows_menu_finds_the_menu_titled_window_exactly() {
        let bar = MenuBar::new()
            .menu(Menu::new("File"))
            .menu(Menu::new("Window").item(MenuItem::new(1, "Minimize")));
        let window_menu = bar.windows_menu().expect("a \"Window\" menu was added");
        assert_eq!(window_menu.entries.len(), 1);
    }

    #[test]
    fn windows_menu_is_none_without_an_exact_title_match() {
        // Case/substring near-misses must not be mistaken for the real
        // "Window" menu — macOS's `setWindowsMenu:` wiring is a
        // deliberate opt-in by exact title, not a fuzzy guess.
        let bar = MenuBar::new().menu(Menu::new("Windows"));
        assert!(bar.windows_menu().is_none());
    }

    #[test]
    fn menu_builder_mixes_items_separators_and_submenus_in_order() {
        let menu = Menu::new("View")
            .item(MenuItem::new(1, "Zoom In"))
            .separator()
            .submenu(Menu::new("Appearance").item(MenuItem::new(2, "Light")));

        assert_eq!(menu.entries.len(), 3);
        assert!(matches!(&menu.entries[0], MenuEntry::Item(item) if item.id == 1));
        assert!(matches!(menu.entries[1], MenuEntry::Separator));
        assert!(matches!(&menu.entries[2], MenuEntry::Submenu(sub) if sub.title == "Appearance"));
    }

    #[test]
    fn menu_item_defaults_are_enabled_unchecked_no_shortcut() {
        let item = MenuItem::new(42, "Quit");
        assert_eq!(item.id, 42);
        assert!(item.enabled);
        assert!(!item.checked);
        assert_eq!(item.key_equivalent, None);
    }

    #[test]
    fn menu_item_builder_methods_override_defaults() {
        let item = MenuItem::new(1, "Quit")
            .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()))
            .enabled(false)
            .checked(true);
        assert!(!item.enabled);
        assert!(item.checked);
        assert_eq!(
            item.key_equivalent,
            Some(KeyEquivalent::with_modifiers('q', Modifiers::command()))
        );
    }

    #[test]
    fn modifiers_and_combines_held_keys() {
        let combined = Modifiers::command().and(Modifiers::shift());
        assert!(combined.command);
        assert!(combined.shift);
        assert!(!combined.option);
        assert!(!combined.control);
    }

    #[test]
    fn key_equivalent_new_has_no_modifiers() {
        let ke = KeyEquivalent::new('a');
        assert_eq!(ke.key, 'a');
        assert_eq!(ke.modifiers, Modifiers::default());
    }

    #[test]
    fn status_item_builder_sets_title_and_menu() {
        let status = StatusItem::new()
            .title("42%")
            .menu(Menu::new("Battery").item(MenuItem::new(1, "Open Settings")));
        assert_eq!(status.title, Some("42%".to_string()));
        assert_eq!(status.menu.unwrap().title, "Battery");
    }

    #[test]
    fn vibrancy_material_default_is_under_window_background() {
        assert_eq!(
            VibrancyMaterial::default(),
            VibrancyMaterial::UnderWindowBackground
        );
    }

    #[test]
    fn vibrancy_state_default_follows_window_active_state() {
        assert_eq!(
            VibrancyState::default(),
            VibrancyState::FollowsWindowActiveState
        );
    }
}
