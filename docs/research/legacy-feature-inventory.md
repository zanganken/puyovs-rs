# Legacy Client feature inventory

Ticket: zanganken/puyovs-rs#5. Source: https://github.com/puyonexus/puyovs (cloned at `master`, last commit 2026-05-17). All paths are relative to that repo. Nothing was built or run.

Scope legend: **[IN]** = in scope for the Rust Client. **[OUT]** = out of scope (legacy settings import, level editors/tools, server work). **[N/A]** = legacy plumbing the port need not copy.

## 1. Which client is current: `Client` (Qt), not `ClientNG`

Evidence:

- `Client/` is the Qt5 Widgets app. It builds the `PuyoVS` executable (`Client/CMakeLists.txt`). It is the only client the CI packages: `.github/workflows/compile.yml` copies `Client/Release/PuyoVS.exe` and archives `Client/PuyoVS.app`.
- `PKGBUILD`, `com.puyovs.client.yaml` (Flatpak, `command: PuyoVS`, Qt 5.15 runtime) and `README.md` ("C++ application using the Qt framework") all describe the Qt client.
- `ClientNG/` is an SDL2 + OpenGL/software-renderer prototype that builds a `vs2` executable (`ClientNG/CMakeLists.txt`). Its `Scenes/` hold only an intro logo (`Scenes/Intro/IntroLogo.cpp`, `Logo.cpp`, `IntroNotes.cpp`) and an in-game scene (`Scenes/Game/InGame.cpp`, `Frontend.cpp`, `MusicPlayer.cpp`, which is 5 lines). No lobby, settings, networking UI or replays. About 1,400 lines excluding the embedded font (`PTSans.cpp`).
- History (`git log`): the first ClientNG commit is "Add ClientNG prototype" (2022-08-15). Its later commits are repo-wide refactors (namespacing, build-system changes, asset-management unification). `Client/` receives the same refactors plus real work.
- Both are listed in the root `CMakeLists.txt` (`add_subdirectory(Client)` and `add_subdirectory(ClientNG)`), but only `Client` is shipped.

Conclusion: the Legacy Client is `Client/`. The game logic it embeds lives in `Puyolib/` (shared with ClientNG), audio in `Audiolib/`, gamepad input in `Inputlib/`, and the ENet transport in `PVS_ENet/`. The checklist below covers `Client/` plus the `Puyolib/` behaviour the user sees. ClientNG is not a feature source.

## 2. Feature and screen checklist

### 2.1 Application shell and startup
- [ ] **[IN]** Main window with a stacked Login page and Lobby page, status bar credit line. `Client/mainwindow.cpp`, `mainwindow.ui`
- [ ] **[IN]** Toolbar buttons: Offline, Replays, Settings, Profile menu (Search player, Log out), Admin console (shown only for privileged users). `Client/mainwindow.ui`, `mainwindow.cpp`
- [ ] **[N/A]** App bootstrap, `QApplication` subclass holding settings and language. `Client/main.cpp`, `pvsapplication.cpp`
- [ ] **[IN]** First-run telemetry opt-in prompt (crash dumps, usage stats), later editable in Settings. `Client/telemetrydialog.cpp`/`.ui`, `mainwindow.cpp` (`showTelemetryPrompt`). Server-side collection is out of scope; whether to keep an opt-in is a design call.
- [ ] **[N/A]** Auto-updater (compile flag `ENABLE_UPDATER`, off by default, off in Flatpak). `Client/updatedialog.cpp`, `updaterldb.cpp`, `updaterudb.cpp`, `main.cpp`
- [ ] **[IN]** Startup dialog after login: choose Tsu Match, Fever Match or Join Lobby; shows the message of the day. `Client/startupdialog.cpp`/`.ui`

### 2.2 Login and server selection
- [ ] **[IN]** Username, password, server dropdown, Connect, Auto-login checkbox. `Client/mainwindow.cpp`, `mainwindow.ui`
- [ ] **[IN]** Server list fetched from `https://puyovs.com/files/servers.txt`. `Client/mainwindow.cpp` (`getServerList`/`updateServerList`)
- [ ] **[IN]** Login responses, name-denied, kick message and MOTD handling. `Client/netclient.cpp`, `mainwindow.cpp`
- [ ] **[OUT]** The wire protocol itself is a server concern. The client must still speak it to be useful (decision for another ticket). `Client/netclient.cpp`, `PVS_ENet/`

### 2.3 Online lobby
- [ ] **[IN]** Chatrooms tab: list, description, Join, Create (name and description). `Client/mainwindow.cpp`, `createchatroomdialog.cpp`/`.ui`
- [ ] **[IN]** Match tab, Friendly Matches: tree of ID, Rules, Settings, Players, Active. Per-match scores on click. Join, Spectate, Review Rules. `Client/mainwindow.cpp` (`addMatchRoom`, `on_*Friendly*`), `common.cpp` (`readRulesetString`)
- [ ] **[IN]** Match tab, Ranked Matches for Tsu and for Fever: room trees with Play and Spectate, ranked player count refreshed every 10 s. `Client/mainwindow.cpp` (`startRankedMatch`, `updateRankedCount`), `netclient.cpp` (`rankedMatchMessageReceived`)
- [ ] **[IN]** Search player dialog (profile search). `Client/searchdialog.cpp`/`.ui`
- [ ] **[IN]** Password prompt for locked game rooms. `Client/passworddialog.cpp`/`.ui`
- [ ] **[IN]** Review Rules dialog for a pending match. `MainWindow::reviewRulesDialog` in `Client/mainwindow.cpp`
- [ ] **[OUT]** Admin Console (server commands: kick, ban, banip, unban, lock, unlock, banlist, adminlist, lockedlist, newmod, newadmin, demote, delete, getip, maxwins, motd, getmotd). Server administration tool. `Client/admindialog.cpp`/`.ui`

### 2.4 Chat rooms (one tab per joined room)
- [ ] **[IN]** Public chat with user list and user-info panel. `Client/chatroomform.cpp`/`.ui`, `chatroomtextedit.cpp`, `chattextentry.cpp`, `userinfotextbox.cpp`
- [ ] **[IN]** Private messages ("Send Private"). `Client/chatroomform.cpp` (`CHANNEL_CHAT_PRIVATE`)
- [ ] **[IN]** Challenge flow: Challenge, Yes/No, Autoreject, Review Rules, private room, status events (cancel, left, auto-reject, decline, accept). `Client/chatroomform.cpp` (`CHANNEL_CHALLENGE`, `CHANNEL_CHALLENGERESPONSE`, `StatusEvent`)
- [ ] **[IN]** Alerts: system beep and window flash when your name is mentioned (setting), or on challenge. `Client/chatroomform.cpp`
- [ ] **[IN]** Chat logs saved to `User/Logs/<room>/` (setting). `Client/chatroomform.cpp`

### 2.5 Game modes and play
- [ ] **[IN]** Offline dialog: mode (Tsu, Endless, Endless Fever, Fever, Non-stop Fever), colour-count override (checkbox plus spinbox), number of players (forced to 1 for Endless). Starts with character select against CPU opponents. `Client/offlinedialog.cpp`/`.ui`, `Client/common.cpp` (`getModeList`)
- [ ] **[IN]** Online rule sets: Tsu, Fever, Fever 15, Non-stop Fever (`*_ONLINE` variants). `Puyolib/RuleSet/RuleSet.h`, `Puyolib/GameSettings.cpp`
- [ ] **[N/A]** `Rules::EXCAVATION` exists in `Puyolib/RuleSet/RuleSet.cpp` (around line 1930, a commented-out block) but no UI offers it. Looks unfinished.
- [ ] **[IN]** Custom rule parameters: quick drop, margin time, target points, required chain, puyo to clear, initial fever count, fever power, colours, players. `Puyolib/GameSettings.h` (`RuleSetInfo`), `Client/settingsdialog.cpp`
- [ ] **[IN]** Character select screen (24 characters) and drop-set selection. `Puyolib/CharacterSelect.cpp`/`.h`; art in `Assets/Data/CharSelect/`
- [ ] **[IN]** Gameplay: fields, chains, nuisance, fever mode and counter, next-puyo display, all-clear, animations, per-character effects. `Puyolib/Game.cpp`, `Player.cpp`, `Field.cpp`, `Puyo.cpp`, `MovePuyo.cpp`, `NextPuyo.cpp`, `FeverCounter.cpp`, `Animation.cpp`, `OtherObjects.cpp`, `RuleSet/RuleSet.cpp`
- [ ] **[IN]** Deterministic RNG pools, including legacy RNG for old replays. `Puyolib/RNG/*`, `DropPattern.cpp`
- [ ] **[IN]** CPU opponents. `Puyolib/AI.cpp`
- [ ] **[IN]** Post-game menu (three options; rematch disabled when waiting, fewer than 2 players or ranked). `Puyolib/Menu.cpp`
- [ ] **[IN]** Spectating live matches. `Client/gamemanager.cpp` (`createGame(..., spectating)`)
- [ ] **[IN]** Ranked matchmaking state machine (find opponent, retry timer, close). `Puyolib/Game.cpp` (`rankedMatch`, `m_rankedState`)
- [ ] **[IN]** Game window: dock with in-game chat window, toggleable chat, fullscreen toggle (Esc leaves it), quick chat on Space, music/sound toggles, show names and score. `Client/gamewidget.cpp`, `gamewidgetgl.cpp`, `chatwindow.cpp`/`.ui`
- [ ] **[N/A]** OpenGL renderer, shader and font plumbing for the frontend. `Client/frontendgl.cpp`, `fshadergl.cpp`, `fimagegl.cpp`, `ffontgl.cpp`, `glmanager.cpp`, `glextensions.cpp`. The Rust Client replaces this with Bevy rendering.

### 2.6 Replays
- [ ] **[IN]** Replay dialog: add files (`*.rvs`, default folder `User/Replays/`), playlist, Play selected, Delete, Clear all, Close, name display mode (show all, hide except P1, hide all). `Client/replaydialog.cpp`/`.ui`
- [ ] **[IN]** Autosave replays after games (setting `savereplays`). `Client/gamemanager.cpp`
- [ ] **[IN]** Replay controls: Space pause, Up fast-forward (then x4), Down rewind, Left/Right previous/next replay in the playlist. `Client/gamewidgetgl.cpp`, `Puyolib/Game.cpp` (`ReplayState`, `nextReplay`, `previousReplay`)
- [ ] **[IN]** Replay file format version 3 (`kReplayVersion`, `ReplayHeader`, `saveReplay`, `loadReplay`) with handling for older versions. Reading existing `.rvs` files is a compatibility question for another ticket. `Puyolib/Game.h`, `Game.cpp`

### 2.7 Settings dialog (tabs)
Source for all: `Client/settingsdialog.cpp`/`.ui`; persistence in `Client/settings.cpp` (JSON, `Settings`).
- [ ] **[IN]** General: language, enable music, enable sound, autosave replays, save chat logs, autoreject after starting game, alert on name mention, default character, room password, telemetry toggles.
- [ ] **[IN]** Rules: base rules (default or custom) and the rule parameters listed in 2.5.
- [ ] **[IN]** Controls: Up, Down, Left, Right, A, B, Start key bindings for P1 (defaults: arrows, x, z, Return), plus gamepad via Inputlib. `Client/inputwidget.cpp`, `inputdialog.cpp`, `keynames.h`, `gamewidgetgl.cpp` (`HANDLE_JOY`), `Inputlib/`
- [ ] **[IN]** Customization (skins): Background, Puyo skin, Sound pack selectors, "apply character image to field". Skin assets in `Assets/User/Backgrounds/`, `Puyo/`, `Sounds/`. `Puyolib/AssetManager.cpp`, `AssetBundle.cpp`, `Client/mainwindow.cpp` (`generateFolderBundle`, `initAssetManagerTemplate`)
- [ ] **[IN]** Characters: per-character assignment map (the 24-character list). `Client/settings.cpp` (`charMap`/`setCharMap`)
- [ ] **[IN]** Music: playlists for Normal and Fever, add/remove, volume, loop mode (loop all or single), advance at round start, loop at least once, stop after round, randomize order. `Client/musicplayer.cpp`, `playlist.cpp`, `gameaudio.cpp`
- [ ] **[IN]** Volume control: music and sound sliders, sound effects (Audiolib backend: `Audiolib/`, `Client/fsoundalib.cpp`).
- [ ] **[OUT]** Importing any of the above from an existing legacy `puyovs.conf`/settings JSON.

### 2.8 Translations
- [ ] **[IN]** Seven languages: English, Chinese (Simplified), Czech, French, Japanese, Korean, Spanish, as JSON in `Assets/Language/*.json` (about 255-265 lines each). `Client/language.cpp`/`.h` (`LanguageManager`). Qt `tr()` comments such as `comment="TitleReplay"` in the `.ui` files are the keys.

### 2.9 Rankings
- [ ] **[IN]** The client has no standalone leaderboard screen. Ranking is limited to ranked-match queues, the ranked player count, per-match scores in the friendly list, and player search/profile text from the server. Any leaderboard would be server-side. `Client/mainwindow.cpp`, `searchdialog.cpp`

### 2.10 Present in source but not a user-facing feature
- `Client/mixerwindow.*`: placeholder "Tab 1/Tab 2" UI that no other Client file references. `Client/inputdialog.*` is only the "Waiting for input..." prompt used by the controls tab.
- `Audiotest/`, `Inputtest/`: developer test programs. **[OUT]** (tools).
- No level editor exists in this repo. `Puyolib/Menu.*` is the in-game post-match menu, not an editor.

## 3. Notes for the port
- Game rules, replays and skins live in `Puyolib/`, not in `Client/`. Feature parity is mostly a port of `Puyolib`, plus lobby and settings UI.
- The skin and sound-pack asset layout (`Assets/User/...`) and the `.rvs` replay format are contracts with existing user content; whether to keep them is a decision for downstream tickets.
