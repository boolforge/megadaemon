// ! The tests of the HTTP and SSE core, against a LOCAL server.
//!
// ! MEASURED (2026-12-04): the sandbox has no network and no device, and the
// ! daemon may not talk to a real service from here.  The tests therefore
//! speak to a \`TcpListener\` of the loopback: no name is resolved, no port
// ! leaves the machine and nothing is sent to any service.
//!
// ! WHAT IS PROVEN HERE
//! -------------------
// ! * a POST arrives with its body and its headers;
// ! * a stream of events arrives in pieces and is read event by event;
// ! * the deadline of a request is respected;
// ! * the cap of the bytes that may be read is respected;
// ! * no cookie and no token ever reach an error or a log.

use megadaemon_webhttp::{
    describe_headers, describe_request, parse_range, post, post_sse, sha16, HttpError, Limits,
    Rango, Request, SseEvent, TcpTransport,
};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Duration;

// / A server that answers ONE request and returns its URL.
///
// / The handler receives the socket and the channel where it can send back
// / what it read (so the test can assert on what the server really got).
fn servidor<F>(handler: F) -> (String, Receiver<String>)
where
    F: FnOnce(&mut TcpStream, Sender<String>) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("the local server must bind");
    let addr = listener
        .local_addr()
        .expect("the local server must have an address");
    let (tx, rx) = channel();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            handler(&mut stream, tx);
        }
    });
    (format!("http://{}", addr), rx)
}

// / What a request looked like when it arrived.
fn leer_peticion(stream: &mut TcpStream) -> (String, String) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let n = stream.read(&mut chunk).expect("the request must arrive");
        if n == 0 {
            break buf.len();
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut rest = buf[head_end + 4..].to_vec();
    let wanted = head
        .lines()
        .find_map(|l| {
            let lower = l.to_ascii_lowercase();
            if lower.starts_with("content-length:") {
                lower.split(':').nth(1)?.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    while rest.len() < wanted {
        let n = stream.read(&mut chunk).expect("the body must arrive");
        if n == 0 {
            break;
        }
        rest.extend_from_slice(&chunk[..n]);
    }
    (head, String::from_utf8_lossy(&rest).into_owned())
}

// / A POST arrives with its body and its headers, and the answer comes back.
# [test]
fn un_post_devuelve_el_cuerpo_y_el_estado() {
    let (url, rx) = servidor(|stream, tx| {
        let (head, body) = leer_peticion(stream);
        let _ = tx.send(head);
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(answer.as_bytes());
        let _ = stream.flush();
    });
    let req = Request::post(&url)
        .header("Cookie", "sessionKey=valor-de-prueba")
        .header("User-Agent", "MegaDaemon/test")
        .json("{\"prompt\":\"hola\"}");
    let r =
        post(&TcpTransport, &req, &Limits::new(5_000, 64 * 1024)).expect("the post must answer");
    assert_eq!(r.status, 200);
    assert_eq!(r.text(), "{\"prompt\":\"hola\"}");
    assert_eq!(r.header("Content-Type"), Some("application/json"));
    let head = rx.recv().expect("the server must have read the request");
    assert!(
        head.starts_with("POST /"),
        "the head must be a POST: {}",
        head
    );
    assert!(
        head.to_ascii_lowercase()
            .contains("cookie: sessionkey=valor-de-prueba"),
        "the cookie must arrive: {}",
        head
    );
}

// / A stream of events arrives in pieces and is read event by event.
# [test]
fn el_stream_sse_llega_en_trozos_y_se_lee_evento_a_evento() {
    let (url, _rx) = servidor(|stream, _tx| {
        let _ = leer_peticion(stream);
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n",
        );
        let trozos = [
            "event: message_start\ndata: {\"type\":\"message_start\"}\n\n",
            "event: content_block_delta\ndata: {\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ];
        for trozo in trozos {
            let _ = stream.write_all(trozo.as_bytes());
            let _ = stream.flush();
            thread::sleep(Duration::from_millis(25));
        }
    });
    let req = Request::post(&url)
        .header("Accept", "text/event-stream")
        .json("{}");
    let (head, mut reader) = post_sse(&TcpTransport, &req, &Limits::new(5_000, 64 * 1024))
        .expect("the stream must open");
    assert_eq!(head.status, 200);
    let eventos: Vec<SseEvent> = reader.by_ref().collect();
    assert_eq!(eventos.len(), 3, "three events must arrive: {:?}", eventos);
    assert_eq!(eventos[0].event.as_deref(), Some("message_start"));
    assert!(eventos[1].data.contains("text_delta"));
    assert_eq!(eventos[2].event.as_deref(), Some("message_stop"));
    assert!(reader.error().is_none(), "the stream must not fail");
}

// / The deadline of a request is respected.
# [test]
fn el_tiempo_se_agota() {
    let (url, _rx) = servidor(|stream, _tx| {
        let _ = leer_peticion(stream);
        thread::sleep(Duration::from_millis(1_500));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    });
    let req = Request::post(&url).json("{}");
    let err = post(&TcpTransport, &req, &Limits::new(300, 64 * 1024))
        .expect_err("the answer must run out of time");
    assert!(
        matches!(err, HttpError::Timeout),
        "the failure must be a timeout: {:?}",
        err
    );
}

// / The cap of the bytes that may be read is respected.
# [test]
fn el_tope_de_bytes_se_respeta() {
    let (url, _rx) = servidor(|stream, _tx| {
        let _ = leer_peticion(stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\n");
        let bloque = vec![b'x'; 4096];
        for _ in 0..64 {
            let _ = stream.write_all(&bloque);
        }
        let _ = stream.flush();
    });
    let req = Request::post(&url).json("{}");
    let err = post(&TcpTransport, &req, &Limits::new(5_000, 1024))
        .expect_err("the cap must stop the answer");
    match err {
        HttpError::TooLarge { limit } => assert_eq!(limit, 1024),
        other => panic!("the failure must be the cap: {:?}", other),
    }
}

// / A stream that goes over the cap stops and says why.
# [test]
fn el_tope_de_bytes_tambien_corta_un_stream() {
    let (url, _rx) = servidor(|stream, _tx| {
        let _ = leer_peticion(stream);
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
        let bloque = vec![b'x'; 4096];
        for _ in 0..64 {
            let _ = stream.write_all(&bloque);
        }
        let _ = stream.flush();
    });
    let req = Request::post(&url).json("{}");
    let (_head, mut reader) =
        post_sse(&TcpTransport, &req, &Limits::new(5_000, 2048)).expect("the stream must open");
    let eventos: Vec<SseEvent> = reader.by_ref().collect();
    assert!(eventos.is_empty(), "the stream must not give events");
    assert!(
        matches!(reader.error(), Some(HttpError::TooLarge { .. })),
        "the reader must say that the cap was exceeded: {:?}",
        reader.error()
    );
}

// / No cookie and no token ever reach an error or a log.
# [test]
fn ninguna_credencial_aparece_en_los_errores_ni_en_los_logs() {
    const COOKIE: &str = "sessionKey=VALOR-SECRETO-DE-LA-COOKIE";
    const TOKEN: &str = "VALOR-SECRETO-DEL-TOKEN";
    let req = Request::post("http://claude.ai/api/organizations/x/chat_conversations/y/completion")
        .header("Cookie", COOKIE)
        .header("Authorization", &format!("Bearer {}", TOKEN))
        .header("User-Agent", "MegaDaemon/test")
        .json("{\"prompt\":\"hola\"}");

    // The description of a request: the names of the headers and, for the
    // secrets, only their fingerprint.
    let descrito = describe_request(&req);
    assert!(!descrito.contains("VALOR-SECRETO-DE-LA-COOKIE"));
    assert!(!descrito.contains("VALOR-SECRETO-DEL-TOKEN"));
    assert!(descrito.contains("Cookie"), "the name must be there");
    assert!(descrito.contains("Authorization"), "the name must be there");
    let cabeceras = describe_headers(&req.headers);
    let cookie = cabeceras
        .iter()
        .find(|(n, _)| n == "Cookie")
        .expect("the cookie header must be described");
    assert!(
        cookie.1.starts_with("[redacted sha16:") && !cookie.1.contains("VALOR-SECRETO"),
        "the cookie must be redacted: {:?}",
        cookie
    );

    // The failure of a connection that does not exist.
    let libre = TcpListener::bind("127.0.0.1:0").expect("the port must bind");
    let puerto = libre
        .local_addr()
        .expect("the port must have a number")
        .port();
    drop(libre);
    let err = post(
        &TcpTransport,
        &Request::post(&format!("http://127.0.0.1:{}", puerto))
            .header("Cookie", COOKIE)
            .header("Authorization", &format!("Bearer {}", TOKEN)),
        &Limits::new(500, 1024),
    )
    .expect_err("there is no server there");
    let msg = err.to_string();
    assert!(!msg.contains("VALOR-SECRETO-DE-LA-COOKIE"));
    assert!(!msg.contains("VALOR-SECRETO-DEL-TOKEN"));
    assert!(!msg.contains(COOKIE));

    // The failure of a deadline.
    let (url, _rx) = servidor(|stream, _tx| {
        let _ = leer_peticion(stream);
        thread::sleep(Duration::from_millis(1_200));
    });
    let err = post(
        &TcpTransport,
        &Request::post(&url).header("Cookie", COOKIE),
        &Limits::new(200, 1024),
    )
    .expect_err("the answer must run out of time");
    let msg = err.to_string();
    assert!(!msg.contains("VALOR-SECRETO-DE-LA-COOKIE"));
    assert!(!msg.contains(COOKIE));
}

// / The range of a request: the bytes that a player asks for.
# [test]
fn el_rango_de_la_peticion_se_interpreta() {
    assert_eq!(
        parse_range("bytes=0-1023", 5000),
        Some(Rango {
            inicio: 0,
            fin: 1023
        })
    );
    assert_eq!(
        parse_range("bytes=1024-", 5000),
        Some(Rango {
            inicio: 1024,
            fin: 4999
        })
    );
    assert_eq!(
        parse_range("bytes=-500", 5000),
        Some(Rango {
            inicio: 4500,
            fin: 4999
        })
    );
    assert_eq!(
        parse_range("bytes=4999-", 5000),
        Some(Rango {
            inicio: 4999,
            fin: 4999
        })
    );
    // A range that goes over the end is clipped.
    assert_eq!(
        parse_range("bytes=0-99999", 5000),
        Some(Rango {
            inicio: 0,
            fin: 4999
        })
    );
    // A range that starts outside is not a range.
    assert_eq!(parse_range("bytes=5000-", 5000), None);
    assert_eq!(parse_range("bytes=900-800", 5000), None);
    // A header that is not a range of bytes.
    assert_eq!(parse_range("chunks=0-1", 5000), None);
    assert_eq!(parse_range("", 5000), None);
    assert_eq!(parse_range("bytes=abc-def", 5000), None);
    // A file with no bytes has no range.
    assert_eq!(parse_range("bytes=0-10", 0), None);
    // The length of the range.
    let r = parse_range("bytes=10-19", 5000).unwrap();
    assert_eq!(r.len(), 10);
}

// / The fingerprint of a secret is 16 hex digits and it is NOT the secret.
# [test]
fn la_huella_de_un_secreto_no_es_el_secreto() {
    let huella = sha16(b"sessionKey=valor");
    assert_eq!(huella.len(), 16);
    assert!(huella.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!huella.contains("sessionKey"));
    assert_eq!(huella, sha16(b"sessionKey=valor"));
    assert_ne!(huella, sha16(b"sessionKey=otro"));
}
