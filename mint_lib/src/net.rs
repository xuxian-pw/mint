//! Shared HTTP client setup, so that every request honors the configured proxy.

use std::sync::OnceLock;

use reqwest::{Proxy, Url};
use tracing::{info, warn};

/// Proxy used by all clients. `None` means no proxy is configured, in which case reqwest falls
/// back to the system proxy settings.
static PROXY: OnceLock<Option<Proxy>> = OnceLock::new();

/// Set the proxy used by all clients created afterwards. Only the first call has an effect.
///
/// If the proxy is unusable an error is returned and the system proxy settings are used instead.
pub fn init_proxy(proxy: Option<&str>) -> Result<(), String> {
    let (proxy, result) = match proxy.map(parse_proxy).transpose() {
        Ok(proxy) => (proxy.flatten(), Ok(())),
        Err(e) => {
            warn!("ignoring configured proxy: {e}");
            (None, Err(e))
        }
    };
    if PROXY.set(proxy).is_err() {
        warn!("proxy is already initialized");
    }
    result
}

/// Client builder with the configured proxy applied.
pub fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    match PROXY.get() {
        Some(Some(proxy)) => builder.proxy(proxy.clone()),
        _ => builder,
    }
}

/// Client with the configured proxy applied.
pub fn client() -> reqwest::Client {
    client_builder()
        .build()
        .expect("failed to construct reqwest client")
}

/// Parse a user supplied proxy address. Returns `None` if it is blank.
///
/// Error messages never contain the address since it may include a password.
pub fn parse_proxy(input: &str) -> Result<Option<Proxy>, String> {
    let Some(url) = parse_proxy_url(input)? else {
        return Ok(None);
    };
    let proxy = Proxy::all(url.clone()).map_err(|_| "Proxy address cannot be used".to_string())?;
    info!(
        "proxy = {}://{}:{}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.port_or_known_default().unwrap_or(1080)
    );
    Ok(Some(proxy))
}

fn parse_proxy_url(input: &str) -> Result<Option<Url>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }

    let with_scheme = if input.contains("://") {
        input.to_string()
    } else {
        format!("http://{input}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|e| format!("Invalid proxy address: {e}"))?;

    match url.scheme() {
        "http" | "https" | "socks5h" => {}
        // Let the proxy resolve hostnames, local DNS may be unreliable where a proxy is needed.
        "socks5" => url.set_scheme("socks5h").expect("valid scheme change"),
        _ => return Err("Proxy must start with http://, https:// or socks5://".to_string()),
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("Invalid proxy address: missing host".to_string());
    }

    Ok(Some(url))
}

#[cfg(test)]
mod test {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    use super::*;

    fn normalized(input: &str) -> Option<String> {
        parse_proxy_url(input).unwrap().map(|u| u.to_string())
    }

    #[test]
    fn blank_means_no_proxy() {
        assert_eq!(normalized(""), None);
        assert_eq!(normalized("  "), None);
    }

    #[test]
    fn accepts_supported_addresses() {
        for (input, expected) in [
            ("127.0.0.1:7890", "http://127.0.0.1:7890/"),
            (" localhost:7890 ", "http://localhost:7890/"),
            ("https://example.com:8443", "https://example.com:8443/"),
            ("socks5://127.0.0.1:7890", "socks5h://127.0.0.1:7890"),
            ("http://user:pw@127.0.0.1:1", "http://user:pw@127.0.0.1:1/"),
        ] {
            assert_eq!(normalized(input).as_deref(), Some(expected), "{input}");
        }
    }

    #[test]
    fn rejects_bad_addresses() {
        for input in [
            "ftp://127.0.0.1:21",
            "socks4://127.0.0.1:1080",
            "http://",
            "socks5://",
            "127.0.0.1:99999",
        ] {
            assert!(parse_proxy_url(input).is_err(), "{input}");
        }
    }

    fn read_headers(stream: &mut TcpStream) -> String {
        let mut buf = vec![];
        while !buf.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            buf.push(byte[0]);
        }
        String::from_utf8(buf).unwrap()
    }

    fn respond(stream: &mut TcpStream) {
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .unwrap();
    }

    fn fetch_through(proxy: &str) -> String {
        reqwest::blocking::Client::builder()
            .proxy(parse_proxy(proxy).unwrap().unwrap())
            .build()
            .unwrap()
            .get("http://mint.invalid/test")
            .send()
            .unwrap()
            .text()
            .unwrap()
    }

    #[test]
    fn requests_go_through_http_proxy() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_headers(&mut stream);
            respond(&mut stream);
            request
        });

        assert_eq!(fetch_through(&format!("user:pw@{addr}")), "ok");
        let request = server.join().unwrap().to_lowercase();
        assert!(request.starts_with("get http://mint.invalid/test "));
        assert!(request.contains("proxy-authorization: basic "));
    }

    #[test]
    fn requests_go_through_socks5_proxy_with_remote_dns() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();

            let mut greeting = [0; 2];
            stream.read_exact(&mut greeting).unwrap();
            stream
                .read_exact(&mut vec![0; greeting[1] as usize])
                .unwrap();
            stream.write_all(&[5, 0]).unwrap();

            // version, command, reserved, address type, hostname length
            let mut head = [0; 5];
            stream.read_exact(&mut head).unwrap();
            assert_eq!(head[3], 3, "hostname must be resolved by the proxy");
            let mut host = vec![0; head[4] as usize];
            stream.read_exact(&mut host).unwrap();
            stream.read_exact(&mut [0; 2]).unwrap();
            stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();

            read_headers(&mut stream);
            respond(&mut stream);
            String::from_utf8(host).unwrap()
        });

        assert_eq!(fetch_through(&format!("socks5://{addr}")), "ok");
        assert_eq!(server.join().unwrap(), "mint.invalid");
    }
}
