#!/usr/bin/env bash
# The recorded runs of a real window: large data, and the live table at 10
# updates a second, at 1000 and with none. See
# docs/reports/state-real-window-1333/README.md.
#
# Usage: scripts/record-real-window.sh [--trial] [--seconds N]
#            [--only large|table] [--window appkit|winit] --out <dir>
#
#   --trial      a try-out: a locked screen or a tree with changes is accepted,
#                and the record says it is a trial
#   --seconds N  how long each table run lasts (default 600); the large data
#                streams for at most 30 of them
#   --window W   the window that is recorded: appkit (default) or winit
#
# Exit code: 0 every run is valid, 2 at least one is only a trial, 1 a failure.
# A build that runs meanwhile does not stop a run: it can only make a frame
# slower. The record says that there was one.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export LC_ALL=C
ME=record-real-window
. "$(dirname "$0")/measure-lib.sh"

# The first memory and processor reading of a run, then one a minute.
FIRST_SAMPLE=5
RECORDS=docs/reports/state-real-window-1333

trial=false
seconds=600
only=
window=appkit
out=
while [ $# -gt 0 ]; do
    case "$1" in
        --trial) trial=true ;;
        --seconds)
            [ $# -ge 2 ] || die "--seconds needs a number"
            seconds=$2
            shift
            ;;
        --only)
            [ $# -ge 2 ] || die "--only needs large or table"
            only=$2
            shift
            ;;
        --window)
            [ $# -ge 2 ] || die "--window needs appkit or winit"
            window=$2
            shift
            ;;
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
[ -n "$out" ] || die "--out <dir> is needed"
[[ $seconds =~ ^[1-9][0-9]*$ ]] || die "--seconds must be a positive number"
case "$only" in
    "") modes=(large large-close-loading table-10 table-1000 table-idle) ;;
    large) modes=(large large-close-loading) ;;
    table) modes=(table-10 table-1000 table-idle) ;;
    *) die "--only takes large or table" ;;
esac
# How the program is built and started: MIKUI_APPKIT chooses the window.
case "$window" in
    appkit)
        features=wgpu,slug
        start=(env -u MIKUI_APPKIT)
        ;;
    winit)
        features=wgpu,macos-winit,slug
        start=(env MIKUI_APPKIT=winit)
        ;;
    *) die "--window takes appkit or winit" ;;
esac

cd "$(dirname "$0")/.."
[ -z "${CI:-}" ] || die "a recorded run is not for CI"
[ "$(uname -s)" = Darwin ] || die "the record and the memory readings are macOS only"
command -v jq >/dev/null || die "jq is needed"

screen_locked() {
    # Not `grep -q`: with pipefail, closing the pipe early would hide a match.
    ioreg -n Root -d1 | grep 'CGSSessionScreenIsLocked"=Yes' >/dev/null
}
if ! $trial && screen_locked; then
    die "the screen is locked, so no frame would be drawn; unlock it, or use --trial"
fi
dirty_count() {
    git status --porcelain -uall -- . ":(exclude)$RECORDS" | wc -l | tr -d ' '
}
commit=$(git rev-parse HEAD)
crates_tree=$(git rev-parse HEAD:crates)
dirty=$(dirty_count)
if ! $trial && [ "$dirty" != 0 ]; then
    die "the tree has $dirty changed paths; commit them, or use --trial"
fi

cargo build --release --locked -p mikui --no-default-features \
    --features "$features" --example recorded_runs
program=$(cargo metadata --format-version 1 --no-deps --locked |
    jq -r .target_directory)/release/examples/recorded_runs

work=$(mktemp -d)
# A copy: a build of the other window writes to the same path.
cp "$program" "$work/recorded_runs"
program="$work/recorded_runs"
running=
awake=
cleanup() {
    local id
    for id in $running $awake; do
        kill "$id" 2>/dev/null || true
        wait "$id" 2>/dev/null || true
    done
    rm -rf "$work"
}
trap cleanup EXIT

# A display that sleeps draws nothing.
caffeinate -d -i -w $$ &
awake=$!

machine=$(machine_facts)

name="$(date -u +%Y%m%dT%H%M%SZ)-${crates_tree:0:8}"
[ ! -e "$out/$name" ] || die "the run folder $name already exists"
mkdir "$work/run"

now_ms() { jq -n 'now * 1000 | floor'; }

# sample <pid> <file>: footprint and processor time. Reading the footprint can
# pause the process, so the record keeps when it was read.
sample() {
    local from footprint cpu
    from=$(now_ms)
    footprint=$(/usr/bin/footprint -f bytes --noCategories -p "$1" 2>/dev/null |
        awk '$1 == "phys_footprint:" { print $2 }') || true
    cpu=$(ps -o cputime= -p "$1" | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }') || true
    [ -n "$footprint" ] && [ -n "$cpu" ] || return 0
    jq -nc --argjson from "$from" --argjson to "$(now_ms)" \
        --argjson footprint "$footprint" --argjson cpu "$cpu" \
        '{from_epoch_ms: $from, to_epoch_ms: $to, footprint_bytes: $footprint, cpu_s: $cpu}' >>"$2"
}

any_trial=false
for mode in "${modes[@]}"; do
    echo "Recording $mode"
    locked=false
    built=false
    screen_locked && locked=true
    load_before=$(load_average)
    : >"$work/samples"
    "${start[@]}" "$program" --record "$mode" --seconds "$seconds" \
        --out "$work/$mode.json" 2>"$work/stderr" &
    running=$!
    started=$SECONDS
    next=$FIRST_SAMPLE
    while kill -0 "$running" 2>/dev/null; do
        building && built=true
        screen_locked && locked=true
        if [ $((SECONDS - started)) -ge "$next" ]; then
            sample "$running" "$work/samples"
            next=$((next == FIRST_SAMPLE ? 60 : next + 60))
        fi
        sleep 1
    done
    if ! wait "$running"; then
        cat "$work/stderr" >&2
        die "$mode failed"
    fi
    running=

    jq -s . "$work/samples" >"$work/samples.json"
    jq --argjson trial "$trial" --argjson locked "$locked" --argjson built "$built" \
        --argjson dirty "$dirty" --arg commit "$commit" --arg crates_tree "$crates_tree" \
        --arg load_before "$load_before" --arg load_after "$(load_average)" \
        --arg features "$features" --arg window "$window" --argjson machine "$machine" \
        --slurpfile samples "$work/samples.json" '
        def load: split(" ") | map(tonumber);
        ([
            if $trial then "asked for as a trial" else empty end,
            if $locked then "the screen was locked" else empty end,
            if .build_profile != "release" then "not a release build" else empty end,
            if .frames.drawn == 0 then "no frame was drawn" else empty end,
            if .frames.skipped_after_first_drawn > 0 then
                "\(.frames.skipped_after_first_drawn) frames were skipped after the first drawn one"
            else empty end
        ]) as $why
        | .over_limit.events |= map(. as $event | . + {
            during_memory_sample: any($samples[0][];
                .from_epoch_ms <= $event.epoch_ms and $event.epoch_ms <= .to_epoch_ms)
        })
        | {
            window: $window,
            valid: ($why == []),
            trial_because: $why,
            limit_met: (.over_limit.count == 0 and .close.until_run_returns_ms <= .over_limit.limit_ms),
            commit: $commit,
            crates_tree: $crates_tree,
            dirty_paths: $dirty,
            a_build_ran_meanwhile: $built,
            features: $features,
            machine: $machine,
            load_average_before: ($load_before | load),
            load_average_after: ($load_after | load),
            samples: $samples[0]
        } + .' "$work/$mode.json" >"$work/run/$mode.json"
    jq -e .valid "$work/run/$mode.json" >/dev/null || any_trial=true
    [ "$(git rev-parse HEAD)" = "$commit" ] && [ "$(dirty_count)" = "$dirty" ] ||
        die "the tree changed during the runs; results discarded"
done

# One row for each run, in the order they ran.
{
    echo "| Run | Window | Valid | Drawn / skipped | Redraw busy, median / max ms | Redraw with the wait for a drawable, median / max ms | Wake busy, max ms | Over 16 ms (after first frame) | Close until return ms | Footprint start / last / peak MiB | Processor % | Processor at rest % | Events after 5 s | View runs |"
    echo "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    for mode in "${modes[@]}"; do
        jq -r 'def mib: if . == null then "-" else . / 1048576 | floor end;
            "| \(.mode) | \(.window) | \(if .valid then "yes" else "no, trial" end) " +
            "| \(.frames.drawn) / \(.frames.skipped) " +
            "| \(.by_kind.redraw.busy_ms.median // "-") / \(.by_kind.redraw.busy_ms.max // "-") " +
            "| \(.by_kind.redraw.elapsed_ms.median // "-") / \(.by_kind.redraw.elapsed_ms.max // "-") " +
            "| \(.by_kind.wake.busy_ms.max // "-") " +
            "| \(.over_limit.count) (\(.over_limit.after_first_frame)) " +
            "| \(.close.until_run_returns_ms) " +
            "| \(.memory.at_start.footprint_bytes | mib) / \(.memory.before_close.footprint_bytes | mib) / \(.memory.after_run.footprint_peak_bytes | mib) " +
            "| \(.processor.percent_of_one_core) " +
            "| \(.processor_at_rest.percent_of_one_core // "-") " +
            "| \(.events_after_settle) " +
            "| \(.view_runs) |"' "$work/run/$mode.json"
    done
} >"$work/run/summary.md"

mv "$work/run" "$out/$name"
chmod 755 "$out/$name"
cat "$out/$name/summary.md"
echo "Results: $out/$name"
if $any_trial; then
    echo "Not every run is valid; see trial_because in the records."
    exit 2
fi
