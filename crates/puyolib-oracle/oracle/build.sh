#!/bin/sh
# Builds the headless Puyolib oracle from the pinned Legacy Source commit.
#
# Usage: build.sh <legacy-source-git-checkout> <build-dir>
#
# The checkout is only read (`git archive` of LEGACY_COMMIT), never changed.
# Needs g++ (C++17) and zlib headers. Writes <build-dir>/oracle.
# SPDX-License-Identifier: GPL-3.0-only
set -eu

here=$(cd "$(dirname "$0")" && pwd)
legacy=$1
build=$2
commit=$(cat "$here/LEGACY_COMMIT")
jobs=${ORACLE_JOBS:-4}
cxx=${CXX:-g++}
# Plain SSE x86-64 floats, as the Legacy Source's own builds: no -ffast-math.
flags="-std=c++17 -O1 -w"

mkdir -p "$build"
rm -rf "$build/src" "$build/obj"
mkdir -p "$build/src" "$build/obj"
git -C "$legacy" archive "$commit" Puyolib PVS_ENet | tar -x -C "$build/src"

# Puyolib's own file list (Puyolib/CMakeLists.txt), headers dropped. Its
# `main.cpp` is empty; PVS_ENet is replaced by the stand-in in oracle.cpp.
sources=$(sed -n 's/^ *\([A-Za-z/]*\.cpp\)$/\1/p' "$build/src/Puyolib/CMakeLists.txt")
for s in $sources; do echo "$s"; done |
	xargs -P "$jobs" -I{} sh -c \
		'o="$0/obj/$(echo "{}" | tr / _).o"; '"$cxx $flags"' -c "$0/src/Puyolib/{}" -o "$o"' "$build"

"$cxx" $flags -DLEGACY_COMMIT="\"$commit\"" -I"$build/src" -c "$here/oracle.cpp" -o "$build/obj/oracle.o"

wraps="-Wl,--wrap=_ZN4ppvs5Field15animateParticleEv"
wraps="$wraps -Wl,--wrap=_ZN4ppvs9ChainWord6showAtEffi"
wraps="$wraps -Wl,--wrap=_ZN15MersenneTwister13genrand_real1Ev"
"$cxx" -o "$build/oracle" "$build"/obj/*.o $wraps -lz
echo "built $build/oracle from Legacy Source $commit"
