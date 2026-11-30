#include <stdio.h>
#include <stdlib.h>

#include "mikui_c.h"

static const MikuiActionId NO_CALLBACK = { UINT32_MAX, UINT32_MAX };

static void on_primary_click(void* user_data) {
    (void)user_data;
    printf("Primary clicked\n");
}

static void check_result(MikuiResult result, const char* operation) {
    if (result.code != MIKUI_SUCCESS) {
        fprintf(stderr, "Error in %s: %s (code: %d)\n",
                operation,
                result.message ? result.message : "Unknown error",
                result.code);
        if (result.message) {
            mikui_free_error_message((char*)result.message);
        }
        exit(1);
    }
}

int main(void) {
    printf("mikui C Example - Version: %s\n", mikui_version());

    MikuiApp* app = mikui_app_new();
    if (!app) {
        fprintf(stderr, "Failed to create mikui application\n");
        return 1;
    }

    MikuiNodeId root = mikui_app_root(app);

    /* Header */
    MikuiNodeId header = mikui_app_view_child(app, root, "border-b");
    mikui_app_text_child(app, header, "miklabs/ui C Example",
                        MIKUI_TEXT_HEADING_2,
                        "text-xl font-semibold");
    mikui_app_text_child(app, header, "C bindings for mikui",
                        MIKUI_TEXT_CAPTION,
                        "text-sm text-muted-foreground");

    /* Main content */
    MikuiNodeId content = mikui_app_view_child(app, root, "flex-1");
    MikuiNodeId hero = mikui_app_view_child(app, content, "text-center mb-12");
    mikui_app_text_child(app, hero, "mikui C Bindings Demo",
                        MIKUI_TEXT_HEADING_1,
                        "text-4xl font-bold tracking-tight text-foreground mb-4");
    mikui_app_text_child(app, hero, "Cross-platform UI library accessible from C",
                        MIKUI_TEXT_CAPTION,
                        "text-xl text-muted-foreground");

    /* Button showcase */
    MikuiActionId on_click = mikui_app_register_callback(app, on_primary_click, NULL);
    MikuiNodeId button_row = mikui_app_view_child(app, content, "flex flex-wrap gap-4");
    mikui_app_button_child(app, button_row, "Primary", MIKUI_BUTTON_PRIMARY, "", on_click);
    mikui_app_button_child(app, button_row, "Secondary", MIKUI_BUTTON_SECONDARY, "", NO_CALLBACK);
    mikui_app_button_child(app, button_row, "Destructive", MIKUI_BUTTON_DESTRUCTIVE, "", NO_CALLBACK);
    mikui_app_button_child(app, button_row, "Outline", MIKUI_BUTTON_OUTLINE, "", NO_CALLBACK);
    mikui_app_button_child(app, button_row, "Ghost", MIKUI_BUTTON_GHOST, "", NO_CALLBACK);
    mikui_app_button_child_with_disabled(app, button_row, "Disabled", MIKUI_BUTTON_SECONDARY, "", NO_CALLBACK, 1);

    /* Run */
    printf("Starting mikui application...\n");
    MikuiResult result = mikui_app_run_console(app);
    if (result.code != MIKUI_SUCCESS) {
        fprintf(stderr, "Application run failed: %s (code: %d)\n",
                result.message ? result.message : "Unknown error", result.code);
        if (result.message) {
            mikui_free_error_message((char*)result.message);
        }
    }

    mikui_app_free(app);
    printf("mikui C Example completed successfully!\n");
    return 0;
}

/* Silence unused-helper warning */
static void __mikui_unused_check_result_anchor(void) { (void)check_result; }
