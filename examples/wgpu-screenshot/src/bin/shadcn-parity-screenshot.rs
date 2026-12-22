//! Native-GPU screenshot of `examples/shadcn-parity`'s actual canvas-pane
//! fixture (#542):
//!
//! ```sh
//! cargo run -p wgpu-screenshot --release --features offscreen --bin shadcn-parity-screenshot
//! ```
//!
//! `examples/wgpu-screenshot`'s main binary (`src/main.rs`, #354) already
//! proved out `OffscreenRenderer`/`capture_scene_rgba`/PNG-writing/
//! `manifest.json` against `examples/showcase-common`'s own gallery
//! sections — this binary reuses that exact pipeline, but against
//! `shadcn-parity`'s `canvas_root()` tree instead: the same Card/Button/
//! Input/ScrollArea shape and Lato font registration
//! `examples/shadcn-parity`'s `canvas_demo::canvas_start` mounts into the
//! real WebGPU canvas pane (`webgpu.html`) in a browser.
//!
//! The point (see issue #542's own motivation): every other "ground truth"
//! screenshot of that fixture goes through headless Chrome + WASM +
//! swiftshader software Vulkan — this binary instead drives `mikui-graphics`'s
//! `OffscreenRenderer` directly against a *real* native GPU adapter (Metal
//! on macOS, Vulkan elsewhere), so a native-GPU-vs-browser/WASM rendering
//! divergence (the #512 disabled-opacity saga's own category of bug) is
//! something a developer can now screenshot and compare, not just suspect.
//!
//! Not a pixel-diff tool against `shadcn.html` or the browser WebGPU
//! capture — this just produces the native-rendered PNGs; comparing them is
//! a manual/follow-up step (see `examples/shadcn-parity`'s own
//! `capture.mjs`/`compare-computed-styles.mjs` pipeline for that half).

// GPU-free state reach/observe logic (#1210); compiled without `offscreen`
// so its tests run under a plain `cargo test -p wgpu-screenshot`.
#[allow(dead_code)]
#[path = "../shadcn_parity_state.rs"]
mod shadcn_parity_state;

// #1214: measured box and text line from the walked tree; GPU-free, so its
// tests also run without `offscreen`.
#[allow(dead_code)]
#[path = "../shadcn_parity_measure.rs"]
mod shadcn_parity_measure;

/// `--component` argument parsing and the checks that need no GPU (a known
/// component, a reachable state). Compiled in every build so an invalid
/// request fails, naming what is wrong, whether or not `offscreen` is on.
#[cfg_attr(not(feature = "offscreen"), allow(dead_code))]
mod component_args {
    use std::path::PathBuf;

    pub struct Args {
        pub component: String,
        pub themes: Vec<String>,
        pub widths: Vec<f32>,
        pub states: Vec<String>,
        pub scales: Vec<String>,
        pub directions: Vec<String>,
        pub group_widths: Vec<u32>,
        /// `None`: the tree's natural content height.
        pub height: Option<u32>,
        /// Leave a focused text field's caret out of the capture.
        pub hide_caret: bool,
        pub out_dir: PathBuf,
    }

    fn parse(args: &[String]) -> Result<Args, String> {
        let mut out = Args {
            component: String::new(),
            themes: Vec::new(),
            widths: Vec::new(),
            states: Vec::new(),
            scales: Vec::new(),
            directions: Vec::new(),
            group_widths: Vec::new(),
            height: None,
            hide_caret: false,
            out_dir: PathBuf::from("target/parity/native"),
        };
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let (key, inline) = match arg.split_once('=') {
                Some((k, v)) => (k.to_string(), Some(v.to_string())),
                None => (arg.clone(), None),
            };
            let mut value = || {
                inline
                    .clone()
                    .or_else(|| it.next().cloned())
                    .ok_or_else(|| format!("{key} needs a value"))
            };
            match key.as_str() {
                "--component" => out.component = value()?,
                "--theme" => match value()?.as_str() {
                    "both" => out.themes.extend(["light".to_string(), "dark".to_string()]),
                    t @ ("light" | "dark") => out.themes.push(t.to_string()),
                    other => return Err(format!("unknown theme {other:?}")),
                },
                "--width" => {
                    let v = value()?;
                    out.widths
                        .push(v.parse().map_err(|_| format!("bad width {v:?}"))?);
                }
                "--state" => out.states.push(value()?),
                "--scale" => out.scales.push(value()?),
                "--direction" => out.directions.push(value()?),
                "--group-width" => {
                    let v = value()?;
                    let px: u32 = v.parse().map_err(|_| format!("bad group width {v:?}"))?;
                    if px == 0 || !px.is_multiple_of(4) {
                        return Err(format!("group width {px} must be a positive multiple of 4"));
                    }
                    out.group_widths.push(px);
                }
                "--height" => {
                    let v = value()?;
                    let px: u32 = v.parse().map_err(|_| format!("bad height {v:?}"))?;
                    if px == 0 {
                        return Err("height must be positive".to_string());
                    }
                    out.height = Some(px);
                }
                "--hide-caret" => match inline {
                    None => out.hide_caret = true,
                    Some(_) => return Err("--hide-caret takes no value".to_string()),
                },
                "--out-dir" => out.out_dir = PathBuf::from(value()?),
                other => return Err(format!("unknown argument {other:?}")),
            }
        }
        if out.themes.is_empty() {
            out.themes = vec!["light".into(), "dark".into()];
        }
        if out.widths.is_empty() {
            // The DOM runner's two viewports (desktop 1280, narrow 500).
            out.widths = vec![1280.0, 500.0];
        }
        if out.group_widths.is_empty() {
            out.group_widths.push(320);
        }
        for (list, default) in [
            (&mut out.states, "idle"),
            (&mut out.scales, "1"),
            (&mut out.directions, "ltr"),
        ] {
            if list.is_empty() {
                list.push(default.to_string());
            }
        }
        Ok(out)
    }

    /// Parse the arguments and fail, before anything is written, on an
    /// unsupported component or a state this tool cannot reach.
    pub fn validate(args: &[String]) -> Result<Args, String> {
        let args = parse(args)?;
        if shadcn_parity::native_component_root(
            &args.component,
            true,
            mikui_core::layout::Direction::Ltr,
            80,
        )
        .is_none()
        {
            return Err(format!(
                "unsupported native component {:?}; supported: card, button, input, \
                 input-group, badge, scroll, toggle",
                args.component
            ));
        }
        for state in &args.states {
            super::shadcn_parity_state::check_reachable(&args.component, state)?;
        }
        Ok(args)
    }
}

/// Whether the arguments ask for the per-component mode.
fn component_mode(args: &[String]) -> bool {
    args.iter()
        .any(|a| a == "--component" || a.starts_with("--component="))
}

#[cfg(not(feature = "offscreen"))]
fn main() {
    // Argument and state errors come first, so an unreachable state is
    // reported as such in every build, not hidden behind the feature message.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if component_mode(&args) {
        if let Err(err) = component_args::validate(&args) {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
    eprintln!(
        "shadcn-parity-screenshot requires the `offscreen` feature (OffscreenRenderer) — \
         run with `cargo run -p wgpu-screenshot --release --features offscreen \
         --bin shadcn-parity-screenshot`."
    );
    std::process::exit(1);
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::Path;

    // #276: `--component <id>` selects the per-component native parity mode;
    // without it this binary keeps its original aggregate canvas capture
    // (same fixture, output directory and manifest format).
    let args: Vec<String> = std::env::args().skip(1).collect();
    if component_mode(&args) {
        return component::run(&args);
    }

    let out_dir = Path::new("examples/wgpu-screenshot/screenshots/shadcn-parity");
    std::fs::create_dir_all(out_dir)?;

    let (text_system, lato, lato_bold, lato_medium) = build_text_system();
    let text_system = text_system.as_ref();

    // `examples/shadcn-parity/index.html`'s own default canvas-pane width
    // (`data-width="1280"`, `aria-pressed="true"` — the "Desktop (1280px)"
    // toggle) — the same 1280 CSS px `capture.mjs`/`webgpu-smoke.mjs` already
    // treat as this fixture's canonical desktop viewport.
    let width = 1280.0_f32;

    // #587: `harness: true` — this binary exists to pixel-diff against
    // `shadcn.html`, so it keeps the fixture-only `parity-*` marker
    // classes `canvas_root()`'s own doc comment describes.
    let core = mikui_core::components::Mikui::new().child(shadcn_parity::canvas_root(true));
    let registry = mikui_graphics::WgpuRendererRegistry::with_defaults();

    // First pass: layout only, to measure this tree's natural content
    // height the same way `mikui_web::canvas::CanvasApp::rebuild_and_render`
    // does for the real wasm canvas pane (`crates/web/src/canvas.rs:818`) —
    // `mikui_graphics::natural_content_height`'s own doc comment explains why a
    // single walk at any viewport height already reports every node's true,
    // unclamped rect (nothing in this fixture clips against viewport
    // height; `ScrollArea` has its own fixed `h-48`), so the height handed
    // to this measuring pass is never a real constraint, just tall enough
    // to not matter. Theme is irrelevant to layout, so `light_theme()` here
    // is an arbitrary pick, not a second theme-specific measurement.
    let empty_scroll_offsets = std::collections::HashMap::new();
    let measure_options = walk_options(
        width,
        4096.0,
        shadcn_parity::light_theme(),
        None,
        text_system,
        lato,
        lato_bold,
        lato_medium,
        &empty_scroll_offsets,
    );
    let measured = mikui_graphics::walk_app_tree(core.tree(), &registry, &measure_options)?;
    let height = mikui_graphics::natural_content_height(core.tree(), &measured.layouts);

    let themes: [(&str, mikui_graphics::WgpuTheme); 2] = [
        ("light", shadcn_parity::light_theme()),
        ("dark", shadcn_parity::dark_theme()),
    ];
    let mut shots = Vec::with_capacity(themes.len());
    for (name, theme) in themes {
        shots.push(capture_theme(
            name,
            theme,
            text_system,
            lato,
            lato_bold,
            lato_medium,
            core.tree(),
            &registry,
            width,
            height,
            out_dir,
        )?);
    }

    write_manifest(&out_dir.join("manifest.json"), &shots)?;
    Ok(())
}

/// #276: per-component native parity capture. Usage:
///
/// ```sh
/// cargo run -p wgpu-screenshot --release --features offscreen \
///   --bin shadcn-parity-screenshot -- --component input-group \
///   [--theme light|dark|both] [--width 1280 --width 500] [--state idle] \
///   [--scale 1] [--direction ltr|rtl] [--out-dir target/parity/native]
/// ```
///
/// Add `--no-default-features` for the bitmap text lane (Slug is the
/// default). Writes one PNG per theme and width plus
/// `<out-dir>/<component>/manifest.json` (`mikui-parity-native/1`) with
/// provenance (text lane, font, adapter, backend) and the captured layout
/// rects. States are reached through real input and observed before the
/// capture (`idle`, and `focus-visible` via keyboard Tab on a headless app, see
/// `shadcn_parity_state`); any other state fails the run before anything is
/// written, naming the state. Each capture's `state` is the observed one. A
/// scale other than 1 is listed under `unsupported`, never rendered as
/// something else. Direction: the recipe is wrapped in the shared
/// `DirectionProvider` and each capture's `direction` is read back from the
/// lowered tree (`requestedDirection` is the flag). The renderer boundary is
/// `walk_app_tree`: it receives the tree, so the scope is not lost at the
/// screenshot entry point; flex rows mirror through the layout crate's
/// `is_rtl(node)` and the walker paints from that. Input Group specific
/// mirroring (block rows, action hit strips) lives in `layout`'s input-group
/// code and only exists on a candidate that carries it. A manifest means "captured", not "verified": nothing
/// here compares a capture against the pinned reference.
#[cfg(feature = "offscreen")]
mod component {
    use super::{build_text_system, natural_height, page_background, walk_options, write_png};
    /// Streaming SHA-256 of this very executable, so the manifest binds the
    /// pixels to the binary that produced them (std only; no new dependency).
    mod identity {
        use std::io::Read;

        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];

        fn compress(h: &mut [u32; 8], block: &[u8]) {
            let mut w = [0u32; 64];
            for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
                w[i] = u32::from_be_bytes(*chunk);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ (!e & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
                *slot = slot.wrapping_add(v);
            }
        }

        /// Lower-case hex SHA-256 of everything `reader` yields.
        pub fn sha256_hex(mut reader: impl Read) -> std::io::Result<String> {
            let mut h: [u32; 8] = [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ];
            let mut buf = vec![0u8; 1 << 20];
            let mut pending: Vec<u8> = Vec::with_capacity(128);
            let mut total: u64 = 0;
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                total += n as u64;
                pending.extend_from_slice(&buf[..n]);
                let whole = pending.len() / 64 * 64;
                for block in pending[..whole].chunks_exact(64) {
                    compress(&mut h, block);
                }
                pending.drain(..whole);
            }
            pending.push(0x80);
            while pending.len() % 64 != 56 {
                pending.push(0);
            }
            pending.extend_from_slice(&(total * 8).to_be_bytes());
            for block in pending.chunks_exact(64) {
                compress(&mut h, block);
            }
            Ok(h.iter().map(|v| format!("{v:08x}")).collect())
        }

        /// SHA-256 of the running executable, `None` if it cannot be read.
        pub fn self_digest() -> Option<String> {
            let file = std::fs::File::open(std::env::current_exe().ok()?).ok()?;
            sha256_hex(std::io::BufReader::new(file)).ok()
        }

        #[cfg(test)]
        mod tests {
            use super::sha256_hex;

            #[test]
            fn sha256_matches_known_vectors() {
                assert_eq!(
                    sha256_hex(&b""[..]).unwrap(),
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
                );
                assert_eq!(
                    sha256_hex(&b"abc"[..]).unwrap(),
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                );
                let long = vec![b'a'; 1_000_000];
                assert_eq!(
                    sha256_hex(&long[..]).unwrap(),
                    "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
                );
            }
        }
    }

    /// The `build` block of the manifest: what the binary itself knows about
    /// its source (baked by `build.rs`) and its own bytes. `verified` is true
    /// only for a clean tree whose production crates equal the stated
    /// candidate's and whose executable could be hashed.
    fn build_block(profile: &str, lane: &str) -> String {
        let dirty = env!("MIKUI_BUILD_DIRTY_PATHS");
        let digest = identity::self_digest();
        let matches = env!("MIKUI_BUILD_PRODUCTION_MATCHES_CANDIDATE") == "true";
        // Workspace build inputs outside `crates` (manifest, lockfile, cargo
        // config, toolchain, the direct `atoms-on-wgpu` dependency) must equal
        // the candidate's; only the parity/screenshot fixture trees may differ.
        let inputs_match = env!("MIKUI_BUILD_INPUTS_MATCH_CANDIDATE") == "true";
        let verified = dirty == "0" && matches && inputs_match && digest.is_some();
        format!(
            "{{\"schema\":\"mikui-parity-native-build/1\",\"lane\":{},\"profile\":{},\"head\":{},\"productionTree\":{},\"parityFixtureTree\":{},\"screenshotTree\":{},\"dirtyPaths\":{},\"candidate\":{},\"candidateProductionTree\":{},\"productionMatchesCandidate\":{},\"buildInputs\":{},\"candidateBuildInputs\":{},\"inputsMatchCandidate\":{},\"binarySha256\":{},\"verified\":{}}}",
            json_str(lane),
            json_str(profile),
            json_str(env!("MIKUI_BUILD_HEAD")),
            json_str(env!("MIKUI_BUILD_PRODUCTION_TREE")),
            json_str(env!("MIKUI_BUILD_PARITY_TREE")),
            json_str(env!("MIKUI_BUILD_SCREENSHOT_TREE")),
            json_str(dirty),
            json_str(env!("MIKUI_BUILD_CANDIDATE")),
            json_str(env!("MIKUI_BUILD_CANDIDATE_TREE")),
            matches,
            json_str(env!("MIKUI_BUILD_INPUTS")),
            json_str(env!("MIKUI_BUILD_CANDIDATE_INPUTS")),
            inputs_match,
            digest.map_or("null".to_string(), |d| json_str(&d)),
            verified
        )
    }

    fn json_str(s: &str) -> String {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }

    /// The direction the lowered tree actually resolves for the component
    /// (read from the tree's scope, not echoed from `--direction`).
    fn resolved_direction(tree: &mikui_runtime::AppTree, component: &str) -> &'static str {
        tree.nodes()
            .find(|node| match component {
                "input-group" => node.class.raw().starts_with("input-group "),
                other => super::shadcn_parity_measure::marker(other)
                    .is_some_and(|m| node.class.raw().split_whitespace().any(|c| c == m)),
            })
            .map(|node| tree.direction(node.id).as_str())
            .unwrap_or("unknown")
    }

    /// `(role, rect)` for the nodes a parity consumer compares, derived from
    /// the real lowered tree's classes and kinds — never from fixture markers.
    fn layout_fields(
        tree: &mikui_runtime::AppTree,
        layouts: &[mikui_graphics::NodeLayout],
    ) -> Vec<(String, mikui_graphics::Rect)> {
        use mikui_runtime::NodeKind;
        let mut out = Vec::new();
        for l in layouts {
            let Some(node) = tree.get(l.node) else {
                continue;
            };
            let class = node.class.raw();
            let role = match &node.kind {
                _ if class.starts_with("input-group-row ") => "input-group-row",
                _ if class.starts_with("input-group-start ") => "input-group-start",
                _ if class.starts_with("input-group-end ") => "input-group-end",
                _ if class.starts_with("input-group ") => "input-group",
                NodeKind::TextField(_) => "editor",
                NodeKind::Custom { type_name, .. } if type_name == "textarea" => "editor",
                NodeKind::Button(_) => "action",
                NodeKind::Text(_) => "text",
                _ => continue,
            };
            out.push((role.to_string(), l.rect));
        }
        out
    }

    fn theme_for_measure(name: &str) -> mikui_graphics::WgpuTheme {
        shadcn_parity::theme_for(Some(name))
    }

    /// SHA-256 of the embedded Lato faces; empty in the bitmap lane.
    fn font_digests() -> std::io::Result<Vec<(&'static str, String)>> {
        #[cfg(feature = "slug")]
        {
            [
                ("Lato-Regular.ttf", super::LATO_TTF),
                ("Lato-Medium.ttf", super::LATO_MEDIUM_TTF),
                ("Lato-Bold.ttf", super::LATO_BOLD_TTF),
            ]
            .into_iter()
            .map(|(file, bytes)| Ok((file, identity::sha256_hex(bytes)?)))
            .collect()
        }
        #[cfg(not(feature = "slug"))]
        {
            Ok(Vec::new())
        }
    }

    pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
        // Fails on an unsupported component or unreachable state before any
        // directory or file is made.
        let args = super::component_args::validate(args)?;
        let lane = if cfg!(feature = "slug") {
            "slug"
        } else {
            "bitmap"
        };
        let font = if cfg!(feature = "slug") {
            "Lato"
        } else {
            "bitmap fallback"
        };
        let dir = args.out_dir.join(&args.component);
        std::fs::create_dir_all(&dir)?;

        let mut unsupported: Vec<(String, String, String)> = Vec::new();
        for scale in args.scales.iter().filter(|s| *s != "1") {
            unsupported.push((
                "scale".into(),
                scale.clone(),
                "OffscreenRenderer captures at logical scale 1 only".into(),
            ));
        }
        // Only ltr and rtl exist; the group is wrapped in the shared
        // DirectionProvider for each, and the manifest records the direction
        // read back from the lowered tree.
        let mut directions: Vec<(&str, mikui_core::layout::Direction)> = Vec::new();
        for dir_ in &args.directions {
            match dir_.as_str() {
                "ltr" => directions.push(("ltr", mikui_core::layout::Direction::Ltr)),
                "rtl" => directions.push(("rtl", mikui_core::layout::Direction::Rtl)),
                other => unsupported.push((
                    "direction".into(),
                    other.to_string(),
                    "only ltr and rtl are valid directions".into(),
                )),
            }
        }

        let (text_system_arc, lato, lato_bold, lato_medium) = build_text_system();
        let text_system = text_system_arc.as_ref();
        let registry = mikui_graphics::WgpuRendererRegistry::with_defaults();
        let empty = std::collections::HashMap::new();

        let mut captures = Vec::new();
        let combos: Vec<(&str, mikui_core::layout::Direction, u32)> = directions
            .iter()
            .flat_map(|&(n, d)| args.group_widths.iter().map(move |&g| (n, d, g)))
            .collect();
        for &(dir_name, dir_value, group_width) in &combos {
            let core = mikui_core::components::Mikui::new().child(
                shadcn_parity::native_component_root(
                    &args.component,
                    true,
                    dir_value,
                    group_width / 4,
                )
                .expect("component checked above"),
            );
            let resolved = resolved_direction(core.tree(), &args.component);
            for &width in &args.widths {
                let measure = walk_options(
                    width,
                    4096.0,
                    shadcn_parity::light_theme(),
                    None,
                    text_system,
                    lato,
                    lato_bold,
                    lato_medium,
                    &empty,
                );
                let measured = mikui_graphics::walk_app_tree(core.tree(), &registry, &measure)?;
                let natural = natural_height(core.tree(), &measured.layouts);
                let height = args.height.map_or(natural, |h| h as f32);
                if height < natural {
                    return Err(format!(
                        "--height {height} would crop the {natural}px tall component"
                    )
                    .into());
                }
                for theme_name in &args.themes {
                    let theme = shadcn_parity::theme_for(Some(theme_name));
                    let backdrop = page_background(&theme);
                    let options = walk_options(
                        width,
                        height,
                        theme,
                        Some(backdrop),
                        text_system,
                        lato,
                        lato_bold,
                        lato_medium,
                        &empty,
                    );
                    let output = mikui_graphics::walk_app_tree(core.tree(), &registry, &options)?;
                    let layout = layout_fields(core.tree(), &output.layouts)
                        .into_iter()
                        .map(|(role, r)| {
                            format!(
                                "{{\"role\":{},\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
                                json_str(&role),
                                r.origin.x,
                                r.origin.y,
                                r.size.width,
                                r.size.height
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    for state in &args.states {
                        // idle: the plain walk above; any other state: the
                        // frame of a headless app that reached it via input.
                        let observed = if state == "idle" {
                            None
                        } else {
                            Some(super::shadcn_parity_state::reach_and_observe(
                                &super::shadcn_parity_state::Config {
                                    component: args.component.clone(),
                                    direction: dir_value,
                                    max_w_step: group_width / 4,
                                    theme: shadcn_parity::theme_for(Some(theme_name)),
                                    width: width as u32,
                                    height: height as u32,
                                    text_system: text_system_arc.clone(),
                                    font: lato,
                                    font_bold: lato_bold,
                                    font_medium: lato_medium,
                                    hide_caret: args.hide_caret,
                                },
                                state,
                            )?)
                        };
                        let scene = observed.as_ref().map_or(&output.scene, |o| &o.scene);
                        let offscreen = mikui_graphics::OffscreenRenderer::with_backends(
                            wgpu::Backends::PRIMARY,
                            width as u32,
                            height as u32,
                        )?;
                        let info = offscreen.adapter_info();
                        let pixels = mikui_graphics::capture_scene_rgba_with_slug_weights(
                            &offscreen,
                            scene,
                            text_system,
                            lato,
                            lato_bold,
                            lato_medium,
                            Some(backdrop),
                        )?;
                        // #1214: size, theme, box and text line as observed on
                        // this capture, for the six compared families.
                        let size = offscreen.size();
                        if pixels.len() != size.0 as usize * size.1 as usize * 4 {
                            return Err("readback size differs from the render target".into());
                        }
                        let observed_theme = if pixels[0] < 128 { "dark" } else { "light" };
                        let measure_json = match super::shadcn_parity_measure::marker(
                            &args.component,
                        ) {
                            Some(_) => {
                                let m = super::shadcn_parity_measure::measure(
                                    &args.component,
                                    core.tree(),
                                    &output.layouts,
                                    scene,
                                    &theme_for_measure(theme_name),
                                    text_system,
                                    [lato, lato_medium, lato_bold],
                                )?;
                                format!(
                                        ",\"pixels\":{{\"width\":{},\"height\":{}}},\"observedTheme\":{},\"measure\":{}",
                                        size.0,
                                        size.1,
                                        json_str(observed_theme),
                                        m.to_json()
                                    )
                            }
                            None => String::new(),
                        };
                        // ltr keeps the original file names; rtl gets a suffix.
                        let mut suffix = if dir_name == "ltr" {
                            String::new()
                        } else {
                            format!("-{dir_name}")
                        };
                        if group_width != 320 {
                            suffix.push_str(&format!("-gw{group_width}"));
                        }
                        if state != "idle" {
                            suffix.push_str(&format!("-{state}"));
                        }
                        let file = format!(
                            "native-{}-{lane}-{theme_name}-{}{suffix}.png",
                            args.component, width as u32
                        );
                        write_png(&dir.join(&file), width as u32, height as u32, &pixels)?;
                        println!("wrote {}", dir.join(&file).display());
                        let observation = match observed.as_ref().and_then(|o| o.via.zip(o.focused))
                        {
                            Some((via, (role, _))) => format!(
                                "\"stateObserved\":true,\"observedVia\":{},\"focusedRole\":{},\"caretHidden\":{}",
                                json_str(via),
                                json_str(role),
                                args.hide_caret && role == "input"
                            ),
                            None => "\"stateObserved\":true".to_string(),
                        };
                        captures.push(format!(
                    "{{\"file\":{},\"theme\":{},\"viewport\":{{\"width\":{},\"height\":{},\"scale\":1}},\"state\":{},{},\"direction\":{},\"requestedDirection\":{},\"groupWidth\":{},\"backend\":\"native-wgpu\",\"textLane\":{},\"profile\":{},\"font\":{},\"adapter\":{},\"graphicsBackend\":{},\"deviceType\":{},\"layout\":[{}]{}}}",
                    json_str(&file), json_str(theme_name), width as u32, height as u32,
                    json_str(state), observation,
                    json_str(resolved), json_str(dir_name), group_width,
                    json_str(lane), json_str(if cfg!(debug_assertions) { "dev" } else { "release" }), json_str(font), json_str(&info.name),
                    json_str(&format!("{:?}", info.backend)),
                    json_str(&format!("{:?}", info.device_type)), layout, measure_json
                ));
                    }
                }
            }
        }
        let unsupported_json = unsupported
            .iter()
            .map(|(k, v, why)| {
                format!(
                    "{{\"input\":{},\"value\":{},\"status\":\"unsupported\",\"reason\":{}}}",
                    json_str(k),
                    json_str(v),
                    json_str(why)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let fonts = font_digests()?
            .iter()
            .map(|(file, digest)| format!("{}:{}", json_str(file), json_str(digest)))
            .collect::<Vec<_>>()
            .join(",");
        let manifest = format!(
            "{{\"schema\":\"mikui-parity-native/1\",\"host\":{{\"os\":{},\"arch\":{}}},\"fontDigests\":{{{}}},\"component\":{},\"status\":\"captured\",\"note\":\"captured, not compared: no pixel or layout comparison against the pinned reference is made here\",\"command\":{},\"build\":{},\"captures\":[{}],\"unsupported\":[{}]}}\n",
            json_str(std::env::consts::OS),
            json_str(std::env::consts::ARCH),
            fonts,
            json_str(&args.component),
            json_str(&format!(
                "cargo run -p wgpu-screenshot --release{} --features offscreen --bin shadcn-parity-screenshot -- --component {}",
                if cfg!(feature = "slug") { "" } else { " --no-default-features" },
                args.component
            )),
            build_block(if cfg!(debug_assertions) { "dev" } else { "release" }, lane),
            captures.join(","),
            unsupported_json
        );
        let path = dir.join(format!("manifest-{lane}.json"));
        std::fs::write(&path, manifest)?;
        println!("wrote {}", path.display());
        Ok(())
    }
}

/// One capture's recorded metadata, mirroring `wgpu-screenshot`'s own
/// `main.rs::Shot` shape (#354) — see that struct's doc comment for why:
/// goldens here are adapter-specific, so this is the record future-you (or
/// a native-vs-browser comparison) checks against.
#[cfg(feature = "offscreen")]
struct Shot {
    name: String,
    width: u32,
    height: u32,
    theme: String,
    adapter_name: String,
    backend: String,
    device_type: String,
}

/// Natural content height of a laid-out tree (see `main`'s measuring pass).
#[cfg(feature = "offscreen")]
fn natural_height(tree: &mikui_runtime::AppTree, layouts: &[mikui_graphics::NodeLayout]) -> f32 {
    mikui_graphics::natural_content_height(tree, layouts)
}

/// The real page background behind this fixture's canvas in a browser
/// (#542) — `shadcn-parity`'s `light_theme()`/`dark_theme()` both set
/// `tokens.surface` to the exact sRGB conversion of shadcn's own
/// `tokens.css` `--background` for that mode (pure white for light;
/// `WgpuTheme::dark()`'s near-black `rgb(10, 10, 10)` for dark, itself
/// `oklch(0.145 0 0)`'s conversion), forced opaque — `surface` itself is
/// never fully transparent, this just documents the invariant at the call
/// site. Used both as this capture's actual GPU clear color (`offscreen`
/// never otherwise paints a page-background quad of its own — `canvas_root`
/// wraps the fixture in a plain `p-6` margin, no `bg-*` class, same as the
/// real canvas pane) and as `WalkOptions::root_backdrop`, so a disabled
/// control's dim bakes against the exact color this binary actually clears
/// to, not this crate's unrelated fixed native-window chrome color
/// (`native_clear_color`) — nothing here has a native window, so that
/// color was never the right backdrop to guess against in the first place.
#[cfg(feature = "offscreen")]
fn page_background(theme: &mikui_graphics::WgpuTheme) -> mikui_graphics::Color {
    mikui_graphics::Color {
        a: 1.0,
        ..theme.tokens.surface
    }
}

/// Build `WalkOptions` for a single walk of `shadcn_parity::canvas_root()`'s
/// tree — every field but `viewport`/`theme`/`root_backdrop` is the same
/// idle/no-interaction default every other headless `walk_app_tree` caller
/// in this repo already uses (no hover/armed/focus, caret off, no in-flight
/// focus-ring fade, no scroll offset). `blend_space: Linear` matches
/// `WgpuApp`'s own native rebuild path (`crates/graphics/src/app.rs`), not the
/// browser/embedded `SrgbDirect` path — this binary captures the *native*
/// GPU rendering, so it must blend the same way `WgpuApp` itself does.
#[cfg(feature = "offscreen")]
#[allow(clippy::too_many_arguments)]
fn walk_options<'a>(
    width: f32,
    height: f32,
    theme: mikui_graphics::WgpuTheme,
    root_backdrop: Option<mikui_graphics::Color>,
    text_system: &'a dyn mikui_text::TextSystem,
    // `None` under `--no-default-features` (no `slug`) — see
    // `build_text_system`'s own doc comment for why this must track the
    // `slug` feature exactly, not be unconditionally `Some`.
    lato: Option<mikui_text::FontId>,
    lato_bold: Option<mikui_text::FontId>,
    lato_medium: Option<mikui_text::FontId>,
    // Never actually scrolled (this capture has no interactive host to
    // scroll it) — owned by the caller so `WalkOptions`'s own borrow can
    // outlive this function, rather than referencing a `HashMap::new()`
    // temporary dropped at the end of this call.
    empty_scroll_offsets: &'a std::collections::HashMap<mikui_runtime::NodeId, f32>,
) -> mikui_graphics::WalkOptions<'a> {
    mikui_graphics::WalkOptions {
        viewport: mikui_graphics::Size::new(width, height),
        theme,
        text_system,
        slug_font_id: lato,
        slug_font_id_bold: lato_bold,
        slug_font_id_medium: lato_medium,
        caret_visible: false,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: empty_scroll_offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop,
        blend_space: mikui_graphics::BlendSpace::Linear,
    }
}

/// Walk `tree` fresh under `theme` at `width`×`height`, capture it through
/// #106's offscreen harness (`OffscreenRenderer::with_backends`/
/// `capture_scene_rgba_with_slug_weights` — the bold/medium-aware sibling
/// #542 added to `mikui-graphics`, since the Card title's `font-semibold` and
/// every Button label need their own registered Lato weight, not just the
/// regular face `capture_scene_rgba` alone selects), and write it to
/// `<out_dir>/shadcn-parity-<name>.png`.
#[cfg(feature = "offscreen")]
#[allow(clippy::too_many_arguments)]
fn capture_theme(
    name: &str,
    theme: mikui_graphics::WgpuTheme,
    text_system: &dyn mikui_text::TextSystem,
    lato: Option<mikui_text::FontId>,
    lato_bold: Option<mikui_text::FontId>,
    lato_medium: Option<mikui_text::FontId>,
    tree: &mikui_runtime::AppTree,
    registry: &mikui_graphics::WgpuRendererRegistry,
    width: f32,
    height: f32,
    out_dir: &std::path::Path,
) -> Result<Shot, Box<dyn std::error::Error>> {
    let backdrop = page_background(&theme);
    let empty_scroll_offsets = std::collections::HashMap::new();
    let options = walk_options(
        width,
        height,
        theme,
        Some(backdrop),
        text_system,
        lato,
        lato_bold,
        lato_medium,
        &empty_scroll_offsets,
    );
    let output = mikui_graphics::walk_app_tree(tree, registry, &options)?;

    let offscreen = mikui_graphics::OffscreenRenderer::with_backends(
        wgpu::Backends::PRIMARY,
        width as u32,
        height as u32,
    )?;
    let info = offscreen.adapter_info();
    eprintln!(
        "shadcn-parity-{name}: adapter={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    let shot = Shot {
        name: name.to_string(),
        width: width as u32,
        height: height as u32,
        theme: name.to_string(),
        adapter_name: info.name.clone(),
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
    };

    let pixels = mikui_graphics::capture_scene_rgba_with_slug_weights(
        &offscreen,
        &output.scene,
        text_system,
        lato,
        lato_bold,
        lato_medium,
        Some(backdrop),
    )?;

    let path = out_dir.join(format!("shadcn-parity-{name}.png"));
    write_png(&path, width as u32, height as u32, &pixels)?;
    println!("wrote {}", path.display());
    Ok(shot)
}

#[cfg(feature = "offscreen")]
fn write_manifest(
    path: &std::path::Path,
    shots: &[Shot],
) -> Result<(), Box<dyn std::error::Error>> {
    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    let mut json = String::from("{\n  \"shots\": [\n");
    for (i, shot) in shots.iter().enumerate() {
        json.push_str(&format!(
            "    {{\n      \"name\": \"shadcn-parity-{}.png\",\n      \"theme\": \"{}\",\n      \"width\": {},\n      \"height\": {},\n      \"adapter\": \"{}\",\n      \"backend\": \"{}\",\n      \"deviceType\": \"{}\"\n    }}",
            escape(&shot.name),
            escape(&shot.theme),
            shot.width,
            shot.height,
            escape(&shot.adapter_name),
            escape(&shot.backend),
            escape(&shot.device_type),
        ));
        json.push_str(if i + 1 < shots.len() { ",\n" } else { "\n" });
    }
    json.push_str("  ]\n}\n");
    std::fs::write(path, json)?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Lato (Google Fonts, SIL Open Font License 1.1) — the exact three weights
/// `examples/shadcn-parity`'s `canvas_demo` module registers for the real
/// WebGPU canvas pane (`LATO_TTF`/`LATO_BOLD_TTF`/`LATO_MEDIUM_TTF`), not
/// `wgpu-screenshot`'s own Abel-based `build_text_system()` in `main.rs` —
/// this binary captures the shadcn-parity fixture specifically, so it must
/// match that fixture's real font setup, not the unrelated gallery's.
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_BOLD_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf");
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_MEDIUM_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");

/// Slug lane on (this crate's default, mirroring `main.rs`'s own
/// `build_text_system` split): a `CompositeTextSystem` with all three Lato
/// weights registered and selected.
///
/// `--no-default-features --features offscreen` (bitmap fallback, this
/// function's `not(feature = "slug")` twin below): the bare
/// `BitmapTextSystem`, every font id `None`. This must track the `slug`
/// feature exactly, not just skip *drawing* through the registered faces —
/// `mikui_graphics::WalkOptions::slug_font_id{,_bold,_medium}` also drives
/// *measurement* (`mikui-layout`'s text metrics), so a `Some(_)` id handed
/// to the walker makes it measure every run against Lato's metrics even
/// when the `slug` feature is off and `capture_scene_rgba_with_slug_weights`
/// can only ever paint bitmap glyphs for it — a layout computed against one
/// face's metrics but painted with another's silently shifts every
/// subsequent rect (confirmed empirically: bitmap-rendered "Keyboard focus"
/// measures 113.2px wide; Lato's own metrics for the same string measure
/// 128.901px). Returning `None` here for the bitmap-fallback build keeps
/// measurement and painting on the same (bitmap) metrics, the same
/// contract `main.rs`'s own two-armed `build_text_system` already honors
/// for the gallery-section capture.
#[cfg(all(feature = "offscreen", feature = "slug"))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
) {
    let mut text_system = mikui_text::CompositeTextSystem::new();
    let lato = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato registers");
    let lato_bold = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_BOLD_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato-Bold registers");
    let lato_medium = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_MEDIUM_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato-Medium registers");
    (
        std::sync::Arc::new(text_system),
        Some(lato),
        Some(lato_bold),
        Some(lato_medium),
    )
}

/// `--no-default-features --features offscreen` (bitmap fallback): see the
/// slug-on twin above for why every font id must be `None` here, not just
/// the text system swapped.
#[cfg(all(feature = "offscreen", not(feature = "slug")))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
) {
    (
        std::sync::Arc::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
}

#[cfg(feature = "offscreen")]
fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}
