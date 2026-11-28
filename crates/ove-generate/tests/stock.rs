//! Stock media from Pexels against a local stand-in: search results map to items (best MP4 up to 1080p, credits),
//! the key goes only in the `Authorization` header of API calls, files download once and only from Pexels.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failure here is a failed test; clippy.toml only covers #[test] functions, not helpers"
)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use ove_generate::Provider;
use ove_generate::providers::check_key;
use ove_generate::providers::pexels::{self, StockKind};
use serde_json::json;

type Seen = Arc<Mutex<Vec<(String, String, BTreeMap<String, String>, String)>>>;

/// A tiny HTTP server: `route(method, path, body) -> (status, content type, body)`.
fn serve(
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

const KEY: &str = "pexels-test-key-0123456789abcdef";

#[test]
fn search_download_and_key_check() {
    let (base, seen) = serve(|_, path, _, _| {
        let me = std::env::var("OVE_PEXELS_URL").unwrap();
        match path {
            "/v1/search" => (200, "application/json", json!({
                "total_results": 2, "page": 1, "next_page": "https://api.pexels.com/v1/search?page=2",
                "photos": [{"id": 11, "width": 4000, "height": 3000, "url": "https://www.pexels.com/photo/11/",
                    "photographer": "Ana", "photographer_url": "https://www.pexels.com/@ana", "alt": "A red kite",
                    "src": {"original": format!("{me}/files/11-original.jpg"), "large2x": format!("{me}/files/11.jpg"),
                        "medium": format!("{me}/files/11-medium.jpg")}},
                    {"id": 12, "src": {}}]
            }).to_string().into_bytes()),
            "/videos/search" => (200, "application/json", json!({
                "total_results": 1, "page": 1,
                "videos": [{"id": 21, "duration": 7, "url": "https://www.pexels.com/video/21/", "image": format!("{me}/files/21.jpg"),
                    "user": {"name": "Ben", "url": "https://www.pexels.com/@ben"},
                    "video_files": [
                        {"file_type": "video/mp4", "width": 3840, "height": 2160, "link": format!("{me}/files/21-4k.mp4")},
                        {"file_type": "video/mp4", "width": 1920, "height": 1080, "link": format!("{me}/files/21-hd.mp4")},
                        {"file_type": "video/mp4", "width": 1280, "height": 720, "link": format!("{me}/files/21-720.mp4")},
                        {"file_type": "video/webm", "width": 1920, "height": 1080, "link": format!("{me}/files/21.webm")}]}]
            }).to_string().into_bytes()),
            "/v1/curated" => (200, "application/json", b"{\"photos\":[]}".to_vec()),
            p if p.starts_with("/files/") => (200, "application/octet-stream", format!("bytes of {p}").into_bytes()),
            _ => (404, "text/plain", b"no".to_vec()),
        }
    });
    // SAFETY: this test binary has one test, so no other thread reads the environment while it is set.
    unsafe { std::env::set_var("OVE_PEXELS_URL", &base) };

    let photos = pexels::search(KEY, StockKind::Photo, " kite ", Some("landscape"), 1).unwrap();
    assert_eq!(photos.total, 2);
    assert!(photos.more);
    assert_eq!(photos.items.len(), 1, "a result without files is skipped");
    let p = &photos.items[0];
    assert_eq!(p.id, "pexels-photo-11");
    assert_eq!((p.author.as_str(), p.alt.as_str()), ("Ana", "A red kite"));
    assert!(p.download.ends_with("/files/11.jpg"), "the large photo, not the original");

    let videos = pexels::search(KEY, StockKind::Video, "kite", None, 1).unwrap();
    let v = &videos.items[0];
    assert!(!videos.more);
    assert!(v.download.ends_with("/files/21-hd.mp4"), "the best MP4 up to 1080p: {}", v.download);
    assert_eq!((v.width, v.height, v.duration), (1920, 1080, Some(7.0)));
    assert_eq!(v.author, "Ben");

    {
        let s = seen.lock().unwrap();
        let (_, target, headers, _) = &s[0];
        assert!(
            target.contains("query=kite") && target.contains("orientation=landscape") && target.contains("per_page=24"),
            "{target}"
        );
        assert_eq!(headers.get("authorization").map(String::as_str), Some(KEY));
    }

    let d = tempfile::tempdir().unwrap();
    let path = pexels::download(v, d.path()).unwrap();
    assert_eq!(path.file_name().unwrap(), "pexels-video-21.mp4");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "bytes of /files/21-hd.mp4");
    let calls = seen.lock().unwrap().len();
    pexels::download(v, d.path()).unwrap();
    assert_eq!(seen.lock().unwrap().len(), calls, "a file already there is not fetched again");
    {
        let s = seen.lock().unwrap();
        let (_, _, headers, _) = s.last().unwrap();
        assert!(!headers.contains_key("authorization"), "the key never goes to the file server");
    }

    // Only Pexels' own servers.
    let mut other = v.clone();
    other.download = "https://example.com/x.mp4".into();
    assert_eq!(pexels::download(&other, d.path()).unwrap_err().code, "argument.invalid");
    assert!(pexels::is_pexels_file("https://videos.pexels.com/video-files/1/a.mp4"));
    assert!(pexels::is_pexels_file("https://images.pexels.com/photos/1/a.jpeg"));
    assert!(!pexels::is_pexels_file("https://pexels.com.evil.example/a.jpg"));
    assert!(!pexels::is_pexels_file("http://images.pexels.com/a.jpg"));

    assert!(check_key(Provider::Pexels, KEY).unwrap());
    assert_eq!(pexels::search(KEY, StockKind::Photo, "  ", None, 1).unwrap_err().code, "argument.invalid");
}
