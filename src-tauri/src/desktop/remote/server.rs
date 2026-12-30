use super::*;
use rustls::{pki_types::PrivatePkcs8KeyDer, ServerConfig, ServerConnection, StreamOwned};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

type Control = Arc<dyn Fn(&str) -> Result<serde_json::Value, String> + Send + Sync>;
struct Endpoint {
    config: Arc<ServerConfig>,
    host: String,
    access: Arc<Mutex<Access>>,
    control: Control,
}
struct Identity {
    config: Arc<ServerConfig>,
    fingerprint: String,
    #[cfg(test)]
    certificate: Vec<u8>,
}
fn tls(ip: Ipv4Addr) -> Result<Identity, String> {
    let identity = rcgen::generate_simple_self_signed(vec![ip.to_string()]).map_err(|_| BUSY)?;
    let der = identity.cert.der().clone();
    let digest = ring::digest::digest(&ring::digest::SHA256, der.as_ref());
    let fingerprint = digest
        .as_ref()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    let key = PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| BUSY)?
            .with_no_client_auth()
            .with_single_cert(vec![der], key.into())
            .map_err(|_| BUSY)?;
    Ok(Identity {
        config: Arc::new(config),
        fingerprint,
        #[cfg(test)]
        certificate: identity.cert.der().to_vec(),
    })
}

pub(super) fn start(
    listener: TcpListener,
    mask: Ipv4Addr,
    control: Control,
) -> Result<Running, String> {
    let SocketAddr::V4(local) = listener.local_addr().map_err(|_| BUSY)? else {
        return Err(BUSY.into());
    };
    let identity = tls(*local.ip())?;
    let config = identity.config;
    listener.set_nonblocking(true).map_err(|_| BUSY)?;
    let access = Arc::new(Mutex::new(Access::default()));
    let endpoint = Arc::new(Endpoint {
        config,
        host: local.to_string(),
        access: access.clone(),
        control,
    });
    thread::Builder::new()
        .name("basis-remote".into())
        .spawn(move || {
            let jobs = Arc::new(AtomicUsize::new(0));
            while endpoint.access.lock().is_ok_and(|s| !s.closed) {
                if jobs.load(Ordering::Acquire) >= 6 {
                    thread::sleep(Duration::from_millis(80));
                    continue;
                }
                match listener.accept() {
                    Ok((stream, SocketAddr::V4(peer))) => {
                        let ip = *peer.ip();
                        let allowed =
                            ip.is_private() || (ip.is_loopback() && local.ip().is_loopback());
                        if !allowed || (ip & mask) != (*local.ip() & mask) {
                            continue;
                        }
                        let ep = endpoint.clone();
                        let count = jobs.clone();
                        count.fetch_add(1, Ordering::AcqRel);
                        if thread::Builder::new()
                            .name("basis-phone".into())
                            .spawn(move || {
                                let _ = serve(stream, ip, &ep);
                                count.fetch_sub(1, Ordering::AcqRel);
                            })
                            .is_err()
                        {
                            jobs.fetch_sub(1, Ordering::AcqRel);
                        }
                    }
                    Ok(_) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(65))
                    }
                    Err(_) => {
                        if let Ok(mut a) = endpoint.access.lock() {
                            a.closed = true;
                        }
                        break;
                    }
                }
            }
        })
        .map_err(|_| BUSY)?;
    Ok(Running {
        url: format!("https://{local}"),
        access,
        fingerprint: identity.fingerprint,
        #[cfg(test)]
        certificate: identity.certificate,
    })
}

fn serve(socket: TcpStream, ip: Ipv4Addr, ep: &Endpoint) -> std::io::Result<()> {
    socket.set_nonblocking(false)?;
    let timeout = Some(Duration::from_secs(3));
    socket.set_read_timeout(timeout)?;
    socket.set_write_timeout(timeout)?;
    let connection = ServerConnection::new(ep.config.clone()).map_err(std::io::Error::other)?;
    let mut stream = StreamOwned::new(connection, socket);
    let mut buffer = [0u8; 8192];
    let mut size = 0;
    let start = Instant::now();
    while size < buffer.len() && start.elapsed() < Duration::from_secs(5) {
        let n = stream.read(&mut buffer[size..])?;
        if n == 0 {
            return Ok(());
        }
        size += n;
        if buffer[..size].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let (code, mime, body) =
        route(&buffer[..size], ip, ep).unwrap_or((403, "text/plain", String::new()));
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        429 => "Too Many Requests",
        409 => "Conflict",
        _ => "Forbidden",
    };
    write!(stream,"HTTP/1.1 {code} {reason}\r\nConnection: close\r\nContent-Type: {mime}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; connect-src 'self'; script-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n{body}",body.len())?;
    stream.conn.send_close_notify();
    stream.flush()
}

fn route(bytes: &[u8], ip: Ipv4Addr, ep: &Endpoint) -> Option<(u16, &'static str, String)> {
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut headers);
    if !request.parse(bytes).ok()?.is_complete() || request.version != Some(1) {
        return None;
    }
    let field = |name: &str| {
        let mut values = request
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name));
        let value = values.next()?.value;
        if values.next().is_some() {
            return None;
        }
        std::str::from_utf8(value).ok()
    };
    if field("host")? != ep.host {
        return None;
    }
    let path = request.path?;
    if request.method == Some("GET") {
        let (mime, content) = match path {
            "/" => ("text/html", include_str!("phone.html")),
            "/app.js" => ("application/javascript", include_str!("phone.js")),
            "/app.css" => ("text/css", include_str!("phone.css")),
            _ => return None,
        };
        return Some((200, mime, content.into()));
    }
    if request.method != Some("POST") || field("origin")? != format!("https://{}", ep.host) {
        return None;
    }
    let secret = Uuid::parse_str(field("authorization")?.strip_prefix("Bearer ")?).ok()?;
    let mime = "application/json";
    let mut access = ep.access.lock().ok()?;
    if path == "/pair" {
        let (token, code) = access.pair(secret, ip)?;
        return Some((
            200,
            mime,
            serde_json::json!({"token":token,"code":code}).to_string(),
        ));
    }
    let status = access.authorize(secret, ip);
    if status != 200 {
        return Some((status, mime, "{}".into()));
    }
    drop(access);
    match (ep.control)(path) {
        Ok(data) => Some((200, mime, data.to_string())),
        Err(_) => Some((409, mime, "{}".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_remote_uses_a_fresh_trusted_certificate_and_denies_revoked_sessions() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let server = start(
            listener,
            Ipv4Addr::BROADCAST,
            Arc::new(|path| Ok(serde_json::json!({"route":path}))),
        )
        .unwrap();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .tls_built_in_root_certs(false)
            .add_root_certificate(reqwest::Certificate::from_der(&server.certificate).unwrap())
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap();
        let html = client.get(&server.url).send().unwrap().text().unwrap();
        assert!(html.contains("app.js"));
        let invite = {
            let mut access = server.access.lock().unwrap();
            access.invite(&server.url).unwrap();
            access.invite.as_ref().unwrap().0
        };
        let send = |route: &str, secret: Uuid| {
            client
                .post(format!("{}{route}", server.url))
                .header("Origin", &server.url)
                .bearer_auth(secret)
                .send()
                .unwrap()
        };
        let answer = send("/pair", invite).json::<serde_json::Value>().unwrap();
        let token = answer["token"].as_str().unwrap().parse().unwrap();
        assert_eq!(send("/next", token).status(), 202);
        {
            let mut access = server.access.lock().unwrap();
            let phone = access.pending.as_ref().unwrap().phone.clone();
            assert_eq!(answer["code"], phone.code.unwrap());
            access.accept(phone.id).unwrap();
        }
        assert_eq!(
            send("/next", token).json::<serde_json::Value>().unwrap()["route"],
            "/next"
        );
        server.access.lock().unwrap().clients.clear();
        assert_eq!(send("/status", token).status(), 403);
        server.access.lock().unwrap().closed = true;
    }
    #[test]
    fn pairing_requires_desktop_approval_and_is_revocable() {
        let ip = Ipv4Addr::LOCALHOST;
        let config = tls(ip).unwrap().config;
        let access = Arc::new(Mutex::new(Access::default()));
        let endpoint = Endpoint {
            config,
            host: "127.0.0.1:1234".into(),
            access: access.clone(),
            control: Arc::new(|route| {
                assert_eq!(route, "/next");
                Ok(serde_json::json!({}))
            }),
        };
        let mut a = access.lock().unwrap();
        a.invite("https://127.0.0.1:1234").unwrap();
        let invite = a.invite.as_ref().unwrap().0;
        drop(a);
        let req = |route_name: &str, secret: Uuid, origin: &str| {
            route(format!("POST {route_name} HTTP/1.1\r\nHost: 127.0.0.1:1234\r\nOrigin: {origin}\r\nAuthorization: Bearer {secret}\r\n\r\n").as_bytes(),ip,&endpoint)
        };
        let origin = "https://127.0.0.1:1234";
        assert!(req("/pair", invite, "https://unrelated.invalid").is_none());
        let reply = req("/pair", invite, origin).unwrap().2;
        let token: Uuid = serde_json::from_str::<serde_json::Value>(&reply).unwrap()["token"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(req("/pair", invite, origin).is_none());
        assert_eq!(req("/next", token, origin).unwrap().0, 202);
        let mut a = access.lock().unwrap();
        let id = a.pending.as_ref().unwrap().phone.id;
        a.accept(id).unwrap();
        assert_eq!(a.authorize(token, Ipv4Addr::new(127, 0, 0, 2)), 403);
        drop(a);
        assert_eq!(req("/next", token, origin).unwrap().0, 200);
        assert_eq!(req("/next", token, origin).unwrap().0, 429);
        access.lock().unwrap().clients.clear();
        assert_eq!(req("/next", token, origin).unwrap().0, 403);
    }
}
