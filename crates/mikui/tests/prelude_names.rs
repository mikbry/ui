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

mod state_names {
    use mikui::prelude::*;

    #[test]
    fn state_and_async_names_are_exported() {
        fn named<T>() {}
        named::<(
            State<u8>,
            Resource<u8, u8>,
            ResourceError<u8>,
            Task,
            Remote<u8>,
        )>();
        #[cfg(not(target_arch = "wasm32"))]
        {
            named::<Stop>();
            let _not_run = || spawn_blocking(|_| 0u8);
        }
    }
}

mod component_names {
    use mikui::prelude::*;

    #[test]
    fn plain_names_are_components_and_logic_is_headless() {
        fn component(_: impl Component) {}
        fn named<T>() {}

        // A logic type would not implement `Component`.
        component(Dialog::new("Open", "Title"));
        component(Drawer::new(Button::new("Open"), "Title"));
        component(NavigationMenu::new("Main"));
        component(Select::new());
        component(Combobox::new("Framework"));

        named::<(
            HeadlessDialog,
            HeadlessDrawer,
            HeadlessNavigationMenu,
            HeadlessSelect,
            HeadlessCombobox,
            HeadlessDropdown,
            HeadlessSheet,
            HeadlessSidebar,
            HeadlessResizable,
        )>();
        named::<(TextFieldKind, StateError, FieldWidth, Calendar, Carousel)>();
        named::<(
            CodeBlock,
            DropdownMenu,
            MenuEntry,
            Questionnaire,
            ToastViewport,
        )>();

        named::<(ToastStack, Toast, ToastId, ToastTarget, ToastVariant)>();

        // The palettes have public fields, so their colors are named too.
        let alert = AlertColors {
            background: [0; 3],
            foreground: [1; 3],
            border: [2; 3],
        };
        component(Alert::new("Title").palette(AlertPalette {
            light: alert,
            dark: alert,
        }));
        let badge = BadgeColors {
            background: [0; 3],
            foreground: [1; 3],
        };
        component(Badge::new("New").palette(BadgePalette {
            light: badge,
            dark: badge,
        }));

        // The size is the one the component takes.
        component(Button::new("ok").size(ButtonSize::Icon));
        named::<HeadlessButtonSize>();
    }

    #[test]
    fn the_svg_parser_is_exported() {
        let _: fn(&str) -> Result<VectorDocument, SvgError> = parse_svg;
    }
}
