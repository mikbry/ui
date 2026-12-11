// Compile and run against the generated header and built library; see
// bindings/README.md. Exercises `bindings/cpp/mikui.hpp`'s `App` end to
// end, including:
//   - the registerCallback/fireAction round trip that the pre-#562
//     trampoline never actually wired up (a registered callback could
//     never fire);
//   - a callback that throws: the pre-fix trampoline let the exception
//     unwind across the `extern "C"` boundary into Rust, which aborts the
//     process (Rust cannot catch a foreign exception) — this must instead
//     surface as an ordinary C++ exception at the `fireAction`/`runConsole`
//     call site;
//   - `scrollAreaChild`/`removeNode` (#562 follow-up), previously left
//     without an `App` wrapper at all.
#include "../../../bindings/cpp/mikui.hpp"

#include <cassert>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <vector>

int main() {
    auto app = mikui::createApp();

    auto root = app->root();
    assert(root.valid());

    auto container = app->viewChild(root, "flex-1");
    assert(container.valid());

    auto text = app->textChild(container, "Hello, World!", mikui::TextVariant::Heading1,
                                "text-xl font-bold");
    assert(text.valid());

    int fired = 0;
    auto on_click = app->registerCallback([&fired]() { ++fired; });

    auto button = app->buttonChild(container, "Click me", mikui::ButtonVariant::Primary, "",
                                    on_click);
    assert(button.valid());

    // The button is registered but never pressed through a UI — fire the
    // action directly, the same way `mikui_app_fire_action` documents for
    // test harnesses.
    app->fireAction(on_click);
    assert(fired == 1);

    // A disabled button still accepts an explicit fire (disabled only
    // suppresses UI activation).
    int disabled_fired = 0;
    auto on_disabled = app->registerCallback([&disabled_fired]() { ++disabled_fired; });
    auto disabled_button = app->buttonChild(container, "Disabled", mikui::ButtonVariant::Secondary,
                                             "", on_disabled, /*disabled=*/true);
    assert(disabled_button.valid());
    app->fireAction(on_disabled);
    assert(disabled_fired == 1);

    std::string json = app->snapshotJson();
    assert(json.find("Hello, World!") != std::string::npos);
    assert(json.find("\"disabled\":true") != std::string::npos);

    assert(!mikui::App::version().empty());

    // A callback that throws must not abort the process: the trampoline
    // catches it and `fireAction` rethrows it here, on the C++ side, once
    // the Rust FFI call that invoked it has returned.
    auto on_throw = app->registerCallback(
        []() { throw std::runtime_error("callback blew up"); });
    auto throw_button = app->buttonChild(container, "Throws", mikui::ButtonVariant::Destructive,
                                          "", on_throw);
    assert(throw_button.valid());
    bool caught = false;
    try {
        app->fireAction(on_throw);
    } catch (const std::runtime_error& e) {
        caught = true;
        assert(std::string(e.what()) == "callback blew up");
    }
    assert(caught);

    // The App must still be usable after recovering from a callback
    // exception — the pending-exception slot was cleared, not left stuck.
    app->fireAction(on_click);
    assert(fired == 2);

    // `scrollAreaChild` mirrors `viewChild` exactly, modulo the NodeKind tag
    // a layout engine/renderer dispatches on (#562 follow-up).
    auto scroll_area = app->scrollAreaChild(container);
    assert(scroll_area.valid());
    auto scroll_text = app->textChild(scroll_area, "Inside the scroll area");
    assert(scroll_text.valid());
    std::string scroll_json = app->snapshotJson();
    assert(scroll_json.find("Inside the scroll area") != std::string::npos);

    // `removeNode` removes the node and every descendant, unregistering any
    // action a removed Button held (#83, #562 follow-up).
    int removable_fired = 0;
    auto on_removable = app->registerCallback([&removable_fired]() { ++removable_fired; });
    auto removable_button = app->buttonChild(container, "Remove me", mikui::ButtonVariant::Secondary,
                                              "", on_removable);
    assert(removable_button.valid());
    app->removeNode(removable_button);
    std::string after_removal_json = app->snapshotJson();
    assert(after_removal_json.find("Remove me") == std::string::npos);

    // Removing an already-removed (now stale) node must throw rather than
    // silently succeed.
    bool removal_threw = false;
    try {
        app->removeNode(removable_button);
    } catch (const mikui::MikuiException&) {
        removal_threw = true;
    }
    assert(removal_threw);

    // Selector-based interaction driver (#592): find and drive nodes by
    // label/placeholder instead of the NodeId handle this file already
    // has in scope.
    int save_fired = 0;
    auto on_save = app->registerCallback([&save_fired]() { ++save_fired; });
    auto save_button = app->buttonChild(container, "Save", mikui::ButtonVariant::Primary, "",
                                         on_save);
    assert(save_button.valid());

    auto resolved = app->resolve(mikui::Selector::label("Save"));
    assert(resolved == save_button);
    assert(!app->resolve(mikui::Selector::label("Nope")).valid());

    // Regression: `Selector::raw()` must send a non-NULL `text` even for an
    // empty string — `read_str` (unlike `read_class`) rejects NULL
    // outright, so an earlier `text_.empty() ? nullptr : ...` made
    // `label("")`/`placeholder("")` always fail to resolve, even though an
    // empty label/placeholder is an ordinary value a node can match.
    auto blank_text = app->textChild(container, "", mikui::TextVariant::Body);
    assert(blank_text.valid());
    assert(app->resolve(mikui::Selector::label("")) == blank_text);

    app->press(mikui::Selector::label("Save"));
    assert(save_fired == 1);

    auto field = app->textFieldChild(container, "", "Email");
    assert(field.valid());
    app->setValue(mikui::Selector::placeholder("Email"), "hello@example.com");
    app->setFocus(mikui::Selector::id(field));
    std::string field_json = app->snapshotJson();
    assert(field_json.find("hello@example.com") != std::string::npos);

    // A disabled button rejects press with a MikuiException whose code
    // names why (#592's `MikuiErrorCode` family) — not just message text.
    auto disabled_press_button = app->buttonChild(
        container, "Cancel", mikui::ButtonVariant::Secondary, "", mikui::kNoAction,
        /*disabled=*/true);
    bool press_threw = false;
    try {
        app->press(mikui::Selector::label("Cancel"));
    } catch (const mikui::MikuiException& e) {
        press_threw = true;
        assert(e.code() == MIKUI_NODE_DISABLED);
    }
    assert(press_threw);
    (void)disabled_press_button;

    // `imageChildFromBytes`/`imageChildFromTexture` (#320): a 2x1 RGBA PNG
    // decodes to recover width/height; a texture handle carries its own.
    const std::vector<uint8_t> tiny_png = {
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
        0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0xF4, 0x22, 0x7F, 0x8A, 0x00, 0x00, 0x00,
        0x0E, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xE0, 0x12, 0x91, 0xFB,
        0x0F, 0xC2, 0x00, 0x08, 0x33, 0x02, 0x77, 0x54, 0x4A, 0xF2, 0x74, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    };
    auto image = app->imageChildFromBytes(container, tiny_png, mikui::ImageFit::Cover,
                                           "rounded-lg");
    assert(image.valid());

    auto texture_image = app->imageChildFromTexture(container, /*textureHandle=*/42, 64, 32);
    assert(texture_image.valid());

    std::string image_json = app->snapshotJson();
    assert(image_json.find("\"width\":2") != std::string::npos);
    assert(image_json.find("\"fit\":\"cover\"") != std::string::npos);
    assert(image_json.find("\"width\":64") != std::string::npos);

    // Undecodable bytes must return an invalid NodeId, not throw or abort.
    const std::vector<uint8_t> garbage = {'n', 'o', 't', ' ', 'a', 'n', ' ', 'i', 'm', 'g'};
    assert(!app->imageChildFromBytes(container, garbage).valid());

    return 0;
}
