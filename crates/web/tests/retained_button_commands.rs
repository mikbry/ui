#![cfg(target_arch = "wasm32")]

use mikui_core::components::{
    element_command, icon::glyph, Button, ButtonIconPosition, Form, InputGroup, TextField, View,
};
use mikui_web::{utils::document, DomUpdateError, Mikui};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlButtonElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function install_retained_clipboard() {
    let write;
    const previous = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
        writeText: text => new Promise(resolve => { write = { text, resolve }; })
    }});
    return {
        text: () => write?.text ?? '',
        fulfill: () => write.resolve(),
        restore: () => previous ? Object.defineProperty(navigator, 'clipboard', previous) : delete navigator.clipboard
    };
}")]
extern "C" {
    type Clipboard;
    fn install_retained_clipboard() -> Clipboard;
    #[wasm_bindgen(method)]
    fn text(this: &Clipboard) -> String;
    #[wasm_bindgen(method)]
    fn fulfill(this: &Clipboard);
    #[wasm_bindgen(method)]
    fn restore(this: &Clipboard);
}

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

#[wasm_bindgen_test]
fn retained_submit_joins_the_live_form_and_obeys_native_validation() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let mount = app
        .child(Form::new(View::new()).on_submit(move || counter.set(counter.get() + 1)))
        .mount()
        .unwrap();
    let body = {
        let tree = mount.tree();
        let form = tree.get(tree.root()).unwrap().children[0];
        tree.get(form).unwrap().children[0]
    };
    mount
        .insert_child(
            body,
            None,
            TextField::new("").required(true).accessible_name("Email"),
        )
        .unwrap();
    mount
        .insert_child(body, None, Button::new("Submit").submit())
        .unwrap();
    let submit: HtmlButtonElement = mount
        .root()
        .query_selector("form button[type=submit]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let editor: HtmlInputElement = mount
        .root()
        .query_selector("form input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert_eq!(editor.get_attribute("aria-label").as_deref(), Some("Email"));

    submit.click();
    assert_eq!(calls.get(), 0);
    editor.set_value("valid");
    submit.click();
    assert_eq!(calls.get(), 1);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn retained_insertion_rejects_a_nested_form_scope_atomically() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Button::new("Existing")))
        .mount()
        .unwrap();
    let parent = mount.tree().get(mount.tree().root()).unwrap().children[0];
    let original = mount.tree().get(parent).unwrap().children.clone();
    assert!(matches!(
        mount.insert_child(
            parent,
            None,
            View::new().child(Form::new(Button::new("Submit").submit()))
        ),
        Err(DomUpdateError::UnsupportedInsertion)
    ));
    assert_eq!(mount.tree().get(parent).unwrap().children, original);
    assert_eq!(mount.root().text_content().as_deref(), Some("Existing"));
    assert!(mount.root().query_selector("form").unwrap().is_none());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn retained_disabled_scope_covers_controls_inserted_later() {
    let (host, app) = host_app();
    let mount = app.child(View::new()).mount().unwrap();
    let parent = mount.tree().get(mount.tree().root()).unwrap().children[0];
    let group = mount
        .insert_child(
            parent,
            None,
            InputGroup::new(TextField::new("")).disabled(true),
        )
        .unwrap();
    let row = mount.tree().get(group).unwrap().children[0];
    let counter = Rc::new(Cell::new(0));
    let clicks = counter.clone();
    let button = mount
        .insert_child(
            row,
            None,
            Button::new("Clear").on_press(move || clicks.set(clicks.get() + 1)),
        )
        .unwrap();
    assert!(mount.tree().inherits_disabled(button));
    let clear: HtmlButtonElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert!(clear.disabled());
    clear.click();
    assert_eq!(counter.get(), 0);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
async fn retained_feedback_buttons_rebind_their_owners_and_keep_both_icons() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(TextField::new("existing editor")))
        .mount()
        .unwrap();
    let parent = mount.tree().get(mount.tree().root()).unwrap().children[0];
    let idle = glyph::chevron_document(false);
    let active = glyph::check_document();
    let inserted = mount
        .insert_child(
            parent,
            None,
            View::new()
                .child(
                    Button::new("Favorite")
                        .toggle_pressed(true)
                        .icon(ButtonIconPosition::Start, idle.clone())
                        .feedback_icon(ButtonIconPosition::Start, active.clone()),
                )
                .child(
                    Button::new("Copy")
                        .copy_text("https://example.com/retained")
                        .icon(ButtonIconPosition::Start, idle)
                        .feedback_icon(ButtonIconPosition::Start, active),
                ),
        )
        .unwrap();
    {
        let tree = mount.tree();
        let ids = &tree.get(inserted).unwrap().children;
        for &id in ids {
            assert_eq!(
                tree.binding::<element_command::ElementCommand>(id)
                    .unwrap()
                    .owner,
                id
            );
        }
        assert_eq!(
            tree.presentation::<element_command::ButtonState>(ids[0])
                .unwrap()
                .controls,
            ids[0]
        );
    }
    let button = |selector| -> HtmlButtonElement {
        mount
            .root()
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    };
    let favorite = button("button[aria-pressed=true]");
    let copy = button("button[data-copied=false]");
    let icon = |button: &HtmlButtonElement| {
        button
            .query_selector("[data-icon]")
            .unwrap()
            .unwrap()
            .outer_html()
    };
    let pressed_icon = icon(&favorite);
    let resting_icon = icon(&copy);
    assert_ne!(pressed_icon, resting_icon);
    favorite.focus().unwrap();
    favorite.click();
    assert_eq!(
        favorite.get_attribute("aria-pressed").as_deref(),
        Some("false")
    );
    assert_eq!(icon(&favorite), resting_icon);
    assert!(favorite.matches(":focus").unwrap());
    favorite.click();
    assert_eq!(icon(&favorite), pressed_icon);

    let clipboard = install_retained_clipboard();
    copy.click();
    assert_eq!(clipboard.text(), "https://example.com/retained");
    assert_eq!(copy.get_attribute("data-copied").as_deref(), Some("false"));
    clipboard.fulfill();
    let frame = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .request_animation_frame(&resolve)
            .unwrap();
    });
    JsFuture::from(frame).await.unwrap();
    clipboard.restore();
    assert_eq!(copy.get_attribute("data-copied").as_deref(), Some("true"));
    assert_eq!(icon(&copy), pressed_icon);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn an_icon_that_keeps_the_text_s_padding_is_still_swapped_for_its_feedback() {
    let (host, app) = host_app();
    let mount = app.child(View::new()).mount().unwrap();
    let parent = mount.tree().get(mount.tree().root()).unwrap().children[0];
    mount
        .insert_child(
            parent,
            None,
            Button::new("Favorite")
                .toggle_pressed(false)
                .icon(ButtonIconPosition::Start, glyph::chevron_document(false))
                .feedback_icon(ButtonIconPosition::Start, glyph::check_document())
                .keep_text_padding(),
        )
        .unwrap();
    let button: HtmlButtonElement = mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let icon = || {
        button
            .query_selector("[data-button-icon=inline-start]")
            .unwrap()
            .unwrap()
            .outer_html()
    };
    let resting = icon();
    button.click();
    assert_ne!(icon(), resting);
    button.click();
    assert_eq!(icon(), resting);
    drop(mount);
    host.remove();
}
