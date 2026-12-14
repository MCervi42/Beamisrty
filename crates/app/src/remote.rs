// SPDX-License-Identifier: AGPL-3.0-or-later
//! Phone control: a small web page served by the app on the local network.
//! Open the address (or scan the QR code) on a phone on the same Wi-Fi and
//! do the steps at the machine: home, move, pointer, frame, place the job,
//! the checklist, start, pause and stop. The design is still made on the
//! computer; the page only drives what's there.
//!
//! The page and its JSON calls need a secret key that is part of the
//! address, so nobody else on the network can use it by guessing the port.

use std::net::{IpAddr, UdpSocket};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

/// What the phone asks for.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Cmd {
    Connect,
    HomeAll,
    HomeX,
    HomeY,
    Jog {
        dx: f64,
        dy: f64,
        step: f64,
    },
    Z {
        dz: f64,
    },
    MoveTo {
        x: f64,
        y: f64,
    },
    PointerOn {
        power: f64,
    },
    LaserOff,
    Frame {
        pointer: bool,
    },
    FrameMaterial,
    PlaceHere,
    PlaceCentre,
    Check {
        index: usize,
        done: bool,
    },
    Start,
    Pause,
    Resume,
    Stop,
    EmergencyStop,
    FirmwareRestart,
    MotorsOff,
    Mode {
        laser: bool,
    },
    Macro {
        name: String,
    },
    UserMacro {
        index: usize,
    },
    Continue {
        back: usize,
    },
    ForgetJob,
    Focus,
    ProbeFocus,
    /// The laser to a point, with the pointer on or not.
    LaserTo {
        x: f64,
        y: f64,
        pointer: bool,
    },
    /// Moves the job so its point (x, y) lands where the laser is.
    PointToLaser {
        x: f64,
        y: f64,
    },
    /// The job's anchor at (x, y).
    PlaceAt {
        x: f64,
        y: f64,
    },
    /// Moves the placed job by (dx, dy) mm.
    NudgeJob {
        dx: f64,
        dy: f64,
    },
    /// Which point of the job is placed: index into `Anchor::ALL`.
    Anchor {
        index: usize,
    },
    PlaceSaved {
        index: usize,
    },
    FrameOutline,
    /// A layer's settings (index in layer order); missing ones stay.
    Layer {
        index: usize,
        power: Option<f64>,
        speed: Option<f64>,
        passes: Option<u32>,
        enabled: Option<bool>,
    },
    /// A device (fan, light, air) at a level, 0–1.
    Device {
        index: usize,
        level: f64,
    },
    /// Job speed while it runs, % (Klipper's M220).
    SpeedFactor {
        percent: f64,
    },
    ZStep {
        mm: f64,
    },
}

pub struct Remote {
    pub port: u16,
    pub token: String,
    state: Arc<Mutex<Value>>,
    texts: Arc<Mutex<Value>>,
    /// The language the texts are in.
    pub texts_lang: String,
    rx: Receiver<Cmd>,
    last_state: Option<Instant>,
    /// When the phone last asked for the state.
    seen: Arc<Mutex<Option<Instant>>>,
    server: Arc<tiny_http::Server>,
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

/// A random key for the address: 12 letters and digits.
pub fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ABC: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..12)
        .map(|i| {
            // Each RandomState is seeded randomly by the system.
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_usize(i);
            ABC[(h.finish() % ABC.len() as u64) as usize] as char
        })
        .collect()
}

/// The computer's address on the local network, if it has one.
pub fn local_ip() -> Option<IpAddr> {
    // No packet is sent: connecting a UDP socket only picks the route.
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.1.1:9")
        .or_else(|_| s.connect("10.255.255.255:9"))
        .ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

impl Remote {
    pub fn start(port: u16, token: String, ctx: egui::Context) -> Result<Self, String> {
        let server = tiny_http::Server::http(("0.0.0.0", port)).map_err(|e| e.to_string())?;
        let server = Arc::new(server);
        let state = Arc::new(Mutex::new(json!({})));
        let texts = Arc::new(Mutex::new(json!({})));
        let seen = Arc::new(Mutex::new(None));
        let (tx, rx) = channel();
        {
            let server = server.clone();
            let state = state.clone();
            let texts = texts.clone();
            let seen = seen.clone();
            let token = token.clone();
            thread::Builder::new()
                .name("phone-control".into())
                .spawn(move || serve(&server, &state, &texts, &seen, &token, &tx, &ctx))
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            port,
            token,
            state,
            texts,
            texts_lang: String::new(),
            rx,
            last_state: None,
            seen,
            server,
        })
    }

    /// Addresses to open on the phone.
    pub fn urls(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(ip) = local_ip() {
            v.push(format!("http://{ip}:{}/?k={}", self.port, self.token));
        }
        v.push(format!("http://localhost:{}/?k={}", self.port, self.token));
        v
    }

    /// Commands from the phone since the last call.
    pub fn take(&self) -> Vec<Cmd> {
        self.rx.try_iter().collect()
    }

    /// Whether the state should be built again (a few times a second).
    pub fn wants_state(&self) -> bool {
        self.last_state
            .is_none_or(|t| t.elapsed() > Duration::from_millis(300))
    }

    pub fn set_state(&mut self, v: Value) {
        if let Ok(mut s) = self.state.lock() {
            *s = v;
        }
        self.last_state = Some(Instant::now());
    }

    /// The page's words, in the app's language.
    pub fn set_texts(&mut self, lang: String, v: Value) {
        if let Ok(mut t) = self.texts.lock() {
            *t = v;
        }
        self.texts_lang = lang;
    }

    /// A phone looked in the last few seconds.
    pub fn phone_connected(&self) -> bool {
        self.seen
            .lock()
            .ok()
            .and_then(|s| *s)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
    }
}

fn query_key(url: &str) -> Option<&str> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| kv.strip_prefix("k="))
}

fn serve(
    server: &tiny_http::Server,
    state: &Mutex<Value>,
    texts: &Mutex<Value>,
    seen: &Mutex<Option<Instant>>,
    token: &str,
    tx: &Sender<Cmd>,
    ctx: &egui::Context,
) {
    let header = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).ok();
    for mut req in server.incoming_requests() {
        let url = req.url().to_string();
        let path = url.split('?').next().unwrap_or("/").to_string();
        let key_ok = query_key(&url) == Some(token)
            || req
                .headers()
                .iter()
                .any(|h| h.field.equiv("X-Key") && h.value.as_str() == token);
        let json_reply = |v: Value, code: u16| {
            let mut r = tiny_http::Response::from_string(v.to_string()).with_status_code(code);
            if let Some(h) = header("Content-Type", "application/json") {
                r.add_header(h);
            }
            if let Some(h) = header("Cache-Control", "no-store") {
                r.add_header(h);
            }
            r
        };
        let resp = match (req.method(), path.as_str()) {
            (tiny_http::Method::Get, "/icon.png") => {
                let mut r = tiny_http::Response::from_data(ICON.to_vec());
                if let Some(h) = header("Content-Type", "image/png") {
                    r.add_header(h);
                }
                r.boxed()
            }
            (tiny_http::Method::Get, "/manifest.webmanifest") if key_ok => {
                // "Add to home screen": opens full screen, with the key.
                let m = json!({
                    "name": "Beamistry",
                    "short_name": "Beamistry",
                    "start_url": format!("/?k={token}"),
                    "display": "standalone",
                    "background_color": "#16181c",
                    "theme_color": "#16181c",
                    "icons": [{"src": "/icon.png", "sizes": "256x256", "type": "image/png"}],
                });
                let mut r = tiny_http::Response::from_string(m.to_string());
                if let Some(h) = header("Content-Type", "application/manifest+json") {
                    r.add_header(h);
                }
                r.boxed()
            }
            (tiny_http::Method::Get, "/") => {
                if key_ok {
                    let mut r = tiny_http::Response::from_string(PAGE.replace("__KEY__", token));
                    if let Some(h) = header("Content-Type", "text/html; charset=utf-8") {
                        r.add_header(h);
                    }
                    r.boxed()
                } else {
                    tiny_http::Response::from_string(
                        "Beamistry: open the full address shown in the app (it has a key).",
                    )
                    .with_status_code(403)
                    .boxed()
                }
            }
            _ if !key_ok => json_reply(json!({"error": "wrong key"}), 403).boxed(),
            (tiny_http::Method::Get, "/api/texts") => {
                let v = texts.lock().map(|s| s.clone()).unwrap_or_default();
                json_reply(v, 200).boxed()
            }
            (tiny_http::Method::Get, "/api/state") => {
                if let Ok(mut s) = seen.lock() {
                    *s = Some(Instant::now());
                }
                let v = state.lock().map(|s| s.clone()).unwrap_or_default();
                json_reply(v, 200).boxed()
            }
            (tiny_http::Method::Post, "/api/cmd") => {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                match serde_json::from_str::<Cmd>(&body) {
                    Ok(c) => {
                        let _ = tx.send(c);
                        ctx.request_repaint();
                        json_reply(json!({"ok": true}), 200).boxed()
                    }
                    Err(e) => json_reply(json!({"error": e.to_string()}), 400).boxed(),
                }
            }
            _ => json_reply(json!({"error": "not found"}), 404).boxed(),
        };
        let _ = req.respond(resp);
    }
}

/// The phone page: plain HTML, CSS and a little JavaScript, no outside
/// files, so it works without internet.
const PAGE: &str = include_str!("remote_page.html");
const ICON: &[u8] = include_bytes!("../assets/icon-256.png");

/// The page's words that need translating: every `T('…')` in it.
pub fn page_words() -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut rest = PAGE;
    while let Some(i) = rest.find("T('") {
        rest = &rest[i + 3..];
        if let Some(j) = rest.find("')") {
            let w = &rest[..j];
            if !w.contains('\n') && !out.contains(&w) {
                out.push(w);
            }
            rest = &rest[j + 2..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_parse() {
        let c: Cmd = serde_json::from_str(r#"{"cmd":"jog","dx":1,"dy":-1,"step":10}"#).unwrap();
        assert_eq!(
            c,
            Cmd::Jog {
                dx: 1.0,
                dy: -1.0,
                step: 10.0
            }
        );
        let c: Cmd = serde_json::from_str(r#"{"cmd":"check","index":2,"done":true}"#).unwrap();
        assert_eq!(
            c,
            Cmd::Check {
                index: 2,
                done: true
            }
        );
        assert!(serde_json::from_str::<Cmd>(r#"{"cmd":"nope"}"#).is_err());
        let c: Cmd = serde_json::from_str(r#"{"cmd":"layer","index":1,"power":40}"#).unwrap();
        assert_eq!(
            c,
            Cmd::Layer {
                index: 1,
                power: Some(40.0),
                speed: None,
                passes: None,
                enabled: None
            }
        );
        // Every word the page asks for is found, and none has a quote in it.
        let w = page_words();
        assert!(w.contains(&"Start") && w.contains(&"Nudge the job"));
        assert!(w.iter().all(|w| !w.contains('\'') && !w.is_empty()));
        assert_eq!(query_key("/api/state?k=abc&x=1"), Some("abc"));
        assert_eq!(new_token().len(), 12);
    }

    #[test]
    fn serves_with_key_only() {
        let ctx = egui::Context::default();
        let mut r = Remote::start(0, "secret".into(), ctx).unwrap_or_else(|e| panic!("{e}"));
        let port = r.server.server_addr().to_ip().unwrap().port();
        r.set_state(json!({"hello": 1}));
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let base = format!("http://127.0.0.1:{port}");
        let mut ok = agent
            .get(format!("{base}/api/state?k=secret"))
            .call()
            .unwrap();
        assert_eq!(ok.body_mut().read_to_string().unwrap(), r#"{"hello":1}"#);
        let bad = agent
            .get(format!("{base}/api/state?k=wrong"))
            .call()
            .unwrap();
        assert_eq!(bad.status(), 403);
        let mut page = agent.get(format!("{base}/?k=secret")).call().unwrap();
        assert_eq!(page.status(), 200);
        let html = page.body_mut().read_to_string().unwrap();
        assert!(html.contains("manifest.webmanifest?k=secret") && !html.contains("__KEY__"));
        let mut m = agent
            .get(format!("{base}/manifest.webmanifest?k=secret"))
            .call()
            .unwrap();
        assert!(m
            .body_mut()
            .read_to_string()
            .unwrap()
            .contains("/?k=secret"));
        assert_eq!(
            agent
                .get(format!("{base}/icon.png"))
                .call()
                .unwrap()
                .status(),
            200
        );
        r.set_texts("English".into(), json!({"Start": "Start"}));
        let mut t = agent
            .get(format!("{base}/api/texts?k=secret"))
            .call()
            .unwrap();
        assert_eq!(
            t.body_mut().read_to_string().unwrap(),
            r#"{"Start":"Start"}"#
        );
        agent
            .post(format!("{base}/api/cmd?k=secret"))
            .send(r#"{"cmd":"home_all"}"#)
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(r.take(), vec![Cmd::HomeAll]);
        assert!(r.phone_connected());
    }
}
