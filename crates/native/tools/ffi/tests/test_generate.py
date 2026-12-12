"""Run explicitly: python3 -m unittest discover -s crates/native/tools/ffi/tests -v."""

import json
import os
from pathlib import Path
import sys
import subprocess
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import generate as g


def method(name, selector, kind="-"):
    return {"name": name, "class": "Fixture", "kind": kind, "selector": selector}


class GeneratorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sdk = Path(os.environ.get("SDKROOT") or g.xcrun("--sdk", "macosx", "--show-sdk-path"))
        cls.library = os.environ.get("LIBCLANG_PATH") or Path(g.xcrun("--find", "clang")).parent.parent / "lib/libclang.dylib"
        cls.clang = g.Clang(cls.library)
        cls.fixtures = Path(__file__).with_name("fixtures")

    def extract(self, methods, arch="aarch64", fixture="subset.h"):
        return self.clang.extract((self.fixtures / fixture).resolve(), self.sdk, arch, methods)

    def test_geometry_bool_enum_and_category_on_both_targets(self):
        methods = [method("Enabled", "enabled"), method("Convert", "convert:"),
                   method("PointResult", "point"), method("Resize", "resize:"),
                   method("Event", "event:number:code:pressure:time:mask:"),
                   method("Create", "create:action:", "+"), method("Finish", "finish")]
        metadata = {arch: self.extract(methods, arch) for arch in g.TARGETS}
        for arch, data in metadata.items():
            self.assertEqual(data[0]["result"], {"rust": "bool" if arch == "aarch64" else "i8", "size": 1, "align": 1})
            self.assertEqual(data[1]["result"]["size"], 32)
            self.assertEqual(data[1]["result"]["align"], 8)
            self.assertEqual(data[1]["result"]["fields"], [
                {"name": "origin", "rust": "Point", "offset_bits": 0},
                {"name": "size", "rust": "Size", "offset_bits": 128}])
            self.assertEqual(data[1]["entry"], "objc_msgSend" if arch == "aarch64" else "objc_msgSend_stret")
            self.assertEqual(data[2]["entry"], "objc_msgSend")
            self.assertEqual(data[2]["result"]["size"], 16)
            self.assertEqual(data[3]["arguments"][0]["rust"], "Size")
            self.assertEqual([p["rust"] for p in data[4]["arguments"]], ["usize", "isize", "u16", "f32", "f64", "u64"])
            self.assertEqual([p["rust"] for p in data[5]["arguments"]], ["*const std::ffi::c_char", "Sel"])
            self.assertEqual(data[6]["result"]["rust"], "()")
            self.assertTrue(all(m["encoding"] for m in data))
        rust = g.render(metadata)
        self.assertIn('fn(*mut Rect, Id, Sel, Rect) -> ();', rust)
        self.assertIn('fn(Id, Sel, Rect) -> Rect;', rust)
        self.assertEqual(metadata, {arch: self.extract(methods, arch) for arch in g.TARGETS})
        differences = g.compare(metadata)
        self.assertEqual(set(differences[0]["differences"]), {"result", "encoding"})
        self.assertEqual(set(differences[1]["differences"]), {"entry"})
        self.assertEqual(differences[2]["differences"], {})

    def test_unsupported_types_have_context(self):
        for selector, message in [("variadic:", "variadic"), ("block:", "unsupported type"),
                                  ("function:", "unsupported pointer"), ("pointer:", "unsupported pointer"),
                                  ("extended", "unsupported type"), ("unknown", "unsupported record")]:
            with self.subTest(selector=selector):
                with self.assertRaisesRegex(g.Unsupported, "aarch64: Fixture -" + selector + ".*" + message):
                    self.extract([method("Rejected", selector)])

    def test_missing_and_wrong_method_kind(self):
        for selector, kind in [("absent", "-"), ("enabled", "+")]:
            with self.assertRaisesRegex(g.Unsupported, "missing direct method"):
                self.extract([method("Missing", selector, kind)])

    def test_layout_and_duplicate_fail_closed(self):
        with self.assertRaisesRegex(g.Unsupported, "unsupported layout for CGRect"):
            self.extract([method("BadRect", "rect")], fixture="bad-layout.h")
        with self.assertRaisesRegex(g.Unsupported, "ambiguous duplicate"):
            self.extract([method("Finish", "finish")], fixture="duplicate.h")

    def test_invalid_allowlists(self):
        entry = method("Enabled", "enabled")
        cases = [[], {}, [entry, entry], [dict(entry, name="type")],
                 [dict(entry, name="Rect")], [dict(entry, kind="?")],
                 [dict(entry, name="Self")],
                 [dict(entry, selector="injected\ntext")], [dict(entry, extra="field")]]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "methods.json"
            for value in cases:
                with self.subTest(value=value):
                    path.write_text(json.dumps(value))
                    with self.assertRaises(g.Unsupported):
                        g.load_methods(path)

    def test_parse_error_is_fatal(self):
        with tempfile.TemporaryDirectory() as directory:
            header = Path(directory) / "broken.h"
            header.write_text("#error intentional fixture parse failure\n")
            with self.assertRaisesRegex(g.Unsupported, "header parse error: intentional fixture"):
                self.clang.extract(header, self.sdk, "aarch64", [method("Missing", "missing")])

    def test_cli_reproducible_and_failure_does_not_publish(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            allowlist = root / "methods.json"
            allowlist.write_text(json.dumps([method("Convert", "convert:")]))
            command = [sys.executable, str(Path(g.__file__)), "--header", str(self.fixtures / "subset.h"),
                       "--sdk", str(self.sdk), "--libclang", str(self.library), "--allowlist", str(allowlist)]
            for name in ("one", "two"):
                subprocess.run(command + ["--out", str(root / name)], check=True, capture_output=True)
            for name in ("bindings.rs", "abi.json", "abi-diff.json"):
                first = (root / "one" / name).read_bytes()
                self.assertEqual(first, (root / "two" / name).read_bytes())
                self.assertNotIn(os.fsencode(root), first)
            allowlist.write_text(json.dumps([method("Rejected", "block:")]))
            result = subprocess.run(command + ["--out", str(root / "failed")], capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn("Fixture -block:", result.stderr)
            self.assertNotIn("Traceback", result.stderr)
            self.assertFalse((root / "failed").exists())
            allowlist.write_text("{")
            result = subprocess.run(command + ["--out", str(root / "failed")], capture_output=True, text=True)
            self.assertEqual(result.returncode, 1)
            self.assertIn("invalid allowlist JSON", result.stderr)
            self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    unittest.main()
