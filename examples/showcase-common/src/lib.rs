pub mod avatar;
#[path = "../../shadcn-parity/src/button_group.rs"]
mod button_group;
pub mod chart;
#[cfg(any(feature = "web", feature = "console"))]
mod combobox;
pub mod context_menu;
mod conversation;
pub use conversation::conversation;
pub mod data_table;
mod direction;
pub use direction::{direction_preview, direction_section};
pub mod empty;
mod field;
pub use field::field_example;
pub mod hover_card;
mod input_group;
pub use input_group::input_groups;
pub mod item;
pub mod kbd;
pub mod toggles;
pub use mikui_core::components::Mikui as CoreMikui;
mod menubar;
mod native_select;
mod popover;
mod progress;
pub mod slider;
pub use menubar::{document_menubar, menubar_section};
pub use native_select::native_select_examples;
pub use popover::{dimensions_popover, popover_section};
pub mod typography;

use mikui::prelude::*;
use mikui_core::components::{
    Button, Card, Icon, IconLabel, Image, ImageFit, ScrollArea, Table, TableCell, TableRow, Text,
    TextField, View,
};
use mikui_core::headless::{ButtonVariant, TextVariant};

fn text_field_examples() -> View {
    let fields = View::new()
        .class("flex flex-col gap-4")
        .child(TextField::new("").placeholder("Email"))
        .child(TextField::new("disabled@example.com").disabled(true))
        .child(
            TextField::new("not-an-email")
                .placeholder("Email")
                .invalid(true),
        );
    #[cfg(any(feature = "web", feature = "console"))]
    let fields = fields.child(combobox::example());
    fields
}

#[cfg(any(feature = "web", feature = "console"))]
pub fn spinner_preview() -> View {
    View::new()
        .class("flex flex-col gap-3")
        .child(Text::new("Feedback").variant(TextVariant::Heading2))
        .child(Text::new("Spinner").variant(TextVariant::Label))
        .child(Spinner::new())
        .child(
            Spinner::new()
                .label("Saving changes")
                .class("text-muted-foreground"),
        )
}

fn button_group_preview() -> Card {
    Card::new().class("p-6").child(
        View::new()
            .class("flex flex-col gap-4")
            .child(Text::new("Button Group").variant(TextVariant::Heading2))
            .child(button_group::preview(|name| {
                #[cfg(feature = "web")]
                web_sys::console::log_1(&format!("Button Group: {name}").into());
                #[cfg(not(feature = "web"))]
                println!("Button Group: {name}");
            })),
    )
}

trait ShowcasePreviews {
    fn with_previews(self, section: Option<Card>) -> Self;
    fn with_slider(self) -> Self;
    fn with_direction(self) -> Self;
    fn with_conversation(self) -> Self;
    fn with_charts(self) -> Self;
}

impl ShowcasePreviews for View {
    fn with_previews(self, section: Option<Card>) -> Self {
        #[cfg(any(feature = "web", feature = "console"))]
        let previews = self.child(menubar_section());
        #[cfg(not(any(feature = "web", feature = "console")))]
        let previews = self;
        // Keep the Console Data Table launcher immediately after Menubar.
        let previews = match section {
            Some(card) => previews.child(card),
            None => previews,
        };
        // Keep the Menubar and Data display launchers ahead of the Console inputs.
        // Web mounts the same recipe in its own form.
        #[cfg(feature = "console")]
        let previews = previews.child(
            Card::new().class("p-6").child(
                View::new()
                    .class("flex flex-col gap-4")
                    .child(Text::new("Native Select").variant(TextVariant::Heading2))
                    .child(native_select_examples()),
            ),
        );
        #[cfg(feature = "console")]
        let previews = previews.child(
            Card::new()
                .class("p-6")
                .child(Text::new("Field").variant(TextVariant::Heading2))
                .child(field_example()),
        );
        #[cfg(any(feature = "web", feature = "console"))]
        let previews = previews
            .child(popover_section())
            .child(context_menu::section())
            .child(Card::new().class("p-6").child(spinner_preview()));
        previews
    }

    fn with_slider(self) -> Self {
        #[cfg(feature = "console")]
        let preview = self.child(
            Card::new()
                .class("p-6")
                .child(Text::new("Inputs").variant(TextVariant::Heading2))
                .child(Text::new("Slider").variant(TextVariant::Label))
                .child(slider::recipe()),
        );
        #[cfg(not(feature = "console"))]
        let preview = self;
        preview
    }

    fn with_direction(self) -> Self {
        #[cfg(feature = "web")]
        let preview = self.child(direction_section());
        // Omit the two border rows so Direction adds exactly two pages at
        // 40×14 and keeps the following attachment actions and status together.
        #[cfg(feature = "console")]
        let preview = self.child(
            View::new()
                .child(Text::new("Direction").variant(TextVariant::Heading2))
                .child(direction_preview()),
        );
        #[cfg(not(any(feature = "web", feature = "console")))]
        let preview = self;
        preview
    }

    // Keep the existing Console pages and their keyboard order intact.
    fn with_conversation(self) -> Self {
        #[cfg(any(feature = "web", feature = "console"))]
        let view = self.child(
            Card::new()
                .class("p-6")
                .child(
                    Text::new("Conversation")
                        .variant(TextVariant::Heading2)
                        .class("text-2xl font-semibold mb-6"),
                )
                .child(conversation()),
        );
        #[cfg(not(any(feature = "web", feature = "console")))]
        let view = self;
        view
    }

    fn with_charts(self) -> Self {
        // Keep earlier terminal page breaks and action order intact.
        #[cfg(feature = "console")]
        let view = self.child(chart::console());
        #[cfg(not(feature = "console"))]
        let view = self;
        view
    }
}

/// A 64x64 checkerboard with a distinct color pair per quadrant
/// (orange/blue, red/yellow, green/purple, cyan/magenta — 8px cells),
/// generated once at `python3 -c` time (see #355) rather than shipped
/// as a binary asset file — the showcase needs no real-world image,
/// just *some* decodable PNG bytes to prove the decoded-bytes source
/// path end to end across every backend (ADR 0015 step 7). The
/// original 8x8 two-tone version (#196) made every demo row below
/// illegible: `mikui-layout` has no leaf-node `h-*` override, so the
/// `flex-1` rows' height stayed pinned at the source's native 8px no
/// matter how wide the box grew. A larger, more clearly patterned
/// source makes the natural-size row recognizable and the
/// Contain/Cover rows' letterboxing vs. cropping visibly distinct.
const CHECKERBOARD_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 64, 0, 0, 0, 64, 8, 6,
    0, 0, 0, 170, 105, 113, 222, 0, 0, 0, 174, 73, 68, 65, 84, 120, 218, 237, 216, 49, 21, 66, 49,
    16, 4, 192, 40, 161, 142, 8, 148, 160, 9, 17, 52, 223, 1, 34, 16, 17, 17, 56, 8, 40, 216, 20,
    121, 169, 110, 138, 45, 183, 216, 169, 238, 93, 155, 87, 155, 41, 183, 251, 39, 102, 183, 63,
    122, 143, 249, 142, 156, 221, 126, 3, 0, 0, 0, 0, 0, 0, 10, 3, 156, 30, 184, 234, 159, 30, 184,
    234, 3, 0, 0, 0, 0, 0, 0, 149, 1, 92, 130, 0, 0, 0, 0, 0, 0, 128, 127, 128, 75, 16, 0, 0, 0, 0,
    0, 0, 168, 7, 208, 223, 143, 153, 242, 252, 143, 72, 217, 239, 143, 152, 209, 95, 49, 187, 125,
    0, 0, 0, 0, 0, 0, 160, 50, 192, 249, 129, 185, 127, 122, 224, 170, 15, 0, 0, 0, 0, 0, 0, 84, 6,
    112, 9, 2, 0, 0, 0, 0, 0, 0, 254, 1, 46, 65, 0, 0, 0, 0, 0, 0, 160, 28, 192, 15, 141, 15, 2,
    89, 57, 218, 85, 40, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

// Create the common showcase UI structure
#[allow(deprecated)] // the showcases still run on `Mikui`
pub fn create_showcase_ui() -> Result<Mikui, MikuiError> {
    create_showcase_ui_with_section(None)
}

/// Place a backend-owned interactive preview alongside the shared cards.
#[allow(deprecated)] // the showcases still run on `Mikui`
pub fn create_showcase_ui_with_section(section: Option<Card>) -> Result<Mikui, MikuiError> {
    Ok(Mikui::new()?
        .child(
            // #328: wrapped in a `ScrollArea` instead of a plain `View` —
            // a one-token, purely structural swap (same `.class`/`.child`
            // builder shape) so content that doesn't fit the window
            // scrolls instead of overlapping. No existing section's
            // content, text, or component usage below changes; the
            // byte-identical-across-bindings property (#56 AC #3) is
            // unaffected since C/Python call this exact same function,
            // not a separate copy of its tree.
            ScrollArea::new()
                .class("flex-1")
                .child(
                    // Header
                    View::new()
                        .class("border-b")
                        .child(
                            View::new()
                                .class("container mx-auto px-4 h-16 flex items-center justify-between")
                                .child(
                                    View::new()
                                        .class("flex items-center space-x-4")
                                        .child(
                                            // #569: was the stale "miklabs/ui" —
                                            // the project's actual current name,
                                            // per its own README ("Mik/ui by
                                            // Miklabs").
                                            Text::new("Mik/ui")
                                                .variant(TextVariant::Heading2)
                                                .class("text-xl font-semibold")
                                        )
                                        .child(
                                            Text::new("Modern UI toolkit for Rust, C, C++ & Python")
                                                .variant(TextVariant::Caption)
                                                .class("text-sm text-muted-foreground hidden sm:block")
                                        )
                                )
                                .child(
                                    View::new()
                                        .class("flex items-center gap-4")
                                        .child(
                                            Button::new("GitHub")
                                                .class("hover:bg-accent hover:text-accent-foreground")
                                                .variant(ButtonVariant::Ghost)
                                                .on_press(|| {
                                                    #[cfg(feature = "web")]
                                                    {
                                                        web_sys::window()
                                                            .unwrap()
                                                            .open_with_url_and_target("https://github.com/mikbry/ui", "_blank")
                                                            .ok();
                                                    }
                                                    #[cfg(feature = "console")]
                                                    {
                                                        println!("GitHub link clicked!");
                                                    }
                                                    #[cfg(feature = "wgpu")]
                                                    {
                                                        println!("GitHub link clicked!");
                                                    }
                                                })
                                        )
                                )
                        )
                )
                .child(
                    // Main content
                    View::new()
                        .class("flex-1")
                        .child(
                            View::new()
                                .class("container mx-auto py-8 px-4 max-w-4xl space-y-8")
                                .child(
                                    // Hero section
                                    View::new()
                                        .class("text-center mb-12")
                                        .child(
                                            // #569: was "miklabs/ui Component
                                            // Library" — see the header logo's
                                            // own comment above.
                                            Text::new("Mik/ui Component Library")
                                                .variant(TextVariant::Heading1)
                                                .class("text-4xl font-bold tracking-tight text-foreground mb-4")
                                        )
                                        .child(
                                            Text::new("Beautiful, accessible components for Rust, C, C++ & Python")
                                                .variant(TextVariant::Caption)
                                                .class("text-xl text-muted-foreground")
                                        )
                                )
                                .with_previews(section)
                                .child(empty::section())
                                .child(
                                    Card::new()
                                        .class("p-6")
                                        .child(Text::new("Progress")
                                            .variant(TextVariant::Heading2)
                                            .class("text-2xl font-semibold mb-6"))
                                        .child(progress::rows(cfg!(feature = "console")))
                                )
                                .child(
                                    // Button showcase section — a real `Card` node (#270), the
                                    // first component promoted beyond `Button` per ADR 0015,
                                    // rather than a `View` carrying `bg-card`/`border`/
                                    // `rounded-lg` classes by hand.
                                    Card::new()
                                        .class("p-6")
                                        .child(
                                            View::new()
                                                .class("mb-6")
                                                .child(
                                                    Text::new("Button Components")
                                                        .variant(TextVariant::Heading2)
                                                        .class("text-2xl font-semibold leading-none tracking-tight")
                                                )
                                                .child(
                                                    Text::new("Various button styles and variants")
                                                        .variant(TextVariant::Caption)
                                                        .class("text-sm text-muted-foreground mt-2")
                                                )
                                        )
                                        .child(
                                            View::new()
                                                .class("flex flex-wrap gap-4")
                                                .child(
                                                    Button::new("Primary")
                                                        .variant(ButtonVariant::Primary)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            web_sys::console::log_1(&"Primary button clicked!".into());
                                                            #[cfg(feature = "console")]
                                                            println!("Primary button clicked!");
                                                            #[cfg(feature = "wgpu")]
                                                            println!("Primary button clicked!");
                                                        })
                                                )
                                                .child(
                                                    Button::new("Secondary")
                                                        .variant(ButtonVariant::Secondary)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            web_sys::console::log_1(&"Secondary button clicked!".into());
                                                            #[cfg(feature = "console")]
                                                            println!("Secondary button clicked!");
                                                            #[cfg(feature = "wgpu")]
                                                            println!("Secondary button clicked!");
                                                        })
                                                )
                                                .child(
                                                    Button::new("Destructive")
                                                        .variant(ButtonVariant::Destructive)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            web_sys::console::log_1(&"Destructive button clicked!".into());
                                                            #[cfg(feature = "console")]
                                                            println!("Destructive button clicked!");
                                                            #[cfg(feature = "wgpu")]
                                                            println!("Destructive button clicked!");
                                                        })
                                                )
                                                .child(
                                                    Button::new("Outline")
                                                        .variant(ButtonVariant::Outline)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            web_sys::console::log_1(&"Outline button clicked!".into());
                                                            #[cfg(feature = "console")]
                                                            println!("Outline button clicked!");
                                                            #[cfg(feature = "wgpu")]
                                                            println!("Outline button clicked!");
                                                        })
                                                )
                                                .child(
                                                    Button::new("Ghost")
                                                        .variant(ButtonVariant::Ghost)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            web_sys::console::log_1(&"Ghost button clicked!".into());
                                                            #[cfg(feature = "console")]
                                                            println!("Ghost button clicked!");
                                                            #[cfg(feature = "wgpu")]
                                                            println!("Ghost button clicked!");
                                                        })
                                                )
                                                .child(
                                                    // #245 fold-in: a disabled button, with no
                                                    // `on_press` at all (nothing to fire it with
                                                    // regardless) — the first time `disabled` is
                                                    // exercised through the canonical, every-
                                                    // backend showcase rather than only in tests.
                                                    Button::new("Disabled")
                                                        .variant(ButtonVariant::Secondary)
                                                        .disabled(true)
                                                )
                                        )
                                )
                                .child(button_group_preview())
                                .with_slider()
                                .child(
                                    // Text field showcase section (#312) — promoted from
                                    // mikui-graphics's wgpu-local chrome into the shared contract,
                                    // following the same `Card` promotion pattern (#270/#301,
                                    // ADR 0015). Exercised through every backend's canonical
                                    // showcase (that ADR's step 7), not only each crate's own
                                    // test suite.
                                    Card::new()
                                        .class("p-6")
                                        .child(
                                            View::new()
                                                .class("mb-6")
                                                .child(
                                                    Text::new("Text Field")
                                                        .variant(TextVariant::Heading2)
                                                        .class("text-2xl font-semibold leading-none tracking-tight")
                                                )
                                                .child(
                                                    Text::new("A single-line editable text input, with disabled and invalid states")
                                                        .variant(TextVariant::Caption)
                                                        .class("text-sm text-muted-foreground mt-2")
                                                )
                                        )
                                        .child(text_field_examples())
                                )
                                .child(
                                    Card::new()
                                        .class("p-6")
                                        .child(Text::new("Input Group").variant(TextVariant::Heading2))
                                        .child(input_groups(|name| {
                                            #[cfg(feature = "web")]
                                            web_sys::console::log_1(&format!("Input Group: {name}").into());
                                            #[cfg(not(feature = "web"))]
                                            println!("Input Group: {name}");
                                        }))
                                )
                                .child(
                                    // Image showcase section (#196) — the second
                                    // decoded-bytes/GPU-texture component promoted
                                    // through every backend per ADR 0015's
                                    // checklist. `Image::from_encoded` cannot fail
                                    // on this hardcoded, known-good checkerboard,
                                    // so `.expect(...)` here documents that rather
                                    // than hiding a real fallibility concern.
                                    Card::new()
                                        .class("p-6")
                                        .child(
                                            View::new()
                                                .class("mb-6")
                                                .child(
                                                    Text::new("Image Component")
                                                        .variant(TextVariant::Heading2)
                                                        .class("text-2xl font-semibold leading-none tracking-tight")
                                                )
                                                .child(
                                                    Text::new("Decoded-bytes source, contain vs. cover fit, rounded clip")
                                                        .variant(TextVariant::Caption)
                                                        .class("text-sm text-muted-foreground mt-2")
                                                )
                                        )
                                        .child(
                                            // Natural size: the 64x64 checkerboard at its own
                                            // intrinsic dimensions — no `flex-1`, so the box
                                            // matches the source exactly and neither fit mode
                                            // has anything to do.
                                            View::new()
                                                .class("flex mb-4")
                                                .child(
                                                    Image::from_encoded(CHECKERBOARD_PNG)
                                                        .expect("hardcoded checkerboard PNG always decodes")
                                                )
                                        )
                                        .child(
                                            // `flex-1` grows the box to the row's full width —
                                            // mikui-layout's only per-leaf sizing lever (there is
                                            // no standalone `w-*`/`h-*` leaf override) — while
                                            // height stays the image's own intrinsic 64px, so the
                                            // box ends up far wider than tall relative to the
                                            // square source. Contain scales the image down to
                                            // fit *within* that box (here: it already fits both
                                            // axes, so it stays native-sized) and letterboxes
                                            // the rest transparent either side, rather than
                                            // cropping or stretching.
                                            View::new()
                                                .class("flex mb-4")
                                                .child(
                                                    Image::from_encoded(CHECKERBOARD_PNG)
                                                        .expect("hardcoded checkerboard PNG always decodes")
                                                        .class("flex-1")
                                                        .fit(ImageFit::Contain)
                                                )
                                        )
                                        .child(
                                            // Same grown, mismatched box, same source — Cover
                                            // instead scales the image *up* until it fully
                                            // covers the box, cropping the overflow instead of
                                            // letterboxing it.
                                            View::new()
                                                .class("flex")
                                                .child(
                                                    Image::from_encoded(CHECKERBOARD_PNG)
                                                        .expect("hardcoded checkerboard PNG always decodes")
                                                        .class("flex-1")
                                                        .fit(ImageFit::Cover)
                                                )
                                        )
                                )
                                .child(icon_section())
                                .with_direction()
                                .with_conversation()
                                .with_charts()
                        )
                )
                .child(
                    // Footer
                    View::new()
                        .class("border-t mt-auto")
                        .child(
                            View::new()
                                .class("container mx-auto px-4 py-6")
                                .child(
                                    View::new()
                                        .class("flex flex-col sm:flex-row items-center justify-between gap-4 text-sm text-muted-foreground")
                                        .child(
                                            Text::new("Built with 🦀 Rust")
                                                .variant(TextVariant::Caption)
                                        )
                                        .child(
                                            View::new()
                                                .class("flex items-center gap-4")
                                                .child(
                                                    Button::new("Source Code")
                                                        .class("hover:text-foreground transition-colors p-0 h-auto")
                                                        .variant(ButtonVariant::Link)
                                                        .on_press(|| {
                                                            #[cfg(feature = "web")]
                                                            {
                                                                web_sys::window()
                                                                    .unwrap()
                                                                    .open_with_url("https://github.com/mikbry/ui")
                                                                    .ok();
                                                            }
                                                            #[cfg(feature = "console")]
                                                            {
                                                                println!("Source code link clicked!");
                                                            }
                                                            #[cfg(feature = "wgpu")]
                                                            {
                                                                println!("Source code link clicked!");
                                                            }
                                                        })
                                                )
                                                .child(Text::new("•").variant(TextVariant::Caption))
                                                .child(
                                                    Text::new("MIT/Apache Licensed")
                                                        .variant(TextVariant::Caption)
                                                )
                                        )
                                )
                        )
                )
        ))
}

// -------------------------------------------------------------------------
// Component gallery (#310) — native counterpart to #278's web/shadcn
// parity fixture, with no external reference to compare against.
// -------------------------------------------------------------------------

/// Component gallery UI — a plain catalogue of every component currently
/// promoted into the shared `mikui-core` contract (today: [`Button`] and
/// [`Card`]), one section per component with its meaningful state variants
/// shown side by side. Unlike [`create_showcase_ui`]'s marketing-style
/// landing page, this tree carries no branding content — its only job is
/// to keep every contract-level component visible and inspectable on the
/// native backend.
///
/// As #270's promotion programme lifts more components into the shared
/// contract, growing this gallery's coverage is the expected follow-up in
/// each promotion PR — add that component's section here rather than
/// letting the gallery go stale the way the landing-page showcase did
/// before #310.
#[allow(deprecated)] // the showcases still run on `Mikui`
pub fn create_gallery_ui() -> Result<Mikui, MikuiError> {
    // #328: wrapped in a `ScrollArea` instead of a plain `View`, same
    // additive swap `create_showcase_ui` got — content that doesn't fit
    // the window scrolls/stays reachable instead of overlapping.
    Ok(Mikui::new()?.child(
        ScrollArea::new()
            .class("flex-1")
            .child(gallery_header())
            .child(
                View::new()
                    .class("container mx-auto py-8 px-4 max-w-4xl space-y-8")
                    .child(button_section())
                    .child(card_section())
                    .child(text_field_section())
                    .child(scroll_area_section())
                    .child(image_section())
                    .child(icon_section())
                    .child(table_section())
                    .child(empty::section()),
            ),
    ))
}

fn gallery_header() -> View {
    View::new().class("border-b").child(
        View::new()
            .class("container mx-auto px-4 h-16 flex items-center")
            .child(
                View::new()
                    .class("flex items-center space-x-4")
                    .child(
                        Text::new("mikui Component Gallery")
                            .variant(TextVariant::Heading2)
                            .class("text-xl font-semibold"),
                    )
                    .child(
                        Text::new("Every shared mikui-core contract component, one section each")
                            .variant(TextVariant::Caption)
                            .class("text-sm text-muted-foreground mt-2"),
                    ),
            ),
    )
}

fn section_heading(name: &str, variants: &str) -> View {
    View::new()
        .class("mb-6")
        .child(
            Text::new(name)
                .variant(TextVariant::Heading2)
                .class("text-2xl font-semibold leading-none tracking-tight"),
        )
        .child(
            Text::new(variants)
                .variant(TextVariant::Caption)
                .class("text-sm text-muted-foreground mt-2"),
        )
}

/// Every `ButtonVariant` plus a disabled state, side by side — the gallery's
/// Button section.
pub fn button_section() -> Card {
    Card::new()
        .class("p-6")
        .child(section_heading(
            "Button",
            "primary · secondary · destructive · outline · ghost · link · disabled",
        ))
        .child(
            View::new()
                .class("flex flex-wrap gap-4")
                .child(Button::new("Primary").variant(ButtonVariant::Primary))
                .child(Button::new("Secondary").variant(ButtonVariant::Secondary))
                .child(Button::new("Destructive").variant(ButtonVariant::Destructive))
                .child(Button::new("Outline").variant(ButtonVariant::Outline))
                .child(Button::new("Ghost").variant(ButtonVariant::Ghost))
                .child(Button::new("Link").variant(ButtonVariant::Link))
                .child(
                    Button::new("Disabled")
                        .variant(ButtonVariant::Secondary)
                        .disabled(true),
                ),
        )
}

/// A default `Card` next to one carrying a footer action row — the
/// gallery's Card section.
pub fn card_section() -> View {
    View::new()
        .class("space-y-4")
        .child(section_heading("Card", "default · with actions"))
        .child(
            View::new()
                .class("flex flex-wrap gap-4")
                .child(
                    Card::new()
                        .class("p-6")
                        .child(
                            Text::new("Default")
                                .variant(TextVariant::Heading2)
                                .class("text-xl font-semibold"),
                        )
                        .child(
                            Text::new("A plain card with no actions.")
                                .variant(TextVariant::Caption)
                                .class("text-sm text-muted-foreground mt-2"),
                        ),
                )
                .child(
                    Card::new()
                        .class("p-6")
                        .child(
                            Text::new("With actions")
                                .variant(TextVariant::Heading2)
                                .class("text-xl font-semibold"),
                        )
                        .child(
                            Text::new("A card whose footer carries action buttons.")
                                .variant(TextVariant::Caption)
                                .class("text-sm text-muted-foreground mt-2 mb-4"),
                        )
                        .child(
                            View::new()
                                .class("flex gap-2")
                                .child(Button::new("Cancel").variant(ButtonVariant::Outline))
                                .child(Button::new("Confirm").variant(ButtonVariant::Primary)),
                        ),
                ),
        )
}

/// The three `TextField` states `create_showcase_ui` already exercises
/// (placeholder, disabled, invalid) — the gallery's Input section. Named
/// "Input" in the heading (matching shadcn/ui's naming for the same
/// component) even though the underlying component type is `TextField`
/// (#312's promoted name).
pub fn text_field_section() -> Card {
    Card::new()
        .class("p-6")
        .child(section_heading("Input", "placeholder · disabled · invalid"))
        .child(
            View::new()
                .class("flex flex-col gap-4")
                .child(TextField::new("").placeholder("Email"))
                .child(TextField::new("disabled@example.com").disabled(true))
                .child(
                    TextField::new("not-an-email")
                        .placeholder("Email")
                        .invalid(true),
                ),
        )
}

/// A fixed-height `ScrollArea` wrapping content taller than its own box
/// (#354), so the scrollbar thumb — sized to the content:viewport ratio by
/// `render_scroll_area` (#328) — shows partial coverage rather than filling
/// the whole track, the same overflow state shadcn/ui's own `ScrollArea`
/// demo shows.
pub fn scroll_area_section() -> View {
    View::new()
        .class("space-y-4")
        .child(section_heading(
            "Scroll Area",
            "fixed-height viewport, overflowing content, scrollbar thumb",
        ))
        .child(
            Card::new().class("p-2").child(
                ScrollArea::new().class("h-48").child(
                    View::new()
                        .class("flex flex-col gap-2 p-2")
                        .child(Text::new("Item 1").variant(TextVariant::Caption))
                        .child(Text::new("Item 2").variant(TextVariant::Caption))
                        .child(Text::new("Item 3").variant(TextVariant::Caption))
                        .child(Text::new("Item 4").variant(TextVariant::Caption))
                        .child(Text::new("Item 5").variant(TextVariant::Caption))
                        .child(Text::new("Item 6").variant(TextVariant::Caption))
                        .child(Text::new("Item 7").variant(TextVariant::Caption))
                        .child(Text::new("Item 8").variant(TextVariant::Caption))
                        .child(Text::new("Item 9").variant(TextVariant::Caption))
                        .child(Text::new("Item 10").variant(TextVariant::Caption)),
                ),
            ),
        )
}

/// The three `Image` fit variants `create_showcase_ui` already exercises
/// (natural size, `Contain`, `Cover`) against the same hardcoded
/// checkerboard — the gallery's Image section. No shadcn/ui equivalent to
/// compare against (#354's own scope note); this section exists to exercise
/// the capture pipeline's `Primitive::Image` pass, not to produce a
/// comparison.
pub fn image_section() -> Card {
    Card::new()
        .class("p-6")
        .child(section_heading("Image", "natural size · contain · cover"))
        .child(
            View::new().class("flex mb-4").child(
                Image::from_encoded(CHECKERBOARD_PNG)
                    .expect("hardcoded checkerboard PNG always decodes"),
            ),
        )
        .child(
            View::new().class("flex mb-4").child(
                Image::from_encoded(CHECKERBOARD_PNG)
                    .expect("hardcoded checkerboard PNG always decodes")
                    .class("flex-1")
                    .fit(ImageFit::Contain),
            ),
        )
        .child(
            View::new().class("flex").child(
                Image::from_encoded(CHECKERBOARD_PNG)
                    .expect("hardcoded checkerboard PNG always decodes")
                    .class("flex-1")
                    .fit(ImageFit::Cover),
            ),
        )
}

/// A stroked check mark, written inline: `stroke="currentColor"`, round caps and
/// joins, so it takes the colour of the text around it.
const ICON_CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"#;

/// A stroked cross in the same style as [`ICON_CHECK_SVG`].
const ICON_CROSS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18M6 6l12 12"/></svg>"#;

/// The `Icon` element (#1199): one named icon that follows the text colour,
/// and one decorative icon beside its label painted with the destructive
/// token. Every renderer draws it from this same tree: vector paths on
/// Graphics, an inline `<svg>` on Web, the fallback glyph on Console.
pub fn icon_section() -> Card {
    let named = Icon::from_document(
        mikui_svg::icon_document(ICON_CHECK_SVG).expect("the check mark is inside the SVG subset"),
        IconLabel::Named("Saved".into()),
    )
    .size(24)
    .fallback('\u{2713}');
    let decorative = Icon::from_document(
        mikui_svg::icon_document(ICON_CROSS_SVG).expect("the cross is inside the SVG subset"),
        IconLabel::Decorative,
    )
    .size(16)
    .role(mikui_core::style::ColorRole::Destructive)
    .fallback('x');
    Card::new()
        .class("p-6")
        .child(section_heading(
            "Icon",
            "named, follows the text colour · decorative, destructive token",
        ))
        .child(
            View::new()
                .class("flex items-center gap-2 mb-4 text-muted-foreground")
                .child(named)
                .child(Text::new("Saved")),
        )
        .child(
            View::new()
                .class("flex items-center gap-2")
                .child(decorative)
                .child(Text::new("Delete")),
        )
}

/// A header row, two body rows, and a footer total — the gallery's Table
/// section (#274). `w-32`/`w-24`/`flex-1` on the matching cell at each
/// column index in every row (header included) is the column-alignment
/// discipline `mikui_core::components::Table`'s own doc comment describes:
/// `mkui-layout` has no cross-row "synchronize these columns" primitive, so
/// two cells sharing a column need the same width utility applied at
/// construction, same as a hand-rolled flexbox-as-table layout always did
/// before a real `display: table` algorithm existed.
pub fn table_section() -> Card {
    let header_cell = |text: &str, class: &str| {
        TableCell::header_text(text).class(format!("font-semibold {class}"))
    };
    let body_cell = |text: &str, class: &str| TableCell::text(text).class(class.to_string());
    Card::new()
        .class("p-6")
        .child(section_heading(
            "Table",
            "header · body rows · footer total",
        ))
        .child(
            Table::new()
                .class("w-full")
                .header(
                    TableRow::new()
                        .cell(header_cell("Name", "w-32"))
                        .cell(header_cell("Status", "w-24"))
                        .cell(header_cell("Role", "flex-1")),
                )
                .row(
                    TableRow::new()
                        .cell(body_cell("Ada Lovelace", "w-32"))
                        .cell(body_cell("Active", "w-24"))
                        .cell(body_cell("Admin", "flex-1")),
                )
                .row(
                    TableRow::new()
                        .cell(body_cell("Grace Hopper", "w-32"))
                        .cell(body_cell("Invited", "w-24"))
                        .cell(body_cell("Member", "flex-1")),
                )
                .footer_row(
                    TableRow::new()
                        .cell(body_cell("Total", "w-32"))
                        .cell(body_cell("", "w-24"))
                        .cell(body_cell("2 members", "flex-1")),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui as CoreMikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn grouped_showcase_preserves_preview_order_and_direction_scopes() {
        use mikui_runtime::Direction::{Ltr, Rtl};

        let app = CoreMikui::new().child(
            View::new()
                .with_previews(None)
                .with_direction()
                .with_conversation(),
        );
        let tree = app.tree();
        let root = tree.get(tree.root()).unwrap();
        let group = tree.get(root.children[0]).unwrap();
        if !cfg!(any(feature = "web", feature = "console")) {
            // The retained native showcase inserts its own section.
            assert!(group.children.is_empty());
            return;
        }

        let [menubar, ref between @ .., context_menu, spinner, direction, conversation] =
            group.children[..]
        else {
            panic!("expected Menubar, Popover, Context Menu, optional Native Select and Field, Spinner, Direction and Conversation");
        };
        let (&popover, between) = between.split_last().expect("expected Popover");
        // Web mounts Native Select and Field separately in their own forms.
        assert_eq!(between.len(), 2 * usize::from(cfg!(feature = "console")));
        let popup_card = tree.get(popover).unwrap();
        let content = tree.get(popup_card.children[0]).unwrap();
        let popup = tree.get(content.children[1]).unwrap();
        assert!(
            mikui_core::components::popover::Parts::for_trigger(tree, popup.children[0]).is_some()
        );
        if let [native_select, field] = between[..] {
            let heading = tree.get(field).unwrap().children[0];
            assert!(
                matches!(&tree.get(heading).unwrap().kind, NodeKind::Text(t) if t.content == "Field")
            );
            let card = tree.get(native_select).unwrap();
            let column = tree.get(card.children[0]).unwrap();
            let NodeKind::Text(heading) = &tree.get(column.children[0]).unwrap().kind else {
                panic!("expected a preview heading");
            };
            assert_eq!(heading.content.as_str(), "Native Select");
        }
        let feedback = tree.get(spinner).unwrap();
        let statuses = tree.get(feedback.children[0]).unwrap();
        let names: Vec<_> = statuses
            .children
            .iter()
            .filter_map(|id| {
                let node = tree.get(*id).unwrap();
                let semantics = mikui_runtime::access_semantics(node);
                (semantics.role == mikui_runtime::AccessRole::Status).then_some(semantics.name?)
            })
            .collect();
        assert_eq!(names, ["Loading", "Saving changes"]);
        let card = tree.get(menubar).unwrap();
        let column = tree.get(card.children[0]).unwrap();
        assert_eq!(
            column.class.raw(),
            if cfg!(feature = "web") {
                "flex flex-col items-start gap-4"
            } else {
                "flex flex-col gap-4"
            }
        );
        let bar = tree.get(column.children[1]).unwrap();
        let NodeKind::Custom { type_name, props } = &bar.kind else {
            panic!("expected the document Menubar");
        };
        assert_eq!(type_name, mikui_core::components::menubar::TYPE_NAME);
        assert_eq!(props["label"], "Document commands");
        assert_eq!(props["menus"][0]["items"][1]["label"], "Open");
        assert!(props["actions"][0][1].is_object());
        assert!(props["actions"][0][2].is_null());
        assert!(props["actions"][2][0].is_null());

        let menu_card = tree.get(context_menu).unwrap();
        let recipe = tree.get(menu_card.children[1]).unwrap();
        let wrapper = tree.get(recipe.children[0]).unwrap();
        assert!(matches!(
            &tree.get(wrapper.children[0]).unwrap().kind,
            NodeKind::Custom { type_name, props }
                if type_name == "context_menu_trigger" && props["label"] == "Document"
        ));

        let spinner_card = tree.get(spinner).unwrap();
        let preview = tree.get(spinner_card.children[0]).unwrap();
        let statuses = preview
            .children
            .iter()
            .filter_map(|&id| match &tree.get(id)?.kind {
                NodeKind::Custom { type_name, props } if type_name == Spinner::TYPE_NAME => {
                    props["a11y"]["name"].as_str()
                }
                _ => None,
            });
        assert!(statuses.eq(["Loading", "Saving changes"]));

        let section = tree.get(direction).unwrap();
        let preview = tree.get(section.children[1]).unwrap();
        let [ltr, rtl] = preview.children[..] else {
            panic!("expected one order per direction");
        };
        assert_eq!(tree.direction_scope(ltr), Some(Ltr));
        assert_eq!(tree.direction_scope(rtl), Some(Rtl));
        let [_, invoice, actions] = tree.get(rtl).unwrap().children[..] else {
            panic!("expected a heading, invoice and actions");
        };
        assert_eq!(tree.direction(invoice), Ltr);
        assert_eq!(tree.direction(actions), Rtl);
        assert_eq!(tree.direction(conversation), Ltr);
    }

    /// #310 — the Button section must render all six `ButtonVariant`s
    /// (primary/secondary/destructive/outline/ghost/link) plus a disabled
    /// state, side by side, inside a `Card`. Lowers into a backend-free
    /// `mikui_core::components::Mikui` tree (no `wgpu`/`web`/`console`
    /// feature required) so this runs under the default `--workspace` test
    /// leg, the same way `mikui-core`'s own `components/` module tests do.
    #[test]
    fn button_section_renders_all_six_variants_plus_a_disabled_state() {
        let app = CoreMikui::new().child(button_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.children.len(), 2, "heading + button row");

        let row = app.tree().get(card.children[1]).unwrap();
        assert_eq!(
            row.children.len(),
            7,
            "primary/secondary/destructive/outline/ghost/link/disabled"
        );
        let mut disabled_count = 0;
        for &child_id in &row.children {
            let node = app.tree().get(child_id).unwrap();
            let NodeKind::Button(button) = &node.kind else {
                panic!("expected every button-row child to be a Button");
            };
            if button.disabled {
                disabled_count += 1;
            }
        }
        assert_eq!(disabled_count, 1, "exactly one disabled button variant");
    }

    /// #310 — the Card section must render a default card next to one
    /// carrying a footer action row, side by side.
    #[test]
    fn card_section_renders_a_default_card_and_a_card_with_action_buttons() {
        let app = CoreMikui::new().child(card_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let section = app.tree().get(root.children[0]).unwrap();
        assert_eq!(section.children.len(), 2, "heading + card row");

        let row = app.tree().get(section.children[1]).unwrap();
        assert_eq!(row.children.len(), 2, "default card + with-actions card");
        for &card_id in &row.children {
            let node = app.tree().get(card_id).unwrap();
            assert!(matches!(node.kind, NodeKind::Card(_)));
        }

        let with_actions = app.tree().get(row.children[1]).unwrap();
        assert_eq!(
            with_actions.children.len(),
            3,
            "heading + description + action-button row"
        );
        let action_row = app.tree().get(with_actions.children[2]).unwrap();
        assert_eq!(action_row.children.len(), 2, "Cancel + Confirm buttons");
    }

    /// #354 — the Input (`TextField`) section must render the placeholder,
    /// disabled, and invalid states side by side.
    #[test]
    fn text_field_section_renders_placeholder_disabled_and_invalid_states() {
        let app = CoreMikui::new().child(text_field_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.children.len(), 2, "heading + field column");

        let column = app.tree().get(card.children[1]).unwrap();
        assert_eq!(column.children.len(), 3, "placeholder/disabled/invalid");
        let fields: Vec<_> = column
            .children
            .iter()
            .map(|&id| {
                let node = app.tree().get(id).unwrap();
                let NodeKind::TextField(field) = &node.kind else {
                    panic!("expected every field-column child to be a TextField");
                };
                field.clone()
            })
            .collect();
        assert!(fields[0].value.is_empty() && !fields[0].disabled && !fields[0].invalid);
        assert!(fields[1].disabled);
        assert!(fields[2].invalid);
    }

    /// #354 — the Scroll Area section must wrap a `ScrollArea` whose content
    /// column holds more rows than fit in its own fixed-height box, so the
    /// scrollbar thumb (sized to the content:viewport ratio) shows partial
    /// coverage in a static capture.
    #[test]
    fn scroll_area_section_wraps_overflowing_content_in_a_scroll_area() {
        let app = CoreMikui::new().child(scroll_area_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let section = app.tree().get(root.children[0]).unwrap();
        assert_eq!(section.children.len(), 2, "heading + card");

        let card = app.tree().get(section.children[1]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        let scroll_area = app.tree().get(card.children[0]).unwrap();
        assert!(matches!(scroll_area.kind, NodeKind::ScrollArea(_)));

        let column = app.tree().get(scroll_area.children[0]).unwrap();
        assert_eq!(column.children.len(), 10, "ten overflowing rows");
    }

    /// #354 — the Image section must render the same three fit variants
    /// (natural, contain, cover) `create_showcase_ui`'s own Image card does.
    #[test]
    fn image_section_renders_natural_contain_and_cover_variants() {
        let app = CoreMikui::new().child(image_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.children.len(), 4, "heading + 3 fit-variant rows");

        for &row_id in &card.children[1..] {
            let row = app.tree().get(row_id).unwrap();
            assert_eq!(row.children.len(), 1, "one Image per row");
            let image = app.tree().get(row.children[0]).unwrap();
            assert!(matches!(image.kind, NodeKind::Image(_)));
        }
    }

    /// #1199 — the Icon section holds one named and one decorative icon.
    #[test]
    fn icon_section_renders_one_named_and_one_decorative_icon() {
        use mikui_core::components::IconLabel;
        let app = CoreMikui::new().child(icon_section());
        let labels: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Icon(icon) => Some(icon.label.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            labels,
            [IconLabel::Named("Saved".into()), IconLabel::Decorative]
        );
    }

    /// #274 — the Table section must render a header + two body rows + a
    /// footer total, each a `TableRow` of three `TableCell`s, inside a
    /// `Table` node (not a plain `View`/`Custom` stand-in).
    #[test]
    fn table_section_renders_a_header_two_body_rows_and_a_footer_total() {
        let app = CoreMikui::new().child(table_section());
        let root = app.tree().get(app.tree().root()).unwrap();
        let card = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(card.kind, NodeKind::Card(_)));
        assert_eq!(card.children.len(), 2, "heading + table");

        let table = app.tree().get(card.children[1]).unwrap();
        assert!(matches!(table.kind, NodeKind::Table(_)));
        assert_eq!(table.children.len(), 3, "header + body + footer sections");

        let header_section = app.tree().get(table.children[0]).unwrap();
        assert_eq!(header_section.children.len(), 1, "one header row");
        let header_row = app.tree().get(header_section.children[0]).unwrap();
        assert_eq!(header_row.children.len(), 3, "name/status/role cells");

        let body_section = app.tree().get(table.children[1]).unwrap();
        assert_eq!(body_section.children.len(), 2, "two body rows");

        let footer_section = app.tree().get(table.children[2]).unwrap();
        assert_eq!(footer_section.children.len(), 1, "one footer row");
    }

    /// #310 acceptance: "note that expectation in the gallery's own doc
    /// comment so it isn't orphaned the way the landing-page showcase was."
    #[test]
    fn gallery_doc_comment_notes_the_expected_follow_up_for_future_promotions() {
        let source = include_str!("lib.rs");
        assert!(
            source.contains("expected follow-up in"),
            "create_gallery_ui's doc comment must note that growing coverage \
             is the expected follow-up as #270 promotes more components"
        );
    }

    /// #355 — `CHECKERBOARD_PNG` must actually decode to the larger,
    /// clearly patterned 64x64 source the fix swapped in, not silently
    /// regress back toward the illegible 8x8 original. `mikui_core`'s own
    /// decoder (not the OS image tooling used to author the bytes) is
    /// what this asserts against, since that's what the showcase itself
    /// relies on at runtime via `.expect(...)`.
    #[test]
    fn checkerboard_png_decodes_to_the_64x64_fix_size() {
        let image = mikui_core::components::Image::from_encoded(CHECKERBOARD_PNG)
            .expect("hardcoded checkerboard PNG always decodes");
        assert_eq!(image.width(), 64);
        assert_eq!(image.height(), 64);
    }

    /// Issue #94 — every one of the seven `showcase-common` button actions
    /// must carry a wgpu-gated cfg arm alongside its web/console arms, so
    /// native WGPU interaction is complete. This source-level assertion is
    /// backend-agnostic: it inspects the source text directly rather than
    /// requiring the `wgpu` feature to be active to compile a runtime check.
    /// (The needle below is assembled at runtime so this comment and the
    /// search literal cannot themselves be miscounted as button arms.)
    #[test]
    fn all_seven_actions_have_a_wgpu_arm() {
        let source = include_str!("lib.rs");
        // Assemble the needle so neither this line nor the doc comment above
        // can ever be miscounted as one of the seven button arms.
        let needle = format!("#[cfg(feature = {q}wgpu{q})]", q = '"');
        let wgpu_arms = source.matches(&needle).count();
        assert_eq!(
            wgpu_arms, 7,
            "expected a wgpu cfg arm on each of the seven button actions, found {wgpu_arms}"
        );
    }
}
