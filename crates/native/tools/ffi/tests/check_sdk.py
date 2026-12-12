"""Explicit real-SDK check after the narrow fixture tests (requires local SDK)."""

from test_generate import GeneratorTests, g


def main():
    GeneratorTests.setUpClass()
    root = g.Path(__file__).resolve().parents[1]
    methods = g.load_methods(root / "methods.json")
    metadata = {arch: GeneratorTests.clang.extract(root / "appkit.h", GeneratorTests.sdk, arch, methods)
                for arch in g.TARGETS}
    expected = {
        "MenuInit": ("Id", ["Id"]),
        "MenuItemInit": ("Id", ["Id", "Sel", "Id"]),
        "StatusItem": ("Id", ["f64"]),
        "WindowInit": ("Id", ["Rect", "usize", "usize", "BOOL"]),
        "WindowResize": ("()", ["Size"]),
        "WindowLayout": ("Rect", []),
        "WindowVisible": ("BOOL", []),
        "ViewBounds": ("Rect", []),
        "ViewBacking": ("Rect", ["Rect"]),
        "EventPoint": ("Point", []),
        "EventKeyCode": ("u16", []),
        "KeyEvent": ("Id", ["usize", "Point", "usize", "f64", "isize", "Id", "Id", "Id", "BOOL", "u16"]),
        "MouseEvent": ("Id", ["usize", "Point", "usize", "f64", "isize", "Id", "isize", "isize", "f32"]),
        "ApplicationPolicy": ("BOOL", ["isize"]),
        "ApplicationNext": ("Id", ["u64", "Id", "Id", "BOOL"]),
        "StringUtf8": ("Id", ["*const std::ffi::c_char"]),
    }
    for arch, data in metadata.items():
        def lower(value):
            return ("bool" if arch == "aarch64" else "i8") if value == "BOOL" else value
        assert {m["name"] for m in data} == expected.keys()
        for m in data:
            result, arguments = expected[m["name"]]
            assert m["result"]["rust"] == lower(result), m["name"]
            assert [a["rust"] for a in m["arguments"]] == list(map(lower, arguments)), m["name"]
            assert m["entry"] == ("objc_msgSend_stret" if arch == "x86_64" and result == "Rect" else "objc_msgSend")
    print("SDK: 16 owned signatures checked on aarch64 and x86_64; BOOL and rectangle return differences confirmed")


if __name__ == "__main__":
    main()
