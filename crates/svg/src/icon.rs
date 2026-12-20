//! The application-side helper for the `Icon` element (#1250): turn SVG source
//! or an SVG file into the `mikui-vector` [`Document`] that
//! `mikui_core::components::Icon::from_document` takes. `mikui-core` parses no
//! SVG and does no I/O; this is where an application does both.
//!
//! This crate does not depend on `mikui-core`.

use std::path::Path;

use crate::{parse_svg, Document, SvgError};

/// Why an icon file could not be turned into a [`Document`].
#[derive(Debug, thiserror::Error)]
pub enum IconFileError {
    /// The file could not be read (missing, not UTF-8, ...).
    #[error("could not read the icon file: {0}")]
    Io(#[from] std::io::Error),
    /// The file's content is outside the supported SVG subset.
    #[error(transparent)]
    Svg(#[from] SvgError),
}

/// Parse SVG `source` into the document an `Icon` takes. Anything outside the
/// supported subset is a typed [`SvgError`]; nothing is guessed. This is
/// [`parse_svg`] under the name an application looks for.
pub fn icon_document(source: &str) -> Result<Document, SvgError> {
    parse_svg(source)
}

/// Read the SVG file at `path` and parse it like [`icon_document`].
pub fn read_icon_document(path: impl AsRef<Path>) -> Result<Document, IconFileError> {
    let source = std::fs::read_to_string(path)?;
    Ok(icon_document(&source)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M20 6 9 17l-5-5"/></svg>"#;

    #[test]
    fn the_helper_parses_like_parse_svg_and_rejects_like_it() {
        assert_eq!(icon_document(CHECK).unwrap(), parse_svg(CHECK).unwrap());
        assert!(matches!(
            icon_document(r#"<svg xmlns="http://www.w3.org/2000/svg"><script/></svg>"#),
            Err(SvgError::UnsupportedElement(name)) if name == "script"
        ));
        assert!(matches!(icon_document("not xml"), Err(SvgError::Xml(_))));
    }

    #[test]
    fn a_file_is_read_then_parsed() {
        let dir = std::env::temp_dir().join(format!("mikui-svg-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("check.svg");
        std::fs::write(&good, CHECK).unwrap();
        assert_eq!(
            read_icon_document(&good).unwrap(),
            parse_svg(CHECK).unwrap()
        );
        let bad = dir.join("bad.svg");
        std::fs::write(&bad, "not xml").unwrap();
        assert!(matches!(
            read_icon_document(&bad),
            Err(IconFileError::Svg(SvgError::Xml(_)))
        ));
        assert!(matches!(
            read_icon_document(dir.join("missing.svg")),
            Err(IconFileError::Io(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
