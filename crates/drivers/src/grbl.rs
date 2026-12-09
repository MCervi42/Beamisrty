// SPDX-License-Identifier: AGPL-3.0-or-later
//! GRBL 1.1 over a serial port.
//!
//! Jobs are streamed with GRBL's character-counting protocol: we keep track of
//! how many bytes are waiting in GRBL's 128-byte receive buffer and send the
//! next line as soon as it fits. That keeps the planner full for smooth motion.

use crate::{Event, Machine, MachineStatus, Result};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

/// GRBL's serial receive buffer, minus one byte of margin.
const RX_BUFFER: usize = 127;
const STATUS_INTERVAL: Duration = Duration::from_millis(200);

/// Anything we can talk GRBL over: a serial port, or a fake one in tests.
pub trait Port: Read + Write + Send {}
impl<T: Read + Write + Send> Port for T {}

pub struct Grbl {
    port: Box<dyn Port>,
    /// Bytes received but not yet split into lines.
    incoming: Vec<u8>,
    /// Lengths of lines sent and not yet answered with ok/error.
    in_flight: VecDeque<usize>,
    /// Lines waiting to be sent.
    queue: VecDeque<String>,
    job: Option<JobProgress>,
    last_status_request: Instant,
    status: MachineStatus,
    /// Work coordinate offset (`WCO:`), sent every few reports. Positions are
    /// shown in work coordinates, the same ones the G-code uses.
    wco: [f64; 3],
}

struct JobProgress {
    total: usize,
    acked: usize,
}

impl Grbl {
    pub fn open(path: &str, baud: u32) -> Result<Self> {
        if path.is_empty() {
            return Err(crate::DriverError::Other(
                "choose a serial port first".into(),
            ));
        }
        let port = serialport::new(path, baud)
            .timeout(Duration::from_millis(5))
            .open()?;
        let mut g = Self::with_port(Box::new(port));
        // Wake GRBL up; many boards reset when the port opens.
        g.port.write_all(b"\r\n\r\n")?;
        Ok(g)
    }

    pub fn with_port(port: Box<dyn Port>) -> Self {
        Self {
            port,
            incoming: Vec::new(),
            in_flight: VecDeque::new(),
            queue: VecDeque::new(),
            job: None,
            last_status_request: Instant::now() - STATUS_INTERVAL,
            status: MachineStatus::default(),
            wco: [0.0; 3],
        }
    }

    fn realtime(&mut self, byte: u8) -> Result<()> {
        self.port.write_all(&[byte])?;
        Ok(())
    }

    fn enqueue(&mut self, lines: impl IntoIterator<Item = String>) {
        self.queue.extend(lines);
    }

    /// Sends queued lines while they fit in GRBL's buffer.
    fn pump(&mut self) -> Result<()> {
        while let Some(line) = self.queue.front() {
            let len = line.len() + 1;
            let used: usize = self.in_flight.iter().sum();
            if used + len > RX_BUFFER && !self.in_flight.is_empty() {
                break;
            }
            let line = self.queue.pop_front().expect("front exists");
            self.port.write_all(line.as_bytes())?;
            self.port.write_all(b"\n")?;
            self.in_flight.push_back(len);
        }
        Ok(())
    }

    fn handle_line(&mut self, line: &str, events: &mut Vec<Event>) -> Result<()> {
        if line.is_empty() {
            return Ok(());
        }
        if line == "ok" {
            self.in_flight.pop_front();
            if let Some(job) = self.job.as_mut() {
                job.acked += 1;
                self.status.progress = Some(job.acked as f64 / job.total.max(1) as f64);
                if job.acked >= job.total {
                    self.job = None;
                    self.status.progress = None;
                    events.push(Event::JobFinished);
                }
            }
        } else if let Some(code) = line.strip_prefix("error:") {
            self.in_flight.pop_front();
            events.push(Event::Error(format!("GRBL error {code}")));
            if self.job.is_some() {
                // A rejected line means the job is no longer what the user
                // previewed: stop safely rather than carry on.
                events.push(Event::Log("Job stopped because of the error".into()));
                self.stop()?;
            }
        } else if line.starts_with('<') {
            if let Some(r) = parse_report(line) {
                if let Some(w) = r.wco {
                    self.wco = w;
                }
                let work = match (r.mpos, r.wpos) {
                    (_, Some(w)) => Some(w),
                    (Some(m), None) => {
                        Some([m[0] - self.wco[0], m[1] - self.wco[1], m[2] - self.wco[2]])
                    }
                    _ => None,
                };
                self.status.state = r.state;
                self.status.position = work.or(self.status.position);
                events.push(Event::Status(self.status.clone()));
            }
        } else if line.starts_with("ALARM:") {
            events.push(Event::Error(format!("{line} (home or unlock to clear)")));
            events.push(Event::Log(line.to_string()));
        } else {
            events.push(Event::Log(line.to_string()));
        }
        Ok(())
    }
}

impl Machine for Grbl {
    fn poll(&mut self, events: &mut Vec<Event>) -> Result<()> {
        let mut buf = [0u8; 512];
        loop {
            match self.port.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => self.incoming.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        while let Some(pos) = self.incoming.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = self.incoming.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&raw).trim().to_string();
            self.handle_line(&line, events)?;
        }
        if self.last_status_request.elapsed() >= STATUS_INTERVAL {
            self.realtime(b'?')?;
            self.last_status_request = Instant::now();
        }
        self.pump()
    }

    fn home(&mut self) -> Result<()> {
        self.enqueue(["$H".to_string()]);
        Ok(())
    }

    fn unlock(&mut self) -> Result<()> {
        self.enqueue(["$X".to_string()]);
        Ok(())
    }

    fn jog(&mut self, dx: f64, dy: f64, feed: f64, keep_laser: bool) -> Result<()> {
        if keep_laser {
            // A plain G1 keeps the pointer lit (in laser mode GRBL fires
            // only while moving with G1).
            self.enqueue([
                "G91".to_string(),
                format!("G1 X{dx:.3} Y{dy:.3} F{feed:.0}"),
                "G90".to_string(),
            ]);
            return Ok(());
        }
        self.enqueue([format!("$J=G91 G21 X{dx:.3} Y{dy:.3} F{feed:.0}")]);
        Ok(())
    }

    fn run_job(&mut self, _name: &str, gcode: &str) -> Result<()> {
        if self.job.is_some() {
            return Err(crate::DriverError::Other("a job is already running".into()));
        }
        let lines: Vec<String> = gcode
            .lines()
            .map(|l| l.split(';').next().unwrap_or("").trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        self.job = Some(JobProgress {
            total: lines.len(),
            acked: 0,
        });
        self.status.progress = Some(0.0);
        self.enqueue(lines);
        Ok(())
    }

    fn pause(&mut self) -> Result<()> {
        self.realtime(b'!') // feed hold
    }

    fn resume(&mut self) -> Result<()> {
        self.realtime(b'~') // cycle start
    }

    fn stop(&mut self) -> Result<()> {
        // Soft reset: GRBL stops motion and turns the laser off at once.
        self.queue.clear();
        self.in_flight.clear();
        self.job = None;
        self.status.progress = None;
        self.realtime(0x18)
    }

    fn send(&mut self, line: &str) -> Result<()> {
        match line.trim() {
            "?" => self.realtime(b'?'),
            "!" => self.realtime(b'!'),
            "~" => self.realtime(b'~'),
            l => {
                self.enqueue([l.to_string()]);
                Ok(())
            }
        }
    }
}

/// The fields Beamistry uses from a GRBL 1.1 status report.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub state: String,
    pub mpos: Option<[f64; 3]>,
    pub wpos: Option<[f64; 3]>,
    pub wco: Option<[f64; 3]>,
}

/// Parses a status report like `<Idle|MPos:1.000,2.000,0.000|FS:0,0|WCO:0,0,0>`.
pub fn parse_report(line: &str) -> Option<Report> {
    let inner = line.strip_prefix('<')?.strip_suffix('>')?;
    let mut parts = inner.split('|');
    let state = parts.next()?.split(':').next()?.to_string();
    let xyz = |v: &str| {
        let n: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
        (n.len() >= 3).then(|| [n[0], n[1], n[2]])
    };
    let mut r = Report {
        state,
        mpos: None,
        wpos: None,
        wco: None,
    };
    for p in parts {
        if let Some(v) = p.strip_prefix("MPos:") {
            r.mpos = xyz(v);
        } else if let Some(v) = p.strip_prefix("WPos:") {
            r.wpos = xyz(v);
        } else if let Some(v) = p.strip_prefix("WCO:") {
            r.wco = xyz(v);
        }
    }
    Some(r)
}

/// A status report as machine status, position as reported.
pub fn parse_status(line: &str) -> Option<MachineStatus> {
    let r = parse_report(line)?;
    Some(MachineStatus {
        state: r.state,
        position: r.wpos.or(r.mpos),
        progress: None,
        homed: None,
        temps: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A fake serial port: records what we write, replays scripted replies.
    #[derive(Clone, Default)]
    struct FakePort {
        written: Arc<Mutex<Vec<u8>>>,
        replies: Arc<Mutex<VecDeque<u8>>>,
    }

    impl Read for FakePort {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let mut r = self.replies.lock().unwrap();
            let n = buf.len().min(r.len());
            for b in buf.iter_mut().take(n) {
                *b = r.pop_front().unwrap();
            }
            Ok(n)
        }
    }

    impl Write for FakePort {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl FakePort {
        fn reply(&self, s: &str) {
            self.replies.lock().unwrap().extend(s.bytes());
        }
        fn sent_lines(&self) -> Vec<String> {
            let w = self.written.lock().unwrap();
            String::from_utf8_lossy(&w)
                .split('\n')
                .map(|l| l.trim_matches('?').to_string())
                .filter(|l| !l.is_empty())
                .collect()
        }
    }

    #[test]
    fn parses_status_reports() {
        let s = parse_status("<Idle|MPos:1.500,-2.000,0.000|FS:0,0>").unwrap();
        assert_eq!(s.state, "Idle");
        assert_eq!(s.position, Some([1.5, -2.0, 0.0]));
        let r = parse_report("<Idle|MPos:10,20,0|FS:0,0|WCO:4,5,0>").unwrap();
        assert_eq!(r.wco, Some([4.0, 5.0, 0.0]));
        let s = parse_status("<Hold:0|WPos:0,0,0>").unwrap();
        assert_eq!(s.state, "Hold");
        assert!(parse_status("ok").is_none());
    }

    #[test]
    fn streams_within_buffer_and_finishes_job() {
        let port = FakePort::default();
        let mut g = Grbl::with_port(Box::new(port.clone()));
        let line = format!("G1 X{} Y0", "1".repeat(40)); // ~47 bytes
        let job: String = (0..5).map(|_| format!("{line}\n")).collect();
        g.run_job("t", &job).unwrap();
        let mut ev = Vec::new();
        g.poll(&mut ev).unwrap();
        // 127-byte buffer holds only two ~48-byte lines.
        assert_eq!(port.sent_lines().len(), 2);
        for _ in 0..5 {
            port.reply("ok\r\n");
            g.poll(&mut ev).unwrap();
        }
        assert_eq!(port.sent_lines().len(), 5);
        assert!(ev.iter().any(|e| matches!(e, Event::JobFinished)));
    }

    #[test]
    fn error_during_job_stops_with_soft_reset() {
        let port = FakePort::default();
        let mut g = Grbl::with_port(Box::new(port.clone()));
        g.run_job("t", "G1 X1\nG1 X2\nG1 X3\n").unwrap();
        let mut ev = Vec::new();
        g.poll(&mut ev).unwrap();
        port.reply("error:20\r\n");
        g.poll(&mut ev).unwrap();
        assert!(port.written.lock().unwrap().contains(&0x18));
        assert!(g.job.is_none());
    }

    #[test]
    fn comments_are_not_sent() {
        let port = FakePort::default();
        let mut g = Grbl::with_port(Box::new(port.clone()));
        g.run_job("t", "; header\nG21 ; mm\n\nM5\n").unwrap();
        g.poll(&mut Vec::new()).unwrap();
        assert_eq!(port.sent_lines(), vec!["G21", "M5"]);
    }

    #[test]
    fn position_is_in_work_coordinates() {
        let port = FakePort::default();
        let mut g = Grbl::with_port(Box::new(port.clone()));
        let mut ev = Vec::new();
        port.reply("<Idle|MPos:10.000,20.000,0.000|FS:0,0|WCO:4.000,5.000,0.000>\r\n");
        g.poll(&mut ev).unwrap();
        assert_eq!(g.status.position, Some([6.0, 15.0, 0.0]));
        // Later reports without WCO keep using the last one.
        port.reply("<Idle|MPos:11.000,20.000,0.000|FS:0,0>\r\n");
        g.poll(&mut ev).unwrap();
        assert_eq!(g.status.position, Some([7.0, 15.0, 0.0]));
    }
}
