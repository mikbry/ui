//! What the pointer hovers in a Table while a popup lies over its rows.

use super::*;
use mikui_core::components::{Combobox, Select, SelectOption, Table, TableCell, TableRow};
use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen(
    inline_js = "export function table_hover_event(canvas, type, x, y, key) {
    const rect = canvas.getBoundingClientRect();
    const event = key ? new KeyboardEvent(type, {key, bubbles:true, cancelable:true})
        : new PointerEvent(type, {bubbles:true, cancelable:true, pointerId:1, isPrimary:true,
            pointerType:'mouse', button:type==='pointermove'?-1:0,
            buttons:type==='pointerdown'?1:0, clientX:rect.left+x, clientY:rect.top+y});
    canvas.dispatchEvent(event);
}
export function table_hover_wait() {
    return new Promise(resolve => setTimeout(resolve, 500));
}"
)]
extern "C" {
    fn table_hover_event(canvas: &HtmlCanvasElement, kind: &str, x: f32, y: f32, key: &str);
    fn table_hover_wait() -> js_sys::Promise;
}

struct Screen {
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.canvas.remove();
    }
}

impl Screen {
    /// A table with `control` in its first row and texts in the rows below.
    async fn mount(control: TableCell) -> Self {
        let mut table = Table::new().row(TableRow::new().cell(control));
        for name in ["one", "two", "three", "four", "five"] {
            table = table.row(TableRow::new().cell(TableCell::text(name)));
        }
        let document = web_sys::window().unwrap().document().unwrap();
        let canvas: HtmlCanvasElement = document
            .create_element("canvas")
            .unwrap()
            .dyn_into()
            .unwrap();
        canvas.set_tab_index(0);
        canvas
            .style()
            .set_css_text("width:480px;height:400px;display:block");
        document.body().unwrap().append_child(&canvas).unwrap();
        let handle = mount(
            canvas.clone(),
            mikui_core::components::Mikui::new().child(table),
            WgpuRendererRegistry::with_defaults(),
            WgpuTheme::default(),
            Box::new(mikui_text::BitmapTextSystem::new()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
        Self { canvas, handle }
    }

    fn pointer(&self, kind: &str, point: Point) {
        table_hover_event(&self.canvas, kind, point.x, point.y, "");
    }

    fn key(&self, key: &str) {
        table_hover_event(&self.canvas, "keydown", 0.0, 0.0, key);
        table_hover_event(&self.canvas, "keyup", 0.0, 0.0, key);
    }

    fn rows(&self) -> Vec<(NodeId, Rect)> {
        let app = self.handle.inner.borrow();
        app.layouts
            .iter()
            .filter(|layout| {
                matches!(
                    app.core.tree().get(layout.node).unwrap().kind,
                    NodeKind::TableRow(_)
                )
            })
            .map(|layout| (layout.node, layout.rect))
            .collect()
    }

    fn popup_covers(&self, point: Point) -> bool {
        let app = self.handle.inner.borrow();
        app.comboboxes.covers(point)
            || mikui_graphics::select_host::over_list(app.core.tree(), &app.layouts, point)
    }

    /// Points of the popup that lie on a row below the first.
    fn covered(&self) -> Vec<Point> {
        let rows = self.rows();
        let mut points = Vec::new();
        for y in (0..400).step_by(4) {
            for x in (2..480).step_by(24) {
                let point = Point::new(x as f32, y as f32);
                if self.popup_covers(point)
                    && rows[1..]
                        .iter()
                        .any(|(_, rect)| mikui_graphics::rect_contains(*rect, point))
                {
                    points.push(point);
                }
            }
        }
        assert!(!points.is_empty(), "the popup covers no row below");
        points
    }

    /// The points at which a move of the pointer hovers a row.
    fn hovering(&self, points: &[Point]) -> usize {
        points
            .iter()
            .filter(|&&point| {
                self.pointer("pointermove", point);
                !self.handle.inner.borrow().hovered_rows.is_empty()
            })
            .count()
    }

    /// The ground painted over the whole of a row, once it has settled.
    async fn ground(&self, row: Rect) -> bool {
        wasm_bindgen_futures::JsFuture::from(table_hover_wait())
            .await
            .unwrap();
        let (scene, _) = self.handle.inner.borrow_mut().rebuild_scene().unwrap();
        scene.primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Quad(quad)
                if (quad.rect.origin.y - row.origin.y).abs() < 1.0
                    && (quad.rect.size.width - row.size.width).abs() < 1.0
                    && (quad.rect.size.height - row.size.height).abs() < 2.0
                    && quad.fill.a > 0.0)
        })
    }

    /// With the popup open, nothing under it is hovered and its own row keeps
    /// its ground. With it closed again, the same points hover rows.
    async fn check(&self, open: impl Fn(&Self)) {
        open(self);
        let points = self.covered();
        let hovering = self.hovering(&points);
        assert_eq!(hovering, 0, "of {} points on the popup", points.len());
        let own = self.rows()[0].1;
        assert!(self.ground(own).await, "the own row has no open ground");
        self.key("Escape");
        assert!(!self.popup_covers(points[0]), "the popup is still open");
        assert_eq!(
            self.hovering(&points),
            points.len(),
            "with the popup closed"
        );
    }
}

#[wasm_bindgen_test]
async fn the_popup_of_a_combobox_hovers_no_row_under_it() {
    let combo = Combobox::new("Framework")
        .item("Angular")
        .item_disabled("Astro")
        .item("Ember");
    let screen = Screen::mount(TableCell::new().child(combo)).await;
    screen
        .check(|screen| {
            screen.canvas.focus().unwrap();
            screen.key("Tab");
            screen.key("ArrowDown");
        })
        .await;
}

#[wasm_bindgen_test]
async fn the_list_of_a_select_hovers_no_row_under_it() {
    let select = Select::new()
        .align_item_with_trigger(false)
        .item(SelectOption::new("a", "Apple"))
        .item(SelectOption::new("b", "Banana").disabled(true))
        .item(SelectOption::new("c", "Carrot"));
    let screen = Screen::mount(TableCell::new().child(select)).await;
    screen
        .check(|screen| {
            screen.canvas.focus().unwrap();
            screen.key("Tab");
            screen.key("ArrowDown");
        })
        .await;
}
