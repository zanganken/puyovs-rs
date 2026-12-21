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
# The Tsu room options the first leaves alone: 5 fixed colours, groups of 3
# pop, a higher target point and a shorter margin time.
scenario tsu-custom-colours --seed 1 --cpu-seed 1 \
	--colors 5 --puyo-to-clear 3 --target-point 120 --margin-time 96 \
	--characters 8,20 --ids 2,5
# Legacy's defaults again, with a seed whose counter-attacks land while the
# Seat they hit is compared, so that a counter landing a Tick late shows
# (Legacy Rule `counter-attack-timing`; the Fever traces show it in fever).
scenario tsu-counter-attack --seed 19 --cpu-seed 19
# Legacy's defaults, with seeds where a Seat ends its turn in the Tick its
# opponent's loss becomes final. Legacy's oracle Seats are both Local, so a
# loss waits a Tick for the other Seat's `o`; a Remote Seat takes `l` as
# final at once (Legacy Rule `win-check`). Seat 2 loses in the first, Seat 1
# in the second.
scenario tsu-loss-confirm-seat1-wins --seed 53 --cpu-seed 53
scenario tsu-loss-confirm-seat2-wins --seed 84 --cpu-seed 84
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
# Custom room options in the Fever Rule Sets: fixed colours, a puyo-to-clear
# they ignore (always 4), other target points, margin times and required
# chains, Fever power above 100 % and other starting gauges (which Endless
# Fever VS fills anyway), other Characters, and the lower peer id on Seat 2.
scenario fever-custom-options --rule-set fever --seed 5 --cpu-seed 5 \
	--target-point 90 --margin-time 64 --required-chain 2 --fever-power 192 \
	--initial-fever-count 6 --puyo-to-clear 3 --colors 3 \
	--characters 5,10 --ids 7,3
scenario fever15-custom-options --rule-set fever15 --seed 8 --cpu-seed 8 \
	--target-point 90 --margin-time 16 --required-chain 3 --fever-power 150 \
	--initial-fever-count 5 --puyo-to-clear 6 --colors 3 \
	--characters 12,0 --ids 4,9
scenario efvs-custom-options --rule-set efvs --seed 2 --cpu-seed 2 \
	--target-point 70 --margin-time 32 --required-chain 2 --fever-power 192 \
	--initial-fever-count 2 --puyo-to-clear 3 --colors 5 \
	--characters 17,5 --ids 6,2
# The Rule Sets Legacy plays without a server, steered with buttons: when
# garbage lands, comes due and falls against an offline opponent, and what the
# garbage trays show meanwhile.
scenario tsu-offline --rule-set tsu-offline --seed 9 --cpu-seed 9
scenario fever-offline --rule-set fever-offline --seed 1 --cpu-seed 1 \
	--target-point 120 --characters 0,17 --initial-fever-count 6
# In this one an attack lands on a tray in fever while garbage has come due on
# its own Seat, which it offsets first.
scenario fever-offline-late-offset --rule-set fever-offline --seed 53 --cpu-seed 53 \
	--target-point 120 --characters 5,11 --initial-fever-count 4
scenario efvs-offline --rule-set efvs-offline --seed 6 --cpu-seed 6 \
	--target-point 120 --characters 0,17
