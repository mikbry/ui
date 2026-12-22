//! A reaction summary names the group without turning the badge into a control.
use mikui_runtime::{AccessRole, AccessSemantics};

pub(crate) fn reaction_summary(label: &str) -> Option<AccessSemantics> {
    (!label.trim().is_empty()).then(|| AccessSemantics {
        role: AccessRole::Group,
        name: Some(label.to_owned()),
        ..Default::default()
    })
}
