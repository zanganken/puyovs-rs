# Clean game logic, with visible legacy quirks kept as explicit rules

The Rust Client's game logic is a fresh, idiomatic design, not a line-by-line translation of Puyolib. Wherever Wire Compatibility or legacy replays need it to behave exactly like the Legacy Client, each such legacy quirk is reproduced on purpose as a named, documented, tested rule. Quirks no other player or replay can see are dropped. If matching exactly turns out to be very costly, Wire Compatibility wins and legacy replay support is dropped first.

## Exception: the Seat follows Legacy's Player

A Seat's state and Phase handlers (`crates/puyovs-core/src/game/seat.rs`) follow Legacy's `Player` on purpose. The fields mirror `Player`'s members, and the handlers mirror its methods. A handler that touches other Seats is a method on `SeatTick`, the per-Tick context that holds `&mut [Seat]` plus the index of the Seat playing, as `Player` reaches into `m_currentGame->m_players`. This keeps Conformance traceable to Puyolib line by line: a Divergence in a replay or a golden trace leads straight to the Legacy code that decides it.

The rest of this decision still applies. Every quirk others can see stays a named Legacy Rule in the register, with its test. Code outside the Seat's state machine is designed idiomatically.
