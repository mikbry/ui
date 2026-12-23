//! Transcript card, controls and scrolling content.
use crate::{
    dropdown_menu::{menu, MenuRecipe, MenuWidth},
    element::{Paint, Surface},
};

pub const COLUMN: &str = "flex flex-col w-full min-w-0";
pub const HEADER: &str = "flex flex-row w-full items-start gap-2 shrink-0";
pub const LABELS: &str = "flex flex-col flex-1 gap-1 min-w-0";
pub const TITLE: &str = "text-base font-medium";
pub const DESCRIPTION: &str = "text-sm text-muted-foreground";
pub const VIEWPORT: &str = "flex flex-col w-full flex-1 min-w-0";
pub const ITEM: &str = "flex flex-col w-full min-w-0 shrink-0";
pub const FOOTER: &str = "text-sm text-muted-foreground text-center";
pub const HINT: &str = "text-xs text-muted-foreground text-center";
pub fn outline_surface(current: bool) -> Surface {
    Surface {
        fill: if current {
            Paint::Muted
        } else {
            Paint::ForegroundTint(0.)
        },
        radius: 12.,
        stroke: None,
    }
}
pub const WIDTH: u32 = 384;
pub const HEIGHT: u32 = 560;
pub const PADDING: u32 = 20;
pub const HINT_GAP: u32 = 16;
pub const RULE_HEIGHT: u32 = 1;
pub const CARD: Surface = Surface {
    fill: Paint::Background,
    radius: 24.,
    stroke: Some((Paint::ForegroundTint(0.08), 1.)),
};
pub const RULE: Surface = Surface {
    fill: Paint::Border,
    radius: 0.,
    stroke: None,
};
pub fn gap(compact: bool) -> u32 {
    if compact {
        16
    } else {
        32
    }
}
pub fn command_menu() -> MenuRecipe {
    let mut recipe = menu();
    recipe.widths[MenuWidth::ExtraLarge as usize] = 256;
    recipe
}

pub const TAB_LIST: &str = "flex flex-row w-full items-center";
pub const TAB: &str = "flex flex-col items-center justify-center min-w-0";
pub const TAB_TEXT: &str = "text-sm font-medium text-center";
pub const TAB_HEIGHT: u32 = 32;
pub const TAB_INSET: u32 = 3;
pub const TRACK: Surface = Surface {
    fill: Paint::Muted,
    radius: 16.,
    stroke: None,
};
pub fn tab(selected: bool) -> Surface {
    Surface {
        fill: if selected {
            Paint::Background
        } else {
            Paint::ForegroundTint(0.)
        },
        radius: 16.,
        stroke: None,
    }
}
/// An unselected tab is `text-foreground/60 dark:text-muted-foreground`, and
/// every tab is `hover:text-foreground`.
pub fn tab_text(selected: bool) -> (Foreground, HoverForeground) {
    let rest = if selected {
        Paint::Foreground
    } else {
        Paint::Themed {
            light: Color::Tint(Token::Foreground, 0.6),
            dark: Color::Token(Token::MutedForeground),
        }
    };
    (Foreground(rest), HoverForeground(Paint::Foreground))
}
pub const HISTORY_FOOTER: &str = "flex flex-col w-full items-center gap-2 shrink-0";
pub const NOTICE: &str = "flex flex-col items-center w-full";
pub const NOTICE_TITLE: &str = "text-sm font-medium";
pub const NOTICE_DESCRIPTION: &str = "text-xs text-muted-foreground";
pub const NOTICE_PADDING: u32 = 12;
pub const NOTICE_SURFACE: Surface = Surface {
    fill: Paint::Background,
    radius: 16.,
    stroke: Some((Paint::Border, 1.)),
};
pub const NOTICE_BOTTOM_INSET: u32 = 2 * HINT_GAP + 28;
pub const HISTORY_CONTROLS_HEIGHT: u32 = 56;

/// Place the floating control one spacing unit above the content edge.
pub fn button_offset(footer_content_height: Option<u32>) -> f32 {
    let bottom = footer_content_height.map_or(PADDING, |height| 2 * PADDING + RULE_HEIGHT + height);
    floating_button_offset(bottom)
}

/// The composer sits flush against the viewport without a divider or top inset.
pub fn chat_button_offset() -> f32 {
    floating_button_offset(PADDING + CHAT_HEIGHT)
}

fn floating_button_offset(bottom: u32) -> f32 {
    -((HINT_GAP + bottom) as f32) / 28.
}
pub const STATUS_HEIGHT: u32 = 20;

pub const TURN_CONTROL_HEIGHT: u32 = 32;
pub const TURN_FOOTER: &str = "flex flex-row w-full items-center shrink-0";
pub const ROLE_GROUP: &str = "flex flex-row items-center";
pub const ROLE_BUTTON: &str = "flex flex-col items-center justify-center px-3";
pub const ROLE_LABEL: &str = "text-sm font-medium";
pub const EMPTY_ICON_SIZE: u32 = 20;
pub fn empty_state() -> crate::empty::EmptyRecipe {
    let mut recipe = crate::empty::empty();
    recipe.root = "flex flex-1 flex-col items-center justify-center gap-4 min-w-0 p-12 text-center";
    recipe.icon = "flex items-center justify-center shrink-0 mb-2 w-10 h-10 text-foreground";
    recipe.icon_surface.radius = 14.;
    recipe.title = "text-lg font-medium tracking-tight text-center text-foreground";
    recipe
}
/// Both toggles are `hover:bg-muted`.
pub const ROLE_HOVER: HoverFill = HoverFill(Paint::Muted);
pub fn role_surface(selected: bool) -> Surface {
    Surface {
        fill: if selected {
            Paint::Muted
        } else {
            Paint::ForegroundTint(0.)
        },
        radius: 12.,
        stroke: None,
    }
}

/// Queued prompt with a block-end action row.
pub const CHAT_HEIGHT: u32 = 102;
pub const CHAT_PADDING: u32 = 9;
pub const CHAT_INLINE_PADDING: u32 = 11;
pub const CHAT_GAP: u32 = 12;
pub const CHAT_PROMPT_HEIGHT: u32 = 40;
pub const CHAT_PROMPT: &str = "text-sm min-w-0 w-full";
pub const CHAT_ACTIONS: &str = "flex flex-row w-full items-center gap-2 shrink-0";
pub const CHAT_SURFACE: Surface = Surface {
    fill: Paint::InputTint(0.5),
    radius: 18.,
    stroke: None,
};
pub fn prompt_ink(busy: bool, exhausted: bool) -> crate::element::Foreground {
    use crate::element::Foreground;
    Foreground(match (busy, exhausted) {
        (_, true) => Paint::MutedForeground,
        (true, _) => Paint::ForegroundTint(0.6),
        _ => Paint::Foreground,
    })
}

pub fn prompt_lines() -> crate::element::LineClamp {
    crate::element::LineClamp(std::num::NonZeroU16::new(2).unwrap())
}

pub const FRAME_MS: u32 = 16;

#[derive(Clone, Copy)]
enum Curve {
    Cubic([f32; 4]),
    Spring {
        stiffness: f32,
        damping: f32,
        mass: f32,
    },
}

/// An entry effect changes only the painted message. The scroll anchor
/// continues to use the row's final, untransformed layout.
#[derive(Clone, Copy)]
pub struct Entry {
    pub duration_ms: u32,
    start: crate::element::PaintMotion,
    curve: Curve,
}

use crate::element::PaintMotion;
use crate::element::{Foreground, HoverFill, HoverForeground};
use crate::recipe::{Color, Token};
const EASE_OUT: Curve = Curve::Cubic([0., 0., 0.58, 1.]);
const SLIDE: Curve = Curve::Cubic([0.16, 1., 0.3, 1.]);

pub fn fade() -> Entry {
    Entry {
        duration_ms: 220,
        start: PaintMotion {
            opacity: 0.,
            ..Default::default()
        },
        curve: EASE_OUT,
    }
}
pub fn slide_up() -> Entry {
    Entry {
        duration_ms: 260,
        start: PaintMotion {
            y: 10.,
            ..fade().start
        },
        curve: SLIDE,
    }
}
pub fn slide_side() -> Entry {
    Entry {
        duration_ms: 280,
        start: PaintMotion {
            x: 18.,
            ..fade().start
        },
        curve: SLIDE,
    }
}
pub fn pop() -> Entry {
    Entry {
        duration_ms: 360,
        start: PaintMotion {
            y: 6.,
            scale: 0.94,
            origin: [1.; 2],
            ..fade().start
        },
        curve: Curve::Spring {
            stiffness: 500.,
            damping: 34.,
            mass: 0.7,
        },
    }
}
pub fn spring_bounce() -> Entry {
    Entry {
        duration_ms: 420,
        start: PaintMotion {
            y: 12.,
            scale: 0.96,
            ..fade().start
        },
        curve: Curve::Spring {
            stiffness: 520.,
            damping: 30.,
            mass: 0.7,
        },
    }
}
pub fn blur_fade() -> Entry {
    Entry {
        duration_ms: 280,
        start: PaintMotion {
            y: 6.,
            blur: 4.,
            ..fade().start
        },
        ..fade()
    }
}
pub fn scale_fade() -> Entry {
    Entry {
        duration_ms: 240,
        start: PaintMotion {
            scale: 0.98,
            ..fade().start
        },
        ..fade()
    }
}

impl Entry {
    pub fn sample(self, ms: u32) -> PaintMotion {
        if ms == 0 {
            return self.start;
        }
        if ms >= self.duration_ms {
            return PaintMotion::default();
        }
        let remaining = match self.curve {
            Curve::Cubic([x1, y1, x2, y2]) => {
                let t = ms as f32 / self.duration_ms as f32;
                let axis =
                    |u: f32, a: f32, b: f32| 3. * u * (1. - u) * ((1. - u) * a + u * b) + u * u * u;
                let (mut lo, mut hi) = (0., 1.);
                for _ in 0..15 {
                    let mid = (lo + hi) * 0.5;
                    if axis(mid, x1, x2) < t {
                        lo = mid
                    } else {
                        hi = mid
                    }
                }
                1. - axis((lo + hi) * 0.5, y1, y2)
            }
            Curve::Spring {
                stiffness,
                damping,
                mass,
            } => {
                let seconds = ms as f32 / 1000.;
                let decay = damping / (2. * mass);
                let freq = (stiffness / mass - decay * decay).sqrt();
                let (sin, cos) = (seconds * freq).sin_cos();
                (-decay * seconds).exp() * (cos + decay / freq * sin)
            }
        };
        let start = self.start;
        PaintMotion {
            x: start.x * remaining,
            y: start.y * remaining,
            scale: 1. + (start.scale - 1.) * remaining,
            opacity: (1. - remaining).clamp(0., 1.),
            blur: (start.blur * remaining).max(0.),
            origin: start.origin,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn entry_curves_have_stable_endpoints_and_visible_intermediate_frames() {
        for entry in [
            fade(),
            slide_up(),
            slide_side(),
            pop(),
            spring_bounce(),
            blur_fade(),
            scale_fade(),
        ] {
            assert_eq!(entry.sample(0).opacity, 0.);
            let intermediate = entry.sample(32);
            assert!(intermediate.opacity > 0. && intermediate.opacity < 1.);
            assert_eq!(entry.sample(entry.duration_ms), PaintMotion::default());
        }
        assert!(spring_bounce().sample(180).scale > 1.);
    }
}
