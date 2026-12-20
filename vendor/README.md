# Vendored crates

## gilrs-core 0.6.8

Upstream: https://gitlab.com/gilrs-project/gilrs, commit `07e286e24b046cf39e5c367daa2770b805a64692`
(the crates.io 0.6.8 package). License: Apache-2.0 or MIT, at your option
(`gilrs-core/LICENSE-APACHE`, `gilrs-core/LICENSE-MIT`). Used through
`[patch.crates-io]` in the workspace `Cargo.toml`, so bevy_gilrs and gilrs stay as published.

**What changed:** only `src/platform/windows_wgi/gamepad.rs` (lines marked `PATCHED (puyovs-rs)`).
On the WGI `Gamepad` path, each poll also reads the controller's `RawGameController` switch
(hat) and adds its direction's D-pad bits to the `Gamepad` reading's `Buttons`. The `Reading`
timestamp check covers both readings. For the Nintendo Switch Pro Controller (057e:2009) only,
Menu (Start) and View (Select) come from the raw buttons 9 (+) and 8 (−) instead of the `Gamepad`
view's Menu and View bits, which Windows sets from Home and Capture.

**Why:** Windows gives some HID pads, e.g. the Nintendo Switch Pro Controller (057e:2009) with
Steam closed, a `Gamepad` view whose `Buttons` have no D-pad bit while the hat is on a diagonal.
The same controller's `RawGameController` reports the diagonal on its EightWay switch. gilrs-core
uses the `Gamepad` reading whenever `Gamepad::FromGameController` succeeds, so holding a diagonal
sent no event at all. On the same pad, the `Gamepad` view maps Home to Menu and Capture to View and
drops + and −, so Home acted as Start and Capture as Select. The raw numbering (8 = −, 9 = +,
12 = Home, 13 = Capture) is the one in SDL's Windows entry for this pad and in `pad-probe --wgi`
on hardware. Switching the pad to gilrs's raw path with the SDL entry instead was rejected: that
entry maps by position (South = the button labelled B) and takes ZL/ZR as digital buttons, so it
would change the face buttons and triggers that work now. Linux and macOS
code is unchanged.

**Tests:** `puyovs_hat_tests` and `puyovs_switch_pro_tests` at the end of that file. Windows only:
`cargo test --manifest-path vendor/gilrs-core/Cargo.toml --lib` (CI runs it on Windows).

**Dropping the patch:** once a gilrs-core release fixes this, delete `vendor/gilrs-core`, the
`[patch.crates-io]` entry and this section.
