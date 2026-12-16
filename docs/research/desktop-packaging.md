# Desktop release packaging for a Bevy app

Ticket: #29 (child of map #1). Feeds decision ticket #31 "Release packaging and CI". Researched 2026-12-16 against Bevy 0.20.1 (released 2026-10-28).

## Verdict

A zero-budget release is feasible on all three OSes, with caveats. Ship per-OS archives (and a macOS `.dmg`) from GitHub Actions. Apply for SignPath Foundation to sign the Windows build for free. macOS stays unsigned or ad-hoc signed, so players use "Open Anyway". Flathub is free and works, but needs an offline-buildable source manifest, so treat it as a later add-on. `cargo-dist` cannot make the macOS or Linux formats we want; `cargo-packager` can.

## 1. Formats and tools per OS

| Tool | State (checked 2026-12-16) | What it makes |
|---|---|---|
| cargo-dist | v0.34.0, 2026-11-02; last commit 2026-12-06; not archived (GitHub API) | Tarballs/zips plus shell, PowerShell, npm, Homebrew and MSI installers. `.app`/`.dmg` and Flatpak are listed only as "future installers"; AppImage is not mentioned ([installers docs](https://github.com/axodotdev/cargo-dist/blob/main/book/src/installers/index.md)). |
| cargo-packager | v0.11.8, 2025-11-27; commits up to 2026-12-15; not archived (GitHub API) | Windows NSIS `.exe` and WiX `.msi`; macOS `.app` and `.dmg`; Linux `.deb`, AppImage, Pacman. Not tied to Tauri; configured in `Packager.toml` or `Cargo.toml` ([README](https://github.com/crabnebula-dev/cargo-packager)). Its README does not discuss code signing. |
| cargo-bundle | Repo pushed 2026-11-14; a `v0.12.0` tag exists; no GitHub releases (GitHub API). I did not verify its feature list. | Not evaluated further. |
| Bevy Flock template `bevy_new_2d` | Repo pushed 2026-11-13 | Reference CI: Linux and Windows as `.zip`; macOS builds x86_64 and aarch64, merges with `lipo`, writes an `.app` with a generated `Info.plist` into a `.dmg` (min macOS 11.0); Linux sets rpath `$ORIGIN`, macOS `@loader_path`; apt packages `libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev` ([release.yaml](https://github.com/TheBevyFlock/bevy_new_2d/blob/main/.github/workflows/release.yaml)). |
| Flatpak / Flathub | Active | See below. |

Legacy CI for reference ([compile.yml](https://github.com/puyonexus/puyovs/blob/main/.github/workflows/compile.yml)): `windows-2022` builds a `.7z`; `macos-15-intel` builds a `.app` in a `.7z`, copying `Assets/*` into `Contents/MacOS/`; a Flatpak job runs `flatpak-builder` and `flatpak build-bundle`, shipped as a `.flatpak` bundle inside a `.7z`. All are attached to a GitHub release with `softprops/action-gh-release`.

Asset location in Bevy 0.20.1: the file asset root is `BEVY_ASSET_ROOT`, else `CARGO_MANIFEST_DIR`, else the executable's directory (`crates/bevy_asset/src/io/file/mod.rs` at tag v0.20.1). A release binary therefore finds `assets/` next to the exe. In a macOS `.app` that means `Contents/MacOS/` (what Legacy does) unless the app sets `BEVY_ASSET_ROOT`.

Flathub rules ([requirements](https://docs.flathub.org/docs/for-app-authors/requirements)):
- Free to submit. Reviewed at reviewer discretion.
- No prebuilt binaries in the submission. Source must build offline; cargo dependencies must be listed as sources, generated with `flatpak-builder-tools`.
- App ID must be reverse-DNS with 3-5 components; code-hosted apps use `io.github.<user>.<app>` (at least 4 components) and must control the domain/prefix.
- Permissions must be minimal; use portals where one exists.
- Manifests must not contain AI-generated or AI-assisted content, and AI tools must not open submission PRs. This affects how agents may work on a Flathub submission.
- A self-hosted `.flatpak` bundle (as Legacy does) avoids Flathub review but players need the Flathub remote for the runtime.

## 2. Unsigned releases: what players see

**Windows.** SmartScreen checks downloaded files against known-bad lists and a list of well-known, frequently downloaded files; a file not on the list shows a warning. Reputation covers the file and the signing certificate; with no reputation the item "presents a warning" ([Microsoft Learn, updated 2026-11-17](https://learn.microsoft.com/en-us/windows/security/operating-system-security/virus-and-threat-protection/microsoft-defender-smartscreen/)). Workaround (standard Windows UI, not spelled out on that page): "More info" then "Run anyway". Maintainers can submit a file to Microsoft as a false positive (same page). A zip also carries the Mark of the Web to extracted files if downloaded in a browser (not verified against Microsoft docs in this pass).

**macOS.** Without a Developer ID signature and notarization, Gatekeeper shows "Apple cannot check '<app>' for malicious software" with only Move to Trash / Done ([Apple Support HT102445](https://support.apple.com/en-us/102445)). Documented override: try to open once, then System Settings > Privacy & Security > "Open Anyway" (available about an hour after the attempt), enter the password, confirm ([Apple Support: unidentified developer](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unidentified-developer-mh40616/mac)). Apple's pages do not mention Control-click Open, so do not tell players to rely on it. The unofficial terminal workaround is `xattr -dr com.apple.quarantine <App>.app`, removing the quarantine attribute that browsers set. I could not fetch Apple's developer page on this in the pass, so that command and the next claim come from general knowledge and should be checked on a Mac: Apple Silicon requires executable code to carry at least an ad-hoc signature (`codesign --force --sign - <path>`); an unsigned arm64 binary fails to launch. So CI should ad-hoc sign the `.app` even without a certificate. Notarization needs the paid Developer ID, so it is out.

**Linux.** No signing gate. AppImage needs `chmod +x`; a Flatpak installs through Flathub or `flatpak install <file>`.

## 3. Free Windows code signing

SignPath Foundation free OSS tier ([terms](https://signpath.org/terms), [site](https://signpath.org/)):
- Free; SignPath Foundation holds the certificate, with the key in SignPath's HSM, so no personal identification is needed.
- OSI-approved licence, no commercial dual-licensing. GPL-3.0 qualifies.
- Actively maintained and already released in the form to be signed.
- No proprietary or non-open-source component (system libraries allowed). Only your own code can be signed, not upstream binaries.
- Binaries must be built from source "in a verifiable way"; build scripts and CI count as source. GitHub Actions on a public repo fits.
- Every release needs manual approval by a trusted team member. All members need MFA on SignPath and the repo.
- A "Code signing policy" section must appear on the home and download/release pages, with SignPath attribution, roles and privacy policy.
- Product name and version attributes must be set consistently in each build.
- No hacking or security-circumvention features; no unwarned system configuration changes.
- SignPath may refuse any project without explanation.
- Not found on their pages: the exact file types supported and the GitHub Actions connector details. Confirm when applying.
- Caveat from Microsoft's SmartScreen page: reputation attaches to files and certificates, so a newly signed release may still warn until reputation builds. Whether the shared SignPath Foundation certificate gives instant reputation is not documented in the sources I read.
- Do not apply until the repo is public and a release exists in the form to sign (they require it already released).

Paid alternatives (Apple Developer Program, commercial Windows certificates) are out of scope by decision.

## 4. Per-OS data locations

Crate `dirs` 7.0.0 ([docs.rs](https://docs.rs/dirs/latest/dirs/); repo is archived and moved to Codeberg):

| Dir | Linux | macOS | Windows |
|---|---|---|---|
| `config_dir` | `$XDG_CONFIG_HOME` or `~/.config` | `~/Library/Application Support` | `%APPDATA%` (Roaming) |
| `data_dir` | `$XDG_DATA_HOME` or `~/.local/share` | `~/Library/Application Support` | `%APPDATA%` (Roaming) |
| `data_local_dir` | `$XDG_DATA_HOME` or `~/.local/share` | `~/Library/Application Support` | `%LOCALAPPDATA%` |

Legacy keeps `User/` next to the install. Consequences for the Rust Client:
- Windows zip and Linux archive: next to the exe works if the folder is writable (not under `Program Files`). A portable zip stays portable.
- macOS `.app`: writing inside the bundle is fragile (a signed or translocated app may be read-only, and a drag-install to `/Applications` is replaced on update). Use `~/Library/Application Support/<App>/User` (inference; Apple sandboxing docs were not fetched, and an unsandboxed Developer-ID-style app is not sandboxed by default).
- Flatpak ([docs](https://docs.flatpak.org/en/latest/sandbox-permissions.html)): the app can only write `~/.var/app/<app-id>/` and its runtime dir. `XDG_DATA_HOME` and `XDG_CONFIG_HOME` inside the sandbox point under `~/.var/app/<app-id>/`, so `dirs` already returns sandbox paths there (`~/.var/app/<id>/data/...`). Players adding their own **Content Folder** elsewhere need `--filesystem=` permissions (for example `xdg-documents` or `home`) or a file-chooser portal; Flathub asks for minimal static permissions and portals where possible.
- Simplest consistent rule: a game-owned `User/` under `data_dir` (or portable next to the exe if a marker file exists), plus user-added Content Folders by path.

## 5. Runtime dependencies

- Linux build and run (Bevy [linux_dependencies.md](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md)): `libasound2-dev` (ALSA), `libudev-dev` (gilrs/udev), `libx11-dev`, `libxkbcommon-x11-0`; Wayland packages `libwayland-dev libxkbcommon-dev` when the Wayland feature is on. Dev packages are build-time; at run time the matching `.so` libraries must exist (`libasound2`, `libudev1`, libxkbcommon, Wayland/X11 client libs).
- Linux graphics: one Vulkan driver (`mesa-vulkan-drivers`, `vulkan-radeon` or `vulkan-intel`, or the proprietary NVIDIA driver) from the same Bevy doc.
- Audio: ALSA is linked; PulseAudio/PipeWire work through their ALSA plugin on typical desktops (inference). In Flatpak, `--socket=pulseaudio` is required and also exposes `/dev/snd`; `--device=dri` for GPU; `--socket=wayland` plus `--socket=fallback-x11`.
- Windows: no extra runtime if built with the MSVC target and a DX12 or Vulkan-capable GPU driver (wgpu backends; not re-verified against wgpu docs in this pass). The MSVC CRT can be linked statically (`-C target-feature=+crt-static`) to avoid the VC++ redistributable (general Rust knowledge, not verified here).
- macOS: Metal is built in. `bevy_new_2d` targets macOS 11.0 minimum and builds a universal (x86_64 + aarch64) binary with `lipo`. Legacy builds on `macos-15-intel` (x86_64 only).
- Not covered: macOS code in other CI runners' availability, gilrs behaviour in Flatpak, and the exact `.so` dependency list of a built binary (run `ldd` in CI to pin it).

## Open items for #31

- Confirm with SignPath which file types and CI connector it supports and apply once the repo is public with a first release.
- Decide whether to build the macOS `.dmg` with `cargo-packager`, `bevy_new_2d`'s hand-rolled script, or `create-dmg`.
- Decide the `User/` location rule per OS (section 4).
- Flathub submission is optional; the legacy `.flatpak` bundle approach is the zero-review route.
- Auto-updater is out of scope until after the MVP (user decision).
