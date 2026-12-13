#!/usr/bin/env python3
"""Compile the actual private native leases and verify rejected lifetime/thread uses.

Only temporary diagnostic copies are written; runtime sources are unchanged.
The adapter and native window owner need no external bindings; omit the WGPU-driving run fixture in
these copies so its real borrow types can be checked without linking WGPU.
"""
import argparse
from pathlib import Path
import subprocess
from validate_text_input import native_rlib

ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "examples/appkit-surface-probe/src"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    attachment = (SOURCE / "appkit/attachment.rs").read_text().split("pub(crate) fn run(", 1)[0]
    appkit = (SOURCE / "appkit.rs").read_text()
    for module in ["attachment", "chrome", "text_input"]:
        location = out / "attachment.rs" if module == "attachment" else SOURCE / f"appkit/{module}.rs"
        appkit = appkit.replace(f'"appkit/{module}.rs"', f'"{location}"')
    (out / "appkit.rs").write_text(appkit)
    entry = '#![allow(dead_code, unused_imports)]\n' + ''.join(
        f'#[path = "{SOURCE / (name + ".rs")}"] mod {name};\n' for name in ["text", "chrome"])
    entry += f'#[path = "{out / "appkit.rs"}"] mod appkit;\nfn main() {{}}\n'
    (out / "entry.rs").write_text(entry)
    cases = [
        ("control", "", None),
        ("surface-before-detach", '''
fn invalid(attachment: &mut Attachment<'_, '_, '_>) {
    let target = attachment.surface_target(attachment.session).unwrap();
    attachment.dispose();
    drop(target);
}
''', "E0502"),
        ("target-before-attachment", '''
fn invalid(host: &Host<'_>) {
    let target = HostView::new(host, 11.);
    let editor = Rc::new(RefCell::new(Editor::new().unwrap()));
    let evidence = Rc::new(Evidence::default());
    let attachment = Attachment::attach(&target, &editor, &evidence, 1).unwrap();
    drop(target);
    drop(attachment);
}
''', "E0505"),
        ("main-thread-only", '''
fn invalid(main: MainThread) {
    std::thread::spawn(move || drop(main));
}
''', "E0277"),
    ]
    native = out / "libmikui_native.rlib"
    subprocess.run(native_rlib(native), check=True)
    for name, code, error in cases:
        (out / "attachment.rs").write_text(attachment + code)
        command = ["rustc", "--edition", "2021", "--emit", "metadata", "--cfg", 'feature="surface"',
                   "--extern", f"mikui_native={native}", str(out / "entry.rs"), "-o", str(out / "check.rmeta")]
        result = subprocess.run(command, capture_output=True, text=True)
        (out / (name + ".log")).write_text(result.stdout + result.stderr)
        if error is None:
            assert result.returncode == 0, result.stderr
        else:
            assert result.returncode != 0 and f"error[{error}]" in result.stderr, result.stderr
        print(f"{name}: {'compiled' if error is None else 'rejected with ' + error}")

if __name__ == "__main__":
    main()
