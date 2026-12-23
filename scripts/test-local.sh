#!/usr/bin/env bash
# The overnight test, on your own computer (free; no GitHub minutes).
#
#   scripts/test-local.sh          # about 1 hour
#   scripts/test-local.sh 0.25     # about 15 minutes
#   scripts/test-local.sh 7        # a full night
#
# The number is hours of stress testing; the other checks add a few minutes. Project sketches
# are compiled too if arduino-cli is installed (Setup in Mix Flasher installs it).
set -uo pipefail
cd "$(dirname "$0")/.."

hours="${1:-1}"
secs=$(awk -v h="$hours" 'BEGIN { s = int(h * 3600); if (s < 10) s = 10; print s }')
log="test-local-$(date +%Y%m%d-%H%M).log"
results=()

step() {
    local name="$1"; shift
    echo "=== $name" | tee -a "$log"
    if "$@" >>"$log" 2>&1; then results+=("OK      $name"); else results+=("FAILED  $name"); fi
}

step "Lint" cargo clippy --locked --workspace --all-targets -- -D warnings
step "Tests" cargo test --locked --workspace
step "Every system in Install a system still downloads" cargo test --locked -p fb-core -- --ignored live_catalogue_resolves --nocapture

if command -v arduino-cli >/dev/null; then
    compile_all() {
        arduino-cli config init --overwrite >/dev/null
        arduino-cli config add board_manager.additional_urls \
            https://espressif.github.io/arduino-esp32/package_esp32_index.json \
            https://github.com/earlephilhower/arduino-pico/releases/download/global/package_rp2040_index.json
        arduino-cli core update-index
        arduino-cli core install arduino:avr esp32:esp32 rp2040:rp2040
        arduino-cli lib install IRremote LedControl LiquidCrystal MFRC522 Servo SimpleDHT
        local fail=0
        while read -r ino; do
            local dir fqbn
            dir=$(dirname "$ino")
            case "$dir" in
                */esp32*) fqbn=esp32:esp32:esp32 ;;
                */picow-*) fqbn=rp2040:rp2040:rpipicow ;;
                */pico/*) fqbn=rp2040:rp2040:rpipico ;;
                *) fqbn=arduino:avr:uno ;;
            esac
            if arduino-cli compile --fqbn "$fqbn" "$dir"; then echo "OK $dir"; else echo "FAILED $dir"; fail=1; fi
        done < <(find projects -name '*.ino' | sort)
        return $fail
    }
    step "Every project compiles for its board" compile_all
else
    results+=("SKIPPED Every project compiles (arduino-cli not installed)")
fi

export FB_STRESS_SECS=$secs FB_STRESS_SEED=$RANDOM$RANDOM
step "Stress for $hours h (random input, simulated days of sensing)" cargo test --locked --release -p fb-core stress -- --ignored --nocapture

echo
echo "Results (full log: $log)"
printf '  %s\n' "${results[@]}"
grep -E "rounds of random input|simulated hours" "$log" | sed 's/^/  /'
! printf '%s\n' "${results[@]}" | grep -q '^FAILED'
