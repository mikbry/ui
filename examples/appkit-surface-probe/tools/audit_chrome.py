#!/usr/bin/env python3
"""Check the controlled chrome proof against the installed public SDK, both ABIs."""
import argparse
import hashlib
import json
import re
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "crates/native/tools/ffi"))
import generate as g

class ChromeClang(g.Clang):
    def kind(self, cursor):
        kind = super().kind(cursor)
        if kind == "ObjCProtocolDecl" and self.spelling(cursor) == "NSObject":
            return "ObjCInterfaceDecl"
        return kind

    def lower(self, original):
        ty = self.getCanonicalType(original)
        kind = self.string(self.getTypeKindSpelling(ty.kind))
        name = self.spelling(self.getTypeDeclaration(ty))
        if kind == "Record" and name == "NSOperatingSystemVersion":
            # Validate the SDK version argument as three native signed words.
            fields = [(self.spelling(f), self.lower(self.getCursorType(f))["rust"], self.Cursor_getOffsetOfField(f))
                      for f in self.children(self.getTypeDeclaration(ty)) if self.kind(f) == "FieldDecl"]
            if fields == [("majorVersion", "isize", 0), ("minorVersion", "isize", 64), ("patchVersion", "isize", 128)]:
                assert (self.Type_getSizeOf(ty), self.Type_getAlignOf(ty)) == (24, 8)
                return {"rust": "Version", "size": 24, "align": 8}
        if kind == "Pointer" and self.string(self.getTypeSpelling(ty)) == "struct CGColor *":
            assert (self.Type_getSizeOf(ty), self.Type_getAlignOf(ty)) == (8, 8)
            return {"rust": "Id", "size": 8, "align": 8}
        return super().lower(original)

# Declaring owner, selector, result, exact explicit arguments, kind.
METHODS = [
    ("NSApplication", "isActive", "BOOL", [], "-"),
    ("NSWindow", "isKeyWindow", "BOOL", [], "-"),
    ("NSWindow", "isVisible", "BOOL", [], "-"),
    ("NSWindow", "occlusionState", "usize", [], "-"),
    ("NSObject", "respondsToSelector:", "BOOL", ["Sel"], "-"),
    ("NSObject", "instancesRespondToSelector:", "BOOL", ["Sel"], "+"),
    ("NSObject", "retain", "Id", [], "-"), ("NSObject", "release", "()", [], "-"),
    ("NSProcessInfo", "processInfo", "Id", [], "+"),
    ("NSProcessInfo", "isOperatingSystemAtLeastVersion:", "BOOL", ["Version"], "-"),
    ("NSWindow", "styleMask", "usize", [], "-"), ("NSWindow", "setStyleMask:", "()", ["usize"], "-"),
    ("NSWindow", "titleVisibility", "isize", [], "-"), ("NSWindow", "setTitleVisibility:", "()", ["isize"], "-"),
    ("NSWindow", "titlebarAppearsTransparent", "BOOL", [], "-"), ("NSWindow", "setTitlebarAppearsTransparent:", "()", ["BOOL"], "-"),
    ("NSWindow", "isOpaque", "BOOL", [], "-"), ("NSWindow", "setOpaque:", "()", ["BOOL"], "-"),
    ("NSWindow", "isMovableByWindowBackground", "BOOL", [], "-"), ("NSWindow", "setMovableByWindowBackground:", "()", ["BOOL"], "-"),
    ("NSWindow", "backgroundColor", "Id", [], "-"), ("NSWindow", "setBackgroundColor:", "()", ["Id"], "-"),
    ("NSWindow", "frame", "Rect", [], "-"), ("NSWindow", "setFrame:display:", "()", ["Rect", "BOOL"], "-"),
    ("NSWindow", "contentLayoutRect", "Rect", [], "-"), ("NSWindow", "contentView", "Id", [], "-"),
    ("NSWindow", "standardWindowButton:", "Id", ["usize"], "-"),
    ("NSWindow", "performWindowDragWithEvent:", "()", ["Id"], "-"),
    ("NSWindow", "windowNumber", "isize", [], "-"), ("NSWindow", "backingScaleFactor", "f64", [], "-"),
    ("NSWindow", "setContentSize:", "()", ["Size"], "-"),
    ("NSView", "initWithFrame:", "Id", ["Rect"], "-"), ("NSView", "setFrame:", "()", ["Rect"], "-"),
    ("NSView", "frame", "Rect", [], "-"), ("NSView", "bounds", "Rect", [], "-"),
    ("NSView", "convertRectToBacking:", "Rect", ["Rect"], "-"),
    ("NSView", "convertRect:fromView:", "Rect", ["Rect", "Id"], "-"),
    ("NSView", "addSubview:positioned:relativeTo:", "()", ["Id", "isize", "Id"], "-"),
    ("NSView", "addSubview:", "()", ["Id"], "-"), ("NSView", "removeFromSuperview", "()", [], "-"),
    ("NSView", "subviews", "Id", [], "-"), ("NSView", "superview", "Id", [], "-"), ("NSView", "window", "Id", [], "-"),
    ("NSView", "setAutoresizingMask:", "()", ["usize"], "-"),
    ("NSView", "isHidden", "BOOL", [], "-"), ("NSView", "isHiddenOrHasHiddenAncestor", "BOOL", [], "-"),
    ("NSView", "setHidden:", "()", ["BOOL"], "-"), ("NSView", "hitTest:", "Id", ["Point"], "-"),
    ("NSView", "setWantsLayer:", "()", ["BOOL"], "-"), ("NSView", "layer", "Id", [], "-"),
    ("NSControl", "isEnabled", "BOOL", [], "-"), ("NSButton", "setTitle:", "()", ["Id"], "-"),
    ("NSVisualEffectView", "material", "isize", [], "-"), ("NSVisualEffectView", "setMaterial:", "()", ["isize"], "-"),
    ("NSVisualEffectView", "blendingMode", "isize", [], "-"), ("NSVisualEffectView", "setBlendingMode:", "()", ["isize"], "-"),
    ("NSVisualEffectView", "state", "isize", [], "-"), ("NSVisualEffectView", "setState:", "()", ["isize"], "-"),
    ("NSWorkspace", "sharedWorkspace", "Id", [], "+"),
    ("NSWorkspace", "accessibilityDisplayShouldReduceTransparency", "BOOL", [], "-"),
    ("NSColor", "clearColor", "Id", [], "+"), ("NSColor", "windowBackgroundColor", "Id", [], "+"),
    ("NSColor", "CGColor", "Id", [], "-"), ("CALayer", "setBackgroundColor:", "()", ["Id"], "-"),
    ("CALayer", "setOpaque:", "()", ["BOOL"], "-"),
    ("NSEvent", "type", "usize", [], "-"), ("NSEvent", "clickCount", "isize", [], "-"),
    ("NSEvent", "windowNumber", "isize", [], "-"), ("NSEvent", "locationInWindow", "Point", [], "-"),
]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sdk", type=Path, default=Path("/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk"))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    header = args.out / "chrome.h"
    header.write_text('#import <AppKit/AppKit.h>\n#import <QuartzCore/QuartzCore.h>\n')
    clang = ChromeClang(Path("/Library/Developer/CommandLineTools/usr/lib/libclang.dylib"))
    selection = [dict(name=f"Chrome{i}", **{"class": c}, selector=s, kind=k) for i, (c,s,_,_,k) in enumerate(METHODS)]
    data = {a: clang.extract(header, args.sdk, a, selection) for a in g.TARGETS}
    for arch, methods in data.items():
        lower = lambda v: ("bool" if arch == "aarch64" else "i8") if v == "BOOL" else v
        for actual, (_,_,result,params,_) in zip(methods, METHODS):
            assert actual["result"]["rust"] == lower(result), actual
            assert [v["rust"] for v in actual["arguments"]] == list(map(lower, params)), actual
            assert actual["entry"] == ("objc_msgSend_stret" if arch == "x86_64" and result == "Rect" else "objc_msgSend"), actual
        subprocess.run(["/Library/Developer/CommandLineTools/usr/bin/clang", "-target", g.TARGETS[arch], "-isysroot", str(args.sdk),
            "-x", "objective-c", "-fno-objc-arc", "-fsyntax-only", "-Werror", str(Path(__file__).with_name("chrome_constants_audit.m"))], check=True)
    effect_header = (args.sdk / "System/Library/Frameworks/AppKit.framework/Headers/NSVisualEffectView.h").read_text()
    minimums = {"Sidebar": (7, "10.11"), "ContentBackground": (18, "10.14")}
    for name, (value, version) in minimums.items():
        assert re.search(r"NSVisualEffectMaterial" + name + r"\s+API_AVAILABLE\(macos\(" + re.escape(version) + r"\)\)\s*=\s*" + str(value), effect_header), name
    headers = ["AppKit/NSWindow.h", "AppKit/NSView.h", "AppKit/NSVisualEffectView.h", "AppKit/NSAccessibility.h", "Foundation/NSProcessInfo.h", "QuartzCore/CALayer.h"]
    hashes = {h: hashlib.sha256((args.sdk / ("System/Library/Frameworks/" + h.replace("/", ".framework/Headers/", 1))).read_bytes()).hexdigest() for h in headers}
    evidence = {"sdk_version": json.loads((args.sdk / "SDKSettings.json").read_text())["Version"], "headers_sha256": hashes, "material_minimums": minimums, "methods": data}
    (args.out / "abi.json").write_text(json.dumps(evidence, indent=2) + "\n")
    (args.out / "bindings.rs").write_text('#[repr(C)]\npub struct Version { pub major: isize, pub minor: isize, pub patch: isize }\n' + g.render(data))
    print(f"SDK {evidence['sdk_version']}: {len(METHODS)} exact chrome/material signatures and constants passed on arm64 and x86_64")

if __name__ == "__main__":
    main()
