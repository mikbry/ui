#!/usr/bin/env python3
"""Opt-in, allowlisted Objective-C signature experiment; Python stdlib only."""

import argparse
import ctypes as C
import json
import os
from pathlib import Path
import re
import subprocess
import sys


class Unsupported(ValueError):
    """An input falls outside the deliberately small supported ABI surface."""


class Cursor(C.Structure):
    _fields_ = [("kind", C.c_uint), ("xdata", C.c_int), ("data", C.c_void_p * 3)]


class Type(C.Structure):
    _fields_ = [("kind", C.c_int), ("data", C.c_void_p * 2)]


class String(C.Structure):
    _fields_ = [("data", C.c_void_p), ("flags", C.c_uint)]


VISITOR = C.CFUNCTYPE(C.c_uint, Cursor, Cursor, C.c_void_p)
TARGETS = {"aarch64": "arm64-apple-macos11", "x86_64": "x86_64-apple-macos11"}


def xcrun(*args):
    return subprocess.check_output(["xcrun", *args], text=True).strip()


class Clang:
    def __init__(self, library):
        self.lib = C.CDLL(str(library))
        signatures = {
            "createIndex": (C.c_void_p, [C.c_int, C.c_int]),
            "disposeIndex": (None, [C.c_void_p]),
            "parseTranslationUnit": (C.c_void_p, [C.c_void_p, C.c_char_p,
                C.POINTER(C.c_char_p), C.c_int, C.c_void_p, C.c_uint, C.c_uint]),
            "disposeTranslationUnit": (None, [C.c_void_p]),
            "getTranslationUnitCursor": (Cursor, [C.c_void_p]),
            "visitChildren": (C.c_uint, [Cursor, VISITOR, C.c_void_p]),
            "getCursorSpelling": (String, [Cursor]),
            "getCursorKindSpelling": (String, [C.c_uint]),
            "getCString": (C.c_char_p, [String]),
            "disposeString": (None, [String]),
            "getCursorType": (Type, [Cursor]),
            "getCanonicalType": (Type, [Type]),
            "getTypeSpelling": (String, [Type]),
            "getTypeKindSpelling": (String, [C.c_int]),
            "getPointeeType": (Type, [Type]),
            "isConstQualifiedType": (C.c_uint, [Type]),
            "getTypeDeclaration": (Cursor, [Type]),
            "getEnumDeclIntegerType": (Type, [Cursor]),
            "Type_getSizeOf": (C.c_longlong, [Type]),
            "Type_getAlignOf": (C.c_longlong, [Type]),
            "Cursor_getOffsetOfField": (C.c_longlong, [Cursor]),
            "getCursorResultType": (Type, [Cursor]),
            "Cursor_getNumArguments": (C.c_int, [Cursor]),
            "Cursor_getArgument": (Cursor, [Cursor, C.c_uint]),
            "Cursor_isVariadic": (C.c_uint, [Cursor]),
            "getDeclObjCTypeEncoding": (String, [Cursor]),
            "getNumDiagnostics": (C.c_uint, [C.c_void_p]),
            "getDiagnostic": (C.c_void_p, [C.c_void_p, C.c_uint]),
            "getDiagnosticSeverity": (C.c_uint, [C.c_void_p]),
            "getDiagnosticSpelling": (String, [C.c_void_p]),
            "disposeDiagnostic": (None, [C.c_void_p]),
        }
        for name, (result, args) in signatures.items():
            fn = getattr(self.lib, "clang_" + name)
            fn.restype, fn.argtypes = result, args
            setattr(self, name, fn)

    def string(self, value):
        try:
            return (self.getCString(value) or b"").decode("utf-8")
        finally:
            self.disposeString(value)

    def children(self, cursor):
        result = []

        @VISITOR
        def visit(child, _parent, _data):
            result.append(child)
            return 1  # Continue, without descending into unrelated declarations.

        self.visitChildren(cursor, visit, None)
        return result

    def kind(self, cursor):
        return self.string(self.getCursorKindSpelling(cursor.kind))

    def spelling(self, cursor):
        return self.string(self.getCursorSpelling(cursor))

    def lower(self, original):
        ty = self.getCanonicalType(original)
        kind = self.string(self.getTypeKindSpelling(ty.kind))
        name = self.string(self.getTypeSpelling(original))
        size = self.Type_getSizeOf(ty)
        align = self.Type_getAlignOf(ty)
        scalars = {"Void": "()", "Bool": "bool", "Char_S": "std::ffi::c_char",
                   "SChar": "i8", "UShort": "u16", "Long": "isize",
                   "ULong": "usize", "LongLong": "i64", "ULongLong": "u64",
                   "Float": "f32", "Double": "f64"}
        if kind in scalars:
            rust = scalars[kind]
            expected = {"Void": (0, 1), "Bool": (1, 1), "Char_S": (1, 1),
                        "SChar": (1, 1), "UShort": (2, 2), "Long": (8, 8),
                        "ULong": (8, 8), "LongLong": (8, 8), "ULongLong": (8, 8),
                        "Float": (4, 4), "Double": (8, 8)}[kind]
            if kind != "Void" and (size, align) != expected:
                raise Unsupported(f"unexpected scalar layout: {name}")
            if kind == "Void":
                size, align = expected
        elif kind == "Enum":
            return self.lower(self.getEnumDeclIntegerType(self.getTypeDeclaration(ty)))
        elif kind in ("ObjCId", "ObjCClass", "ObjCObjectPointer", "ObjCSel"):
            rust = "Sel" if kind == "ObjCSel" else "Id"
            if (size, align) != (8, 8):
                raise Unsupported(f"unexpected pointer layout: {name}")
        elif kind == "Pointer":
            pointee = self.getCanonicalType(self.getPointeeType(ty))
            if self.string(self.getTypeKindSpelling(pointee.kind)) == "ObjCSel":
                if (size, align) != (8, 8):
                    raise Unsupported("unexpected selector pointer layout")
                return {"rust": "Sel", "size": size, "align": align}
            if self.string(self.getTypeKindSpelling(pointee.kind)) != "Char_S":
                raise Unsupported(f"unsupported pointer: {name}; only C char pointers accepted")
            rust = "*const std::ffi::c_char" if self.isConstQualifiedType(pointee) else "*mut std::ffi::c_char"
        elif kind == "Record":
            decl = self.getTypeDeclaration(ty)
            record = self.spelling(decl)
            shapes = {"CGPoint": ("Point", [("x", "f64", 0), ("y", "f64", 64)], 16),
                      "CGSize": ("Size", [("width", "f64", 0), ("height", "f64", 64)], 16),
                      "CGRect": ("Rect", [("origin", "Point", 0), ("size", "Size", 128)], 32)}
            if record not in shapes:
                raise Unsupported(f"unsupported record: {name}; only CGPoint/CGSize/CGRect accepted")
            rust, expected_fields, expected_size = shapes[record]
            fields = [(self.spelling(f), self.lower(self.getCursorType(f))["rust"],
                       self.Cursor_getOffsetOfField(f)) for f in self.children(decl)
                      if self.kind(f) == "FieldDecl"]
            if fields != expected_fields or (size, align) != (expected_size, 8):
                raise Unsupported(f"unsupported layout for {record}: {fields}, size={size}, align={align}")
            return {"rust": rust, "size": size, "align": align,
                    "fields": [{"name": n, "rust": t, "offset_bits": o} for n, t, o in fields]}
        else:
            raise Unsupported(f"unsupported type: {name} ({kind})")
        return {"rust": rust, "size": size, "align": align}

    def extract(self, header, sdk, arch, methods):
        index = self.createIndex(0, 0)
        args = ["-x", "objective-c", "-target", TARGETS[arch], "-isysroot", str(sdk),
                "-fno-objc-arc", "-fno-modules"]
        encoded = (C.c_char_p * len(args))(*(s.encode() for s in args))
        tu = self.parseTranslationUnit(index, os.fsencode(header), encoded, len(args), None, 0, 0)
        try:
            if not tu:
                raise Unsupported("libclang could not parse the translation unit")
            for i in range(self.getNumDiagnostics(tu)):
                diag = self.getDiagnostic(tu, i)
                try:
                    if self.getDiagnosticSeverity(diag) >= 3:
                        raise Unsupported("header parse error: " + self.string(self.getDiagnosticSpelling(diag)))
                finally:
                    self.disposeDiagnostic(diag)
            wanted = {(m["class"], m["kind"], m["selector"]): m["name"] for m in methods}
            found = {}
            for decl in self.children(self.getTranslationUnitCursor(tu)):
                # Categories carry an explicit class reference; never guess from
                # their names or search inherited/protocol methods.
                decl_kind = self.kind(decl)
                if decl_kind not in ("ObjCInterfaceDecl", "ObjCCategoryDecl"):
                    continue
                children = self.children(decl)
                owner = self.spelling(decl)
                if decl_kind == "ObjCCategoryDecl":
                    owners = [self.spelling(c) for c in children if self.kind(c) == "ObjCClassRef"]
                    if len(owners) != 1:
                        raise Unsupported("category lacks an unambiguous owning class")
                    owner = owners[0]
                for method in children:
                    kind = self.kind(method)
                    if kind not in ("ObjCInstanceMethodDecl", "ObjCClassMethodDecl"):
                        continue
                    key = (owner, "+" if kind == "ObjCClassMethodDecl" else "-", self.spelling(method))
                    if key not in wanted:
                        continue
                    context = f"{key[0]} {key[1]}{key[2]}"
                    try:
                        if key in found:
                            raise Unsupported("ambiguous duplicate declaration")
                        if self.Cursor_isVariadic(method):
                            raise Unsupported("variadic methods are unsupported")
                        result = self.lower(self.getCursorResultType(method))
                        params = [self.lower(self.getCursorType(self.Cursor_getArgument(method, i)))
                                  for i in range(self.Cursor_getNumArguments(method))]
                        # This rule is specific to the three validated geometry records,
                        # not a general classifier for arbitrary aggregate returns.
                        stret = arch == "x86_64" and result["rust"] == "Rect"
                        found[key] = {"name": wanted[key], "class": key[0], "kind": key[1],
                                      "selector": key[2], "result": result, "arguments": params,
                                      "entry": "objc_msgSend_stret" if stret else "objc_msgSend",
                                      "encoding": self.string(self.getDeclObjCTypeEncoding(method))}
                    except Unsupported as error:
                        raise Unsupported(f"{arch}: {context}: {error}") from error
            missing = wanted.keys() - found.keys()
            if missing:
                raise Unsupported(f"{arch}: missing direct method declarations: {sorted(missing)}")
            return [found[(m["class"], m["kind"], m["selector"])] for m in methods]
        finally:
            if tu:
                self.disposeTranslationUnit(tu)
            self.disposeIndex(index)


def load_methods(path):
    try:
        methods = json.loads(path.read_text())
    except json.JSONDecodeError as error:
        raise Unsupported(f"invalid allowlist JSON at line {error.lineno}, column {error.colno}") from error
    if not isinstance(methods, list) or not methods:
        raise Unsupported("allowlist must be a nonempty array")
    names, keys = set(), set()
    for m in methods:
        if not isinstance(m, dict) or set(m) != {"name", "class", "kind", "selector"}:
            raise Unsupported("allowlist entries require exactly name/class/kind/selector")
        if not all(isinstance(v, str) for v in m.values()):
            raise Unsupported("allowlist fields must be strings")
        if not re.fullmatch(r"[A-Z][A-Za-z0-9]*", m["name"]) or m["name"] in {"Id", "Sel", "Point", "Size", "Rect", "Self"}:
            raise Unsupported("name must be a Rust type identifier distinct from the prelude")
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", m["class"]) or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_:]*", m["selector"]):
            raise Unsupported("invalid class or selector")
        key = (m["class"], m["kind"], m["selector"])
        if m["kind"] not in ("+", "-") or key in keys or m["name"] in names:
            raise Unsupported("invalid kind or duplicate allowlist entry/name")
        keys.add(key)
        names.add(m["name"])
    return methods


def render(metadata):
    lines = ["// Generated proof only. No ownership, availability or safe-call contract.",
             "pub type Id = *mut std::ffi::c_void;", "pub type Sel = *const std::ffi::c_void;"]
    for name, fields in [("Point", "pub x: f64, pub y: f64"), ("Size", "pub width: f64, pub height: f64"),
                         ("Rect", "pub origin: Point, pub size: Size")]:
        lines += ["#[repr(C)]", "#[derive(Clone, Copy)]", f"pub struct {name} {{ {fields} }}"]
    for arch, methods in metadata.items():
        for method in methods:
            args = ["Id", "Sel"] + [p["rust"] for p in method["arguments"]]
            result = method["result"]["rust"]
            if method["entry"] == "objc_msgSend_stret":
                args.insert(0, "*mut " + result)
                result = "()"
            lines += [f'#[cfg(all(target_os = "macos", target_arch = "{arch}"))]',
                      f'// {method["class"]} {method["kind"]}{method["selector"]}; {method["entry"]}',
                      f'pub type {method["name"]} = unsafe extern "C" fn({", ".join(args)}) -> {result};']
    return "\n".join(lines) + "\n"


def compare(metadata):
    """Keep every method in the report, including those with no ABI difference."""
    return [{"name": arm["name"],
             "differences": {key: {"aarch64": arm[key], "x86_64": intel[key]}
                             for key in arm if arm[key] != intel[key]}}
            for arm, intel in zip(metadata["aarch64"], metadata["x86_64"])]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--header", type=Path, default=Path(__file__).with_name("appkit.h"))
    parser.add_argument("--allowlist", type=Path, default=Path(__file__).with_name("methods.json"))
    parser.add_argument("--sdk", type=Path)
    parser.add_argument("--libclang", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        methods = load_methods(args.allowlist)
        sdk = args.sdk or Path(xcrun("--sdk", "macosx", "--show-sdk-path"))
        library = args.libclang or Path(xcrun("--find", "clang")).parent.parent / "lib/libclang.dylib"
        clang = Clang(library)
        metadata = {arch: clang.extract(args.header.resolve(), sdk, arch, methods) for arch in TARGETS}
        # Both parses must succeed before publishing either artifact.
        args.out.mkdir(parents=True, exist_ok=True)
        (args.out / "bindings.rs").write_text(render(metadata))
        (args.out / "abi.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")
        (args.out / "abi-diff.json").write_text(json.dumps(compare(metadata), indent=2, sort_keys=True) + "\n")
    except (Unsupported, OSError, AttributeError, subprocess.CalledProcessError) as error:
        print(f"ffi proof: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
