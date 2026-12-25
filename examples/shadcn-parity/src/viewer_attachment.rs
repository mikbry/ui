//! Base Rhea Attachment examples. The upstream examples and image provenance
//! are in viewer-reference/README.md and images/attachment/README.md.
use mikui_core::components::{
    Attachment, AttachmentGroup, AttachmentOrientation, AttachmentSize, AttachmentState, Button,
    ButtonIconPosition, ButtonSize, Icon, IconLabel, Image, Spinner, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::document, viewer_rows::Rows};

// Lucide 0.474.0 (ISC, viewer-reference/LICENSE-lucide.txt).
const FILE_CODE: &str = r#"<path d="M10 12.5 8 15l2 2.5"/><path d="m14 12.5 2 2.5-2 2.5"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7z"/>"#;
const X: &str = r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#;
const FILE_TEXT: &str = r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>"#;
const TABLE: &str = r#"<path d="M12 3v18"/><path d="M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"/><path d="M3 9h18"/><path d="M3 15h18"/>"#;
const COPY: &str = r#"<path d="M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2Z"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#;
const FILE_SEARCH: &str = r#"<path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M4.268 21a2 2 0 0 0 1.727 1H18a2 2 0 0 0 2-2V7l-5-5H6a2 2 0 0 0-2 2v3"/><path d="m9 18-1.5-1.5"/><circle cx="5" cy="14" r="3"/>"#;
const CHECK: &str = r#"<path d="M20 6 9 17l-5-5"/>"#;
const CLOCK: &str = r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>"#;
const FILE_WARNING: &str = r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#;
const REFRESH_CW: &str = r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#;

struct Photo {
    name: &'static str,
    metadata: &'static str,
    alt: &'static str,
    url: &'static str,
    bytes: &'static [u8],
}

const PHOTOS: [Photo; 3] = [
    Photo {
        name: "workspace.png",
        metadata: "PNG · 820 KB",
        alt: "Workspace",
        url: "https://images.unsplash.com/photo-1497366754035-f200968a6e72?w=900&auto=format&fit=crop&q=80",
        bytes: include_bytes!("../images/attachment/workspace.webp"),
    },
    Photo {
        name: "desk-reference.jpg",
        metadata: "JPG · 1.1 MB",
        alt: "Desk",
        url: "https://images.unsplash.com/photo-1497215728101-856f4ea42174?w=900&auto=format&fit=crop&q=80",
        bytes: include_bytes!("../images/attachment/desk.webp"),
    },
    Photo {
        name: "office-reference.jpg",
        metadata: "JPG · 940 KB",
        alt: "Office",
        url: "https://images.unsplash.com/photo-1497366811353-6870744d04b2?w=900&auto=format&fit=crop&q=80",
        bytes: include_bytes!("../images/attachment/office.webp"),
    },
];

const PREVIEW_TITLE: &str = "research-summary.pdf";
const PREVIEW_LABEL: &str = "Preview research-summary.pdf";
#[cfg(target_arch = "wasm32")]
const PREVIEW_DESCRIPTION: &str = "The attachment trigger fills the card and opens the dialog, while the actions stay independently clickable above it.";

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-attachment-rows.json"))
        .sample("demo", demo())
        .sample("image", image())
        .sample("states", states())
        .sample("sizes", sizes())
        .sample("group", group())
        .sample("trigger", trigger())
        .finish()
}

fn icon(paths: &str) -> Icon {
    Icon::from_document(document(paths), IconLabel::Decorative)
}

fn action(name: &str, paths: &str) -> Button {
    Button::new("")
        .accessible_name(name)
        .size(ButtonSize::IconXs)
        .variant(ButtonVariant::Ghost)
        .icon(ButtonIconPosition::Start, document(paths))
        .on_press(|| {})
}

fn remove(name: &str) -> Button {
    action(&format!("Remove {name}"), X)
}

fn thumbnail(photo: &Photo, class: &str) -> Image {
    Image::from_encoded(photo.bytes)
        .expect("valid bundled WebP preview")
        .alt(photo.alt)
        .class(class)
}

fn photo_card(photo: &Photo) -> Attachment {
    Attachment::new(photo.name)
        .description(photo.metadata)
        .orientation(AttachmentOrientation::Vertical)
        .class("w-30 shrink-0")
        .image(thumbnail(photo, "w-26 h-26"))
}

fn group_row() -> AttachmentGroup {
    AttachmentGroup::new().class("w-full")
}

fn upload(name: &str) -> Attachment {
    Attachment::new(name)
        .class("w-full")
        .state(AttachmentState::Uploading)
        .media(Spinner::new())
        .description("Uploading · 64%")
        .action(action("Cancel upload", X))
}

fn demo() -> View {
    let photos = PHOTOS
        .iter()
        .fold(group_row(), |group, photo| group.child(photo_card(photo)));
    View::new()
        .class("w-full max-w-96 flex flex-col gap-3 py-12")
        .child(photos)
        .child(upload("sales-dashboard.pdf"))
        .child(
            Attachment::new("message-renderer.tsx")
                .class("w-full")
                .icon(icon(FILE_CODE))
                .description("TypeScript · 12 KB")
                .action(remove("message-renderer.tsx")),
        )
}

fn image() -> View {
    let photos = PHOTOS.iter().fold(group_row(), |group, photo| {
        let photo_link = Button::new(format!("Open {}", photo.name)).link_in_new_tab(photo.url);
        group.child(
            photo_card(photo)
                .action(remove(photo.name))
                .trigger(photo_link),
        )
    });
    View::new()
        .class("w-full max-w-96 flex flex-col gap-2 py-12")
        .child(photos)
}

fn states() -> View {
    View::new()
        .class("w-full max-w-96 flex flex-col gap-2 py-12")
        .child(
            Attachment::new("selected-file.pdf")
                .class("w-full")
                .state(AttachmentState::Idle)
                .icon(icon(CLOCK))
                .description("Ready to upload")
                .action(remove("selected-file.pdf")),
        )
        .child(upload("design-system.zip"))
        .child(
            Attachment::new("market-research.pdf")
                .class("w-full")
                .state(AttachmentState::Processing)
                .icon(icon(FILE_TEXT))
                .description("Processing document")
                .action(remove("market-research.pdf")),
        )
        .child(
            Attachment::new("financial-model.xlsx")
                .class("w-full")
                .state(AttachmentState::Error)
                .icon(icon(FILE_WARNING))
                .description("Upload failed. Try again.")
                .action(action("Retry upload", REFRESH_CW))
                .action(remove("financial-model.xlsx")),
        )
        .child(
            Attachment::new("uploaded-report.pdf")
                .class("w-full")
                .state(AttachmentState::Done)
                .icon(icon(CHECK))
                .description("Uploaded · 1.8 MB")
                .action(remove("uploaded-report.pdf")),
        )
}

fn sizes() -> View {
    [
        ("Default attachment", AttachmentSize::Default),
        ("Small attachment", AttachmentSize::Sm),
        ("Extra small attachment", AttachmentSize::Xs),
    ]
    .into_iter()
    .fold(
        View::new().class("w-full max-w-96 flex flex-col gap-3 py-12"),
        |column, (title, size)| {
            column.child(
                Attachment::new(title)
                    .class("w-full")
                    .size(size)
                    .icon(icon(FILE_TEXT))
                    .description("PDF · 2.4 MB"),
            )
        },
    )
}

fn group() -> View {
    let file = |name, meta, glyph| {
        Attachment::new(name)
            .class("w-64 shrink-0")
            .description(meta)
            .icon(icon(glyph))
            .action(remove(name))
    };
    let photos = group_row()
        .child(file("briefing-notes.pdf", "PDF · 1.4 MB", FILE_TEXT))
        .child(
            Attachment::new(PHOTOS[0].name)
                .class("w-64 shrink-0")
                .description(PHOTOS[0].metadata)
                .image(thumbnail(&PHOTOS[0], "w-10 h-10"))
                .action(remove(PHOTOS[0].name)),
        )
        .child(file("customers.csv", "CSV · 18 KB", TABLE))
        .child(file("renderer.tsx", "TSX · 12 KB", FILE_CODE));
    View::new()
        .class("w-full max-w-96 flex flex-col gap-2 py-12")
        .child(photos)
}

fn trigger() -> View {
    let attachment = Attachment::new(PREVIEW_TITLE)
        .class("w-full")
        .description("Open preview dialog")
        .icon(icon(FILE_SEARCH))
        .action(action("Copy link", COPY))
        .action(remove(PREVIEW_TITLE))
        .trigger(Button::new(PREVIEW_LABEL).on_press(|| {}));
    View::new()
        .class("w-full max-w-96 flex flex-col gap-2 py-12")
        .child(attachment)
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_preview() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::dialog::WebDialog;
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};

    thread_local! {
        static DIALOG: RefCell<Option<WebDialog>> = const { RefCell::new(None) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Attachment preview document unavailable"))?;
    let opener = document
        .query_selector("[data-example=trigger] [data-slot=attachment-trigger], .sample-id-trigger [data-slot=attachment-trigger]")?
        .ok_or_else(|| JsValue::from_str("Attachment preview trigger unavailable"))?
        .dyn_into::<web_sys::HtmlElement>()?;
    let dialog = preview_dialog(&document, Some(opener))?;
    DIALOG.with_borrow_mut(|slot| *slot = Some(dialog));
    Ok(())
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_preview_trigger(
    core: &mikui_core::components::Mikui,
) -> Option<mikui_runtime::NodeId> {
    use mikui_runtime::{conversation::ConversationSlot, NodeKind};
    core.tree().nodes().find_map(|node| {
        (node.class.conversation() == Some(ConversationSlot::AttachmentTrigger)
            && matches!(&node.kind, NodeKind::Button(props) if props.label == PREVIEW_LABEL))
        .then_some(node.id)
    })
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn mount_canvas_preview(
    handle: &mikui_web::canvas::CanvasHandle,
    trigger: mikui_runtime::NodeId,
) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Attachment preview document unavailable"))?;
    handle
        .attach_browser_dialog(trigger, preview_dialog(&document, None)?)
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

#[cfg(target_arch = "wasm32")]
fn preview_dialog(
    document: &web_sys::Document,
    opener: Option<web_sys::HtmlElement>,
) -> Result<mikui_web::dialog::WebDialog, wasm_bindgen::JsValue> {
    use mikui_core::overlay::OverlayStack;
    use mikui_web::dialog::{WebDialog, WebDialogLayer};
    use std::{cell::RefCell, rc::Rc};

    let mut next = 1;
    let layer = WebDialogLayer::new(
        document,
        Rc::new(RefCell::new(OverlayStack::default())),
        move |_| {
            let id = mikui_runtime::NodeId::from_raw(next, 0);
            next += 1;
            id
        },
    )?;
    let dialog = WebDialog::new(
        &layer,
        PREVIEW_TITLE,
        Some(PREVIEW_DESCRIPTION),
        document.create_element("div")?,
        opener,
    )?;
    dialog.set_scrim(mikui_web::dialog::Scrim::FLOATING_PANEL)?;
    Ok(dialog)
}
