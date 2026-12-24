#!/bin/sh
# Runs the measurements of the comparison trial. It builds nothing:
#
#   cargo build --release --locked -p mikui-core \
#       --example trial_time --example trial_memory
#   sh crates/core/examples/trial_measure.sh target/release/examples [part...]
#
# Parts: main, layout, scaling, checks, memory. Without a part, all of them.
# It fails when a self-check or the growth of the seven components does.
# Times are in microseconds: median, 95th percentile, worst.
set -eu

bin=${1:?"the directory of the built examples"}
shift
[ $# -gt 0 ] || set -- main layout scaling checks memory
[ -x "$bin/trial_time" ] && [ -x "$bin/trial_memory" ] || {
    echo "trial_time and trial_memory are not built in $bin" >&2
    exit 1
}
out=$(mktemp)
sums=$(mktemp)
trap 'rm -f "$out" "$sums"' EXIT

machine() {
    echo "-- $1: $(date '+%Y-%m-%d %H:%M:%S')"
    echo "chip: $(/usr/sbin/sysctl -n machdep.cpu.brand_string)"
    echo "power: $(/usr/bin/pmset -g batt | head -1)"
    echo "load: $(/usr/sbin/sysctl -n vm.loadavg)"
    ps -Ao comm= | awk -F/ '$NF == "rustc" || $NF == "cargo" || $NF ~ /^clang/ { n++ }
        END { printf "running rustc/cargo/clang: %d\n", n }'
}

# One case in $1 fresh processes, one after the other; the rest is the case.
# Prints each process, then per part the median of medians and the worst.
cases() {
    processes=$1
    shift
    : >"$out"
    i=0
    while [ $i -lt "$processes" ]; do
        i=$((i + 1))
        "$bin/trial_time" "$@" >>"$out"
    done
    awk '{ printf "  %-22s %-18s median %9.1f  p95 %9.1f  worst %9.1f\n", $1, $2, $3, $4, $5 }' "$out"
    for part in $(awk '{ print $2 }' "$out" | awk '!seen[$0]++'); do
        awk -v part="$part" '$2 == part { print $3, $5 }' "$out" | sort -n | awk -v name="$1-$2-$3-$4" -v part="$part" '
            { median[NR] = $1; if ($2 + 0 > worst) worst = $2 + 0 }
            END { printf "= %-22s %-18s median-of-medians %9.1f  worst %9.1f\n", name, part, median[int((NR + 1) / 2)], worst }'
    done
}

machine before
for wanted in "$@"; do
    echo
    echo "## $wanted"
    case $wanted in
    main)
        # 300 rows, 5 processes, 20 warm-up and 200 measured runs each.
        # Way B has no header, footer, selection or cell classes.
        # Table S, with row selection, has way A only.
        for table in T M S; do
            [ $table = S ] || "$bin/trial_time" A $table equal 300
            for operation in same longer none sort; do
                for way in A B; do
                    [ $table = S ] && [ $way = B ] && continue
                    cases 5 $way $table $operation 300
                done
            done
        done
        ;;
    layout)
        # The existing layout with a fixed text measure (7 px a character,
        # 16 px a line), viewport 1200 by 800. The trees of both ways are
        # equal, so way A's is used.
        for table in T M S; do
            cases 5 A $table layout 300
        done
        ;;
    scaling)
        # One process each, medians are what counts. 1 row inserted in the
        # middle goes with the same change of a cell.
        # Tables M and S, the larger ones.
        for table in M S; do
            for operation in same insert; do
                cases 1 A $table $operation 300 40
                cases 1 A $table $operation 1000 20
                cases 1 A $table $operation 3000 10
            done
        done
        ;;
    checks)
        # skip: build and drop without comparing, must be faster than same.
        # sleep: 1 ms inside the timed part, must show. Allocator: the memory
        # part must end with nothing left.
        for way in A B; do
            : >"$sums"
            for operation in same skip sleep; do
                cases 1 $way M $operation 300 40
                awk '$2 == "sum" { print $3 }' "$out" >>"$sums"
            done
            awk -v way=$way '{ sum[NR] = $1 } END {
                faster = sum[2] < sum[1]
                shows = sum[3] - sum[1] >= 900
                printf "check way %s: skip faster than same: %s\n", way, faster ? "yes" : "NO"
                printf "check way %s: 1 ms sleep shows: %s (+%.1f us)\n", way, shows ? "yes" : "NO", sum[3] - sum[1]
                exit !(NR == 3 && faster && shows)
            }' "$sums"
        done
        ;;
    memory)
        for table in T M; do
            for way in A B; do
                "$bin/trial_memory" $table $way
            done
        done
        # The library warns on stderr about class tokens it does not know
        # each time this view is lowered; the warnings are counted, not printed.
        "$bin/trial_memory" seven 2>"$out" || {
            tail -n 20 "$out" >&2
            exit 1
        }
        echo "lines on stderr: $(wc -l <"$out" | tr -d ' ')"
        ;;
    *)
        echo "unknown part: $wanted" >&2
        exit 1
        ;;
    esac
done
echo
machine after
