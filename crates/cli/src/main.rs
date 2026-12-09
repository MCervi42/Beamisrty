// SPDX-License-Identifier: AGPL-3.0-or-later
//! `beamistry-cli`: the Beamistry command line.

use anyhow::{bail, Context, Result};
use beamistry_core::{CutSettings, Document};
use beamistry_gcode::{Dialect, GcodeOptions};
use beamistry_plan::PlanOptions;
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "beamistry-cli", version, about = "Beamistry command line")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show layers, size and a time estimate for a design
    Info {
        /// SVG file or .olp project
        input: PathBuf,
    },
    /// Convert a design to G-code
    Convert {
        /// SVG file or .olp project
        input: PathBuf,
        /// Output G-code file
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = Firmware::Grbl)]
        firmware: Firmware,
        /// Cutting speed in mm/min (overrides every layer)
        #[arg(long)]
        speed: Option<f64>,
        /// Power in percent (overrides every layer)
        #[arg(long)]
        power: Option<f64>,
        /// Number of passes (overrides every layer)
        #[arg(long)]
        passes: Option<u32>,
        /// S value for 100 % power (GRBL $30)
        #[arg(long, default_value_t = 1000.0)]
        s_max: f64,
        /// Move the design so its bottom-left corner sits at X0 Y0
        #[arg(long)]
        origin: bool,
        /// Bed size as WIDTHxHEIGHT in mm; refuse jobs that don't fit
        #[arg(long)]
        bed: Option<String>,
        /// Material thickness in mm, passed to OPENLASER_START for focusing (Klipper)
        #[arg(long, default_value_t = 0.0)]
        thickness_mm: f64,
    },
    /// Save a design as a .olp project file
    Save {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Write a raster speed test: rows of on/off dots at rising speeds.
    /// Where the head stutters, the machine can't stream fast enough.
    RasterTest {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = Firmware::Klipper)]
        firmware: Firmware,
        /// Speeds in mm/min, comma separated
        #[arg(long, default_value = "1000,2000,3000,4000,5000,6000,8000")]
        speeds: String,
        /// Length of each dot, mm
        #[arg(long, default_value_t = 0.2)]
        dot_mm: f64,
        #[arg(long, default_value_t = 40.0)]
        power: f64,
        #[arg(long, default_value_t = 1000.0)]
        s_max: f64,
    },
    /// Write a focus test: lines at Z offsets around the focus height
    FocusTest {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = Firmware::Grbl)]
        firmware: Firmware,
        /// Z height of the focus, mm
        #[arg(long)]
        focus_z: f64,
        /// Offsets either side of the focus, mm
        #[arg(long, default_value_t = 3.0)]
        range: f64,
        #[arg(long, default_value_t = 0.5)]
        step: f64,
        #[arg(long, default_value_t = 1500.0)]
        speed: f64,
        #[arg(long, default_value_t = 50.0)]
        power: f64,
        #[arg(long, default_value_t = 1000.0)]
        s_max: f64,
    },
    /// Write a speed × power test grid as a .olp project
    TestGrid {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1000.0)]
        speed_min: f64,
        #[arg(long, default_value_t = 5000.0)]
        speed_max: f64,
        #[arg(long, default_value_t = 20.0)]
        power_min: f64,
        #[arg(long, default_value_t = 100.0)]
        power_max: f64,
        /// Outlines instead of filled squares
        #[arg(long)]
        outline: bool,
    },
}

fn dialect(f: Firmware) -> Dialect {
    match f {
        Firmware::Grbl => Dialect::Grbl,
        Firmware::Klipper => Dialect::Klipper,
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Firmware {
    Grbl,
    Klipper,
}

fn load(path: &PathBuf) -> Result<Document> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "svg" => {
            let data =
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            Ok(beamistry_import::import_svg(&data)?)
        }
        "olp" => {
            let text = std::fs::read_to_string(path)?;
            Ok(Document::from_json(&text)?)
        }
        "dxf" => {
            let text =
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            Ok(beamistry_import::import_dxf(&String::from_utf8_lossy(
                &text,
            ))?)
        }
        "png" | "jpg" | "jpeg" | "bmp" | "gif" => {
            let data =
                std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            let (img, w, h) = beamistry_import::import_image(&data)?;
            let mut doc = Document::new();
            let layer = doc.add_layer(beamistry_core::Layer {
                name: "Image".into(),
                color: [90, 90, 90],
                mode: beamistry_core::LayerMode::Fill,
                settings: CutSettings {
                    speed_mm_min: 3000.0,
                    power_pct: 40.0,
                    passes: 1,
                    interval_mm: 0.1,
                },
                enabled: true,
                image: Default::default(),
                fill: Default::default(),
                cut: Default::default(),
                z_offset_mm: 0.0,
                outputs: Vec::new(),
                op_id: None,
                follow_ups: Vec::new(),
            });
            doc.add_image(layer, kurbo::Rect::new(0.0, 0.0, w, h), img)?;
            Ok(doc)
        }
        _ => bail!(
            "unsupported file type: {} (use .svg, .dxf, .png, .jpg or .olp)",
            path.display()
        ),
    }
}

fn parse_bed(s: &str) -> Result<(f64, f64)> {
    let (w, h) = s
        .split_once(['x', 'X'])
        .context("bed size must look like 400x400")?;
    Ok((w.trim().parse()?, h.trim().parse()?))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let plan_opts = PlanOptions::default();

    match cli.cmd {
        Cmd::Info { input } => {
            let doc = load(&input)?;
            if let Some(b) = doc.bounds() {
                println!(
                    "Size: {:.2} x {:.2} mm, from ({:.2}, {:.2}) to ({:.2}, {:.2})",
                    b.width(),
                    b.height(),
                    b.x0,
                    b.y0,
                    b.x1,
                    b.y1
                );
            }
            println!("Shapes: {}", doc.shape_count());
            for (id, layer) in doc.layers() {
                let n = doc.shapes_on(id).count();
                let s = layer.settings;
                println!(
                    "  Layer {}: {} shapes, {} mm/min, {}% power, {} pass(es)",
                    layer.name, n, s.speed_mm_min, s.power_pct, s.passes
                );
            }
            let st = beamistry_plan::stats(&beamistry_plan::plan(&doc, &plan_opts), &plan_opts);
            println!(
                "Cut {:.0} mm, travel {:.0} mm, about {:.0} s (no acceleration modelled)",
                st.cut_mm, st.travel_mm, st.est_seconds
            );
        }
        Cmd::Convert {
            input,
            output,
            firmware,
            speed,
            power,
            passes,
            s_max,
            origin,
            bed,
            thickness_mm,
        } => {
            let mut doc = load(&input)?;
            if origin {
                if let Some(b) = doc.bounds() {
                    doc.translate_all(-b.x0, -b.y0);
                }
            }
            if let (Some(bed), Some(b)) = (bed.as_deref(), doc.bounds()) {
                let (w, h) = parse_bed(bed)?;
                if b.x0 < 0.0 || b.y0 < 0.0 || b.x1 > w || b.y1 > h {
                    bail!(
                        "design ({:.1}, {:.1})-({:.1}, {:.1}) mm does not fit a {w}x{h} mm bed; try --origin",
                        b.x0, b.y0, b.x1, b.y1
                    );
                }
            }
            let ids: Vec<_> = doc.layers().map(|(id, _)| id).collect();
            for id in ids {
                let layer = doc.layer_mut(id).expect("id from this document");
                let d = layer.settings;
                layer.settings = CutSettings {
                    speed_mm_min: speed.unwrap_or(d.speed_mm_min),
                    power_pct: power.unwrap_or(d.power_pct),
                    passes: passes.unwrap_or(d.passes),
                    ..d
                }
                .sanitized();
            }
            let tp = beamistry_plan::plan(&doc, &plan_opts);
            let gopts = GcodeOptions {
                dialect: dialect(firmware),
                s_max,
                travel_speed_mm_min: plan_opts.travel_speed_mm_min,
                thickness_mm,
                ..Default::default()
            };
            std::fs::write(&output, beamistry_gcode::write(&tp, &gopts))?;
            let st = beamistry_plan::stats(&tp, &plan_opts);
            println!(
                "Wrote {} ({} moves, about {:.0} s)",
                output.display(),
                tp.ops.len(),
                st.est_seconds
            );
        }
        Cmd::Save { input, output } => {
            let doc = load(&input)?;
            std::fs::write(&output, doc.to_json()?)?;
            println!("Saved {}", output.display());
        }
        Cmd::RasterTest {
            output,
            firmware,
            speeds,
            dot_mm,
            power,
            s_max,
        } => {
            let speeds: Vec<f64> = speeds
                .split(',')
                .map(|s| s.trim().parse::<f64>())
                .collect::<Result<_, _>>()
                .context("speeds must be numbers separated by commas")?;
            let opts = GcodeOptions {
                dialect: dialect(firmware),
                s_max,
                ..Default::default()
            };
            std::fs::write(
                &output,
                beamistry_gcode::raster_speed_test(&opts, &speeds, dot_mm, power),
            )?;
            println!("Wrote {}", output.display());
        }
        Cmd::FocusTest {
            output,
            firmware,
            focus_z,
            range,
            step,
            speed,
            power,
            s_max,
        } => {
            let n = (range / step.max(0.05)).round() as i64;
            let offsets: Vec<f64> = (-n..=n).map(|i| i as f64 * step).collect();
            let opts = GcodeOptions {
                dialect: dialect(firmware),
                s_max,
                focus_height_mm: Some(focus_z),
                ..Default::default()
            };
            std::fs::write(
                &output,
                beamistry_gcode::focus_test(&opts, focus_z, &offsets, power, speed),
            )?;
            println!("Wrote {} ({} lines)", output.display(), offsets.len());
        }
        Cmd::TestGrid {
            output,
            speed_min,
            speed_max,
            power_min,
            power_max,
            outline,
        } => {
            let p = beamistry_core::testgen::GridParams {
                speed_min,
                speed_max,
                power_min,
                power_max,
                mode: if outline {
                    beamistry_core::LayerMode::Line
                } else {
                    beamistry_core::LayerMode::Fill
                },
                ..Default::default()
            };
            let doc = beamistry_core::testgen::material_grid(&p);
            std::fs::write(&output, doc.to_json()?)?;
            println!(
                "Saved {} ({} layers)",
                output.display(),
                doc.layers().count()
            );
        }
    }
    Ok(())
}
