//! Responsive navigation state. Hosts supply the breakpoint, layout and focus.

/// Physical edge, independent of text direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarSide {
    #[default]
    Left,
    Right,
}

/// The presentation selected by the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarMode {
    #[default]
    Desktop,
    Mobile,
}

/// Desktop expansion and mobile modal visibility are remembered independently.
pub struct Sidebar {
    side: SidebarSide,
    mode: SidebarMode,
    desktop_open: bool,
    mobile_open: bool,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            side: SidebarSide::Left,
            mode: SidebarMode::Desktop,
            desktop_open: true,
            mobile_open: false,
        }
    }
}

impl Sidebar {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn side(mut self, side: SidebarSide) -> Self {
        self.side = side;
        self
    }

    /// Configure initial desktop expansion. Mobile starts closed.
    pub fn default_open(mut self, open: bool) -> Self {
        self.desktop_open = open;
        self
    }

    pub fn panel_side(&self) -> SidebarSide {
        self.side
    }

    pub fn mode(&self) -> SidebarMode {
        self.mode
    }

    /// Select a presentation without changing either remembered value.
    pub fn set_mode(&mut self, mode: SidebarMode) -> bool {
        std::mem::replace(&mut self.mode, mode) != mode
    }

    pub fn is_open(&self) -> bool {
        match self.mode {
            SidebarMode::Desktop => self.desktop_open,
            SidebarMode::Mobile => self.mobile_open,
        }
    }

    /// Update the current presentation, reporting whether its state changed.
    pub fn set_open(&mut self, open: bool) -> bool {
        let current = match self.mode {
            SidebarMode::Desktop => &mut self.desktop_open,
            SidebarMode::Mobile => &mut self.mobile_open,
        };
        std::mem::replace(current, open) != open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_defaults_and_repeated_updates() {
        let mut sidebar = Sidebar::new();
        assert_eq!(sidebar.panel_side(), SidebarSide::Left);
        assert_eq!(sidebar.mode(), SidebarMode::Desktop);
        assert!(sidebar.is_open());
        assert!(!sidebar.set_open(true));
        assert!(sidebar.set_open(false));
        assert!(!sidebar.set_open(false));
        assert!(!sidebar.set_mode(SidebarMode::Desktop));
    }

    #[test]
    fn breakpoint_and_dismissal_preserve_independent_state() {
        let mut sidebar = Sidebar::new().side(SidebarSide::Right).default_open(false);
        assert_eq!(sidebar.panel_side(), SidebarSide::Right);
        assert!(!sidebar.is_open());
        assert!(sidebar.set_mode(SidebarMode::Mobile));
        assert!(!sidebar.is_open());
        assert!(sidebar.set_open(true));
        assert!(sidebar.set_mode(SidebarMode::Desktop));
        assert!(!sidebar.is_open());
        assert!(sidebar.set_open(true));
        assert!(sidebar.set_mode(SidebarMode::Mobile));
        assert!(sidebar.is_open());
        assert!(sidebar.set_open(false));
        assert!(sidebar.set_mode(SidebarMode::Desktop));
        assert!(sidebar.is_open());
        assert!(sidebar.set_mode(SidebarMode::Mobile));
        assert!(!sidebar.is_open());
    }
}
