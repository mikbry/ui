//! `use mikui::prelude::*;` brings no type of one renderer (#1238).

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
