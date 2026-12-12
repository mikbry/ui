#!/usr/bin/env python3
"""Audit this proof's exact selectors and callback encodings using the local SDK.

Extends the opt-in #556 reader locally for NSRange and two explicit pointer
types. Generated aliases are audit artifacts, never runtime bindings.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "crates/native/tools/ffi"))
import generate as g


class TextClang(g.Clang):
    def kind(self, cursor):
        kind = super().kind(cursor)
        if kind == "ObjCProtocolDecl" and self.spelling(cursor) in ("NSTextInputClient", "NSObject"):
            return "ObjCInterfaceDecl"
        return kind

    def lower(self, original):
        ty = self.getCanonicalType(original)
        kind = self.string(self.getTypeKindSpelling(ty.kind))
        if kind == "Record" and self.spelling(self.getTypeDeclaration(ty)) == "_NSRange":
            fields = [(self.spelling(f), self.lower(self.getCursorType(f))["rust"],
                       self.Cursor_getOffsetOfField(f)) for f in self.children(self.getTypeDeclaration(ty))
                      if self.kind(f) == "FieldDecl"]
            assert fields == [("location", "usize", 0), ("length", "usize", 64)], fields
            assert (self.Type_getSizeOf(ty), self.Type_getAlignOf(ty)) == (16, 8)
            return {"rust": "NsRange", "size": 16, "align": 8}
        if kind == "Pointer":
            pointee = self.getPointeeType(ty)
            name = self.string(self.getTypeSpelling(self.getCanonicalType(pointee))).removeprefix("const ")
            if name in ("struct _NSRange", "unsigned short"):
                assert (self.Type_getSizeOf(ty), self.Type_getAlignOf(ty)) == (8, 8)
                prefix = "*const " if self.isConstQualifiedType(pointee) else "*mut "
                return {"rust": prefix + self.lower(pointee)["rust"], "size": 8, "align": 8}
        return super().lower(original)


# Alias, declaring owner, selector, result, argument types, class/instance kind.
METHODS = [
    ("Insert", "NSTextInputClient", "insertText:replacementRange:", "()", ["Id", "NsRange"], "-"),
    ("Mark", "NSTextInputClient", "setMarkedText:selectedRange:replacementRange:", "()", ["Id", "NsRange", "NsRange"], "-"),
    ("Unmark", "NSTextInputClient", "unmarkText", "()", [], "-"),
    ("Selected", "NSTextInputClient", "selectedRange", "NsRange", [], "-"),
    ("Marked", "NSTextInputClient", "markedRange", "NsRange", [], "-"),
    ("HasMarked", "NSTextInputClient", "hasMarkedText", "BOOL", [], "-"),
    ("Substring", "NSTextInputClient", "attributedSubstringForProposedRange:actualRange:", "Id", ["NsRange", "*mut NsRange"], "-"),
    ("Attributes", "NSTextInputClient", "validAttributesForMarkedText", "Id", [], "-"),
    ("Candidate", "NSTextInputClient", "firstRectForCharacterRange:actualRange:", "Rect", ["NsRange", "*mut NsRange"], "-"),
    ("Index", "NSTextInputClient", "characterIndexForPoint:", "usize", ["Point"], "-"),
    ("Command", "NSTextInputClient", "doCommandBySelector:", "()", ["Sel"], "-"),
    ("Accepts", "NSResponder", "acceptsFirstResponder", "BOOL", [], "-"),
    ("Become", "NSResponder", "becomeFirstResponder", "BOOL", [], "-"),
    ("Resign", "NSResponder", "resignFirstResponder", "BOOL", [], "-"),
    ("Flipped", "NSView", "isFlipped", "BOOL", [], "-"),
    ("InputContext", "NSView", "inputContext", "Id", [], "-"),
    ("KeyDown", "NSResponder", "keyDown:", "()", ["Id"], "-"),
    ("Interpret", "NSResponder", "interpretKeyEvents:", "()", ["Id"], "-"),
    ("ContextInit", "NSTextInputContext", "initWithClient:", "Id", ["Id"], "-"),
    ("ContextClient", "NSTextInputContext", "client", "Id", [], "-"),
    ("Activate", "NSTextInputContext", "activate", "()", [], "-"),
    ("Deactivate", "NSTextInputContext", "deactivate", "()", [], "-"),
    ("Discard", "NSTextInputContext", "discardMarkedText", "()", [], "-"),
    ("Invalidate", "NSTextInputContext", "invalidateCharacterCoordinates", "()", [], "-"),
    ("ToWindow", "NSView", "convertRect:toView:", "Rect", ["Rect", "Id"], "-"),
    ("FromWindow", "NSView", "convertRect:fromView:", "Rect", ["Rect", "Id"], "-"),
    ("ToScreen", "NSWindow", "convertRectToScreen:", "Rect", ["Rect"], "-"),
    ("FromScreen", "NSWindow", "convertRectFromScreen:", "Rect", ["Rect"], "-"),
    ("Focus", "NSWindow", "makeFirstResponder:", "BOOL", ["Id"], "-"),
    ("Responder", "NSWindow", "firstResponder", "Id", [], "-"),
    ("Characters", "NSString", "getCharacters:range:", "()", ["*mut u16", "NsRange"], "-"),
    ("String", "NSString", "stringWithCharacters:length:", "Id", ["*const u16", "usize"], "+"),
    ("Length", "NSString", "length", "usize", [], "-"),
    ("AttributedInit", "NSAttributedString", "initWithString:", "Id", ["Id"], "-"),
    ("AttributedString", "NSAttributedString", "string", "Id", [], "-"),
    ("Kind", "NSObject", "isKindOfClass:", "BOOL", ["Id"], "-"),
    ("Retain", "NSObject", "retain", "Id", [], "-"),
    ("Autorelease", "NSObject", "autorelease", "Id", [], "-"),
    ("Release", "NSObject", "release", "()", [], "-"),
    ("Modifiers", "NSEvent", "modifierFlags", "usize", [], "-"),
    ("KeyEvent", "NSEvent", "keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:", "Id", ["usize", "Point", "usize", "f64", "isize", "Id", "Id", "Id", "BOOL", "u16"], "+"),
    ("Array", "NSArray", "array", "Id", [], "+"),
    ("ArrayObject", "NSArray", "arrayWithObject:", "Id", ["Id"], "+"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sdk", type=Path, default=Path(os.environ.get(
        "SDKROOT", "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk")))
    args = parser.parse_args()
    toolchain = Path("/Library/Developer/CommandLineTools/usr")
    clang = TextClang(toolchain / "lib/libclang.dylib")
    selection = [dict(name=n, **{"class": c}, selector=s, kind=k) for n, c, s, _, _, k in METHODS]
    data = {a: clang.extract(ROOT / "crates/native/tools/ffi/appkit.h", args.sdk, a, selection)
            for a in g.TARGETS}
    source = (ROOT / "examples/appkit-surface-probe/src/appkit/text_input.rs").read_text()
    callbacks = re.findall(r'\(\s*c"([^"]+)",\s*\w+ as \*const \(\),\s*(c"[^"]+"|b),?\s*\)', source)
    assert len(callbacks) == 17, callbacks
    for arch, methods in data.items():
        lower = lambda v: ("bool" if arch == "aarch64" else "i8") if v == "BOOL" else v
        for actual, (_, _, _, result, params, _) in zip(methods, METHODS):
            assert actual["result"]["rust"] == lower(result), actual
            assert [v["rust"] for v in actual["arguments"]] == list(map(lower, params)), actual
            assert actual["entry"] == ("objc_msgSend_stret" if arch == "x86_64" and result == "Rect" else "objc_msgSend"), actual
        by_selector = {m["selector"]: m for m in methods}
        for selector, encoding in callbacks:
            expected = ("B@:" if arch == "aarch64" else "c@:") if encoding == "b" else encoding[2:-1]
            actual = re.sub(r"\d+", "", by_selector[selector]["encoding"])
            assert actual == expected, (arch, selector, expected, actual)
        subprocess.run([str(toolchain / "bin/clang"), "-target", g.TARGETS[arch], "-isysroot", str(args.sdk),
                        "-x", "objective-c", "-fno-objc-arc", "-fsyntax-only", "-Werror",
                        str(Path(__file__).with_name("text_runtime_audit.m"))], check=True)
    headers = ["usr/include/objc/runtime.h", "usr/include/objc/message.h"]
    headers += ["System/Library/Frameworks/AppKit.framework/Headers/" + name for name in
                ["NSTextInputClient.h", "NSTextInputContext.h", "NSResponder.h", "NSView.h", "NSWindow.h"]]
    evidence = {"sdk_version": json.loads((args.sdk / "SDKSettings.json").read_text())["Version"],
                "headers_sha256": {h: hashlib.sha256((args.sdk / h).read_bytes()).hexdigest() for h in headers},
                "callbacks": callbacks, "methods": data}
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "abi.json").write_text(json.dumps(evidence, indent=2) + "\n")
    (args.out / "bindings.rs").write_text('#[repr(C)]\npub struct NsRange { pub location: usize, pub length: usize }\n' + g.render(data))
    print(f"SDK {evidence['sdk_version']}: {len(METHODS)} signatures, 17 installed callback encodings, NSRange and runtime C ABI passed on arm64 and x86_64")


if __name__ == "__main__":
    main()
