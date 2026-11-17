//! Preview proxy: the user's running project, seen through Zorganic.
//!
//! Listens on its own loopback port and forwards everything to the project's
//! dev server. HTML responses get one extra `<script>` (the inspector) and
//! lose the headers that forbid framing, so the Studio can embed the page,
//! point at any element and capture it. WebSocket upgrades (hot reload) are
//! piped through untouched. A separate origin from the main UI on purpose:
//! the project page can never call Zorganic's API; the inspector talks to
//! the Studio only through `postMessage`, checked on both sides.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

pub const INSPECTOR_JS: &str = include_str!("../web/inspector.js");
pub const INSPECTOR_CSS: &str = include_str!("../web/inspector.css");
const MAX_HEAD: usize = 64 * 1024;
const MAX_HTML: usize = 32 << 20;

/// Start the proxy thread; returns the bound port.
pub fn spawn(port: u16, upstream: Arc<AtomicU16>, main_port: u16) -> Result<u16, String> {
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("preview proxy bind :{port}: {e}"))?;
    let bound = l.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::Builder::new()
        .name("zorganic-preview".into())
        .spawn(move || {
            for c in l.incoming().flatten() {
                let up = upstream.load(Ordering::Relaxed);
                std::thread::spawn(move || {
                    let _ = handle(c, up, bound, main_port);
                });
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(bound)
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.split("\r\n").skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
}

fn simple(mut c: TcpStream, status: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    write!(c, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n", body.len())?;
    c.write_all(body)
}

/// Request head for the upstream: Host rewritten, no compression (so HTML
/// can be edited), and `Connection: close` unless it is an upgrade.
pub fn rewrite_request(head: &str, upstream: u16) -> String {
    let upgrade = header(head, "upgrade").is_some();
    let mut out = String::new();
    for (i, l) in head.split("\r\n").enumerate() {
        if i == 0 {
            out.push_str(l);
            out.push_str("\r\n");
            continue;
        }
        let name = l.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        match name.as_str() {
            "host" => out.push_str(&format!("Host: 127.0.0.1:{upstream}\r\n")),
            "accept-encoding" => out.push_str("Accept-Encoding: identity\r\n"),
            "connection" if !upgrade => {}
            "keep-alive" | "origin" | "referer" if !upgrade => {}
            _ if l.is_empty() => {}
            _ => {
                out.push_str(l);
                out.push_str("\r\n");
            }
        }
    }
    if !upgrade {
        out.push_str("Connection: close\r\n");
    }
    out.push_str("\r\n");
    out
}

/// Response head toward the browser: framing allowed for the Studio.
pub fn rewrite_response(head: &str, new_len: Option<usize>) -> String {
    let mut out = String::new();
    for (i, l) in head.split("\r\n").enumerate() {
        if l.is_empty() {
            continue;
        }
        if i == 0 {
            out.push_str(l);
            out.push_str("\r\n");
            continue;
        }
        let (name, value) = l.split_once(':').map_or((l.to_ascii_lowercase(), ""), |(k, v)| (k.trim().to_ascii_lowercase(), v.trim()));
        match name.as_str() {
            "x-frame-options" | "connection" | "keep-alive" => {}
            "content-length" | "transfer-encoding" | "content-encoding" if new_len.is_some() => {}
            "content-security-policy" => {
                let kept: Vec<&str> = value.split(';').map(str::trim).filter(|d| !d.is_empty() && !d.starts_with("frame-ancestors")).collect();
                if !kept.is_empty() {
                    out.push_str(&format!("Content-Security-Policy: {}\r\n", kept.join("; ")));
                }
            }
            _ => {
                out.push_str(l);
                out.push_str("\r\n");
            }
        }
    }
    if let Some(n) = new_len {
        out.push_str(&format!("Content-Length: {n}\r\nCache-Control: no-store\r\n"));
    }
    out.push_str("Connection: close\r\n\r\n");
    out
}

/// Insert the inspector before `</head>` (else after `<body…>`, else first).
pub fn inject(html: &str, main_port: u16) -> String {
    let tag = format!("<link rel=\"stylesheet\" href=\"/__zorganic/inspector.css\"><script src=\"/__zorganic/inspector.js\" data-zorganic-parent=\"http://127.0.0.1:{main_port}\"></script>");
    let lower = html.to_ascii_lowercase();
    if let Some(i) = lower.find("</head>") {
        return format!("{}{tag}{}", &html[..i], &html[i..]);
    }
    if let Some(i) = lower.find("<body") {
        if let Some(j) = lower[i..].find('>') {
            let at = i + j + 1;
            return format!("{}{tag}{}", &html[..at], &html[at..]);
        }
    }
    format!("{tag}{html}")
}

/// Decode a chunked body; `None` if malformed or incomplete.
pub fn dechunk(mut b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = find(b, b"\r\n")?;
        let size_s = std::str::from_utf8(&b[..eol]).ok()?.split(';').next()?.trim();
        let size = usize::from_str_radix(size_s, 16).ok()?;
        b = &b[eol + 2..];
        if size == 0 {
            return Some(out);
        }
        if b.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&b[..size]);
        b = &b[size + 2..];
    }
}

fn pipe(mut a: TcpStream, mut b: TcpStream) {
    let _ = std::io::copy(&mut a, &mut b);
    let _ = b.shutdown(Shutdown::Write);
}

fn handle(mut c: TcpStream, upstream: u16, own: u16, main_port: u16) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return simple(c, "431 Request Header Fields Too Large", "text/plain", b"headers too large");
        }
        let n = c.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let rest = buf[head_end + 4..].to_vec();
    if !crate::http::host_allowed(header(&head, "host"), own) {
        return simple(c, "403 Forbidden", "text/plain", b"host not allowed");
    }
    let path = head.split(' ').nth(1).unwrap_or("/");
    match path.split('?').next().unwrap_or("") {
        "/__zorganic/inspector.js" => return simple(c, "200 OK", "text/javascript; charset=utf-8", INSPECTOR_JS.as_bytes()),
        "/__zorganic/inspector.css" => return simple(c, "200 OK", "text/css; charset=utf-8", INSPECTOR_CSS.as_bytes()),
        _ => {}
    }
    if upstream == 0 {
        let body = b"<!doctype html><meta charset=utf-8><title>No preview</title><body style=\"font:14px -apple-system;color:#94a3b8;background:#0b0f19;display:grid;place-items:center;height:90vh\">No project preview selected. Start or attach a dev server in Studio.";
        return simple(c, "503 Service Unavailable", "text/html; charset=utf-8", body);
    }
    let mut up = match TcpStream::connect_timeout(&([127, 0, 0, 1], upstream).into(), Duration::from_secs(3)) {
        Ok(s) => s,
        Err(e) => return simple(c, "502 Bad Gateway", "text/plain; charset=utf-8", format!("preview :{upstream} unreachable: {e}").as_bytes()),
    };
    let upgrade = header(&head, "upgrade").is_some();
    up.write_all(rewrite_request(&head, upstream).as_bytes())?;
    up.write_all(&rest)?;
    if upgrade {
        c.set_read_timeout(None)?;
        let (c2, u2) = (c.try_clone()?, up.try_clone()?);
        std::thread::spawn(move || pipe(c2, u2));
        pipe(up, c);
        return Ok(());
    }
    // Remaining request body (POST) streams up in the background.
    if let (Some(len), Ok(c2), Ok(u2)) = (header(&head, "content-length").and_then(|v| v.parse::<usize>().ok()), c.try_clone(), up.try_clone()) {
        if len > rest.len() {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut c2.take((len - rest.len()) as u64), &mut { u2 });
            });
        }
    }
    up.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut rbuf = Vec::with_capacity(16 * 1024);
    let rhead_end = loop {
        if let Some(i) = find(&rbuf, b"\r\n\r\n") {
            break i;
        }
        if rbuf.len() > MAX_HEAD {
            return simple(c, "502 Bad Gateway", "text/plain", b"upstream headers too large");
        }
        let n = up.read(&mut chunk)?;
        if n == 0 {
            return simple(c, "502 Bad Gateway", "text/plain", b"upstream closed");
        }
        rbuf.extend_from_slice(&chunk[..n]);
    };
    let rhead = String::from_utf8_lossy(&rbuf[..rhead_end]).into_owned();
    let mut body = rbuf[rhead_end + 4..].to_vec();
    let is_html = header(&rhead, "content-type").is_some_and(|t| t.to_ascii_lowercase().contains("text/html"));
    let encoded = header(&rhead, "content-encoding").is_some_and(|e| !e.eq_ignore_ascii_case("identity"));
    if is_html && !encoded {
        let _ = up.take(MAX_HTML as u64).read_to_end(&mut body);
        if header(&rhead, "transfer-encoding").is_some_and(|t| t.to_ascii_lowercase().contains("chunked")) {
            body = dechunk(&body).unwrap_or(body);
        }
        let html = inject(&String::from_utf8_lossy(&body), main_port);
        c.write_all(rewrite_response(&rhead, Some(html.len())).as_bytes())?;
        c.write_all(html.as_bytes())?;
        return Ok(());
    }
    c.write_all(rewrite_response(&rhead, None).as_bytes())?;
    c.write_all(&body)?;
    let _ = std::io::copy(&mut up, &mut c);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_head_is_rewritten() {
        let h = "GET /a HTTP/1.1\r\nHost: 127.0.0.1:7172\r\nAccept-Encoding: gzip, br\r\nConnection: keep-alive\r\nOrigin: http://127.0.0.1:7171\r\nX-A: 1";
        let r = rewrite_request(h, 8788);
        assert!(r.starts_with("GET /a HTTP/1.1\r\nHost: 127.0.0.1:8788\r\n"));
        assert!(r.contains("Accept-Encoding: identity\r\n") && r.contains("X-A: 1\r\n") && r.ends_with("Connection: close\r\n\r\n"));
        assert!(!r.contains("keep-alive") && !r.contains("Origin"));
        let ws = rewrite_request("GET /hmr HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket", 5173);
        assert!(ws.contains("Connection: Upgrade") && !ws.contains("Connection: close"));
    }

    #[test]
    fn response_head_allows_framing() {
        let h = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 10\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; frame-ancestors 'none'\r\nConnection: keep-alive";
        let r = rewrite_response(h, Some(99));
        assert!(!r.contains("X-Frame-Options") && !r.contains("frame-ancestors") && !r.contains("Content-Length: 10"));
        assert!(r.contains("Content-Security-Policy: default-src 'self'\r\n") && r.contains("Content-Length: 99\r\n") && r.ends_with("Connection: close\r\n\r\n"));
    }

    #[test]
    fn inject_places_script() {
        let a = inject("<html><HEAD><title>x</title></HEAD><body>hi</body></html>", 7171);
        assert!(a.contains("data-zorganic-parent=\"http://127.0.0.1:7171\"></script></HEAD>"));
        let b = inject("<body class=a>hi", 1);
        assert!(b.starts_with("<body class=a><link"));
        assert!(inject("plain", 1).ends_with("plain"));
    }

    #[test]
    fn dechunks() {
        assert_eq!(dechunk(b"5\r\nhello\r\n6;x=y\r\n world\r\n0\r\n\r\n").unwrap(), b"hello world");
        assert!(dechunk(b"5\r\nhel").is_none());
        assert!(dechunk(b"zz\r\n").is_none());
    }

    #[test]
    fn proxies_and_injects_end_to_end() {
        let up = TcpListener::bind("127.0.0.1:0").unwrap();
        let up_port = up.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in up.incoming().flatten().take(2) {
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap();
                let req = String::from_utf8_lossy(&b[..n]).into_owned();
                let (ct, body) = if req.starts_with("GET /app.js") { ("text/javascript", "1+1") } else { ("text/html", "<html><head></head><body>game</body></html>") };
                assert!(req.contains(&format!("Host: 127.0.0.1:{up_port}")));
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nX-Frame-Options: DENY\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            }
        });
        let target = Arc::new(AtomicU16::new(up_port));
        let port = spawn(0, target, 7171).unwrap();
        let get = |path: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let html = get("/");
        assert!(html.contains("<script src=\"/__zorganic/inspector.js\"") && html.contains("game") && !html.contains("X-Frame-Options"), "{html}");
        let js = get("/app.js");
        assert!(js.ends_with("1+1") && !js.contains("inspector"));
        let insp = get("/__zorganic/inspector.js");
        assert!(insp.contains("zorganic:"));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET / HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 403"));
    }
}
