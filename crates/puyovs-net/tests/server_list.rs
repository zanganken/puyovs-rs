//! The community server list, and the built-in fallback.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};

use puyovs_net::server_list::{FALLBACK_SERVER, SERVER_LIST_URL, fetch_server_list};

/// Serves one HTTP response on a local port and returns its URL.
fn serve_once(status: &str, body: &'static str) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url = format!(
        "http://{}/files/servers.txt",
        listener.local_addr().unwrap()
    );
    let status = status.to_owned();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4096];
        let _ = stream.read(&mut request);
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    });
    url
}

#[test]
fn the_list_comes_from_puyovs_net() {
    assert_eq!(SERVER_LIST_URL, "https://www.puyovs.net/files/servers.txt");
    assert_eq!(FALLBACK_SERVER, "bayoen.fr");
}

#[test]
fn each_non_empty_line_is_a_server() {
    let url = serve_once("200 OK", "bayoen.fr\r\nds-net.jp\n\n sinotan.ddo.jp \r");
    assert_eq!(
        fetch_server_list(&url),
        ["bayoen.fr", "ds-net.jp", "sinotan.ddo.jp"]
    );
}

#[test]
fn an_unreachable_list_falls_back_to_bayoen() {
    // Bind then drop, so nothing listens on the port.
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    assert_eq!(
        fetch_server_list(&format!("http://127.0.0.1:{port}/servers.txt")),
        ["bayoen.fr"]
    );
}

#[test]
fn an_http_error_or_an_empty_list_falls_back_to_bayoen() {
    assert_eq!(
        fetch_server_list(&serve_once("404 Not Found", "gone")),
        ["bayoen.fr"]
    );
    assert_eq!(
        fetch_server_list(&serve_once("200 OK", "\r\n\n")),
        ["bayoen.fr"]
    );
}
