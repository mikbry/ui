#!/usr/bin/env python3
"""Fail-closed local SDK audit of the isolated #605 handwritten AppKit calls.

Uses the existing opt-in #556 libclang reader; no generated code is a Cargo input.
Only the exact NSAccessibility/NSObject protocols are admitted in addition to its reader's
direct class/category declarations. There is no inherited-declaration guessing.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(ROOT / "crates/native/tools/ffi"))
import generate as g


class AccessibilityClang(g.Clang):
    def kind(self, cursor):
        kind = super().kind(cursor)
        if kind == "ObjCProtocolDecl" and self.spelling(cursor) in ("NSAccessibility", "NSObject"):
            return "ObjCInterfaceDecl"  # explicit protocol allowlist, same direct-method reader
        return kind


# Alias, exact declaring owner, selector, result, arguments, class/instance kind.
METHODS = [
    ("Alloc", "NSObject", "alloc", "Id", [], "+"),
    ("Init", "NSObject", "init", "Id", [], "-"),
    ("Retain", "NSObject", "retain", "Id", [], "-"),
    ("Release", "NSObject", "release", "()", [], "-"),
    ("Dealloc", "NSObject", "dealloc", "()", [], "-"),
    ("Drain", "NSAutoreleasePool", "drain", "()", [], "-"),
    ("Application", "NSApplication", "sharedApplication", "Id", [], "+"),
    ("WindowInit", "NSWindow", "initWithContentRect:styleMask:backing:defer:",
     "Id", ["Rect", "usize", "usize", "BOOL"], "-"),
    ("WindowReleased", "NSWindow", "setReleasedWhenClosed:", "()", ["BOOL"], "-"),
    ("ContentView", "NSWindow", "setContentView:", "()", ["Id"], "-"),
    ("Close", "NSWindow", "close", "()", [], "-"),
    ("ScreenRect", "NSWindow", "convertRectToScreen:", "Rect", ["Rect"], "-"),
    ("ViewInit", "NSView", "initWithFrame:", "Id", ["Rect"], "-"),
    ("Bounds", "NSView", "bounds", "Rect", [], "-"),
    ("SetBounds", "NSView", "setBounds:", "()", ["Rect"], "-"),
    ("ViewWindow", "NSView", "window", "Id", [], "-"),
    ("Superview", "NSView", "superview", "Id", [], "-"),
    ("ViewRect", "NSView", "convertRect:toView:", "Rect", ["Rect", "Id"], "-"),
    ("Flipped", "NSView", "isFlipped", "BOOL", [], "-"),
    ("HiddenAncestor", "NSView", "isHiddenOrHasHiddenAncestor", "BOOL", [], "-"),
    ("SetHidden", "NSView", "setHidden:", "()", ["BOOL"], "-"),
    ("FrameRotation", "NSView", "frameRotation", "f64", [], "-"),
    ("BoundsRotation", "NSView", "boundsRotation", "f64", [], "-"),
    ("SetFrameRotation", "NSView", "setFrameRotation:", "()", ["f64"], "-"),
    ("AddSubview", "NSView", "addSubview:", "()", ["Id"], "-"),
    ("RemoveSuperview", "NSView", "removeFromSuperview", "()", [], "-"),
    ("BackingScale", "NSWindow", "backingScaleFactor", "f64", [], "-"),
    ("FrameOrigin", "NSWindow", "setFrameOrigin:", "()", ["Point"], "-"),
    ("String", "NSString", "stringWithUTF8String:", "Id", ["*const std::ffi::c_char"], "+"),
    ("Utf8", "NSString", "UTF8String", "*const std::ffi::c_char", [], "-"),
    ("Array", "NSArray", "array", "Id", [], "+"),
    ("ArrayObject", "NSArray", "arrayWithObject:", "Id", ["Id"], "+"),
    ("Count", "NSArray", "count", "usize", [], "-"),
    ("Object", "NSArray", "objectAtIndex:", "Id", ["usize"], "-"),
    ("MutableArray", "NSMutableArray", "arrayWithCapacity:", "Id", ["usize"], "+"),
    ("AddObject", "NSMutableArray", "addObject:", "()", ["Id"], "-"),
    ("AddObserver", "NSNotificationCenter", "addObserver:selector:name:object:",
     "()", ["Id", "Sel", "Id", "Id"], "-"),
    ("RemoveObserver", "NSNotificationCenter", "removeObserver:", "()", ["Id"], "-"),
    ("PostLocal", "NSNotificationCenter", "postNotificationName:object:", "()", ["Id", "Id"], "-"),
    ("NotificationName", "NSNotification", "name", "Id", [], "-"),
    ("NotificationObject", "NSNotification", "object", "Id", [], "-"),
]
for name, getter, ty in [
    ("Element", "isAccessibilityElement", "BOOL"),
    ("Enabled", "isAccessibilityEnabled", "BOOL"),
    ("Focused", "isAccessibilityFocused", "BOOL"),
    ("Role", "accessibilityRole", "Id"),
    ("Label", "accessibilityLabel", "Id"),
    ("Help", "accessibilityHelp", "Id"),
    ("Value", "accessibilityValue", "Id"),
    ("Parent", "accessibilityParent", "Id"),
    ("Children", "accessibilityChildren", "Id"),
    ("Frame", "accessibilityFrame", "Rect"),
]:
    METHODS += [(name, "NSAccessibility", getter, ty, [], "-"),
                ("Set" + name, "NSAccessibility", "setAccessibility" + name + ":", "()", [ty], "-")]
METHODS += [
    ("Press", "NSAccessibility", "accessibilityPerformPress", "BOOL", [], "-"),
    ("Allowed", "NSAccessibility", "isAccessibilitySelectorAllowed:", "BOOL", ["Sel"], "-"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, default=Path(os.environ.get(
        "SDKROOT", "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk")))
    parser.add_argument("--toolchain", type=Path, default=Path("/Library/Developer/CommandLineTools/usr"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    clang = AccessibilityClang(args.toolchain / "lib/libclang.dylib")
    selection = [dict(name=n, **{"class": c}, selector=s, kind=k) for n, c, s, _, _, k in METHODS]
    metadata = {arch: clang.extract(ROOT / "crates/native/tools/ffi/appkit.h", args.sdk, arch, selection)
                for arch in g.TARGETS}
    observer = {arch: clang.extract(Path(__file__).with_name("observer_audit.h"), args.sdk, arch,
                [dict(name="Observe", **{"class": "Mikui605NotificationObserverAudit"},
                      selector="observeNotification:", kind="-")]) for arch in g.TARGETS}
    for data in observer.values():
        method = data[0]
        assert method["result"]["rust"] == "()", method
        assert [a["rust"] for a in method["arguments"]] == ["Id"], method
        assert method["encoding"] == "v24@0:8@16", method
    for arch, data in metadata.items():
        def lower(value):
            return ("bool" if arch == "aarch64" else "i8") if value == "BOOL" else value
        for actual, (_, _, _, result, params, _) in zip(data, METHODS):
            assert actual["result"]["rust"] == lower(result), actual
            assert [a["rust"] for a in actual["arguments"]] == list(map(lower, params)), actual
            assert actual["entry"] == ("objc_msgSend_stret" if arch == "x86_64" and result == "Rect"
                                       else "objc_msgSend"), actual
        by_name = {m["name"]: m for m in data}
        prefix = "B" if arch == "aarch64" else "c"
        assert by_name["Press"]["encoding"] == prefix + "16@0:8"
        assert by_name["Allowed"]["encoding"] == prefix + "24@0:8:16"
        assert by_name["Flipped"]["encoding"] == prefix + "16@0:8"
        assert by_name["Dealloc"]["encoding"] == "v16@0:8"
        # Audit C entry points and data constants too, including objc BOOL (not
        # Rust bool on Intel) for class_addMethod. No invocation of AppKit here.
        subprocess.run([str(args.toolchain / "bin/clang"), "-target", g.TARGETS[arch],
                        "-isysroot", str(args.sdk), "-x", "objective-c", "-fno-objc-arc",
                        "-fsyntax-only", "-Werror", str(Path(__file__).with_name("runtime_audit.m"))],
                       check=True)
    headers = ["usr/include/objc/runtime.h", "usr/include/objc/message.h", "usr/include/objc/objc.h",
               "usr/include/objc/NSObject.h"]
    headers += ["System/Library/Frameworks/AppKit.framework/Headers/" + name for name in
                ["NSAccessibilityElement.h", "NSAccessibilityProtocols.h", "NSAccessibility.h",
                 "NSAccessibilityConstants.h", "NSWindow.h", "NSView.h"]]
    headers += ["System/Library/Frameworks/Foundation.framework/Headers/NSNotification.h"]
    evidence = {"sdk": str(args.sdk.resolve()), "sdk_settings": json.loads(
        (args.sdk / "SDKSettings.json").read_text())["Version"],
        "clang": subprocess.check_output([str(args.toolchain / "bin/clang"), "--version"], text=True),
        "headers_sha256": {h: hashlib.sha256((args.sdk / h).read_bytes()).hexdigest() for h in headers},
        "methods": metadata, "observer": observer}
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "abi.json").write_text(json.dumps(evidence, indent=2) + "\n")
    (args.out / "bindings.rs").write_text(g.render(metadata))
    (args.out / "abi-diff.json").write_text(json.dumps(g.compare(metadata), indent=2) + "\n")
    print(f"SDK {evidence['sdk_settings']}: {len(METHODS)} exact method signatures, callback encodings, "
          "C entry points and constants passed on aarch64 and x86_64")


if __name__ == "__main__":
    main()
