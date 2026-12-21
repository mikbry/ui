//! Shared carousel settings. Current position addresses the first visible slide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarouselState {
    pub label: String,
    pub selected: usize,
    pub visible: usize,
    pub wide_visible: usize,
    pub vertical: bool,
    pub gap: u16,
    pub inset: u16,
    pub compact_width: u16,
    pub autoplay_ms: Option<u32>,
    pub looping: bool,
    pub counter: bool,
    pub stopped: bool,
}

impl Default for CarouselState {
    fn default() -> Self {
        Self {
            label: "Carousel".into(),
            selected: 0,
            visible: 1,
            wide_visible: 1,
            vertical: false,
            gap: 16,
            inset: 4,
            compact_width: 192,
            autoplay_ms: None,
            looping: false,
            counter: false,
            stopped: false,
        }
    }
}

impl CarouselState {
    pub fn visible_count(&self, viewport: f32, count: usize) -> usize {
        let n = if viewport >= 1024.0 {
            self.wide_visible
        } else {
            self.visible
        };
        n.min(count).max(1)
    }

    pub fn first(&self, viewport: f32, count: usize) -> usize {
        self.selected
            .min(count.saturating_sub(self.visible_count(viewport, count)))
    }

    /// Space around the track includes the two icon buttons and their offsets.
    pub fn track_width(&self, viewport: f32, available: f32) -> f32 {
        if self.vertical {
            return available.clamp(0.0, 320.0);
        }
        let max = if viewport < 640.0 {
            f32::from(self.compact_width)
        } else if self.visible > 1 && viewport >= 768.0 {
            384.0
        } else {
            320.0
        };
        (available - 96.0).clamp(0.0, max)
    }
}
