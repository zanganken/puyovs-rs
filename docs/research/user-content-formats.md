# User Content and bundled asset formats and licensing

Resolves issue #4. Source: `puyonexus/puyovs` at commit `13b628cbd8b65126743c165ed37dbb26929f4f39` (default branch HEAD when read; cloned with `--depth 1`, so history was not examined). All `file:line` references below are relative to that tree. Nothing from it was built or run.

## TL;DR

- User Content is plain folders under `User/` next to the install: `User/Puyo/<Name>.png` (a single sprite sheet, not a folder), `User/Backgrounds/<Name>/`, `User/Sounds/<Name>/`, `User/Characters/<Name>/`, `User/Music/{Normal,Fever}/`. A skin is chosen by folder name; there is no manifest file inside a skin.
- Formats are only PNG (images), Ogg Vorbis and WAV (sound), and tinyxml XML (animation scripts). Per-user selection lives in `Settings.json`; install location in an INI `puyovs.conf`. There is no INI format for skins and no user-made **rule set** folder: rule sets are a hard-coded enum plus a `key:value|key:value` string.
- Fallback is by bundle order, not a per-skin default: user folder first, then the install's own `Forest`/`Default`. A missing file only logs an error.
- Bevy/Rust can read all of it (PNG, Ogg Vorbis, WAV, XML, JSON, INI) with mature crates. Gaps: the Legacy audio engine sniffs content and also accepts VGMStream formats (`.vag .dsp .stm .adx .xa`) for music, which no Rust crate covers; and Bevy's audio loader keys on file extension.
- Licence: the repo is GPL-3.0 as a whole, but there is no licence or provenance statement for `Assets/`, whose art looks derived from SEGA's Puyo Puyo. Treat bundled art and sound as unlicensed until the maintainers confirm; do not copy it into the Rust Client repo. `Assets/Data/arial.ttf` is Microsoft's proprietary font and is unused.

## 1. Where content lives

### Base directory

- Packaged builds `chdir` to `defaultAssetPath` (`Client/main.cpp:59`); otherwise an optional `puyovs.conf` next to the binary (Qt `QSettings` INI format, keys `paths/bin`, `paths/assets`) overrides it (`Client/main.cpp:62-77`). The shipped file is `Assets/puyovs.conf`:
  ```ini
  [paths]
  bin = "."
  assets = "."
  ```
- Defaults: `C:\PuyoVS` on Windows, `/opt/homebrew` on Apple Silicon, `$PREFIX/share/puyovs` otherwise (`Client/main.h:4-17`). `install(DIRECTORY ../Assets/ ...)` copies the whole `Assets` folder (`Client/CMakeLists.txt:147`).
- Everything below is resolved relative to the working directory, i.e. the asset base.
- Per-user settings are not in the asset folder: `Settings.json` lives in Qt's `DataLocation` (`Client/common.cpp:50-59`, `Client/settings.cpp:13`). First run copies a `Settings.json` from the cwd if one exists (`Client/pvsapplication.cpp:33-38`); the shipped template is `Assets/Data/Lobby/Settings.json`.

### Folder constants

`Puyolib/global.cpp:29-33`:

```
User/Sounds   User/Music   User/Backgrounds   User/Puyo   User/Characters
```

Replays go to `User/Replays/*.rvs` (`Puyolib/Game.cpp:1096`, `Client/replaydialog.cpp:29`), chat logs to `User/Logs/<channel>/` (`Client/chatroomform.cpp:56`). Neither is User Content.

## 2. Path templates (the loader)

`Puyolib/AssetBundle.h:185-282` maps each logical asset to a pseudo path; `TokenFnTranslator::token2fn` substitutes tokens (`Puyolib/AssetBundle.cpp:56-99`). `%base%` = asset base, `%background%` = `User/Backgrounds/<bg>`, `%puyo%` = `User/Puyo/<puyo>`, `%usersounds%/%sfx%` = `User/Sounds/<sfx>`, `%charsetup%/%char%` = `User/Characters/<skin>`.

Images and sounds are opened by the frontend: `Client/frontendgl.cpp:16-44` calls `QImage(path)` via `Client/glmanager.cpp:42-68` (any format Qt reads; PNG in practice) and `alib::Stream(path)` via `Client/gameaudio.cpp:18-41`.

### 2.1 Puyo skin (`User/Puyo/<Name>.png`)

- Single file `User/Puyo/<Name>.png` (`AssetBundle.h:240`); listing uses the file stem of every entry in the folder (`AssetBundle.cpp:178-191`, no extension or type filter).
- Shipped example: `Assets/User/Puyo/Default.png`, 512x512 RGBA.
- It is a fixed-grid sprite sheet of 32x32 cells (`Puyolib/global.h:146-147`; `Puyolib/Puyo.cpp:305,417,515` use `setSubRect(kPuyoX*col, kPuyoY*row, ...)`). The loader also reads one alpha pixel at `(11*32 - i, 14*32)` to find the rotation centre of the quad (`Puyolib/Game.cpp:181-190`). A compatible loader therefore needs the exact cell layout and pixel readback.
- Default selection `"Default"` (`Puyolib/GameSettings.cpp:56`); user choice is `Settings.json` `settings.custom.puyo`.

### 2.2 Background (`User/Backgrounds/<Name>/`)

Only directories are listed (`AssetBundle.cpp:193-208`). Files, all PNG, all loaded in `Puyolib/Game.cpp:202-243`:

| File | Token | Notes (Forest sample) |
|---|---|---|
| `back.png` | imgBackground | 640x480 RGB |
| `field1.png`, `field2.png`, `ffield.png` | normal / second field / fever field | 192x336 |
| `border1.png`, `border2.png` | field borders | 218x374 |
| `nextL.png`, `nextR.png` | next-puyo frames | 65x124 |
| `score.png`, `time.png`, `fcounter.png`, `fgauge.png`, `chain.png` | HUD | various |
| `win.png`, `lose.png`, `allclear.png` | result banners | 128 px wide |
| `holder.png` | present in Forest, not referenced by any token | unused |
| `Animation/animation.xml` | background animation script (`AnimationToken::bg`, `AssetBundle.h:280`; loaded `Game.cpp:324`) | empty `<animations/>` in Forest |
| `Animation/ready.xml` (+ `ready.png`, `go.png`, `ready.wav`, `go.wav`) | ready/go animation (`Game.cpp:323`) | |

### 2.3 Sounds (`User/Sounds/<Name>/`)

Only directories are listed (`AssetBundle.cpp:210-225`). 29 effects, all named `*.ogg` (`AssetBundle.h:186-214`): `chain1..7, allclear, drop, fever, feverlight, fevertimecount, fevertimeend, go, heavy, hit, lose, move, nuisance_hitL/M/S, nuisanceL, nuisanceS, ready, rotate, win, decide, cancel, cursor`. Shipped `Default` has exactly these, Ogg Vorbis (mono, 48 kHz, libvorbis 1.3.2).

### 2.4 Characters (`User/Characters/<Skin>/`)

- There are 24 fixed character slots (`kNumCharacters`, `Puyolib/global.h:69`), each mapped to a skin folder name through `characterSetup` (`Puyolib/GameSettings.cpp:70-94`, defaults "Accord", "Amitie", ... "Yu"). The Client overrides them from `Settings.json` `settings.characters` (an array of 24 names, `Client/settings.cpp:34-49`, applied in `Client/mainwindow.cpp:994-1009`). The shipped template uses names like `"[PP20] Arle"` (`Assets/Data/Lobby/Settings.json`), so skin folder names are free text and may contain spaces, brackets and `&`.
- Per-skin files (`AssetBundle.h:215-236,274-277,281`):
  - Images (PNG): `icon.png` (select grid and in-game icon; `CharacterSelect.cpp:32`, `Player.cpp:556`), `select.png`, `name.png`, `field.png` (only used if the `characterfield` setting is on; `Player.cpp:550-551`).
  - Voice (`Voice/*.wav`): `chain1..5`, `spell1..5`, `counter`, `counterspell`, `damage1`, `damage2`, `choose`, `feversuccess`, `feverfail`, `fever`, `lose`, `win`. `Player::initVoices` maps these to slots (`Player.cpp:420-441`). Tokens `charChain6/7` (`chain6.wav`, `chain7.wav`) are defined (`AssetBundle.h:220-221`) but not loaded there.
  - `Animation/animation.xml` (+ any sprite PNGs and WAVs it names): optional; valid only if the folder and `animation.xml` both exist (`AssetBundle.cpp:146-157`). Skipped entirely when more than 10 players are in the game (`Player.cpp:545-549`).
- No characters are bundled in the repo: `Assets/` has no `User/Characters`. The Client must get them elsewhere (the in-app updater downloads from `https://upd.puyovs.com`, `Client/updatedialog.cpp:138`; I did not inspect what that server delivers).

### 2.5 Shared data (`Data/`)

`Data/{Light,Light_s,Light_hit,fsparkle,fLight,fLight_hit,border,spice,checkmark}.png`, `Data/Menu/menu<i><j>.png`, `Data/Fever/f<N>.png` (30 files), `Data/CharSelect/{charHolder,nameHolder,black,dropset,charSelect,playernumber}.png` (`AssetBundle.h:241-273`). Lobby UI uses `Data/Lobby/*.png|ico|wav` and `Data/Lobby/Settings.json`; `Language/*.json` are translations (a language is chosen as `"English.json"` in settings).

### 2.6 Music (`User/Music/`)

Different mechanism from sound packs. Two playlists, `User/Music/Normal.m3u` and `User/Music/Fever.m3u` (`Client/pvsapplication.cpp:18-24`); folders `User/Music/Normal` and `User/Music/Fever` are created on start (`:43-45`) and watched; every readable regular, non-symlink file in them is auto-added regardless of extension (`Client/playlist.cpp:192-227`), with a binary hash cache `User/Music/cache.db` (`:75,116`). Playlist entries can be local paths or URLs (`UrlDispatcher`, `playlist.cpp:42-61`). Files are opened by `alib::Stream`, content-sniffed, and looped (`Client/musicplayer.cpp:112-166`). The file picker advertises `*.ogg *.logg *.wav *.vag *.dsp *.stm *.adx *.xa` (`Client/settingsdialog.cpp:375-384`). No MP3: `minimp3.c` is only built with `-DALIB_MP3_SUPPORT`, which is off by default (`Audiolib/COPYING`; `Audiolib/CMakeLists.txt` defines only `ALIB_OGG_SUPPORT` and `ALIB_VGMSTREAM_SUPPORT`).

### 2.7 Rule sets

There is no rule-set content on disk. `Rules` is a compiled enum (`Puyolib/RuleSet/RuleSet.h:51-62`); the online rule string is `rules:Tsu|marginTime:..|targetPoint:..|requiredChain:..|initialFeverCount:..|feverPower:..|puyoToClear:..|quickDrop:..|colors:..|Nplayers:..` or `rules:<Name>|default|Nplayers:N` (`Client/common.cpp:61-125`). Offline custom rules come from `Settings.json` `settings.rules.*` with defaults (`Client/gamemanager.cpp:99-141`). If player-made rule-set folders are required, they would be a Rust-side addition; the Legacy Client has nothing to stay compatible with beyond those keys.

## 3. Fallback rules

- `AssetManager` holds an ordered list of bundles and tries each until one load succeeds (`Puyolib/AssetManager.cpp:84-177`). The Client registers two (`Client/mainwindow.cpp:1028-1034`): (1) the user bundle from `Settings.json` selections; (2) an "emergency" bundle at the install path with background `Forest`, puyo `Default`, sfx `Default`, and empty character names (`mainwindow.cpp:1013-1026`).
- So fallback is per file across those two bundles, but the second only knows `Forest`/`Default`; a character with no skin gets no fallback art or voice (path `User/Characters//icon.png` does not exist). It just logs `Error loading image token ...` and returns a failed image or sound (`AssetManager.cpp:93-95,126-128`).
- Sounds: `FSoundAlib::play` silently returns on error (`Client/fsoundalib.cpp:17-23`). Animations: a missing script means no animation (`Animation.cpp:31-36`, `Game.cpp:323-324`).
- Selection lists show every folder (or `.png` stem for puyo); there is no validation that a skin is complete.
- `ClientNG` (the unfinished new client) builds one bundle from the game settings (`ClientNG/Scenes/Game/InGame.cpp:88-89`).

## 4. File formats

| Kind | Format | Loader | Notes |
|---|---|---|---|
| All images | PNG (RGB or RGBA 8-bit) | `QImage(path)`, Qt picks the format by content | Shipped assets are all PNG. Pixel readback used for the puyo sheet |
| Sound effects, voices | Ogg Vorbis (`.ogg`), 16-bit PCM WAV (`.wav`) | `alib::Stream` (`Audiolib/stream.cpp:36-40`) tries VGMStream then Ogg, by content, not extension | Output format 44.1 kHz stereo (`stream.cpp:22-23`) |
| Music | Ogg Vorbis (`.ogg`, `.logg`), WAV, and VGMStream formats (`.vag .dsp .stm .adx .xa`) | same | MP3 is compiled out. `.logg` loop semantics not investigated |
| Animation scripts | XML via bundled tinyxml: root `<animations>` with `<init>` (`<sprite>`, `<path>`, `<sound>`) and named clips such as `<readygo>` of timed `<event start="..">` elements (`Puyolib/Animation.cpp:44-380`) | `TiXmlDocument::LoadFile` | Sprite image and sound paths are relative to the script's folder. Easing types: linear, quadratic, squareroot, cubic, cuberoot, exponential, elastic, sin, cos (`:691-707`); blend: none, add, multiply, alpha (`:478-484`); keyframes: rect, center, position, blend, scaleX/Y, transparency, rotation, move, color, loop, playSound |
| User settings | JSON (UTF-8, BOM tolerated) | jsoncpp (`Client/settings.cpp:11-34`) | Sections: `custom` (`puyo`, `sound`, `background`, `characterfield`), `characters` array, `rules`, `account`, `launcher`, `controlsp1` |
| Install config | INI `puyovs.conf` | `QSettings` | Only `[paths]` |
| Music playlists | `.m3u`, lines of path-or-URL, CRLF written | `Client/playlist.cpp:229-241` | Plus binary `cache.db` of `unsigned` hashes (Qt `QDataStream`, big-endian) |

Not found anywhere: INI skin manifests, per-skin metadata files, or character definition files. Skin identity is the folder name only.

## 5. Rust and Bevy crate support (checked 2026-12-05)

Bevy 0.20.1 (Cargo.toml features at tag `v0.20.1`); rodio 0.23.0; image 0.25.10; symphonia 0.6.1 (versions from the crates.io API).

| Need | Option | Evidence |
|---|---|---|
| PNG | Bevy `png` feature (via the `image` crate) | `png = ["bevy_internal/png"]` in Bevy's Cargo.toml; enable explicitly rather than rely on defaults |
| Ogg Vorbis | Bevy default `audio` feature = `bevy_audio` + `vorbis` (lewton) | `audio = ["bevy_audio", "vorbis"]`; lewton's last release was 2021. Alternative: `symphonia-vorbis` |
| WAV | Bevy `wav` (hound) or `symphonia-wav` | `crates/bevy_audio/src/audio_source.rs` doc comment |
| `.logg` | custom loader and extension registration | not in the extension list `mp3, flac, wav, oga, ogg, spx` |
| VGMStream formats (`.vag .dsp .stm .adx .xa`) | no crate found; `vgmstream` and `vgmstream-rs` do not exist on crates.io. Needs FFI to C vgmstream or dropping support | crates.io API query |
| MP3 | not needed (Legacy has it disabled) | `Audiolib/COPYING` |
| XML animation scripts | `roxmltree` 0.21 (read-only DOM) or `quick-xml` 0.42 | crates.io; tinyxml is lenient, so odd player-made files need testing |
| `Settings.json` | `serde_json` | crates.io |
| `puyovs.conf` | `rust-ini` 0.21 | crates.io |
| M3U | trivial line parser | format is lines of paths |
| Folder discovery | `std::fs::read_dir` | |

Caveats for Bevy specifically:

- `AudioLoader` selects by file extension (`audio_source.rs` `extensions()`); the Legacy engine detects by content. A file named `foo.wav` that really contains Ogg works in the Legacy Client but would be misrouted. Mitigation: sniff magic bytes (`RIFF`, `OggS`) and hand the bytes to rodio or symphonia yourself.
- Bevy's asset server reads from an `assets` root (or registered `AssetSource`s). The user's `User/` tree sits outside it, so register a custom `AssetSource` over the base directory, or read with `std::fs` and build `Image` and `AudioSource` manually. Names with spaces, brackets and `&`, and case-sensitivity differences between Windows and Linux (the Legacy paths use exact case such as `nuisance_hitL.ogg`), both need handling.
- Skin folder names are user-visible free text; do not parse them.

## 6. Licensing of the bundled `Assets`

Findings (from the repository itself):

- Repo-wide licence: `LICENSE.md` is GPL-3.0; GitHub reports `GPL-3.0` for the repository (`gh api repos/puyonexus/puyovs`). Source files carry `SPDX-License-Identifier: GPLv3` headers (e.g. `Puyolib/AssetBundle.cpp:2`).
- `Assets/` has no licence file, README, credits or attribution note (a search of the tree for licence, readme and credit files found none inside it). The top-level README says nothing about art provenance except: `"Puyo Puyo" is a registered U.S. trademark of SEGA CORPORATION ... Puyo VS is not endorsed or related to SEGA` (`README.md:20`). It calls the folder "The assets that are bundled with builds" (`README.md:188`).
- The README credits Hernan (original author) and "some contributions from other developers"; it does not say the contributors licensed their art under GPL.
- Git history was not examined (shallow clone), so per-file authorship is unestablished.

Flags (my judgement from looking at the files, not stated by the project):

1. `Assets/User/Puyo/Default.png` appears to be a Puyo Puyo (Tsu-style) puyo sheet. It plausibly derives from SEGA artwork. Treat as third-party/commercial until proven otherwise.
2. `Assets/Data/Fever/f0..f29.png`, `Assets/Data/CharSelect/*`, `Assets/Data/Menu/*` and the `Forest` background are game-style art with undocumented origin. The default character skin names (`[PP20] Arle`, `Ms. Accord`, `Onion Pixy`, ...) are SEGA characters; the characters themselves are not in the repo, which is likely deliberate.
3. `Assets/Data/arial.ttf` is Microsoft's Arial: proprietary, not redistributable under GPL. It appears unused: fonts are requested by system name (`loadFont("Arial", 14)`, `Puyolib/Game.cpp:137`, `Puyolib/Player.cpp:192`; `Client/ffontgl.cpp:40-43` builds a `QFont` from the name). `ClientNG` embeds its own `PTSans` (`ClientNG/PTSans.cpp`; I did not check that file's licence).
4. Sound effects (`Default/*.ogg`, `Data/Lobby/alert.wav`) are of unknown origin; the `Default` pack may be sampled from the commercial games.
5. Third-party code in the tree, for context: Audiolib is ISC with optional LGPL (minimp3) and public-domain parts (`Audiolib/COPYING`, `LICENSE.isc`, `LICENSE.lgpl`); `ThirdParty/` holds enet, glm, jsoncpp, libspng, sdl, sdl-ttf, vgmstream, zlib-ng.

Conclusion on shipping:

- GPL-3.0 on the Rust Client covers the Rust code. It does not make the art free to redistribute: upstream's repo licence applies to its authors' own copyright, and the art's copyright holders are not stated.
- The Rust Client can load these formats unchanged without shipping any asset. It should not copy `Assets/User/Puyo/Default.png`, `Data/Fever`, `Data/CharSelect`, `Data/Menu`, `Backgrounds/Forest`, `Sounds/Default` or `arial.ttf` into its repo or releases until the puyonexus maintainers confirm in writing which files are original and under what licence.
- Safe options: (a) ask upstream to state a licence for `Assets/` and name the author of each pack; (b) ship only original or CC0 placeholder packs in the same layout, and let players bring their own `User/` folder; (c) use a permissively licensed font (PT Sans under OFL, or Bevy's built-in default font) instead of Arial.

## 7. Open points for later tickets

- Confirm with upstream what `upd.puyovs.com` serves (characters, music) and under what terms.
- Decide whether to support `.logg` and VGMStream music formats or document them as unsupported.
- Decide whether the Rust Client reads `Settings.json` in the Legacy `DataLocation` or keeps its own settings and imports from it.
- The puyo sheet and background/HUD images are layout-dependent (fixed cell grid, hard-coded sizes); renderer geometry must follow the Legacy numbers rather than the image's own dimensions.
