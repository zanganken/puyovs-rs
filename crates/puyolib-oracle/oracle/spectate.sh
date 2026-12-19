#!/bin/sh
# Writes the `spectate|` snapshot fixtures (tests/fixtures/spectate/) with the
# oracle's --spectate option, twice, and fails if a run is not reproducible.
#
# Usage: spectate.sh <oracle-binary> <fixtures-dir>
# SPDX-License-Identifier: GPL-3.0-only
set -eu

oracle=$1
out=$2
mkdir -p "$out"
commit=$(cat "$(dirname "$0")/LEGACY_COMMIT" | cut -c1-7)

# fixture <name> <description> <oracle arguments...>
fixture() {
	name=$1
	what=$2
	shift 2
	"$oracle" "$@" > "$out/.$name.1" 2>/dev/null
	"$oracle" "$@" > "$out/.$name.2" 2>/dev/null
	cmp -s "$out/.$name.1" "$out/.$name.2" || {
		echo "$name: two runs differ" >&2
		exit 1
	}
	{
		echo "# Headless Puyolib (Legacy Source $commit): $what"
		echo "# Written by crates/puyolib-oracle/oracle/spectate.sh: oracle $*"
		echo "# Each line is \`<tick> <seat> <text>\`, Seats from 0. The p/g/n/l/fe/fc/fo"
		echo "# (and in Fever m) lines are what each Seat sent that Tick; \`spectate|\`"
		echo "# lines are \`Game::sendUpdate()\` for that Seat after that Tick."
		cat "$out/.$name.1"
	} > "$out/$name.txt"
	rm -f "$out/.$name.1" "$out/.$name.2"
	echo "$name: $(grep -c '^[0-9]* [0-9]* spectate|' "$out/$name.txt") snapshots"
}

# The oracle's tsu-default match (Arle against Arle, peer ids 1 and 2,
# Legacy's default room options).
fixture tsu-seed5 "Tsu, seed 5, CPU seed 5, the tsu-default trace's match." \
	--seed 5 --cpu-seed 5 --spectate 3120,3150,3180,3640,3870
# The same Seats with every garbage confirmation held back until Tick 1500:
# both Seats wait in WAITCONFIRMGARBAGE (46) from their fourth drop, and
# snapshots catch them there and in CHECKLOSER (43).
fixture tsu-seed5-held "Tsu, seed 5, CPU seed 5, confirmations held until Tick 1500." \
	--seed 5 --cpu-seed 5 --hold-confirms 1500 --spectate 121,400,1000,1501,1580
# Fever, Arle against Arle (doublets only), the gauge starting at 6: snapshots
# in and out of fever, in DROPGARBAGE (41), CHECKFEVER (50), PREPAREFEVER
# (51), DROPFEVER (52) and ENDFEVER (54).
fixture fever-seed1 "Fever, seed 1, CPU seed 1, Arle and Arle, target point 120, gauge from 6." \
	--rule-set fever --seed 1 --cpu-seed 1 --target-point 120 --characters 2,2 \
	--initial-fever-count 6 \
	--spectate 2140,2254,2300,2650,2700,2799,3130,3226,3265,3299,3780,3795,3809
