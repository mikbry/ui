//! Questionnaire parts, spacing and transition in logical pixels.
use crate::element::{Foreground, Paint, PaintMotion, PanelRecipe, Paragraph, Scrim, Surface};
use std::time::Duration;

pub const MAX_WIDTH: u32 = 448;
pub const FORM: &str = "w-full flex flex-col gap-4";
pub const GROUP: &str = "w-full flex flex-col gap-2";
pub const STACK: &str = "w-full flex flex-col";
pub const HEADER: &str = "w-full flex items-start gap-1";
pub const CAPTION: &str = "flex flex-col flex-1";
pub const CARD_HEADER: &str = "flex flex-col flex-1 gap-1";
pub const CARD_BODY: &str = "w-full flex flex-col gap-4 px-4";
pub const CARD: &str = "w-full flex flex-col gap-4 pt-4";
pub const STATUS: &str = "w-full flex justify-end";
pub const PROGRESS: &str = "text-xs font-medium text-muted-foreground";
pub const TITLE: &str = "text-base font-medium";
pub const DESCRIPTION: &str = "text-sm text-muted-foreground";
pub const LABEL: &str = "text-sm";
pub const SHORTCUT: &str = "text-xs font-medium text-muted-foreground";
pub const ERROR: &str = "text-sm text-destructive";
pub const OPTION: &str = "w-full shrink-0 flex items-start";
pub const OPTION_GAP: u32 = 10;
/// The page's 10px and 12px inside its 1px border; the stroke here takes no space.
pub const OPTION_PADDING: u32 = 11;
pub const OPTION_PADDING_INLINE: u32 = 13;
pub const OPTION_MIN_HEIGHT: u32 = 44;
pub const INDICATOR: &str = "flex items-center justify-center w-4 h-4 shrink-0";
pub const MARK: &str = "w-2 h-2 shrink-0";
pub const KEY: &str = "w-5 h-5 flex items-center justify-center shrink-0";
pub const CHECK_SIZE: u32 = 14;
pub const CHECK_INK: Foreground = Foreground(Paint::PrimaryForeground);
pub const EDITOR: &str = "w-full";
pub const ACTIONS: &str = "w-full flex gap-2 items-center";
pub const FOOTER: &str = "w-full flex flex-col gap-2 p-4 border-t";
pub const SPACER: &str = "flex-1";
pub const INLINE: &str = "flex gap-2 items-center";
pub const STEP: &str = "flex-1";
pub const STEPS: &str = "w-full flex";
pub const STEP_GAP: u32 = 6;
pub const STEP_HEIGHT: u32 = 6;
pub const DIALOG_ROOT: &str = "flex flex-col items-center";
pub const DIALOG: &str = "hidden flex flex-col p-4 gap-4";
pub const DIALOG_VIEWPORT: &str = "flex flex-col flex-1";
pub const PICKER_WIDTH: &str = "w-36";
pub const BREAKPOINT: f32 = 640.;
pub const HEADING: Paragraph = Paragraph {
    line_height_em: 1.375,
    balance: false,
};
pub const BODY: Paragraph = Paragraph {
    line_height_em: 20. / 14.,
    balance: false,
};
pub const META: Paragraph = Paragraph {
    line_height_em: 16. / 12.,
    balance: false,
};
pub const CARD_SURFACE: Surface = Surface {
    fill: Paint::Background,
    radius: 14.,
    stroke: Some((Paint::Border, 1.)),
};
pub const FOOTER_SURFACE: Surface = Surface {
    fill: Paint::MutedTint(0.5),
    radius: 0.,
    stroke: None,
};
pub const KEY_SURFACE: Surface = Surface {
    fill: Paint::ForegroundTint(0.),
    radius: 6.,
    stroke: Some((Paint::Border, 1.)),
};
pub const DOT: Surface = Surface {
    fill: Paint::PrimaryForeground,
    radius: 4.,
    stroke: None,
};
pub fn action_height(width: f32) -> u32 {
    if width < BREAKPOINT {
        44
    } else {
        32
    }
}
pub fn choice(checked: bool, invalid: bool) -> Surface {
    Surface {
        fill: if checked {
            Paint::Muted
        } else {
            Paint::InputTint(0.08)
        },
        radius: 10.,
        stroke: Some((
            if invalid {
                Paint::Destructive
            } else if checked {
                Paint::ForegroundTint(0.4)
            } else {
                Paint::Border
            },
            1.,
        )),
    }
}
pub fn indicator(multiple: bool, checked: bool) -> Surface {
    Surface {
        fill: if checked {
            Paint::Primary
        } else {
            Paint::InputTint(0.1)
        },
        radius: if multiple { 4. } else { 8. },
        stroke: (!checked).then_some((Paint::InputTint(1.), 1.)),
    }
}
pub fn step(filled: bool) -> Surface {
    Surface {
        fill: if filled { Paint::Primary } else { Paint::Muted },
        radius: 3.,
        stroke: None,
    }
}
pub fn dialog() -> PanelRecipe {
    PanelRecipe {
        height: 400.,
        center_width: 384.,
        center_margin: 16.,
        radius: 14.,
        scrim: Scrim::MODAL,
        ..crate::drawer::drawer().geometry
    }
}
pub const DURATION: Duration = Duration::from_millis(300);
pub const FRAME: Duration = Duration::from_millis(16);
pub fn motion(elapsed: Duration) -> PaintMotion {
    let fraction = (elapsed.as_secs_f32() / DURATION.as_secs_f32()).min(1.);
    let remaining = (1. - fraction).powi(3);
    PaintMotion {
        y: 8. * remaining,
        opacity: 1. - remaining,
        ..Default::default()
    }
}
