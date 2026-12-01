//! A tiny local HTTP server standing in for provider APIs (shared by the stock and voice-clone tests).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    dead_code,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

pub type Seen = Arc<Mutex<Vec<(String, String, BTreeMap<String, String>, String)>>>;

/// A tiny HTTP server: `route(method, path, body) -> (status, content type, body)`.
pub fn serve(
    route: impl Fn(&str, &str, &str, &Seen) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static,
) -> (String, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let s2 = seen.clone();
    let route = Arc::new(route);
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (route, seen) = (route.clone(), s2.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut parts = line.split_whitespace();
                let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
                let mut headers = BTreeMap::new();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
                let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let body = String::from_utf8_lossy(&body).to_string();
                seen.lock().unwrap().push((method.clone(), target.clone(), headers, body.clone()));
                let path = target.split('?').next().unwrap_or("").to_string();
                let (code, ctype, out) = route(&method, &path, &body, &seen);
                let mut w = c;
                let _ = write!(
                    w,
                    "HTTP/1.1 {code} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    out.len()
                );
                let _ = w.write_all(&out);
            });
        }
    });
    (base, seen)
}
