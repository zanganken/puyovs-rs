# Wire compatibility with the Legacy Client

The Rust Client speaks the Legacy Client's existing network protocol and talks to the existing server, so old and new players can play each other. A new protocol with rollback netcode would be the modern default, but we chose not to split the community. The netcode is therefore bound to whatever model the legacy protocol uses (it must reproduce the Legacy Client's game simulation exactly), and protocol changes can't be made on our side alone.
