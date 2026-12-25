# What the scripts that record times share: the state of the machine. Source
# it; it does nothing by itself. `ME` names the script in its messages.

die() {
    echo "$ME: $*" >&2
    exit 1
}

# Exact process names. macOS keeps 16 characters of a name, hence the last one.
BUILDERS='cargo|rustc|clippy-driver|wasm-pack|wasm-bindgen-test-runner|wasm-bindgen-tes'
building() { pgrep -x "$BUILDERS" >/dev/null; }
load_average() { sysctl -n vm.loadavg | tr -d '{}' | xargs; }
refuse_if_building() {
    if building; then
        die "a cargo, rustc, clippy or wasm test process is running ($1); not measuring"
    fi
}

# wait_for_settled_load <1-minute limit> <deadline in seconds>
wait_for_settled_load() {
    local deadline=$((SECONDS + $2)) load
    echo "Waiting for the 1-minute load average to settle under $1"
    while :; do
        refuse_if_building "while waiting for the load to settle"
        load=$(load_average)
        awk -v l="${load%% *}" -v m="$1" 'BEGIN { exit !(l < m) }' && break
        [ "$SECONDS" -lt "$deadline" ] ||
            die "load average is still ${load%% *} after ${2}s (limit $1)"
        sleep 5
    done
}

# The machine and the toolchain, as one JSON object.
machine_facts() {
    local low_power_mode
    low_power_mode=$(pmset -g | awk '$1 == "lowpowermode" { print $2 }')
    jq -n \
        --arg cpu "$(sysctl -n machdep.cpu.brand_string)" \
        --argjson memory "$(sysctl -n hw.memsize)" \
        --argjson cores "$(sysctl -n hw.logicalcpu)" \
        --arg os "$(sw_vers -productName) $(sw_vers -productVersion) ($(sw_vers -buildVersion))" \
        --arg power_source "$(pmset -g batt | sed -n "1s/.*'\(.*\)'.*/\1/p")" \
        --argjson low_power_mode "${low_power_mode:-null}" \
        --arg rustc "$(rustc --version)" \
        '{
            cpu: $cpu,
            memory_bytes: $memory,
            logical_cores: $cores,
            os: $os,
            power_source: $power_source,
            low_power_mode: $low_power_mode,
            rustc: $rustc
        }'
}
