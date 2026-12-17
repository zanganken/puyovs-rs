# Task: Build 31 with Rust Advertisements on subchannel 82

Artifacts for [issue 25](https://github.com/zanganken/puyovs-rs/issues/25). Throwaway branch cut from `task/23-b31-live-test`, never merged.

- `pvs_wire.py`: the task 23 harness, with an `--advertise` option added to `proxy` mode. For each named account, the proxy plays the Rust Client's side of [ADR 0007](../../adr/0007-rust-advertisement-on-a-rust-only-subchannel.md). It sends `rs|1` as `PT_MESCHANNELPEER` on subchannel 82, using that client's own id: to every other peer in a join reply, and to each peer that joins later. Typing `adv <name> [chan-substring]` on stdin re-sends to every peer in that client's channels, `who` prints the tracked channels and statuses, and `note <text>` writes a marker line to the log. The log tags each injected message `ADV[...]`, with the sender and receiver status at send time, and tags each delivery the server relays `RS-RECV`. Anything a Build 31 client sends on subchannel 82 by itself is tagged `SUB82-FROM-CLIENT`.

## Setup

1. Run the task 23 server image (fresh database, so the accounts get registered again):
   `docker.exe run -d --name pvs-t25 -p 127.0.0.1:2425:2424/udp pvs-t23-server`
2. Run the proxy in WSL:
   `python3 -I pvs_wire.py proxy --advertise t25a t25c --log /tmp/t25/proxy-b31.log`
3. Start the three Build 31 copies on Windows (`C:\Users\ohers\pvs-t23\a`, `b`, `c`), type `127.0.0.1` in the Server box, and register `t25a`, `t25b` and `t25c`.

`t25a` and `t25c` act as Rust Clients. `t25b` stays a plain Legacy Client that only receives.

## Checklist

For each step, check that nothing shows up (in the chat, the user list, a dialog, the game) and nothing stalls.

1. **Lobby.** Log in `t25b`, then `t25a`, then `t25c`. `t25a` advertises to `t25b` through its join reply, and to `t25c` when `t25c` joins. `t25c` advertises to both.
2. **Room, players.** `t25a` challenges `t25b` to a friendly Tsu match. `t25a` advertises to `t25b` (sender and receiver both seated players).
3. **Mid-Match.** During a Match, type `adv t25a PVSM` a few times.
4. **Between Matches.** On the result screen and during the Rematch, type `adv t25a PVSM`. Play at least 3 Matches with Rematch.
5. **Spectator.** `t25c` joins as a Spectator. `t25c` advertises to both players while its status is still 0, and `t25a` advertises to `t25c` (receiver at status 0).
6. **From and to a Spectator.** Mid-Match, type `adv t25c PVSM` (sender status 2) and `adv t25a PVSM` (receiver status 2). Let a Rematch run while the Spectator watches.

**Server relay.** Each `ADV` should be followed by an `RS-RECV` at the receiver, `MESCHANNELPEER from=<sender id> sub=82 ch=<same> 'rs|1'`.

## Result (2026-12-13)

Passed. Run as above, except that the proxy was restarted once after the first lobby step to fix stdin command reading (`[restart: stdin fix]` in `proxy-b31.log`), and the three clients logged in again. Peer ids after the restart: `t25b` 4, `t25a` 5, `t25c` 6.

- `proxy-b31.log`: the whole session, with `NOTE` lines marking each step. `server-run.log`: the server's stdout.
- 208 Rust Advertisements were injected, and every one reached its receiver as `MESCHANNELPEER from=<sender> sub=82 ch=<same> 'rs|1'`.
- No Build 31 client ever sent anything on subchannel 82, and nothing showed up or stalled on any screen (driving dev).
