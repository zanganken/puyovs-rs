# Noto Sans CJK SC is bundled on every OS as the last fallback font

The client draws UI text with one bundled OFL Latin font and falls back to system fonts through Parley. The font spike (#36) showed that system fallback alone isn't enough:
- On Windows, Simplified-only Han glyphs such as 汉 came out as tofu, because the Han fallback landed on a Japanese face.
- On a Linux install without CJK fonts, all kana, Hangul and Han were tofu.
- macOS couldn't be checked, because GitHub's hosted macOS runners have no GPU.

So every package bundles **Noto Sans CJK SC** (OFL) as the last font in the fallback chain, after the Latin font and the system fonts. This departs from the spec in two ways:
- The spec says to bundle "Noto Sans CJK Regular" only on the OSes that fail. We bundle it everywhere, because macOS can't be verified and one rule is simpler to package.
- The spec says each text node is tagged with the UI language. Bevy 0.20.1 exposes no language or locale on text (Parley has one, but Bevy doesn't surface it), so for now nothing is tagged.

## Considered Options

- **System fallback only**: no package cost, but Chinese player names and the Simplified Chinese translation would show tofu on stock Windows, and every CJK script would show tofu on minimal Linux.
- **Bundle only on Linux**: fixes Linux, but leaves the Windows Simplified gap and an unverified macOS.
- **The full Noto Sans CJK collection (JP/KR/SC/TC faces)**: regional glyph shapes for every script, but several times the size, and without a language tag Parley can't choose between the faces anyway.

## Consequences

- Packages grow by roughly 16 MB. The font is fetched with a pinned hash rather than committed, if its size calls for it, and its OFL text ships alongside it.
- Han shared between Chinese and Japanese takes Chinese shapes wherever the bundled font ends up drawing it: on Linux without CJK fonts, and for glyphs a system Japanese font lacks. On Windows and macOS, Japanese text still uses the system's Japanese font first.
- When Bevy exposes a language tag on text, tag each node with the UI language as the spec intends, and revisit whether SC alone is still the right bundle.
