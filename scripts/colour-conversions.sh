#!/bin/sh
# Lists every definition of an sRGB transfer or colour conversion outside
# `crates/color`, grouped as pinned shader copies and others (#1242).
#
# Searches *.rs, *.wgsl, *.js and *.mjs for the sRGB transfer thresholds and
# constants and the OKLab/OKLCH and WCAG luminance matrix coefficients,
# skipping target/, node_modules/ and .git/. Run from anywhere.
#
#   scripts/colour-conversions.sh
set -eu

cd "$(dirname "$0")/.."

# Transfer: 0.04045 0.0031308 12.92 1.055 0.055 (also written without the
# leading zero in JS). OKLab: the Ottosson matrices' leading coefficients.
# WCAG relative luminance: 0.2126 / 0.7152 / 0.0722.
PATTERN='(0?\.04045|0?\.0031308|12\.92|1\.055|0?\.055[^0-9]|0\.4122214708|0\.2104542553|0\.39633778|4\.0767417|0\.2126[^0-9]|0\.7152|0\.0722)'

hits=$(grep -rnE "$PATTERN" \
	--include='*.rs' --include='*.wgsl' --include='*.js' --include='*.mjs' \
	--exclude-dir=target --exclude-dir=node_modules --exclude-dir=.git \
	. 2>/dev/null | sed 's|^\./||' | grep -v '^crates/color/' | sort -t: -k1,1 -k2,2n || true)

echo "== Shader copies (pinned to mikui-color by crates/graphics/src/render/colour_transfer_pin.rs"
echo "   and crates/vector2d-wgpu/tests/colour_transfer_pin.rs) =="
printf '%s\n' "$hits" | grep -E '^crates/[^:]*\.wgsl:' | cut -c1-150 || true
echo
echo "== Others =="
printf '%s\n' "$hits" | grep -vE '^crates/[^:]*\.wgsl:' | cut -c1-150 || true
