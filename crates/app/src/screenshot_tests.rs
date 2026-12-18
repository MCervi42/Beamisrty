// SPDX-License-Identifier: AGPL-3.0-or-later
//! Renders the app headlessly and saves screenshots to `target/screenshots/`.
//!
//! Needs a GPU or a software Vulkan driver, so it is ignored by default:
//! `cargo test -p beamistry -- --ignored --test-threads=1`
//! (one at a time: the interface language is global).

use crate::app::{App, Link, Phase, Tool};
use crate::setup_wizard::{Step, Wizard};
use beamistry_core::{
    materials, primitives, Connection, Device, DeviceControl, DeviceKind, Firmware, KlipperSetup,
    LayerMode, MachineProfile, MacroTrigger, UserMacro, ZAxis, PALETTE,
};
use beamistry_drivers::setup::PrinterConfig;
use egui_kittest::Harness;
use kurbo::{Affine, Rect};
use serde_json::json;

pub(crate) fn machines(app: &mut App) {
    app.settings.profiles = vec![
        MachineProfile {
            name: "Voron toolchanger".into(),
            firmware: Firmware::Klipper,
            connection: Connection::Moonraker {
                url: "voron.local".into(),
            },
            bed_width_mm: 350.0,
            bed_height_mm: 350.0,
            laser_watts: 10.0,
            klipper: Some(KlipperSetup {
                laser_pin: "PD15".into(),
                laser_tool: Some(1),
                ..Default::default()
            }),
            z: ZAxis {
                present: true,
                focus_height_mm: 22.5,
                ..Default::default()
            },
            devices: vec![
                Device {
                    name: "Exhaust".into(),
                    kind: DeviceKind::Exhaust,
                    control: DeviceControl::KlipperFan {
                        name: "exhaust".into(),
                    },
                    during_job: true,
                    job_level: 1.0,
                },
                Device {
                    name: "Chamber light".into(),
                    kind: DeviceKind::Light,
                    control: DeviceControl::KlipperPin {
                        name: "caselight".into(),
                        pwm: true,
                    },
                    during_job: false,
                    job_level: 1.0,
                },
            ],
            macros: vec![UserMacro {
                name: "Park".into(),
                gcode: "G0 X{bed_w} Y{bed_h}".into(),
                trigger: MacroTrigger::Manual,
                confirm: false,
                cards: None,
            }],
            ..Default::default()
        },
        MachineProfile {
            name: "Ender laser".into(),
            connection: Connection::Moonraker {
                url: "http://ender.local".into(),
            },
            bed_width_mm: 400.0,
            bed_height_mm: 400.0,
            laser_watts: 5.0,
            ..Default::default()
        },
    ];
    app.settings.active_profile = 0;
}

pub(crate) fn sample(app: &mut App) {
    machines(app);
    let svg = include_bytes!("../../../examples/test-card.svg");
    let doc = beamistry_import::import_svg(svg).expect("example imports");
    app.merge_doc(doc, false);
    let ids = app.selection.clone();
    app.doc
        .transform(&ids, Affine::translate((40.0, 150.0)) * Affine::scale(3.0));
    app.current_color = PALETTE[2];
    app.add_shape(primitives::rect(Rect::new(230.0, 60.0, 320.0, 120.0)));
    app.current_color = PALETTE[3];
    app.add_shape(primitives::ellipse(Rect::new(40.0, 40.0, 180.0, 120.0)));
    let fill = app.doc.layer_for_color(PALETTE[3]);
    if let Some(l) = app.doc.layer_mut(fill) {
        l.mode = LayerMode::Fill;
    }
    let mut ply = materials::UserMaterial {
        name: "Basswood plywood 3 mm".into(),
        notes: "Air assist on. Tested 08.12.".into(),
        ..Default::default()
    };
    let mut polish = beamistry_core::MaterialOp::presets()[0].clone();
    polish.outputs.push(beamistry_core::OutputLevel {
        device: "Exhaust".into(),
        level_pct: 60.0,
    });
    polish.air = beamistry_core::AirMode::Off;
    ply.ops.push(polish);
    let mut slate = materials::UserMaterial {
        name: "Slate coaster".into(),
        thickness_mm: 5.0,
        ..Default::default()
    };
    slate.op_by_id_mut("cut").unwrap().enabled = false;
    app.settings.materials = vec![ply.clone(), slate];
    app.apply_material(&ply, 3.0);
    if let Some(l) = app.doc.layer_mut(fill) {
        l.settings.interval_mm = 2.0;
    }
    app.touched();
    app.notice = None;
    app.canvas.fit_requested = true;
}

fn voron_config() -> PrinterConfig {
    PrinterConfig {
        settings: json!({
            "mcu": {}, "mcu toolhead": {},
            "printer": {"kinematics": "corexy"},
            "stepper_x": {"step_pin": "PF13", "position_max": 350.0},
            "stepper_y": {"step_pin": "PG0", "position_max": 350.0},
            "stepper_z": {"step_pin": "PF11", "position_max": 340.0},
            "fan": {"pin": "toolhead:PA1"},
            "fan_generic exhaust": {"pin": "PD13"},
            "probe": {"pin": "^toolhead:PB6"},
            "virtual_sdcard": {"path": "x"}, "pause_resume": {}, "toolchanger": {},
            "tool T0": {"tool_number": 0}, "tool T1": {"tool_number": 1},
            "gcode_macro pause": {"rename_existing": "PAUSE_BASE", "gcode": "PAUSE_BASE"}
        }),
        toolhead: json!({}),
        printer_cfg: "[include mainsail.cfg]\n[mcu]\n".into(),
        openlaser_cfg: None,
    }
}

/// `SHOT=6` renders only the pictures whose names start with 6.
fn wanted(name: &str) -> bool {
    std::env::var("SHOT").map_or(true, |f| f.split(',').any(|f| name.starts_with(f)))
}

fn shoot(name: &str, setup: impl FnOnce(&mut App)) {
    shoot_at("screenshots", egui::vec2(1440.0, 900.0), name, setup);
}

fn shoot_at(folder: &str, size: egui::Vec2, name: &str, setup: impl FnOnce(&mut App)) {
    if !wanted(name) {
        return;
    }
    let mut harness = Harness::builder()
        .with_size(size)
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            app.splash = None;
            sample(&mut app);
            app
        });
    harness.run_steps(2);
    setup(harness.state_mut());
    harness.run_steps(2);
    // Let the background planner finish so previews show the toolpath.
    for _ in 0..100 {
        if !harness.state().planning() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        harness.run_steps(1);
    }
    harness.run_steps(3);
    // Report windows that don't fit on the screen.
    if folder == "stress" {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        harness.ctx.memory(|m| {
            for l in m.layer_ids() {
                if let Some(r) = m.area_rect(l.id) {
                    if !screen.expand(1.0).contains_rect(r) && l.order != egui::Order::Background {
                        println!("OVERFLOW {name}: {:?} {r:?}", l.order);
                    }
                }
            }
        });
        use egui_kittest::kittest::NodeT;
        let mut seen = 0;
        for n in harness.root().children_recursive() {
            let Some(b) = n.accesskit_node().bounding_box() else {
                continue;
            };
            let r = egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            );
            if (r.right() > size.x + 1.0 || r.left() < -1.0) && r.width() < size.x && seen < 6 {
                seen += 1;
                let label = n.accesskit_node().label().unwrap_or_default();
                let v = n.accesskit_node().value().unwrap_or_default();
                println!(
                    "WIDE {name}: {:?} {r:?} {label:.50} {v:.60}",
                    n.accesskit_node().role()
                );
            }
        }
    }
    if folder == "stress" {
        for line in cut_texts(harness.output()) {
            println!("{line} [{name}]");
        }
    }
    let img = harness.render().expect("render");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    img.save(dir.join(format!("{name}.png"))).unwrap();
}

/// Like [`shoot`], then rests the pointer on the first thing labelled
/// `label` so its explanation shows.
fn shoot_hover(name: &str, label: &str, setup: impl FnOnce(&mut App)) {
    use egui_kittest::kittest::Queryable;
    if !wanted(name) {
        return;
    }
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            app.splash = None;
            sample(&mut app);
            app
        });
    harness.run_steps(2);
    setup(harness.state_mut());
    harness.state_mut().settings.tooltip_delay_s = 0.0;
    harness.run_steps(4);
    harness
        .query_all_by_label(label)
        .next()
        .unwrap_or_else(|| panic!("nothing labelled {label}"))
        .hover();
    harness.run_steps(4);
    let img = harness.render().expect("render");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    std::fs::create_dir_all(&dir).unwrap();
    img.save(dir.join(format!("{name}.png"))).unwrap();
}

/// Text cut off at the side by its clip rectangle (CLIPPED), or shortened
/// with "…" (ELIDED), in what was painted.
fn cut_texts(out: &egui::FullOutput) -> Vec<String> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, found: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, found)),
            egui::Shape::Text(t) => {
                let text = t.galley.job.text.replace('\n', " ");
                if text.trim().is_empty() {
                    return;
                }
                let r = t.galley.rect.translate(t.pos.to_vec2());
                // Only partly visible across the sides (scrolling cuts
                // top and bottom on purpose).
                let over = (r.right() - clip.right()).max(clip.left() - r.left());
                let visible = r.intersects(clip)
                    && r.bottom() > clip.top() + 2.0
                    && r.top() < clip.bottom() - 2.0;
                let line = if visible && over > 2.0 {
                    format!("CLIPPED {over:.0}px: {text:.70}")
                } else if visible
                    && (t.galley.elided
                        || t.galley.rows.iter().any(|r| {
                            r.glyphs.last().is_some_and(|g| g.chr == '…')
                                && !text.trim_end().ends_with('…')
                        }))
                {
                    format!("ELIDED: {text:.70}")
                } else {
                    return;
                };
                if !found.contains(&line) {
                    found.push(line);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, c.clip_rect, &mut found);
    }
    found
}

/// Long names everywhere, to catch text that doesn't fit.
fn long_names(app: &mut App) {
    let p = &mut app.settings.profiles[0];
    p.name = "Voron 2.4 350 with Hermit Crab V2 manual head swap and a 10 W diode".into();
    p.connection = Connection::Moonraker {
        url: "http://voron-24-350-hermit-crab-workshop-printer.local:7125/very/long/path".into(),
    };
    p.devices[0].name = "Enclosure exhaust fan behind the printer, left side".into();
    p.macros[0].name = "Park the head at the back right and cool everything down".into();
    p.saved_points.push(beamistry_core::placement::NamedPoint {
        name: "Corner of the aluminium jig for coasters, second version".into(),
        x: 12.5,
        y: 40.0,
    });
    for m in &mut app.settings.materials {
        m.name = format!(
            "{} — birch, from the hardware shop, sanded both sides",
            m.name
        );
    }
    if let Some(m) = app.doc.material.as_mut() {
        m.name = format!(
            "{} — birch, from the hardware shop, sanded both sides",
            m.name
        );
    }
    let ids: Vec<_> = app.doc.layers().map(|(id, _)| id).collect();
    for (i, id) in ids.into_iter().enumerate() {
        if let Some(l) = app.doc.layer_mut(id) {
            l.name = format!("Layer {i}: outer contour cut through with two passes and tabs");
        }
    }
}

/// Every page and dialog with long names, in Russian (long words) and
/// English, at the smallest window size the app allows. Review the images
/// in `target/stress/`.
#[test]
#[ignore]
fn stress() {
    type Setup = fn(&mut App);
    let pages: Vec<(&str, Setup)> = vec![
        ("machine", |app| app.phase = Phase::Machine),
        ("material", |app| app.phase = Phase::Material),
        ("material-editor", |app| {
            app.phase = Phase::Material;
            app.material_edit = Some((app.settings.materials[0].clone(), false));
        }),
        ("design", |app| app.phase = Phase::Design),
        ("safety-notes", |app| app.settings.ack_version = 0),
        ("tour", |app| {
            crate::welcome::Tour::start(app);
            app.tour.step = Some(6);
        }),
        ("settings-explained", |app| {
            app.explain_open = true;
            app.explain_topic = "image_mode";
        }),
        ("settings-editing", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Editing;
        }),
        ("settings-connection", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Connection;
        }),
        ("settings-updates", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Updates;
        }),
        ("place-at-laser", |app| {
            app.phase = Phase::Prepare;
            app.place_method = crate::position::PlaceMethod::AtLaser;
            app.settings.placement.mode = beamistry_core::placement::PlaceMode::AtPoint;
        }),
        ("point-menu", |app| {
            app.phase = Phase::Prepare;
            if let Some(b) = app.placed_bounds() {
                let k = crate::bed_points::KeyPoint {
                    at: kurbo::Point::new(b.x0, b.y1),
                    what: "Corner",
                    of: b,
                    whole_job: true,
                };
                app.bed_points.open = Some((k, egui::pos2(300.0, 200.0)));
            }
        }),
        ("phone-control", |app| {
            app.phase = Phase::Prepare;
            app.settings.phone_port = 0;
            app.settings.phone_control = true;
            app.phone_open = true;
            app.settings.last_job = Some(crate::app::LastJob {
                url: app.settings.profile().connection.url().to_string(),
                file: "sign.gcode".into(),
                position: 4000,
                size: 10_000,
                done: false,
            });
        }),
        ("design-one-selected", |app| {
            app.phase = Phase::Design;
            let id = app.doc.shape_ids()[0];
            app.selection = vec![id];
        }),
        ("design-layer-line", |app| {
            app.phase = Phase::Design;
            app.selected_layer = app.doc.used_layers().first().map(|(id, _)| *id);
        }),
        ("design-layer-fill", |app| {
            app.phase = Phase::Design;
            app.selected_layer = app.doc.used_layers().last().map(|(id, _)| *id);
        }),
        ("prepare", |app| {
            app.phase = Phase::Prepare;
            app.selection.clear();
            app.link = Link::Connected(
                "Klipper ready on voron-24-350-hermit-crab-workshop-printer".into(),
            );
            app.status.position = Some([120.0, 90.0, 22.5]);
        }),
        ("prepare-at-point", |app| {
            use beamistry_core::placement::PlaceMode;
            app.phase = Phase::Prepare;
            app.selection.clear();
            app.settings.placement.mode = PlaceMode::AtPoint;
            app.settings.placement.point = Some([175.0, 175.0]);
            app.settings.material_area = Some([60.0, 60.0, 330.0, 290.0]);
        }),
        ("run", |app| {
            app.phase = Phase::Run;
            app.link = Link::Connected("Klipper ready".into());
            app.job_running = true;
            app.status.progress = Some(0.42);
        }),
        ("device", |app| {
            app.phase = Phase::Device;
            app.link = Link::Connected(
                "Klipper ready on voron-24-350-hermit-crab-workshop-printer".into(),
            );
        }),
        ("settings-general", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::General;
        }),
        ("settings-appearance", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Appearance;
        }),
        ("settings-machine", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Machine;
        }),
        ("settings-devices", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Devices;
        }),
        ("settings-macros", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Macros;
        }),
        ("settings-jobs", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Jobs;
        }),
        ("settings-about", |app| {
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::About;
        }),
        ("guide", |app| {
            app.phase = Phase::Prepare;
            app.position_guide = Some(crate::position_guide::Guide::new(app));
        }),
        ("guide-place", |app| {
            app.phase = Phase::Prepare;
            let mut g = crate::position_guide::Guide::new(app);
            g.step = 2;
            app.position_guide = Some(g);
        }),
        ("make-box", |app| {
            app.make = Some(crate::make_ui::MakeDialog::new(
                crate::make_ui::Kind::Box,
                3.0,
            ));
        }),
        ("make-carton", |app| {
            let mut d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Carton, 0.5);
            d.carton.style = beamistry_core::carton::CartonStyle::TuckEnd;
            d.carton.window = true;
            d.carton.fold = beamistry_core::carton::FoldStyle::Perforated;
            app.make = Some(d);
        }),
        ("make-foam", |app| {
            app.make = Some(crate::make_ui::MakeDialog::new(
                crate::make_ui::Kind::Foam,
                3.0,
            ));
        }),
        ("focus-cal", |app| {
            app.focus_cal = Some(crate::focus_cal::FocusCal::new(app))
        }),
        ("offset-cal", |app| {
            app.offset_cal = Some(crate::calibrate::OffsetCal::new(app))
        }),
        ("export", |app| {
            app.phase = Phase::Prepare;
            app.export_gcode();
        }),
        ("macro-builder", |app| {
            app.phase = Phase::Device;
            app.macro_editor = Some(crate::macro_builder::MacroEditor::new());
        }),
        ("pcb", |app| app.pcb = Some(Default::default())),
        ("tools-grid", |app| {
            app.tools = Some(crate::tools::ToolDialog::grid(app))
        }),
        ("history", |app| {
            for i in 0..3 {
                app.settings.history.push(crate::history::JobRecord {
                    name: "coasters-for-the-cafe-second-batch-slower-cut-final-v3".into(),
                    machine: app.settings.profile().name.clone(),
                    material: Some(
                        "Basswood plywood 3 mm — birch, sanded both sides · 3 mm".into(),
                    ),
                    started: 1_765_000_000 - i * 86_400,
                    seconds: 2410.0,
                    finished: i != 1,
                });
            }
            app.settings_open = true;
            app.settings_tab = crate::settings::Tab::Jobs;
        }),
        ("project-info", |app| app.project_info_open = true),
        ("wizard", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            w.step = Step::Review;
            app.wizard = Some(w);
        }),
        ("wizard-connection", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Connection;
            app.wizard = Some(w);
        }),
        ("wizard-analyse", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Analyse;
            app.wizard = Some(w);
        }),
        ("wizard-laser", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Laser;
            app.wizard = Some(w);
        }),
        ("wizard-head", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Head;
            app.wizard = Some(w);
        }),
        ("wizard-focus", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Focus;
            app.wizard = Some(w);
        }),
        ("wizard-safety", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Safety;
            app.wizard = Some(w);
        }),
        ("bed-axes", |app| {
            app.phase = Phase::Device;
            app.link = Link::Connected("Klipper ready".into());
            if let Some(k) = app.settings.profile_mut().klipper.as_mut() {
                k.shared_pins = true;
            }
            crate::bed_cal::open(app);
            if let Some(c) = app.bed_cal.as_mut() {
                c.show_step(0);
            }
        }),
        ("rect-radius", |app| {
            app.phase = Phase::Design;
            app.add_rect(kurbo::Rect::new(20.0, 20.0, 90.0, 60.0));
        }),
        ("wizard-install", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Install;
            app.wizard = Some(w);
        }),
        ("wizard-done", |app| {
            app.phase = Phase::Machine;
            let ctx = egui::Context::default();
            let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
            let cfg = voron_config();
            w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
            w.printer = Some(cfg);
            if let Some(k) = w.draft.klipper.as_mut() {
                k.shared_pins = true;
                k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            }
            w.step = Step::Done;
            app.wizard = Some(w);
        }),
        ("preview", |app| {
            app.phase = Phase::Design;
            app.preview = true;
            app.job_preview.fraction = Some(0.5);
            app.job_preview.show_gcode = true;
        }),
        ("preview-run", |app| {
            app.phase = Phase::Run;
            app.job_preview.fraction = Some(0.5);
            app.job_preview.legend_open_placing = true;
        }),
        ("bed-corners", |app| {
            app.phase = Phase::Device;
            app.link = Link::Connected("Klipper ready".into());
            crate::bed_cal::open(app);
            if let Some(c) = app.bed_cal.as_mut() {
                c.show_step(1);
            }
        }),
        ("power-by-direction", |app| {
            crate::beam_dir::open(app);
        }),
        ("laser-test", |app| {
            app.phase = Phase::Device;
            app.link = Link::Connected("Klipper ready".into());
            crate::laser_test::open(app);
        }),
        ("device-connected", |app| {
            app.phase = Phase::Device;
            app.link = Link::Connected("Klipper ready".into());
            app.head_mode = Some(true);
            app.printer_macros = vec!["PRINT_START".into(), "QUAD_GANTRY_LEVEL".into()];
        }),
        ("prepare-connected", |app| {
            app.phase = Phase::Prepare;
            app.link = Link::Connected("Klipper ready".into());
            app.head_mode = Some(false);
        }),
    ];
    let small = egui::vec2(960.0, 600.0);
    let mid = egui::vec2(1280.0, 760.0);
    let only = std::env::var("STRESS_ONLY").unwrap_or_default();
    for (lang, tag) in [
        (crate::i18n::Lang::Russian, "ru"),
        (crate::i18n::Lang::English, "en"),
    ] {
        for (name, setup) in &pages {
            if !only.is_empty() && !name.contains(only.as_str()) {
                continue;
            }
            for (size, sz) in [(small, "small"), (mid, "mid")] {
                shoot_at("stress", size, &format!("{tag}-{sz}-{name}"), |app| {
                    long_names(app);
                    app.settings.language = lang;
                    setup(app);
                });
            }
        }
    }
    crate::i18n::set_language(crate::i18n::Lang::English);
}

#[test]
#[ignore]
fn screenshots() {
    shoot("0-splash-engraving", |app| {
        app.splash = Some(crate::splash::Splash::frozen(0.7));
    });
    shoot("0b-splash-ready", |app| {
        app.splash = Some(crate::splash::Splash::frozen(2.2));
    });
    shoot("1-machine", |app| app.phase = Phase::Machine);
    shoot("40-machine-in-laser-mode", |app| {
        app.phase = Phase::Machine;
        app.link = Link::Connected("Klipper ready".into());
        app.head_mode = Some(true);
    });
    shoot("1b-klipper-review", |app| {
        app.phase = Phase::Machine;
        let ctx = egui::Context::default();
        let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
        let cfg = voron_config();
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        w.draft.klipper.as_mut().unwrap().exhaust_fan = "exhaust".into();
        w.step = Step::Review;
        app.wizard = Some(w);
    });
    shoot("1c-klipper-wiring", |app| {
        app.phase = Phase::Machine;
        let mut w = Wizard::edit(
            0,
            app.settings.profiles[0].clone(),
            egui::Context::default(),
        );
        let cfg = voron_config();
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        w.draft.klipper.as_mut().unwrap().laser_pin = "toolhead:PA1".into();
        w.step = Step::Laser;
        app.wizard = Some(w);
    });
    shoot("1d-klipper-head", |app| {
        app.phase = Phase::Machine;
        let mut w = Wizard::edit(
            0,
            app.settings.profiles[0].clone(),
            egui::Context::default(),
        );
        let mut cfg = voron_config();
        cfg.settings["heater_bed"] = serde_json::json!({"heater_pin": "PA1"});
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        if let Some(k) = w.draft.klipper.as_mut() {
            k.shared_pins = true;
            k.clean_laser = true;
            k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
        }
        w.step = Step::Head;
        app.wizard = Some(w);
    });
    shoot("1e-klipper-safety", |app| {
        app.phase = Phase::Machine;
        let mut w = Wizard::edit(
            0,
            app.settings.profiles[0].clone(),
            egui::Context::default(),
        );
        let cfg = voron_config();
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        w.step = Step::Safety;
        app.wizard = Some(w);
    });
    shoot("1f-klipper-calibrations", |app| {
        app.phase = Phase::Machine;
        let mut w = Wizard::edit(
            0,
            app.settings.profiles[0].clone(),
            egui::Context::default(),
        );
        if let Some(k) = w.draft.klipper.as_mut() {
            k.shared_pins = true;
        }
        w.step = Step::Done;
        app.wizard = Some(w);
    });
    shoot("46-bed-axes", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready".into());
        app.head_mode = Some(true);
        app.status.position = Some([-13.0, 30.0, 5.0]);
        if let Some(k) = app.settings.profile_mut().klipper.as_mut() {
            k.shared_pins = true;
        }
        crate::bed_cal::open(app);
        if let Some(c) = app.bed_cal.as_mut() {
            c.show_step(0);
        }
    });
    shoot("47-rect-radius", |app| {
        app.phase = Phase::Design;
        app.settings.rect_radius_mm = 6.0;
        app.add_rect(kurbo::Rect::new(40.0, 40.0, 140.0, 100.0));
    });
    shoot("48-machine-dock", |app| {
        app.phase = Phase::Design;
        app.link = Link::Connected("Klipper ready".into());
        app.status.position = Some([120.0, 80.0, 12.0]);
        app.status.homed = Some("xyz".into());
        app.settings.dock_open = true;
        app.all_macros = vec!["PARK".into(), "PRINT_START".into(), "LIGHTS_ON".into()];
        app.printing_macros = vec!["PRINT_START".into()];
        app.filter_macros();
    });
    shoot("49-tools", |app| {
        app.phase = Phase::Design;
        app.settings.dock_open = false;
        app.tool = crate::app::Tool::Polygon;
        app.settings.poly_star = true;
        app.settings.poly_sides = 5;
        app.add_shape(crate::canvas::polygon_path(
            kurbo::Rect::new(40.0, 40.0, 120.0, 120.0),
            5,
            true,
            0.45,
        ));
    });
    shoot("50-phone-control", |app| {
        app.phase = Phase::Prepare;
        app.settings.phone_port = 0;
        app.settings.phone_control = true;
        app.phone_open = true;
        app.link = Link::Connected("Klipper ready on voron".into());
        app.status.position = Some([120.0, 80.0, 25.0]);
        app.status.homed = Some("xyz".into());
        app.printer_macros = vec!["AIR_ON".into(), "AIR_OFF".into()];
        app.settings.last_job = Some(crate::app::LastJob {
            url: app.settings.profile().connection.url().to_string(),
            file: "sign.gcode".into(),
            position: 4000,
            size: 10_000,
            done: false,
        });
        // The page's state, for looking at the phone page in a browser.
        let v = crate::remote_app::state(app);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("phone-state.json"), v.to_string()).unwrap();
    });
    shoot("2-material", |app| app.phase = Phase::Material);
    shoot("2b-material-editor", |app| {
        app.phase = Phase::Material;
        app.material_edit = Some((app.settings.materials[0].clone(), false));
    });
    shoot("3b-design-material-modified", |app| {
        app.phase = Phase::Design;
        app.selection.clear();
        if let Some(d) = app.material_draft.as_mut() {
            d.op_by_id_mut("engrave").unwrap().speed_mm_min = 2400.0;
        }
    });
    shoot("3-design", |app| {
        app.phase = Phase::Design;
        app.tool = Tool::Select;
        app.selection.truncate(1);
    });
    shoot("3c-design-problems", |app| {
        app.phase = Phase::Design;
        let green = app
            .doc
            .shapes()
            .find(|(_, s)| app.doc.layer(s.layer).map(|l| l.color) == Some(PALETTE[2]))
            .map(|(id, _)| id)
            .unwrap();
        app.doc.transform(&[green], Affine::translate((80.0, 0.0)));
        app.selection = vec![green];
        app.touched();
        app.issues_open = true;
    });
    shoot("3d-design-blueprint", |app| {
        app.phase = Phase::Design;
        app.settings.appearance.theme = crate::theme::ThemePreset::Carbon;
        app.settings.appearance.accent = crate::theme::Accent::Teal;
        app.settings.appearance.canvas.bed = crate::theme::BedStyle::Blueprint;
        app.selection.clear();
    });
    shoot("3e-design-wood", |app| {
        app.phase = Phase::Design;
        app.settings.appearance.theme = crate::theme::ThemePreset::Paper;
        app.settings.appearance.canvas.bed = crate::theme::BedStyle::Wood;
        app.selection.clear();
    });
    shoot("17-make-box", |app| {
        app.phase = Phase::Design;
        app.make = Some(crate::make_ui::MakeDialog::new(
            crate::make_ui::Kind::Box,
            3.0,
        ));
    });
    shoot("17b-make-gear", |app| {
        app.phase = Phase::Design;
        app.make = Some(crate::make_ui::MakeDialog::new(
            crate::make_ui::Kind::Gear,
            3.0,
        ));
    });
    shoot("17c-make-qr", |app| {
        app.phase = Phase::Design;
        let mut d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Qr, 3.0);
        d.qr_text = "https://github.com/MCervi42/Beamistry".into();
        app.make = Some(d);
    });
    shoot("18-node-edit", |app| {
        app.phase = Phase::Design;
        let id = app
            .doc
            .shapes()
            .find(|(_, s)| app.doc.layer(s.layer).map(|l| l.color) == Some(PALETTE[1]))
            .map(|(id, _)| id)
            .unwrap();
        app.tool = Tool::Node;
        app.selection = vec![id];
        app.canvas.nodes.shape = Some(id);
        app.canvas.nodes.selected = vec![2, 3];
        app.doc.guides = vec![
            beamistry_core::Guide::X(200.0),
            beamistry_core::Guide::Y(60.0),
        ];
    });
    shoot("19-make-added-box", |app| {
        app.phase = Phase::Prepare;
        app.new_project();
        let d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Box, 3.0);
        app.make = Some(d);
    });
    shoot("20-offset-calibration", |app| {
        app.phase = Phase::Device;
        let mut c = crate::calibrate::OffsetCal::new(app);
        c.mark_x = 2.5;
        c.mark_y = -1.2;
        app.offset_cal = Some(c);
    });
    shoot("21-history", |app| {
        app.phase = Phase::Design;
        for (i, (name, secs, ok)) in [
            ("coasters", 1260.0, true),
            ("box-80x60", 2410.0, true),
            ("logo-test", 95.0, false),
        ]
        .into_iter()
        .enumerate()
        {
            app.settings.history.push(crate::history::JobRecord {
                name: name.into(),
                machine: app.settings.profile().name.clone(),
                material: Some("Basswood plywood 3 mm · 3 mm".into()),
                started: 1_765_000_000 - i as u64 * 86_400,
                seconds: secs,
                finished: ok,
            });
        }
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Jobs;
    });
    shoot("22-cut-options", |app| {
        app.phase = Phase::Design;
        let red = app.doc.layer_for_color(PALETTE[1]);
        if let Some(l) = app.doc.layer_mut(red) {
            l.cut.tabs = 4;
            l.cut.tab_width_mm = 3.0;
            l.cut.lead_in_mm = 3.0;
            l.cut.kerf_mm = 0.15;
        }
        app.selected_layer = Some(red);
        app.selection.clear();
        app.preview = true;
        app.touched();
    });
    shoot("23-storage-tray", |app| {
        app.phase = Phase::Design;
        let mut d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Box, 3.0);
        d.store.style = beamistry_core::make::BoxStyle::Tray;
        d.store.rows = 2;
        d.store.cols = 3;
        app.make = Some(d);
    });
    shoot("23b-storage-cubby", |app| {
        app.phase = Phase::Design;
        let mut d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Box, 3.0);
        d.store.style = beamistry_core::make::BoxStyle::Cubby;
        d.store.width = 240.0;
        d.store.height = 160.0;
        d.store.rows = 2;
        d.store.cols = 2;
        app.make = Some(d);
    });
    shoot("24-foam-insert", |app| {
        app.phase = Phase::Design;
        app.make = Some(crate::make_ui::MakeDialog::new(
            crate::make_ui::Kind::Foam,
            3.0,
        ));
    });
    shoot("25-focus-slope", |app| {
        app.phase = Phase::Design;
        let mut c = crate::focus_cal::FocusCal::new(app);
        c.method = crate::focus_cal::Method::Slope;
        c.at = 35.0;
        app.focus_cal = Some(c);
    });
    shoot("25b-focus-ladder", |app| {
        app.phase = Phase::Design;
        app.focus_cal = Some(crate::focus_cal::FocusCal::new(app));
    });
    shoot("26-macro-builder", |app| {
        app.phase = Phase::Device;
        use beamistry_core::cards::{Axes, Card, Spot};
        let mut e = crate::macro_builder::MacroEditor::new();
        e.name = "Cool down and park".into();
        e.cards = vec![
            Card::LaserOff,
            Card::Device {
                device: "Exhaust".into(),
                level_pct: 100.0,
            },
            Card::Repeat {
                times: 2,
                cards: vec![
                    Card::Message {
                        text: "Cooling…".into(),
                    },
                    Card::Wait { seconds: 30.0 },
                ],
            },
            Card::WaitTemp {
                sensor: "temperature_sensor chamber".into(),
                below: true,
                value: 35.0,
            },
            Card::Home { axes: Axes::Xy },
            Card::Park {
                spot: Spot::BackRight,
            },
        ];
        e.target = vec![2];
        app.macro_editor = Some(e);
    });
    shoot("27-material-ops", |app| {
        app.phase = Phase::Material;
        app.material_edit = Some((app.settings.materials[0].clone(), false));
    });
    shoot("28-export", |app| {
        app.phase = Phase::Prepare;
        app.export_gcode();
    });
    shoot("29-project-info", |app| {
        app.phase = Phase::Design;
        app.project_notes = "Coasters for the café. Second batch: 10 % slower on the cut.".into();
        app.project_info_open = true;
    });
    shoot("30-groups-and-quick-bars", |app| {
        app.phase = Phase::Design;
        let ids = app.doc.shape_ids();
        app.doc.group(&ids[..ids.len() - 1]);
        app.selection = app.doc.with_groups(&ids[..1]);
    });
    let guide = |app: &mut App, step: usize| {
        use crate::position_guide::{Guide, Spot};
        app.selection.clear();
        app.phase = Phase::Prepare;
        app.link = Link::Connected("Klipper ready on voron".into());
        app.status.position = Some([120.0, 90.0, 22.5]);
        let mut g = Guide::new(app);
        g.step = step;
        // A piece a little bigger than recommended, placed by coordinates.
        g.piece = [g.piece[0] + 2.6, g.piece[1] + 1.4];
        g.spot = Spot::Corner([24.0, 30.0]);
        g.checked = [true, true, false, false];
        app.position_guide = Some(g);
    };
    shoot("31-guide-size", |app| guide(app, 0));
    shoot("31b-guide-place", |app| guide(app, 2));
    shoot("31c-guide-corners", |app| guide(app, 3));
    shoot("32-checklist-editor", |app| {
        app.phase = Phase::Prepare;
        let mut items = crate::app::default_checklist();
        items.push("Honeycomb cleaned of scraps".into());
        app.settings.checklist_items = Some(items);
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Jobs;
    });
    shoot("33-about", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::About;
    });
    shoot("34-follow-up-passes", |app| {
        use beamistry_core::{FollowUp, LayerMode};
        app.phase = Phase::Design;
        app.selection.clear();
        let id = app
            .doc
            .used_layers()
            .into_iter()
            .find(|(_, l)| l.mode == LayerMode::Fill)
            .map(|(id, _)| id)
            .expect("a fill layer");
        let l = app.doc.layer_mut(id).unwrap();
        l.follow_ups = vec![FollowUp::clean_up(), FollowUp::outline()];
        app.selected_layer = Some(id);
        app.preview = true;
        app.touched();
    });
    shoot("34b-follow-ups-in-material", |app| {
        use beamistry_core::{FollowUp, LayerMode};
        app.phase = Phase::Material;
        let mut m = app.settings.materials[0].clone();
        m.ops.retain(|o| o.mode == LayerMode::Fill);
        m.ops.truncate(1);
        m.ops[0].follow_ups = vec![FollowUp::clean_up(), FollowUp::outline()];
        app.material_edit = Some((m, false));
    });
    shoot("36-find-printers", |app| {
        use beamistry_drivers::discover::Found;
        use std::net::Ipv4Addr;
        app.phase = Phase::Machine;
        let mut w = Wizard::new_machine(egui::Context::default());
        w.searched = true;
        w.draft.connection = Connection::Moonraker {
            url: "192.168.1.50".into(),
        };
        w.draft.name = "voron".into();
        w.found = Some(vec![
            Found {
                address: "192.168.1.50".into(),
                host: Some("voron".into()),
                klippy_state: "ready".into(),
                ip: Ipv4Addr::new(192, 168, 1, 50),
            },
            Found {
                address: "192.168.1.73:7125".into(),
                host: Some("ender3".into()),
                klippy_state: "shutdown".into(),
                ip: Ipv4Addr::new(192, 168, 1, 73),
            },
        ]);
        app.wizard = Some(w);
    });
    shoot("37-printer-in-laser-mode", |app| {
        app.phase = Phase::Machine;
        let mut w = Wizard::new_machine(egui::Context::default());
        w.searched = true;
        w.draft.connection = Connection::Moonraker {
            url: "voron.local".into(),
        };
        w.in_laser_mode = true;
        app.wizard = Some(w);
    });
    shoot("38-z-homing-laser-head", |app| {
        app.phase = Phase::Machine;
        let ctx = egui::Context::default();
        let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
        let cfg = voron_config();
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        if let Some(k) = w.draft.klipper.as_mut() {
            k.shared_pins = true;
            k.laser_z.kind = beamistry_core::ZHomingKind::Probe;
            k.laser_z.probe_sensor_pin = "PG15".into();
            k.laser_z.probe_control_pin = "PB6".into();
            k.laser_z.probe_x_offset = -24.0;
            k.laser_z.probe_y_offset = 8.5;
        }
        w.step = Step::Head;
        app.wizard = Some(w);
    });
    shoot("38b-z-homing-inductive-sensor", |app| {
        app.phase = Phase::Machine;
        let ctx = egui::Context::default();
        let mut w = Wizard::edit(0, app.settings.profiles[0].clone(), ctx);
        let cfg = voron_config();
        w.facts = Some(beamistry_klipper::analyse(&cfg.settings, None));
        w.printer = Some(cfg);
        if let Some(k) = w.draft.klipper.as_mut() {
            k.shared_pins = true;
            k.laser_z.kind = beamistry_core::ZHomingKind::Sensor;
            k.laser_z.sensor_pin = "^PG15".into();
            k.laser_z.probe_y_offset = 25.0;
            k.laser_z.sensor_z_offset = 1.2;
        }
        w.step = Step::Head;
        app.wizard = Some(w);
    });
    for (i, style) in beamistry_core::carton::CartonStyle::ALL
        .into_iter()
        .enumerate()
    {
        shoot(
            &format!("39{}-folding-box", (b'a' + i as u8) as char),
            |app| {
                app.phase = Phase::Design;
                let mut d = crate::make_ui::MakeDialog::new(crate::make_ui::Kind::Carton, 0.5);
                d.carton.style = style;
                d.carton.window = style == beamistry_core::carton::CartonStyle::TuckEnd;
                d.carton.lid = true;
                app.make = Some(d);
            },
        );
    }
    shoot("41a-preview-layers", |app| {
        app.phase = Phase::Design;
        app.preview = true;
        app.job_preview.scheme = crate::preview::Scheme::Layer;
        app.job_preview.fraction = Some(0.55);
    });
    shoot("41b-preview-power", |app| {
        app.phase = Phase::Design;
        app.preview = true;
        app.job_preview.scheme = crate::preview::Scheme::Power;
        app.job_preview.fraction = Some(0.55);
        app.job_preview.show_gcode = true;
    });
    shoot("41c-preview-real-speed", |app| {
        app.phase = Phase::Design;
        app.preview = true;
        app.job_preview.scheme = crate::preview::Scheme::RealSpeed;
        app.job_preview.fraction = Some(0.55);
    });
    shoot("41d-preview-move-type", |app| {
        app.phase = Phase::Design;
        app.preview = true;
        app.job_preview.scheme = crate::preview::Scheme::MoveType;
        app.job_preview.fraction = Some(0.55);
        app.job_preview.show_dark = true;
    });
    shoot("42-laser-test", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready".into());
        app.head_mode = Some(true);
        crate::laser_test::open(app);
        if let Some(t) = app.laser_test.as_mut() {
            t.safe = true;
            t.show_code = true;
        }
    });
    shoot("43-negative-work-area", |app| {
        app.phase = Phase::Design;
        let p = app.settings.profile_mut();
        p.bed_x0_mm = -13.0;
        p.bed_y0_mm = -44.0;
        p.bed_width_mm = 257.0;
        p.bed_height_mm = 271.0;
    });
    shoot("44-bed-corners", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready".into());
        app.head_mode = Some(true);
        app.status.position = Some([12.0, 30.0, 5.0]);
        crate::bed_cal::open(app);
        if let Some(c) = app.bed_cal.as_mut() {
            c.show_step(1);
        }
    });
    shoot("42b-laser-pointer", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready".into());
        app.head_mode = Some(true);
        crate::laser_test::open(app);
        if let Some(t) = app.laser_test.as_mut() {
            t.kind = crate::laser_test::Kind::Pointer;
            t.power = 0.5;
        }
        app.pointer = Some((
            std::time::Instant::now() + std::time::Duration::from_secs(300),
            0.5,
        ));
    });
    shoot("45-power-by-direction", |app| {
        app.phase = Phase::Design;
        crate::beam_dir::open(app);
        if let Some(b) = app.beam_dir.as_mut() {
            b.x_pct = 15.0;
            b.y_pct = 10.0;
        }
    });
    shoot("4-prepare", |app| {
        app.selection.clear();
        app.phase = Phase::Prepare;
        app.checklist[0] = true;
        app.checklist[1] = true;
    });
    shoot("4b-position", |app| {
        use beamistry_core::placement::{Anchor, NamedPoint, PlaceMode};
        app.selection.clear();
        app.phase = Phase::Prepare;
        app.link = Link::Connected("Klipper ready".into());
        app.status.position = Some([250.0, 120.0, 0.0]);
        app.settings.placement.mode = PlaceMode::AtPoint;
        app.settings.placement.anchor = Anchor::Center;
        app.settings.placement.point = Some([190.0, 170.0]);
        app.settings.material_area = Some([60.0, 60.0, 330.0, 290.0]);
        app.settings.profiles[0].saved_points.push(NamedPoint {
            name: "Jig corner".into(),
            x: 20.0,
            y: 20.0,
        });
    });
    shoot("5-run", |app| {
        app.phase = Phase::Run;
        app.job_preview.fraction = Some(0.6);
    });
    shoot("5b-run-live", |app| {
        app.phase = Phase::Run;
        app.link = Link::Connected("Klipper ready on voron".into());
        app.job_running = true;
        app.status.state = "printing".into();
        app.status.homed = Some("xyz".into());
        app.status.progress = Some(0.45);
        app.status.position = Some([120.0, 215.0, 0.0]);
        app.job_started = Some(std::time::Instant::now());
    });
    shoot("6-device", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready on voron".into());
        app.status = beamistry_drivers::MachineStatus {
            state: "standby".into(),
            position: Some([175.0, 175.0, 25.5]),
            progress: None,
            job_file: None,
            homed: Some("xyz".into()),
            temps: vec![
                beamistry_drivers::Temperature {
                    name: "extruder".into(),
                    actual: 31.2,
                    target: Some(0.0),
                },
                beamistry_drivers::Temperature {
                    name: "heater_bed".into(),
                    actual: 24.8,
                    target: Some(0.0),
                },
                beamistry_drivers::Temperature {
                    name: "temperature_sensor chamber".into(),
                    actual: 23.1,
                    target: None,
                },
            ],
        };
        app.printer_macros = vec![
            "PRINT_START".into(),
            "PRINT_END".into(),
            "BED_MESH_CALIBRATE".into(),
            "T0".into(),
            "T1".into(),
        ];
        app.device_levels.insert(1, 0.6);
    });
    shoot("7-settings-light", |app| {
        app.phase = Phase::Design;
        app.settings.appearance.theme = crate::theme::ThemePreset::Daylight;
        app.settings.appearance.accent = crate::theme::Accent::Blue;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Machine;
    });
    shoot("7b-appearance", |app| {
        app.phase = Phase::Design;
        app.settings.appearance.theme = crate::theme::ThemePreset::Midnight;
        app.settings.appearance.canvas.bed = crate::theme::BedStyle::Blueprint;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Appearance;
    });
    shoot("8-pcb", |app| {
        app.phase = Phase::Design;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pcb");
        let files = beamistry_pcb::PcbFiles {
            copper: std::fs::read_to_string(dir.join("demo-F_Cu.gbr")).unwrap(),
            outline: Some(std::fs::read_to_string(dir.join("demo-Edge_Cuts.gbr")).unwrap()),
            drills: Some(std::fs::read_to_string(dir.join("demo.drl")).unwrap()),
            silkscreen: Some(std::fs::read_to_string(dir.join("demo-F_Silkscreen.gbr")).unwrap()),
        };
        let mut d = crate::pcb_dialog::PcbDialog::default();
        d.copper = Some(dir.join("demo-F_Cu.gbr"));
        d.outline = Some(dir.join("demo-Edge_Cuts.gbr"));
        d.drills = Some(dir.join("demo.drl"));
        d.silkscreen = Some(dir.join("demo-F_Silkscreen.gbr"));
        d.result = Some(beamistry_pcb::build(&files, &d.settings).unwrap());
        app.pcb = Some(d);
    });
    shoot("9-image", |app| {
        app.phase = Phase::Design;
        app.selection.clear();
        // A radial gradient with a dark ring, as a PNG.
        let img = image::GrayImage::from_fn(300, 200, |x, y| {
            let (dx, dy) = (x as f64 - 150.0, y as f64 - 100.0);
            let r = (dx * dx + dy * dy).sqrt();
            let v = if (60.0..70.0).contains(&r) {
                0.0
            } else {
                (r / 180.0 * 255.0).min(255.0)
            };
            image::Luma([v as u8])
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let path = std::env::temp_dir().join("beamistry-gradient.png");
        std::fs::write(&path, png).unwrap();
        app.import_path(&path);
        let ids = app.selection.clone();
        app.doc.transform(&ids, Affine::translate((200.0, 160.0)));
        app.touched();
        app.notice = None;
    });
    shoot("11-text", |app| {
        app.phase = Phase::Design;
        while app.fonts.is_scanning() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        app.current_color = PALETTE[1];
        app.add_text_at(kurbo::Point::new(60.0, 60.0));
        let id = app.selection[0];
        let mut t = app.doc.shape(id).unwrap().text.clone().unwrap();
        t.content = "Beamistry".into();
        t.height_mm = 24.0;
        app.edit_text(id, t);
        app.focus_text = false;
        let fill = app.doc.layer_for_color(PALETTE[1]);
        if let Some(l) = app.doc.layer_mut(fill) {
            l.mode = LayerMode::Fill;
            l.fill.angle_deg = 45.0;
        }
        app.touched();
    });
    shoot("12-image-result", |app| {
        app.phase = Phase::Design;
        app.selection.clear();
        let img = image::GrayImage::from_fn(300, 200, |x, y| {
            let (dx, dy) = (x as f64 - 150.0, y as f64 - 100.0);
            let r = (dx * dx + dy * dy).sqrt();
            image::Luma([(r / 180.0 * 255.0).min(255.0) as u8])
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let path = std::env::temp_dir().join("beamistry-gradient2.png");
        std::fs::write(&path, png).unwrap();
        app.import_path(&path);
        let ids = app.selection.clone();
        app.doc
            .transform(&ids, Affine::translate((200.0, 160.0)) * Affine::scale(3.0));
        let layer = app.doc.shape(ids[0]).unwrap().layer;
        if let Some(l) = app.doc.layer_mut(layer) {
            l.settings.interval_mm = 0.4;
            l.image.dither = beamistry_core::DitherKind::Atkinson;
            l.image.contrast = 20.0;
        }
        app.show_image_result = true;
        app.touched();
        app.notice = None;
    });
    shoot("13-russian", |app| {
        app.settings.language = crate::i18n::Lang::Russian;
        app.phase = Phase::Prepare;
        app.selection.clear();
    });
    shoot("14-chinese", |app| {
        app.settings.language = crate::i18n::Lang::Chinese;
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Machine;
    });
    shoot("51-settings-editing", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Editing;
    });
    shoot("52-settings-updates", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Updates;
    });
    shoot("53-dock-attached", |app| {
        app.phase = Phase::Prepare;
        app.link = Link::Connected("Klipper ready".into());
        app.status.position = Some([120.0, 80.0, 0.0]);
        app.settings.dock_open = true;
        app.settings.dock_side = crate::dock::DockSide::Left;
    });
    shoot("54-point-menu", |app| {
        app.selection.clear();
        app.phase = Phase::Prepare;
        app.link = Link::Connected("Klipper ready".into());
        app.status.position = Some([120.0, 80.0, 0.0]);
        app.status.homed = Some("xyz".into());
        let b = app.placed_bounds().unwrap();
        let k = crate::bed_points::KeyPoint {
            at: kurbo::Point::new(b.x0, b.y1),
            what: "Corner",
            of: b,
            whole_job: true,
        };
        app.bed_points.open = Some((k, egui::pos2(420.0, 260.0)));
    });
    shoot("55-place-at-laser", |app| {
        app.selection.clear();
        app.phase = Phase::Prepare;
        app.link = Link::Connected("Klipper ready".into());
        app.status.position = Some([120.0, 80.0, 0.0]);
        app.place_method = crate::position::PlaceMethod::AtLaser;
        app.settings.placement.mode = beamistry_core::placement::PlaceMode::AtPoint;
        app.settings.placement.point = Some([120.0, 80.0]);
    });
    shoot("56-safety-notes", |app| {
        app.phase = Phase::Machine;
        app.settings.ack_version = 0;
    });
    shoot("57-tour-offer", |app| {
        app.phase = Phase::Machine;
        app.settings.tour_offered = false;
    });
    shoot("58-tour-design", |app| {
        app.phase = Phase::Design;
        crate::welcome::Tour::start(app);
        app.tour.step = Some(3);
    });
    shoot("59-tour-prepare", |app| {
        app.phase = Phase::Prepare;
        crate::welcome::Tour::start(app);
        app.tour.step = Some(7);
    });
    shoot("60-settings-machine", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Machine;
    });
    shoot_hover("61-explained-offset", "Laser offset", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Machine;
    });
    shoot_hover("62-explained-power", "Power", |app| {
        app.phase = Phase::Material;
        app.material_edit = Some((app.settings.materials[0].clone(), false));
    });
    shoot("63-settings-explained", |app| {
        app.phase = Phase::Design;
        app.explain_open = true;
        app.explain_topic = "kerf";
    });
    shoot("15-settings", |app| {
        app.phase = Phase::Design;
        app.settings_open = true;
        app.settings_tab = crate::settings::Tab::Jobs;
    });
    shoot("16-head", |app| {
        app.phase = Phase::Device;
        app.link = Link::Connected("Klipper ready on hermit".into());
        let k = app.settings.profiles[0]
            .klipper
            .get_or_insert_with(Default::default);
        k.shared_pins = true;
        k.head_sections = vec![
            "extruder".into(),
            "heater_fan nozzle_cooling_fan".into(),
            "tmc2209 extruder".into(),
        ];
        app.printer_macros = vec!["PRINT_START".into()];
        app.head_confirm = Some(true);
    });
    shoot("10-tools", |app| {
        app.phase = Phase::Design;
        app.tools = Some(crate::tools::ToolDialog::grid(app));
    });
}

/// The material grid lands in the design with one layer per square.
#[test]
#[ignore]
fn test_grid_adds_layers() {
    use egui_kittest::kittest::Queryable;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| App::new(cc));
    harness.run_steps(2);
    harness.state_mut().phase = Phase::Design;
    harness.state_mut().tools = Some(crate::tools::ToolDialog::grid(harness.state()));
    // Dialogs size themselves over the first frames.
    harness.run_steps(5);
    harness.get_by_label("Add to design").click();
    harness.run_steps(3);
    let app = harness.state();
    assert!(app.tools.is_none(), "dialog closes");
    assert_eq!(app.doc.layers().count(), 5 * 5 + 1);
    assert!(app.doc.shape_count() > 25);
}

/// Adding a PCB creates the clear, edge and reference layers.
#[test]
#[ignore]
fn pcb_adds_layers() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            machines(&mut app);
            app.phase = Phase::Design;
            app
        });
    harness.run_steps(2);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pcb");
    let files = beamistry_pcb::PcbFiles {
        copper: std::fs::read_to_string(dir.join("demo-F_Cu.gbr")).unwrap(),
        outline: Some(std::fs::read_to_string(dir.join("demo-Edge_Cuts.gbr")).unwrap()),
        drills: None,
        silkscreen: Some(std::fs::read_to_string(dir.join("demo-F_Silkscreen.gbr")).unwrap()),
    };
    let mut d = crate::pcb_dialog::PcbDialog::default();
    d.result = Some(beamistry_pcb::build(&files, &d.settings).unwrap());
    harness.state_mut().pcb = Some(d);
    harness.run_steps(2);
    use egui_kittest::kittest::Queryable;
    harness.get_by_label("Add to design").click();
    harness.run_steps(2);
    let app = harness.state();
    let names: Vec<String> = app.doc.layers().map(|(_, l)| l.name.clone()).collect();
    assert!(names.contains(&"PCB clear".to_string()), "{names:?}");
    assert!(names.contains(&"PCB edges".to_string()));
    let reference = app
        .doc
        .layers()
        .find(|(_, l)| l.name.starts_with("PCB copper"))
        .unwrap()
        .1;
    assert!(!reference.enabled, "reference layer is not cut");
    assert!(names.contains(&"PCB silkscreen".to_string()), "{names:?}");
    // The board's layers came in as one group: they move together.
    let ids = app.doc.shape_ids();
    assert!(ids.len() >= 3);
    let g = app.doc.shape(ids[0]).unwrap().group;
    assert!(g.is_some() && ids.iter().all(|id| app.doc.shape(*id).unwrap().group == g));
    let stats = beamistry_plan::stats(
        &beamistry_plan::plan(&app.doc, &beamistry_plan::PlanOptions::default()),
        &beamistry_plan::PlanOptions::default(),
    );
    assert!(
        stats.cut_mm > 100.0,
        "PCB produces laser moves: {}",
        stats.cut_mm
    );
}

/// Drives the canvas with simulated mouse input.
#[test]
#[ignore]
fn draw_select_and_move() {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            machines(&mut app);
            app.phase = Phase::Design;
            app
        });
    harness.run_steps(3);

    let drag = |h: &mut Harness<'_, App>, from: Pos2, to: Pos2| {
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.input_mut().events.push(Event::PointerMoved(from));
        h.run_steps(1);
        h.input_mut().events.push(press(from, true));
        h.run_steps(1);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            h.input_mut()
                .events
                .push(Event::PointerMoved(from + (to - from) * t));
            h.run_steps(1);
        }
        h.input_mut().events.push(press(to, false));
        h.run_steps(2);
    };

    harness.state_mut().tool = Tool::Rect;
    drag(
        &mut harness,
        Pos2::new(400.0, 400.0),
        Pos2::new(550.0, 500.0),
    );
    assert_eq!(harness.state().doc.shape_count(), 1, "rectangle drawn");
    let before = harness.state().doc.bounds().unwrap();
    assert!(
        before.width() > 10.0 && before.height() > 10.0,
        "{before:?}"
    );

    harness.state_mut().tool = Tool::Select;
    harness.state_mut().selection.clear();
    drag(
        &mut harness,
        Pos2::new(400.0, 450.0),
        Pos2::new(500.0, 450.0),
    );
    let after = harness.state().doc.bounds().unwrap();
    assert!(
        after.x0 > before.x0 + 10.0,
        "moved right: {before:?} -> {after:?}"
    );
    assert!((after.y0 - before.y0).abs() < 0.5, "not moved vertically");
    assert_eq!(
        harness.state().selection.len(),
        1,
        "dragged shape is selected"
    );

    harness.state_mut().undo();
    let undone = harness.state().doc.bounds().unwrap();
    assert!((undone.x0 - before.x0).abs() < 1e-6);
}

/// Clicking through the phase bar reaches every step.
#[test]
#[ignore]
fn phase_bar_navigation() {
    use egui_kittest::kittest::Queryable;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            sample(&mut app);
            app.phase = Phase::Machine;
            app
        });
    harness.run_steps(2);
    for (label, phase) in [
        ("Next: Material ›", Phase::Material),
        ("Next: Design ›", Phase::Design),
        ("Next: Prepare ›", Phase::Prepare),
    ] {
        harness.get_by_label(label).click();
        harness.run_steps(2);
        assert_eq!(harness.state().phase, phase);
    }
    harness.get_by_label("‹ Design").click();
    harness.run_steps(2);
    assert_eq!(harness.state().phase, Phase::Design);
    assert!(
        !harness.state().preview,
        "back in Design the preview is off"
    );
}

/// The Edit and Delete buttons on the machine cards get their clicks (the
/// card's own click used to swallow them).
#[test]
#[ignore]
fn machine_cards_edit_and_delete() {
    use egui_kittest::kittest::Queryable;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = App::new(cc);
            machines(&mut app);
            app.settings.active_profile = 1;
            app.phase = Phase::Machine;
            app
        });
    harness.run_steps(3);
    let n = harness.state().settings.profiles.len();
    assert!(n >= 2);
    // Below the menu bar (which has an Edit menu too).
    harness
        .get_all_by_label("Edit")
        .find(|n| n.rect().min.y > 120.0)
        .unwrap()
        .click();
    harness.run_steps(3);
    {
        let app = harness.state();
        assert_eq!(app.wizard.as_ref().and_then(|w| w.index), Some(0));
        assert_eq!(
            app.settings.active_profile, 1,
            "Edit doesn't switch machines"
        );
    }
    harness.state_mut().wizard = None;
    harness.run_steps(3);
    harness
        .get_all_by_label("Delete")
        .find(|n| n.rect().min.y > 120.0)
        .unwrap()
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().machine_delete, Some(0));
    // The dialog's own Delete button is the last one.
    harness.get_all_by_label("Delete").last().unwrap().click();
    harness.run_steps(3);
    let app = harness.state();
    assert_eq!(app.settings.profiles.len(), n - 1);
    assert_eq!(app.machine_delete, None);
    assert_eq!(
        app.settings.active_profile, 0,
        "the machine in use stays in use"
    );
}

/// Every explanation card, in the dark and the light theme, as one sheet
/// each in `target/help/`.
#[test]
#[ignore]
fn help_cards() {
    let ids: Vec<&'static str> = crate::help::groups()
        .into_iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    for (name, preset, lang) in [
        (
            "dark",
            crate::theme::ThemePreset::default(),
            crate::i18n::Lang::English,
        ),
        (
            "light",
            crate::theme::ThemePreset::Daylight,
            crate::i18n::Lang::English,
        ),
        (
            "russian",
            crate::theme::ThemePreset::default(),
            crate::i18n::Lang::Russian,
        ),
    ] {
        crate::i18n::set_language(lang);
        let cols = 6;
        let rows = ids.len().div_ceil(cols);
        let ids2 = ids.clone();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(
                cols as f32 * 350.0 + 20.0,
                rows as f32 * 360.0 + 20.0,
            ))
            .wgpu()
            .build_ui(move |ui| {
                let a = crate::theme::Appearance {
                    theme: preset,
                    ..Default::default()
                };
                crate::theme::apply(ui.ctx(), &a);
                egui::Frame::new()
                    .fill(crate::theme::bg())
                    .inner_margin(10)
                    .show(ui, |ui| {
                        egui::Grid::new("cards")
                            .spacing(egui::vec2(14.0, 14.0))
                            .show(ui, |ui| {
                                for (n, id) in ids2.iter().enumerate() {
                                    ui.vertical(|ui| {
                                        ui.set_min_height(340.0);
                                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                                            crate::help::card(
                                                ui,
                                                &crate::help::topic(id).unwrap(),
                                                320.0,
                                            );
                                        });
                                    });
                                    if n % cols == cols - 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });
        harness.run_steps(3);
        let img = harness.render().expect("render");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/help");
        std::fs::create_dir_all(&dir).unwrap();
        img.save(dir.join(format!("cards-{name}.png"))).unwrap();
    }
    crate::i18n::set_language(crate::i18n::Lang::English);
}
