//! Pont local entre l'appli et le plugin Studio.
//!
//! Le plugin interroge `GET /poll` toutes les ~0,5 s pour récupérer les ordres en attente,
//! puis renvoie le résultat de chaque ordre avec `POST /result`.
//! Tout reste sur la machine : le serveur n'écoute que sur 127.0.0.1.
//! Sécurité : une page web ouverte dans le navigateur peut aussi joindre 127.0.0.1. On exige donc
//! un jeton secret dans l'en-tête X-RobloxIA-Token (un navigateur ne peut pas l'envoyer sans
//! accord CORS, que ce serveur ne donne jamais) et on vérifie l'en-tête Host (contre le DNS rebinding).

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const PORT: u16 = 34872;

/// Un ordre envoyé à Studio.
#[derive(Debug, Clone, Serialize)]
pub struct Command {
    pub id: u64,
    /// "ping", "create_part", "run_code", "insert_asset" ou "stats"
    pub kind: String,
    /// Paramètres libres selon le type d'ordre.
    pub args: serde_json::Value,
}

/// Réponse du plugin pour un ordre.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandResult {
    pub id: u64,
    pub ok: bool,
    #[serde(default)]
    pub message: String,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    queue: VecDeque<Command>,
    results: Vec<CommandResult>,
    last_poll: Option<Instant>,
    place_name: String,
    /// Ordres dont un agent attend lui-même la réponse.
    waiting: HashSet<u64>,
}

/// État partagé entre l'interface et le serveur HTTP.
#[derive(Clone, Default)]
pub struct Bridge {
    inner: Arc<Mutex<Inner>>,
    /// Jeton que le plugin doit envoyer (vide seulement dans les tests).
    token: Arc<String>,
}

pub const TOKEN_HEADER: &str = "X-RobloxIA-Token";

/// Jeton aléatoire de 32 caractères hexadécimaux (graine aléatoire de la bibliothèque standard).
pub fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|i| {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() + i);
            format!("{:016x}", h.finish())
        })
        .collect()
}

impl Bridge {
    pub fn with_token(token: String) -> Self {
        Self { token: Arc::new(token), ..Default::default() }
    }

    /// Met un ordre en file d'attente et renvoie son numéro.
    pub fn send(&self, kind: &str, args: serde_json::Value) -> u64 {
        let mut s = self.inner.lock().unwrap();
        s.next_id += 1;
        let id = s.next_id;
        s.queue.push_back(Command { id, kind: kind.to_string(), args });
        id
    }

    /// Récupère les résultats arrivés depuis le dernier appel.
    pub fn take_results(&self) -> Vec<CommandResult> {
        let mut s = self.inner.lock().unwrap();
        let all = std::mem::take(&mut s.results);
        let (mine, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| s.waiting.contains(&r.id));
        s.results = mine;
        rest
    }

    /// Envoie un ordre et attend sa réponse (pour les agents, hors interface).
    pub fn send_and_wait(&self, kind: &str, args: serde_json::Value, timeout_s: u64) -> Option<CommandResult> {
        let id = {
            let mut s = self.inner.lock().unwrap();
            s.next_id += 1;
            let id = s.next_id;
            s.waiting.insert(id);
            s.queue.push_back(Command { id, kind: kind.to_string(), args });
            id
        };
        let start = Instant::now();
        while start.elapsed().as_secs() < timeout_s {
            {
                let mut s = self.inner.lock().unwrap();
                if let Some(i) = s.results.iter().position(|r| r.id == id) {
                    s.waiting.remove(&id);
                    return Some(s.results.remove(i));
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        let mut s = self.inner.lock().unwrap();
        s.waiting.remove(&id);
        s.queue.retain(|c| c.id != id);
        None
    }

    /// Studio est considéré connecté s'il a interrogé l'appli il y a moins de 3 s.
    pub fn studio_connected(&self) -> Option<String> {
        let s = self.inner.lock().unwrap();
        match s.last_poll {
            Some(t) if t.elapsed().as_secs_f32() < 3.0 => Some(s.place_name.clone()),
            _ => None,
        }
    }

    /// Lance le serveur local dans un thread à part.
    pub fn start_server(&self) -> Result<(), String> {
        self.start_server_on(PORT)
    }

    /// Même chose sur un autre port (les tests, pour ne pas gêner l'appli ouverte).
    pub fn start_server_on(&self, port: u16) -> Result<(), String> {
        let server = tiny_http::Server::http(("127.0.0.1", port))
            .map_err(|e| format!("Impossible d'ouvrir le port {port} : {e}"))?;
        let bridge = self.clone();
        std::thread::spawn(move || {
            let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
            for mut req in server.incoming_requests() {
                let header = |name: &'static str| req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string()).unwrap_or_default();
                let (host, token) = (header("Host"), header(TOKEN_HEADER));
                if !hosts.contains(&host) || token != *bridge.token {
                    let _ = req.respond(tiny_http::Response::from_string("{\"error\":\"refusé\"}").with_status_code(403));
                    continue;
                }
                let url = req.url().to_string();
                let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
                let response = match (req.method(), path) {
                    (tiny_http::Method::Get, "/poll") => {
                        let mut s = bridge.inner.lock().unwrap();
                        s.last_poll = Some(Instant::now());
                        if let Some(name) = query.strip_prefix("place=") {
                            s.place_name = decode(name);
                        }
                        let cmds: Vec<Command> = s.queue.drain(..).collect();
                        serde_json::to_string(&cmds).unwrap_or_else(|_| "[]".into())
                    }
                    (tiny_http::Method::Post, "/result") => {
                        let mut body = String::new();
                        // 1 Mo max : une réponse du plugin n'a pas besoin de plus.
                        let _ = std::io::Read::read_to_string(&mut std::io::Read::take(req.as_reader(), 1 << 20), &mut body);
                        if let Ok(r) = serde_json::from_str::<CommandResult>(&body) {
                            bridge.inner.lock().unwrap().results.push(r);
                        }
                        "{}".to_string()
                    }
                    _ => "{\"error\":\"inconnu\"}".to_string(),
                };
                let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
                let _ = req.respond(tiny_http::Response::from_string(response).with_header(header));
            }
        });
        Ok(())
    }
}

/// Décodage minimal des %XX envoyés par HttpService:UrlEncode.
fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
                    Ok(b) => { out.push(b); i += 3; }
                    Err(_) => { out.push(b'%'); i += 1; }
                }
            }
            b'+' => { out.push(b' '); i += 1; }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_works() {
        assert_eq!(decode("Ma%20Place"), "Ma Place");
        assert_eq!(decode("%C3%A9t%C3%A9"), "été");
        assert_eq!(decode("abc%2"), "abc%2");
    }

    #[test]
    fn queue_and_ids() {
        let b = Bridge::default();
        assert_eq!(b.send("ping", serde_json::json!({})), 1);
        assert_eq!(b.send("ping", serde_json::json!({})), 2);
        assert!(b.studio_connected().is_none());
    }

    #[test]
    fn agent_waits_for_its_own_result() {
        let b = Bridge::default();
        let fake_studio = b.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let mut s = fake_studio.inner.lock().unwrap();
            let cmd = s.queue.pop_front().unwrap();
            s.results.push(CommandResult { id: cmd.id, ok: true, message: "fait".into() });
        });
        // L'interface ne doit pas voler la réponse attendue par l'agent.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let r = b.send_and_wait("run_code", serde_json::json!({}), 5).unwrap();
        assert!(b.take_results().is_empty());
        assert_eq!(r.message, "fait");
    }
}

#[cfg(test)]
pub mod http_test {
    use super::*;
    use std::io::{Read, Write};

    const TEST_PORT: u16 = 34990;

    /// Une requête HTTP brute, comme le ferait le plugin.
    pub fn call(port: u16, req: &str) -> String {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn poll_then_result() {
        let b = Bridge::default();
        b.start_server_on(TEST_PORT).unwrap();
        b.send("ping", serde_json::json!({}));
        let r = call(TEST_PORT, "GET /poll?place=Ma%20Place HTTP/1.1\r\nHost: 127.0.0.1:34990\r\nConnection: close\r\n\r\n");
        assert!(r.contains("\"kind\":\"ping\""), "{r}");
        assert_eq!(b.studio_connected().as_deref(), Some("Ma Place"));
        let body = r#"{"id":1,"ok":true,"message":"pong"}"#;
        call(TEST_PORT, &format!("POST /result HTTP/1.1\r\nHost: 127.0.0.1:34990\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
        let res = b.take_results();
        assert_eq!(res.len(), 1);
        assert!(res[0].ok);
    }

    /// Une page web (sans jeton, ou via un autre nom d'hôte) ne peut ni lire ni vider la file.
    #[test]
    fn rejects_web_pages() {
        const PORT: u16 = 34993;
        let b = Bridge::with_token("secret".into());
        b.start_server_on(PORT).unwrap();
        b.send("run_code", serde_json::json!({"code": "print(1)"}));
        let no_token = call(PORT, "GET /poll HTTP/1.1\r\nHost: 127.0.0.1:34993\r\nConnection: close\r\n\r\n");
        assert!(no_token.starts_with("HTTP/1.1 403"), "{no_token}");
        let rebinding = call(PORT, "GET /poll HTTP/1.1\r\nHost: evil.com:34993\r\nX-RobloxIA-Token: secret\r\nConnection: close\r\n\r\n");
        assert!(rebinding.starts_with("HTTP/1.1 403"), "{rebinding}");
        let body = r#"{"id":1,"ok":false,"message":"faux"}"#;
        call(PORT, &format!("POST /result HTTP/1.1\r\nHost: 127.0.0.1:34993\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
        assert!(b.take_results().is_empty(), "résultat forgé refusé");
        let plugin = call(PORT, "GET /poll HTTP/1.1\r\nHost: 127.0.0.1:34993\r\nX-RobloxIA-Token: secret\r\nConnection: close\r\n\r\n");
        assert!(plugin.contains("print(1)"), "le vrai plugin reçoit l'ordre : {plugin}");
    }
}
