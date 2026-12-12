//! A bounded, host-owned collection; no gameplay or device input lives here.
use std::num::NonZeroU32;

use mikui_core::headless::MenuList;
use mikui_core::input::{NavigationDelegate, NavigationIntent, Routed};
use mikui_runtime::WindowedRows;
use mikui_wgpu::components::{label, scroll_area};
use mikui_wgpu::{
    Color, CornerRadii, Point, Quad, Rect, Scene, ScrollState, Size, TextVariant, WgpuTheme,
};

pub const ENTRIES: [(&str, &str); 16] = [
    (
        "Basalt",
        "Dark volcanic stone.\nFine grains record a rapid cooling.",
    ),
    (
        "Granite",
        "Pale stone with visible crystals.\nIt cooled slowly beneath the surface.",
    ),
    (
        "Obsidian",
        "Volcanic glass with a smooth surface.\nIts broken edges catch the light.",
    ),
    (
        "Pumice",
        "A light stone filled with tiny pores.\nGas left these spaces as lava cooled.",
    ),
    (
        "Sandstone",
        "Layers of sand pressed into stone.\nLook for bands along the edges.",
    ),
    (
        "Limestone",
        "A pale stone formed from sediment.\nSmall fragments may remain visible.",
    ),
    (
        "Slate",
        "Thin sheets split along flat planes.\nThe surface has a quiet sheen.",
    ),
    (
        "Marble",
        "Crystals transformed by heat.\nVeins trace paths through the stone.",
    ),
    (
        "Quartz",
        "A clear or cloudy mineral.\nIts crystal faces meet at sharp edges.",
    ),
    (
        "Amethyst",
        "A purple variety of quartz.\nColor varies across each crystal.",
    ),
    (
        "Jasper",
        "Opaque stone with rich color bands.\nEach polished face has its own pattern.",
    ),
    (
        "Agate",
        "Curved bands inside a small stone.\nLayers grew around an open cavity.",
    ),
    (
        "Flint",
        "A hard stone with a waxy surface.\nFresh breaks form curved shapes.",
    ),
    (
        "Gneiss",
        "Light and dark mineral bands.\nPressure reshaped the original rock.",
    ),
    (
        "Schist",
        "A layered stone with bright flakes.\nTurn it to see the minerals sparkle.",
    ),
    (
        "Serpentine",
        "Green stone with winding patterns.\nIts surface can feel smooth and waxy.",
    ),
];

const ROW_HEIGHT: u32 = 40;
pub const FOCUS_FILL: Color = Color::rgba(0.4, 0.6, 0.9, 0.35);

pub struct FieldGuide {
    pub menu: MenuList,
    pub detail: bool,
    scroll: ScrollState,
    detail_menu: MenuList,
}

impl FieldGuide {
    pub fn new() -> Self {
        Self {
            menu: MenuList::builder()
                .items(ENTRIES.iter().map(|(name, _)| *name).chain(["Back"]))
                .build(),
            detail: false,
            scroll: ScrollState::default(),
            detail_menu: MenuList::builder().item("Back to field guide").build(),
        }
    }

    fn rows(&self) -> WindowedRows {
        WindowedRows {
            count: self.menu.items().len(),
            row_height: NonZeroU32::new(ROW_HEIGHT).unwrap(),
        }
    }

    pub fn list_rect(rect: Rect) -> Rect {
        Rect::new(
            rect.origin,
            Size::new(
                rect.size.width,
                ((rect.size.height - 64.0).max(0.0) / ROW_HEIGHT as f32).floor()
                    * ROW_HEIGHT as f32,
            ),
        )
    }

    /// Also used while painting, so a newly sized host never draws stale scroll geometry.
    pub fn scroll_for(&self, rect: Rect) -> ScrollState {
        let rows = self.rows();
        let mut scroll = self.scroll;
        scroll.set_extent(
            rows.content_height() as f32,
            Self::list_rect(rect).size.height,
        );
        if let Some(index) = self.menu.selected_index() {
            scroll.ensure_visible(rows.row_top(index) as f32, ROW_HEIGHT as f32);
        }
        scroll
    }

    pub fn sync_viewport(&mut self, rect: Rect) {
        self.scroll = self.scroll_for(rect);
    }

    pub fn focus_rect(&self, rect: Rect) -> Rect {
        if self.detail {
            return Rect::new(
                Point::new(rect.origin.x, rect.origin.y + 144.0),
                Size::new(rect.size.width, 36.0),
            );
        }
        Rect::new(
            Point::new(
                rect.origin.x,
                rect.origin.y + self.rows().row_top(self.menu.selected_index().unwrap()) as f32
                    - self.scroll_for(rect).offset(),
            ),
            Size::new((rect.size.width - 16.0).max(0.0), 36.0),
        )
    }

    pub fn render(&self, scene: &mut Scene, rect: Rect, theme: &WgpuTheme, active: bool) {
        let focus = self.focus_rect(rect);
        if self.detail {
            let (name, description) = ENTRIES[self.menu.selected_index().unwrap()];
            label(
                scene,
                Rect::new(rect.origin, Size::new(rect.size.width, 28.0)),
                name,
                theme.title_style(),
            );
            label(
                scene,
                Rect::new(
                    Point::new(rect.origin.x, rect.origin.y + 48.0),
                    Size::new(rect.size.width, 80.0),
                ),
                description,
                theme.body_style(),
            );
            if active {
                highlight(scene, focus);
            }
            label(
                scene,
                focus.inset(mikui_wgpu::Insets::all(8.0)),
                self.detail_menu.items()[0].label(),
                theme.body_style(),
            );
        } else {
            let viewport = Self::list_rect(rect);
            let scroll = self.scroll_for(rect);
            let rows = self.rows();
            // #690's shipped range/extent math, without introducing an AppTree
            // into this immediate-scene host. Durable selection stays in MenuList.
            let (range, offset) = rows.window(
                f64::from(scroll.offset()),
                f64::from(viewport.size.height),
                0.0,
                0.0,
            );
            scene.push_clip(viewport);
            if active {
                highlight(scene, focus);
            }
            for index in range {
                let row = Rect::new(
                    Point::new(
                        rect.origin.x + 12.0,
                        rect.origin.y + rows.row_top(index) as f32 - offset as f32 + 8.0,
                    ),
                    Size::new((rect.size.width - 40.0).max(0.0), 24.0),
                );
                label(
                    scene,
                    row,
                    self.menu.items()[index].label(),
                    theme.body_style(),
                );
            }
            scene.pop_clip();
            scroll_area(scene, viewport, 8.0, 0.0, &scroll, &theme.scrollbar());
            let selected = self.menu.selected_index().unwrap();
            let position = if selected < ENTRIES.len() {
                format!("Entry {} / {}", selected + 1, ENTRIES.len())
            } else {
                "Back to pause menu".into()
            };
            label(
                scene,
                Rect::new(
                    Point::new(rect.origin.x, viewport.height_end() + 8.0),
                    Size::new(rect.size.width, 24.0),
                ),
                position,
                theme.text_style(TextVariant::Muted),
            );
        }
        label(
            scene,
            Rect::new(
                Point::new(rect.origin.x, rect.height_end() - 24.0),
                Size::new(rect.size.width, 24.0),
            ),
            if self.detail {
                "South: back   East/Start: back"
            } else {
                "D-pad/stick: focus   South: open   East/Start: back"
            },
            theme.text_style(TextVariant::Muted),
        );
    }
}

impl NavigationDelegate for FieldGuide {
    fn navigate(&mut self, intent: NavigationIntent) -> Routed {
        if self.detail {
            if intent == NavigationIntent::Back
                || (intent == NavigationIntent::Activate
                    && self.detail_menu.navigate(intent) == Routed::Consumed)
            {
                self.detail = false;
                return Routed::Consumed;
            }
            return self.detail_menu.navigate(intent);
        }
        let routed = self.menu.navigate(intent);
        if intent == NavigationIntent::Activate && routed == Routed::Consumed {
            if self.menu.is_selected(ENTRIES.len()) {
                return Routed::Ignored; // The enclosing host owns return-to-pause.
            }
            self.detail = true;
        }
        routed
    }
}

fn highlight(scene: &mut Scene, rect: Rect) {
    scene.quad(Quad {
        rect,
        fill: FOCUS_FILL,
        corner_radii: CornerRadii::all(8.0),
        stroke: None,
    });
}
