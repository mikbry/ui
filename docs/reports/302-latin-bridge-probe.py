"""Execute the guarded CPU bridge in Node/wasm; run from any directory.

Requires rustup stable with wasm32-unknown-unknown, cached locked dependencies,
and Node. Generated consumer sources, locks and results stay under target/.
"""
import json, os, pathlib, shutil, subprocess
root=pathlib.Path(__file__).resolve().parents[2]
evidence=root/'target/issue302-evidence'
(evidence/'tmp').mkdir(parents=True,exist_ok=True)
probe=evidence/'bridge-probe'
(probe/'src').mkdir(parents=True,exist_ok=True)
(probe/'Cargo.toml').write_text('''[package]
name="latin-bridge-probe"
version="0.0.0"
edition="2021"
[lib]
crate-type=["cdylib"]
[dependencies]
mikui-text={path="../../../crates/text",features=["opentype-shaping"]}
[workspace]
''')
(probe/'src/lib.rs').write_text(r'''
use std::{sync::Arc,num::NonZeroUsize};
use mikui_text::{CompositeTextSystem, LayoutSpec};
use mikui_text::shaping::opentype::{layout_latin_span,LatinLayoutError};
const FONT: &[u8]=include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
#[no_mangle]
pub extern "C" fn probe(which:u32)->f32 {
 let mut system=CompositeTextSystem::new();
 let font_id=system.register_sfnt_face(Arc::from(FONT),0).unwrap();
 let spec=LayoutSpec {font_id,font_size_px:23.0,line_height_px:40.0,..Default::default()};
 let cap=NonZeroUsize::new(2).unwrap();
 let source="éffi fi fl q́ é́ é ";
 let layout=layout_latin_span(&system,source,&spec,None,cap).unwrap();
 match which {
  0=>layout.measured().logical_width_px,
  1=>layout.measured().runs.iter().map(|r|r.glyphs.len()).sum::<usize>() as f32,
  2=>layout.source_ranges()[1].1.start as f32,
  3=>layout.source_ranges()[9].0.end as f32,
  4=>layout.measured().runs.iter().flat_map(|r|&r.glyphs).nth(11).unwrap().y_offset_px,
  _=>if matches!(layout_latin_span(&system,source,&spec,Some(10000.0),cap),Err(LatinLayoutError::Wrapping)) {1.0} else {0.0}
 }
}
''')
shutil.copyfile(root/'Cargo.lock',probe/'Cargo.lock')
rustc=pathlib.Path(subprocess.check_output([str(pathlib.Path.home()/'.cargo/bin/rustup'),'which','--toolchain','stable','rustc'],text=True).strip())
env=os.environ.copy()
env.update(CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',CARGO_PROFILE_RELEASE_DEBUG='0',CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_DEV_BUILD_OVERRIDE_DEBUG='0',CARGO_TARGET_DIR=str(root/'target/issue302-probe'),RUSTC=str(rustc),RUSTDOC=str(rustc.with_name('rustdoc')),TMPDIR=str(evidence/'tmp'))
env['PATH']=str(rustc.parent)+os.pathsep+env['PATH']
cargo=str(rustc.with_name('cargo'))
subprocess.run([cargo,'metadata','--manifest-path',str(probe/'Cargo.toml'),'--format-version','1','--offline'],env=env,stdout=subprocess.DEVNULL,check=True)
subprocess.run([cargo,'build','--manifest-path',str(probe/'Cargo.toml'),'--release','--locked','--target','wasm32-unknown-unknown'],env=env,check=True)
wasm=root/'target/issue302-probe/wasm32-unknown-unknown/release/latin_bridge_probe.wasm'
script="WebAssembly.instantiate(require('fs').readFileSync(process.argv[1]),{}).then(r=>console.log(JSON.stringify(Array.from({length:6},(_,i)=>r.instance.exports.probe(i)))))"
actual=json.loads(subprocess.check_output(['node','-e',script,str(wasm)],text=True))
expected=[11449*23/2000,15,1,20,392*23/2000,1]
assert all(abs(a-e)<0.0001 for a,e in zip(actual,expected)), (actual,expected)
(evidence/'wasm-execution.json').write_text(json.dumps(dict(actual=actual,expected=expected),indent=2)+'\n')
print('wasm bridge execution',actual)
