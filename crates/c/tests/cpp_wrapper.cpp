// Compile and run against the generated header and built library; see
// bindings/README.md. Exercises `bindings/cpp/mikui.hpp`'s `App` end to
// end, including the registerCallback/fireAction round trip that the
// pre-#562 trampoline never actually wired up (a registered callback
// could never fire — this test is the regression guard for that fix).
#include "../../../bindings/cpp/mikui.hpp"

#include <cassert>
#include <string>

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

    return 0;
}
