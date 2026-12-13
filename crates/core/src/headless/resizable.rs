//! Shared sizing for two panels separated by one movable divider.

use crate::layout::Layout;

/// The axis along which the panels are laid out and resized.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizableOrientation {
    #[default]
    Horizontal,
    Vertical,
}

/// Inclusive bounds as percentages of the space available to the two panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelLimits {
    pub min: f64,
    pub max: f64,
}

impl Default for PanelLimits {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 100.0,
        }
    }
}

impl PanelLimits {
    fn is_valid(self) -> bool {
        (0.0..=100.0).contains(&self.min) && (self.min..=100.0).contains(&self.max)
    }
}

/// A split whose supplied constraints cannot describe a valid layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizableError {
    InvalidPanelBounds,
    IncompatiblePanelBounds,
}

impl std::fmt::Display for ResizableError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPanelBounds => "panel bounds must satisfy 0 <= min <= max <= 100",
            Self::IncompatiblePanelBounds => "panel bounds must allow sizes that total 100%",
        })
    }
}

impl std::error::Error for ResizableError {}

/// Two complementary panel sizes, with a fixed orientation and constraints.
///
/// The divider has its own extent in the projection. The model describes
/// only the remaining space and always derives the second share from the first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resizable {
    orientation: ResizableOrientation,
    limits: PanelLimits,
    primary: f64,
}

impl Resizable {
    /// Clamp an initial primary percentage to the bounds implied by both
    /// panels. Non-finite initial values request an even split.
    pub fn new(
        orientation: ResizableOrientation,
        initial_primary: f64,
        primary: PanelLimits,
        secondary: PanelLimits,
    ) -> Result<Self, ResizableError> {
        if !primary.is_valid() || !secondary.is_valid() {
            return Err(ResizableError::InvalidPanelBounds);
        }
        if primary.min + secondary.min > 100.0 || primary.max + secondary.max < 100.0 {
            return Err(ResizableError::IncompatiblePanelBounds);
        }
        // Clamp the complements to the primary range to absorb roundoff
        // when two decimal endpoints add up to exactly 100.
        let min = (100.0 - secondary.max).clamp(primary.min, primary.max);
        let max = (100.0 - secondary.min).clamp(primary.min, primary.max);

        let mut split = Self {
            orientation,
            limits: PanelLimits { min, max },
            primary: 50.0_f64.clamp(min, max),
        };
        split.set_primary(initial_primary);
        Ok(split)
    }

    pub fn orientation(&self) -> ResizableOrientation {
        self.orientation
    }

    pub fn layout(&self) -> Layout {
        match self.orientation {
            ResizableOrientation::Horizontal => Layout::row(),
            ResizableOrientation::Vertical => Layout::column(),
        }
    }

    /// The effective primary range after accounting for the secondary panel.
    pub fn limits(&self) -> PanelLimits {
        self.limits
    }

    pub fn sizes(&self) -> [f64; 2] {
        [self.primary, 100.0 - self.primary]
    }

    /// Set the primary percentage. Non-finite requests leave it unchanged.
    /// Returns true if the split changed.
    pub fn set_primary(&mut self, percent: f64) -> bool {
        if !percent.is_finite() {
            return false;
        }
        let next = percent.clamp(self.limits.min, self.limits.max);
        let changed = self.primary != next;
        self.primary = next;
        changed
    }

    /// Handle an axis-aligned Arrow key or Home/End. Arrow steps are five
    /// percentage points. For a reversed horizontal axis, exchange Left and
    /// Right before calling. Returns true if the key was consumed.
    pub fn resize_key(&mut self, key: &str) -> bool {
        const STEP: f64 = 5.0;
        let next = match (self.orientation, key) {
            (ResizableOrientation::Horizontal, "ArrowLeft")
            | (ResizableOrientation::Vertical, "ArrowUp") => self.primary - STEP,
            (ResizableOrientation::Horizontal, "ArrowRight")
            | (ResizableOrientation::Vertical, "ArrowDown") => self.primary + STEP,
            (_, "Home") => self.limits.min,
            (_, "End") => self.limits.max,
            _ => return false,
        };
        self.set_primary(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::FlexDirection;

    fn limits(min: f64, max: f64) -> PanelLimits {
        PanelLimits { min, max }
    }

    #[test]
    fn both_panels_constrain_initial_and_subsequent_sizes() {
        let mut split = Resizable::new(
            ResizableOrientation::Horizontal,
            250.0,
            limits(10.0, 90.0),
            limits(25.0, 65.0),
        )
        .unwrap();
        assert_eq!(split.limits(), limits(35.0, 75.0));
        assert_eq!(split.sizes(), [75.0, 25.0]);
        assert!(split.set_primary(-10.0));
        assert_eq!(split.sizes(), [35.0, 65.0]);
        assert!(!split.set_primary(0.0));
        assert!(split.set_primary(40.25));
        assert_eq!(split.sizes(), [40.25, 59.75]);
        assert_eq!(split.layout().direction, FlexDirection::Row);
    }

    #[test]
    fn invalid_numbers_and_impossible_pairs_are_handled() {
        let any = PanelLimits::default();
        for bad in [
            limits(f64::NAN, 100.0),
            limits(0.0, f64::INFINITY),
            limits(-1.0, 100.0),
            limits(0.0, 101.0),
            limits(60.0, 40.0),
        ] {
            assert_eq!(
                Resizable::new(ResizableOrientation::Horizontal, 50.0, any, bad),
                Err(ResizableError::InvalidPanelBounds)
            );
        }
        for bad in [limits(60.0, 100.0), limits(0.0, 40.0)] {
            assert_eq!(
                Resizable::new(ResizableOrientation::Horizontal, 50.0, bad, bad),
                Err(ResizableError::IncompatiblePanelBounds)
            );
        }
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut split = Resizable::new(
                ResizableOrientation::Horizontal,
                invalid,
                limits(60.0, 90.0),
                any,
            )
            .unwrap();
            assert_eq!(split.sizes(), [60.0, 40.0]);
            assert!(!split.set_primary(invalid));
            assert_eq!(split.sizes(), [60.0, 40.0]);
        }
    }

    #[test]
    fn keyboard_uses_the_layout_axis_and_reaches_exact_bounds() {
        let any = PanelLimits::default();
        let mut split = Resizable::new(
            ResizableOrientation::Vertical,
            71.0,
            limits(30.0, 73.0),
            any,
        )
        .unwrap();
        assert_eq!(split.layout().direction, FlexDirection::Column);
        assert!(!split.resize_key("ArrowRight"));
        assert!(!split.resize_key("Tab"));
        assert!(split.resize_key("ArrowDown"));
        assert_eq!(split.sizes(), [73.0, 27.0]);
        assert!(split.resize_key("ArrowUp"));
        assert_eq!(split.sizes(), [68.0, 32.0]);
        assert!(split.resize_key("Home"));
        assert_eq!(split.sizes(), [30.0, 70.0]);
        assert!(split.resize_key("End"));
        assert_eq!(split.sizes(), [73.0, 27.0]);

        let mut horizontal =
            Resizable::new(ResizableOrientation::Horizontal, 50.0, any, any).unwrap();
        assert!(!horizontal.resize_key("ArrowDown"));
        assert!(horizontal.resize_key("ArrowRight"));
        assert_eq!(horizontal.sizes(), [55.0, 45.0]);
        assert!(horizontal.resize_key("ArrowLeft"));
        assert_eq!(horizontal.sizes(), [50.0, 50.0]);
    }

    #[test]
    fn a_single_feasible_split_and_zero_size_are_valid() {
        let mut split = Resizable::new(
            ResizableOrientation::Horizontal,
            25.0,
            PanelLimits::default(),
            limits(100.0, 100.0),
        )
        .unwrap();
        assert_eq!(split.limits(), limits(0.0, 0.0));
        assert!(split.resize_key("ArrowRight"));
        assert_eq!(split.sizes(), [0.0, 100.0]);

        let fractional = Resizable::new(
            ResizableOrientation::Horizontal,
            0.0,
            limits(33.3, 33.3),
            limits(66.7, 66.7),
        )
        .unwrap();
        assert_eq!(fractional.sizes(), [33.3, 66.7]);
    }
}
