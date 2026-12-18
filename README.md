<p align="center">
  <img src="docs/hero.jpg" alt="Beamistry: laser design and control for Klipper machines" width="100%">
</p>

<p align="center">
  <a href="https://github.com/MCervi42/Beamistry/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/MCervi42/Beamistry?include_prereleases&label=release&color=ff7a1a&style=for-the-badge"></a>
  <a href="https://github.com/MCervi42/Beamistry/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/MCervi42/Beamistry/total?color=2b2f37&style=for-the-badge"></a>
  <a href="LICENSE"><img alt="Licence: AGPL-3.0-or-later" src="https://img.shields.io/badge/licence-AGPL--3.0-2b2f37?style=for-the-badge"></a>
  <img alt="macOS, Windows, Linux" src="https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-2b2f37?style=for-the-badge">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-2b2f37?style=for-the-badge&logo=rust">
</p>

<p align="center">
  <b><a href="https://github.com/MCervi42/Beamistry/releases/latest">⬇ Download</a></b> &nbsp;·&nbsp;
  <a href="https://mcervi42.github.io/Beamistry/">Website</a> &nbsp;·&nbsp;
  <a href="#-highlights">Highlights</a> &nbsp;·&nbsp;
  <a href="#-the-five-steps">How it works</a> &nbsp;·&nbsp;
  <a href="#-from-your-phone">Phone control</a> &nbsp;·&nbsp;
  <a href="#-every-feature">Every feature</a> &nbsp;·&nbsp;
  <a href="#klipper-if-something-goes-wrong">Troubleshooting</a> &nbsp;·&nbsp;
  <a href="https://github.com/MCervi42/Beamistry/issues">Ideas &amp; problems</a>
</p>

> [!WARNING]
> **Laser safety first.** Wear glasses rated for your laser's wavelength,
> never leave a running laser, and start at low power. Beamistry is free
> software, given as it is, without any warranty.
>
> **Not everything is tested yet.** The core (design, layers, preview, G-code,
> machine control, Klipper setup) runs on real printers, but some features
> haven't been tried on every machine yet: phone control, continuing an
> interrupted job, and some Klipper setups. If something goes wrong or looks
> odd, please [open an issue](https://github.com/MCervi42/Beamistry/issues)
> with what you did, your Beamistry version and Klipper's log, or, if you
> can, [propose the full fix as a pull request](https://github.com/MCervi42/Beamistry/pulls).

## ✦ Highlights

<table>
<tr>
<td width="50%" valign="top">

### 🔧 Sets up the laser in Klipper
The assistant finds the printer on your network, reads its config, asks how
the laser is wired, writes the config with backups and one-click undo, and
restarts Klipper. Old backups are tidied up for you.

</td>
<td width="50%" valign="top">

### 🛡️ Safety lives in the firmware
The laser turns off on any error, if the computer stops answering, when the
door opens, or when a flame or heat sensor trips, even if Beamistry has lost
the connection.

</td>
</tr>
<tr>
<td valign="top">

### 🔁 Swappable heads, first class
Hermit Crab and other manual swaps that share pins: one click (or a macro on
the printer's screen) switches Klipper between printer mode and laser mode.

</td>
<td valign="top">

### 📱 Run it from your phone
Design on the computer, walk to the machine, scan a QR code: tap the bed to
send the laser anywhere, place and frame the job, change layers, start and
stop from your phone. No app to install.

</td>
</tr>
<tr>
<td valign="top">

### 🎯 Click the job to line it up
Click a corner or the middle of any shape on the bed: send the laser there
with the pointer on, or move the job so that point lands on a mark on your
material.

</td>
<td valign="top">

### 💾 Jobs survive interruptions
Closing the app doesn't stop a job, and a job cut short by a power cut or an
error can carry on from where it stopped.

</td>
</tr>
</table>

## ◆ The five steps

Machine › Material › Design › Prepare › Run. Each step shows its status in
the bar at the top, so you always know what's left.

<p align="center"><img src="docs/workflow.jpg" alt="Machine, Material, Design, Prepare, Run" width="100%"></p>

## ◆ From your phone

<p align="center"><img src="docs/phone.jpg" alt="Phone control: the page on two phones" width="100%"></p>

Tools › **Phone control** serves a page on your network with its own secret
key. Scan the QR code with the phone's camera; the phone needs only a
browser. Five tabs:

- **Job:** progress and time left, pause, stop, job speed (50–150 %) while it
  runs, the ready lights, the checklist and Start. A beep, a buzz and a big
  tick when the job is done.
- **Move:** home, jog (hold an arrow to keep going), Z with its own step,
  focus, the pointer at a few powers, motors off.
- **Place:** the bed with the job on it. Tap a point of the job or any spot
  to send the laser there (pointer on or off), move the job so that point is
  at the laser, or put the job there. Pick which point of the job is placed,
  use saved spots, nudge the job, frame the box, the outline or the material.
- **Layers:** turn layers on or off, change power, speed and passes.
- **More:** fans, lights and air assist, macros, temperatures, laser or
  printer mode, messages, emergency stop.

Add the page to the home screen and it opens full screen like an app, key
included. The screen stays on while the page is open, where the browser
allows it.

## ◆ A closer look

| | |
| --- | --- |
| ![Design](docs/screens/3-design.png) | ![Job preview by laser power, with the G-code](docs/screens/41b-preview-power.png) |
| **Design:** draw, import, arrange, matrix and nest parts, layers with their own settings | **Preview:** play the job, colour by power, the G-code at each move |
| ![Clicking a corner of the job](docs/screens/54-point-menu.png) | ![Placing the job at the laser](docs/screens/55-place-at-laser.png) |
| **Bed points:** click a corner for quick actions at the machine | **Placing:** as drawn, at the laser, on the bed, or an exact point |
| ![Machine panel attached to the side](docs/screens/53-dock-attached.png) | ![Klipper setup review](docs/screens/1b-klipper-review.png) |
| **Machine panel:** floating or attached to the side (press J) | **Klipper setup:** every change shown before it's installed |
| ![Folding cardboard boxes](docs/screens/39b-folding-box.png) | ![Phone control window with its QR code](docs/screens/50-phone-control.png) |
| **Make:** folding boxes, trays, foam inserts, gears, QR codes | **Phone control:** one QR code, a secret key |
| ![A setting explained where it is used](docs/screens/61-explained-offset.png) | ![Settings explained](docs/screens/63-settings-explained.png) |
| **Explanations:** point at a setting to see what it does | **Settings explained:** every setting with a picture |

<p align="center">More screenshots in <a href="docs/screens/"><code>docs/screens/</code></a>.</p>

> **Formerly OpenLaser.** Beamistry was called OpenLaser up to version 0.2.4.
> Your machines, materials, history and projects carry over on first start,
> and printers set up with OpenLaser keep working: on the printer the config
> keeps its file name, `openlaser.cfg`.

## ✦ Every feature

Click a section to open it.

<details>
<summary><b>🔧 Machine</b></summary>

- **Finds your printer** on the local network (Moonraker announcements, the
  usual names like `mainsailos.local`, and a quick scan), or type the address.
- **Klipper setup assistant, step by step:** reads pins in use, tools, fans
  and pause macros; then how the laser head is fitted, its wiring, focus and
  safety, one short page each; checks the answers; installs with a backup;
  and ends with the calibrations worth doing before the first job. Uses `[pwm_tool]` so power keeps up with engraving, with a safety
  timeout. Inverted lasers, and a spare output that powers the laser supply
  only during jobs, are supported.
- **Swappable heads that share pins:** printer mode and laser mode, switched
  from the Device page, the Machine panel or Tools, or from the printer's own
  screen: the `OPENLASER_PRINTER_MODE` and `OPENLASER_LASER_MODE` macros ask
  Beamistry (while it's connected) to switch. A failed restart is rolled
  back, and `SAVE_CONFIG` is blocked in laser mode
  so saved values aren't lost. The mode is read from the printer's files, so
  it shows even while Klipper is stopped.
- **Clean laser mode:** laser mode can keep only the boards, motors, drivers
  and your macros, turning off everything that's only for printing (extruder,
  fans, bed mesh, levelling, filament sensors). The heated bed is a separate
  question: keep it or turn it off in laser mode.
- **Z homing in laser mode:** as in printer mode, an endstop on the frame,
  an inductive sensor (or any switch) on the laser head that becomes Klipper's
  probe (so it also levels the gantry and makes meshes), or a BLTouch. Z
  homes with the probe, not the laser, over the middle of the bed.
- **Repair config files:** one button fixes what older versions got wrong
  and keeps everything else.
- **Several machines:** add, edit, delete and switch. Klipper only (through
  Moonraker), so everything can use Klipper's own safety and macros.
- **Real coordinates:** the work area can start below 0 (a head that goes
  past the endstop, Klipper's `position_min`); it's read from the printer.
- **Laser test** (Device page or Tools): fire a dot for a set time, burn a
  short line, or turn on a pointer at a tiny power (from 0.1 %) that stays on
  while you jog and switches itself off; the G-code is shown before it's sent.
- **Bed and axes guide:** done once. With the laser's faint dot (it stays on
  while you move) you find how far each axis really goes, past Klipper's
  limits if needed, then the bed's four corners. Beamistry writes the laser's
  own coordinates to Klipper: X 0 Y 0 on the bed's front-left corner, the
  whole travel usable, the area outside the bed below 0 (shaded on the
  canvas). Without a laser mode it uses the corners as the work area. Home X
  and Home Y are a click away if the head runs into an end; once the axis
  ends are measured they stop the moves while you find the corners. Every
  point can be typed in instead of driven to, and if you know the bed's size,
  one corner is enough: Beamistry works out the other three.
- **Framing at your speed,** with the pointer or with the laser off.
- **Phone control:** Tools › Phone control serves a page on your network.
  Scan the QR code with your phone and, at the machine, home, move, use the
  pointer, focus, frame, tap the bed to send the laser to any point of the
  job, place and nudge the job, change layer power, speed and passes, set fans
  and lights, tick the checklist, start, pause, change the job speed and stop,
  run macros and switch modes. The design is still
  made on the computer, and Beamistry has to stay open. The address carries
  a secret key; allow Beamistry through the firewall if the page won't open.
- **Jobs survive the app closing:** the job runs from the printer's own copy,
  so closing Beamistry (or a crash) doesn't stop it; when Beamistry opens
  again it picks the running job up. If a job is interrupted (power cut,
  Klipper error, stopped by mistake), Prepare and Run offer to continue it
  from where it stopped: Beamistry runs the job's start, moves there with the
  laser off and carries on, a few moves early so nothing is missed.
- **Power by direction:** diode lasers with a rectangular spot cut deeper
  along one axis. A test (a square at each power) finds what each direction
  needs; jobs then lower the power on the stronger direction, smoothly for
  curves and diagonals (Tools › Power by direction, or Settings › Machine).
- **Start and end of every job:** your own steps for each machine, built from
  cards like macros (moves, devices, waits, messages, Klipper macros, typed
  G-code).
- **Device page:** state, temperatures, homing, the printer's own macros,
  fans, lights, air assist and exhaust, console, camera, firmware restart,
  emergency stop, and a link to Mainsail or Fluidd.

</details>

<details>
<summary><b>🪵 Material</b></summary>

- **Your materials, your operations:** each material has as many operations
  as you like (Cut, Score, Engrave, Polish, Photo…), each with power, speed,
  passes, interval, kerf, focus offset, air and devices at set levels, and
  the settings that used to live only in Design: fill angle, cross-hatch,
  direction, overscan, line width, tabs, lead-in and overcut.
- **Extra passes you name yourself:** add as many passes after an operation
  as you like (a clean-up, an outline, a polish…), each with its own mode,
  power, speed, angle, cross-hatch, focus and air.
- Edit inline in Design, then Save, Revert or Save as new. Import and export
  as `.beammat` (older `.olmat` files open too).

</details>

<details>
<summary><b>✏️ Design</b></summary>

- **Canvas:** select, move, scale (free or proportional), rotate, flip,
  group, cut, copy and paste (right-click too), undo; rulers, guides,
  snapping, four bed looks.
- **Sums in number boxes:** type `90-20.3`, `3*25+2` or `(200-10)/4` in any
  size, position or setting box.
- **Import** SVG, DXF (with blocks and layer colours), HPGL/PLT, G-code
  toolpaths, STL parts (outline from above or a cross-section at a height),
  Gerber and drill files, and images, or drop files on the window. A whole
  Gerber set is sorted into copper, outline, drills and silkscreen by itself.
  **Text** with any font (type to search) or a single-line font for fast
  scoring.
- **Drawing tools:** rectangle (editable corner radius), ellipse, polygon and
  star, line and polyline, text, point editing, and a measuring tool.
- **Layer colours** in the Layers panel: pick one to draw on it or move the
  selection to it.
- **Rectangles as in CAD:** width, height and corner radius stay editable
  after drawing; the radius stays the same when you resize.
- **Layers** in Line mode (cutting, scoring) or Fill mode (engraving), each
  shown as a picture when you choose; follow-up passes for clean-up,
  outlines and polishing.
- **Images:** dithering (Floyd–Steinberg, Jarvis, Stucki, Atkinson,
  ordered), grayscale or threshold, brightness, contrast, gamma, and a view of
  how it will burn.
- **Tools:** edit points, weld / subtract / intersect / exclude, offset,
  align and distribute, a matrix of copies (3 × 3, 10 × 2, or as many as
  fit), arranging parts on the material with copies of each or as many as
  fit, image tracing.
- **Cuts that fit:** kerf compensation, inner holes first, tabs, lead-ins,
  overcut.
- **Line width:** a Line layer can burn a thick line (lines side by side, on
  the outline, outside or inside it): a bold outline of each letter of a
  text instead of a fill.
- **Make menu:**
  - finger-jointed **boxes and storage** in seven styles (box, open box,
    drawer, cubby, tray with dividers, dividers, bins);
  - **folding cardboard boxes** from one piece: shipping box, tuck-end box
    (window, finger notch), mailer box without glue, tray with lid, sleeve;
    folds scored or perforated;
  - layered **foam inserts** for cases;
  - the cardboard box and foam insert are also straight in the Make menu;
  - gears, living hinges, shapes, QR codes, barcodes, serial labels;
  - test pieces: kerf test with calculator, press-fit comb, scale ruler.
- **Problems before they cost material:** shapes off the bed, open shapes on
  Fill layers, duplicates, stray bits, missing fonts, risky settings. Click
  one to zoom to it.
- **PCB mode:** Gerber copper, outline, drills and silkscreen to laser
  layers for paint-resist boards. Try `examples/pcb/`.

</details>

<details>
<summary><b>▶️ Job preview</b></summary>

Press **P** (or Preview) to play the job exactly as the machine will run it.
Beamistry writes the G-code and runs it through a simulator that follows
Klipper's planner: acceleration (from the printer's `max_accel`), slowing
for corners, laser power from the S values, air assist, fans and other
devices.

- **Colour by** layer, laser power (PWM), set speed, real speed, move type
  (laser on, laser off for overscan, travel, focus moves), air assist, or
  time. The legend says what each colour means and how much of the job each
  layer or move type takes; click a row to hide it.
- **Timeline:** play, pause and speed (1× to 1000×), drag to any moment, the
  layers as coloured bands, and marks where devices or air assist switch.
- **Head card:** position, laser on or off with power and S value, real and
  set speed, the layer, air assist and every device's level.
- **G-code:** the lines around the current move; click one to jump there.
- **Totals:** time with acceleration, laser-on time and length, travel,
  how often the laser switches on.
- While a job runs, the preview follows the printer.
- Keys: Space plays or pauses, ← / → step a move (Shift: 5 s), Home / End.

</details>

<details>
<summary><b>🎯 Prepare and run</b></summary>

- **Design at the computer, Prepare at the machine:** Design walks you
  through importing, sizing and placing on the bed, then material and layers;
  Prepare through homing, placing the material, checking the position,
  focus and Start.
- **Machine controls everywhere:** one panel on Design, Prepare and Run
  (J), floating over the canvas or attached to either side, with X, Y and Z moves, the pointer, homing, devices,
  macros and how ready the job is. **Motors off** to move the head by hand,
  safely: nothing moves until it's homed again.
- **Status lights** (connection, homed, fits the bed, laser output, framed,
  checklist) and a checklist that unlocks Start; the checklist and safety
  reminders can be turned off. The printer's printing macros (extruder,
  filament, heaters) are hidden from the macro buttons.
- **Placement in four ways:** as drawn, at the laser (with the pointer),
  in a corner or the middle of the bed or material, or at an exact point or
  saved spot; frame the box or the real outline; a step-by-step guide.
- **Click the job on the bed:** corners, edge middles and centres of every
  shape (and sharp corners of outlines) light up under the mouse. Click one
  to send the laser there with the pointer on, move the job so that point
  is at the laser, frame that shape, save the spot or mark the material.
- **Focus:** automatic Z for the material thickness, focus calibration
  (height ladder, or the slope test for lasers without Z), and probing the
  material with a probe on the head.
- **Run:** progress and time left, pause that keeps the laser off, a big
  Stop (Esc), and a camera view. Job history with laser time, as CSV.
- **G-code, SVG and DXF export**, or send the job to the printer to start
  later.

</details>

<details>
<summary><b>⚙️ Everywhere</b></summary>

- **Settings for how you work:** arrow-key and paste distances, undo
  steps, snapping, wheel zoom speed and direction, tooltip delay, where the
  machine panel sits, reconnecting, the pointer's time-out, how far back an
  interrupted job restarts, how many config backups to keep, and a separate
  Updates section.
- **Settings that stay:** saved within a second of any change to
  `settings.json`, written safely with a backup; a value that can't be read
  resets on its own, never the whole file.
- **Projects** (`.beamistry`) keep the design, material, machine, placement,
  view and notes. Older `.openlaser` and `.olp` files open.
- **Updates from inside the app** (Settings › Updates), checked against the
  release's SHA-256 list; daily checks, test versions and skipping a version
  are up to you.
- **A guided tour** on first start (ten short stops), and again any time
  from Help › Take the tour or Settings › General; safety notes to read once.
- **Every setting explained, with a picture:** rest the pointer on a setting
  (or the small i beside its name) and a card shows what it does, with a
  small moving drawing: power, speed, passes, fill angle, overscan, kerf,
  tabs, lead-ins, image modes, focus, offsets and more. Help › Settings
  explained has them all in one place, with search.
- **Clear settings:** sections with icons, settings in rounded groups, the
  long calibration list folded away until you need it.
- **Languages:** English, Russian and Chinese (simplified). Long texts are
  checked at small window sizes in every language.
- **Looks:** seven themes, any accent colour, interface size and density, a
  quiet boot screen, and gentle page transitions (all can be turned off).

</details>

## Download

Builds are on the [Releases page](https://github.com/MCervi42/Beamistry/releases):

- **macOS** (Apple silicon and Intel, macOS 11 or later): open the `.dmg` and
  drag Beamistry to Applications. It isn't notarized by Apple yet: the first
  time, right-click it and choose **Open** (or allow it under System
  Settings › Privacy & Security).
- **Windows** (64-bit): run the `.exe`, no installer needed. If SmartScreen
  warns, choose **More info › Run anyway**.
- **Linux** (64-bit): unpack the `.tar.gz` and run `Beamistry/beamistry`.

The app can update itself from Settings › Updates.

## Klipper: if something goes wrong

- **"Option 'z_offset' in section 'probe' must be specified"**, or saved
  values like PID or the bed mesh are gone: versions before 0.2.2 hid the
  `SAVE_CONFIG` block in laser mode. Press **Repair config files** (Device
  page › Head, or in the setup assistant when Klipper can't load its config).
- **"Option 'maximum_mcu_duration' … must have maximum of 3.0"**: versions
  before 0.2.3 wrote 5 s. **Repair config files** sets 2 s.
- **"ADC out of range" / "Sensor 'extruder' … not in range"**: with a
  swappable head this is normal in printer mode while the laser head is
  fitted. Switch to laser mode (Device page › Head).
- **"Option 'serial' in section 'mcu' must be specified"**: `printer.cfg`
  was replaced by another file. `openlaser.cfg` only *adds* the laser; never
  use it instead of `printer.cfg`.
- **Restoring:** backups live in one folder, `beamistry-backups/`, in the
  printer's config folder: one subfolder per change (named by date and what
  it was for: the laser setup, a repair, saving the laser position…), and
  `original/` with your config from before Beamistry changed anything, kept
  for good. Of the rest, the newest 10 are kept (change it, or delete
  backups, on the Device page). The Device page and the setup assistant list
  them; Restore puts all files of that moment back and restarts Klipper.
- **Mode switches leave nothing behind:** switching back undoes a switch
  exactly, so a switch keeps a copy only while it runs, to put things back
  if Klipper doesn't start. Loose `*.openlaser-backup-*` files from older
  versions are tidied into the folder the next time Beamistry connects
  (identical ones merged).

All repairs back up first, keep the current mode, and restart Klipper.

## Machine setup

**Wear laser safety glasses rated for your laser's wavelength.** For a first
run, use low power (5–10 %), raise the laser well above focus, and stay at
the machine.

- **Klipper:** Machine › Add a Klipper machine. The assistant does the rest
  and shows every change before installing.

## Build from source

Install Rust from [rustup.rs](https://rustup.rs); on macOS also the Xcode
Command Line Tools (`xcode-select --install`); on Linux
`sudo apt install libudev-dev libxkbcommon-dev libgtk-3-dev`.

```sh
cargo run -p beamistry --release                         # the desktop app
cargo test --workspace                                   # all tests
cargo test -p beamistry -- --ignored --test-threads=1    # UI tests, screenshots, text-fit check
```

The text-fit check (`stress`) renders every page in Russian and English at
the smallest window sizes and lists any text that is cut off.

Command line:

```sh
cargo run -p beamistry-cli -- info examples/test-card.svg
cargo run -p beamistry-cli -- convert examples/test-card.svg -o card.gcode --power 15
cargo run -p beamistry-cli -- test-grid -o grid.olp
```

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| V / R / E / T / N | Select / Rectangle / Ellipse / Text / Edit points |
| P | Job preview (Space plays, ← / → step) |
| F | Zoom to fit |
| Arrows (Shift: 10 mm) | Nudge the selection 1 mm |
| ⌘Z / ⇧⌘Z | Undo / redo |
| ⌘C / ⌘X / ⌘V | Copy / cut / paste shapes |
| ⌘D | Duplicate |
| ⌘G / ⇧⌘G | Group / ungroup |
| Delete | Delete the selection |
| ⌘I / ⌘E | Import / export G-code |
| ⌘O / ⌘S | Open / save project |
| Esc | Stop the job |

Ctrl instead of ⌘ on Windows and Linux. Text fields use the system clipboard
as usual; single-key tools are off while you type. Mouse: the wheel zooms,
trackpads pan and pinch, middle or right drag pans (or Space and drag).

## Project layout

| Crate | Job |
| --- | --- |
| `crates/core` | Geometry, document, layers, images, undo, machine profiles, projects, Make generators |
| `crates/import` | SVG, DXF and image import |
| `crates/plan` | Toolpaths: lines, fills, image rasters, ordering, framing, time |
| `crates/gcode` | G-code for Klipper |
| `crates/drivers` | Moonraker on a background thread; Klipper install, modes, repair |
| `crates/klipper` | Klipper assistant: analyse a config, check answers, write the laser config |
| `crates/pcb` | PCB mode: Gerber and Excellon to laser layers |
| `crates/app` | The desktop app (egui + wgpu), and the phone page it serves |
| `crates/cli` | Command-line tool |

Units in the core are millimetres with Y up. All logic lives in the core
crates; the app draws and sends commands.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Testing on your machine, material
settings that work for you, translations and docs are as welcome as code.

## License

**AGPL-3.0-or-later.** See [LICENSE](LICENSE).

In short: you may use, study, change and share Beamistry, also commercially,
as long as everything you build from it stays open under the same licence:

- If you distribute Beamistry or anything based on it (a fork, a product
  that includes it, a rebranded version), you must give its users the full
  source code under the AGPL.
- If people use a modified version over a network (a web service, a cloud
  version), you must offer them its source too.
- Plugins, modules and add-ons that run inside Beamistry or link to its code
  are part of it and must be released under the AGPL (or a compatible
  licence).

The name "Beamistry" and the logo are not covered by the licence: forks must
use their own name.

Dependency licences are checked by `cargo deny` (see `deny.toml`).
