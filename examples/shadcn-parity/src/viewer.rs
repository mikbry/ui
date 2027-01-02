//! Single-component scenes for the interactive viewer. Without a selection,
//! the existing capture and measurement pages retain the full fixture.
use mikui_core::components::View;
#[cfg(target_arch = "wasm32")]
use showcase_common as recipes;

#[cfg(target_arch = "wasm32")]
pub(super) fn selected() -> Option<String> {
    let document = web_sys::window()?.document()?;
    document.document_element()?.get_attribute("data-component")
}

/// The examples to show (#1303), or `None` for all of them.
#[cfg(target_arch = "wasm32")]
pub(super) fn rows() -> Option<Vec<String>> {
    let document = web_sys::window()?.document()?;
    let ids = document.document_element()?.get_attribute("data-rows")?;
    Some(ids.split(',').map(str::to_owned).collect())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn scene(id: &str) -> View {
    let view = content(id);
    let direction = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.document_element())
        .and_then(|root| root.get_attribute("dir"));
    match direction.as_deref() {
        Some("rtl") => view.direction(mikui_core::layout::Direction::Rtl),
        Some("ltr") => view.direction(mikui_core::layout::Direction::Ltr),
        _ => view,
    }
}

pub(super) fn content(id: &str) -> View {
    match id {
        "accordion" => return super::viewer_accordion::examples(),
        "alert" => return super::viewer_alert::examples(),
        "alert-dialog" => return super::viewer_alert_dialog::examples(),
        "aspect-ratio" => return super::viewer_aspect_ratio::examples(),
        "attachment" => return super::viewer_attachment::examples(),
        "badge" => return super::viewer_badge::examples(),
        "breadcrumb" => return super::viewer_breadcrumb::examples(),
        "avatar" => return super::viewer_avatar::examples(),
        "bubble" => return super::viewer_bubble::examples(),
        "card" => return super::viewer_card::examples(),
        "calendar" => return super::viewer_calendar::examples(),
        "carousel" => return super::viewer_carousel::examples(),
        "chart" => return super::viewer_chart::examples(),
        "checkbox" => return super::viewer_checkbox::examples(),
        "code-block" => return super::viewer_code_block::examples(),
        "collapsible" => return super::viewer_collapsible::examples(),
        "combobox" => return super::viewer_combobox::examples(),
        "command" => return super::viewer_command::examples(),
        "data-table" => return super::viewer_data_table::examples(),
        "hover-card" => return super::viewer_hover_card::examples(),
        "input" => return super::viewer_input::examples(),
        "input-group" => return super::viewer_input_group::examples(),
        "input-otp" => return super::viewer_input_otp::examples(),
        "item" => return super::viewer_item::examples(),
        "kbd" => return super::viewer_kbd::examples(),
        "label" => return super::viewer_label::examples(),
        "marker" => return super::viewer_marker::examples(),
        "menubar" => return super::viewer_menubar::examples(),
        "message" => return super::viewer_message::examples(),
        "message-scroller" => return super::viewer_message_scroller::examples(),
        "native-select" => return super::viewer_native_select::examples(),
        "navigation-menu" => return super::viewer_navigation_menu::examples(),
        "pagination" => return super::viewer_pagination::examples(),
        "popover" => return super::viewer_popover::examples(),
        "progress" => return super::viewer_progress::examples(),
        "questionnaire" => return super::viewer_questionnaire::examples(),
        "radio-group" => return super::viewer_radio_group::examples(),
        "resizable" => return super::viewer_resizable::examples(),
        "field" => return super::viewer_field::examples(),
        "empty" => return super::viewer_empty::examples(),
        "dropdown-menu" => return super::viewer_dropdown_menu::examples(),
        "drawer" => return super::viewer_drawer::examples(),
        "direction" => return super::viewer_direction::examples(),
        "context-menu" => return super::viewer_context_menu::examples(),
        "dialog" => return super::viewer_dialog::examples(),
        "date-picker" => return super::viewer_date_picker::examples(),
        "scroll-area" => return super::viewer_scroll_area::examples(),
        "scroll-area-specimens" => return super::viewer_scroll_area_specimens::examples(),
        "select" => return super::viewer_select::examples(),
        "badge-specimens" => return super::viewer_badge_specimens::examples(),
        "spinner-specimens" => return super::viewer_spinner_specimens::examples(),
        "button-specimens" => return super::viewer_button_specimens::examples(),
        "select-specimens" => return super::viewer_select_specimens::examples(),
        "select-placed" => return super::viewer_select_specimens::placed_example(),
        "separator" => return super::viewer_separator::examples(),
        "separator-specimens" => return super::viewer_separator_specimens::examples(),
        "sheet" => return super::viewer_sheet::examples(),
        "sidebar" => return super::viewer_sidebar::examples(),
        "skeleton" => return super::viewer_skeleton::examples(),
        "slider" => return super::viewer_slider::examples(),
        "card-specimens" => return super::viewer_card_specimens::examples(),
        "card-placed" => return super::viewer_card_specimens::placed_example(),
        "slider-specimens" => return super::viewer_slider_specimens::examples(),
        "slider-placed" => return super::viewer_slider_specimens::placed_example(),
        "switch" => return super::viewer_switch::examples(),
        "table" => return super::viewer_table::examples(),
        "table-specimens" => return super::viewer_table_specimens::examples(),
        "table-placed" => return super::viewer_table_specimens::placed_example(),
        #[cfg(target_arch = "wasm32")]
        "canvas-focus" => return super::viewer_canvas_focus::examples(),
        #[cfg(target_arch = "wasm32")]
        "text-input" => return super::viewer_text_input::examples(),
        "switch-specimens" => return super::viewer_switch_specimens::examples(),
        "spinner" => return super::viewer_spinner::examples(),
        "tabs" => return super::viewer_tabs::examples(),
        "tabs-specimens" => return super::viewer_tabs_specimens::examples(),
        "tabs-placed" => return super::viewer_tabs_specimens::placed_example(),
        "button" => return super::viewer_button::buttons(),
        _ => {}
    }
    preview(id)
}

#[cfg(not(target_arch = "wasm32"))]
fn preview(id: &str) -> View {
    unreachable!("{id} has no examples")
}

/// The pages without examples of their own.
#[cfg(target_arch = "wasm32")]
fn preview(id: &str) -> View {
    // Both renderers use the same inset and omit legacy capture classes.
    let root = View::new().class("flex flex-col p-6");
    match id {
        // Reuse the standalone fixture rows now exposed by the docs sidebar.
        "toggle" => root.child(recipes::toggles::toggle()),
        "toggle-group" => root.child(recipes::toggles::group()),
        "textarea" => root.child(super::textareas(false)),
        "typography" => root.child(recipes::typography::preview()),
        _ => root.child(mikui_core::components::Text::new(
            "No browser preview available.",
        )),
    }
}
