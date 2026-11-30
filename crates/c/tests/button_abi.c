/* Compile and run against the generated header and built library; see bindings/README.md. */
#include "mikui_c.h"
#include <assert.h>
#include <string.h>

static void increment(void *data) { ++*(int *)data; }

int main(void) {
    MikuiApp *app = mikui_app_new();
    assert(app);
    MikuiNodeId root = mikui_app_root(app);
    int fired = 0;
    MikuiActionId action = mikui_app_register_callback(app, increment, &fired);
    /* Six arguments: old source and binaries keep enabled semantics. */
    MikuiNodeId legacy = mikui_app_button_child(app, root, "legacy", MIKUI_BUTTON_PRIMARY, "", action);
    MikuiNodeId enabled = mikui_app_button_child_with_disabled(app, root, "enabled", MIKUI_BUTTON_PRIMARY, "", action, 0);
    MikuiNodeId disabled = mikui_app_button_child_with_disabled(app, root, "disabled", MIKUI_BUTTON_PRIMARY, "", action, 1);
    MikuiNodeId nonzero = mikui_app_button_child_with_disabled(app, root, "nonzero", MIKUI_BUTTON_PRIMARY, "", action, -1);
    assert(legacy.index != UINT32_MAX && enabled.index != UINT32_MAX);
    assert(disabled.index != UINT32_MAX && nonzero.index != UINT32_MAX);
    char *json = mikui_app_snapshot_json(app);
    assert(json);
    /* The snapshot is deterministic; count both enabled and disabled nodes. */
    const char *cursor = json;
    int active_count = 0, disabled_count = 0;
    while ((cursor = strstr(cursor, "\"disabled\":false"))) { ++active_count; ++cursor; }
    cursor = json;
    while ((cursor = strstr(cursor, "\"disabled\":true"))) { ++disabled_count; ++cursor; }
    assert(active_count == 2 && disabled_count == 2);
    mikui_free_error_message(json);
    /* Disabled controls suppress UI activation, not explicit action calls. */
    MikuiResult result = mikui_app_fire_action(app, action);
    assert(result.code == MIKUI_SUCCESS && fired == 1);
    mikui_app_free(app);
    return 0;
}
