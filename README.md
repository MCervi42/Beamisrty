# OpenLaser

Laser design and control software built for **Klipper** machines: 3D
printers with a laser head, toolchangers (including manual head swaps) and
Klipper-driven lasers. It writes and installs the Klipper config for you,
keeps the safety in the firmware, and runs jobs through Moonraker. **GRBL**
lasers are supported too, over USB.

Free and open source, written in Rust, licensed GPL-3.0-or-later. It will
always be free.

Developed by [MCervi42](https://github.com/MCervi42) ·
[Releases](https://github.com/MCervi42/OpenLaser/releases) ·
[Report a problem or suggest an idea](https://github.com/MCervi42/OpenLaser/issues)

![OpenLaser boot screen](docs/screens/0b-splash-ready.png)

![OpenLaser prepare step](docs/screenshot.png)

More screens in [`docs/screens/`](docs/screens/).

> **Status: early development.** The basics work: design, layers, preview,
> G-code export and machine control. Test carefully, at low power, and never
> leave a running laser.

## What it does today

- **Guided workflow:** five steps across the top (Machine, Material, Design,
  Prepare, Run), each with a status. Click any step at any time.
- **Finds your printer:** the setup assistant looks for Klipper printers on
  the local network by itself (Moonraker announcements, the usual names like
  `mainsailos.local`, and a quick try of each address), with a "Find
  printers" button to look again. Pick one and the address is filled in.
- **Klipper setup assistant:** reads the printer's configuration through
  Moonraker (pins in use, toolchanger tools, fans, pause macros), asks how the
  laser is wired, checks the answers, writes `openlaser.cfg`, and installs it
  with a backup and one-click undo. Uses Klipper's `[pwm_tool]` so power
  changes keep up with engraving, with a safety timeout and the laser off on
  any error. Inverted (active-low) lasers are supported, and the laser's power
  supply can be switched by a spare board output (e.g. a heater output on the
  tool board) so it's only powered during jobs.
- **Your materials, your operations:** no built-in presets. Each material
  has as many operations as you like, named as you like (Cut, Score,
  Engrave, Polish, Photo…), each with power, speed, passes, line interval,
  kerf, a focus offset (lift out of focus for polishing or shading), air
  assist on or off, and any fans, lights or pumps at a set level (e.g.
  cooling at 60 %). Layers pick an operation with one click; a slicer-style
  material bar in Design edits inline, then Save, Revert or Save as new, and
  any layer can be saved back as an operation. Import and export as
  `.olmat` files (older files are converted).
- **Design canvas:** pan and zoom, select, move, scale, rotate, flip,
  duplicate, delete, undo/redo. Draw rectangles and ellipses. Import SVG, DXF
  and images (PNG, JPEG, BMP, GIF) from the menu or by dropping files on the
  window.
- **Image engraving:** dither (Floyd–Steinberg, Jarvis, Stucki, Atkinson,
  ordered), grayscale or threshold; brightness, contrast and gamma; invert,
  overscan, one or both directions; a "Result" view shows how it will burn.
- **Text:** any installed font, or a built-in single-line font for fast
  scoring; height, spacing, alignment; stays editable.
- **Fills:** angle, cross-hatch, one or both directions, overscan, and fill
  shapes together or one by one. Toolpaths are calculated in the background.
- **Positioning:** run the job as placed on the bed, or put any of nine points
  of it (corners, edges, centre) at the laser's position, a saved spot,
  typed coordinates or a right-click on the canvas. The canvas shows where the
  job lands and where the laser starts. Move the laser to the job's corners,
  frame the box or the real outline (optionally with a low-power pointer),
  mark the material and check the job fits. GRBL machines without homing:
  "Moved by hand: start here".
- **One-click placement:** buttons at the bottom of the canvas show the
  whole bed, the design or the selection and zoom in and out; a small grid
  puts the selection (or the whole design) in the middle or any corner of
  the bed, no numbers needed. Prepare has "Middle of the bed" and "Middle
  of the material" too.
- **Step-by-step material positioning** (Prepare › Step by step, or Tools):
  the smallest piece the job needs and a recommended size with a margin;
  the size of the piece you actually have (it warns if it's too small, or
  would fit turned 90°); where it goes, with exact coordinates for its
  corner and a button that moves the laser there; checking all four corners
  or tracing the outline; focus and hold-down; and a last frame of the job.
  A mini map shows the bed, the piece and the job, and the canvas follows.
- **Groups:** group shapes (⌘G) so they select and move as one; PCBs, test
  grids and everything from the Make menu come in grouped. Ungroup with ⇧⌘G.
- **Free or proportional scaling:** "Keep proportions" in the selection
  panel; untick it to set width and height separately. Shift swaps the mode
  while dragging a corner.
- **Design tools:** edit points (node tool: drag points and curve handles,
  double-click to add, delete, straighten, curve, break and close paths),
  weld / subtract / intersect / exclude, offset (round, sharp or cut-off
  corners), align and distribute, grid and circular arrays, nesting into the
  bed or the marked material, and image tracing to outlines. Things snap to
  other shapes, the bed, guides dragged out of the rulers, and an optional
  grid (hold Alt to place freely).
- **Cuts that fit:** per-layer kerf compensation (outlines out, holes in),
  holes cut before the outlines around them, tabs that keep parts in the
  sheet, lead-in from the waste side, overcut, and air assist on or off per
  layer.
- **Make menu:** boxes and storage in seven styles (closed box, open box,
  drawer with handle slot, cubby/shelf with shelves and uprights, tray with
  slotted dividers, dividers only for a drawer you have, and a grid of bins
  that fill a drawer), all finger-jointed with inside or outside sizes and
  kerf; **folding cardboard boxes** cut from one piece (shipping box with
  flaps or an open top, tuck-end box with an optional window and finger notch,
  a mailer box that locks without glue, a tray with a matching lid, a sleeve),
  sized from the inside with the board thickness taken in, folds scored or
  perforated for corrugated board; layered **foam inserts** for cases (pockets by size or from traced
  shapes, each as deep as you set, cut sheet by sheet, with finger
  cut-outs); involute gears, living hinges, rounded rectangles, polygons and stars, QR
  codes, Code 128 barcodes, serial-numbered labels; and test pieces: kerf
  test with a calculator that sets the kerf for you, a press-fit comb, and a
  scale ruler. Every generator shows a live preview.
- **Laser offset calibration** for swapped-in heads: mark a point with the
  nozzle, burn a target with millimetre scales, read the offset. Jobs,
  framing and moves then compensate.
- **Klipper safety sensors:** a flame sensor and an enclosure temperature
  limit stop the laser inside Klipper itself, even if OpenLaser loses the
  connection (alongside the door switch).
- **Camera** (Moonraker webcams or any snapshot address) on the Device page
  and while a job runs; **job history** with total laser time, exportable as
  CSV.
- **Project files** (`.openlaser`) keep everything: the design with images
  and text, layers, guides, the material with its operations, the machine,
  where the job goes, the view and your notes (File › Project info). Opening
  one on another computer adds its material and offers its machine.
  Older `.olp` files still open.
- **G-code export** with a summary and a peek at the code: save it, copy it,
  or send it to the printer's file list to start later (Klipper). Also
  **SVG and DXF** export, and **templates** to start new projects from.
- **Follow-up passes:** after a layer's own passes, run the same shapes again
  with other settings: a low-power, fast **clean-up** across the engraving to
  lift soot and residue, a crisp **outline** around a fill, or a defocused
  **polish**. Each has its own power, speed, passes, interval, angle, focus
  offset and air, and can be switched off without losing it. Set them on a
  layer (Cut settings › Then) or save them with a material's operation.
- **Layers:** Line (cut/score) or Fill (engrave), with speed, power, passes,
  fill interval, output on/off and run order.
- **Prepare:** status lights (LINK, HOMED, BOUNDS, OUTPUT, FRAMED, CHECK),
  jog and home, automatic focus on Klipper, frame, and a pre-start checklist
  that unlocks Start. Edit the checklist in Settings › Jobs and safety: change,
  reorder, add or remove items.
- **Run:** progress, elapsed and remaining time, pause/resume that keeps the
  laser off while paused, and a big Stop button. Esc also stops.
- **Machines:** GRBL over USB and Klipper through Moonraker. Save several
  machines, switch between them, edit or delete them. With a swappable head,
  the current mode (read from the printer's files, so it shows even while
  Klipper is stopped) appears on the machine card, in the step bar, in the
  connection badge, on the Device page and in Prepare.
- **Device page** (like the Device tab in slicers): state, temperatures,
  homing, the printer's own macros, devices, console, firmware restart,
  emergency stop, and a link to Mainsail/Fluidd.
- **Devices:** fans, lights, air assist, exhaust and switches from board
  outputs (Klipper fans, pins and LEDs; GRBL M7/M8; custom G-code), with
  buttons, dimming, and "on during every job".
- **Z axis and focus:** focus Z = focus height + material thickness, moved to
  automatically. **Focus calibration** (Tools) finds it exactly: a height
  ladder, coarse then fine, saved with one click; or, for lasers without a Z
  axis, the slope test: prop a strip on a block, burn one line, read where
  it's thinnest, and OpenLaser works out the focus distance.
- **BLTouch (or any Klipper probe) on the laser head:** at the start of each
  job the probe touches the material at the job's centre and Z focuses from
  there, so warped or unmeasured material still comes out sharp. Calibrate
  once by probing the bare bed (Settings › Machine); "Probe the material and
  focus" is also in the positioning guide. Printer replies now show in the
  console.
- **Macro builder:** macros made of cards that read like sentences (Home,
  Move to, Park, Go to focus, Set a fan to 60 %, Wait, Wait for
  temperature, Show a message, Pause, Repeat, run a printer macro…), picked
  from a palette, no G-code needed. They turn into G-code for Klipper or
  GRBL, run from a button or at every job start or end, and can be copied as
  a Klipper `[gcode_macro]`. Typed G-code macros with variables still work.
- **PCB mode:** Gerber copper, outline and Excellon drills to laser layers for
  paint-resist removal: isolation band or full clear, dot-size allowance,
  bottom-side mirroring, drill pilot marks, and a **silkscreen** Gerber
  engraved on its own layer (labels and part outlines). The board comes in as
  one group. Try `examples/pcb/`.
- **Tools menu:** material test grid (speed × power, each square on its own
  layer, labelled), PCB dot-size test, focus calibration, and a raster speed
  test to see how fast your machine (or Klipper) can stream.
- **Swappable heads that share pins** (Hermit Crab and similar manual
  swaps): the laser can reuse the print head's heater and fan outputs.
  OpenLaser switches Klipper between printer mode and laser mode (Device
  page or Prepare › Head): in laser mode the print head's sections (and the
  ones that depend on them) are commented out with a `#OL# ` marker; printer
  mode removes the markers, so your files come back exactly. Files are backed
  up on every switch, a failed restart is rolled back, and `SAVE_CONFIG` is
  blocked in laser mode so saved values can't be lost.
  Z homing with the laser head is a choice: as in printer mode, an endstop
  switch on the frame (its own pin or the printer's, with its own trigger
  height), an inductive sensor or other endstop on the laser head (it becomes
  Klipper's probe in laser mode, so it homes Z and can also level the gantry
  and make bed meshes), or a BLTouch on the laser head. A printer left in laser mode by an
  unfinished setup can be added as it is, or switched back and set up again.
- **Updates from inside the app:** Settings › About checks GitHub releases,
  downloads the version for your system, checks it against the release's
  SHA-256 list and installs it; restart to use it. Optional check at start-up.
- **Settings:** one page with sections, search and reset. Machines,
  materials and history are saved within a second of any change to
  `settings.json` in OpenLaser's data folder (macOS: `~/Library/Application
  Support/OpenLaser`, Windows: `%APPDATA%\OpenLaser\data`, Linux:
  `~/.local/share/openlaser`), with `settings.json.bak` from the start of the
  session. A value that can't be read is reset on its own (the file is copied
  aside first), never the whole file. Updating OpenLaser or installing it
  again keeps them.
- **Fits any window:** long machine, material and layer names are cut short
  (hover for the full name) instead of pushing panels off the screen; side
  panels keep a sensible width; the step bar, canvas buttons and machine
  cards get more compact on small windows; tall dialogs scroll.
- **Languages:** English, Russian and Chinese (simplified). Chinese uses the
  system's Chinese font. To add a language, see `crates/app/locales/`.
- **Looks the part:** a boot screen where the laser engraves the logo (click
  to skip, or turn it off), seven themes (Graphite, Midnight, Carbon, High
  contrast, Daylight, Paper, or follow the system), eight accent colours plus
  any colour you pick, interface size, density, corner rounding, glow and
  animation switches.
- **See what's going on, on the table:** four bed looks (Light, Wood,
  Dark, Blueprint), rulers, X/Y arrows at the machine's 0,0, dimension lines
  on the selection, and a card with the layer's settings when pointing at a
  shape. In preview, numbered markers show the order layers run in, and what
  is still to burn stays faintly visible.
- **Problems before they cost material:** a chip on the canvas shows "Ready
  to burn" or what's wrong: shapes off the bed (hatched in red), open shapes
  on Fill layers, duplicates on top of each other, tiny stray shapes, layers
  that are off, missing fonts, risky fill settings, unsaved material changes.
  Click a problem to select and zoom to it; badges mark the shapes.
- **Live status:** pills over the canvas for LASER ON (with progress),
  PAUSED, NOT HOMED, NOT CONNECTED, machine errors and the head mode; the
  laser head glows while it fires, and the preview follows the real job.

## Download

Ready-made builds are on the [Releases page](https://github.com/MCervi42/OpenLaser/releases):

- **macOS** (Apple silicon and Intel, macOS 11 or later): open the `.dmg` and
  drag OpenLaser to Applications. The app isn't notarized by Apple yet, so the
  first time, right-click it and choose **Open** (or allow it under System
  Settings › Privacy & Security).
- **Windows** (64-bit): run the `.exe`, no installer needed. If SmartScreen
  warns about an unknown publisher, choose **More info › Run anyway**.
- **Linux** (64-bit): unpack the `.tar.gz` and run `OpenLaser/openlaser`.

The app can update itself (Settings › About). For that, the GitHub
repository must be public, so the app can see the releases.

Making a release: push a version tag (`git tag v0.1.0 && git push origin v0.1.0`),
or create a release on GitHub's website with a new tag. GitHub Actions builds
the files and attaches them. Tags with a dash (`v0.2.0-beta.1`) become
pre-releases.

## Klipper: if something goes wrong

- **"ADC out of range" / "Sensor 'extruder' temperature … not in range"**:
  Klipper can't read the hotend thermistor. With a swappable head this is
  normal in printer mode while the laser head is fitted: switch to laser mode
  (Device page, Head). The setup assistant asks which head is fitted and
  installs straight into the matching mode.
- **"Option 'serial' in section 'mcu' must be specified"**: `printer.cfg` lost
  its `[mcu]` section, usually because it was replaced by another file.
  `openlaser.cfg` only *adds* the laser; never use it instead of `printer.cfg`.
- **"Option 'z_offset' in section 'probe' must be specified"** (printer
  halted, or other saved values like PID or bed mesh gone): files switched to
  laser mode by OpenLaser before 0.2.2 hid the whole `SAVE_CONFIG` block from
  Klipper. Press **Repair config files** on the Device page (Head card), or
  run the setup assistant and choose to add the printer as it is: both fix the
  files without changing the mode, back them up first and restart Klipper.
  Switching modes once with 0.2.2 or later fixes them too.
- **"Option 'maximum_mcu_duration' in section 'pwm_tool openlaser_laser'
  must have maximum of 3.0"**: OpenLaser before 0.2.3 wrote 5 s, which newer
  Klipper refuses. Press **Repair config files** (Device page, Head card; or
  in the setup assistant, which offers it when Klipper can't load its config):
  it sets 2 s, backs the file up and restarts Klipper. Running the setup
  assistant's install again fixes it too.
- **Restoring**: OpenLaser backs up every config file before changing it
  (`<file>.openlaser-backup-<time>`). The setup assistant (when Klipper can't
  load its config) and the Device page list these backups: Restore puts all
  files of that moment back and restarts Klipper. The oldest one is your config
  from before OpenLaser changed anything.

## Build and run

Install Rust from [rustup.rs](https://rustup.rs). On macOS you also need the
Xcode Command Line Tools (`xcode-select --install`).

```sh
cargo run -p openlaser --release     # the desktop app
cargo test --workspace               # all tests
cargo test -p openlaser -- --ignored --test-threads=1   # UI tests and screenshots
```

The first build takes a few minutes. Later builds are much faster.

Linux also needs: `sudo apt install libudev-dev libxkbcommon-dev libgtk-3-dev`.

### Command line

```sh
cargo run -p openlaser-cli -- info examples/test-card.svg
cargo run -p openlaser-cli -- convert examples/test-card.svg -o card.gcode --firmware grbl --power 15
cargo run -p openlaser-cli -- convert photo.png -o photo.gcode          # images and .dxf work too
cargo run -p openlaser-cli -- test-grid -o grid.olp                     # open it in the app
cargo run -p openlaser-cli -- raster-test -o raster.gcode --firmware klipper
cargo run -p openlaser-cli -- focus-test -o focus.gcode --focus-z 20
```

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| V / R / E / T / N | Select / Rectangle / Ellipse / Text / Edit points tool |
| P | Toggle toolpath preview |
| F | Zoom to fit |
| Arrows (Shift for 10 mm) | Nudge the selection 1 mm |
| ⌘Z / ⇧⌘Z | Undo / redo |
| ⌘D | Duplicate |
| ⌘G / ⇧⌘G | Group / ungroup |
| Delete | Delete the selection |
| ⌘I / ⌘E | Import (SVG, DXF, image) / export G-code |
| ⌘O / ⌘S | Open / save project |

In text fields the usual ⌘C / ⌘X / ⌘V / ⌘A / ⌘Z work with the system
clipboard (Ctrl on Windows and Linux); the single-key tools above are off
while you type.

Mouse: wheel zooms, trackpad scrolls pan, pinch zooms, middle or right drag
pans (or hold Space and drag). Drag right to select shapes fully inside the
box; drag left to select anything it touches. Drag a corner handle to scale
(Shift switches between keeping proportions and free scaling).

## Machine setup

**Wear laser safety glasses rated for your laser's wavelength.** For a first
run, use low power (5–10 %), raise the laser well above focus, and stay at the
machine.

- **GRBL:** enable laser mode (`$32=1`). Set **Max power S value** in Machine
  settings to match `$30` (usually 1000).
- **Klipper:** in OpenLaser, go to Machine and choose "Add a Klipper printer".
  The assistant reads the printer, asks how the laser is wired, and installs
  `openlaser.cfg` (with a backup of `printer.cfg`). The generated config and
  the install have been tested against a simulated printer only so far: watch
  the first restart, and use Undo if Klipper reports an error.

## Project layout

| Crate | Job |
| --- | --- |
| `crates/core` | Geometry, document, layers, images, undo history, machine profiles, `.olp` format, stroke font, test patterns |
| `crates/import` | SVG, DXF and image import |
| `crates/plan` | Firmware-neutral toolpaths: line, fill, image raster, ordering, framing, time estimate |
| `crates/gcode` | G-code for GRBL and Klipper |
| `crates/drivers` | GRBL serial streaming and Moonraker, on a background thread; Klipper install/rollback |
| `crates/klipper` | Klipper setup assistant: analyse a printer config, validate, generate `openlaser.cfg` |
| `crates/pcb` | PCB mode: Gerber and Excellon reading, pixel mask, distance transform, outline tracing |
| `crates/app` | The desktop app (egui + wgpu) |
| `crates/cli` | Command-line tool |

Units in the core are millimetres with Y pointing up. All logic lives in the
core crates; the app only draws and sends commands.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Testing on your machine, material
presets and docs are as welcome as code.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). Dependencies are checked for
compatible licences by `cargo deny` (see `deny.toml`).
