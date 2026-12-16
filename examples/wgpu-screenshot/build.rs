// #276: bakes the source identity of this build into the screenshot binary
// so `shadcn-parity-screenshot --component ...` can write it into its own
// manifest, rather than a later script labelling it from an operator-supplied
// commit. Git only, no network; an unavailable git yields empty strings the
// manifest then reports as unknown (never as verified).
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Workspace build inputs outside `crates` that change what this binary is
/// built from: the workspace manifest and lockfile, cargo config, the
/// toolchain pin and the direct `atoms-on-wgpu` path dependency. The parity
/// and screenshot example trees are deliberately NOT here: they are the
/// fixture overlay a candidate is allowed to differ in (their working tree
/// still has to be clean, see `dirty_paths`).
const BUILD_INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    ".cargo",
    "rust-toolchain.toml",
    "rust-toolchain",
    "examples/atoms-on-wgpu",
];

/// `path=object-id` (or `path=-` when absent at that revision) for every build
/// input, `None` when git cannot resolve the revision at all.
fn build_inputs(rev: &str) -> Option<String> {
    git(&["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")])?;
    Some(
        BUILD_INPUTS
            .iter()
            .map(|path| {
                let id = git(&["rev-parse", "--verify", "-q", &format!("{rev}:{path}")])
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| "-".to_string());
                format!("{path}={id}")
            })
            .collect::<Vec<_>>()
            .join(";"),
    )
}

fn main() {
    // A path that never exists keeps this script rerunning on every build, so
    // the embedded head, trees and dirty state cannot go stale after a commit.
    println!("cargo:rerun-if-changed=.always-rerun-this-path-does-not-exist");
    println!("cargo:rerun-if-env-changed=MIKUI_PARITY_CANDIDATE");

    let tree = |path: &str| git(&["rev-parse", &format!("HEAD:{path}")]).unwrap_or_default();
    let dirty_paths = git(&[
        "status",
        "--porcelain=v1",
        "-uall",
        "--",
        ":(top)crates",
        ":(top)examples/shadcn-parity",
        ":(top)examples/wgpu-screenshot",
        ":(top)Cargo.toml",
        ":(top)Cargo.lock",
        ":(top).cargo",
        ":(top)rust-toolchain.toml",
        ":(top)rust-toolchain",
        ":(top)examples/atoms-on-wgpu",
    ]);
    // "unknown" when git could not answer; otherwise the count of dirty paths.
    let dirty = dirty_paths
        .map(|s| s.lines().filter(|l| !l.is_empty()).count().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let production = tree("crates");
    let candidate = std::env::var("MIKUI_PARITY_CANDIDATE").unwrap_or_default();
    let candidate_tree = if candidate.is_empty() {
        String::new()
    } else {
        git(&["rev-parse", &format!("{candidate}:crates")]).unwrap_or_default()
    };
    let matches =
        !production.is_empty() && !candidate_tree.is_empty() && production == candidate_tree;

    // Empty (never "matching") when either side cannot be resolved by git.
    let head_inputs = build_inputs("HEAD").unwrap_or_default();
    let candidate_inputs = if candidate.is_empty() {
        String::new()
    } else {
        build_inputs(&candidate).unwrap_or_default()
    };
    let inputs_match =
        !head_inputs.is_empty() && !candidate_inputs.is_empty() && head_inputs == candidate_inputs;

    let set = |key: &str, value: &str| println!("cargo:rustc-env={key}={value}");
    set("MIKUI_BUILD_INPUTS", &head_inputs);
    set("MIKUI_BUILD_CANDIDATE_INPUTS", &candidate_inputs);
    set(
        "MIKUI_BUILD_INPUTS_MATCH_CANDIDATE",
        if inputs_match { "true" } else { "false" },
    );
    set(
        "MIKUI_BUILD_HEAD",
        &git(&["rev-parse", "HEAD"]).unwrap_or_default(),
    );
    set("MIKUI_BUILD_PRODUCTION_TREE", &production);
    set("MIKUI_BUILD_PARITY_TREE", &tree("examples/shadcn-parity"));
    set(
        "MIKUI_BUILD_SCREENSHOT_TREE",
        &tree("examples/wgpu-screenshot"),
    );
    set("MIKUI_BUILD_DIRTY_PATHS", &dirty);
    set("MIKUI_BUILD_CANDIDATE", &candidate);
    set("MIKUI_BUILD_CANDIDATE_TREE", &candidate_tree);
    set(
        "MIKUI_BUILD_PRODUCTION_MATCHES_CANDIDATE",
        if matches { "true" } else { "false" },
    );
}
