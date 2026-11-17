//! Minimal HTTP/1.1 primitives for the local browser harness (`--serve`).
//!
//! Pure and portable: request parsing, query/percent decoding, the Host
//! allow-list (DNS-rebinding guard), and response serialisation. No sockets
//! here — `serve.rs` owns those — so every rule is unit-tested in isolation.

use std::fmt::Write as _;

/// Requests larger than this are refused (headers + body).
pub const MAX_REQUEST: usize = 40 << 20; // annotated screenshots travel as data URLs

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parse {
    /// Need more bytes.
    Incomplete,
    /// Complete request and the number of bytes it consumed.
    Done(Request, usize),
    Bad(&'static str),
}

/// Parse one request from `buf`. Only `Content-Length` bodies are accepted
/// (no chunked uploads); anything malformed is `Bad`, never a panic.
pub fn parse_request(buf: &[u8]) -> Parse {
    let Some(head_end) = find(buf, b"\r\n\r\n") else {
        return if buf.len() > MAX_REQUEST { Parse::Bad("headers too large") } else { Parse::Incomplete };
    };
    let Ok(head) = std::str::from_utf8(&buf[..head_end]) else { return Parse::Bad("non-utf8 headers") };
    let mut lines = head.split("\r\n");
    let start = lines.next().unwrap_or("");
    let mut parts = start.split(' ');
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next()) else {
        return Parse::Bad("bad request line");
    };
    if parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return Parse::Bad("bad request line");
    }
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Parse::Bad("bad method");
    }
    if !target.starts_with('/') {
        return Parse::Bad("bad target");
    }
    let mut headers = Vec::new();
    for line in lines {
        let Some((k, v)) = line.split_once(':') else { return Parse::Bad("bad header") };
        if k.is_empty() || k.bytes().any(|b| b == b' ' || b == b'\t') {
            return Parse::Bad("bad header name");
        }
        headers.push((k.to_string(), v.trim().to_string()));
    }
    let mut len = 0usize;
    for (k, v) in &headers {
        if k.eq_ignore_ascii_case("transfer-encoding") {
            return Parse::Bad("chunked bodies not supported");
        }
        if k.eq_ignore_ascii_case("content-length") {
            let Ok(n) = v.parse::<usize>() else { return Parse::Bad("bad content-length") };
            len = n;
        }
    }
    let body_start = head_end + 4;
    if body_start + len > MAX_REQUEST {
        return Parse::Bad("body too large");
    }
    if buf.len() < body_start + len {
        return Parse::Incomplete;
    }
    let (raw_path, raw_query) = target.split_once('?').unwrap_or((target, ""));
    let Some(path) = percent_decode(raw_path) else { return Parse::Bad("bad path encoding") };
    if path.split('/').any(|seg| seg == "..") {
        return Parse::Bad("path traversal");
    }
    let req = Request {
        method: method.to_string(),
        path,
        query: parse_query(raw_query),
        headers,
        body: buf[body_start..body_start + len].to_vec(),
    };
    Parse::Done(req, body_start + len)
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// `a=1&b=x%20y` → pairs. Pairs that fail to decode are dropped.
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|s| !s.is_empty())
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            Some((percent_decode(&k.replace('+', " "))?, percent_decode(&v.replace('+', " "))?))
        })
        .collect()
}

/// Strict percent-decoding; `None` on a truncated escape or invalid UTF-8.
pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b.get(i + 1..i + 3)?;
            let h = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// DNS-rebinding guard: the browser must be talking to a loopback name on
/// exactly our port. Anything else (a rebound attacker domain) is refused.
pub fn host_allowed(host: Option<&str>, port: u16) -> bool {
    let Some(h) = host else { return false };
    let p = port.to_string();
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|name| {
        h.strip_prefix(name).and_then(|rest| rest.strip_prefix(':')) == Some(p.as_str())
    })
}

/// Constant-time comparison for the per-run session token.
pub fn token_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
    /// Overrides [`CSP`] (the app adds its preview origin to `frame-src`).
    pub csp: Option<String>,
}

impl Response {
    pub fn json(body: String) -> Response {
        Response { status: 200, content_type: "application/json; charset=utf-8", body: body.into_bytes(), headers: Vec::new(), csp: None }
    }

    pub fn bytes(content_type: &'static str, body: Vec<u8>) -> Response {
        Response { status: 200, content_type, body, headers: Vec::new(), csp: None }
    }

    pub fn error(status: u16, msg: &str) -> Response {
        let mut s = String::from("{\"error\": ");
        let _ = write!(s, "{:?}", msg); // Debug-escaped ASCII is valid JSON for our messages
        s.push('}');
        Response { status, content_type: "application/json; charset=utf-8", body: s.into_bytes(), headers: Vec::new(), csp: None }
    }

    pub fn asset(content_type: &'static str, body: &str) -> Response {
        Response { status: 200, content_type, body: body.as_bytes().to_vec(), headers: Vec::new(), csp: None }
    }

    /// Serialise with the security headers every response carries.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut head = String::new();
        let _ = write!(
            head,
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
             Content-Security-Policy: {}\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len(),
            self.csp.as_deref().unwrap_or(CSP)
        );
        for (k, v) in &self.headers {
            let _ = write!(head, "{k}: {}\r\n", v.replace(['\r', '\n'], " "));
        }
        head.push_str("\r\n");
        let mut out = head.into_bytes();
        out.extend_from_slice(&self.body);
        out
    }
}

/// No inline script, no remote origins, no framing.
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
                       base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn reason(s: u16) -> &'static str {
    match s {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        501 => "Not Implemented",
        _ => "Error",
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xFF) as u8);
        }
    }
    Some(out)
}

/// `data:image/png;base64,....` → bytes (PNG only).
pub fn png_data_url(s: &str) -> Option<Vec<u8>> {
    let b = base64_decode(s.strip_prefix("data:image/png;base64,")?)?;
    b.starts_with(b"\x89PNG").then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for s in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            assert_eq!(base64_decode(&base64_encode(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert!(base64_decode("a$b").is_none());
        assert!(png_data_url("data:image/png;base64,aGk=").is_none(), "not a PNG");
        assert!(png_data_url(&format!("data:image/png;base64,{}", base64_encode(b"\x89PNG\r\n"))).is_some());
    }

    #[test]
    fn parses_get_with_query() {
        let raw = b"GET /api/node?id=12&q=a%20b+c HTTP/1.1\r\nHost: 127.0.0.1:7171\r\n\r\n";
        let Parse::Done(r, n) = parse_request(raw) else { panic!() };
        assert_eq!(n, raw.len());
        assert_eq!(r.path, "/api/node");
        assert_eq!(r.param("id"), Some("12"));
        assert_eq!(r.param("q"), Some("a b c"));
        assert_eq!(r.header("host"), Some("127.0.0.1:7171"));
    }

    #[test]
    fn waits_for_body_then_parses() {
        let raw = b"POST /api/mesh HTTP/1.1\r\nContent-Length: 4\r\n\r\nab";
        assert_eq!(parse_request(raw), Parse::Incomplete);
        let raw = b"POST /api/mesh HTTP/1.1\r\nContent-Length: 4\r\n\r\nabcd";
        let Parse::Done(r, _) = parse_request(raw) else { panic!() };
        assert_eq!(r.body, b"abcd");
    }

    #[test]
    fn rejects_malformed_and_hostile() {
        assert!(matches!(parse_request(b"GET /../etc/passwd HTTP/1.1\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"GET /%2e%2e/x HTTP/1.1\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"get / HTTP/1.1\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"GET http://x/ HTTP/1.1\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"POST / HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"GET /%zz HTTP/1.1\r\n\r\n"), Parse::Bad(_)));
        assert!(matches!(parse_request(b"GET / HTTP/1.1\r\nno colon\r\n\r\n"), Parse::Bad(_)));
        assert_eq!(parse_request(b"GET / HTTP/1.1\r\nHost: x"), Parse::Incomplete);
    }

    #[test]
    fn host_guard_blocks_rebinding() {
        assert!(host_allowed(Some("127.0.0.1:7171"), 7171));
        assert!(host_allowed(Some("localhost:7171"), 7171));
        assert!(host_allowed(Some("[::1]:7171"), 7171));
        assert!(!host_allowed(Some("evil.example:7171"), 7171));
        assert!(!host_allowed(Some("127.0.0.1.evil.example:7171"), 7171));
        assert!(!host_allowed(Some("localhost:7172"), 7171));
        assert!(!host_allowed(Some("localhost"), 7171));
        assert!(!host_allowed(None, 7171));
    }

    #[test]
    fn token_compare() {
        assert!(token_eq("abc", "abc"));
        assert!(!token_eq("abc", "abd"));
        assert!(!token_eq("abc", "ab"));
    }

    #[test]
    fn responses_carry_security_headers() {
        let s = String::from_utf8(Response::error(403, "nope \"x\"").to_bytes()).unwrap();
        assert!(s.starts_with("HTTP/1.1 403 Forbidden\r\n"));
        assert!(s.contains("Content-Security-Policy: default-src 'none'"));
        assert!(s.contains("X-Frame-Options: DENY"));
        assert!(s.ends_with("{\"error\": \"nope \\\"x\\\"\"}"));
    }
}
