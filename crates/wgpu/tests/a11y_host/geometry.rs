//! Main-thread-only screen conversion for the bounded owned-element fixture.
//! No naked geometry token authorizes requests: owner/session/publication fences
//! remain in proof.rs. The caller must retire a frame when this stamp changes.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stamp {
    view: usize,
    window: usize,
    bounds: Rect,
    screen_bounds: Rect,
    screen_unit: Rect,
    flipped: bool,
    backing_scale: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Detached,
    HiddenView,
    UnsupportedViewTransform,
    InvalidScale,
    StaleFrame,
}
impl Stamp {
    #[cfg(feature = "offscreen")]
    pub(super) fn backing_size(self) -> (u32, u32) {
        (
            (self.screen_bounds.size.width * self.backing_scale).round() as u32,
            (self.screen_bounds.size.height * self.backing_scale).round() as u32,
        )
    }
    pub(super) fn read(host: &Host<'_>) -> Result<Self, Error> {
        unsafe {
            if send0::<Id>(host.view.0, c"window") != host.window.0 {
                return Err(Error::Detached);
            }
            if send0::<Bool>(host.view.0, c"isHiddenOrHasHiddenAncestor") != boolean(false) {
                return Err(Error::HiddenView);
            }
            let mut view = host.view.0;
            while !view.is_null() {
                if send0::<f64>(view, c"frameRotation") != 0.0
                    || send0::<f64>(view, c"boundsRotation") != 0.0
                {
                    return Err(Error::UnsupportedViewTransform);
                }
                view = send0(view, c"superview");
            }
            let bounds = rect0(host.view.0, c"bounds");
            let stamp = Self {
                view: host.view.0 as usize,
                window: host.window.0 as usize,
                bounds,
                screen_bounds: screen_rect(host.window.0, view_rect(host.view.0, bounds)),
                screen_unit: screen_rect(
                    host.window.0,
                    view_rect(
                        host.view.0,
                        Rect {
                            origin: bounds.origin,
                            size: Size {
                                width: 1.0,
                                height: 1.0,
                            },
                        },
                    ),
                ),
                flipped: send0::<Bool>(host.view.0, c"isFlipped") != boolean(false),
                backing_scale: send0(host.window.0, c"backingScaleFactor"),
            };
            if !positive(stamp.bounds)
                || !positive(stamp.screen_bounds)
                || !positive(stamp.screen_unit)
                || !stamp.backing_scale.is_finite()
                || stamp.backing_scale <= 0.0
            {
                return Err(Error::InvalidScale);
            }
            Ok(stamp)
        }
    }
    pub(super) fn validate(self, host: &Host<'_>) -> Result<(), Error> {
        if Self::read(host)? == self {
            Ok(())
        } else {
            Err(Error::StaleFrame)
        }
    }
    pub(super) fn screen(
        self,
        host: &Host<'_>,
        rect: UiRect,
        viewport: UiSize,
        ui_scale: f64,
    ) -> Result<Rect, Error> {
        self.validate(host)?;
        // ui_scale = scene logical units per view coordinate unit. It is
        // independent of NSWindow.backingScaleFactor. AX screen rects are points.
        if ![
            viewport.width,
            viewport.height,
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ]
        .iter()
        .all(|v| v.is_finite())
            || viewport.width <= 0.0
            || viewport.height <= 0.0
            || rect.size.width <= 0.0
            || rect.size.height <= 0.0
            || !ui_scale.is_finite()
            || ui_scale <= 0.0
            || (f64::from(viewport.width) / ui_scale - self.bounds.size.width).abs() > 0.001
            || (f64::from(viewport.height) / ui_scale - self.bounds.size.height).abs() > 0.001
        {
            return Err(Error::InvalidScale);
        }
        let local = Rect {
            origin: Point {
                x: self.bounds.origin.x + f64::from(rect.origin.x) / ui_scale,
                y: self.bounds.origin.y
                    + if self.flipped {
                        f64::from(rect.origin.y) / ui_scale
                    } else {
                        self.bounds.size.height - f64::from(rect.height_end()) / ui_scale
                    },
            },
            size: Size {
                width: f64::from(rect.size.width) / ui_scale,
                height: f64::from(rect.size.height) / ui_scale,
            },
        };
        unsafe { Ok(screen_rect(host.window.0, view_rect(host.view.0, local))) }
    }
}
fn positive(rect: Rect) -> bool {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
    .iter()
    .all(|v| v.is_finite())
        && rect.size.width > 0.0
        && rect.size.height > 0.0
}
