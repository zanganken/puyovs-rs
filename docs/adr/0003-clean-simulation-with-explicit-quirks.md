# Clean game logic, with visible legacy quirks kept as explicit rules

The Rust Client's game logic is a fresh, idiomatic design, not a line-by-line translation of Puyolib. Wherever Wire Compatibility or legacy replays need it to behave exactly like the Legacy Client, each such legacy quirk is reproduced on purpose as a named, documented, tested rule. Quirks no other player or replay can see are dropped. If matching exactly turns out to be very costly, Wire Compatibility wins and legacy replay support is dropped first.
