//! The application line that created a component (development builds).

/// Kept by every built-in component. Zero-sized in release builds.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    #[cfg(debug_assertions)]
    at: Option<&'static std::panic::Location<'static>>,
}

impl Origin {
    /// The caller's line. A caller inside mikui gives none, so that a part of
    /// a composite reports the composite's line.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn caller() -> Self {
        #[cfg(debug_assertions)]
        {
            let at = std::panic::Location::caller();
            Self {
                at: (!inside_mikui(at.file())).then_some(at),
            }
        }
        #[cfg(not(debug_assertions))]
        Self {}
    }

    /// Give the nodes of the component that is lowered this line, until the
    /// guard is dropped.
    pub fn enter(self) -> Option<mikui_runtime::source::Entered> {
        #[cfg(debug_assertions)]
        {
            self.at.map(|at| mikui_runtime::source::enter(Some(at)))
        }
        #[cfg(not(debug_assertions))]
        None
    }
}

/// Whether `file` is library code: the standard library, or the sources of a
/// mikui crate, which lie beside this one in a workspace and in a registry.
#[cfg(debug_assertions)]
fn inside_mikui(file: &str) -> bool {
    let separator = ['/', '\\'];
    let here = file!().trim_end_matches("origin.rs");
    let this_crate = here.trim_end_matches(separator).trim_end_matches("src");
    let crates = this_crate.trim_end_matches(separator);
    let crates = &crates[..crates.rfind(separator).map_or(0, |at| at + 1)];
    let beside = file
        .strip_prefix(crates)
        .and_then(|path| path.split_once(separator));
    file.starts_with("/rustc/")
        || file.replace('\\', "/").contains("/rustlib/src/rust/")
        || beside.is_some_and(|(name, path)| {
            let ours = matches!(name, "core" | "graphics" | "console" | "web")
                || name.starts_with("mikui");
            ours && path.starts_with("src")
        })
}
