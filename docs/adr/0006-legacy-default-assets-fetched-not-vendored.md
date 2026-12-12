# Legacy default assets are fetched from upstream at build time, not vendored

The Rust Client ships the same default assets as the Legacy Client (the `Default` puyo skin, the `Forest` background, the `Default` sound set and most of `Data/`), so it looks and sounds the same out of the box. Those files carry no licence, and some look SEGA-derived. So this repo never commits them. A build step fetches them from `puyonexus/puyovs` at a pinned commit, and a `NOTICE` marks them as upstream's, unlicensed, and outside this repo's GPL-3.0. Release builds still redistribute them: that risk is accepted, as the Legacy Client has lived with it.

## Considered Options

- **Original or CC0 stand-ins**: GPL-clean, but the Rust Client would look and sound unlike the game players know.
- **Vendoring the files into this repo**: simpler, but this public repo would publish unlicensed, possibly SEGA-derived art itself, and their provenance would blur into the GPL tree.
- **Asking upstream to license them**: dropped, because upstream can't grant rights to the SEGA-derived parts.

## Consequences

Swapping in original defaults later means changing the pin's source, not rewriting history. `arial.ttf`, the `.ico` files, `Lobby/Settings.json` and `Language/` are not fetched.
