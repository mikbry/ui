#include <stdio.h>
#include <stdlib.h>

#include "mikui.h"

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
    mikui_app_text_child(app, header, "Mik/ui C Example",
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

    /* Text field */
    MikuiNodeId field = mikui_app_text_field_child(app, content, "", "you@example.com", "", 0, 0, NULL);
    (void)field; /* found below by selector, not by this handle */

    /* Image: a 2x1 RGBA PNG, decoded to recover its width/height (#320). */
    static const uint8_t tiny_png[] = {
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
        0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x06, 0x00, 0x00, 0x00, 0xF4, 0x22, 0x7F, 0x8A, 0x00, 0x00, 0x00,
        0x0E, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xE0, 0x12, 0x91, 0xFB,
        0x0F, 0xC2, 0x00, 0x08, 0x33, 0x02, 0x77, 0x54, 0x4A, 0xF2, 0x74, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    };
    MikuiNodeId image = mikui_app_image_child_from_bytes(
        app, content, tiny_png, sizeof(tiny_png), MIKUI_IMAGE_FIT_COVER, "rounded-lg");
    (void)image;

    /* Selector-based interaction driver (#592): find and drive nodes by
     * label/placeholder instead of the MikuiNodeId handle this file already
     * has in scope — the same API a CI harness without that handle uses. */
    MikuiSelector primary_by_label = { .kind = MIKUI_SELECTOR_LABEL, .text = "Primary" };
    check_result(mikui_app_press(app, primary_by_label), "mikui_app_press(\"Primary\")");

    MikuiSelector email_field = { .kind = MIKUI_SELECTOR_PLACEHOLDER, .text = "you@example.com" };
    check_result(mikui_app_set_value(app, email_field, "demo@mikui.dev"), "mikui_app_set_value");
    check_result(mikui_app_set_focus(app, email_field), "mikui_app_set_focus");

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
