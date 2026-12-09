// SPDX-License-Identifier: AGPL-3.0-or-later
//! Finding Klipper printers (Moonraker) on the local network.
//!
//! Three ways, all at once, a few seconds in all:
//! - **mDNS:** printers that announce `_moonraker._tcp` (Moonraker's
//!   `[zeroconf]` component).
//! - **Usual names:** `mainsailos.local`, `fluiddpi.local`, `voron.local`…
//! - **The local network:** every address of this computer's /24 network is
//!   tried on port 7125 (Moonraker) and 80 (Mainsail or Fluidd in front of
//!   it). Only private networks are scanned.
//!
//! Every hit is confirmed by asking `/server/info`, so only real Moonraker
//! servers are listed.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

/// A printer that answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// What to type in the address field, e.g. `192.168.1.50:7125`.
    pub address: String,
    /// The printer's host name, if it said.
    pub host: Option<String>,
    /// Klipper's state: ready, startup, shutdown, error, disconnected.
    pub klippy_state: String,
    pub ip: Ipv4Addr,
}

impl Found {
    /// "voron (192.168.1.50:7125)".
    pub fn label(&self) -> String {
        match &self.host {
            Some(h) => format!("{h} ({})", self.address),
            None => self.address.clone(),
        }
    }
}

/// Host names Klipper images use out of the box.
pub const USUAL_NAMES: [&str; 7] = [
    "mainsailos.local",
    "fluiddpi.local",
    "voron.local",
    "klipper.local",
    "raspberrypi.local",
    "octopi.local",
    "printer.local",
];

const PORTS: [u16; 2] = [7125, 80];

/// Looks for printers for at most about `budget` (4 s is plenty on a home
/// network). Blocking: run it on a thread.
pub fn scan(budget: Duration) -> Vec<Found> {
    let deadline = Instant::now() + budget;
    let candidates: Arc<Mutex<Vec<(String, Ipv4Addr)>>> = Arc::default();

    // mDNS and the usual names, beside the network scan.
    let mdns = {
        let c = candidates.clone();
        std::thread::spawn(move || {
            for (addr, ip) in mdns_query(Duration::from_millis(1500)) {
                c.lock().unwrap().push((addr, ip));
            }
        })
    };
    for name in USUAL_NAMES {
        let c = candidates.clone();
        std::thread::spawn(move || {
            // The system resolver can be slow for names that don't exist;
            // late answers are simply ignored.
            if let Ok(addrs) = (name, 80).to_socket_addrs() {
                for a in addrs {
                    if let IpAddr::V4(ip) = a.ip() {
                        c.lock().unwrap().push((name.to_string(), ip));
                    }
                }
            }
        });
    }
    let mut hosts = Vec::new();
    for ip in local_ipv4() {
        hosts.extend(subnet_hosts(ip));
    }
    for (ip, port) in open_ports(&hosts, &PORTS, Duration::from_millis(350), deadline) {
        let addr = if port == 80 {
            ip.to_string()
        } else {
            format!("{ip}:{port}")
        };
        candidates.lock().unwrap().push((addr, ip));
    }
    let _ = mdns.join();
    let list = candidates.lock().unwrap().clone();
    confirm(list, Duration::from_millis(1500))
}

/// Asks each candidate for `/server/info`, in parallel, and keeps the real
/// printers: one entry per machine, preferring a name over a bare address,
/// and port 80 over 7125.
pub fn confirm(candidates: Vec<(String, Ipv4Addr)>, timeout: Duration) -> Vec<Found> {
    let (tx, rx) = channel();
    let n = candidates.len();
    for (addr, ip) in candidates {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(probe(&addr, timeout).map(|mut f| {
                f.ip = ip;
                f
            }));
        });
    }
    drop(tx);
    let mut by_ip: BTreeMap<Ipv4Addr, Found> = BTreeMap::new();
    for found in rx.iter().take(n).flatten() {
        let better = match by_ip.get(&found.ip) {
            None => true,
            Some(old) => rank(&found.address) < rank(&old.address),
        };
        if better {
            let host = found
                .host
                .clone()
                .or_else(|| by_ip.get(&found.ip).and_then(|o| o.host.clone()));
            by_ip.insert(found.ip, Found { host, ..found });
        }
    }
    by_ip.into_values().collect()
}

/// Lower is better: a name, then an address on port 80, then on 7125.
fn rank(address: &str) -> u8 {
    let host = address.split(':').next().unwrap_or(address);
    if host.parse::<Ipv4Addr>().is_err() {
        0
    } else if address.contains(':') {
        2
    } else {
        1
    }
}

/// One address: is Moonraker there?
pub fn probe(address: &str, timeout: Duration) -> Option<Found> {
    let base = format!("http://{}", address.trim_end_matches('/'));
    let info = get_json(&format!("{base}/server/info"), timeout)?;
    let result = &info["result"];
    // Moonraker always reports these two.
    let state = result["klippy_state"].as_str()?.to_string();
    result.get("moonraker_version")?;
    let host = get_json(&format!("{base}/printer/info"), timeout)
        .and_then(|v| v["result"]["hostname"].as_str().map(str::to_string))
        .or_else(|| {
            get_json(&format!("{base}/machine/system_info"), timeout).and_then(|v| {
                v["result"]["system_info"]["network"]["hostname"]
                    .as_str()
                    .map(str::to_string)
            })
        })
        .filter(|h| !h.is_empty());
    Some(Found {
        address: address.to_string(),
        host,
        klippy_state: state,
        ip: Ipv4Addr::UNSPECIFIED,
    })
}

/// A plain HTTP/1.0 GET with a hard timeout: faster to give up on than a
/// full HTTP client when most addresses aren't printers.
fn get_json(url: &str, timeout: Duration) -> Option<Value> {
    let rest = url.strip_prefix("http://")?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let target = if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{hostport}:80")
    };
    let addr = target.to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let mut s = TcpStream::connect_timeout(&addr, timeout).ok()?;
    s.set_read_timeout(Some(timeout)).ok()?;
    s.set_write_timeout(Some(timeout)).ok()?;
    let host = hostport.split(':').next().unwrap_or(hostport);
    write!(
        s,
        "GET {path} HTTP/1.0\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut buf = Vec::new();
    let started = Instant::now();
    let mut chunk = [0u8; 4096];
    loop {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
        if buf.len() > 256 * 1024 || started.elapsed() > timeout * 2 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?;
    if status != "200" {
        return None;
    }
    serde_json::from_str(body).ok()
}

/// This computer's IPv4 address on the network it would use to reach the
/// internet (nothing is sent).
pub fn local_ipv4() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for probe in [
        "192.0.2.1:9",
        "10.255.255.254:9",
        "172.31.255.254:9",
        "192.168.255.254:9",
    ] {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if sock.connect(probe).is_err() {
            continue;
        }
        if let Ok(SocketAddr::V4(a)) = sock.local_addr() {
            let ip = *a.ip();
            if is_private(ip) && !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

/// Home and office networks: 10/8, 172.16/12, 192.168/16.
pub fn is_private(ip: Ipv4Addr) -> bool {
    ip.is_private() && !ip.is_loopback()
}

/// The other addresses of `ip`'s /24 network.
pub fn subnet_hosts(ip: Ipv4Addr) -> Vec<Ipv4Addr> {
    if !is_private(ip) {
        return Vec::new();
    }
    let [a, b, c, me] = ip.octets();
    (1..=254u8)
        .filter(|&d| d != me)
        .map(|d| Ipv4Addr::new(a, b, c, d))
        .collect()
}

/// Tries every host on every port, many at once; returns the open ones.
pub fn open_ports(
    hosts: &[Ipv4Addr],
    ports: &[u16],
    timeout: Duration,
    deadline: Instant,
) -> Vec<(Ipv4Addr, u16)> {
    let jobs: Vec<(Ipv4Addr, u16)> = hosts
        .iter()
        .flat_map(|&h| ports.iter().map(move |&p| (h, p)))
        .collect();
    let jobs = Arc::new(Mutex::new(jobs));
    let open = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..64)
        .map(|_| {
            let jobs = jobs.clone();
            let open = open.clone();
            std::thread::spawn(move || loop {
                if Instant::now() > deadline {
                    break;
                }
                let Some((ip, port)) = jobs.lock().unwrap().pop() else {
                    break;
                };
                let addr = SocketAddr::from((ip, port));
                if TcpStream::connect_timeout(&addr, timeout).is_ok() {
                    open.lock().unwrap().push((ip, port));
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut v = open.lock().unwrap().clone();
    v.sort();
    v
}

const MOONRAKER_SERVICE: &str = "_moonraker._tcp.local";

/// Asks the network who offers `_moonraker._tcp`; returns (address, ip).
fn mdns_query(wait: Duration) -> Vec<(String, Ipv4Addr)> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
    let q = dns_query(MOONRAKER_SERVICE, 12, true);
    if sock.send_to(&q, "224.0.0.251:5353").is_err() {
        return Vec::new();
    }
    let until = Instant::now() + wait;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < until {
        let Ok((n, from)) = sock.recv_from(&mut buf) else {
            continue;
        };
        let records = parse_records(&buf[..n]);
        let IpAddr::V4(sender) = from.ip() else {
            continue;
        };
        out.extend(services(&records, sender));
    }
    out
}

/// A DNS question. `unicast` asks responders to answer us directly.
pub fn dns_query(name: &str, qtype: u16, unicast: bool) -> Vec<u8> {
    let mut p = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    put_name(&mut p, name);
    p.extend_from_slice(&qtype.to_be_bytes());
    let class: u16 = if unicast { 0x8001 } else { 1 };
    p.extend_from_slice(&class.to_be_bytes());
    p
}

fn put_name(p: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
}

/// A resource record from an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Record {
    Ptr {
        name: String,
        target: String,
    },
    Srv {
        name: String,
        target: String,
        port: u16,
    },
    A {
        name: String,
        ip: Ipv4Addr,
    },
}

/// Every PTR, SRV and A record in a DNS message.
pub fn parse_records(msg: &[u8]) -> Vec<Record> {
    let mut out = Vec::new();
    if msg.len() < 12 {
        return out;
    }
    let count = |i: usize| u16::from_be_bytes([msg[i], msg[i + 1]]) as usize;
    let (qd, an, ns, ar) = (count(4), count(6), count(8), count(10));
    let mut pos = 12;
    for _ in 0..qd {
        let Some((_, p)) = read_name(msg, pos) else {
            return out;
        };
        pos = p + 4;
    }
    for _ in 0..an + ns + ar {
        let Some((name, p)) = read_name(msg, pos) else {
            break;
        };
        if p + 10 > msg.len() {
            break;
        }
        let rtype = u16::from_be_bytes([msg[p], msg[p + 1]]);
        let len = u16::from_be_bytes([msg[p + 8], msg[p + 9]]) as usize;
        let data = p + 10;
        if data + len > msg.len() {
            break;
        }
        match rtype {
            12 => {
                if let Some((target, _)) = read_name(msg, data) {
                    out.push(Record::Ptr { name, target });
                }
            }
            33 if len >= 7 => {
                let port = u16::from_be_bytes([msg[data + 4], msg[data + 5]]);
                if let Some((target, _)) = read_name(msg, data + 6) {
                    out.push(Record::Srv { name, target, port });
                }
            }
            1 if len == 4 => out.push(Record::A {
                name,
                ip: Ipv4Addr::new(msg[data], msg[data + 1], msg[data + 2], msg[data + 3]),
            }),
            _ => {}
        }
        pos = data + len;
    }
    out
}

/// A (possibly compressed) name at `pos`; returns it and where it ends.
fn read_name(msg: &[u8], mut pos: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut end = None;
    for _ in 0..64 {
        let len = *msg.get(pos)? as usize;
        if len == 0 {
            return Some((labels.join("."), end.unwrap_or(pos + 1)));
        }
        if len & 0xC0 == 0xC0 {
            let ptr = ((len & 0x3F) << 8) | *msg.get(pos + 1)? as usize;
            end.get_or_insert(pos + 2);
            pos = ptr;
            continue;
        }
        let label = msg.get(pos + 1..pos + 1 + len)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        pos += 1 + len;
    }
    None
}

/// Moonraker services in one answer: (address to try, ip).
pub fn services(records: &[Record], sender: Ipv4Addr) -> Vec<(String, Ipv4Addr)> {
    let mut out = Vec::new();
    for r in records {
        let Record::Srv { target, port, .. } = r else {
            continue;
        };
        let ip = records
            .iter()
            .find_map(|a| match a {
                Record::A { name, ip } if name.eq_ignore_ascii_case(target) => Some(*ip),
                _ => None,
            })
            .unwrap_or(sender);
        let addr = if *port == 80 {
            ip.to_string()
        } else {
            format!("{ip}:{port}")
        };
        out.push((addr, ip));
    }
    if out.is_empty() && records.iter().any(|r| matches!(r, Record::Ptr { name, .. } if name.eq_ignore_ascii_case(MOONRAKER_SERVICE))) {
        // Announced, but no details: Moonraker's own port on the sender.
        out.push((format!("{sender}:7125"), sender));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn subnet_and_private() {
        let hosts = subnet_hosts(Ipv4Addr::new(192, 168, 1, 23));
        assert_eq!(hosts.len(), 253);
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 23)));
        assert!(hosts.contains(&Ipv4Addr::new(192, 168, 1, 1)));
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 255)));
        assert!(
            subnet_hosts(Ipv4Addr::new(8, 8, 8, 8)).is_empty(),
            "public: never scanned"
        );
        assert!(is_private(Ipv4Addr::new(10, 0, 0, 5)));
        assert!(!is_private(Ipv4Addr::LOCALHOST));
    }

    /// A Moonraker answer, built the way a responder would.
    fn answer() -> Vec<u8> {
        let mut p = vec![0, 0, 0x84, 0, 0, 0, 0, 3, 0, 0, 0, 0];
        let rr = |p: &mut Vec<u8>, name: &str, t: u16, data: &[u8]| {
            put_name(p, name);
            p.extend_from_slice(&t.to_be_bytes());
            p.extend_from_slice(&1u16.to_be_bytes());
            p.extend_from_slice(&120u32.to_be_bytes());
            p.extend_from_slice(&(data.len() as u16).to_be_bytes());
            p.extend_from_slice(data);
        };
        let mut ptr = Vec::new();
        put_name(&mut ptr, "voron._moonraker._tcp.local");
        rr(&mut p, MOONRAKER_SERVICE, 12, &ptr);
        let mut srv = vec![0, 0, 0, 0];
        srv.extend_from_slice(&7125u16.to_be_bytes());
        put_name(&mut srv, "voron.local");
        rr(&mut p, "voron._moonraker._tcp.local", 33, &srv);
        rr(&mut p, "voron.local", 1, &[192, 168, 1, 50]);
        p
    }

    #[test]
    fn mdns_answer_gives_the_printer() {
        let q = dns_query(MOONRAKER_SERVICE, 12, true);
        assert_eq!(&q[4..6], &[0, 1], "one question");
        assert_eq!(&q[q.len() - 2..], &[0x80, 0x01], "answer us directly");
        let recs = parse_records(&answer());
        assert_eq!(recs.len(), 3, "{recs:?}");
        let found = services(&recs, Ipv4Addr::new(192, 168, 1, 99));
        assert_eq!(
            found,
            vec![(
                "192.168.1.50:7125".to_string(),
                Ipv4Addr::new(192, 168, 1, 50)
            )]
        );
        // Garbage doesn't panic.
        assert!(parse_records(&[1, 2, 3]).is_empty());
        let mut cut = answer();
        cut.truncate(40);
        let _ = parse_records(&cut);
    }

    #[test]
    fn compressed_names() {
        // "a.local" then a pointer back to "local".
        let mut m = vec![0u8; 12];
        put_name(&mut m, "a.local");
        let local_at = 12 + 2;
        m.extend_from_slice(&[1, b'b', 0xC0, local_at as u8]);
        let (name, end) = read_name(&m, 12 + 9).unwrap();
        assert_eq!(name, "b.local");
        assert_eq!(end, m.len());
    }

    /// A tiny fake Moonraker on a free local port.
    fn fake_moonraker(hostname: &'static str) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten().take(16) {
                let mut s = s;
                // Read the whole request: it may arrive in pieces.
                let mut req = String::new();
                let mut buf = [0u8; 1024];
                while !req.contains("\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => req.push_str(&String::from_utf8_lossy(&buf[..n])),
                    }
                }
                let body = if req.starts_with("GET /server/info") {
                    r#"{"result":{"klippy_state":"ready","moonraker_version":"v0.9"}}"#.to_string()
                } else if req.starts_with("GET /printer/info") {
                    format!(r#"{{"result":{{"hostname":"{hostname}"}}}}"#)
                } else {
                    let _ = s.write_all(b"HTTP/1.0 404 Not Found\r\n\r\n");
                    continue;
                };
                let _ = write!(
                    s,
                    "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}"
                );
            }
        });
        port
    }

    #[test]
    fn finds_a_moonraker_and_skips_other_servers() {
        let port = fake_moonraker("voron");
        let f = probe(&format!("127.0.0.1:{port}"), Duration::from_secs(2)).expect("found");
        assert_eq!(f.host.as_deref(), Some("voron"));
        assert_eq!(f.klippy_state, "ready");
        // A web server that isn't Moonraker.
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let op = other.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in other.incoming().flatten().take(2) {
                let mut b = [0u8; 512];
                let _ = s.read(&mut b);
                let _ = s.write_all(b"HTTP/1.0 200 OK\r\n\r\n<html>router</html>");
            }
        });
        assert!(probe(&format!("127.0.0.1:{op}"), Duration::from_secs(2)).is_none());
        // Open ports are found; a closed one isn't.
        let open = open_ports(
            &[Ipv4Addr::LOCALHOST],
            &[port, 1],
            Duration::from_millis(300),
            Instant::now() + Duration::from_secs(3),
        );
        assert_eq!(open, vec![(Ipv4Addr::LOCALHOST, port)]);
    }

    #[test]
    fn one_entry_per_printer() {
        let port = fake_moonraker("voron");
        let addr = format!("127.0.0.1:{port}");
        let list = confirm(
            vec![
                (addr.clone(), Ipv4Addr::LOCALHOST),
                (addr, Ipv4Addr::LOCALHOST),
            ],
            Duration::from_secs(2),
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].label(), format!("voron (127.0.0.1:{port})"));
        assert!(
            rank("voron.local") < rank("192.168.1.5")
                && rank("192.168.1.5") < rank("192.168.1.5:7125")
        );
    }

    /// The whole scan on whatever network this runs on: finishes in time.
    #[test]
    #[ignore]
    fn whole_scan_finishes() {
        let t = Instant::now();
        let found = scan(Duration::from_secs(4));
        eprintln!(
            "local {:?}, found {found:?} in {:?}",
            local_ipv4(),
            t.elapsed()
        );
        assert!(t.elapsed() < Duration::from_secs(12));
    }
}
