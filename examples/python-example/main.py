#!/usr/bin/env python3
"""mikui Python Example — handle-based, runtime-backed (Sprint 4)."""

import base64
import glob
import sys

# The maturin venv's site-packages is version-stamped (lib/python3.X);
# glob so the example runs on any supported interpreter (3.9–3.14)
# rather than a single hardcoded minor version.
venv_globs = glob.glob("../../crates/py/.venv/lib/python3.*/site-packages")
if venv_globs:
    sys.path.insert(0, venv_globs[0])
else:
    sys.path.insert(0, "../../target/release")

try:
    import mikui
except ImportError:
    print("Error: mikui module not found.")
    print("Build it with: cd ../../crates/py && maturin develop --release")
    sys.exit(1)


def on_primary():
    print("Primary clicked")


def main():
    print(f"mikui Python Example - Version: {mikui.version()}")

    app = mikui.App()
    root = app.root()

    header = app.view_child(root, "border-b")
    app.text_child(header, "Mik/ui Python Example",
                   mikui.TEXT_HEADING_2, "text-xl font-semibold")
    app.text_child(header, "Python bindings for mikui",
                   mikui.TEXT_CAPTION, "text-sm text-muted-foreground")

    content = app.view_child(root, "flex-1")
    hero = app.view_child(content, "text-center mb-12")
    app.text_child(hero, "mikui Python Bindings Demo",
                   mikui.TEXT_HEADING_1,
                   "text-4xl font-bold tracking-tight text-foreground mb-4")
    app.text_child(hero, "Cross-platform UI library with Pythonic API",
                   mikui.TEXT_CAPTION, "text-xl text-muted-foreground")

    button_row = app.view_child(content, "flex flex-wrap gap-4")
    on_click = app.register_callback(on_primary)
    app.button_child(button_row, "Primary", mikui.BUTTON_PRIMARY, "", on_click)
    app.button_child(button_row, "Secondary", mikui.BUTTON_SECONDARY, "")
    app.button_child(button_row, "Destructive", mikui.BUTTON_DESTRUCTIVE, "")
    app.button_child(button_row, "Outline", mikui.BUTTON_OUTLINE, "")
    app.button_child(button_row, "Ghost", mikui.BUTTON_GHOST, "")
    app.button_child(button_row, "Link", mikui.BUTTON_LINK, "")

    app.text_field_child(content, "", "you@example.com", "")

    # Image (#320): a 2x1 RGBA PNG, base64-encoded here for inlining — a
    # real caller would read an actual image file's bytes instead.
    tiny_png = base64.b64decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAADklEQVR42mPgEpH7D8IACDMCd1RK8nQAAAAASUVORK5CYII="
    )
    app.image_child_from_bytes(content, tiny_png, mikui.IMAGE_FIT_COVER, "rounded-lg")

    # Selector-based interaction driver: find and drive nodes by label/
    # placeholder instead of the handle this file already has in scope —
    # the same API a CI harness without that handle uses.
    app.press(mikui.Selector.label("Primary"))
    app.set_value(mikui.Selector.placeholder("you@example.com"), "demo@mikui.dev")
    app.set_focus(mikui.Selector.placeholder("you@example.com"))

    print(f"Tree size: {app.node_count()} nodes")
    print("Starting mikui application...")
    app.run_console()


if __name__ == "__main__":
    sys.exit(main() or 0)
