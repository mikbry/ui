//! Layout registration for the retained combobox editor.
use mikui_core::components::combobox::TYPE_NAME;
use mikui_core::error::MikuiError;
use mikui_runtime::Node;
use serde_json::Value;

use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::Insets;

pub(crate) struct Renderer;

impl WgpuRenderable for Renderer {
    fn type_name(&self) -> &str {
        TYPE_NAME
    }

    fn container_insets(&self, _: &Node, _: &Value) -> Option<Insets> {
        Some(Insets::all(0.0))
    }

    fn render(
        &self,
        _: &Node,
        _: &Value,
        _: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        Ok(WgpuRenderOutcome::RecurseChildren)
    }
}
