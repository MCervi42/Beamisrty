// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenLaser desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

mod app;
mod backups;
mod calibrate;
mod canvas;
mod controls;
mod device_page;
mod edit;
mod export_ui;
mod focus_cal;
mod follow_ui;
mod fonts;
mod history;
mod hud;
mod i18n;
mod icons;
mod issues;
mod macro_builder;
mod make_ui;
mod materials_ui;
mod nodes;
mod pages;
mod panels;
mod pcb_dialog;
mod position;
mod position_guide;
mod project_ui;
mod quickbar;
mod settings;
mod setup_wizard;
mod snap;
mod splash;
mod store;
mod templates;
mod theme;
mod tools;
mod update;
mod webcam;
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenLaser")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "OpenLaser",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
