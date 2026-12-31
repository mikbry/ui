//! A library that shares a view with applications.

use mikui::{Text, View};

pub fn greeting() -> View {
    View::new().child(Text::new("hello"))
}
