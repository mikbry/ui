//! Values of modal panels on hosts that lay them out themselves.

use crate::element::Elevation;
use crate::ShadowLayer;

const NO_SHADOW: ShadowLayer = ShadowLayer {
    offset_x: 0.0,
    offset_y: 0.0,
    blur: 0.0,
    spread: 0.0,
    color: [0.0; 4],
};

/// What modal panels share.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalPanel {
    /// `rounded-xl`.
    pub radius: f32,
    /// A ring outside the panel, in the foreground colour.
    pub ring: Elevation,
    pub padding: f32,
    pub narrow_width: f32,
    pub wide_width: f32,
    /// The viewport width from which a panel takes its wide layout.
    pub wide_from: f32,
}

pub const PANEL: ModalPanel = ModalPanel {
    radius: 14.0,
    ring: Elevation {
        ring_width: 1.0,
        ring_alpha: 0.1,
        shadows: [NO_SHADOW; 2],
    },
    padding: 16.0,
    narrow_width: 320.0,
    wide_width: 384.0,
    wide_from: 640.0,
};

/// What a modal painter draws: the panel, and the band under its footer.
/// Core puts it on the panel of every modal that has one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalFrame {
    pub panel: ModalPanel,
    /// The footer's top border.
    pub footer_border: f32,
    /// The footer's fill: the muted colour at this opacity.
    pub footer_fill_alpha: f32,
}

pub const FRAME: ModalFrame = ModalFrame {
    panel: PANEL,
    footer_border: 1.0,
    footer_fill_alpha: 0.5,
};

/// Dialog's own spacing, widths and close button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogRecipe {
    pub frame: ModalFrame,
    /// Between the title and the description.
    pub title_gap: f32,
    /// Between the header, the body and the footer.
    pub gap: f32,
    pub button_gap: f32,
    /// The close button's box, and its distance from the top and end sides.
    pub close_size: f32,
    pub close_inset: f32,
    /// Maximum widths from `frame.panel.wide_from`. A narrower viewport has
    /// no maximum: the panel keeps `frame.panel.padding` on each side of it.
    pub small_width: f32,
    pub default_width: f32,
    pub medium_width: f32,
}

pub const DIALOG: DialogRecipe = DialogRecipe {
    frame: FRAME,
    title_gap: 8.0,
    gap: 16.0,
    button_gap: 8.0,
    close_size: 28.0,
    close_inset: 8.0,
    small_width: PANEL.narrow_width,
    default_width: PANEL.wide_width,
    medium_width: 448.0,
};

/// Alert Dialog's own header and footer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertDialogRecipe {
    pub panel: ModalPanel,
    /// Between the title and the description.
    pub title_gap: f32,
    pub media_size: f32,
    pub media_radius: f32,
    /// A media icon without a size of its own.
    pub icon_size: f32,
    /// Below a centred media box.
    pub media_gap: f32,
    /// Beside a media box at the start side.
    pub media_column_gap: f32,
    /// Between the header and the footer.
    pub footer_gap: f32,
    /// The footer's top border.
    pub footer_border: f32,
    /// The footer's fill: the muted colour at this opacity.
    pub footer_fill_alpha: f32,
    pub button_gap: f32,
}

pub const ALERT_DIALOG: AlertDialogRecipe = AlertDialogRecipe {
    panel: PANEL,
    title_gap: 6.0,
    media_size: 40.0,
    media_radius: 8.0,
    icon_size: 24.0,
    media_gap: 14.0,
    media_column_gap: 16.0,
    footer_gap: 16.0,
    footer_border: FRAME.footer_border,
    footer_fill_alpha: FRAME.footer_fill_alpha,
    button_gap: 8.0,
};

/// Which side a header's text is aligned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderAlign {
    Center,
    /// Left, or right in right-to-left.
    Start,
}

impl AlertDialogRecipe {
    /// A `small` panel keeps the narrow width and a centred header.
    pub fn wide(self, small: bool, viewport_width: f32) -> bool {
        !small && viewport_width >= self.panel.wide_from
    }

    pub fn header_align(self, small: bool, viewport_width: f32) -> HeaderAlign {
        if self.wide(small, viewport_width) {
            HeaderAlign::Start
        } else {
            HeaderAlign::Center
        }
    }
}
