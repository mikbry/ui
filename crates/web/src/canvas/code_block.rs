use super::CanvasApp;
use mikui_graphics::{rect_contains, Point};
use mikui_runtime::{code_block::CodeAction, NodeId};
use wasm_bindgen::{closure::Closure, JsCast};

impl CanvasApp {
    pub(super) fn code_control(&mut self, button: NodeId) {
        if let Some((id, CodeAction::Replay)) =
            crate::render::code_block::perform(self.core.tree_mut(), button)
        {
            self.replay_code(id);
        }
    }

    fn replay_code(&self, id: NodeId) {
        let weak = self.self_weak.clone();
        let callback = Closure::once_into_js(move || {
            if let Some(owner) = weak.upgrade() {
                Self::update(&owner, |app| {
                    if app.canvas.is_connected()
                        && mikui_core::components::code_block::advance(app.core.tree_mut(), id, 3)
                    {
                        app.rebuild_and_render();
                        app.replay_code(id);
                    }
                });
            }
        });
        let _ = crate::utils::window().request_animation_frame(callback.unchecked_ref());
    }

    pub(super) fn scroll_code(&mut self, cursor: Point, dx: f64, dy: f64) -> bool {
        for layout in self.layouts.iter().rev() {
            if !rect_contains(layout.rect, cursor) {
                continue;
            }
            let Some(block) = self.core.tree().code_block(layout.node) else {
                continue;
            };
            let metrics = block.metrics(layout.rect.size.width);
            let mut next = block.scroll;
            for (i, d) in [dx, dy].into_iter().enumerate() {
                next[i] = next[i]
                    .saturating_add_signed(d.round() as isize)
                    .min(metrics.overflow[i]);
            }
            if next == block.scroll {
                return false;
            }
            let mut updated = block.clone();
            updated.scroll = next;
            self.core.tree_mut().set_code_block(layout.node, updated);
            self.rebuild_and_render();
            return true;
        }
        false
    }
}

impl super::CanvasHandle {
    /// Live geometry and line state for the rendered blocks, without their contents.
    pub fn debug_code_blocks(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let result=app.layouts.iter().filter_map(|layout|{
            let block=tree.code_block(layout.node)?;
            let controls=tree.get(layout.node)?.children.iter().zip(&block.actions).filter_map(|(id,action)|{
                let r=app.layouts.iter().find(|l|l.node==*id)?.rect;
                Some(serde_json::json!({"action":format!("{action:?}"),"x":r.origin.x+r.size.width/2.0,"y":r.origin.y+r.size.height/2.0}))
            }).collect::<Vec<_>>();
            let r=layout.rect;
            Some(serde_json::json!({"title":block.title,"start":block.first,"lines":block.lines.len(),
              "wrap":block.wrap,"expanded":block.expanded,"controls":controls,"x":r.origin.x,"y":r.origin.y,
              "width":r.size.width,"height":r.size.height,"scroll":block.scroll,"revealed":block.revealed}))
        }).collect::<Vec<_>>();
        serde_json::to_string(&result).unwrap()
    }
}
