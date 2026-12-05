# Bevy agent tooling: Remote Protocol, MCP servers and skills

Researched 2026-12-05 for issue #6. Sources are primary where possible: the crates.io API, Bevy source at tag v0.20.1, the bevy.org news index, and READMEs and repo metadata via the GitHub API. Nothing was installed or run. Claims about runtime behaviour come from READMEs and are untested.

## 1. Which Bevy version to target

- Latest stable is **Bevy 0.20.1** (crates.io, published 2026-10-28). 0.20.0 was released 2026-10-08. [crates.io/crates/bevy](https://crates.io/crates/bevy), [bevy.org/news](https://bevy.org/news/)
- Release cadence (bevy.org news index): 0.15 on 2024-11-29, 0.16 on 2025-04-24, 0.17 on 2025-09-30, 0.18 on 2026-01-13, 0.19 on 2026-06-19, 0.20 on 2026-10-08. Gaps are about 3.5 to 5.5 months. 0.21 can be expected around Feb to Mar 2027 (extrapolation, not announced).
- Every minor release has breaking API changes and Bevy is pre-1.0. Patch releases (0.19.1 on 2026-08-13, 0.20.1) are bug-fix only.
- **Recommendation: target 0.20.x (`bevy = "0.20.1"`).** It is the only version for which the current BRP tooling (bevy_brp_mcp 0.24.0, 2026-12-01) and the 0.20 skills line up. Pin the minor version. Migrate after a new release once bevy_brp_* publishes a matching version (0.20.0 was matched by bevy_brp_mcp 0.23.0 the next day).

## 2. Bevy Remote Protocol (BRP) in 0.20.1

Crate `bevy_remote` (MIT OR Apache-2.0), part of Bevy. Source: [bevy_remote at v0.20.1](https://github.com/bevyengine/bevy/tree/v0.20.1/crates/bevy_remote).

- JSON-RPC 2.0 over HTTP. `RemotePlugin` sets up the method registry and `RemoteHttpPlugin` adds the HTTP transport. Enable the `bevy_remote` cargo feature on `bevy`.
- Default bind is **127.0.0.1:15702** (`DEFAULT_ADDR` and `DEFAULT_PORT` in `src/http.rs`). Address, port and response headers (e.g. CORS) are configurable. The source has **no authentication**. Treat it as a debug-only surface, on localhost.
- Built-in methods registered in `lib.rs` at v0.20.1:
  - Entities and components: `world.get_components`, `world.query`, `world.spawn_entity`, `world.despawn_entity`, `world.insert_components`, `world.remove_components`, `world.mutate_components`, `world.reparent_entities`, `world.list_components`
  - Streaming: `world.get_components+watch`, `world.list_components+watch`
  - Resources: `world.get_resources`, `world.insert_resources`, `world.remove_resources`, `world.mutate_resources`, `world.list_resources`
  - Events and messages: `world.trigger_event`, `world.write_message`, `world.observe`
  - Introspection: `registry.schema`, `rpc.discover`, `schedule.list`, `schedule.graph`
  - The docs.rs page for 0.20.1 lists only 19 methods and omits `write_message`, `observe` and the schedule methods, so treat the source as authoritative.
- Apps can register custom methods (`RemoteMethods`). In 0.20, `rpc.discover` returns method names only, with no descriptions or schemas (per the bevy_brp_mcp README).
- Components and resources must derive `Reflect` and be registered (`register_type`) to be visible or editable.
- **BRP core does not do screenshots or input injection.** Those come from add-on crates (`bevy_brp_extras`, `bevy_agent_harness`), below.

## 3. MCP servers

### 3.1 bevy_brp_mcp (recommended)

Repo [natepiano/bevy_brp](https://github.com/natepiano/bevy_brp). It is a workspace with `mcp/`, `extras/`, `mcp_macros/` and a `.claude/` directory of Claude Code commands and agentic tests. READMEs say MIT/Apache-2.0 (the GitHub API detects no root license file). 84 stars, 14 forks, 2,619 commits, last push 2026-12-03, one open issue. It succeeds the archived `natepiano/bevy_brp_mcp-ARCHIVED`.

Maintenance (crates.io): `bevy_brp_mcp` 0.24.0 on 2026-12-01, 0.23.0 on 2026-10-09, a 0.22.x series through 2026-09 and 0.19.0 for Bevy 0.18. About 4.8k downloads for the MCP crate and 25.7k for `bevy_brp_extras`. One maintainer, but very active and tracking each Bevy release closely. Version map from the README:

| bevy | bevy_brp_mcp and bevy_brp_extras |
|------|------|
| 0.20 | 0.24.0 |
| 0.19 | 0.22.10 |
| 0.18 | 0.19.0 |
| 0.17 | 0.17.2 |

What an agent can do:
- **Core BRP (plain `RemotePlugin` is enough)**: spawn and despawn entities, query, get/insert/list/remove/mutate components and resources, reparent, watch components (streams are logged to a file), trigger events, `brp_type_guide` (JSON shapes and mutation paths per type), `world_find_entities_by_name` (exact, prefix, suffix or contains).
- **App lifecycle**: discover Bevy apps and examples in the workspace, check build status, launch with logs captured to `/tmp`, read and clean logs, check process status.
- **With `bevy_brp_extras` in the game** (methods `brp_extras/*`):
  - Screenshot of the full primary window, a camera viewport, or an entity or name crop, written as PNG (needs bevy feature `png`)
  - Keyboard: `send_keys`, `type_text`
  - Mouse: click, double click, press and hold, move, drag, scroll, with modifiers
  - Simulated gamepad: connect, buttons, axes
  - macOS trackpad gestures
  - `get_diagnostics` (FPS and frame time), `set_window_title`, graceful `shutdown`
  - A catalog of app-defined agent tools (`brp_list_agent_tools`)
- Caveat from the README: a minimized, hidden or occluded window may screenshot as black on some platforms. Offscreen render targets avoid this.

Setup in Claude Code (from the README, untested here):
1. `cargo install bevy_brp_mcp`.
2. Register it. The README says to edit `~/.claude.json`. A repo-local alternative is a project `.mcp.json` containing `{"mcpServers":{"brp":{"type":"stdio","command":"bevy_brp_mcp","args":[],"env":{}}}}`, or `claude mcp add brp -- bevy_brp_mcp`.
3. In the game: enable bevy feature `bevy_remote` (plus `png` for screenshots), add `bevy_brp_extras = "0.24.0"` and `.add_plugins(BrpExtrasPlugin)`. It adds `RemotePlugin` and `RemoteHttpPlugin` itself if absent and listens on 15702. Override the port with `BRP_EXTRAS_PORT` or `with_port`. Gate it behind a cargo feature or `cfg(debug_assertions)`.

### 3.2 Other servers (less mature)

All are small and community-run. Stars and push dates are from the GitHub API on 2026-12-05.

| Repo | Notes | Stars | Last push |
|------|-------|-------|-----------|
| [piercegov/bevy-agents](https://github.com/piercegov/bevy-agents) | `bevy_agent_harness`: game plugin with `harness.*` methods (screenshots, input injection, logs, pause and step, status), a `bevy-agent` CLI, and a frame-stepped headless `TestApp` with golden screenshots. Requires Bevy 0.20. Ships a `bevy-agent` skill. CLI driven, not an MCP server. No license detected. Interesting for headless verification. | 0 | 2026-11-27 |
| [dark-incorporated/bevy_fairy](https://github.com/dark-incorporated/bevy_fairy) | "Agentic debugger": a game plugin exposing state over BRP plus an MCP server. Apache-2.0. Not examined in depth. | 31 | 2026-12-01 |
| [Nub/bevy_mcp](https://github.com/Nub/bevy_mcp) | MCP for BRP, Bevy 0.18 only. Stale. | 0 | 2026-02-19 |
| [cwchanap/bevy-mcp](https://github.com/cwchanap/bevy-mcp) | npm package with Claude Code and Codex plugin metadata. MIT. | 1 | 2026-09-12 |
| [buddlite/Bevy-mcp](https://github.com/buddlite/Bevy-mcp) | Embedded mode (MCP server inside the Bevy process). Apache-2.0. | 0 | 2026-08-26 |
| [slc90/bevy_brp](https://github.com/slc90/bevy_brp) | Looks like a fork of natepiano/bevy_brp. | 0 | 2026-11-26 |

I did not verify the feature claims for bevy_fairy, cwchanap or buddlite beyond their descriptions.

## 4. Agent skills for Bevy

None is official. Bevy has no first-party skill. All are community packs in the `SKILL.md` format.

| Repo | Targets | What it is | Stars | Last push |
|------|---------|-----------|-------|-----------|
| [chrisgliddon/bevy-skills](https://github.com/chrisgliddon/bevy-skills) | Bevy 0.20 | Multi-skill collection: a `bevy` router, core concepts, ECS components, queries and systems, assets, rendering, physics, input, audio, persistence, testing, profiling, and migrations from 0.17 to 0.20. The README says snippets are compile-checked against `bevy = "0.20"` in a sibling tester crate. Install in Claude Code with `/plugin marketplace add chrisgliddon/bevy-skills`, or `npx skills add https://github.com/chrisgliddon/bevy-skills`. MIT. | 39 | 2026-11-03 |
| [smanaton/bevy-skill](https://github.com/smanaton/bevy-skill) | Bevy 0.19 | Single pack with pitfalls, ECS patterns, UI and a 0.18 to 0.19 migration. Copy into `.claude/skills/bevy/`. MIT. Behind 0.20. | 1 | 2026-07-18 |
| [bfollington/terma](https://github.com/bfollington/terma) | about Bevy 0.17 | Contains a bevy skill. Outdated. | 53 | 2026-10-27 |
| [piercegov/bevy-agents](https://github.com/piercegov/bevy-agents) | Bevy 0.20 | `bevy-agent` skill for the harness CLI (above). | 0 | 2026-11-27 |

The bevy_brp repo has its own `.claude/` commands and agentic tests, but I found no packaged skill that teaches an agent to use the brp MCP tools. The MCP tool descriptions and `brp_type_guide` do that job.

## 5. Gaps and risks

- **Single-maintainer dependency.** bevy_brp_* is one person's project. It is active, but a lag after a Bevy release would block upgrading. Mitigation: BRP itself is in Bevy core, so the inspect and mutate path survives without the MCP crate (raw JSON-RPC over HTTP works).
- **Skills are version-specific and unofficial.** Models know older Bevy APIs from training data, so a 0.20 skill (chrisgliddon) reduces hallucinated APIs. Still verify against docs.rs.
- **No auth on BRP.** Localhost and debug builds only. Do not ship the plugin in release builds.
- **Reflection requirement.** Game components and resources must derive and register `Reflect` to be inspectable. This affects how the port's data types are written.
- **Rendering caveats.** Hidden or minimized windows can screenshot black. CI would need a GPU or software renderer. The headless `TestApp` in piercegov's harness targets this, but is a zero-star project.
- **Platforms.** Trackpad gestures are macOS-only. I found no documented Windows or Linux limits, but did not test. Input injection is synthetic Bevy input (per the README), not OS-level input, so it will not exercise real windowing or focus behaviour.
- **Thin discovery.** In 0.20, `rpc.discover` returns method names only. Agents rely on `brp_type_guide` and `registry.schema` for shapes.
- **Out of scope.** Nothing here covers netcode. A PuyoVS port with online play needs separate research.
- **Not verified:** two game instances at once (the configurable `BRP_EXTRAS_PORT` suggests it works) and multi-window games.
