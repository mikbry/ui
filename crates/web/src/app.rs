use crate::renderer::WebRenderer;
use mikui_core::theme::{ColorTheme, ThemeMode};
use std::str::FromStr;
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

pub struct WebApp {
    renderer: WebRenderer,
    theme_mode: ThemeMode,
    color_theme: ColorTheme,
    cached_theme_class: Option<String>,
    contrast_mode: ContrastMode,
}

impl WebApp {
    pub fn new(root_id: &str) -> Result<Self, JsValue> {
        let color_theme = ColorTheme::Default;
        let cached_theme_class = Some(color_theme.to_class().to_string());
        let mut app = Self {
            renderer: WebRenderer::new(root_id)?,
            // #550: the actual default (when nothing's been saved to
            // `localStorage` yet) must be `Light`, matching shadcn's own
            // `:root`-first convention and `mikui-wgpu`'s own default flip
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
            contrast_mode: ContrastMode::Standard,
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

    /// Selects and persists contrast without replacing the saved theme.
    pub fn set_contrast_mode(&mut self, mode: ContrastMode) -> Result<(), JsValue> {
        self.contrast_mode = mode;
        self.save_theme_preferences();
        self.apply_theme()
    }

    pub fn get_contrast_mode(&self) -> ContrastMode {
        self.contrast_mode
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
                self.contrast_mode == ContrastMode::High,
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

        Ok(())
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
                match self.contrast_mode {
                    ContrastMode::Standard => "standard",
                    ContrastMode::High => "high",
                },
            );
        }
    }

    fn load_theme_preferences(&mut self) {
        use crate::utils::window;

        if let Ok(Some(storage)) = window().local_storage() {
            self.contrast_mode = match storage.get_item("mikui-contrast-mode") {
                Ok(Some(value)) if value == "high" => ContrastMode::High,
                _ => ContrastMode::Standard,
            };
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
