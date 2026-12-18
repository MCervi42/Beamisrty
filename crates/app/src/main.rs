// SPDX-License-Identifier: AGPL-3.0-or-later
//! Beamistry desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

mod app;
mod art;
mod backups;
mod beam_dir;
mod bed_cal;
mod bed_points;
mod calc;
mod calib_list;
mod calibrate;
mod canvas;
mod controls;
mod device_page;
mod dock;
mod edit;
mod export_ui;
mod focus_cal;
mod follow_ui;
mod fonts;
mod help;
mod history;
mod hud;
mod i18n;
mod icons;
mod illustrate;
mod issues;
mod laser_test;
mod layer_opts;
mod macro_builder;
mod make_ui;
mod materials_ui;
mod nodes;
mod pages;
mod panels;
mod pcb_dialog;
mod pics;
mod position;
mod position_guide;
mod preview;
mod project_ui;
mod quickbar;
mod remote;
mod remote_app;
mod settings;
mod setup_wizard;
mod snap;
mod splash;
mod stl_ui;
mod store;
mod templates;
mod theme;
mod tools;
mod update;
mod webcam;
mod welcome;
mod workflow;

#[cfg(test)]
mod screenshot_tests;

/// The window and Dock/taskbar icon.
fn icon() -> egui::IconData {
    let png = include_bytes!("../assets/icon-256.png");
    match image::load_from_memory(png) {
        Ok(img) => {
            let rgba = img.into_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    env_logger::init();
    update::clean_up_after_update();
    // Settings from before the rename to Beamistry.
    if let Some(dir) = store::migrate_old_folder() {
        log::info!("copied the OpenLaser settings to {}", dir.display());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Beamistry")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Beamistry",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
