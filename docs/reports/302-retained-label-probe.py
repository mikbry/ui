"""Execute ordinary retained Label/Text projection in Node/Wasm, both lanes.

Requires stable Rust with wasm32, Node, wasm-bindgen CLI 0.2.130 and cached
locked dependencies. Generated files stay in target/issue302-label-evidence;
Builds use the separate target/issue302-label-wasm cache. No GPU is claimed.
"""
import json
import os
import pathlib
import shutil
import subprocess

root = pathlib.Path(__file__).resolve().parents[2]
evidence = root / 'target/issue302-label-evidence'
probe = evidence / 'wasm-probe'
(probe / 'src').mkdir(parents=True, exist_ok=True)
(evidence / 'tmp').mkdir(exist_ok=True)
(probe / 'Cargo.toml').write_text('''[package]
name="retained-label-probe"
version="0.0.0"
edition="2021"
[lib]
crate-type=["cdylib"]
[features]
slug=["mikui-wgpu/slug"]
[dependencies]
mikui-core={path="../../../crates/core"}
mikui-text={path="../../../crates/text",features=["opentype-shaping"]}
mikui-a11y={path="../../../crates/a11y"}
mikui-wgpu={path="../../../crates/wgpu",default-features=false,features=["opentype-shaping"]}
wasm-bindgen="=0.2.130"
[workspace]
''')
(probe / 'src/lib.rs').write_text(r'''
use std::{collections::HashMap, sync::Arc};
use mikui_core::components::{Label, Mikui, Text};
use mikui_text::{CompositeTextSystem, TextSystem};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_wgpu::{retained_label::{walk_root_label, RootLabelScope},
    WalkOptions, Size, WgpuRendererRegistry};
#[cfg(feature="slug")]
use mikui_wgpu::{Point, Primitive};
const FONT: &[u8]=include_bytes!("../../../../crates/text/tests/fixtures/amiri/Amiri-Regular.ttf");
const LATO: &[u8]=include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn probe() -> Vec<f32> {
 let mut system=CompositeTextSystem::new();
 let lato=system.register_sfnt_face(Arc::from(LATO),0).unwrap();
 let font=system.register_sfnt_face(Arc::from(FONT),0).unwrap();
 let system=Arc::new(system);
 let offsets=HashMap::new();
 let options=WalkOptions {
    viewport:Size::new(512.0,192.0),theme:mikui_wgpu::theme::WgpuTheme::light(),
    text_system:&*system,slug_font_id:None,slug_font_id_bold:None,slug_font_id_medium:None,
    caret_visible:true,focus_ring_fade_delta:1.0,scroll_offsets:&offsets,
    hovered_node:None,armed_node:None,focused_node:None,root_backdrop:None,
    blend_space:mikui_wgpu::components::BlendSpace::SrgbDirect,
 };
 let registry=WgpuRendererRegistry::with_defaults();
 let revision=system.font_registry_revision();
 let mut values=Vec::new();
 for source in ["éffi (سَلَام) 12 z", "a\u{2067}ب\u{2069} z"] {
  let app=Mikui::new().child(Label::new(source).class("p-4"));
  let tree=app.tree();
  let node=tree.get(tree.root()).unwrap().children[0];
  let result=walk_root_label(tree,&registry,&options,system.clone(),&[lato,font],
    ParagraphDirection::Auto,RootLabelScope::default()).unwrap();
  let access=mikui_a11y::compute_accessibility_tree(tree,&result.snapshot.layout);
  assert_eq!(access.get(node).unwrap().name.as_deref(),Some(source));
  assert_eq!(access.get(node).unwrap().id,node);
  assert_eq!(access.get(node).unwrap().bounds,result.snapshot.layout.get(node).unwrap());
  #[cfg(feature="slug")]
  {
   let b=result.shaped.as_ref().unwrap();
   let m=b.layout().measured();
   assert_eq!(b.layout().source(),source);
   assert!(m.runs.iter().all(|r|r.font_id==font && r.font_size_px==14.0));
   assert_eq!(m.line_height_px,21.0);
   let Primitive::PositionedText {origin,color,..}=result.walk.scene.primitives[0] else {panic!("run")};
   assert_eq!(origin,Point::new(16.0,16.0));
   assert_eq!(result.walk.scene,b.scene(origin,options.viewport,color).unwrap());
   if source.starts_with('é') {
    // Independent pinned HarfBuzz: advance 5811 units, mark glyph 94 at
    // scalar 8 with x offset -212 units. Amiri UPEM=1000.
    assert!((m.logical_width_px-5811.0*14.0/1000.0).abs()<0.0001);
    let mark=&m.runs[0].glyphs[6];
    assert_eq!((mark.glyph_id,mark.cluster),(94,8));
    assert!((mark.x_offset_px-(-212.0*14.0/1000.0)).abs()<0.0001);
    values.extend([m.logical_width_px,m.runs[0].glyphs.len() as f32,mark.x_offset_px]);
   } else {
    let ranges=b.layout().source_ranges();
    assert_eq!(ranges.last().unwrap().1.end,source.chars().count());
    for control in ['\u{2067}','\u{2069}'] {
     let (byte,_)=source.char_indices().find(|(_,c)|*c==control).unwrap();
     let scalar=source[..byte].chars().count() as u32;
     assert!(m.runs[0].glyphs.iter().all(|g|g.cluster!=scalar));
    }
    values.push(1.0);
   }
  }
  #[cfg(not(feature="slug"))]
  {
   assert!(result.shaped.is_none());
   let ordinary=mikui_wgpu::walk_app_tree(tree,&registry,&options).unwrap();
   assert_eq!(result.walk,ordinary);
   values.push(1.0);
  }
 }
 // Ordinary Body Text reaches the same entry; supported padding/leading/color.
 let app=Mikui::new().child(Text::new("éffi").class("px-4 py-8 leading-none text-muted-foreground"));
 let result=walk_root_label(app.tree(),&registry,&options,system.clone(),&[font],
    ParagraphDirection::Auto,RootLabelScope::default()).unwrap();
 assert_eq!(result.shaped.is_some(),cfg!(feature="slug"));
 #[cfg(feature="slug")]
 assert_eq!(result.shaped.unwrap().layout().measured().line_height_px,16.0);
 values.push(1.0);
 for source in ["aאבz","a\nz", " "] {
  let app=Mikui::new().child(Label::new(source).class("p-4"));
  let ordinary=mikui_wgpu::walk_app_tree(app.tree(),&registry,&options).unwrap();
  let result=walk_root_label(app.tree(),&registry,&options,system.clone(),&[font],
    ParagraphDirection::Auto,RootLabelScope::default()).unwrap();
  assert!(result.shaped.is_none());
  assert_eq!(result.walk,ordinary);
 }
 let app=Mikui::new().child(Label::new("éffi").class("p-4"));
 for scope in [RootLabelScope{device_pixel_ratio:2.0,..Default::default()},
   RootLabelScope{hinting:mikui_text::HintingMode::Light,..Default::default()},
   RootLabelScope{clip:Some(mikui_wgpu::Rect::new(mikui_wgpu::Point::new(0.0,0.0),options.viewport)),..Default::default()}] {
  let result=walk_root_label(app.tree(),&registry,&options,system.clone(),&[font],
    ParagraphDirection::Auto,scope).unwrap();
  assert!(result.shaped.is_none());
  assert_eq!(result.walk,mikui_wgpu::walk_app_tree(app.tree(),&registry,&options).unwrap());
 }
 assert_eq!(system.font_registry_revision(),revision);
 values.push(1.0);
 values
}
''')
shutil.copyfile(root / 'Cargo.lock', probe / 'Cargo.lock')
rustc = pathlib.Path(subprocess.check_output([
    str(pathlib.Path.home() / '.cargo/bin/rustup'), 'which', '--toolchain', 'stable', 'rustc'
], text=True).strip())
env = os.environ.copy()
env.update(CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
           CARGO_TARGET_DIR=str(root / 'target/issue302-label-wasm'),
           RUSTC=str(rustc), RUSTDOC=str(rustc.with_name('rustdoc')),
           TMPDIR=str(evidence / 'tmp'))
for profile in ['DEV', 'TEST', 'RELEASE']:
    env['CARGO_PROFILE_' + profile + '_DEBUG'] = '0'
    env['CARGO_PROFILE_' + profile + '_BUILD_OVERRIDE_DEBUG'] = '0'
env['PATH'] = str(rustc.parent) + os.pathsep + env['PATH']
cargo = str(rustc.with_name('cargo'))
# Prune the copied lockfile to this standalone consumer; builds are locked.
subprocess.run([cargo, 'metadata', '--manifest-path', str(probe / 'Cargo.toml'),
                '--format-version', '1', '--offline'], env=env,
               stdout=subprocess.DEVNULL, check=True)
wasm = pathlib.Path(env['CARGO_TARGET_DIR']) / 'wasm32-unknown-unknown/release/retained_label_probe.wasm'
bindgen = os.environ.get('WASM_BINDGEN_CLI') or shutil.which('wasm-bindgen')
if not bindgen:
    raise SystemExit('Set WASM_BINDGEN_CLI to wasm-bindgen CLI 0.2.130')
assert subprocess.check_output([bindgen, '--version'], text=True).strip() == 'wasm-bindgen 0.2.130'
script = "const m=require(process.argv[1]);console.log(JSON.stringify(Array.from(m.probe())))"
results = {}
for lane in ['bitmap', 'slug']:
    command = [cargo, 'build', '--manifest-path', str(probe / 'Cargo.toml'),
               '--release', '--locked', '--target', 'wasm32-unknown-unknown']
    if lane == 'slug':
        command += ['--features', 'slug']
    subprocess.run(command, env=env, check=True)
    bindings = probe / ('node-' + lane)
    subprocess.run([bindgen, str(wasm), '--target', 'nodejs', '--out-dir', str(bindings),
                    '--out-name', 'retained_label'], check=True)
    actual = json.loads(subprocess.check_output(
        ['node', '-e', script, str(bindings / 'retained_label.js')], text=True))
    expected = [5811 * 14 / 1000, 16, -212 * 14 / 1000, 1, 1, 1] if lane == 'slug' else [1, 1, 1, 1]
    assert len(actual) == len(expected)
    assert all(abs(a-e) < 0.0001 for a, e in zip(actual, expected)), (lane, actual, expected)
    results[lane] = dict(actual=actual, expected=expected)
    print('Wasm ordinary retained label', lane, actual, flush=True)
(evidence / 'wasm-label-execution.json').write_text(json.dumps(results, indent=2) + '\n')
