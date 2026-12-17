#!/usr/bin/env bash
# Interop check: puyovs-net's Transport against a peer built on C ENet 1.3.6.
#
#   crates/puyovs-net/tests/enet-interop/run.sh [work-dir]
#
# Fetches the ENet 1.3.6 sources (pinned by SHA-256), builds peer.c against
# them with the system C compiler, then runs the ignored `enet_interop` test
# with PUYOVS_ENET_PEER pointing at the peer. Linux and macOS only. The work
# dir defaults to target/enet-interop and is reused between runs.
set -euo pipefail

ENET_URL="https://github.com/lsalzman/enet/archive/refs/tags/v1.3.6.tar.gz"
ENET_SHA256="49f5db717879eb97640c267949e42391dcdc580d3fc1ec2b9aa0380647c8924e"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../../../.." && pwd)"
work="${1:-$repo/target/enet-interop}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"

tarball="$work/enet-1.3.6.tar.gz"
src="$work/enet-1.3.6"
peer="$work/enet-peer"

if [ ! -f "$tarball" ]; then
    curl -sSLf -o "$tarball.part" "$ENET_URL"
    mv "$tarball.part" "$tarball"
fi
if command -v sha256sum >/dev/null; then
    actual="$(sha256sum "$tarball" | cut -d' ' -f1)"
else
    actual="$(shasum -a 256 "$tarball" | cut -d' ' -f1)"
fi
if [ "$actual" != "$ENET_SHA256" ]; then
    echo "enet-1.3.6.tar.gz: SHA-256 mismatch (got $actual)" >&2
    exit 1
fi
rm -rf "$src"
tar xzf "$tarball" -C "$work"

# What ENet's configure script would detect on a modern Linux or macOS.
defines=(-DHAS_SOCKLEN_T=1 -DHAS_POLL=1 -DHAS_FCNTL=1 -DHAS_MSGHDR_FLAGS=1
         -DHAS_GETADDRINFO=1 -DHAS_GETNAMEINFO=1)
"${CC:-cc}" -O1 -w "${defines[@]}" -I"$src/include" -o "$peer" "$here/peer.c" \
    "$src"/{callbacks,compress,host,list,packet,peer,protocol,unix}.c

PUYOVS_ENET_PEER="$peer" cargo test -p puyovs-net --test enet_interop -- --ignored
