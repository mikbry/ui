#!/usr/bin/env bash
# Frame time and memory on two screens (#1213). See
# examples/performance-baseline/README.md.
#
# Usage: scripts/performance-baseline.sh [--build-only] [--allow-dirty] [--out <dir>]
#
#   --build-only   build both screens in release, measure nothing
#   --allow-dirty  trial run from a tree with changes; the record says so
#   --out <dir>    write the run folder under <dir>, not beside the results
#
# PERF_MAX_LOAD sets the 1-minute load average the machine has to settle under
# before measuring (default: a quarter of the logical cores).
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export LC_ALL=C

RUNS=3
SCREENS=(components native-showcase)
SETTLE_DEADLINE=300
RESULTS=examples/performance-baseline/results

die() {
    echo "performance-baseline: $*" >&2
    exit 1
}

build_only=false
allow_dirty=false
out=
while [ $# -gt 0 ]; do
    case "$1" in
        --build-only) build_only=true ;;
        --allow-dirty) allow_dirty=true ;;
        --out)
            [ $# -ge 2 ] || die "--out needs a directory"
            mkdir -p "$2"
            out=$(cd "$2" && pwd)
            shift
            ;;
        *) die "unknown argument: $1" ;;
    esac
    shift
done

cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || die "the record and the memory readings are macOS only"
command -v jq >/dev/null || die "jq is needed"

# Results of earlier runs do not change what is built.
dirty_count() {
    git status --porcelain -uall -- . ":(exclude)$RESULTS" | wc -l | tr -d ' '
}
commit=$(git rev-parse HEAD)
crates_tree=$(git rev-parse HEAD:crates)
dirty=$(dirty_count)
if ! $build_only && ! $allow_dirty && [ "$dirty" != 0 ]; then
    die "the tree has $dirty changed paths; commit them, or use --allow-dirty for a trial"
fi

# One command per screen, so features are not unified across the two.
for screen in "${SCREENS[@]}"; do
    cargo build --release --locked -p "$screen" --features screenshot
done
if $build_only; then
    echo "Built ${SCREENS[*]}"
    exit 0
fi
bin_dir=$(cargo metadata --format-version 1 --no-deps --locked | jq -r .target_directory)/release
rustc_version=$(rustc --version)

# Exact process names. macOS keeps 16 characters of a name, hence the last one.
BUILDERS='cargo|rustc|clippy-driver|wasm-pack|wasm-bindgen-test-runner|wasm-bindgen-tes'
building() { pgrep -x "$BUILDERS" >/dev/null; }
load_average() { sysctl -n vm.loadavg | tr -d '{}' | xargs; }
refuse_if_building() {
    if building; then
        die "a cargo, rustc, clippy or wasm test process is running ($1); not measuring"
    fi
}

work=$(mktemp -d)
watcher=
cleanup() {
    if [ -n "$watcher" ]; then
        kill "$watcher" 2>/dev/null || true
        wait "$watcher" 2>/dev/null || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT

refuse_if_building "before measuring"
cores=$(sysctl -n hw.logicalcpu)
load_limit=${PERF_MAX_LOAD:-$(awk -v c="$cores" 'BEGIN { print c / 4 }')}
deadline=$((SECONDS + SETTLE_DEADLINE))
echo "Waiting for the 1-minute load average to settle under $load_limit"
while :; do
    refuse_if_building "while waiting for the load to settle"
    load=$(load_average)
    awk -v l="${load%% *}" -v m="$load_limit" 'BEGIN { exit !(l < m) }' && break
    [ "$SECONDS" -lt "$deadline" ] ||
        die "load average is still ${load%% *} after ${SETTLE_DEADLINE}s (limit $load_limit)"
    sleep 5
done
load_before=$(load_average)

power_source=$(pmset -g batt | sed -n "1s/.*'\(.*\)'.*/\1/p")
low_power_mode=$(pmset -g | awk '$1 == "lowpowermode" { print $2 }')
started=$(date -u +%Y-%m-%dT%H:%M:%SZ)

# Catches a build that starts and ends within one run.
(while :; do
    if building; then : >"$work/build-seen"; fi
    sleep 1
done) &
watcher=$!

mkdir "$work/run"
for run in $(seq "$RUNS"); do
    for screen in "${SCREENS[@]}"; do
        refuse_if_building "before $screen run $run"
        file="$work/run/$screen-run$run.json"
        if ! "$bin_dir/$screen" --measure "$file" 2>"$work/stderr"; then
            cat "$work/stderr" >&2
            die "$screen run $run failed"
        fi
        refuse_if_building "after $screen run $run"
        jq -e '.build_profile == "release"
            and (.phases | length) == 4
            and all(.phases[];
                .frames as $n | all(.samples_us[]; length == $n and $n >= 300))' \
            "$file" >/dev/null || die "$screen run $run: incomplete result"
    done
done
[ ! -e "$work/build-seen" ] || die "a build started during the runs; results discarded"
[ "$(git rev-parse HEAD)" = "$commit" ] && [ "$(dirty_count)" = "$dirty" ] ||
    die "the tree changed during the runs; results discarded"
load_after=$(load_average)

jq -n \
    --arg started "$started" \
    --arg commit "$commit" \
    --arg crates_tree "$crates_tree" \
    --argjson dirty "$dirty" \
    --argjson trial "$allow_dirty" \
    --arg cpu "$(sysctl -n machdep.cpu.brand_string)" \
    --argjson memory "$(sysctl -n hw.memsize)" \
    --argjson cores "$cores" \
    --arg os "$(sw_vers -productName) $(sw_vers -productVersion) ($(sw_vers -buildVersion))" \
    --arg power_source "$power_source" \
    --argjson low_power_mode "${low_power_mode:-null}" \
    --arg rustc "$rustc_version" \
    --argjson adapter "$(jq .adapter "$work/run/${SCREENS[0]}-run1.json")" \
    --arg load_before "$load_before" \
    --arg load_after "$load_after" \
    --argjson load_limit "$load_limit" \
    --argjson runs "$RUNS" \
    'def load: split(" ") | map(tonumber);
    {
        started_utc: $started,
        commit: $commit,
        crates_tree: $crates_tree,
        dirty_paths: $dirty,
        trial: $trial,
        cpu: $cpu,
        memory_bytes: $memory,
        logical_cores: $cores,
        os: $os,
        power_source: $power_source,
        low_power_mode: $low_power_mode,
        rustc: $rustc,
        build_profile: "release",
        features: "screenshot",
        adapter: $adapter,
        load_average_before: ($load_before | load),
        load_average_after: ($load_after | load),
        load_limit_1min: $load_limit,
        runs_per_screen: $runs
    }' >"$work/run/machine.json"

name="$(date -u +%Y%m%dT%H%M%SZ)-${crates_tree:0:8}"
parent=${out:-$RESULTS}
mkdir -p "$parent"
[ ! -e "$parent/$name" ] || die "the run folder $name already exists"
mv "$work/run" "$parent/$name"
chmod 755 "$parent/$name"

echo "Median frame time in microseconds, per run:"
for screen in "${SCREENS[@]}"; do
    jq -rs --arg screen "$screen" \
        '[.[].phases] | transpose[]
        | "  \($screen) \(.[0].name): \(map(.stats_us.frame_us.median | tostring) | join(", "))"' \
        "$parent/$name/$screen"-run*.json
done
echo "Results: $parent/$name"
