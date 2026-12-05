# Bevy as the game engine

The Rust Client is built on Bevy. We picked it over macroquad (simpler, but no tooling) and Fyrox (has an editor, smaller community) because it has the largest Rust game-dev community, targets Windows, Linux and macOS, and its Remote Protocol lets MCP tooling inspect a running game, which helps agent-driven development.
