use axum::{
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
};
use dashmap::DashMap;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Instant,
};

type HmacSha256 = Hmac<Sha256>;

struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

#[derive(Clone)]
pub struct SecurityState {
    buckets: Arc<DashMap<IpAddr, Bucket>>,
    pub max_tokens: f64,
    pub refill_per_sec: f64,
    pub gs_hmac_secret: String,
    pub admin_bearer_token: String,
}

impl SecurityState {
    pub fn new(gs_hmac_secret: String, admin_bearer_token: String) -> Self {
        Self {
            buckets: Arc::new(DashMap::new()),
            max_tokens: 60.0,
            refill_per_sec: 15.0,
            gs_hmac_secret,
            admin_bearer_token,
        }
    }

    pub fn verify_gs_signature(&self, payload: &[u8], hex_sig: &str) -> bool {
        let Ok(mut mac) = HmacSha256::new_from_slice(self.gs_hmac_secret.as_bytes()) else {
            return false;
        };
        mac.update(payload);
        let Ok(sig_bytes) = hex::decode(hex_sig) else {
            return false;
        };
        mac.verify_slice(&sig_bytes).is_ok()
    }
}

fn parse_forwarded_ip(raw: &str) -> Option<IpAddr> {
    // X-Forwarded-For can contain a chain; only the first (client) entry is
    // trusted here. Strip quotes and optional ports/brackets added by proxies.
    let candidate = raw.split(',').next()?.trim().trim_matches('"');
    if candidate.is_empty() {
        return None;
    }
    if let Ok(ip) = candidate.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(addr) = candidate.parse::<SocketAddr>() {
        return Some(addr.ip());
    }
    if let Some(rest) = candidate.strip_prefix('[') {
        if let Some((host, _)) = rest.split_once(']') {
            if let Ok(ip) = host.parse::<IpAddr>() {
                return Some(ip);
            }
        }
    }
    if let Some((host, port)) = candidate.rsplit_once(':') {
        if !host.is_empty()
            && !host.contains(':')
            && !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
        {
            if let Ok(ip) = host.parse::<IpAddr>() {
                return Some(ip);
            }
        }
    }
    None
}

/// Resolve the real client IP. Reverse proxies on loopback/LAN set
/// `CF-Connecting-IP` (Cloudflare) or `X-Forwarded-For` (ngrok/Nginx); when
/// neither yields a valid IP, fall back to the socket peer address.
pub fn extract_client_ip(headers: &HeaderMap, fallback: IpAddr) -> IpAddr {
    for name in ["cf-connecting-ip", "x-forwarded-for"] {
        if let Some(value) = headers.get(name).and_then(|value| value.to_str().ok()) {
            if let Some(ip) = parse_forwarded_ip(value) {
                return ip;
            }
        }
    }
    fallback
}

pub async fn ip_rate_limit_middleware(
    State(sec): State<SecurityState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    let ip = extract_client_ip(req.headers(), addr.ip());
    if ip.is_loopback() {
        return Ok(next.run(req).await);
    }

    let now = Instant::now();
    let allowed = {
        let mut entry = sec.buckets.entry(ip).or_insert_with(|| Bucket {
            tokens: sec.max_tokens,
            last_refill: now,
        });
        let elapsed = now.duration_since(entry.last_refill).as_secs_f64();
        entry.tokens = (entry.tokens + elapsed * sec.refill_per_sec).min(sec.max_tokens);
        entry.last_refill = now;

        if entry.tokens >= 1.0 {
            entry.tokens -= 1.0;
            true
        } else {
            false
        }
    };

    if !allowed {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }

    Ok(next.run(req).await)
}

pub async fn require_admin_token(
    State(sec): State<SecurityState>,
    headers: HeaderMap,
    req: Request<Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    let auth = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let expected = format!("Bearer {}", sec.admin_bearer_token);
    if sec.admin_bearer_token.is_empty() || auth != expected {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn forwarded_headers_take_priority_over_socket_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.7"));
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.20, 10.0.0.2"),
        );
        let fallback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert_eq!(
            extract_client_ip(&headers, fallback),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))
        );
    }

    #[test]
    fn x_forwarded_for_uses_first_entry_and_supports_ports() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static(" 198.51.100.42:8443 , 10.0.0.1"),
        );
        let fallback = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert_eq!(
            extract_client_ip(&headers, fallback),
            IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42))
        );

        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("[2001:db8::1]:443, 10.0.0.1"),
        );
        assert_eq!(
            extract_client_ip(&headers, fallback),
            IpAddr::V6("2001:db8::1".parse::<Ipv6Addr>().unwrap())
        );
    }

    #[test]
    fn invalid_or_missing_headers_fall_back_to_socket_peer() {
        let fallback = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
        assert_eq!(extract_client_ip(&HeaderMap::new(), fallback), fallback);

        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("not-an-ip"));
        headers.insert("x-forwarded-for", HeaderValue::from_static("also-bad"));
        assert_eq!(extract_client_ip(&headers, fallback), fallback);
    }

    #[test]
    fn invalid_cf_header_falls_through_to_x_forwarded_for() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static(""));
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.99, 10.0.0.3"),
        );
        assert_eq!(
            extract_client_ip(&headers, IpAddr::V4(Ipv4Addr::LOCALHOST)),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 99))
        );
    }
}
