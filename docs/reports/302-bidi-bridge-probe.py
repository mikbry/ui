"""Execute bounded retained bidi conversion/root scenes in Node/Wasm.

Run from any directory. Requires rustup stable + wasm32, Node, wasm-bindgen
CLI 0.2.130 (PATH or WASM_BINDGEN_CLI) and cached locked
workspace dependencies. Generated sources/artifacts stay in this task's target/.
No browser or GPU execution is claimed by this probe.
"""
import json
import os
import pathlib
import shutil
import subprocess

root = pathlib.Path(__file__).resolve().parents[2]
evidence = root / 'target/issue302-retained-evidence'
probe = evidence / 'wasm-probe'
(probe / 'src').mkdir(parents=True, exist_ok=True)
(evidence / 'tmp').mkdir(exist_ok=True)
(probe / 'Cargo.toml').write_text('''[package]
name="bidi-bridge-probe"
version="0.0.0"
edition="2021"
[lib]
crate-type=["cdylib"]
[features]
slug=["mikui-wgpu/slug"]
[dependencies]
mikui-text={path="../../../crates/text",features=["opentype-shaping"]}
mikui-wgpu={path="../../../crates/wgpu",default-features=false,features=["opentype-shaping"]}
wasm-bindgen="=0.2.130"
[workspace]
''')
(probe / 'src/lib.rs').write_text(r'''
use std::sync::Arc;
use mikui_text::{CompositeTextSystem, LayoutSpec};
use mikui_text::shaping::opentype::{layout_bidi_line,BidiLayoutError,LatinLayoutError};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_wgpu::bidi_text::prepare_bidi_text;
#[cfg(not(feature="slug"))]
use mikui_wgpu::{bidi_text::BidiTextError,latin_text::LatinTextError};
const FONT: &[u8]=include_bytes!("../../../../crates/text/tests/fixtures/amiri/Amiri-Regular.ttf");
const LATO: &[u8]=include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn probe(which:u32)->f32 {
 let mut system=CompositeTextSystem::new();
 let lato=system.register_sfnt_face(Arc::from(LATO),0).unwrap();
 let font=system.register_sfnt_face(Arc::from(FONT),0).unwrap();
 let system=Arc::new(system);
 let spec=LayoutSpec {font_id:lato,font_size_px:23.0,line_height_px:80.0,..Default::default()};
 let auto=ParagraphDirection::Auto;
 let source="éffi (سَلَام) 12 z";
 let layout=layout_bidi_line(&system,source,&spec,None,&[lato,font],auto).unwrap();
 let glyphs=&layout.measured().runs[0].glyphs;
 match which {
  0=>layout.measured().logical_width_px,
  1=>glyphs.len() as f32,
  2=>layout.source_ranges()[1].0.start as f32,
  3=>layout.source_ranges()[1].0.end as f32,
  4=>glyphs[6].glyph_id as f32,
  5=>glyphs[6].cluster as f32,
  6=>glyphs[6].x_offset_px,
  7=>glyphs[4].x_px,
  8=>u32::from(matches!(layout_bidi_line(&system,source,&spec,Some(10000.0),&[font],auto),Err(BidiLayoutError::Layout(LatinLayoutError::Wrapping)))) as f32,
  9=>{
   let control="a\u{2067}ب\u{2069} z";
   let l=layout_bidi_line(&system,control,&spec,None,&[font],auto).unwrap();
   (l.source_ranges().len()-l.measured().runs[0].glyphs.len()) as f32
  },
  10=>u32::from(layout.measured().runs.iter().all(|r|r.font_id==font)) as f32,
  _=>{
   let guarded=prepare_bidi_text(system,source,&spec,None,None,&[lato,font],auto);
   #[cfg(feature="slug")]
   {
    let b=guarded.unwrap();
    let scene=b.scene(mikui_wgpu::Point::new(16.0,40.0),mikui_wgpu::Size::new(512.0,192.0),mikui_wgpu::Color::rgb(0.0,0.0,0.0)).unwrap();
    scene.primitives.iter().map(|p|match p {mikui_wgpu::Primitive::PositionedText{run,..}=>run.glyphs.len(),_=>0}).sum::<usize>() as f32
   }
   #[cfg(not(feature="slug"))]
   { u32::from(matches!(guarded,Err(BidiTextError::Paint(LatinTextError::Renderer)))) as f32 }
  }
 }
}
''')
shutil.copyfile(root / 'Cargo.lock', probe / 'Cargo.lock')
rustc = pathlib.Path(subprocess.check_output([
    str(pathlib.Path.home() / '.cargo/bin/rustup'), 'which', '--toolchain', 'stable', 'rustc'
], text=True).strip())
env = os.environ.copy()
env.update(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
           CARGO_TARGET_DIR=str(root / 'target/issue302-retained-wasm'),
           RUSTC=str(rustc), RUSTDOC=str(rustc.with_name('rustdoc')),
           TMPDIR=str(evidence / 'tmp'))
for profile in ['DEV', 'TEST', 'RELEASE']:
    env['CARGO_PROFILE_' + profile + '_DEBUG'] = '0'
    env['CARGO_PROFILE_' + profile + '_BUILD_OVERRIDE_DEBUG'] = '0'
env['PATH'] = str(rustc.parent) + os.pathsep + env['PATH']
cargo = str(rustc.with_name('cargo'))
subprocess.run([cargo, 'metadata', '--manifest-path', str(probe / 'Cargo.toml'),
                '--format-version', '1', '--offline'], env=env,
               stdout=subprocess.DEVNULL, check=True)
wasm = root / 'target/issue302-retained-wasm/wasm32-unknown-unknown/release/bidi_bridge_probe.wasm'
bindgen = os.environ.get('WASM_BINDGEN_CLI') or shutil.which('wasm-bindgen')
if not bindgen:
    raise SystemExit('Set WASM_BINDGEN_CLI to wasm-bindgen CLI 0.2.130')
assert subprocess.check_output([bindgen, '--version'], text=True).strip() == 'wasm-bindgen 0.2.130'
script = "const m=require(process.argv[1]);console.log(JSON.stringify(Array.from({length:12},(_,i)=>m.probe(i))))"
results = {}
for lane in ['bitmap', 'slug']:
    command = [cargo, 'build', '--manifest-path', str(probe / 'Cargo.toml'),
               '--release', '--locked', '--target', 'wasm32-unknown-unknown']
    if lane == 'slug':
        command += ['--features', 'slug']
    subprocess.run(command, env=env, check=True)
    bindings = probe / ('node-' + lane)
    subprocess.run([bindgen, str(wasm), '--target', 'nodejs', '--out-dir', str(bindings),
                    '--out-name', 'bidi_bridge'], check=True)
    actual = json.loads(subprocess.check_output(
        ['node', '-e', script, str(bindings / 'bidi_bridge.js')], text=True))
    # Independent pinned HarfBuzz numbers: 5811 units, mark row 6, pen at row 4.
    expected = [5811 * 23 / 1000, 16, 2, 5, 94, 8, -212 * 23 / 1000,
                (419 + 795 + 292 + 255) * 23 / 1000, 1, 2, 1,
                13 if lane == 'slug' else 1]
    assert len(actual) == len(expected)
    assert all(abs(a-e) < 0.0001 for a, e in zip(actual, expected)), (lane, actual, expected)
    results[lane] = dict(actual=actual, expected=expected)
    print('Wasm bidi bridge', lane, actual, flush=True)
(evidence / 'wasm-execution.json').write_text(json.dumps(results, indent=2) + '\n')
