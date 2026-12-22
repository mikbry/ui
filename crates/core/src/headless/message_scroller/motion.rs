//! The selected preset is captured on send. Editing the picker never
//! restarts an older message or changes a reply that is already in flight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Fade,
    SlideUp,
    SlideSide,
    Pop,
    SpringBounce,
    BlurFade,
    ScaleFade,
}

impl Preset {
    pub const OPTIONS: [(Self, &'static str, &'static str); 7] = [
        (Self::Fade, "fade", "Fade"),
        (Self::SlideUp, "slide-up", "Slide Up"),
        (Self::SlideSide, "slide-side", "Slide Side"),
        (Self::Pop, "pop", "Pop"),
        (Self::SpringBounce, "spring-bounce", "Spring Bounce"),
        (Self::BlurFade, "blur-fade", "Blur Fade"),
        (Self::ScaleFade, "scale-fade", "Scale Fade"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entrance {
    pub preset: Preset,
    pub elapsed_ms: u32,
}

impl Entrance {
    pub fn start(preset: Preset) -> Self {
        Self {
            preset,
            elapsed_ms: 0,
        }
    }
    pub fn advance(&mut self, elapsed_ms: u32, duration_ms: u32) -> bool {
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms).min(duration_ms);
        self.elapsed_ms < duration_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_late_frame_finishes_the_original_entrance() {
        let mut entrance = Entrance::start(Preset::SlideSide);
        assert!(entrance.advance(12, 100));
        assert!(!entrance.advance(u32::MAX, 100));
        assert_eq!(entrance.elapsed_ms, 100);
        assert_eq!(entrance.preset, Preset::SlideSide);
    }
}
