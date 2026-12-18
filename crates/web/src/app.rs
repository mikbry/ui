use crate::renderer::WebRenderer;
use mikui_core::theme::{ColorTheme, ThemeMode};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    str::FromStr,
};
use wasm_bindgen::prelude::*;

/// Application contrast preference for the DOM backend.
///
/// Install [`crate::HIGH_CONTRAST_CSS`] after the component recipe and your
/// theme CSS. `High` selects an opaque black/white/yellow palette independently
/// of light/dark and accent choices; `Standard` restores those choices.
/// Consumer overrides and other backends are outside this palette's contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContrastMode {
    #[default]
    Standard,
    High,
}

/// Document preference for explicitly opted-in decorative DOM text.
///
/// Install [`crate::PLAIN_FONT_CSS`], put `mikui-font-scope` on the owning
/// application container and `mikui-font-decorative` on its text/control
/// leaves. `Plain` uses `--mikui-plain-font-family` (system sans by default).
/// Unmarked content and other renderers retain their authored fonts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontMode {
    #[default]
    Authored,
    Plain,
}

struct DocumentFont {
    document: web_sys::Document,
    mode: Rc<Cell<FontMode>>,
}

struct DocumentContrast {
    document: web_sys::Document,
    mode: Rc<Cell<ContrastMode>>,
}

thread_local! {
    // Contrast paints the whole document, so a mount must never keep a stale
    // copy. Retain the selection even after all apps drop or storage fails.
    static DOCUMENT_CONTRAST: RefCell<Option<DocumentContrast>> = const { RefCell::new(None) };
    static DOCUMENT_FONT: RefCell<Option<DocumentFont>> = const { RefCell::new(None) };
}

fn document_font_preference() -> Rc<Cell<FontMode>> {
    DOCUMENT_FONT.with(|preference| {
        let document = crate::utils::document();
        let mut preference = preference.borrow_mut();
        if let Some(active) = preference.as_ref() {
            if active.document == document {
                return active.mode.clone();
            }
        }
        let stored = crate::utils::window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|storage| storage.get_item("mikui-font-mode").ok().flatten());
        let mode = Rc::new(Cell::new(if stored.as_deref() == Some("plain") {
            FontMode::Plain
        } else {
            FontMode::Authored
        }));
        *preference = Some(DocumentFont {
            document,
            mode: mode.clone(),
        });
        mode
    })
}

fn document_contrast_preference() -> Rc<Cell<ContrastMode>> {
    DOCUMENT_CONTRAST.with(|preference| {
        let document = crate::utils::document();
        let mut preference = preference.borrow_mut();
        if let Some(active) = preference.as_ref() {
            if active.document == document {
                return active.mode.clone();
            }
        }
        // Read storage only for the first app in this document. Later mounts
        // use the live selection, including when it could not be persisted.
        let mode = crate::utils::window()
            .local_storage()
            .ok()
            .flatten()
            .and_then(|storage| storage.get_item("mikui-contrast-mode").ok().flatten());
        let mode = Rc::new(Cell::new(if mode.as_deref() == Some("high") {
            ContrastMode::High
        } else {
            ContrastMode::Standard
        }));
        *preference = Some(DocumentContrast {
            document,
            mode: mode.clone(),
        });
        mode
    })
}

pub struct WebApp {
    renderer: WebRenderer,
    theme_mode: ThemeMode,
    color_theme: ColorTheme,
    cached_theme_class: Option<String>,
    contrast_mode: Rc<Cell<ContrastMode>>,
    font_mode: Rc<Cell<FontMode>>,
}

impl WebApp {
    pub fn new(root_id: &str) -> Result<Self, JsValue> {
        let color_theme = ColorTheme::Default;
        let cached_theme_class = Some(color_theme.to_class().to_string());
        let mut app = Self {
            renderer: WebRenderer::new(root_id)?,
            // #550: the actual default (when nothing's been saved to
            // `localStorage` yet) must be `Light`, matching shadcn's own
            // `:root`-first convention and `mikui-graphics`'s own default flip
            // (#549) — `System` here meant a brand-new app on a dark-OS
            // machine added the `.dark` body class unconditionally,
            // making styles.css's light-palette fallback literals (this
            // same issue's other half) moot, since those only resolve
            // once `.dark` ISN'T applied. `load_theme_preferences` below
            // still overwrites this with an explicitly saved choice
            // (including a saved `"system"`) — this only changes the
            // *no-preference-saved* starting point.
            theme_mode: ThemeMode::Light,
            color_theme,
            cached_theme_class,
            contrast_mode: document_contrast_preference(),
            font_mode: document_font_preference(),
        };

        // Load saved theme preferences
        app.load_theme_preferences();

        // Apply initial theme
        app.apply_theme()?;

        Ok(app)
    }

    pub fn renderer(&self) -> &WebRenderer {
        &self.renderer
    }

    pub fn mount(&self) -> Result<(), JsValue> {
        // Apply theme on mount
        self.apply_theme()?;
        Ok(())
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) -> Result<(), JsValue> {
        self.theme_mode = mode;
        self.save_theme_preferences();
        self.apply_theme()
    }

    pub fn set_color_theme(&mut self, theme: ColorTheme) -> Result<(), JsValue> {
        self.cached_theme_class = None;
        self.color_theme = theme;
        self.cached_theme_class = Some(self.color_theme.to_class().to_string());
        self.save_theme_preferences();
        self.apply_theme()
    }

    pub fn get_theme_mode(&self) -> ThemeMode {
        self.theme_mode
    }

    pub fn get_color_theme(&self) -> &ColorTheme {
        &self.color_theme
    }

    /// Selects and persists contrast for every mount in this document.
    /// Unavailable storage does not prevent sharing the in-memory selection.
    pub fn set_contrast_mode(&mut self, mode: ContrastMode) -> Result<(), JsValue> {
        self.contrast_mode.set(mode);
        self.save_theme_preferences();
        self.apply_theme()
    }

    pub fn get_contrast_mode(&self) -> ContrastMode {
        self.contrast_mode.get()
    }

    /// Selects and persists the shared document font preference. CSS reflows
    /// existing nodes without remounting them or replacing focus/action targets.
    /// Storage failures still retain the selection across mounts in memory.
    pub fn set_font_mode(&mut self, mode: FontMode) -> Result<(), JsValue> {
        self.font_mode.set(mode);
        if let Ok(Some(storage)) = crate::utils::window().local_storage() {
            let _ = storage.set_item(
                "mikui-font-mode",
                match mode {
                    FontMode::Authored => "authored",
                    FontMode::Plain => "plain",
                },
            );
        }
        self.apply_font_preference()
    }

    pub fn get_font_mode(&self) -> FontMode {
        self.font_mode.get()
    }

    fn apply_font_preference(&self) -> Result<(), JsValue> {
        let html = crate::utils::document()
            .document_element()
            .ok_or_else(|| JsValue::from_str("No html element found"))?;
        html.class_list()
            .toggle_with_force("mikui-plain-font", self.get_font_mode() == FontMode::Plain)?;
        Ok(())
    }

    fn apply_theme(&self) -> Result<(), JsValue> {
        use crate::utils::document;
        let document = document();

        // Get the html element to apply theme classes
        let html = document
            .document_element()
            .ok_or_else(|| JsValue::from_str("No html element found"))?;

        let html_class_list = html.class_list();

        // Clear all color theme classes from html
        for theme in ColorTheme::all() {
            html_class_list.remove_1(theme.to_class())?;
        }

        // Apply color theme to html element (use cached class to avoid recomputing per render)
        let active_class = self
            .cached_theme_class
            .as_deref()
            .unwrap_or_else(|| self.color_theme.to_class());
        html_class_list.add_1(active_class)?;

        // Apply dark mode to body if it exists
        if let Some(body) = document.body() {
            let body_class_list = body.class_list();
            body_class_list.toggle_with_force(
                "mikui-high-contrast",
                self.get_contrast_mode() == ContrastMode::High,
            )?;

            // Clear theme mode classes
            body_class_list.remove_1("dark")?;
            body_class_list.remove_1("light")?;

            // Apply theme mode
            match self.theme_mode {
                ThemeMode::Dark => {
                    body_class_list.add_1("dark")?;
                }
                ThemeMode::Light => {
                    // Light mode is default, no class needed
                }
                ThemeMode::System => {
                    // Check system preference
                    if self.is_system_dark_mode() {
                        body_class_list.add_1("dark")?;
                    }
                }
            }
        }

        self.apply_font_preference()
    }

    fn is_system_dark_mode(&self) -> bool {
        use crate::utils::window;
        let window = window();

        // Check if matchMedia is available
        if let Ok(Some(media_query)) = window.match_media("(prefers-color-scheme: dark)") {
            return media_query.matches();
        }

        false
    }

    fn save_theme_preferences(&self) {
        use crate::utils::window;

        if let Ok(Some(storage)) = window().local_storage() {
            let theme_mode = match self.theme_mode {
                ThemeMode::Light => "light",
                ThemeMode::Dark => "dark",
                ThemeMode::System => "system",
            };

            let color_theme = match &self.color_theme {
                ColorTheme::Default => "default",
                ColorTheme::Blue => "blue",
                ColorTheme::Green => "green",
                ColorTheme::Amber => "amber",
                ColorTheme::Rose => "rose",
                ColorTheme::Purple => "purple",
                ColorTheme::Orange => "orange",
                ColorTheme::Teal => "teal",
                ColorTheme::Mono => "mono",
                ColorTheme::Scaled => "scaled",
                ColorTheme::Red => "red",
                ColorTheme::Yellow => "yellow",
                ColorTheme::Violet => "violet",
                _ => "default",
            };

            let _ = storage.set_item("mikui-theme-mode", theme_mode);
            let _ = storage.set_item("mikui-color-theme", color_theme);
            let _ = storage.set_item(
                "mikui-contrast-mode",
                match self.get_contrast_mode() {
                    ContrastMode::Standard => "standard",
                    ContrastMode::High => "high",
                },
            );
        }
    }

    fn load_theme_preferences(&mut self) {
        use crate::utils::window;

        if let Ok(Some(storage)) = window().local_storage() {
            // Load theme mode
            if let Ok(Some(mode)) = storage.get_item("mikui-theme-mode") {
                self.theme_mode = match mode.as_str() {
                    "light" => ThemeMode::Light,
                    "dark" => ThemeMode::Dark,
                    "system" => ThemeMode::System,
                    // #550: an unrecognized stored value (corrupted data —
                    // `save_theme_preferences` never writes anything but
                    // the three arms above) is not an explicitly-saved
                    // preference either; falls back to the same `Light`
                    // default as the no-key-at-all case `WebApp::new`
                    // starts from, not `System`.
                    _ => ThemeMode::Light,
                };
            }

            // Load color theme
            if let Ok(Some(theme_str)) = storage.get_item("mikui-color-theme") {
                if let Ok(color_theme) = ColorTheme::from_str(&theme_str) {
                    self.color_theme = color_theme;
                    self.cached_theme_class = Some(self.color_theme.to_class().to_string());
                }
            }
        }
    }
}
