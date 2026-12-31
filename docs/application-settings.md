# Settings of `Mikui` and their replacements

`mikui::Application` and `mikui::Window` replace the deprecated `mikui::Mikui`
([ADR 0022](architecture/0022-application-core.md)). This page lists every
setting of `mikui::Mikui` and of `mikui_graphics::Mikui` with what replaces it,
or why nothing does yet. A setting with no replacement still works on the old
type.

"Mikui" below says which type has the setting: `mikui` for `mikui::Mikui`,
`graphics` for `mikui_graphics::Mikui`.

| Setting | Mikui | `Application` or `Window` | Why not yet, and what happens today |
|---|---|---|---|
| Content: `child` | both | `Window::child`, or `Window::view` | |
| Sidebar: `with_sidebar` | both | `Window::child(WgpuSidebar::new(…))` | `mikui::Application` registers the sidebar. A `mikui_core::Application` must `register::<WgpuSidebar>()` |
| Title: `with_window_title` | graphics | `Window::title` | Graphics uses it, Web sets `document.title`, Console ignores it |
| Size: `with_window_size` | graphics | `Window::size` | Graphics uses it. The page decides on Web; Console ignores it |
| Run: `run` | both | `Application::run`, `mikui::run` | Takes exactly one window |
| Retained run: `run_retained` (Console) | `mikui` | None | `Application::run` uses Console's `run`, which does not keep rows between frames; nothing chooses the retained one |
| Fonts: `with_slug_font`, `with_slug_font_weights` | both | None | A window has no font option and `Application` no text system. Graphics uses the default face |
| Fonts: `from_core_with_text_system` | graphics | None | As above |
| Bitmap text: `with_bitmap_text` | graphics | None | As above |
| Platform host: `with_platform_host` | both | None | `mikui_graphics::run_application_with_host` takes one, for a `mikui_core::Application`, in the AppKit and the winit window. `mikui::Application::run` passes no host: the AppKit window then uses the system pasteboard, and on winit the clipboard shortcuts do nothing |
| Theme toggle: `with_theme_toggle` | both | None | No option arms the F6 binding. The AppKit and winit windows follow the system's light or dark setting unless `appearance` chooses one |
| Theme toggle flag: `theme_toggle_flag` | both | None | A button of an `Application` has no handle that toggles the theme |
| Embedded title bar: `with_embedded_titlebar` | graphics | None | `WindowOptions` has a title and a size only |
| Vibrancy: `with_vibrancy` | graphics | None | As above |
| Scene: `with_scene`, `set_scene`, `scene` | graphics | None | A window's content is components. The scene path stays on `mikui_graphics` |
| Renderables: `register`, `fallback` | graphics | None | `mikui_core::Application::register` adds how a component is lowered, not how it is painted; the window paints with the built-in renderers |
