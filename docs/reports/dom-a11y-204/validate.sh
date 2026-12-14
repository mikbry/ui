#!/bin/sh
# Run from the repository root. Separate primary backends; never all-features workspace.
set -eu
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p target/dom-a11y-probe/checks
failures=0
resume=${VALIDATE_FROM:-}
run() {
  name=$1
  shift
  if [ -n "$resume" ]; then
    if [ "$name" != "$resume" ]; then return; fi
    resume=
  fi
  printf '%s\n' "RUN $name"
  if "$@" >"target/dom-a11y-probe/checks/$name.log" 2>&1; then
    printf '%s\n' "PASS $name"
  else
    tail -60 "target/dom-a11y-probe/checks/$name.log"
    printf '%s\n' "FAIL $name"
    failures=$((failures + 1))
  fi
}
run fmt cargo fmt --all -- --check
run js-syntax node --check examples/web-recipe-smoke/check-dom-a11y.mjs
for action in test build clippy; do
  if [ "$action" = clippy ]; then
    run workspace-clippy cargo clippy --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets -- -D warnings
  else
    run "workspace-$action" cargo "$action" --locked --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py
  fi
done
for package in console-showcase web-showcase native-showcase mikui-py; do
  run "$package-test" cargo test --locked -p "$package"
  run "$package-build" cargo build --locked -p "$package"
  run "$package-clippy" cargo clippy --locked -p "$package" --all-targets -- -D warnings
done
for package in mikui-core mikui-runtime mikui-text mikui-web mikui-console mikui-vector2d mikui-vector2d-wgpu; do
  run "$package-features-test" cargo test --locked -p "$package" --all-features
  run "$package-features-build" cargo build --locked -p "$package" --all-features
  run "$package-features-clippy" cargo clippy --locked -p "$package" --all-features --all-targets -- -D warnings
done
run wgpu-no-default-test cargo test --locked -p mikui-wgpu --no-default-features --features winit
run wgpu-no-default-build cargo build --locked -p mikui-wgpu --no-default-features --features winit
run wgpu-no-default-clippy cargo clippy --locked -p mikui-wgpu --no-default-features --features winit --all-targets -- -D warnings
# gpu-tests is compile-only: do not claim a Vulkan/physical GPU execution here.
run wgpu-features-compile cargo test --locked -p mikui-wgpu --all-features --no-run
run wgpu-features-build cargo build --locked -p mikui-wgpu --all-features
run wgpu-features-clippy cargo clippy --locked -p mikui-wgpu --all-features --all-targets -- -D warnings
for package in mikui-c mikui; do
  for feature in web console; do
    run "$package-$feature-test" cargo test --locked -p "$package" --no-default-features --features "$feature"
    run "$package-$feature-build" cargo build --locked -p "$package" --no-default-features --features "$feature"
    run "$package-$feature-clippy" cargo clippy --locked -p "$package" --no-default-features --features "$feature" --all-targets -- -D warnings
  done
done
for feature in wgpu wgpu,slug; do
  run "bridge-$feature-test" cargo test --locked -p mikui --no-default-features --features "$feature"
  run "bridge-$feature-build" cargo build --locked -p mikui --no-default-features --features "$feature"
  run "bridge-$feature-clippy" cargo clippy --locked -p mikui --no-default-features --features "$feature" --all-targets -- -D warnings
done
run bridge-no-default-test cargo test --locked -p mikui --no-default-features
run bridge-no-default-build cargo build --locked -p mikui --no-default-features
run bridge-no-default-clippy cargo clippy --locked -p mikui --no-default-features --all-targets -- -D warnings
run wasm-dom-clippy cargo clippy --locked -p web-recipe-smoke --target wasm32-unknown-unknown --all-targets -- -D warnings
run wasm-no-slug-clippy cargo clippy --locked -p mikui-wgpu --target wasm32-unknown-unknown --no-default-features --lib -- -D warnings
run wasm-webgpu-clippy cargo clippy --locked -p mikui-web --target wasm32-unknown-unknown --features webgpu --lib -- -D warnings
run wasm-shaping-clippy cargo clippy --locked -p mikui-text --target wasm32-unknown-unknown --features opentype-shaping --all-targets -- -D warnings
if [ -n "$resume" ]; then printf '%s\n' 'Unknown VALIDATE_FROM check'; exit 1; fi
if [ "$failures" -ne 0 ]; then printf '%s\n' "FAIL $failures checks"; exit 1; fi
printf '%s\n' 'PASS selected compile/native checks (browser AX execution is separate)'
