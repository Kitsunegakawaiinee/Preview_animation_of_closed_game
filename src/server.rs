//! Embedded zero-configuration local loopback HTTP server.
//! Serves static files from the working directory on a random port.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

pub fn url_decode(s: &str) -> String {
    let mut result = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                result.push(val);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            result.push(b' ');
            i += 1;
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

pub fn get_content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "atlas" | "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

pub fn handle_http_client(mut stream: TcpStream, root: &Path) {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 || parts[0] != "GET" {
        let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    let uri_path = parts[1];
    let clean_path = uri_path
        .split('?')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("");
    let decoded_path = url_decode(clean_path);

    let relative_path = if decoded_path == "/" || decoded_path.is_empty() {
        "gallery2.html".to_string()
    } else {
        decoded_path.trim_start_matches('/').to_string()
    };

    if relative_path.contains("..") {
        let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    let file_path = root.join(&relative_path);
    if !file_path.exists() || !file_path.is_file() {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        return;
    }

    let content_type = get_content_type(&file_path);
    let mut file = match File::open(&file_path) {
        Ok(f) => f,
        Err(_) => {
            let _ = stream
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n");
            return;
        }
    };

    // Auto-repair truncated JSON files (ensure closing brace/bracket)
    if relative_path.ends_with(".json") {
        let mut content = Vec::new();
        if file.read_to_end(&mut content).is_ok() {
            let s = String::from_utf8_lossy(&content);
            let trimmed = s.trim();
            let final_bytes = if (trimmed.starts_with('{') && !trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && !trimmed.ends_with(']'))
            {
                let mut fixed = trimmed.to_string();
                if trimmed.starts_with('{') {
                    fixed.push_str("\n}\n");
                } else {
                    fixed.push_str("\n]\n");
                }
                fixed.into_bytes()
            } else {
                content
            };

            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
                 Access-Control-Allow-Origin: *\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                content_type,
                final_bytes.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&final_bytes);
            return;
        }
    }

    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        content_type, file_size
    );

    if stream.write_all(header.as_bytes()).is_ok() {
        let mut buffer = [0u8; 64 * 1024];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if stream.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

/// Bind to a random loopback port and serve static files from `root`.
/// Returns the bound port number. Server runs until `running` is set to false.
pub fn start_loopback_server(root: PathBuf, running: Arc<AtomicBool>) -> u16 {
    let listener =
        TcpListener::bind("127.0.0.1:0").expect("Failed to bind loopback server to port 0");
    let port = listener.local_addr().expect("Failed to get local addr").port();
    listener
        .set_nonblocking(true)
        .expect("Cannot set non-blocking");

    let server_root = root.clone();
    let is_running = running.clone();

    thread::spawn(move || {
        while is_running.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let r = server_root.clone();
                    thread::spawn(move || handle_http_client(stream, &r));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    port
}

/// Try to open a URL in a Chromium/Chrome app window (no browser chrome).
/// Falls back to xdg-open or Firefox if not found.
pub fn launch_app_window(url: &str) -> Option<Child> {
    for browser in &["chromium", "google-chrome"] {
        if let Ok(child) = Command::new(browser)
            .arg(format!("--app={}", url))
            .arg("--window-size=1200,800")
            .spawn()
        {
            return Some(child);
        }
    }
    if let Ok(child) = Command::new("xdg-open").arg(url).spawn() {
        return Some(child);
    }
    if let Ok(child) = Command::new("firefox").arg(url).spawn() {
        return Some(child);
    }
    None
}
