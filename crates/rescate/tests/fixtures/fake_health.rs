// ! A FAKE daemon for the test of the smoke test.
//!
// ! It is NOT part of the crate: it is a fixture that the integration test
// ! compiles with ~rustc~ (it has no dependencies at all, only the standard
// ! library) and that answers ~/health~ with the SHA-256 that the test asks
// ! for.
//!
// ! The SHA-256 is read from the file ~fake_health.sha256~, next to the
// ! executable: that way the test does not have to touch the environment of
// ! the process (the tests run in parallel).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let _command = args.next();
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(0);

    let sha = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("fake_health.sha256")))
        .and_then(|path: PathBuf| std::fs::read_to_string(path).ok())
        .map(|text| text.trim().to_string())
        .unwrap_or_default();

    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("fake_health: could not bind the port {port}: {e}");
            std::process::exit(1);
        }
    };

    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { break };
        let mut buffer = [0u8; 1024];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        if request.starts_with("GET /health") {
            let body = format!(
                "{{\"status\":\"ok\",\"version\":\"fake\",\"build\":{{\"sha256\":\"{sha}\"}}}}"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        } else {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    }
}
