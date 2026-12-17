# Task: Build 31 with a trailing `update|` field, and ranked pairing across versions

Artifacts for [issue 23](https://github.com/zanganken/puyovs-rs/issues/23). Throwaway branch, never merged.

- `pvs_wire.py`: the harness. Talks the PVS_ENet protocol through ctypes over `libenet.so` built from upstream `ThirdParty/enet` (`gcc -O2 -fPIC -shared -DHAS_SOCKLEN_T -DHAS_POLL -DHAS_GETADDRINFO -DHAS_GETNAMEINFO -DHAS_FCNTL -Iinclude *.c` minus `win32.c`). `proxy` mode forwards every packet and appends `|rs:1` to game-channel `update|` messages from chosen accounts. `ranked` mode runs scripted clients through the ranked queue.
- `Dockerfile`: the deployment's server image, pinned to `debian:bookworm`, with the recompiled August 2017 `PuyoVSServer.exe` copied in (the exe isn't committed). Published on `127.0.0.1:2425`.
- `ranked-*.log`: ranked runs (`<v1>-<v2>` = versions sent by the two bots).
- `proxy-b31.log`: the Build 31 session. `t23a` challenges `t23b` (proxied with injection), 4 Matches with rematches, then `t23c` joins as a spectator at ~619 s.
- `server-*.log`: the server's stdout.
