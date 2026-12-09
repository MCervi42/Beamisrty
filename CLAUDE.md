# Beamistry: notes for AI assistants

Free, open-source laser software (AGPL-3.0-or-later). Rust workspace, egui + wgpu UI.

## Rules

- Keep all logic in the core crates (`crates/core`, `plan`, `gcode`, `import`,
  `drivers`). `crates/app` only draws and turns user input into calls on them.
- Millimetres, Y up, everywhere in the core. Convert units once, at import.
- Every path that stops a job must turn the laser off. Add a test when you touch one.
- No new dependency without a reason. It must pass `cargo deny check`.
- Start each source file with `// SPDX-License-Identifier: AGPL-3.0-or-later`.
- UI colours come from `theme::accent()` etc. in `crates/app/src/theme.rs` only
  (they switch with the light/dark theme). Never hard-code colours in the UI.

## Commands

```sh
cargo run -p beamistry            # app
cargo test --workspace            # tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

## Plan

See the project plan doc. Phase 1 is in progress, with the guided workflow and
Klipper setup assistant in place. Also built: devices, Z/focus,
macros, Device page, appearance, PCB mode. Next: test on real printers, material
and PCB test grids, DXF and bitmap import, text, Klipper raster speed test.

UI tests (need a GPU or software Vulkan): `cargo test -p beamistry -- --ignored`.
They render every step to `target/screenshots/` and fail on missing glyphs or
unlabelled inputs. The bundled font has no arrows: use › and ‹.
