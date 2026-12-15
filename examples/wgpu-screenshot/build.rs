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

    let set = |key: &str, value: &str| println!("cargo:rustc-env={key}={value}");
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
