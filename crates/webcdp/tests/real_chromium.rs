// ! The test against a REAL browser.
//!
// ! WHY IT IS IGNORED BY DEFAULT
//! -----------------------------
//! The CI has no browser and this test needs one: it is `#[ignore]` and it
// ! runs when the address of a browser is given:
//!
//! ```
// ! MEGADAEMON_CDP_ADDRESS=127.0.0.1:9222 cargo test --offline --test real_chromium -- --ignored
//! ```
//!
// ! The browser is started like this (the sandbox):
//!
//! ```
//! chromium --headless=new --no-sandbox --disable-gpu \
// !   --user-data-dir=/tmp/cdp-profile --remote-debugging-port=9222 about:blank
//! ```
//!
// ! WHAT IT PROVES
//! ---------------
// ! Everything that the fake server cannot prove: the handshake against a
// ! REAL browser, the discovery of the path of the endpoint (the path of a
// ! Chromium over TCP carries the id of the browser), the navigation, the
// ! evaluation, the query, the click, the writing, the key, the picture and
// ! the capture of an attachment from the traffic of the page.
//!
// ! IT NEVER OPENS AN ACCOUNT AND IT NEVER READS A COOKIE: the page is a
// ! local server of the test and the cookie that it sets is only counted.

use megadaemon_webcdp::{base64_decode, Browser, CdpClient};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

// / A PNG of one pixel (the attachment that the page of the test loads).
const PNG_1PX: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

// / The page that the local server answers.
const PAGE: &str = r#"<!doctype html>
<html><head><title>The page of the test</title></head>
<body>
<h1 id="title">The page of the test</h1>
<input id="txt" type="text" />
<button id="go">Press me</button>
<img src="/pic.png" alt="a pixel" />
<script>
  window.clicks = 0;
  document.getElementById('go').addEventListener('click', function () { window.clicks++; });
</script>
</body></html>"#;

// / Starts the local server of the test and answers its address.
fn start_server() -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the port of the test");
    let address = listener.local_addr().expect("the address of the test").to_string();
    let png = base64_decode(PNG_1PX).expect("the png of the test");
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = [0u8; 4096];
            let n = stream.read(&mut head).unwrap_or(0);
            let request = String::from_utf8_lossy(&head[..n]).to_string();
            let path = request
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            if path.starts_with("/pic.png") {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    png.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(&png);
            } else {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    PAGE.len(),
                    PAGE
                );
                let _ = stream.write_all(response.as_bytes());
            }
            let _ = stream.flush();
        }
    });
    (address, handle)
}

# [test]
# [ignore = "it needs a real browser (MEGADAEMON_CDP_ADDRESS)"]
fn the_client_drives_a_real_browser() {
    let address = std::env::var("MEGADAEMON_CDP_ADDRESS")
        .unwrap_or_else(|_| "127.0.0.1:9222".to_string());
    let (site, _server) = start_server();
    let page_url = format!("http://{}/", site);

    // 1. The connection (with the discovery of the path of the endpoint).
    let mut client = CdpClient::connect_tcp(&address).expect("the browser answered");
    client.set_timeout(Duration::from_secs(30));
    let browser = Browser::new(Arc::new(client));

    // 2. The targets of the browser.
    let targets = browser.targets().expect("the targets of the browser");
    assert!(!targets.is_empty(), "the browser has no target");

    // 3. A page of our own (the one that is open may be the owner's).
    let session = browser.new_page("about:blank").expect("the page was created");
    session.enable().expect("the domains were turned on");

    // 4. The navigation.
    session.navigate(&page_url).expect("the page was opened");
    assert!(session
        .wait_for("#go", Duration::from_secs(10))
        .expect("the wait answered"));

    // 5. The title of the page.
    let title = session
        .evaluate("document.title")
        .expect("the title was read")
        .as_str()
        .unwrap_or("")
        .to_string();
    assert_eq!(title, "The page of the test");

    // 6. The elements of the page.
    let items = session.query("#title, #txt, #go").expect("the elements were read");
    assert_eq!(items.len(), 3, "the page has three elements");

    // 7. The click.
    assert!(session.click("#go").expect("the click answered"));
    let clicks = session
        .evaluate("window.clicks")
        .expect("the counter was read")
        .as_i64()
        .unwrap_or(0);
    assert_eq!(clicks, 1, "the click did not reach the page");

    // 8. The writing and the key.
    assert!(session
        .type_text("#txt", "hello from the test")
        .expect("the writing answered"));
    let written = session
        .evaluate("document.getElementById('txt').value")
        .expect("the box was read")
        .as_str()
        .unwrap_or("")
        .to_string();
    assert_eq!(written, "hello from the test");
    session.press_key("Tab").expect("the key was pressed");

    // 9. The picture on the page.
    let shot = session.screenshot().expect("the picture arrived");
    assert!(shot.len() > 1000, "the picture is too small");
    assert_eq!(&shot[1..4], b"PNG");

    // 10. The traffic of the page and the attachment that it loaded.
    let entries = session.network();
    assert!(
        entries.iter().any(|e| e.url.starts_with(&format!("http://{}/pic.png", site))),
        "the picture is not in the traffic"
    );
    let attachments = session.attachments();
    assert!(
        attachments.iter().any(|a| a.name == "pic.png"),
        "the picture is not an attachment: {:?}",
        entries
            .iter()
            .map(|e| (e.url.clone(), e.mime_type.clone(), e.status))
            .collect::<Vec<_>>()
    );
    let png = session
        .response_body(&attachments[0].request_id)
        .expect("the bytes of the picture arrived");
    assert_eq!(&png[1..4], b"PNG");

    // 11. The cookies: the page sets one and its value NEVER comes back.
    let _ = session.evaluate("document.cookie = 'probe=secret_value; path=/'");
    let cookies = session.cookies().expect("the cookies were read");
    let probe = cookies.iter().find(|c| c.name == "probe");
    if let Some(probe) = probe {
        assert!(probe.value_len > 0, "the size of the cookie is zero");
        assert!(
            !probe.value_sha16.is_empty(),
            "the fingerprint of the cookie is empty"
        );
    }
    let dumped = format!("{:?}", cookies);
    assert!(
        !dumped.contains("secret_value"),
        "the value of a cookie reached the answer"
    );
}
