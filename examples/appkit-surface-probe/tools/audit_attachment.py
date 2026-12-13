#!/usr/bin/env python3
"""Audit the host/surface FFI shared by the attachment proof on both SDK ABIs.

The existing text and chrome audits separately cover the reused callbacks and
window snapshot. Generated aliases are audit artifacts, never runtime inputs.
"""
import argparse
import hashlib
import json
from pathlib import Path
import audit_chrome as shared

g = shared.g
METHODS = [
    ("NSObject", "alloc", "Id", [], "+"), ("NSObject", "new", "Id", [], "+"),
    ("NSApplication", "sharedApplication", "Id", [], "+"),
    ("NSApplication", "setActivationPolicy:", "BOOL", ["isize"], "-"),
    ("NSApplication", "activationPolicy", "isize", [], "-"),
    ("NSApplication", "finishLaunching", "()", [], "-"),
    ("NSApplication", "activateIgnoringOtherApps:", "()", ["BOOL"], "-"),
    ("NSApplication", "delegate", "Id", [], "-"),
    ("NSApplication", "mainMenu", "Id", [], "-"),
    ("NSApplication", "nextEventMatchingMask:untilDate:inMode:dequeue:", "Id", ["u64", "Id", "Id", "BOOL"], "-"),
    ("NSApplication", "sendEvent:", "()", ["Id"], "-"),
    ("NSApplication", "updateWindows", "()", [], "-"),
    ("NSWindow", "initWithContentRect:styleMask:backing:defer:", "Id", ["Rect", "usize", "usize", "BOOL"], "-"),
    ("NSWindow", "setReleasedWhenClosed:", "()", ["BOOL"], "-"),
    ("NSWindow", "setContentMinSize:", "()", ["Size"], "-"),
    ("NSWindow", "setFrameOrigin:", "()", ["Point"], "-"),
    ("NSWindow", "setTitle:", "()", ["Id"], "-"),
    ("NSWindow", "makeKeyAndOrderFront:", "()", ["Id"], "-"),
    ("NSWindow", "orderOut:", "()", ["Id"], "-"),
    ("NSWindow", "close", "()", [], "-"),
    ("NSWindow", "delegate", "Id", [], "-"),
    ("NSView", "wantsLayer", "BOOL", [], "-"),
    ("NSView", "setLayer:", "()", ["Id"], "-"),
    ("NSView", "autoresizingMask", "usize", [], "-"),
    ("NSView", "inLiveResize", "BOOL", [], "-"),
    ("NSScreen", "screens", "Id", [], "+"),
    ("NSScreen", "visibleFrame", "Rect", [], "-"),
    ("NSScreen", "backingScaleFactor", "f64", [], "-"),
    ("NSArray", "count", "usize", [], "-"),
    ("NSArray", "objectAtIndex:", "Id", ["usize"], "-"),
    ("NSDate", "dateWithTimeIntervalSinceNow:", "Id", ["f64"], "+"),
    ("NSString", "stringWithUTF8String:", "Id", ["*const std::ffi::c_char"], "+"),
    ("CALayer", "setContentsScale:", "()", ["f64"], "-"),
    ("CALayer", "contentsScale", "f64", [], "-"),
    ("CAMetalLayer", "drawableSize", "Size", [], "-"),
]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sdk", type=Path, default=Path("/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk"))
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    header = args.out / "attachment.h"
    header.write_text('#import <AppKit/AppKit.h>\n#import <QuartzCore/QuartzCore.h>\n')
    clang = shared.ChromeClang(Path("/Library/Developer/CommandLineTools/usr/lib/libclang.dylib"))
    selection = [dict(name=f"Host{i}", **{"class": c}, selector=s, kind=k) for i, (c,s,_,_,k) in enumerate(METHODS)]
    data = {a: clang.extract(header, args.sdk, a, selection) for a in g.TARGETS}
    for arch, methods in data.items():
        lower = lambda v: ("bool" if arch == "aarch64" else "i8") if v == "BOOL" else v
        for actual, (_,_,result,params,_) in zip(methods, METHODS):
            assert actual["result"]["rust"] == lower(result), actual
            assert [v["rust"] for v in actual["arguments"]] == list(map(lower, params)), actual
            assert actual["entry"] == ("objc_msgSend_stret" if arch == "x86_64" and result == "Rect" else "objc_msgSend"), actual
    headers = ["AppKit/NSApplication.h", "AppKit/NSWindow.h", "AppKit/NSView.h", "QuartzCore/CAMetalLayer.h", "QuartzCore/CALayer.h"]
    hashes = {h: hashlib.sha256((args.sdk / ("System/Library/Frameworks/" + h.replace("/", ".framework/Headers/", 1))).read_bytes()).hexdigest() for h in headers}
    evidence = {"sdk_version": json.loads((args.sdk / "SDKSettings.json").read_text())["Version"], "headers_sha256": hashes, "methods": data}
    (args.out / "abi.json").write_text(json.dumps(evidence, indent=2) + "\n")
    (args.out / "bindings.rs").write_text(g.render(data))
    print(f"SDK {evidence['sdk_version']}: {len(METHODS)} exact shared host/surface signatures passed on arm64 and x86_64")

if __name__ == "__main__":
    main()
