#!/bin/sh
# Writes every golden trace with the oracle, twice, and fails if a run is not
# reproducible.
#
# Usage: scenarios.sh <oracle-binary> <traces-dir>
#
# Each line is one trace: its name, then the oracle's arguments. A new
# scenario needs a matching entry in tests/golden_traces.rs.
# SPDX-License-Identifier: GPL-3.0-only
set -eu

oracle=$1
out=$2
mkdir -p "$out"

scenario() {
	name=$1
	shift
	"$oracle" "$@" > "$out/$name.jsonl" 2>/dev/null
	"$oracle" "$@" 2>/dev/null | cmp -s - "$out/$name.jsonl" || {
		echo "$name: two runs differ" >&2
		exit 1
	}
	echo "$name: $(wc -l < "$out/$name.jsonl") records"
}

# Legacy's defaults (target point 70, margin time 192 s), Arle against Arle.
scenario tsu-default --seed 5 --cpu-seed 5
# Custom room options, other Characters, and the lower peer id on Seat 2.
scenario tsu-custom-options --seed 4 --cpu-seed 4 \
	--target-point 30 --margin-time 16 --required-chain 2 \
	--characters 0,17 --ids 7,3
# Fever: Accord (every piece shape) against Rulue (quadruplets and big
# pieces), with the gauge starting at 6 so that fevers come early.
scenario fever-default --rule-set fever --seed 1 --cpu-seed 1 \
	--target-point 120 --characters 0,17 --initial-fever-count 6
# Fever 15th, the same Characters.
scenario fever15-default --rule-set fever15 --seed 2 --cpu-seed 2 \
	--target-point 120 --characters 0,17 --initial-fever-count 6
# Endless Fever VS: every Seat in fever from the first piece, for good. The
# match outlasts the 99 seconds of fever time it starts with.
scenario efvs-default --rule-set efvs --seed 6 --cpu-seed 6 \
	--target-point 120 --characters 0,17
