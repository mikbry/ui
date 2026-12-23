//! The README's program compiles with `use mikui::prelude::*;`, and that import brings
//! no type of one renderer (#1238). Nothing here opens a window.

use mikui::prelude::*;

// The README's program, its `main` renamed.
fn readme_program() -> Result<(), MikuiError> {
    Application::new()?
        .window(
            Window::new().title("Hello").child(
                View::new()
                    .class("flex-1 items-center justify-center")
                    .child(Text::new("Hello World!").class("text-xl font-bold"))
                    .child(
                        Button::new("Press me")
                            .variant(ButtonVariant::Primary)
                            .on_press(|| println!("Button pressed!")),
                    ),
            ),
        )
        .run()
}

#[test]
fn the_readme_program_type_checks() {
    let _ = readme_program as fn() -> Result<(), MikuiError>;
}

mod names {
    mod probe {
        pub struct FontId;
        pub struct CompositeTextSystem;
        pub struct WgpuSidebar;
        pub struct ConsoleResizable;
    }

    // Two globs: if the prelude exported one of these names too, using it
    // would be ambiguous and this file would not compile.
    use mikui::prelude::*;
    use probe::*;

    #[test]
    fn no_renderer_specific_type_is_exported() {
        // Named as types: a struct with private fields is no value outside its crate.
        fn local(_: FontId, _: CompositeTextSystem, _: WgpuSidebar, _: ConsoleResizable) {}
        local(
            probe::FontId,
            probe::CompositeTextSystem,
            probe::WgpuSidebar,
            probe::ConsoleResizable,
        );
        let _ = Text::new("a name from mikui");
    }
}
