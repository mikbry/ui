# Standalone AppKit FFI generator proof (#556)

This opt-in experiment reads public headers from an already installed macOS
SDK through its toolchain's libclang C API. Python's standard library is the
only driver dependency. It generates Rust function-pointer aliases and ABI
metadata for 16 explicitly selected methods already used in
[`macos.rs`](../../src/macos.rs) or the
[#710 window/input probe](../../examples/window_probe/appkit.rs).
The probe's geometry and event constructors make a useful validation set beyond
the original menu/tray surface described in #556.

Nothing invokes the tool from Cargo. There is no package installation,
download, build script, production call replacement, new library API, or
generated runtime implementation. Ordinary builds do not need Python, a
libclang installation, or these generated files. The proof does not complete
the native windowing work in #676 or justify expanding to full-framework
generation.

## Reproduce locally

Use Python 3 and an installed Apple developer toolchain with a macOS SDK and
`libclang.dylib`. Run from the repository root. Select the installed toolchain
with `DEVELOPER_DIR` if needed; the default uses `xcrun`'s selected toolchain.
No command here installs a toolchain or Rust target.

```sh
python3 -m unittest discover -s crates/native/tools/ffi/tests -v
python3 crates/native/tools/ffi/tests/check_sdk.py
python3 crates/native/tools/ffi/generate.py --out target/ffi-proof
```

The first command tests small self-contained Objective-C headers, including
negative cases. The second independently checks the selected real SDK method
signatures. The third always parses both `arm64-apple-macos11` and
`x86_64-apple-macos11`, regardless of the host architecture, and writes:

- `bindings.rs`: architecture-gated, fixed `unsafe extern "C" fn` aliases,
  plus opaque receiver/selector pointers and `repr(C)` geometry structs.
- `abi.json`: ordered methods for each architecture with lowered Rust types,
  byte sizes, alignments, geometry field offsets in bits, Objective-C type
  encodings, and selected message-send entry points.
- `abi-diff.json`: every selected method with its differing architecture
  fields, or an empty difference object when identical.

The default translation unit is [`appkit.h`](appkit.h); the exact output
selection is [`methods.json`](methods.json). The tool never emits every method
from an imported framework. Both parses must succeed before any artifacts are
written; a failed run leaves any previous successful output untouched. Use a
fresh output directory when distinguishing failed runs from earlier output.

Repeat generation into a second directory and compare bytes:

```sh
python3 crates/native/tools/ffi/generate.py --out target/ffi-proof-again
diff -ru target/ffi-proof target/ffi-proof-again
```

Successful outputs contain no timestamps, SDK locations, or machine paths.
Reproducibility requires the same headers, allowlist and toolchain version;
different SDK versions may intentionally change the result. `--sdk` and
`--libclang` accept explicit local paths when discovery is unsuitable.
Fixture/SDK tests accept `SDKROOT` and `LIBCLANG_PATH` for the same purpose.
`--header` and `--allowlist` allow reproducing a narrow failure independently.
Missing tools or declarations are failures, never successful skipped checks.

With both macOS Rust targets already installed, independently type-check the
generated aliases without linking or executing AppKit:

```sh
rustc --edition 2021 --crate-type lib --emit metadata -D warnings \
  --target aarch64-apple-darwin target/ffi-proof/bindings.rs \
  -o target/ffi-proof/aarch64.rmeta
rustc --edition 2021 --crate-type lib --emit metadata -D warnings \
  --target x86_64-apple-darwin target/ffi-proof/bindings.rs \
  -o target/ffi-proof/x86_64.rmeta
```

## Supported boundary

The allowlist names the owning class, instance/class method kind, exact
selector, and Rust alias. Lookup includes direct class declarations and public
categories with an explicit class reference. It does not guess inherited or
protocol methods. Missing methods, ambiguous duplicate declarations, invalid
allowlists, and Clang parse errors stop generation with diagnostics.

Type lowering admits only the scalar kinds needed by this selection, opaque
Objective-C object/class/selector pointers, C char pointers, enums with a
supported integer base, and the three SDK geometry records. Geometry is
accepted only after checking its exact fields, offsets, size and alignment.
Other records, arbitrary C pointers, function pointers, blocks, varargs,
long double, arrays and unknown types fail explicitly, with target,
class and selector context for unsupported selected signatures. Unsupported
unselected methods do not obstruct the scoped experiment.

`Id` intentionally erases object class, nullability and lightweight generics.
The output does not model availability, ownership, retained/autoreleased
results, threading, lifetimes, callbacks or safe calls. It does not resolve
selectors, link frameworks, or call message-send functions. Integrating any
alias would still need a separately reviewed runtime and ownership contract.

libclang supplies canonical types, sizes, alignments, offsets and Objective-C
encodings. The message-send choice is a deliberately bounded rule: validated
32-byte `CGRect` results use an explicit result pointer and
`objc_msgSend_stret` on x86_64; other supported results use `objc_msgSend`.
On aarch64, all selected results use `objc_msgSend`. This is not a generic
aggregate ABI classifier. Argument passing follows the target's fixed C
function ABI; the metadata is not an inventory of machine registers.

## Local SDK findings

Verified with macOS SDK 26.2 and Apple Clang 17.0.0 (clang-1700.6.3.2):

| Signature family | aarch64 | x86_64 |
| --- | --- | --- |
| `BOOL` results/arguments | `bool`, size/alignment 1 | `i8`, size/alignment 1 |
| `bounds`, `contentLayoutRect`, `convertRectToBacking:` | `Rect` result via `objc_msgSend` | explicit `*mut Rect` result via `objc_msgSend_stret` |
| Point/size values | 16 bytes, alignment 8 | same |
| Rect values | 32 bytes, alignment 8, fields at bits 0/128 | same |
| Event key code / mouse pressure | `u16` / `f32` | same |
| Native signed/unsigned long | `isize` / `usize`, 8 bytes | same |
| `NSEventMask` in event dequeue | `u64` (SDK `unsigned long long`) | same |

`BOOL` differences affect window initialization, visibility, key construction,
application activation policy and event dequeue. Only the three rectangle
return methods differ in entry point. The other eight selected methods have
identical emitted ABI metadata. The probe's existing `usize` dequeue mask is
ABI-compatible on both supported 64-bit targets; this experiment preserves the
SDK's integer spelling in its lowered type and does not change that call.

Seven fixture tests cover positive geometry/scalar/enum/category parsing,
architecture comparison, malformed input, unsupported signatures, missing
declarations, duplicates, layout rejection, deterministic CLI output and
failure without publication. The real SDK check covers all 16 method
signatures on both targets. Generated Rust type-checking is compile evidence;
it makes no claim of physical Intel execution or new AppKit runtime coverage.

Checkout validation on 2026-12-12 passed the seven fixture tests, the real SDK
check, byte-identical repeated generation, and warning-denied Rust metadata
compilation for both macOS targets. Repository validation also passed offline
and locked: workspace all-target tests, doctests, all-target build and strict
all-target Clippy. The aggregate excluded `console-showcase`, `web-showcase`,
`native-showcase` and `mikui-py`; each showcase separately passed all-target
tests/build/strict Clippy. Python separately passed with
`--no-default-features --features parity-test,console`. Formatting and diff
whitespace checks passed. Existing unused workspace dependency warnings remain.
Local validation logs and generated output are ignored under
`target/validation-556`; none are Cargo inputs or checked-in SDK snapshots.
