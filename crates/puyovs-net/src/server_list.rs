//! The community server list (`servers.txt`), as Build 31 reads it (ADR
//! 0008): one host per line, blank lines skipped (`Client/mainwindow.cpp`,
//! `getServerList`). When it can't be had, the list is the built-in
//! [`FALLBACK_SERVER`], so a player can always reach the live server.

use std::time::Duration;

/// Where Build 31 fetches the server list.
pub const SERVER_LIST_URL: &str = "https://www.puyovs.net/files/servers.txt";

/// The live server, used when the list can't be fetched.
pub const FALLBACK_SERVER: &str = "bayoen.fr";

/// Gives up on the list after this long.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The list is a few short lines; anything bigger isn't it.
const MAX_BYTES: u64 = 64 * 1024;

/// Fetches the server list from `url` (normally [`SERVER_LIST_URL`]).
/// Blocks for up to 10 s, so call it off the UI thread. Any failure, an
/// HTTP error or an empty list gives `[FALLBACK_SERVER]`.
pub fn fetch_server_list(url: &str) -> Vec<String> {
    let servers = fetch(url).map(|text| parse(&text)).unwrap_or_default();
    if servers.is_empty() {
        vec![FALLBACK_SERVER.to_owned()]
    } else {
        servers
    }
}

fn fetch(url: &str) -> Result<String, ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    agent
        .get(url)
        .header("User-Agent", "puyovs-rs")
        .call()?
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_string()
}

fn parse(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}
