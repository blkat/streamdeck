//! Télécommande téléphone : petit serveur web sur le réseau local.
//!
//! Le téléphone scanne un QR code (adresse du PC + clé secrète) et ouvre une page web
//! qui affiche la grille. Toutes les requêtes demandent la clé. Le serveur tourne dans
//! ses propres threads ; ce qui touche à l'application (base, sons, actions) est confié
//! au thread de l'interface par un canal (`UiRequest`), qui répond en JSON.

pub mod net;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

pub const DEFAULT_PORT: u16 = 8765;
/// Un téléphone est « connecté » s'il a donné signe de vie depuis ce délai.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai maximal de réponse du thread de l'interface.
const UI_TIMEOUT: Duration = Duration::from_secs(4);

const PAGE_HTML: &str = include_str!("../../web/remote.html");
const KEEP_AWAKE_MP4: &[u8] = include_bytes!("../../web/keepawake.mp4");

/// Demande transmise au thread de l'interface ; la réponse est un document JSON.
pub enum UiRequest {
    /// État d'une page (racine du profil actif si `None`).
    State { page: Option<i64>, reply: Sender<String> },
    /// Appui sur une touche.
    Press { page: i64, row: i32, col: i32, reply: Sender<String> },
    /// Arrêt de tous les sons.
    StopAll { reply: Sender<String> },
}

struct Shared {
    token: RwLock<String>,
    version: Arc<AtomicU64>,
    to_ui: Mutex<Sender<UiRequest>>,
    images_dir: PathBuf,
    clients: Mutex<HashMap<IpAddr, Instant>>,
}

/// Serveur en marche ; s'arrête quand on le lâche.
pub struct RemoteServer {
    server: Option<Arc<Server>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    pub port: u16,
}

/// Clé secrète aléatoire (32 caractères hexadécimaux).
pub fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Adresse encodée dans le QR code.
pub fn url_for(ip: std::net::Ipv4Addr, port: u16, token: &str) -> String {
    format!("http://{ip}:{port}/?k={token}")
}

impl RemoteServer {
    /// Écoute sur toutes les connexions du PC. `version` change à chaque modification de la grille.
    pub fn start(
        port: u16,
        token: String,
        version: Arc<AtomicU64>,
        images_dir: PathBuf,
    ) -> Result<(Self, Receiver<UiRequest>)> {
        let server = Server::http(("0.0.0.0", port))
            .map_err(|e| anyhow!("{e}"))
            .map(Arc::new)?;
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            token: RwLock::new(token),
            version,
            to_ui: Mutex::new(tx),
            images_dir,
            clients: Mutex::new(HashMap::new()),
        });
        let (srv, sh) = (server.clone(), shared.clone());
        let thread = std::thread::Builder::new()
            .name("remote-http".into())
            .spawn(move || {
                for req in srv.incoming_requests() {
                    let sh = sh.clone();
                    // Une requête peut attendre l'interface : chacune a son thread.
                    std::thread::spawn(move || handle(req, &sh));
                }
            })?;
        tracing::info!("télécommande : écoute sur le port {port}");
        Ok((Self { server: Some(server), shared, thread: Some(thread), port }, rx))
    }

    pub fn set_token(&self, token: String) {
        if let Ok(mut t) = self.shared.token.write() {
            *t = token;
        }
        if let Ok(mut c) = self.shared.clients.lock() {
            c.clear();
        }
    }

    /// Adresses des téléphones qui ont donné signe de vie récemment.
    pub fn connected_clients(&self) -> Vec<IpAddr> {
        let Ok(mut c) = self.shared.clients.lock() else { return Vec::new() };
        c.retain(|_, seen| seen.elapsed() < CLIENT_TIMEOUT);
        let mut v: Vec<IpAddr> = c.keys().copied().collect();
        v.sort();
        v
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        if let Some(s) = &self.server {
            s.unblock();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // tiny_http libère le port en se connectant à 0.0.0.0, refusé sous Windows :
        // une connexion locale réveille son thread d'écoute, qui se termine alors.
        drop(self.server.take());
        let _ = std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_millis(300),
        );
        tracing::info!("télécommande : arrêtée");
    }
}

// ------------------------------------------------------------------ requêtes

fn handle(req: Request, sh: &Shared) {
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let params = parse_query(query);
    let path = percent_decode(path);

    // La page elle-même ne contient rien de secret : elle est servie sans clé
    // (et explique quoi faire si la clé est absente ou périmée).
    match (req.method(), path.as_str()) {
        (Method::Get, "/") => return respond(req, html(PAGE_HTML)),
        (Method::Get, "/keepawake.mp4") => {
            return respond(req, bytes(KEEP_AWAKE_MP4.to_vec(), "video/mp4", 86_400));
        }
        (Method::Get, "/favicon.ico") => {
            return respond(req, Response::from_data(Vec::new()).with_status_code(204));
        }
        _ => {}
    }

    let authorized = params
        .get("k")
        .is_some_and(|k| sh.token.read().map(|t| !t.is_empty() && *t == *k).unwrap_or(false));
    if !authorized {
        return respond(req, json_status(r#"{"error":"token"}"#.into(), 403));
    }
    if let Some(ip) = req.remote_addr().map(|a| a.ip()) {
        if let Ok(mut c) = sh.clients.lock() {
            c.insert(ip, Instant::now());
        }
    }

    let num = |k: &str| params.get(k).and_then(|v| v.parse::<i64>().ok());
    let res = match (req.method(), path.as_str()) {
        (Method::Get, "/api/version") => {
            json(format!(r#"{{"v":{}}}"#, sh.version.load(Ordering::Relaxed)))
        }
        (Method::Get, "/api/state") => {
            ask_ui(sh, |reply| UiRequest::State { page: num("page"), reply })
        }
        (Method::Post, "/api/press") => match (num("page"), num("row"), num("col")) {
            (Some(page), Some(row), Some(col)) => ask_ui(sh, |reply| UiRequest::Press {
                page,
                row: row as i32,
                col: col as i32,
                reply,
            }),
            _ => json_status(r#"{"error":"params"}"#.into(), 400),
        },
        (Method::Post, "/api/stop") => ask_ui(sh, |reply| UiRequest::StopAll { reply }),
        (Method::Get, p) if p.starts_with("/img/") => image_file(sh, &p[5..]),
        (Method::Get, p) if p.starts_with("/key/") => {
            embedded_svg(crate::icons::key_icon_svg(p[5..].trim_end_matches(".svg")))
        }
        (Method::Get, p) if p.starts_with("/ui/") => {
            embedded_svg(crate::icons::ui_icon_svg(p[4..].trim_end_matches(".svg")))
        }
        _ => json_status(r#"{"error":"not found"}"#.into(), 404),
    };
    respond(req, res)
}

type Resp = Response<std::io::Cursor<Vec<u8>>>;

fn respond(req: Request, res: Resp) {
    if let Err(e) = req.respond(res) {
        tracing::debug!("télécommande : réponse non envoyée ({e})");
    }
}

fn ask_ui(sh: &Shared, make: impl FnOnce(Sender<String>) -> UiRequest) -> Resp {
    let (tx, rx) = mpsc::channel();
    let sent = sh.to_ui.lock().map(|s| s.send(make(tx)).is_ok()).unwrap_or(false);
    match sent.then(|| rx.recv_timeout(UI_TIMEOUT).ok()).flatten() {
        Some(body) => json(body),
        None => json_status(r#"{"error":"busy"}"#.into(), 503),
    }
}

fn image_file(sh: &Shared, name: &str) -> Resp {
    let safe = !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && !name.contains("..")
        && crate::slot_image::is_image_file_name(name);
    if !safe {
        return json_status(r#"{"error":"name"}"#.into(), 400);
    }
    match std::fs::read(sh.images_dir.join(name)) {
        Ok(data) => bytes(data, image_mime(name), 300),
        Err(_) => json_status(r#"{"error":"not found"}"#.into(), 404),
    }
}

fn embedded_svg(data: Option<Vec<u8>>) -> Resp {
    match data {
        Some(d) => bytes(d, "image/svg+xml", 86_400),
        None => json_status(r#"{"error":"not found"}"#.into(), 404),
    }
}

fn image_mime(name: &str) -> &'static str {
    match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("en-tête valide")
}

fn html(body: &str) -> Resp {
    Response::from_data(body.as_bytes().to_vec())
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
}

fn json(body: String) -> Resp {
    json_status(body, 200)
}

fn json_status(body: String, status: u16) -> Resp {
    Response::from_data(body.into_bytes())
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
}

fn bytes(data: Vec<u8>, mime: &str, max_age: u32) -> Resp {
    Response::from_data(data)
        .with_header(header("Content-Type", mime))
        .with_header(header("Cache-Control", &format!("max-age={max_age}")))
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ------------------------------------------------------------------ QR code

/// Modules du QR code (`true` = noir), avec la marge blanche réglementaire.
pub fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let w = code.width();
    let margin = 4;
    let size = w + 2 * margin;
    let colors = code.to_colors();
    let mut out = vec![false; size * size];
    for y in 0..w {
        for x in 0..w {
            out[(y + margin) * size + x + margin] = colors[y * w + x] == qrcode::Color::Dark;
        }
    }
    Some((size, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn query_strings_are_decoded() {
        let q = parse_query("k=abc&page=12&name=caf%C3%A9+bar&x");
        assert_eq!(q["k"], "abc");
        assert_eq!(q["page"], "12");
        assert_eq!(q["name"], "café bar");
        assert_eq!(q["x"], "");
        assert_eq!(percent_decode("/img/mon%20image.png"), "/img/mon image.png");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn qr_code_has_a_quiet_zone() {
        let (size, m) = qr_matrix("http://192.168.1.20:8765/?k=0123456789abcdef").unwrap();
        assert_eq!(m.len(), size * size);
        assert!(m[..size * 4].iter().all(|d| !d), "marge du haut blanche");
        assert!(m.iter().any(|d| *d));
    }

    fn get(port: u16, path: &str) -> (u16, String) {
        use std::io::Write;
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let code = out[9..12].parse().unwrap();
        let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (code, body)
    }

    #[test]
    fn server_requires_the_key_and_answers_through_the_ui_thread() {
        let version = Arc::new(AtomicU64::new(7));
        let dir = tempfile::tempdir().unwrap();
        // Port libre choisi par le système.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (srv, rx) =
            RemoteServer::start(port, "secret".into(), version, dir.path().to_path_buf()).unwrap();
        std::thread::spawn(move || {
            for r in rx {
                if let UiRequest::State { page, reply } = r {
                    let _ = reply.send(format!(r#"{{"page":{}}}"#, page.unwrap_or(-1)));
                }
            }
        });
        assert_eq!(get(port, "/").0, 200);
        assert_eq!(get(port, "/api/version").0, 403);
        assert_eq!(get(port, "/api/version?k=wrong").0, 403);
        assert_eq!(get(port, "/api/version?k=secret"), (200, r#"{"v":7}"#.into()));
        assert_eq!(get(port, "/api/state?k=secret&page=3"), (200, r#"{"page":3}"#.into()));
        assert_eq!(get(port, "/img/..%2Fsoundboard.db?k=secret").0, 400);
        assert_eq!(get(port, "/key/play.svg?k=secret").0, 200);
        assert_eq!(get(port, "/ui/home.svg?k=secret").0, 200);
        assert!(!srv.connected_clients().is_empty());
        srv.set_token("other".into());
        assert_eq!(get(port, "/api/version?k=secret").0, 403);
        drop(srv);
        // Le port est libéré : on peut relancer le serveur dessus (réactivation).
        let again = (0..20).find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            RemoteServer::start(port, "k".into(), Arc::new(AtomicU64::new(0)), dir.path().to_path_buf()).ok()
        });
        assert!(again.is_some(), "port toujours occupé");
    }
}
