# Audio options for Bevy 0.20

Research for issue #28, feeding the decision ticket "Audio stack" (#30). Researched 2026-12-16.

Method: crate sources were downloaded from `static.crates.io` and read directly; versions and dates come from the crates.io API; vgmstream was cloned at commit `cd98dc3` (2026-12-08) and a library build was timed locally. Legacy behaviour is read from the Legacy Source in `Audiolib/`. "Verified" means read in source or built; "not verified" means inferred.

## Verdict

Use **`bevy_kira_audio` 0.27.1 (Kira 0.12.6)**. It is the only maintained option that gives sample-accurate intro-plus-loop regions, mixer sub-tracks (music, sound effects, voices) with volume and pause, and decoding from in-memory bytes. `bevy_audio` cannot play an intro and then loop a region. `bevy_seedling` has no loop points at all.

Vorbis comments need our own small reader: Kira does not expose them. Use **`lewton`** (or Symphonia) only to read the comment header. VGMStream via C FFI is feasible, permissively licensed (ISC) and costs about 2 MB of code when built with no optional codec libraries, but a pure-Rust route for ADX exists and is worth a look before FFI.

## Versions at a glance

| Crate | Latest | Released | Bevy 0.20 | Licence |
|---|---|---|---|---|
| `bevy_audio` | 0.20.1 | 2026-10-28 | yes (it is Bevy) | MIT OR Apache-2.0 |
| `rodio` (latest) | 0.23.0 | 2026-10-11 | n/a; `bevy_audio` 0.20.1 pins `rodio` 0.22 | MIT OR Apache-2.0 |
| `kira` | 0.12.6 | 2026-10-28 | n/a | MIT OR Apache-2.0 |
| `bevy_kira_audio` | 0.27.1 | 2026-10-13 | yes (0.27.0 "Update to Bevy 0.20", 2026-10-09) | MIT OR Apache-2.0 |
| `bevy_seedling` | 0.9.0 | 2026-11-24 | yes (README table: Bevy 0.20 -> 0.9) | MIT OR Apache-2.0 |
| `firewheel` / `firewheel-nodes` | 0.15.0 | 2026-11-13 | engine under seedling | MIT OR Apache-2.0 |
| `symphonia` | 0.6.1 | 2026-08-13 | n/a | MPL-2.0 |
| `lewton` | 0.10.2 | 2021-01-20 | n/a | MIT OR Apache-2.0 |

Sources: crates.io API; `bevy_kira_audio-0.27.1/CHANGELOG.md`; `bevy_seedling-0.9.0/README.md`.

## 1. Engine comparison

### `bevy_audio` 0.20.1 (rodio 0.22 underneath)

- **Loop points: no intro-then-loop.** `PlaybackSettings` has `start_position` and `duration`, both `Duration` (not samples). In `audio_output.rs` the loop mode builds `decoder.skip_duration(start).take_duration(dur).repeat_infinite()`. That plays only the region, from `start`; the intro before `start` is skipped, not played once. Legacy plays from 0 to `loopEnd`, then jumps back to `loopStart` (`vorbisreader.cpp` `read`), so Legacy music cannot be reproduced with the stock settings.
- **Escape hatch:** the `Decodable` trait is public (`audio_source.rs`); a custom asset could pre-decode to PCM and loop with exact sample indices. That means writing our own source and mixer glue.
- **Many sound effects at once:** each `AudioPlayer` entity becomes its own rodio sink; no fixed cap found. Not stress-tested.
- **Separate volumes:** only a `GlobalVolume` resource ("does not affect already playing audio") plus per-entity `PlaybackSettings::volume` and `AudioSink` volume. No buses or groups; we would track music, sound effect and voice entities ourselves.
- **Pause/mute a group without unloading:** per sink (`paused`, `muted`), so a group means iterating over a query.
- **From memory / sniffing:** `AudioSource { pub bytes: Arc<[u8]> }`; the field is public, so we can build one from bytes we read ourselves. `AudioLoader` only dispatches by extension (`extensions()` returns `ogg`, `oga`, `spx`, `wav`, ... depending on features), but the decoder does not use the extension: rodio 0.23 `build_impl` tries WAV, FLAC, Vorbis, MP3, then Symphonia in turn, and the extension hint is optional. Rodio 0.22 was not read; the 0.22 `Decoder::builder().with_data()` call in Bevy matches this shape (not verified for 0.22 internals).
- **Features:** `vorbis` (rodio `lewton`), `symphonia-vorbis`, `wav` (hound), `symphonia-wav`, `flac`, `mp3`. Nothing is on by default except what Bevy enables.

### `kira` 0.12.6 + `bevy_kira_audio` 0.27.1

- **Loop points: yes, in samples.** `kira::sound::PlaybackPosition` is `Seconds(f64)` or `Samples(usize)`, and `Region { start, end }` is used by `StaticSoundData::loop_region(...)` and `StreamingSoundData::loop_region(...)`. Docs: `loop_region(3.0..)` loops from 3 s to the end after playing the start once, which matches Legacy (intro, then loop `[loopStart, loopStart+loopLength)`).
- **Caveat in the Bevy wrapper:** `bevy_kira_audio`'s `PlayAudioCommand::loop_from` / `loop_until` take `f64` seconds (`audio.rs`). `loopStart / sample_rate` rounded back by Kira (`(seconds * rate).round()`) is exact for realistic values, but bit-exactness is only guaranteed by `Samples(..)`. The `.ron` settings loader exposes `Region` directly. If the wrapper is too limiting, drive `StaticSoundData` yourself.
- **Many sound effects:** main track `sound_capacity` default is 128, and `bevy_kira_audio` exposes `AudioSettings::sound_capacity` (and `sub_track_capacity`, default 128) as `NonZeroUsize`. A game with many simultaneous effects can raise it.
- **Separate volumes + group pause:** channels (`AudioChannel<T>`), each with `set_volume`, `pause`, `resume`, `stop` (`channel/typed.rs`), backed by Kira sub-tracks. Muting or pausing a group does not unload sounds. Kira sub-tracks also have `pause`/`resume` with tweens (`track/sub/handle.rs`).
- **From memory / sniffing:** `StaticSoundData::from_cursor(Cursor<T: AsRef<[u8]>>)` and `StreamingSoundData::from_cursor` use Symphonia's probe (`symphonia::default::get_probe()`), so the container is detected from content. `bevy_kira_audio`'s loaders (`ogg_loader.rs` etc.) are extension-based (`ogg`, `oga`, `spx`; `wav`; `flac`; `mp3`), but `AudioSource { pub sound: StaticSoundData }` has a public field, so we can build the asset from bytes and insert it into `Assets` ourselves.
- **Memory model:** static sounds decode fully into memory; streaming exists for long music. Legacy streams from a decoder.
- **Maintenance:** Kira 0.12.6 on 2026-10-28; `bevy_kira_audio` had Bevy 0.20 support 2026-10-09 and a follow-up 2026-10-13.

### `bevy_seedling` 0.9.0 (Firewheel 0.15)

- Bevy 0.20 supported, active (2026-11-24). Has buses, pools and node graphs: good for volume groups.
- **No loop points.** `SamplePlayer::looping()` repeats the whole sample; `firewheel-nodes` `RepeatMode` is `PlayOnce | RepeatMultiple | RepeatEndlessly`. Checked by source; no `loop_start`/`loop_region` found anywhere in seedling or firewheel 0.15.
- Symphonia decoding via `symphonium`. Not recommended for this project because of the missing loop regions.

### Other

- `oddio` 0.7.4 was last released 2023-10-15; not considered.
- `bevy_fmod` 0.10.0 (2026-01-15) wraps FMOD, a proprietary SDK; not considered (licence).

## 2. Ogg loop tags

Legacy behaviour (`Audiolib/readers/vorbisreader.cpp:58-93`): for `LOOPSTART` / `loop_start` / `LOOP_START` / `LoopStart`, the first match wins; same for the four `LOOPLENGTH` spellings. Values go through `atoi`. If `loopLen > 0`, `loopEnd = loopStart + loopLen`, else the file length; `loopEnd < loopStart` zeroes all three. The reader accepts any stream whose first four bytes are `OggS` (`ALIB_OGG_DETECT`), not just `.logg`.

Two Legacy quirks worth knowing before copying the logic (from `stb_vorbis_get_comment_by_field` in `minivorbis.cpp`):

- The match is `strncmp(comment, field_name, j)` where `j` is the length of the comment's own key. A comment whose key is a prefix of the wanted name (for example `LOOP=1`) matches `LOOPSTART`, and matching is case-sensitive.
- A comment with no `=` makes `strchr` return null (undefined behaviour). A Rust port should skip such comments.

Rust decoders:

| Crate | Exposes comments? | Notes |
|---|---|---|
| `lewton` 0.10.2 | **Yes.** `OggStreamReader::comment_hdr: CommentHeader` is public, with `comment_list: Vec<(String, String)>` (and `vendor`). `inside_ogg.rs`, `header.rs`. | Last release 2021-01-20, unmaintained but widely used (about 11.9 M downloads). `OggStreamReader::get_last_absgp()` gives total length. |
| `symphonia` 0.6.1 | **Yes.** `FormatReader::metadata()` returns tags as `Tag { raw: RawTag { key, value }, std }` (`meta.rs`). Raw keys are kept, so `LOOPSTART` should be readable even if not a standard tag. | Raw-key case handling by the Vorbis reader was not checked; match case-insensitively ourselves. Maintained. MPL-2.0 (file-level copyleft, fine with GPL-3.0). |
| `rodio` / Kira / `bevy_kira_audio` | **No.** They do not surface Vorbis comments. | So loop tags must be read separately. |

Recommendation: read the loop tags ourselves in a small function over the same bytes before handing them to Kira (Symphonia is already in Kira's dependency tree, so using it adds no new crate). Convert with `loop_region(Samples(start)..Samples(end))`.

## 3. Content sniffing

- Kira's `from_cursor` (both static and streaming) probes with Symphonia; rodio's `Decoder::builder().with_data(..).build()` tries formats in turn. Neither needs the file extension.
- Bevy's `AssetLoader` extension dispatch is the only extension-bound part. Avoid it for User Content: read the file with `std::fs`, build the asset from bytes, add it to `Assets<AudioSource>` ourselves.
- Legacy order: try vgmstream first on every file, then Ogg by `OggS` magic (`stream.cpp:39-40`). The settings dialog filter lists `.ogg .logg .wav .vag .dsp .stm .adx .xa` (`Client/settingsdialog.cpp:375-380`). In `Audiolib` there is no separate WAV reader; with vgmstream compiled in, WAV goes through vgmstream. Whether the Build 31 binary shipped with vgmstream is not verifiable from source. If the Rust Client skips vgmstream, WAV must come from Symphonia (`wav` + `pcm` features) or rodio.

## 4. VGMStream

- **Pure-Rust crates:** `vgmstream` / `vgmstream-sys` do not exist on crates.io (search 2026-12-16). Candidates for single formats:
  - ADX: `libcri-audio` 0.1.0 (2026-11-24, "pure-Rust CRI ADX and HCA", MIT OR Apache-2.0, 88 downloads, repository `JidouGhost-TL/libcri-audio-rs`). Brand new and untested by us.
  - GameCube DSP ADPCM: `gc_adpcm` 0.2.0 (2024-10-23, MIT OR Apache-2.0) decodes the ADPCM bitstream only; headers (`.dsp`, `.stm` variants) must be parsed by us.
  - PS2 VAG and XA: no crate found by search. Symphonia's ADPCM covers MS/IMA, not these.
  - Both `.dsp` and `.stm` exist in many header variants in vgmstream (`ngc_dsp_std`, `bcstm`, `bfstm`, `ps2_stm`-style, and so on), so "supports the 5 extensions" is a long tail.
- **Licence:** vgmstream's `COPYING` is an ISC-style permissive licence ("Permission to use, copy, modify, and distribute... with or without fee"), with portions under other permissive notices. GitHub reports `NOASSERTION` only because it is a custom text. It is GPL-3.0 compatible. Optional bundled codec libs (`ext_libs`: FFmpeg, libvorbis, mpg123, speex, celt) carry their own licences (FFmpeg and mpg123 are LGPL); leave them out to avoid questions.
- **Version:** latest release `r2168` (2026-10-25); repository pushed 2026-12-08.
- **Build deps:** plain C, CMake (`CMakeLists.txt` options `USE_MPEG`, `USE_VORBIS`, `USE_FFMPEG`, `USE_G7221`, `USE_G719`, `USE_ATRAC9`, `USE_CELT`, `USE_SPEEX`, `BUILD_CLI`, ...). Windows: Visual Studio or MinGW (`doc/BUILD.md`); Linux/macOS: a C compiler and CMake. The core has no mandatory external library; optional codecs need DLLs on Windows.
- **Size (measured here):** compiling all 674 C files under `src/` with `gcc -O2` and no optional libraries took 11 s (8 jobs) and produced a 4.2 MB static archive, about 1.8 MB of code plus data (`size`: text 1.69 MB, data 61 KB, bss 82 KB). x86-64 Linux only; not measured on Windows or macOS.
- **Reduced build:** there is no CMake switch to pick formats. Formats are registered in the table in `src/vgmstream_init.c` (for example `init_vgmstream_adx`, `init_vgmstream_ngc_dsp_std`, `init_vgmstream_xa`), so a reduced build means patching that table and the sources it pulls in; vgmstream's build lists glob everything under `src/meta`. Doable, but it is a fork of the build. Not attempted.
- **FFI shape:** Legacy's `vgmreader.cpp` needs `STREAMFILE` callbacks over memory, `init_vgmstream_from_STREAMFILE`, `render_vgmstream` (16-bit PCM, we convert to f32), `get_vgmstream_play_samples`, and `loop_flag`. Looping for these formats comes from vgmstream's own loop points, not Ogg tags. A `cc`-crate build script (or `cmake`) plus a thin `-sys` crate is enough; `bindgen` optional. A Rust Client would then decode to PCM and pass it to Kira as a `StaticSoundData`/custom `Sound` with `loop_region` in samples.
- **Cost summary:** extra C toolchain in CI on all three OSes, about 2 MB of binary, a permissive licence, and cross-platform build time of roughly a minute. The alternative is a growing set of unproven pure-Rust crates.

## 5. Output format and resampling

- Legacy mixes at 44.1 kHz stereo `f32` (`audiolib.cpp:56`, `mixer.cpp:43`) and resamples every stream with the Speex resampler (`resampler.cpp:59`, quality 0, the lowest setting) when the source rate differs (`stream.cpp`). Loop points are in source samples, applied before resampling.
- **Kira** resamples each sound to the device rate with 4-point cubic interpolation (Niemitalo's Hermite, `src/frame.rs`); that is not band-limited, but it is applied per sound at playback and tracks the device rate. **rodio** uses its own `SampleRateConverter` (linear-style, rational ratio). Neither will match Speex bit for bit. The audible difference is expected to be tiny; whether it matters for Wire Compatibility is nil (audio is local-only), but it matters if the team wants golden-audio tests.
- Loop points should always be in **source** samples and converted by the engine; do not pre-resample the file, which would shift loop points.
- The device rate on Windows/macOS is usually 44.1 or 48 kHz; Kira and rodio both handle it automatically.

## Caveats for #30

- Pick `bevy_kira_audio` for the mixer, but be ready to use Kira's `Samples` regions directly if `loop_from` seconds are not exact enough.
- `lewton` is unmaintained since 2021; prefer Symphonia for tag reading, since it is already a Kira dependency.
- Legacy's tag matching is quirky (prefix match, case-sensitive, undefined behaviour without `=`); decide how faithful the Rust matching must be.
- WAV in Legacy may have gone through vgmstream; check against real `.wav` User Content.
- Bevy's rodio is 0.22 while the latest is 0.23; irrelevant if we use Kira, relevant only if staying on `bevy_audio`.
- Pausing audio when the window is not focused (a separate requirement) maps to pausing the channels or the main track in Kira; no extra research needed.
