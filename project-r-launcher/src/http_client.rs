use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

pub fn http_request(addr: &str, method: &str, path: &str, json_body: Option<&str>) -> Result<HttpReply, String> {
    http_request_with_headers(addr, method, path, json_body, &[], Duration::from_secs(2))
}

pub fn http_request_with_timeout(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    connect_timeout: Duration,
) -> Result<HttpReply, String> {
    http_request_with_headers(addr, method, path, json_body, &[], connect_timeout)
}

pub fn http_request_with_headers(
    addr: &str,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    extra_headers: &[(&str, &str)],
    connect_timeout: Duration,
) -> Result<HttpReply, String> {
    let mut stream = if let Ok(sock_addr) = addr.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&sock_addr, connect_timeout)
    } else {
        TcpStream::connect(addr)
    }
    .map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let body = json_body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n"
    );
    for (k, v) in extra_headers {
        let safe_v = v.replace(['\r', '\n'], "");
        req.push_str(&format!("{k}: {safe_v}\r\n"));
    }
    if !body.is_empty() || method == "POST" || method == "PUT" {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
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

    let (headers, resp_body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or((raw.as_str(), ""));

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
