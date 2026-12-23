use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

/// Parse `http://host:port` (optionally with a trailing path) into `host:port`
/// for `http_request`. Bare `host:port` is accepted as well.
pub fn backend_addr_from_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Backend URL is empty. Use http://127.0.0.1:3551.".to_string());
    }
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if trimmed.starts_with("https://") {
        return Err(
            "The local backend client supports http:// URLs only (for example http://127.0.0.1:3551)."
                .to_string(),
        );
    } else {
        trimmed
    };
    let addr = rest.split('/').next().unwrap_or("").trim();
    if addr.is_empty() || !addr.contains(':') {
        return Err(format!(
            "Backend URL '{url}' must look like http://127.0.0.1:3551."
        ));
    }
    Ok(addr.to_string())
}

pub fn http_request(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
) -> Result<HttpReply, String> {
    http_request_with_timeout(addr, method, path, json_body, Duration::from_secs(2))
}

pub fn http_request_with_timeout(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    connect_timeout: Duration,
) -> Result<HttpReply, String> {
    http_request_with_io_timeout(
        addr,
        method,
        path,
        json_body,
        connect_timeout,
        Duration::from_secs(5),
    )
}

pub fn http_request_with_io_timeout(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<HttpReply, String> {
    http_request_with_headers(
        addr,
        method,
        path,
        json_body,
        &[],
        connect_timeout,
        read_timeout,
    )
}

/// HTTP request with extra headers (for example `Authorization: Bearer ...`
/// when calling admin, diagnostics, or telemetry routes).
pub fn http_request_with_headers(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    headers: &[(&str, &str)],
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<HttpReply, String> {
    let mut stream = if let Ok(sock_addr) = addr.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&sock_addr, connect_timeout)
    } else {
        TcpStream::connect(addr)
    }
    .map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
    let _ = stream.set_read_timeout(Some(read_timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body = json_body.unwrap_or("");
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    if !body.is_empty() || method == "POST" || method == "PUT" {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (name, value) in headers {
        let clean_name = name.trim();
        let clean_value = value.trim().replace(['\r', '\n'], "");
        if !clean_name.is_empty() && !clean_value.is_empty() {
            req.push_str(&format!("{clean_name}: {clean_value}\r\n"));
        }
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Failed writing HTTP request: {e}"))?;
    stream
        .flush()
        .map_err(|e| format!("Failed flushing HTTP request: {e}"))?;

    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| format!("Failed reading HTTP response: {e}"))?;

    let (headers, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((raw.as_str(), ""));

    let status_line = headers.lines().next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);

    Ok(HttpReply {
        status,
        body: resp_body.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_url_parsing() {
        assert_eq!(
            backend_addr_from_url("http://127.0.0.1:3551").unwrap(),
            "127.0.0.1:3551"
        );
        assert_eq!(
            backend_addr_from_url("http://192.168.1.50:3551/").unwrap(),
            "192.168.1.50:3551"
        );
        assert_eq!(
            backend_addr_from_url("127.0.0.1:3551").unwrap(),
            "127.0.0.1:3551"
        );
        assert_eq!(
            backend_addr_from_url("http://127.0.0.1:3551/api").unwrap(),
            "127.0.0.1:3551"
        );
        assert!(backend_addr_from_url("https://example.com").is_err());
        assert!(backend_addr_from_url("").is_err());
        assert!(backend_addr_from_url("http://localhost").is_err());
    }
}
