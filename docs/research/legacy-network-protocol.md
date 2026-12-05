# Legacy network protocol and server

Research for ticket #2. Primary source: `puyonexus/puyovs` at commit `13b628cbd8b65126743c165ed37dbb26929f4f39` (main, 2026-05-17), GPL-3.0. All paths are relative to that repo. Nothing was built or run.

## Short answer

- Transport is ENet 1.3.6 (vendored in `ThirdParty/enet`), UDP port **2424**, all traffic reliable on ENet channel 0. On top sits a small IRC-like layer ("PVS_ENet"): server-assigned peer id, nick, channels with a per-peer status byte, and text messages with a 1-byte subchannel.
- Gameplay does **not** send board states. Each human sends *results of their own play*: piece-position snapshots (`m`), a "piece placed" message (`p`), garbage-drop confirmations (`g`/`n`) and lose/fever/offset events. Every client **simulates every other player locally** with the same game code and applies those messages at defined points. A full board only travels to late-joining spectators (`spectate|...`).
- Therefore **the legacy game logic must run identically on every client**: chain resolution, scoring, garbage maths, the next-piece RNG (Mersenne Twister based), fever chains and phase timing are all recomputed locally from the peer's placed pieces. Only a handful of values are trusted from the sender (see section 4).
- The server is a **relay plus lobby/auth/matchmaking service**. It does not simulate games and does not validate gameplay. The public part (`PVS_ENet/PVS_Server.*`) is only the generic channel relay library. The concrete server application (login, accounts, ranked matchmaking, Glicko2, admin tools, MOTD, search) is **not in any public puyonexus repo**.
- Version check is implicit: the protocol version integer (`PVSVERSION = 32`) is baked into **channel names**, so clients on different versions never see each other's rooms. No handshake carries the version. The ranked matchmaking request also carries it explicitly.

## 1. Layering and framing

### 1.1 ENet

- Client host: `enet_host_create(nullptr, 1, N_CHANNELS, 0, 0)`: one outgoing connection, `N_CHANNELS = 10`, no bandwidth limits, no compression, no checksum (`PVS_ENet/PVS_Client.cpp:52-69`). Connect: `enet_host_connect(host, address, N_CHANNELS, 0)` (`:72-81`), so the channel count must be 10.
- Port 2424 is hard-coded on client (`PVS_Client.cpp:58`) and server (`PVS_Server.cpp:53`). Server `N_MAXCLIENTS = 1000` (`PVS_Server.h:12`).
- Every packet is `ENET_PACKET_FLAG_RELIABLE` on ENet channel 0 (`PVS_Client.cpp:166-174`, `PVS_Server.cpp:69-79`). The other 9 channels are unused. The game depends on ENet reliable-ordered delivery.
- `enet_host_flush` after every send; no batching.
- Rust consequence: needs the ENet 1.3.x wire protocol (binding to libenet or a compatible implementation), 10 channels, no compression, no checksum.

### 1.2 PVS packet encoding

`packetWriter` / `packetReader` (`PVS_ENet/PVS_Packet.h:27-114`, `PVS_Packet.cpp`; layout comment at `PVS_Packet.cpp:15-185`).

- Byte 0: packet type (`PT_*`, `PVS_Packet.h:10-25`).
- 2- and 4-byte integers are **big endian** (`htons`/`htonl`, `PVS_Packet.h:55-58`). 1-byte values are raw. Only u8/char/u32 are used on the wire.
- Strings: raw bytes terminated by one NUL; reader rejects strings with no NUL inside the packet (`PVS_Packet.cpp:225-240, 275-291`). UTF-8 in practice (`Client/netclient.cpp:77-87`).
- No packet length field (ENet provides it). Raw variants carry an explicit u32 length.

| # | Name | Layout after the type byte |
|---|------|----------------------------|
| 1 | PT_CONNECT | server to client: `u32 peerId`. Sent right after ENet connect, then a channel list (`PVS_Server.cpp:82-101`). |
| 2 | PT_MESSERVER | client to server: `u32 senderId, u8 subchannel, str msg`. Server to client: `u8 subchannel, str msg` (no id). Login, matchmaking, admin, etc. |
| 3 | PT_MESCHANNEL | client to server: `u32 senderId, u8 sub, str channel, str msg`. Server relays to every other member, same layout (`PVS_Server.cpp:163-201`). |
| 4 | PT_MESCHANNELPEER | client to server: `u32 senderId, u8 sub, u32 targetId, str channel, str msg`. Server to target: `u32 senderId, u8 sub, str channel, str msg` (`:202-240`). |
| 5, 6 | PT_RAWMESCHANNEL(PEER) | binary payload with `u32 len`. **Never used by the game** (`Client/netclient.cpp:289-297`). Server relay of them is buggy (`PVS_Server.cpp:267, 313`). Ignore. |
| 7 | PT_NAME | client to server: `u32 id, str name` (max 511 bytes, `PVS_Client.cpp:96-111`). Reply: `u8 ok`; if ok then `str name, str oldName`; failure reply is just `u8 0` (`PVS_Server.cpp:325-372`). |
| 8 | PT_REQUESTNEWCHANNEL | client to server: `u32 id, str name, str description, u8 status, u8 lock, u8 autodestroy`. If new, server broadcasts PT_NEWCHANNEL to all peers. Creator is then joined and gets the join reply. If the channel exists the creator just joins (`:373-461`). |
| 9 | PT_REQUESTJOINCHANNEL | client to server: `u32 id, str channel, u8 status`. Reply: `u8 ok`; if ok `str name, str description, u32 npeers, {u32 id, str name, u8 status}*`. Others get PT_PEERJOINCHANNEL (`:462-538`). Requires the peer to have set a name, else ok=0. |
| 10 | PT_REQUESTLEAVECHANNEL | client to server: `u32 id, str channel` (`:539-555`). |
| 11 | PT_PEERJOINCHANNEL | server to client: `u8 join(1)/leave(0), str channel, u32 id, str name, u8 status`. |
| 12 | PT_PEERLIST | defined, unused. |
| 13 | PT_CHANNELLIST | client to server: `u32 id`. Reply: `u32 n, {str name, str description}*`. Also pushed on connect. |
| 14 | PT_NEWCHANNEL | server to all peers: `u8 create(1)/destroy(0), str name [, str description]`. |
| 15 | PT_CHANGEDESCRIPTION | client to server: `str channel, str description` (rejected if channel `lock`ed). Server rebroadcasts to **all** peers (`:565-606`). |
| 16 | PT_CHANGESTATUS | client to server: `u32 id, str channel, u8 status`. Server to all channel members including the sender: `u32 id, str channel, u8 new, u8 old` (`:607-646`). No-op if unchanged. |

Quirks a compatible client must tolerate:
- Client `receive()` has missing `break`s after PT_MESCHANNELPEER, PT_RAWMESCHANNELPEER and PT_CHANGEDESCRIPTION, so those fall through into the next case (`PVS_Client.cpp:298-299, 358-360, 489-490`). Harmless in practice; a reimplementation should not emit anything that relies on it.
- Client `sendToServer(uchar, std::string)` passes the member `subChannel` instead of its argument (`PVS_Client.cpp:592-595`). The `const char*` overload the game uses is correct.
- The client sends its own `getID()` in every request. The server trusts the id in the payload and does not check it against the ENet peer (`PVS_Server.cpp:181`). The Rust client must still send its real id.

### 1.3 Peer model

- `id`: server-assigned u32 from a global counter starting at 1 (`PVS_Server.cpp:8-9, 89-97`).
- `name`: set by PT_NAME after login; unique among currently connected peers (`PVS_Server.cpp:336-349`).
- Per-channel `status` byte; game meaning in 2.5.

## 2. Application layer (Client/)

### 2.1 Subchannels

Message subchannel byte (`Client/netclient.h:18-36`, `Puyolib/global.h:11-17`):

| Value | Name | Use |
|---|---|---|
| 0 | CHAT | room chat |
| 1 | CHALLENGE | lobby challenge invitations |
| 2 | CHALLENGERESPONSE | accept/reject |
| 3 | GAME | all in-match traffic |
| 4 | CHAT_PRIVATE | private chat |
| 9 | MATCH | ranked matchmaking (`CHANNEL_MATCH`) |

Subchannels used with PT_MESSERVER (`netclient.h:25-36`): 0 debug, 1 userinfo, 2 login, 3 register, 4 error, 5 moderator, 6 admin, 7 response (kick message), 8 MOTD, 9 match, 10 search, 11 info.

### 2.2 Connect, login, lobby

1. The client fetches a server list from `https://puyovs.com/files/servers.txt` (`Client/mainwindow.cpp:983-992, 1123-1142`). The live file currently lists `bayoen.fr`, `ds-net.jp`, `sinotan.ddo.jp`. Default server is `ds-net.jp` (`Client/common.h:17`).
2. Client-side checks: name length 3..255, chars 33..122 and not `|` (`mainwindow.cpp:163-177`); password at least 3 chars; password is stored and sent as **lowercase hex MD5**, unsalted (`:179-188`). ENet traffic is plaintext.
3. ENet connect to host:2424. Server sends PT_CONNECT(id) then PT_CHANNELLIST (`PVS_Server.cpp:82-101`).
4. On PT_CONNECT the client sends `MESSERVER sub=2` (LOGIN) with `"<username>|<md5hex>"` (`mainwindow.cpp:414-418, 600-603`).
5. Server replies on sub 2 with one of `ok:0` (user), `ok:1` (admin), `ok:2` (moderator), `passfail`, `namefail` (no such account), `tempBanned|<secondsLeft>` (`mainwindow.cpp:538-592`).
6. On `namefail` the client offers registration: `sub=3` (REGISTER) `"<user>|<md5hex>"`; reply `ok`, `countfail` (too many accounts) or anything else = failure. After `ok` it logs in again.
7. After login ok the client sends PT_NAME with the username. If denied it retries with `_` appended until the name ends in `___`, then shows "...at least 3 letters and 32 letters max... only ASCII characters (0-9, a-z, A-Z or @[]^_`)" (`mainwindow.cpp:610-628`). That text implies server-side 3..32 length and charset rules; the server code is not public.
8. After PT_NAME ok: lobby shown, client requests MOTD (`sub=8`, empty message, `:617`) and creates-or-joins chat room `PVSL0032Main` (`:486`). Other rooms come from PT_CHANNELLIST / PT_NEWCHANNEL and are joined by name (`:854, 1120`).
9. Ranked counts: `sub=11` `"getrankedcount|32"`; reply `"<x>|<tsuCount>|<feverCount>"` (`mainwindow.cpp:718-730`).
10. Other server requests: user info (`sub=1`, msg = nick), search (`sub=10`), admin/moderator commands (`sub=6/5`, `"<cmd>|<args>"`, `Client/admindialog.cpp:33-40`).
11. Logout: `enet_peer_disconnect`, waits up to 3 s (`PVS_Client.cpp:114-139`). Server removes the peer from all channels and notifies them (`PVS_Server.cpp:104-125`).

### 2.3 Channel naming is the version check

Prefixes (`Client/netclient.cpp:44-47`, `netclient.h:52-55`) with `PVSVERSION = 32` (`Client/common.h:11`):

- Chat rooms `PVSL0032<name>` (4-digit zero padded)
- Friendly match rooms `PVSM0032<nick><5-digit id><3-digit counter>:<pwhash>`
- Ranked Tsu `PVST32...`, ranked Fever `PVSF32...` (not padded)

The client only lists and joins channels whose prefix matches its own version (`mainwindow.cpp:248, 334, 649`). A different-version client sees an empty world; a mismatch is never detected during login. Ranked matchmaking also sends the number: `"new|32|<0 tsu|1 fever>"` (`Client/gamemanager.cpp:222-223, 692-694`).

Consequence: to interoperate the Rust client must use the same `PVSVERSION` as the live population (repo HEAD says 32) and stay behaviourally identical to that release wherever it touches the wire or the simulation.

### 2.4 Friendly matches (challenge flow)

All in `Client/chatroomform.cpp`:

1. Challenger builds a room name `PVSM0032` + nick + `%05i` (own id) + `%03i` (counter mod 1000) + `:` + optional MD5 of a room password (`:509-515`). Rules string (`Client/common.cpp:108-124`): `rules:Tsu|marginTime:..|targetPoint:..|requiredChain:..|initialFeverCount:..|feverPower:..|puyoToClear:..|quickDrop:..|colors:..|Nplayers:..`, or `rules:<X>|default|Nplayers:N`. Rule names: `Tsu`, `Fever`, `Fever(15th)`, `EndlessFeverVS`.
2. PT_MESCHANNELPEER subchannel 1 to the target: `"<room>|<rules>"`.
3. Target answers on subchannel 2: `accept` / `reject`; `autoreject` and `cancel` travel on subchannel 1. A peer's lobby status byte 1 means auto-reject is on (`:533-536`).
4. After acceptance the challenger sends a channel message on subchannel 1: `roomName:<room>|namep1:<nick>|namep2:<nick>|<rules>` (`:619-641`), which lets others click through to spectate. Up to 10 players (`Nplayers`).
5. Each participant creates a game; on widget init it calls `createChannel(roomName, "", lock=false, autodestroy=true)` (`Client/gamewidgetgl.cpp:287-288`). First creates, others join. The server broadcasts the new channel to everyone so it shows in the matches list. Players keep its description updated (`type:friendly|rules:...|current:N|channelname:..|currentscore:...`, `Puyolib/Game.cpp:1002-1050`) via PT_CHANGEDESCRIPTION.
6. Room passwords are purely client-side (hash lives in the channel name); the server never checks one.

### 2.5 In-room status byte

`status` per peer per channel (`Client/gamemanager.cpp:263-348, 540-612`): `0` joined/undecided, `1` player, `2` spectator. On join a client counts peers: if it is alone or seats remain it sets status 1, otherwise sets 2 and leaves with "Room is full". Spectators set 2 immediately. **Seats are a client convention**, not a server rule. Player slots are bound in peer-list order (`bindPlayer`, `Puyolib/Player.cpp:2303`).

### 2.6 Ranked matchmaking

- Client opens a ranked game with no room and sends `MESSERVER sub=9`: `new|32|<0|1>` (`gamemanager.cpp:221-224`); later `find|<0|1>` after timers (`Puyolib/Game.cpp:1453-1463`).
- Server replies on sub 9 (`gamemanager.cpp:636-701`): `empty`, `match|<roomName>|<opponent>|<rating>|<ratingDev>|<wins>|<losses>|<maxWins>` (exactly 8 tokens), `end`, or `result|<rating>|<ratingDev>`.
- On `match` **both** clients create the channel `roomName` and play there exactly like a friendly match. The server picks the pair, names the room and tracks the series.
- Reporting: the loser's client sends `sub=9 "score"` (`Puyolib/Player.cpp:1920-1921`); rematch sends `accept` (`Puyolib/Menu.cpp:122`); closing sends `quit` (`gamemanager.cpp:243-246`). So **the server learns results from client reports** and cannot verify the game.

## 3. In-match protocol (subchannel 3 = CHANNEL_GAME)

### 3.1 Room messages

Handled in `GameManager::channelMessageReceived` / `peerChannelMessageReceived` (`Client/gamemanager.cpp:408-538`). All `|`-separated ASCII decimal text.

- `select|<character>` / `choice|<character>`: character select (`Puyolib/CharacterSelect.cpp:284-285, 320-321`).
- `rematch|<seed>|<wins>|<id1>|<id2>...`: sent on rematch press (`Puyolib/Menu.cpp:100-125`). The seed is a random int in `[0,1000000)` proposed by that player; the id list is everyone considered present.
- To a newly joined peer, from each player (`gamemanager.cpp:350-373`): `update|<character>|<proposedSeed>|<rematching 0/1>|<wins>`, then a `spectate|...` dump (3.4).

### 3.2 Starting a game and the RNG contract

- On (re)start each client runs `Game::resetPlayers` (`Puyolib/Game.cpp:853-886`): the **active player with the lowest online id** supplies the seed (`m_proposedRandomSeed`) used as `m_randomSeedNextList`. All clients agree without server involvement.
- Every player's next-list RNG is seeded with that same seed (`Player.cpp:372-380`), so all players see the same piece sequence.
- RNG kind: `makePuyoRng("legacy" | "classic", seed, 0)` (`Player.cpp:525-529`). All online rule sets set `m_legacyRng = true` (`Puyolib/RuleSet/RuleSet.cpp:565, 758, 949, 1332, 1594, 1821`), i.e. `LegacyPuyoRng`: Mersenne Twister `init_genrand(seed)`, colour = `int(mt.random() * colors)` mapped to Red/Green/Blue/Yellow/Purple (`Puyolib/RNG/LegacyPuyoRng.cpp`).
- Fever-chain and nuisance-drop RNG are seeded with `m_randomSeedNextList + onlineId` (`Player.cpp:76-82, 240, 257-270`), where `onlineId` is the **server-assigned peer id**. Every client recomputes everyone's streams from the ids.
- Offline/CPU play uses an unsynchronised global RNG (`Puyolib/global.cpp:62-66`).

### 3.3 Per-turn messages (controlling client to all room members)

The sender simulates its own play; everyone else simulates that player as `PlayerType::ONLINE`, applying only these messages. The game is frame based (60 fps; `GameManager::exec` ticks every 8 ms, `gamemanager.cpp:721-745`).

| Msg | Sent when | Payload and receiver behaviour |
|---|---|---|
| `m` | In MOVE phase on left/right/A/B press or repeat, down toggle, and at spawn (`Puyolib/MovePuyo.cpp:1121-1146`). Not sent in rooms with more than 10 players. | `m|matchTimer|x1|y1|x2|y2|x3|y3|x4|y4|bigColor|rotation|rotateCounter|fallCounter|flipCounter|scoreVal|turns|down`. Applied only if `turns` equals the receiver's count (`MovePuyo.cpp:1027-1059`). Cosmetic mirror of the falling pair. |
| `q` | Quick drop (`MovePuyo.cpp:436-445`) | `q|x1|y1|x2|y2`; receiver snaps and drops the pair (`:1062-1098`). |
| `p` | Pair committed to field (`Puyolib/Field.cpp:707-717`) | `p|color1|color2|colorBig|x1|y1|x2|y2|x3|y3|x4|y4|scoreVal|dropBonus|marginTimer|divider|bonusEq`. Receiver **ends MOVE for that player and places the pieces at these coordinates** (`MovePuyo.cpp:1208-1224`, `Field.cpp:674, 730-753`), taking score value, drop bonus, divider, bonus-EQ from the message and adopting `marginTimer` if `own + 20*60 >= received`. It then **locally simulates** gravity, chain search, popping, scoring and garbage for that player. |
| `g` / `n` | After the turn resolved (`Field.cpp:1495-1530`) | `g|<amount>` or `n` (nothing dropped). An ONLINE player waits in WAITGARBAGE for it (`Player.cpp:2433-2460`) and drops exactly that amount. **Authoritative garbage sync.** |
| `d` | Receiver replies after consuming `g`/`n` (`Player.cpp:2455-2457`) | No payload. Sender counts unacked turns per peer (`m_waitForConfirm`, `Field.cpp:1525-1531`) and stalls if any peer is more than 3 behind (`Player.cpp:2417-2431`). **Flow control.** |
| `fo` | Garbage offset happens (`Player.cpp:1652-1658`) | Receivers run `onOffset` for that player (`Player.cpp:2376-2379`). |
| `fe` / `fc` | Each turn in fever rules (`Player.cpp:2044-2085`) | Fever end/continue; ONLINE player waits in CHECKENDFEVERONLINE. Fever time is only tracked by the owning client. |
| `l` | Top-out (`Player.cpp:1803-1810`) | Receiver enters WAITLOSE, calls `setLose()`, replies `o` as a peer message (`Player.cpp:2476-2493`). |
| `o` | Reply to `l` | Peer message; sender waits for these (`m_loseConfirm`). |
| `s|n`, `c|n` | Fever spice/colour menus (`Player.cpp:1000-1115`) | Selection index. |

Messages are queued FIFO per ONLINE player (`Player::addMessage`, `Player.cpp:2387-2413`); `d` and `o` are consumed immediately; each phase pops only what it expects. ENet's ordering means queue order equals send order.

### 3.4 Spectators and late joiners

A player that sees a peer join sends `update|...` then `spectate|phase|normalField |fever|feverField |feverCount|seed|feverRngCalled|turns|colors|marginTimer|chain|currentFeverChain|normalGQ|predictedChain|allClear|` (writer `Puyolib/Game.cpp:1052-1081`, parser `Player.cpp:2482-2560`). This is the **only place a board state crosses the wire** (field as a string plus counters). The receiver re-seeds and fast-forwards RNG streams by call counts (fever calls, and 2 next-list draws per turn). Note the writer and parser field lists do not line up exactly (the writer sends no fever garbage queue; the parser expects one), a legacy bug to replicate or avoid when emitting this message.

### 3.5 Replays

Replays store the same message stream (messages under 64 chars) in `.rvs`, zlib-compressed and XOR-obfuscated with the key `pvs2424` (`Puyolib/Game.cpp:18-23, 1200-1245`). That key is replay obfuscation only, not a network key.

## 4. How a match stays in sync

1. Shared seed from the lowest-id active player's rematch proposal; per-player fever/nuisance seeds = seed + player id.
2. Each client runs the full simulation of all players.
3. Authoritative inputs from each human: `p` (placement, score value, drop bonus, margin timer), `g`/`n`, `l`, `fe`/`fc`, `fo`. These resync chain and garbage results every turn.
4. Flow control: `d` ack after each garbage message; a sender stops chaining when a peer is more than 3 turns behind.
5. No tick-numbered input log, no rollback, no state hashes or desync detection. If simulations diverge nothing notices; boards drift until a `g` message overrides the garbage amount.
6. Clients wait on peers only in WAITGARBAGE, WAITCONFIRMGARBAGE, WAITLOSE and CHECKENDFEVERONLINE; movement is mirrored without waiting.

### What the Rust client must reproduce exactly

- The wire format and message strings above (peers parse with `sscanf("%i")`).
- Mersenne Twister parameters and the `int(random*colors)` mapping, the seed derivation, and the order and number of RNG calls (2 next-list draws per turn), plus fever chain tables (`Puyolib/DropPattern.cpp`).
- Chain, score and garbage formulas of the four online rule sets in `Puyolib/RuleSet/RuleSet.cpp` (TSU_ONLINE about `:1050`, FEVER_ONLINE `:1207`, FEVER15_ONLINE `:1446`, ENDLESSFEVERVS_ONLINE `:1697`), the phase machine order, margin-time handling and `m_divider = max(2, activePlayers)` (`Field.cpp:694`). Receivers recompute everything except what `p`/`g` carry.
- The phases that wait for peer messages and the 3-turn `waitForConfirm` stall rule; otherwise a Rust client deadlocks or drifts against a Legacy Client.

## 5. The server

### 5.1 Where is the code, who runs it?

- **Public**: `PVS_ENet/PVS_Server.{h,cpp}` and `PVS_Channel.*` in `puyonexus/puyovs`: generic relay (peer ids, unique names, channels, status, fan-out, channel list). `PVS_Server` is abstract with pure virtual callbacks (`PVS_Server.h:23-34`); nothing in the repo subclasses it.
- **Not found**: the concrete server (accounts DB, login/register, channel policy, ranked queue, Glicko2, tempbans, admin/mod commands, MOTD, search, user info, kick messages). Searched: every repo in the `puyonexus` GitHub org (`puyosim`, `puyovs.com`, `puyovs.net-redirector`, `puyovs`, `qt-sdk-builder`, `puyonexus`, `anim-gif`), GitHub code and repo search, the repo's `Contrib/`. `puyovs.net-redirector` is only an HTTP shim for the update and server-list URLs.
- The website FAQ (`puyovs.com` repo, `howto.pug:25-60`) describes the server: passwords stored server-side, no reset (admin deletes the account), ranked opponents chosen by the server, Glicko2 rating updated after every best-of-x match, rating shown as `???` while deviation exceeds 150.
- **Who runs it**: community-run. `puyovs.com` publishes `servers.txt` listing `bayoen.fr`, `ds-net.jp`, `sinotan.ddo.jp` (default `ds-net.jp`, also `Assets/Data/Lobby/Settings.json:46`). Repo commits are mostly by `jchv`, with `LossRain` and `Xkower8181`. Which person or group administers each host is not stated in any source. This stays an open question; the decision that the existing server is off-limits stands.

### 5.2 What the public relay enforces

- A peer needs a name before creating or joining channels (`PVS_Server.cpp:394, 475`).
- Names are unique among connected peers (`:336-349`).
- Channel messages require the claimed sender id to be a channel member; direct messages need both ends in the channel and `id != target` (`:177-228`).
- Create/join de-duplication, auto-destroy when empty (`PVS_Channel.cpp:156-162`), description lock (`:206`).
- Status broadcasts only when the value changes (`:623`).
- Nothing else: no rate limits, no size caps beyond ENet, no content checks, no sender authentication, no seat limit, no game-rule checks.

### 5.3 What the closed server does (inferred from client behaviour, unverified)

- Auth: MD5 hex hashes, register, `ok:0/1/2`, `passfail`, `namefail`, `tempBanned|secs`, account count limit.
- Name rules: 3..32 chars from `0-9a-zA-Z@[]^_` and backtick (`mainwindow.cpp:624`).
- MOTD, user info text (first line is the nick, `chatroomform.cpp:224-231`), search, admin/mod command channels, kick message channel (`sub=7`).
- Ranked: queue by rule type and `PVSVERSION`, pairs by rating, names the room, best-of-N series, consumes `score`/`accept`/`quit`, sends `end`/`result`, publishes ranked player counts and ranked rooms in the channel list so they can be spectated.
- No sign it validates in-game messages; they are opaque text on subchannel 3.

## 6. Implications for later decisions

- Transport and lobby compatibility is moderate work: ENet 1.3 plus 16 packet types plus small text protocols. The closed server does not block it because the client-visible contract is fully readable in `Client/`.
- Gameplay compatibility is the hard constraint: a faithful, deterministic port (same RNG, constants, phase machine and peer-wait points). The Rust client cannot freely redesign the simulation (for example fixed-point or rollback netcode) and still play Legacy Clients.
- Rust-only extras could ride on subchannel 3 since the server relays arbitrary text, but Legacy peers would feed unknown messages into `addMessage` and misbehave, so they would need capability gating.
- Pin protocol version 32 in channel names unless the live population has moved on; any new legacy release silently partitions users.
- Security is weak (plaintext, MD5, client-reported ranked results, spoofable sender id); a Rust client cannot improve it without server cooperation.
- Not answerable from public sources: server source and operators, its exact name validation, message length limits, idle/ping timeouts (only ENet defaults are visible).
