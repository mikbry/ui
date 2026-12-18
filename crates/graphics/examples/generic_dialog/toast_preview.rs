use std::time::{Duration, Instant};

use mikui_core::components::{LowerToTree, LoweringRegistry, ToastPlacement, ToastViewport};
use mikui_core::headless::toast::ToastVariant;
use mikui_graphics::{toast::WgpuToastStack, Scene, WgpuTheme};
use mikui_runtime::AppTree;

pub(super) struct ToastPreview {
    tree: AppTree,
    pub stack: WgpuToastStack,
}

impl ToastPreview {
    pub fn new() -> Self {
        let mut tree = AppTree::new();
        let root = tree.root();
        let mount = ToastViewport::new(ToastPlacement::BottomRight)
            .lower_to_tree(&mut tree, root, &LoweringRegistry::with_defaults())
            .expect("Toast viewport");
        let stack = WgpuToastStack::new(&tree, mount).expect("live Toast viewport");
        Self { tree, stack }
    }

    pub fn notify(&mut self, timeout: Option<Duration>) {
        self.stack.push(
            ToastVariant::Success,
            "Changes saved",
            timeout.map(|duration| Instant::now() + duration),
        );
    }

    pub fn paint(&mut self, scene: &mut Scene, theme: &WgpuTheme) {
        self.stack.paint(&self.tree, scene, theme);
    }
}
