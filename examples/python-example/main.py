#!/usr/bin/env python3
"""mikui Python Example — handle-based, runtime-backed (Sprint 4)."""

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
    import mikui_py
except ImportError:
    print("Error: mikui_py module not found.")
    print("Build it with: cd ../../crates/py && maturin develop --release")
    sys.exit(1)


def on_primary():
    print("Primary clicked")


def main():
    print(f"mikui Python Example - Version: {mikui_py.version()}")

    app = mikui_py.App()
    root = app.root()

    header = app.view_child(root, "border-b")
    app.text_child(header, "miklabs/ui Python Example",
                   mikui_py.TEXT_HEADING_2, "text-xl font-semibold")
    app.text_child(header, "Python bindings for mikui",
                   mikui_py.TEXT_CAPTION, "text-sm text-muted-foreground")

    content = app.view_child(root, "flex-1")
    hero = app.view_child(content, "text-center mb-12")
    app.text_child(hero, "mikui Python Bindings Demo",
                   mikui_py.TEXT_HEADING_1,
                   "text-4xl font-bold tracking-tight text-foreground mb-4")
    app.text_child(hero, "Cross-platform UI library with Pythonic API",
                   mikui_py.TEXT_CAPTION, "text-xl text-muted-foreground")

    button_row = app.view_child(content, "flex flex-wrap gap-4")
    on_click = app.register_callback(on_primary)
    app.button_child(button_row, "Primary", mikui_py.BUTTON_PRIMARY, "", on_click)
    app.button_child(button_row, "Secondary", mikui_py.BUTTON_SECONDARY, "")
    app.button_child(button_row, "Destructive", mikui_py.BUTTON_DESTRUCTIVE, "")
    app.button_child(button_row, "Outline", mikui_py.BUTTON_OUTLINE, "")
    app.button_child(button_row, "Ghost", mikui_py.BUTTON_GHOST, "")
    app.button_child(button_row, "Link", mikui_py.BUTTON_LINK, "")

    print(f"Tree size: {app.node_count()} nodes")
    print("Starting mikui application...")
    app.run_console()


if __name__ == "__main__":
    sys.exit(main() or 0)
