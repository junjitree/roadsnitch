//! The browser page: a minimal HTTP/1.1 server for one page, its state and
//! the presses it sends. Every response closes the connection.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedSender;

use super::Shared;
use super::state::Button;

const PAGE: &str = include_str!("page.html");

/// Requests are a line and a few headers; anything longer is refused.
const REQUEST_MAX: usize = 8 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Sent by the page with every POST. A form on another site cannot add a
/// header, and a script there would need a CORS preflight this server never
/// answers, so presses only come from this page.
const PAGE_HEADER: &str = "x-fake-dash";

/// What the page asks of the dash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Press(Button),
    Reset,
}

pub async fn serve(addr: SocketAddr, shared: Arc<Shared>, events: UnboundedSender<Event>) {
    let listener = match TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("page: cannot listen on {addr}: {e}");
            return;
        }
    };
    println!("page: http://{addr}/");
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        let shared = shared.clone();
        let events = events.clone();
        tokio::spawn(async move {
            if let Err(e) = handle(stream, addr, &shared, &events).await {
                eprintln!("page: {e}");
            }
        });
    }
}

struct Request<'a> {
    method: &'a str,
    path: &'a str,
    host: Option<&'a str>,
    from_page: bool,
}

fn parse(head: &str) -> Option<Request<'_>> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?, first.next()?);
    let mut req = Request {
        method,
        path,
        host: None,
        from_page: false,
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("host") {
            req.host = Some(value);
        } else if name.eq_ignore_ascii_case(PAGE_HEADER) {
            req.from_page = true;
        }
    }
    Some(req)
}

/// The Host must name this server by a loopback name, so a page that
/// rebinds its own domain to 127.0.0.1 cannot read the state.
fn host_ok(host: Option<&str>, addr: SocketAddr) -> bool {
    let port = addr.port();
    let Some(host) = host else { return false };
    if addr.ip().is_unspecified() {
        // Listening on every interface was asked for; any host is fine.
        return true;
    }
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        addr.to_string(),
    ]
    .iter()
    .any(|h| h == host)
}

/// The response's status line and body for a request.
fn respond(
    req: &Request<'_>,
    addr: SocketAddr,
    shared: &Shared,
    events: &UnboundedSender<Event>,
) -> (&'static str, &'static str, String) {
    if !host_ok(req.host, addr) {
        return (
            "421 Misdirected Request",
            "text/plain",
            "wrong host\n".into(),
        );
    }
    match (req.method, req.path) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", PAGE.into()),
        ("GET", "/state") => ("200 OK", "application/json", shared.json()),
        ("POST", _) if !req.from_page => {
            ("403 Forbidden", "text/plain", "not from the page\n".into())
        }
        ("POST", "/reset") => {
            let _ = events.send(Event::Reset);
            ("204 No Content", "text/plain", String::new())
        }
        ("POST", path) => match path.strip_prefix("/press/").and_then(Button::parse) {
            Some(b) => {
                let _ = events.send(Event::Press(b));
                ("204 No Content", "text/plain", String::new())
            }
            None => ("404 Not Found", "text/plain", "no such button\n".into()),
        },
        _ => ("404 Not Found", "text/plain", "not found\n".into()),
    }
}

async fn handle(
    mut stream: TcpStream,
    addr: SocketAddr,
    shared: &Shared,
    events: &UnboundedSender<Event>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > REQUEST_MAX {
            return Ok(());
        }
        let n = match tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(r) => r?,
            Err(_) => return Ok(()),
        };
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let (status, kind, body) = match parse(&head) {
        Some(req) => respond(&req, addr, shared, events),
        None => ("400 Bad Request", "text/plain", "bad request\n".into()),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn local() -> SocketAddr {
        "127.0.0.1:8770".parse().unwrap()
    }

    fn ask(head: &str) -> (&'static str, Option<Event>) {
        let shared = Shared::new(None);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let req = parse(head).unwrap();
        let (status, _, _) = respond(&req, local(), &shared, &tx);
        (status, rx.try_recv().ok())
    }

    #[test]
    fn serves_the_page_and_state_to_loopback_hosts() {
        assert_eq!(ask("GET / HTTP/1.1\r\nHost: localhost:8770").0, "200 OK");
        assert_eq!(
            ask("GET /state HTTP/1.1\r\nHost: 127.0.0.1:8770").0,
            "200 OK"
        );
        assert_eq!(
            ask("GET /state HTTP/1.1\r\nHost: evil.example:8770").0,
            "421 Misdirected Request"
        );
        assert_eq!(ask("GET /state HTTP/1.1").0, "421 Misdirected Request");
    }

    #[test]
    fn presses_need_the_page_header() {
        let host = "Host: localhost:8770";
        assert_eq!(
            ask(&format!("POST /press/up HTTP/1.1\r\n{host}")),
            ("403 Forbidden", None)
        );
        assert_eq!(
            ask(&format!(
                "POST /press/up HTTP/1.1\r\n{host}\r\nX-Fake-Dash: 1"
            )),
            ("204 No Content", Some(Event::Press(Button::Up)))
        );
        assert_eq!(
            ask(&format!(
                "POST /press/sideways HTTP/1.1\r\n{host}\r\nX-Fake-Dash: 1"
            ))
            .0,
            "404 Not Found"
        );
        assert_eq!(
            ask(&format!("POST /reset HTTP/1.1\r\n{host}\r\nx-fake-dash: 1")),
            ("204 No Content", Some(Event::Reset))
        );
    }

    #[test]
    fn every_interface_takes_any_host() {
        let any: SocketAddr = "0.0.0.0:8770".parse().unwrap();
        assert!(host_ok(Some("192.168.0.5:8770"), any));
        assert!(!host_ok(None, any));
    }
}
