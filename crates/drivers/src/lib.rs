// SPDX-License-Identifier: AGPL-3.0-or-later
//! Machine connections.
//!
//! Each driver implements [`Machine`]. [`MachineHandle`] runs one driver on a
//! background thread: the UI sends [`Command`]s and receives [`Event`]s, so a
//! slow network never freezes the interface. Beamistry drives Klipper
//! through Moonraker.

use beamistry_core::Connection;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

pub mod discover;
pub mod moonraker;
pub mod setup;

/// What the machine is doing, as reported by its firmware.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MachineStatus {
    /// Firmware state word, e.g. "Idle", "Run", "Hold", "Alarm", "printing".
    pub state: String,
    /// Tool position in mm, when known.
    pub position: Option<[f64; 3]>,
    /// Job progress, 0.0 to 1.0, when a job is running.
    pub progress: Option<f64>,
    /// Homed axes, e.g. "xyz", when the firmware reports them (Klipper).
    pub homed: Option<String>,
    /// Heaters and temperature sensors (Klipper).
    pub temps: Vec<Temperature>,
    /// The job file being run, and how far into it the printer has read.
    pub job_file: Option<JobFile>,
}

/// A job file on the printer and the position read so far, so a job that
/// was interrupted can continue from there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobFile {
    /// Path under the printer's G-code folder.
    pub path: String,
    /// Bytes read (Klipper reads a little ahead of the moves).
    pub position: u64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Temperature {
    /// Klipper object name, e.g. `extruder`, `heater_bed`.
    pub name: String,
    pub actual: f64,
    /// Target, for heaters (`None` for plain sensors).
    pub target: Option<f64>,
}

/// Requests from the UI to the machine thread.
#[derive(Debug, Clone)]
pub enum Command {
    Connect(Connection),
    Disconnect,
    Home,
    /// Relative move, with the laser off unless `keep_laser` (the
    /// low-power pointer stays on while finding points).
    Jog {
        dx: f64,
        dy: f64,
        feed: f64,
        keep_laser: bool,
    },
    /// Run a G-code program. `name` is used for the uploaded file on Klipper.
    RunJob {
        name: String,
        gcode: String,
    },
    Pause,
    Resume,
    /// Stop the job and turn the laser off.
    Stop,
    /// Send one raw line from the console.
    Send(String),
    /// Run a few lines of G-code outside a job, e.g. framing.
    RunLines(String),
    /// Halt the firmware at once (Klipper M112). Needs a firmware restart after.
    EmergencyStop,
    /// Runs a job file again from a byte position: moves there with the
    /// laser off, sets the laser as it was, and carries on. `back_lines`
    /// starts that many moves earlier, as Klipper reads ahead.
    ContinueJob {
        file: String,
        position: u64,
        back_lines: usize,
    },
    /// Restart the firmware (Klipper FIRMWARE_RESTART).
    FirmwareRestart,
}

/// Reports from the machine thread to the UI.
#[derive(Debug, Clone)]
pub enum Event {
    Connected {
        description: String,
    },
    Disconnected {
        reason: Option<String>,
    },
    Status(MachineStatus),
    /// The printer's own macros (Klipper), for the Device page.
    Macros(Vec<String>),
    /// Beamistry's own macros on the printer (OPENLASER_*), upper case:
    /// tells which version of the laser config is installed.
    LaserMacros(Vec<String>),
    /// A mode button on the printer asked for printer mode (false) or
    /// laser mode (true).
    SwitchRequest(bool),
    /// Printer macros that are about printing (extruder, filament,
    /// heaters): hidden in the laser's macro buttons.
    PrintingMacros(Vec<String>),
    /// A swappable head's mode from the printer's files: `Some(true)` in
    /// laser mode, `Some(false)` in printer mode, `None` if the printer
    /// has no Beamistry mode file. Read even while Klipper is stopped.
    HeadMode(Option<bool>),
    /// Where the head can go: X min, Y min, X max, Y max (Klipper).
    AxisLimits([f64; 4]),
    /// A line for the console.
    Log(String),
    JobFinished,
    /// The job ended without finishing (cancelled, error): the state word.
    JobEnded(String),
    /// A job was already running (or paused) on the printer when
    /// connecting: Beamistry took it over. `true` if paused.
    JobFound(bool),
    Error(String),
}

#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("network: {0}")]
    Http(#[from] ureq::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, DriverError>;

/// One connected machine.
pub trait Machine: Send {
    /// Called about every 20 ms: read replies, keep streaming, report status.
    fn poll(&mut self, events: &mut Vec<Event>) -> Result<()>;
    fn home(&mut self) -> Result<()>;
    fn jog(&mut self, dx: f64, dy: f64, feed: f64, keep_laser: bool) -> Result<()>;
    fn run_job(&mut self, name: &str, gcode: &str) -> Result<()>;
    fn pause(&mut self) -> Result<()>;
    fn resume(&mut self) -> Result<()>;
    /// Must always turn the laser off.
    fn stop(&mut self) -> Result<()>;

    /// Lets go of the machine (disconnecting, or the app closing). A job
    /// the machine runs on its own keeps running; otherwise the laser is
    /// turned off.
    fn release(&mut self) -> Result<()> {
        self.stop()
    }

    /// See [`Command::ContinueJob`].
    fn continue_job(&mut self, _file: &str, _position: u64, _back_lines: usize) -> Result<()> {
        Err(DriverError::Other(
            "this machine can't continue a job".into(),
        ))
    }
    fn send(&mut self, line: &str) -> Result<()>;

    /// Halts the firmware at once. The default sends a stop.
    fn emergency_stop(&mut self) -> Result<()> {
        self.stop()
    }

    fn firmware_restart(&mut self) -> Result<()> {
        Err(DriverError::Other(
            "this machine can't restart its firmware from here".into(),
        ))
    }

    /// Runs several lines outside a job. Comments and blank lines are skipped.
    fn run_lines(&mut self, gcode: &str) -> Result<()> {
        for line in gcode.lines() {
            let line = line.split(';').next().unwrap_or("").trim();
            if !line.is_empty() {
                self.send(line)?;
            }
        }
        Ok(())
    }
}

/// Opens a connection of the given kind.
pub fn connect(conn: &Connection) -> Result<(Box<dyn Machine>, String)> {
    match conn {
        Connection::Moonraker { url } => {
            let (m, info) = moonraker::Moonraker::connect(url)?;
            Ok((Box::new(m), info))
        }
    }
}

/// The UI's side of the machine thread.
pub struct MachineHandle {
    tx: Sender<Command>,
    rx: Receiver<Event>,
}

impl MachineHandle {
    /// Starts the machine thread. `wake` is called whenever new events are
    /// waiting, so the UI can repaint.
    pub fn spawn(wake: impl Fn() + Send + 'static) -> Self {
        let (tx, cmd_rx) = mpsc::channel::<Command>();
        let (ev_tx, rx) = mpsc::channel::<Event>();
        thread::Builder::new()
            .name("beamistry-machine".into())
            .spawn(move || machine_thread(cmd_rx, ev_tx, wake))
            .expect("could not start machine thread");
        Self { tx, rx }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// Events received since the last call.
    pub fn drain(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }
}

/// How long polling may fail before the connection counts as lost: long
/// enough for Klipper to restart.
const DROP_AFTER: Duration = Duration::from_secs(45);

fn machine_thread(rx: Receiver<Command>, tx: Sender<Event>, wake: impl Fn()) {
    let mut machine: Option<Box<dyn Machine>> = None;
    let mut events = Vec::new();
    // A restart (install, mode switch) makes Moonraker answer with errors
    // for a while: the connection only drops after this long of them.
    let mut failing_since: Option<Instant> = None;
    loop {
        // Handle every waiting command, then poll the machine.
        loop {
            let cmd = match rx.try_recv() {
                Ok(c) => c,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // The app is closing: a running job carries on.
                    if let Some(m) = machine.as_mut() {
                        let _ = m.release();
                    }
                    return;
                }
            };
            handle(cmd, &mut machine, &mut events);
        }
        if let Some(m) = machine.as_mut() {
            match m.poll(&mut events) {
                Ok(()) => {
                    if failing_since.take().is_some() {
                        events.push(Event::Log("Connection back".into()));
                    }
                }
                Err(e) => {
                    let since = *failing_since.get_or_insert_with(|| {
                        events.push(Event::Log(format!("Connection trouble, retrying: {e}")));
                        Instant::now()
                    });
                    if since.elapsed() > DROP_AFTER {
                        machine = None;
                        failing_since = None;
                        events.push(Event::Disconnected {
                            reason: Some(e.to_string()),
                        });
                    }
                }
            }
        } else {
            failing_since = None;
        }
        if !events.is_empty() {
            for e in events.drain(..) {
                let _ = tx.send(e);
            }
            wake();
        }
        let started = Instant::now();
        // Short sleep while connected keeps status fresh.
        let nap = if machine.is_some() { 5 } else { 50 };
        while started.elapsed() < Duration::from_millis(nap) {
            thread::sleep(Duration::from_millis(1));
        }
    }
}

fn handle(cmd: Command, machine: &mut Option<Box<dyn Machine>>, events: &mut Vec<Event>) {
    match cmd {
        Command::Connect(conn) => {
            if let Some(mut m) = machine.take() {
                let _ = m.release();
            }
            match connect(&conn) {
                Ok((m, description)) => {
                    *machine = Some(m);
                    events.push(Event::Connected { description });
                }
                Err(e) => events.push(Event::Error(format!("Could not connect: {e}"))),
            }
        }
        Command::Disconnect => {
            if let Some(mut m) = machine.take() {
                let _ = m.release();
            }
            events.push(Event::Disconnected { reason: None });
        }
        other => {
            let Some(m) = machine.as_mut() else {
                events.push(Event::Error("Not connected".into()));
                return;
            };
            let result = match other {
                Command::Home => m.home(),
                Command::Jog {
                    dx,
                    dy,
                    feed,
                    keep_laser,
                } => m.jog(dx, dy, feed, keep_laser),
                Command::RunJob { name, gcode } => m.run_job(&name, &gcode),
                Command::Pause => m.pause(),
                Command::Resume => m.resume(),
                Command::Stop => m.stop(),
                Command::Send(line) => {
                    events.push(Event::Log(format!("> {line}")));
                    m.send(&line)
                }
                Command::RunLines(g) => m.run_lines(&g),
                Command::EmergencyStop => m.emergency_stop(),
                Command::FirmwareRestart => m.firmware_restart(),
                Command::ContinueJob {
                    file,
                    position,
                    back_lines,
                } => m.continue_job(&file, position, back_lines),
                Command::Connect(_) | Command::Disconnect => Ok(()),
            };
            if let Err(e) = result {
                events.push(Event::Error(e.to_string()));
            }
        }
    }
}
