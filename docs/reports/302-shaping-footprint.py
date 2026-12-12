"""Measure an identical exported CPU consumer with and without shaping.

Run after the validation matrix (never concurrently):
python3 docs/reports/302-shaping-footprint.py
Uses a disposable independent Cargo workspace under target/issue302-evidence.
Only its initial metadata resolution is unlocked. All builds are --locked.
"""
import ctypes
import gzip
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "target/issue302-evidence"
PROBE = OUT / "footprint-probe"
(PROBE / "src").mkdir(parents=True, exist_ok=True)
(OUT / "tmp").mkdir(exist_ok=True)
(PROBE / "Cargo.toml").write_text(f'''[package]
name = "shaping-footprint"
version = "0.0.0"
edition = "2021"
[workspace]
[lib]
crate-type = ["cdylib"]
[features]
shaping = ["mikui-text/opentype-shaping"]
[dependencies]
mikui-text = {{ path = {json.dumps(str(ROOT / "crates/text"))} }}
''')
(PROBE / "src/lib.rs").write_text('''use std::sync::Arc;
use mikui_text::{CompositeTextSystem, LayoutSpec, TextSystem};
#[no_mangle]
pub extern "C" fn shape_probe(size: f32) -> f32 {
    let mut system = CompositeTextSystem::new();
    let data: &[u8] = include_bytes!(''' + json.dumps(str(ROOT / "crates/text/tests/fixtures/lato/Lato-Regular.ttf")) + ''');
    let id = system.register_sfnt_face(Arc::from(data), 0).unwrap();
    let source = "éffi fi fl q\\u{301} é\\u{301} e\\u{301} ";
    let runs = system.layout(source, &LayoutSpec { font_id: id, font_size_px: size, ..LayoutSpec::default() }, None);
    let width: f32 = runs.iter().flat_map(|r| r.glyphs.iter().map(move |g| r.origin_x_px + g.x_px + g.x_advance_px)).fold(0.0, f32::max);
    #[cfg(feature = "shaping")]
    let width = width + mikui_text::shaping::opentype::shape_latin_span(&system, source, size, &[id]).unwrap().place().last().unwrap().right_px;
    width
}
''')
env = dict(os.environ, CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
           CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_RELEASE_DEBUG="0",
           CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG="0", CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG="0",
           CARGO_PROFILE_RELEASE_STRIP="none", TMPDIR=str(OUT / "tmp"),
           CARGO_TARGET_DIR=str(ROOT / "target/issue302-footprint"))
# Select cargo, rustc, clippy and rustdoc from the same installation. A
# Homebrew cargo earlier on PATH need not share rustup's installed wasm std.
compiler = subprocess.check_output(["rustup", "which", "--toolchain", "stable", "rustc"], text=True).strip()
env.update(PATH=str(Path(compiler).parent)+os.pathsep+env["PATH"], RUSTC=compiler,
           RUSTDOC=str(Path(compiler).with_name("rustdoc")))
commands=[]
def run(cmd):
    display = "env " + shlex.join([k+"="+v for k,v in env.items() if k.startswith("CARGO_") or k in ("TMPDIR", "PATH", "RUSTC", "RUSTDOC")]) + " " + shlex.join(cmd)
    commands.append(display)
    result = subprocess.run(cmd, env=env, cwd=ROOT, capture_output=True, text=True)
    with (OUT / "footprint.log").open("a") as log:
        log.write("$ "+display+"\n"+result.stdout+result.stderr+f"\nexit={result.returncode}\n")
    result.check_returncode()
    return result.stdout

shutil.copyfile(ROOT / "Cargo.lock", PROBE / "Cargo.lock")
run(["cargo", "metadata", "--manifest-path", str(PROBE / "Cargo.toml"), "--format-version", "1", "--offline"])
results=[]
for target,suffix in [(None,"dylib"),("wasm32-unknown-unknown","wasm")]:
    for enabled in (False,True):
        args=["cargo","build","--manifest-path",str(PROBE / "Cargo.toml"),"--release","--locked"]
        if target: args += ["--target",target]
        if enabled: args += ["--features","shaping"]
        start=time.monotonic()
        run(args)
        base=Path(env["CARGO_TARGET_DIR"]) / (target or "") / "release"
        artifact=base / ("libshaping_footprint.dylib" if not target else "shaping_footprint.wasm")
        saved=OUT / ("footprint-"+("on" if enabled else "off")+"."+suffix)
        shutil.copyfile(artifact,saved)
        data=saved.read_bytes()
        result=dict(target=target or "aarch64-apple-darwin",enabled=enabled,bytes=len(data),gzip_bytes=len(gzip.compress(data,mtime=0)),seconds=round(time.monotonic()-start,2))
        if not target:
            lib=ctypes.CDLL(str(saved));lib.shape_probe.argtypes=[ctypes.c_float];lib.shape_probe.restype=ctypes.c_float
            result["probe_23px"]=lib.shape_probe(23.0)
        else:
            script="const fs=require('fs'); WebAssembly.instantiate(fs.readFileSync(process.argv[1]),{}).then(r=>console.log(r.instance.exports.shape_probe(23)))"
            result["probe_23px"]=float(run(["node","-e",script,str(saved)]))
        results.append(result)
# This is also a target smoke test, not just a file-size comparison. The
# additional width must match the independent C++ HarfBuzz font-unit oracle.
oracle = ROOT / "crates/text/tests/fixtures/lato/Lato-Regular.shaping.txt"
advance_units = sum(int(line.split()[2]) for line in oracle.read_text().splitlines()
                    if not line.startswith("#"))
expected_shape_width = advance_units * 23.0 / 2000.0
for off, on in (results[:2], results[2:]):
    assert abs(on["probe_23px"] - off["probe_23px"] - expected_shape_width) < 0.001
assert results[0]["probe_23px"] == results[2]["probe_23px"]
assert results[1]["probe_23px"] == results[3]["probe_23px"]
(OUT / "footprint.json").write_text(json.dumps(dict(results=results,commands=commands),indent=2)+"\n")
print(json.dumps(results,indent=2))
