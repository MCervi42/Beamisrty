// SPDX-License-Identifier: AGPL-3.0-or-later
//! Application state, menus, shortcuts and file handling.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use beamistry_core::materials::UserMaterial;
use beamistry_core::{
    Document, History, LayerId, LayerMode, MachineProfile, MaterialChoice, Operation, ShapeId,
    PALETTE,
};
use beamistry_drivers::{Command, Event, MachineHandle, MachineStatus};
use beamistry_plan::{PlanOptions, Stats, Toolpath};
use egui::{Key, KeyboardShortcut, Modifiers};
use kurbo::{Affine, Point, Rect};
use serde::{Deserialize, Serialize};

use crate::canvas::{CanvasState, View};
use crate::i18n::{tf, tr};
use crate::{canvas, pages, panels, theme, workflow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Rect,
    Ellipse,
    Text,
    /// Edit the points of a shape.
    Node,
    /// Straight lines and polylines: drag for one line, click point by point.
    Line,
    /// Regular polygons and stars, dragged out like an ellipse.
    Polygon,
    /// Measure a distance and angle; draws nothing.
    Measure,
}

/// Every file kind the Import command opens.
pub const IMPORT_EXTS: &[&str] = &[
    "svg", "dxf", "plt", "hpgl", "hgl", "nc", "gcode", "ngc", "tap", "cnc", "gc", "stl", "gbr",
    "ger", "gtl", "gbl", "gko", "gm1", "gto", "gbo", "drl", "xln", "png", "jpg", "jpeg", "bmp",
    "gif",
];

/// Gerber and drill files: opened in PCB mode.
pub const PCB_EXTS: &[&str] = &[
    "gbr", "ger", "gtl", "gbl", "gko", "gm1", "gto", "gbo", "drl", "xln",
];

/// The steps of a job, left to right in the phase bar. Users can jump to
/// any of them at any time; the order is a guide, not a lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Machine,
    Material,
    Design,
    Prepare,
    Run,
    /// The machine's own page (like the Device tab in slicers). Not part of
    /// the step-by-step flow.
    Device,
}

impl Phase {
    pub const ALL: [Phase; 5] = [
        Phase::Machine,
        Phase::Material,
        Phase::Design,
        Phase::Prepare,
        Phase::Run,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Phase::Machine => crate::i18n::t("Machine"),
            Phase::Material => crate::i18n::t("Material"),
            Phase::Design => crate::i18n::t("Design"),
            Phase::Prepare => crate::i18n::t("Prepare"),
            Phase::Run => crate::i18n::t("Run"),
            Phase::Device => crate::i18n::t("Device"),
        }
    }

    pub fn next(self) -> Option<Phase> {
        let i = Phase::ALL.iter().position(|&p| p == self)?;
        Phase::ALL.get(i + 1).copied()
    }

    pub fn prev(self) -> Option<Phase> {
        let i = Phase::ALL.iter().position(|&p| p == self)?;
        i.checked_sub(1).and_then(|i| Phase::ALL.get(i).copied())
    }
}

/// Items the user confirms before every job.
pub const CHECKLIST: [&str; 4] = [
    "Safety glasses on, rated for this laser",
    "Exhaust or ventilation running",
    "Material flat, secured and in focus",
    "Fire extinguisher at hand; I'll stay with the machine",
];
/// The built-in checklist in the user's language.
pub fn default_checklist() -> Vec<String> {
    CHECKLIST.iter().map(|s| tr(s).to_string()).collect()
}

/// Extra item on toolchangers.
pub const CHECKLIST_TOOLCHANGER: &str = "Other tools parked and hotends cooling";

/// The job last run on the printer and how far it got, so it can continue
/// after an interruption (power cut, Klipper error, cancelled by mistake).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LastJob {
    /// The printer's address.
    pub url: String,
    /// The file on the printer.
    pub file: String,
    /// Bytes read when last seen.
    pub position: u64,
    pub size: u64,
    /// Finished: nothing to continue.
    pub done: bool,
}

impl LastJob {
    pub fn fraction(&self) -> f64 {
        if self.size == 0 {
            0.0
        } else {
            self.position as f64 / self.size as f64
        }
    }
}

/// Seconds since 1970.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Settings kept between runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<MachineProfile>,
    pub active_profile: usize,
    pub jog_step_mm: f64,
    /// Corner radius for new rectangles, mm.
    pub rect_radius_mm: f64,
    /// Corners of new polygons, and whether they're stars (with the inner
    /// points at `star_inner` of the outer radius).
    pub poly_sides: u32,
    pub poly_star: bool,
    pub star_inner: f64,
    pub jog_feed_mm_min: f64,
    /// Require the pre-start checklist before every job.
    pub confirm_start: bool,
    /// The pre-start checklist and the safety reminders before a job.
    /// Off: Start starts at once.
    pub safety_prompts: bool,
    /// Show the printer's printing macros (extruder, filament…) too.
    pub show_print_macros: bool,
    /// Backup sets Beamistry keeps on the printer (0: all).
    pub backups_keep: usize,
    /// The last job and how far it got.
    pub last_job: Option<LastJob>,
    /// Phone control: the app serves a page on the local network.
    pub phone_control: bool,
    pub phone_port: u16,
    /// The secret part of the phone page's address.
    pub phone_key: String,
    /// The machine controls panel over the canvas is open.
    pub dock_open: bool,
    /// Where the machine controls panel sits.
    pub dock_side: crate::dock::DockSide,
    /// Arrow keys move the selection this far, mm; with Shift, `nudge_big_mm`.
    pub nudge_mm: f64,
    pub nudge_big_mm: f64,
    /// Each paste lands this far from the last, mm.
    pub paste_offset_mm: f64,
    /// Undo steps kept.
    pub undo_steps: usize,
    /// Mouse-wheel zoom speed (1 = normal) and direction.
    pub zoom_speed: f64,
    pub invert_zoom: bool,
    /// Seconds before tooltips show.
    pub tooltip_delay_s: f32,
    /// The pointer turns itself off after this long, minutes.
    pub pointer_minutes: f64,
    /// Reconnect by itself when the connection drops, for this long (s).
    pub auto_reconnect: bool,
    pub reconnect_s: u64,
    /// Cutting moves to go back when continuing an interrupted job.
    pub continue_back: usize,
    /// Check for updates once a day while Beamistry is open.
    pub update_daily: bool,
    /// A version the user chose to skip.
    pub update_skip: String,
    /// When updates were last checked (seconds since 1970).
    pub update_last: u64,
    /// Skip the welcome steps and open straight into Design.
    pub start_in_design: bool,
    /// The user's own pre-start checklist; `None` for the built-in one.
    pub checklist_items: Option<Vec<String>>,
    pub appearance: theme::Appearance,
    /// Z jog step, mm.
    pub z_step_mm: f64,
    /// Where jobs run on the machine.
    pub placement: beamistry_core::placement::Placement,
    /// The piece of material on the bed (x0, y0, x1, y1), mm, if marked.
    pub material_area: Option<[f64; 4]>,
    /// The user's materials.
    pub materials: Vec<UserMaterial>,
    pub language: crate::i18n::Lang,
    /// Look for a new version when Beamistry starts.
    pub check_updates: bool,
    /// Offer test versions (pre-releases) too.
    pub update_prereleases: bool,
    /// What dragged things snap to.
    pub snap: crate::snap::SnapSettings,
    /// Jobs run, newest first.
    pub history: Vec<crate::history::JobRecord>,
    /// The "how it works" strip on the Machine page was closed.
    pub intro_hidden: bool,
    /// Which safety notes were acknowledged (see `welcome::ACK_VERSION`).
    pub ack_version: u32,
    /// The guided tour was offered (taken or not).
    pub tour_offered: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            active_profile: 0,
            jog_step_mm: 10.0,
            rect_radius_mm: 0.0,
            poly_sides: 6,
            poly_star: false,
            star_inner: 0.5,
            jog_feed_mm_min: 3000.0,
            confirm_start: true,
            safety_prompts: true,
            backups_keep: 10,
            last_job: None,
            phone_control: false,
            phone_port: 8765,
            phone_key: String::new(),
            show_print_macros: false,
            dock_side: crate::dock::DockSide::Floating,
            nudge_mm: 1.0,
            nudge_big_mm: 10.0,
            paste_offset_mm: 5.0,
            undo_steps: 200,
            zoom_speed: 1.0,
            invert_zoom: false,
            tooltip_delay_s: 0.5,
            pointer_minutes: 10.0,
            auto_reconnect: true,
            reconnect_s: 120,
            continue_back: 10,
            update_daily: true,
            update_skip: String::new(),
            update_last: 0,
            dock_open: true,
            start_in_design: false,
            checklist_items: None,
            appearance: theme::Appearance::default(),
            z_step_mm: 1.0,
            placement: Default::default(),
            material_area: None,
            materials: Vec::new(),
            language: Default::default(),
            check_updates: true,
            update_prereleases: true,
            snap: Default::default(),
            history: Vec::new(),
            intro_hidden: false,
            ack_version: 0,
            tour_offered: false,
        }
    }
}

impl Settings {
    /// The machine in use. A default one is used until the user adds one.
    pub fn profile(&self) -> &MachineProfile {
        static DEFAULT: std::sync::OnceLock<MachineProfile> = std::sync::OnceLock::new();
        self.profiles
            .get(self.active_profile)
            .unwrap_or_else(|| DEFAULT.get_or_init(MachineProfile::default))
    }

    pub fn has_machine(&self) -> bool {
        !self.profiles.is_empty()
    }

    /// The machine in use, to change. Adds a default one if there's none.
    pub fn profile_mut(&mut self) -> &mut MachineProfile {
        if self.profiles.is_empty() {
            self.profiles.push(MachineProfile::default());
            self.active_profile = 0;
        }
        let i = self.active_profile.min(self.profiles.len() - 1);
        &mut self.profiles[i]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Disconnected,
    Connecting,
    Connected(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticeKind {
    Info,
    Error,
}

/// The cached toolpath for the current document.
fn build_plan(doc: &Document, opts: &PlanOptions, rev: u64) -> Planned {
    let toolpath = beamistry_plan::plan(doc, opts);
    let stats = beamistry_plan::stats(&toolpath, opts);
    Planned {
        rev,
        toolpath,
        stats,
    }
}

/// Switches the interface language, adding a font with Chinese characters
/// from the system the first time it's needed.
fn apply_language(ctx: &egui::Context, lang: crate::i18n::Lang, cjk_loaded: &mut bool) {
    crate::i18n::set_language(lang);
    if lang.needs_cjk() && !*cjk_loaded {
        *cjk_loaded = true;
        if let Some((data, index)) = crate::i18n::cjk_font() {
            let mut fd = egui::FontData::from_owned(data);
            fd.index = index;
            let families = [egui::FontFamily::Proportional, egui::FontFamily::Monospace]
                .into_iter()
                .map(|family| egui::epaint::text::InsertFontFamily {
                    family,
                    priority: egui::epaint::text::FontPriority::Lowest,
                })
                .collect();
            ctx.add_font(egui::epaint::text::FontInsert::new(
                "system-cjk",
                fd,
                families,
            ));
        } else {
            log::warn!("No font with Chinese characters found on this system");
        }
    }
    ctx.request_repaint();
}

pub struct Planned {
    pub rev: u64,
    pub toolpath: Toolpath,
    pub stats: Stats,
}

pub struct App {
    pub doc: Document,
    pub history: History,
    /// Bumped on every change, so caches know when to rebuild.
    pub rev: u64,
    pub saved_rev: u64,
    pub project_path: Option<PathBuf>,

    pub selection: Vec<ShapeId>,
    pub current_color: [u8; 3],
    pub selected_layer: Option<LayerId>,
    pub tool: Tool,
    pub view: View,
    pub canvas: CanvasState,
    pub preview: bool,
    /// Show images as they will burn instead of the original picture.
    pub show_image_result: bool,
    /// Frame with the low-power pointer (when the machine has one set).
    pub frame_pointer: bool,
    /// Put the keyboard focus in the text box (after creating text).
    pub focus_text: bool,
    /// The job preview: what's shown, playback, the simulated job.
    pub job_preview: crate::preview::State,
    planned: Option<Planned>,
    /// A toolpath being built in the background: (document revision, result).
    plan_task: Option<(u64, std::sync::mpsc::Receiver<Planned>)>,
    /// Arrange dialogs (offset, array, trace).
    pub edit: crate::edit::EditState,
    pub issues_cache: Option<(crate::issues::CacheKey, Vec<crate::issues::Issue>)>,
    /// The issues list on the canvas is open.
    pub issues_open: bool,
    /// The boot screen, while it shows.
    pub splash: Option<crate::splash::Splash>,
    pub phase: Phase,
    pub checklist: Vec<bool>,
    /// Document revision that was last framed on the machine.
    pub framed_rev: Option<u64>,
    /// Where the job was placed when it was last framed.
    pub framed_offset: Option<kurbo::Vec2>,
    applied_lang: Option<crate::i18n::Lang>,
    cjk_loaded: bool,
    pub job_started: Option<Instant>,
    pub job_estimate_s: f64,
    pub job_done: bool,
    pub wizard: Option<crate::setup_wizard::Wizard>,
    /// The chosen material as being edited in Design (slicer style): saved
    /// to the library only with Save.
    pub material_draft: Option<UserMaterial>,
    /// The material editor window: (material, is it new).
    pub material_edit: Option<(UserMaterial, bool)>,
    /// The phase to return to from the Device page.
    pub last_flow_phase: Phase,
    pub settings_open: bool,
    /// Help › Settings explained, and the topic it shows.
    pub explain_open: bool,
    pub explain_topic: &'static str,
    pub settings_tab: crate::settings::Tab,
    pub pcb: Option<crate::pcb_dialog::PcbDialog>,
    pub tools: Option<crate::tools::ToolDialog>,
    /// The low-power pointer: when it turns itself off, and its power.
    pub pointer: Option<(Instant, f64)>,
    /// Where the head really is after moving past the limits in the bed
    /// guide (Klipper's own position is shifted then).
    pub free_pos: Option<[f64; 2]>,
    /// Motors were turned off to move the head by hand: these axes must be
    /// homed before anything moves ("xy" or "xyz").
    pub must_home: Option<&'static str>,
    /// The connection dropped on its own (a Klipper restart, say): when to
    /// try again, and when to stop trying.
    pub reconnect: Option<(std::time::Instant, std::time::Instant)>,
    /// Copied shapes (with their layers), and how many times they were
    /// pasted, so each paste lands a little further on.
    pub clipboard: Vec<(beamistry_core::Shape, beamistry_core::Layer)>,
    /// The phone page's server while phone control is on.
    pub remote: Option<crate::remote::Remote>,
    /// Why it couldn't start (port, message).
    pub remote_error: Option<(u16, String)>,
    /// The job outline for the phone, by (revision, placement).
    pub remote_outline: Option<((u64, [f64; 2]), String)>,
    /// The Phone control window is open.
    pub phone_open: bool,
    /// How the job is being placed (Prepare).
    pub place_method: crate::position::PlaceMethod,
    /// Clickable points of the job on the bed.
    pub bed_points: crate::bed_points::Points,
    /// The guided tour.
    pub tour: crate::welcome::Tour,
    /// Job speed set from the phone, % (Klipper's M220).
    pub speed_factor: f64,
    /// Tidying older loose backup files on the printer after connecting.
    pub backup_tidy: Option<std::sync::mpsc::Receiver<Result<usize, String>>>,
    pub pastes: u32,
    /// The motors-off question is open.
    pub motors_off_ask: bool,
    /// An STL waiting for its outline-or-section choice.
    pub stl: Option<crate::stl_ui::StlImport>,
    /// The power-by-direction window, when open.
    pub beam_dir: Option<crate::beam_dir::BeamDir>,
    /// The bed corner guide, when open.
    pub bed_cal: Option<crate::bed_cal::BedCal>,
    /// The laser test window, when open.
    pub laser_test: Option<crate::laser_test::LaserTest>,
    /// The Make window.
    pub make: Option<crate::make_ui::MakeDialog>,
    pub offset_cal: Option<crate::calibrate::OffsetCal>,
    pub export: Option<crate::export_ui::ExportDialog>,
    pub focus_cal: Option<crate::focus_cal::FocusCal>,
    pub position_guide: Option<crate::position_guide::Guide>,
    /// Waiting for a probe result to calibrate the probe offset.
    pub probe_waiting: bool,
    /// The user's notes about this project (saved in the project file).
    pub project_notes: String,
    pub project_info_open: bool,
    pub macro_editor: Option<crate::macro_builder::MacroEditor>,
    /// Width and height change together in the selection panel.
    pub keep_ratio: bool,
    /// A machine from an opened project that isn't set up here.
    pub project_machine: Option<MachineProfile>,
    /// The "Save as template" name being typed.
    pub template_name: Option<String>,
    pub camera: crate::webcam::Camera,
    /// The job being recorded for the history.
    pub history_open: Option<crate::history::JobRecord>,
    /// Macros reported by the printer (Klipper).
    pub printer_macros: Vec<String>,
    /// Every macro the printer has, and the ones about printing.
    pub all_macros: Vec<String>,
    pub printing_macros: Vec<String>,
    /// Beamistry's own macros on the printer (None: not known yet).
    pub laser_macros: Option<Vec<String>>,
    /// A swappable head's mode as the printer's files say (see
    /// [`Event::HeadMode`]); `None` when unknown or not set up for one.
    pub head_mode: Option<bool>,
    /// The page shown and since when, for its fade-in.
    page_since: (Phase, Instant),
    /// A saved machine to delete, once confirmed.
    pub machine_delete: Option<usize>,
    /// The settings file (none in tests).
    store: Option<crate::store::Store>,
    /// A swappable-head mode switch in progress.
    /// Repairing the config files of a swappable head.
    pub repair_task: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    pub head_task:
        Option<std::sync::mpsc::Receiver<Result<beamistry_drivers::setup::ModeSwitch, String>>>,
    /// Asking to confirm a switch: Some(true) = to laser mode.
    pub head_confirm: Option<bool>,
    pub updater: crate::update::Updater,
    pub backups: crate::backups::Backups,
    /// Last level sent to each device, by index in the profile.
    pub device_levels: std::collections::HashMap<usize, f64>,
    /// A user macro waiting for confirmation.
    pub confirm_macro: Option<usize>,
    applied_look: Option<(theme::Appearance, Option<egui::Theme>)>,
    /// Coalesces a burst of layer setting edits into one undo step.
    pub last_layer_edit: Option<(LayerId, Instant)>,
    /// Last text edit, so typing makes one undo step per pause.
    pub last_text_edit: Option<(ShapeId, Instant)>,
    pub fonts: crate::fonts::FontLibrary,

    pub settings: Settings,
    pub machine: MachineHandle,
    pub link: Link,
    pub status: MachineStatus,
    pub job_running: bool,
    pub paused: bool,
    pub console: VecDeque<String>,
    pub console_input: String,

    pub notice: Option<(String, NoticeKind, Instant)>,
    pub confirm_job_open: bool,
    pub about_open: bool,
    title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let eframe_settings = || -> Settings {
            cc.storage
                .and_then(|s| eframe::get_value(s, eframe::APP_KEY))
                .unwrap_or_default()
        };
        // Tests never touch the user's own settings.
        let opened = (!cfg!(test))
            .then(crate::store::Store::default_path)
            .flatten()
            .map(crate::store::Store::open);
        let mut load_note = None;
        let (store, settings) = match opened {
            Some((store, Some(found), note)) => {
                load_note = Some(note);
                (Some(store), found)
            }
            // First start with this version: take over what eframe kept.
            Some((store, None, _)) => (Some(store), eframe_settings()),
            None => (None, eframe_settings()),
        };
        theme::apply(&cc.egui_ctx, &settings.appearance);
        let ctx = cc.egui_ctx.clone();
        let machine = MachineHandle::spawn(move || ctx.request_repaint());
        let mut app = Self::with_parts(settings, machine);
        if cfg!(test) {
            // Tests show the safety notes and the tour only when they ask.
            app.settings.ack_version = crate::welcome::ACK_VERSION;
            app.settings.tour_offered = true;
        }
        app.store = store;
        if let Some(note) = load_note.filter(|n| !n.dropped.is_empty()) {
            let aside = note
                .saved_aside
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            app.error(tf(
                "Some saved settings couldn't be read and were reset: {}. The original file was copied to {}.",
                &[&note.dropped.join(", "), &aside],
            ));
        }
        app.updater = crate::update::Updater::new(&cc.egui_ctx);
        if app.settings.appearance.splash && !cfg!(test) {
            app.splash = Some(crate::splash::Splash::new());
        }
        // A project given on the command line (double-clicked on Windows/Linux).
        if !cfg!(test) {
            if let Some(path) = std::env::args_os().nth(1).map(std::path::PathBuf::from) {
                if path.is_file() {
                    app.open_project_path(&path);
                }
            }
        }
        // Tests build the app too; they must not go online.
        if app.settings.check_updates && !cfg!(test) {
            app.updater.check(app.settings.update_prereleases);
            app.settings.update_last = now_secs();
        }
        app
    }

    pub fn with_parts(settings: Settings, machine: MachineHandle) -> Self {
        Self {
            doc: Document::new(),
            history: History::default(),
            rev: 0,
            saved_rev: 0,
            project_path: None,
            selection: Vec::new(),
            current_color: PALETTE[0],
            selected_layer: None,
            tool: Tool::Select,
            view: View::default(),
            canvas: CanvasState::default(),
            preview: false,
            job_preview: Default::default(),
            planned: None,
            plan_task: None,
            edit: Default::default(),
            make: None,
            offset_cal: None,
            template_name: None,
            export: None,
            focus_cal: None,
            position_guide: None,
            probe_waiting: false,
            project_notes: String::new(),
            project_info_open: false,
            macro_editor: None,
            keep_ratio: true,
            project_machine: None,
            camera: Default::default(),
            history_open: None,
            issues_cache: None,
            issues_open: false,
            splash: None,
            phase: if settings.start_in_design && settings.has_machine() {
                Phase::Design
            } else {
                Phase::Machine
            },
            checklist: vec![false; CHECKLIST.len() + 1],
            framed_rev: None,
            framed_offset: None,
            applied_lang: None,
            cjk_loaded: false,
            job_started: None,
            job_estimate_s: 0.0,
            job_done: false,
            wizard: None,
            material_draft: None,
            material_edit: None,
            last_flow_phase: Phase::Design,
            settings_open: false,
            explain_open: false,
            explain_topic: "power",
            settings_tab: crate::settings::Tab::General,
            pcb: None,
            show_image_result: false,
            frame_pointer: true,
            focus_text: false,
            tools: None,
            laser_test: None,
            bed_cal: None,
            beam_dir: None,
            pointer: None,
            free_pos: None,
            must_home: None,
            reconnect: None,
            clipboard: Vec::new(),
            remote: None,
            remote_error: None,
            remote_outline: None,
            phone_open: false,
            place_method: Default::default(),
            bed_points: Default::default(),
            backup_tidy: None,
            tour: Default::default(),
            speed_factor: 100.0,
            pastes: 0,
            motors_off_ask: false,
            stl: None,
            printer_macros: Vec::new(),
            all_macros: Vec::new(),
            printing_macros: Vec::new(),
            laser_macros: None,
            head_mode: None,
            machine_delete: None,
            page_since: (Phase::Machine, Instant::now()),
            store: None,
            head_task: None,
            repair_task: None,
            head_confirm: None,
            updater: crate::update::Updater::default(),
            backups: Default::default(),
            device_levels: std::collections::HashMap::new(),
            confirm_macro: None,
            applied_look: None,
            last_layer_edit: None,
            last_text_edit: None,
            fonts: crate::fonts::FontLibrary::scan(),
            settings,
            machine,
            link: Link::Disconnected,
            status: MachineStatus::default(),
            job_running: false,
            paused: false,
            console: VecDeque::new(),
            console_input: String::new(),
            notice: None,
            confirm_job_open: false,
            about_open: false,
            title: String::new(),
        }
    }

    // ---- document changes ---------------------------------------------

    /// Call before changing the document: records an undo step.
    pub fn checkpoint(&mut self) {
        self.history.checkpoint(&self.doc);
    }

    /// Call after changing the document.
    pub fn touched(&mut self) {
        self.rev += 1;
        self.selection.retain(|&id| self.doc.shape(id).is_some());
    }

    pub fn is_dirty(&self) -> bool {
        self.rev != self.saved_rev
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.touched();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.touched();
        }
    }

    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.checkpoint();
        for id in std::mem::take(&mut self.selection) {
            self.doc.remove_shape(id);
        }
        self.touched();
    }

    pub fn copy_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let ids = self.doc.with_groups(&self.selection);
        self.clipboard = self.doc.copy_out(&ids);
        self.pastes = 0;
    }

    pub fn cut_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.copy_selection();
        // Pasted back where it was.
        self.pastes = u32::MAX;
        self.delete_selection();
    }

    pub fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        self.checkpoint();
        self.pastes = self.pastes.wrapping_add(1);
        let d = self.settings.paste_offset_mm * f64::from(self.pastes);
        let items = self.clipboard.clone();
        self.selection = self.doc.paste(&items, d, -d);
        self.touched();
    }

    /// Pastes with the copied shapes' lower-left corner at `at`.
    pub fn paste_at(&mut self, at: kurbo::Point) {
        let Some(b) = self
            .clipboard
            .iter()
            .map(|(s, _)| kurbo::Shape::bounding_box(&s.path))
            .reduce(|a, b| a.union(b))
        else {
            return;
        };
        self.checkpoint();
        let items = self.clipboard.clone();
        self.selection = self.doc.paste(&items, at.x - b.x0, at.y - b.y0);
        self.touched();
    }

    pub fn duplicate_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        self.checkpoint();
        self.selection = self.doc.duplicate(&self.selection, 5.0, -5.0);
        self.touched();
    }

    pub fn transform_selection(&mut self, t: Affine) {
        if self.selection.is_empty() {
            return;
        }
        self.checkpoint();
        let sel = self.selection.clone();
        self.doc.transform(&sel, t);
        self.touched();
    }

    /// Rotates or flips the selection around the centre of its bounds.
    pub fn transform_selection_about_center(&mut self, t: Affine) {
        if let Some(b) = self.doc.bounds_of(&self.selection) {
            let c = b.center();
            self.transform_selection(
                Affine::translate(c.to_vec2()) * t * Affine::translate(-c.to_vec2()),
            );
        }
    }

    pub fn set_selection_color(&mut self, color: [u8; 3]) {
        self.current_color = color;
        if self.selection.is_empty() {
            return;
        }
        self.checkpoint();
        let layer = self.doc.layer_for_color(color);
        let sel = self.selection.clone();
        self.doc.set_layer(&sel, layer);
        self.selected_layer = Some(layer);
        self.touched();
    }

    // ---- planning -----------------------------------------------------

    pub fn plan_options(&self) -> PlanOptions {
        PlanOptions {
            travel_speed_mm_min: self.settings.profile().travel_speed_mm_min,
            ..Default::default()
        }
    }

    /// The latest toolpath, without waiting. After a change it may be the
    /// previous one for a moment while the new one is built in the
    /// background (see [`planning`](Self::planning)).
    pub fn planned(&mut self) -> &Planned {
        self.poll_plan();
        if self.planned.as_ref().is_none_or(|p| p.rev != self.rev) && self.plan_task.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let (doc, opts, rev) = (self.doc.clone(), self.plan_options(), self.rev);
            std::thread::spawn(move || {
                let _ = tx.send(build_plan(&doc, &opts, rev));
            });
            self.plan_task = Some((rev, rx));
        }
        self.planned.get_or_insert_with(|| Planned {
            rev: u64::MAX,
            toolpath: Toolpath::default(),
            stats: Stats::default(),
        })
    }

    /// True while the toolpath for the current design is being built.
    pub fn planning(&self) -> bool {
        self.planned.as_ref().is_none_or(|p| p.rev != self.rev) || self.job_preview.building()
    }

    /// The toolpath for exactly the current design, waiting if needed. For
    /// starting and exporting jobs.
    pub fn fresh_planned(&mut self) -> &Planned {
        self.poll_plan();
        if self.planned.as_ref().is_none_or(|p| p.rev != self.rev) {
            let waited = match self.plan_task.take() {
                Some((rev, rx)) if rev == self.rev => rx.recv().ok(),
                _ => None,
            };
            self.planned = Some(
                waited.unwrap_or_else(|| build_plan(&self.doc, &self.plan_options(), self.rev)),
            );
        }
        self.planned.as_ref().expect("just built")
    }

    fn poll_plan(&mut self) {
        if let Some((_, rx)) = &self.plan_task {
            match rx.try_recv() {
                Ok(p) => {
                    self.planned = Some(p);
                    self.plan_task = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.plan_task = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// Checks the job fits the bed. Returns a message if it does not.
    /// How far the job is moved from its place on the canvas, or `None`
    /// while its position on the machine hasn't been chosen.
    pub fn job_offset(&self) -> Option<kurbo::Vec2> {
        let b = self.doc.output_bounds()?;
        self.settings.placement.offset(b)
    }

    /// The job's outline box where it will actually run.
    pub fn placed_bounds(&self) -> Option<Rect> {
        Some(self.doc.output_bounds()? + self.job_offset()?)
    }

    /// The job's toolpath where it will actually run.
    pub fn placed_toolpath(&mut self) -> Option<Toolpath> {
        let off = self.job_offset()?;
        Some(beamistry_plan::translate(
            &self.fresh_planned().toolpath,
            off,
        ))
    }

    /// Marked material area, if any.
    pub fn material_rect(&self) -> Option<Rect> {
        self.settings
            .material_area
            .map(|[x0, y0, x1, y1]| Rect::new(x0, y0, x1, y1).abs())
    }

    /// Warns when the job runs off the marked material.
    pub fn material_problem(&self) -> Option<String> {
        let (m, b) = (self.material_rect()?, self.placed_bounds()?);
        let eps = 1e-6;
        (b.x0 < m.x0 - eps || b.y0 < m.y0 - eps || b.x1 > m.x1 + eps || b.y1 > m.y1 + eps)
            .then(|| "The job reaches outside the marked material.".to_string())
    }

    /// Sends the laser (off) to a point.
    pub fn move_to(&mut self, p: Point) {
        if !self.is_connected() {
            return self.error(tr("Connect to the machine first."));
        }
        if self.blocked_by_motors_off() {
            return;
        }
        if self.job_running {
            return self.error(tr("Wait for the job to finish before moving the laser."));
        }
        let prof = self.settings.profile();
        let f = prof.travel_speed_mm_min;
        let [ox, oy] = prof.laser_offset_mm;
        self.keep_pointer();
        self.machine.send(Command::RunLines(format!(
            "G90\nG0 X{:.3} Y{:.3} F{:.0}",
            p.x - ox,
            p.y - oy,
            f
        )));
    }

    /// Where the beam is now (machine position plus the laser offset).
    pub fn laser_xy(&self) -> Option<Point> {
        let [ox, oy] = self.settings.profile().laser_offset_mm;
        self.status
            .position
            .map(|[x, y, _]| Point::new(x + ox, y + oy))
    }

    pub fn bounds_problem(&self) -> Option<String> {
        if self.doc.output_bounds().is_some() && self.job_offset().is_none() {
            return Some(tr("Choose where the job goes (Position).").into());
        }
        let b = self.placed_bounds()?;
        let p = self.settings.profile();
        let eps = 1e-6;
        let bed = p.bed_rect();
        if b.x0 < bed.x0 - eps || b.y0 < bed.y0 - eps || b.x1 > bed.x1 + eps || b.y1 > bed.y1 + eps
        {
            Some(tf(
                "The design reaches outside the {} × {} mm work area.",
                &[
                    &format!("{:.0}", p.bed_width_mm),
                    &format!("{:.0}", p.bed_height_mm),
                ],
            ))
        } else {
            None
        }
    }

    pub fn gcode_options(&self) -> beamistry_gcode::GcodeOptions {
        beamistry_gcode::GcodeOptions::for_job(self.settings.profile(), self.thickness())
    }

    /// Material thickness for this job, mm (0 when not set).
    pub fn thickness(&self) -> f64 {
        self.doc.material.as_ref().map_or(0.0, |m| m.thickness_mm)
    }

    /// Sets the material thickness, keeping the chosen material if any.
    pub fn set_thickness(&mut self, t: f64) {
        match self.doc.material.as_mut() {
            Some(m) => m.thickness_mm = t,
            None => {
                self.doc.material = Some(MaterialChoice {
                    id: String::new(),
                    name: "Custom material".into(),
                    thickness_mm: t,
                })
            }
        }
        self.rev += 1;
    }

    // ---- machine extras -----------------------------------------------

    /// Sends G-code lines now (devices, macros, Z moves).
    pub fn run_now(&mut self, gcode: String) {
        if !self.is_connected() {
            return self.error(tr("Connect to the machine first."));
        }
        self.log(format!("> {}", gcode.replace('\n', " | ")));
        self.machine.send(Command::RunLines(gcode));
    }

    pub fn set_device(&mut self, idx: usize, level: f64) {
        let Some(d) = self.settings.profile().devices.get(idx).cloned() else {
            return;
        };
        self.device_levels.insert(idx, level);
        self.run_now(d.command(level));
    }

    pub fn run_user_macro(&mut self, idx: usize, confirmed: bool) {
        let Some(m) = self.settings.profile().macros.get(idx).cloned() else {
            return;
        };
        if m.confirm && !confirmed {
            self.confirm_macro = Some(idx);
            return;
        }
        let code = self.settings.profile().macro_code(&m, self.thickness());
        self.run_now(code);
    }

    /// Moves Z by `dz` mm.
    pub fn jog_z(&mut self, dz: f64) {
        if self.must_home == Some("xyz") && self.blocked_by_motors_off() {
            return;
        }
        let z = &self.settings.profile().z;
        let g = format!("G91\nG0 Z{dz:.3} F{:.0}\nG90", z.feed_mm_min);
        self.run_now(g);
    }

    /// Moves Z so the laser is focused on top of the material.
    pub fn move_to_focus(&mut self) {
        let z = &self.settings.profile().z;
        let target = z.focus_z(self.thickness());
        self.run_now(format!("G90\nG0 Z{target:.3} F{:.0}", z.feed_mm_min));
    }

    /// Touches the material with the probe under the laser and focuses on it.
    pub fn probe_focus_here(&mut self) {
        let Some(off) = self.settings.profile().z.probe() else {
            return self.error(tr("Calibrate the probe first (Settings › Machine)."));
        };
        let Some(p) = self.laser_xy() else {
            return self.error(tr("The machine hasn't reported its position yet."));
        };
        self.probe_waiting = false;
        self.run_now(format!(
            "OPENLASER_PROBE_FOCUS X={:.3} Y={:.3} OFFSET={off:.3}",
            p.x, p.y
        ));
    }

    /// Probes the bare bed where the laser is; the reply sets the offset.
    pub fn probe_calibrate(&mut self) {
        let Some(p) = self.laser_xy() else {
            return self.error(tr("Connect to the machine first."));
        };
        self.probe_waiting = true;
        self.run_now(format!("OPENLASER_PROBE_REPORT X={:.3} Y={:.3}", p.x, p.y));
        self.info(tr("Probing the bed…"));
    }

    /// A probe result from the console.
    fn probe_result(&mut self, trigger_z: f64) {
        if !std::mem::take(&mut self.probe_waiting) {
            return;
        }
        let i = self.settings.active_profile;
        let z = &mut self.settings.profiles[i].z;
        let off = z.offset_from_bed_probe(trigger_z);
        z.probe_offset_mm = Some(off);
        self.info(tf(
            "Probe calibrated: offset {} mm (triggered at Z {}).",
            &[&format!("{off:.3}"), &format!("{trigger_z:.3}")],
        ));
    }

    /// Uses the current Z as the focus: the laser is now focused on the material.
    pub fn set_focus_here(&mut self) {
        let Some([_, _, z]) = self.status.position else {
            return self.error(tr("The machine hasn't reported its position yet."));
        };
        let t = self.thickness();
        let i = self.settings.active_profile;
        if let Some(p) = self.settings.profiles.get_mut(i) {
            p.z.focus_height_mm = (z - t).max(0.0);
        }
        self.info(tf(
            "Focus height set to {} mm (Z {} minus {} mm material)",
            &[&format!("{:.2}", (z - t).max(0.0)), &format!("{z:.2}"), &t],
        ));
    }

    pub fn gcode(&mut self) -> String {
        let opts = self.gcode_options();
        let tp = self
            .placed_toolpath()
            .unwrap_or_else(|| self.fresh_planned().toolpath.clone());
        beamistry_gcode::write(&tp, &opts)
    }

    // ---- notices ------------------------------------------------------

    pub fn info(&mut self, msg: impl Into<String>) {
        self.notice = Some((msg.into(), NoticeKind::Info, Instant::now()));
    }

    pub fn error(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.log(format!("Error: {msg}"));
        self.notice = Some((msg, NoticeKind::Error, Instant::now()));
    }

    pub fn log(&mut self, line: String) {
        self.console.push_back(line);
        while self.console.len() > 500 {
            self.console.pop_front();
        }
    }

    // ---- files --------------------------------------------------------

    pub fn new_project(&mut self) {
        self.doc = Document::new();
        self.history.clear();
        self.selection.clear();
        self.project_path = None;
        self.project_notes.clear();
        self.rev += 1;
        self.saved_rev = self.rev;
    }

    pub fn open_project(&mut self) {
        use beamistry_core::project::{EXTENSION, LEGACY_EXTENSION, OLD_EXTENSION};
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Beamistry project",
                &[EXTENSION, LEGACY_EXTENSION, OLD_EXTENSION],
            )
            .pick_file()
        else {
            return;
        };
        self.open_project_path(&path);
    }

    pub fn open_project_path(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| beamistry_core::project::Project::from_json(&t))
        {
            Ok(p) => crate::project_ui::apply(self, p, path.to_path_buf()),
            Err(e) => self.error(tf("Could not open the project: {}", &[&e])),
        }
    }

    pub fn save_project(&mut self, save_as: bool) {
        use beamistry_core::project::EXTENSION;
        let path = match (&self.project_path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let Some(p) = rfd::FileDialog::new()
                    .add_filter("Beamistry project", &[EXTENSION])
                    .set_file_name(format!("{}.{EXTENSION}", self.job_name()))
                    .save_file()
                else {
                    return;
                };
                p
            }
        };
        let result = crate::project_ui::build(self)
            .to_json()
            .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                self.project_path = Some(path);
                self.saved_rev = self.rev;
                self.info(tr("Project saved"));
            }
            Err(e) => self.error(tf("Could not save: {}", &[&e])),
        }
    }

    pub fn import(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Everything Beamistry reads", IMPORT_EXTS)
            .add_filter("Vector drawing (SVG, DXF)", &["svg", "dxf"])
            .add_filter("Plotter / cutter (HPGL)", &["plt", "hpgl", "hgl"])
            .add_filter(
                "Toolpath (G-code)",
                &["nc", "gcode", "ngc", "tap", "cnc", "gc"],
            )
            .add_filter("3D part (STL)", &["stl"])
            .add_filter("PCB (Gerber, drill)", PCB_EXTS)
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp", "gif"])
            .pick_file()
        else {
            return;
        };
        self.import_path(&path);
    }

    /// Imports a file by its extension (also used for drag and drop).
    pub fn import_path(&mut self, path: &std::path::Path) {
        let data = match std::fs::read(path) {
            Ok(d) => d,
            Err(e) => return self.error(tf("Could not read the file: {}", &[&e])),
        };
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if PCB_EXTS.contains(&ext.as_str()) {
            // Gerber and drill files go to PCB mode, sorted by what they are.
            crate::pcb_dialog::open_with(self, &[path.to_path_buf()]);
            return;
        }
        if ext == "stl" {
            match beamistry_import::stl::parse_stl(&data) {
                Ok(mesh) => crate::stl_ui::open(self, mesh, path),
                Err(e) => self.error(tf("Could not import: {}", &[&e])),
            }
            return;
        }
        let text = || String::from_utf8_lossy(&data).into_owned();
        let result = match ext.as_str() {
            "dxf" => beamistry_import::import_dxf(&text()),
            "plt" | "hpgl" | "hgl" => beamistry_import::import_hpgl(&text()),
            "nc" | "gcode" | "ngc" | "tap" | "cnc" | "gc" => {
                beamistry_import::import_gcode(&text())
            }
            "png" | "jpg" | "jpeg" | "bmp" | "gif" => {
                match beamistry_import::import_image(&data) {
                    Ok((img, w, h)) => {
                        // Fit large images into the bed, keeping the aspect ratio.
                        let prof = self.settings.profile();
                        let k = (prof.bed_width_mm * 0.8 / w)
                            .min(prof.bed_height_mm * 0.8 / h)
                            .min(1.0);
                        let (w, h) = (w * k, h * k);
                        let mut doc = Document::new();
                        let layer = doc.add_layer(beamistry_core::Layer {
                            name: "Image".into(),
                            color: [90, 90, 90],
                            mode: beamistry_core::LayerMode::Fill,
                            settings: beamistry_core::CutSettings {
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
                        let _ = doc.add_image(layer, kurbo::Rect::new(0.0, 0.0, w, h), img);
                        Ok(doc)
                    }
                    Err(e) => Err(e),
                }
            }
            _ => beamistry_import::import_svg(&data),
        };
        match result {
            Ok(imported) => {
                let keep = !matches!(
                    ext.as_str(),
                    "svg"
                        | "dxf"
                        | "plt"
                        | "hpgl"
                        | "hgl"
                        | "nc"
                        | "gcode"
                        | "ngc"
                        | "tap"
                        | "cnc"
                        | "gc"
                );
                self.merge_doc(imported, keep);
            }
            Err(e) => self.error(tf("Could not import: {}", &[&e])),
        }
    }

    /// Adds every shape of `other` to the document and selects them. With
    /// `keep_layers`, `other`'s layers keep
    /// their own settings (test patterns, images) instead of joining the
    /// layer of the same colour.
    pub fn merge_doc(&mut self, other: Document, keep_layers: bool) {
        self.checkpoint();
        let new_ids = if keep_layers {
            self.doc.append(&other)
        } else {
            let mut ids = Vec::new();
            let mut groups = std::collections::HashMap::new();
            let mut next = self.doc.next_group();
            for (_, shape) in other.shapes() {
                let color = other.layer(shape.layer).map_or(PALETTE[0], |l| l.color);
                let layer = self.doc.layer_for_color(color);
                let added = match (&shape.image, shape.image_rect(), &shape.text) {
                    (Some(img), Some(rect), _) => self.doc.add_image(layer, rect, img.clone()),
                    // Text stays editable.
                    (_, _, Some(t)) => self.doc.add_text(layer, t.clone(), shape.path.clone()),
                    _ => self.doc.add_shape(layer, shape.path.clone()),
                };
                if let Ok(id) = added {
                    if let (Some(g), Some(s)) = (shape.group, self.doc.shape_mut(id)) {
                        s.group = Some(*groups.entry(g).or_insert_with(|| {
                            next += 1;
                            next - 1
                        }));
                    }
                    ids.push(id);
                }
            }
            ids
        };
        // Place the import in the work area if it landed outside.
        if let Some(b) = self.doc.bounds_of(&new_ids) {
            if b.x0 < 0.0 || b.y0 < 0.0 {
                self.doc.transform(
                    &new_ids,
                    Affine::translate((-b.x0.min(0.0), -b.y0.min(0.0))),
                );
            }
        }
        let n = new_ids.len();
        self.selected_layer = new_ids
            .first()
            .and_then(|id| self.doc.shape(*id))
            .map(|s| s.layer);
        self.selection = new_ids;
        self.touched();
        self.canvas.fit_requested = true;
        self.info(tf("Added {} shapes", &[&n]));
    }

    /// Groups the selection, so it moves and selects as one.
    pub fn group_selection(&mut self) {
        if self.selection.len() < 2 {
            return;
        }
        self.checkpoint();
        let sel = self.selection.clone();
        self.doc.group(&sel);
        self.touched();
    }

    pub fn ungroup_selection(&mut self) {
        self.checkpoint();
        let sel = self.selection.clone();
        self.doc.ungroup(&sel);
        self.touched();
    }

    /// Whether the selection is (part of) a group.
    pub fn selection_grouped(&self) -> bool {
        self.selection
            .iter()
            .any(|id| self.doc.shape(*id).is_some_and(|s| s.group.is_some()))
    }

    pub fn export_gcode(&mut self) {
        self.export = crate::export_ui::ExportDialog::new(self);
    }

    pub fn job_name(&self) -> String {
        self.project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "openlaser_job".into())
    }

    // ---- machine ------------------------------------------------------

    pub fn connect(&mut self) {
        self.link = Link::Connecting;
        self.machine
            .send(Command::Connect(self.settings.profile().connection.clone()));
    }

    pub fn disconnect(&mut self) {
        self.reconnect = None;
        self.machine.send(Command::Disconnect);
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.link, Link::Connected(_))
    }

    /// Starts the job after the checks pass (and the user confirmed, if asked).
    pub fn request_start(&mut self) {
        if !self.is_connected() {
            return self.error(tr("Connect to the machine first."));
        }
        if self.doc.output_bounds().is_none() {
            return self.error(tr(
                "Nothing to run: the design is empty or every layer is off.",
            ));
        }
        if let Some(problem) = self.bounds_problem() {
            return self.error(problem);
        }
        if self.blocked_by_motors_off() {
            return;
        }
        // With the checklist on, Start is only enabled once it is complete,
        // so the checklist itself is the confirmation.
        if !self.settings.safety_prompts || self.settings.confirm_start || self.checklist_complete()
        {
            self.start_job();
        } else {
            self.confirm_job_open = true;
        }
    }

    /// An unfinished job on this printer that can continue.
    pub fn can_continue_job(&self) -> bool {
        let url = self.settings.profile().connection.url();
        !self.job_running
            && self.settings.last_job.as_ref().is_some_and(|j| {
                !j.done && j.url == url && j.size > 0 && j.position > 0 && j.position < j.size
            })
    }

    /// Continues the last job from where it stopped, starting `back_lines`
    /// cutting moves earlier.
    pub fn continue_job(&mut self, back_lines: usize) {
        if !self.is_connected() || self.job_running || self.blocked_by_motors_off() {
            return;
        }
        let Some(j) = self.settings.last_job.clone() else {
            return;
        };
        self.pointer = None;
        self.machine.send(Command::ContinueJob {
            file: j.file.clone(),
            position: j.position,
            back_lines,
        });
        self.job_running = true;
        self.paused = false;
        self.job_done = false;
        self.job_started = Some(Instant::now());
        self.phase = Phase::Run;
        self.log(format!(
            "Continuing {} from {:.0} %",
            j.file,
            j.fraction() * 100.0
        ));
    }

    /// Starts without the computer's confirmation window (the phone asks
    /// itself), after the same checks as Start.
    pub fn start_job_checked(&mut self) {
        if !self.is_connected() {
            return self.error(tr("Connect to the machine first."));
        }
        if self.doc.output_bounds().is_none() {
            return self.error(tr(
                "Nothing to run: the design is empty or every layer is off.",
            ));
        }
        if let Some(problem) = self.bounds_problem() {
            return self.error(problem);
        }
        if self.blocked_by_motors_off() {
            return;
        }
        self.start_job();
    }

    pub fn start_job(&mut self) {
        // The job sets the laser itself and turns it off at the end.
        self.pointer = None;
        let gcode = self.gcode();
        self.machine.send(Command::RunJob {
            name: self.job_name(),
            gcode,
        });
        self.job_running = true;
        self.paused = false;
        self.job_done = false;
        self.job_started = Some(Instant::now());
        self.job_estimate_s = self.fresh_planned().stats.est_seconds;
        self.phase = Phase::Run;
        self.log("Job started".into());
    }

    /// Power and speed for framing: the pointer's power when one is set
    /// and wanted, otherwise 0 (laser off), always at the framing speed.
    fn pointer(&self) -> Option<(f64, f64)> {
        let p = self.settings.profile();
        let speed = p.frame_speed_mm_min.clamp(60.0, 30_000.0);
        let power = if p.pointer_power_pct > 0.0 && self.frame_pointer {
            (p.pointer_power_pct / 100.0).min(0.05)
        } else {
            0.0
        };
        Some((power, speed))
    }

    /// Moves around the job's box (laser off, or the pointer).
    pub fn frame(&mut self) {
        if self.doc.output_bounds().is_none() {
            return self.error(tr("Nothing to frame."));
        }
        if let Some(problem) = self.bounds_problem() {
            return self.error(problem);
        }
        let Some(b) = self.placed_bounds() else {
            return;
        };
        let tp = beamistry_plan::frame_box(b, self.pointer());
        self.run_frame(tp);
    }

    /// Moves around the real outline of the job, not just its box.
    pub fn frame_outline(&mut self) {
        if let Some(problem) = self.bounds_problem() {
            return self.error(problem);
        }
        let Some(tp) = self.placed_toolpath() else {
            return;
        };
        let pts = beamistry_plan::outline_points(&tp);
        if pts.len() < 3 {
            return self.frame();
        }
        let path = beamistry_plan::trace(&pts, self.pointer());
        self.run_frame(path);
    }

    /// Frames the marked material.
    /// Goes around a box (a shape's, say) as the job would run it.
    pub fn frame_rect(&mut self, r: Rect) {
        let tp = beamistry_plan::frame_box(r, self.pointer());
        self.run_frame(tp);
    }

    pub fn frame_material(&mut self) {
        let Some(m) = self.material_rect() else {
            return self.error(tr("Mark the material first."));
        };
        let tp = beamistry_plan::frame_box(m, self.pointer());
        self.run_frame(tp);
    }

    fn run_frame(&mut self, tp: Toolpath) {
        if !self.is_connected() {
            return self.error(tr("Connect to the machine first."));
        }
        if self.blocked_by_motors_off() {
            return;
        }
        let opts = self.gcode_options();
        let mut g = beamistry_gcode::write(&tp, &opts);
        // Framing ends with the laser off: light the pointer again after it.
        if let Some((_, power)) = self.pointer {
            let p = self.settings.profile();
            g.push('\n');
            g.push_str(&crate::laser_test::pointer_on_gcode(power, p.s_max));
            self.keep_pointer();
        }
        self.machine.send(Command::RunLines(g));
        self.framed_rev = Some(self.rev);
        self.framed_offset = self.job_offset();
    }

    pub fn jog(&mut self, dx: f64, dy: f64) {
        if self.blocked_by_motors_off() {
            return;
        }
        let s = self.settings.jog_step_mm;
        // With the pointer on (finding points), moving must not turn it off.
        let keep_laser = self.pointer.is_some();
        self.keep_pointer();
        self.machine.send(Command::Jog {
            dx: dx * s,
            dy: dy * s,
            feed: self.settings.jog_feed_mm_min,
            keep_laser,
        });
    }

    fn handle_machine_events(&mut self) {
        if let Some((next, give_up)) = self.reconnect {
            let now = std::time::Instant::now();
            if now > give_up {
                self.reconnect = None;
            } else if self.link == Link::Disconnected && now >= next {
                self.reconnect = Some((now + std::time::Duration::from_secs(5), give_up));
                self.connect();
            }
        }
        if let Some(rx) = &self.backup_tidy {
            if let Ok(r) = rx.try_recv() {
                self.backup_tidy = None;
                match r {
                    Ok(0) => {}
                    Ok(n) => self.info(tf(
                        "Tidied {} old backup files on the printer into the beamistry-backups folder.",
                        &[&n],
                    )),
                    Err(e) => self.log(format!("Tidying backups: {e}")),
                }
            }
        }
        for ev in self.machine.drain() {
            match ev {
                Event::Connected { description } => {
                    self.log(format!("Connected: {description}"));
                    // Older versions left backups next to the config: move
                    // them into beamistry-backups/ once, in the background.
                    let url = self.settings.profile().connection.url().to_string();
                    let keep = self.settings.backups_keep;
                    if !url.is_empty() && !cfg!(test) {
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let r = beamistry_drivers::setup::Setup::new(&url)
                                .and_then(|s| s.tidy_older_backups(keep))
                                .map_err(|e| e.to_string());
                            let _ = tx.send(r);
                        });
                        self.backup_tidy = Some(rx);
                    }
                    if self.reconnect.take().is_some() {
                        self.info(tr("Reconnected to the printer"));
                    }
                    self.link = Link::Connected(description);
                }
                Event::Disconnected { reason } => {
                    if let Some(r) = &reason {
                        self.error(tf("Disconnected: {}", &[r]));
                        // Lost on its own: keep trying for a while.
                        let now = std::time::Instant::now();
                        self.reconnect = self.settings.auto_reconnect.then(|| {
                            (
                                now + std::time::Duration::from_secs(3),
                                now + std::time::Duration::from_secs(
                                    self.settings.reconnect_s.max(5),
                                ),
                            )
                        });
                    } else {
                        self.reconnect = None;
                        self.log("Disconnected".into());
                    }
                    self.link = Link::Disconnected;
                    self.head_mode = None;
                    self.job_running = false;
                    self.status = MachineStatus::default();
                }
                Event::Status(s) => {
                    if let (true, Some(f)) = (self.job_running, &s.job_file) {
                        let url = self.settings.profile().connection.url().to_string();
                        let job = LastJob {
                            url,
                            file: f.path.clone(),
                            position: f.position,
                            size: f.size,
                            done: false,
                        };
                        if self.settings.last_job.as_ref() != Some(&job) {
                            self.settings.last_job = Some(job);
                        }
                    }
                    self.status = s;
                }
                Event::JobFound(paused) => {
                    if !self.job_running {
                        self.info(tr(
                            "A job is running on the printer: Beamistry is following it.",
                        ));
                    }
                    self.job_running = true;
                    self.paused = paused;
                    self.phase = Phase::Run;
                }
                Event::JobEnded(state) => {
                    self.job_running = false;
                    self.paused = false;
                    self.save_settings_now();
                    if self.can_continue_job() {
                        self.error(tf(
                            "The job stopped ({}). On the Run page it can continue from where it stopped.",
                            &[&state],
                        ));
                    }
                }
                Event::Macros(m) => {
                    self.all_macros = m;
                    self.filter_macros();
                }
                Event::PrintingMacros(m) => {
                    self.printing_macros = m;
                    self.filter_macros();
                }
                Event::LaserMacros(m) => self.laser_macros = Some(m),
                Event::HeadMode(m) => self.head_mode = m,
                Event::AxisLimits(l) => self.take_axis_limits(l),
                Event::Log(l) => {
                    if let Some(z) = beamistry_drivers::moonraker::probe_z(&l) {
                        self.probe_result(z);
                    }
                    if let Some(xy) = beamistry_drivers::moonraker::true_xy(&l) {
                        self.free_pos = Some(xy);
                    }
                    self.log(l)
                }
                Event::SwitchRequest(laser) => {
                    if self.swappable_head() && !self.job_running {
                        self.info(if laser {
                            tr("The printer asked for laser mode: switching…")
                        } else {
                            tr("The printer asked for printer mode: switching…")
                        });
                        self.switch_head(laser);
                    }
                }
                Event::JobFinished => {
                    if let Some(j) = &mut self.settings.last_job {
                        j.done = true;
                    }
                    self.save_settings_now();
                    self.job_running = false;
                    self.paused = false;
                    self.job_done = true;
                    self.checklist.iter_mut().for_each(|c| *c = false);
                    self.info(tr("Job finished"));
                    self.log("Job finished".into());
                }
                Event::Error(e) => {
                    if self.link == Link::Connecting {
                        self.link = Link::Disconnected;
                        if self.reconnect.is_some() {
                            // Trying again quietly.
                            self.log(e);
                            continue;
                        }
                    }
                    self.error(e);
                }
            }
        }
    }

    // ---- workflow -----------------------------------------------------

    /// Whether the laser on this machine is a toolchanger tool.
    pub fn is_toolchanger(&self) -> bool {
        self.settings
            .profile()
            .klipper
            .as_ref()
            .is_some_and(|k| k.laser_tool.is_some())
    }

    /// Checklist items that apply to this machine: the user's own list (or
    /// the built-in one), plus the toolchanger item where it applies.
    pub fn checklist_items(&self) -> Vec<String> {
        let mut items = match &self.settings.checklist_items {
            Some(own) => own
                .iter()
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .collect(),
            None => default_checklist(),
        };
        if self.is_toolchanger() {
            items.push(tr(CHECKLIST_TOOLCHANGER).to_string());
        }
        items
    }

    pub fn checklist_complete(&self) -> bool {
        let n = self.checklist_items().len();
        self.checklist.iter().take(n).all(|&c| c) && self.checklist.len() >= n
    }

    /// Chooses a material: remembers it in the project and fills every
    /// layer with its settings (Fill layers engrave, Line layers cut, or
    /// score when the material has no cut).
    pub fn apply_material(&mut self, m: &UserMaterial, thickness_mm: f64) {
        self.checkpoint();
        self.doc.material = Some(MaterialChoice {
            id: m.id.clone(),
            name: m.name.clone(),
            thickness_mm,
        });
        self.material_draft = Some(m.clone());
        let ids: Vec<LayerId> = self.doc.layers().map(|(id, _)| id).collect();
        for id in ids {
            let Some(layer) = self.doc.layer(id) else {
                continue;
            };
            let op = layer
                .op_id
                .as_deref()
                .and_then(|o| m.op_by_id(o))
                .filter(|o| o.enabled)
                .or_else(|| match layer.mode {
                    LayerMode::Fill => m.op(Operation::Engrave),
                    LayerMode::Line => m.op(Operation::Cut).or_else(|| m.op(Operation::Score)),
                })
                .or_else(|| m.ops_for(layer.mode).next())
                .cloned();
            if let (Some(op), Some(l)) = (op, self.doc.layer_mut(id)) {
                op.apply_to(l);
            }
        }
        self.touched();
    }

    /// The material as saved in the library.
    pub fn saved_material(&self) -> Option<&UserMaterial> {
        let id = &self.doc.material.as_ref()?.id;
        self.settings.materials.iter().find(|m| &m.id == id)
    }

    /// The chosen material, with any unsaved edits from Design.
    pub fn material(&self) -> Option<UserMaterial> {
        let id = &self.doc.material.as_ref()?.id;
        match &self.material_draft {
            Some(d) if &d.id == id => Some(d.clone()),
            _ => self.saved_material().cloned(),
        }
    }

    /// The draft differs from what's saved.
    pub fn material_modified(&self) -> bool {
        match (&self.material_draft, self.saved_material()) {
            (Some(d), Some(s)) => d.id == s.id && d != s,
            _ => false,
        }
    }

    /// Saves Design's edits to the material library.
    pub fn save_material_draft(&mut self) {
        let Some(d) = self.material_draft.clone() else {
            return;
        };
        if let Some(m) = self.settings.materials.iter_mut().find(|m| m.id == d.id) {
            *m = d.clone();
        }
        if let Some(c) = self.doc.material.as_mut() {
            c.name = d.name.clone();
        }
        self.info(tf("Saved {}", &[&d.name]));
    }

    /// Saves Design's edits as a new material, and uses that one.
    pub fn save_material_draft_as(&mut self, name: String) {
        let Some(mut d) = self.material_draft.clone() else {
            return;
        };
        d.id = beamistry_core::materials::new_id();
        d.name = name;
        self.settings.materials.push(d.clone());
        // The original keeps its saved settings; the project uses the new one.
        if let Some(c) = self.doc.material.as_mut() {
            c.id = d.id.clone();
            c.name = d.name.clone();
        }
        self.material_draft = Some(d.clone());
        self.info(tf("Saved {}", &[&d.name]));
    }

    pub fn revert_material_draft(&mut self) {
        self.material_draft = self.saved_material().cloned();
    }

    /// Puts a layer's current settings into the draft material's operation
    /// `op_id`, or into a new operation called `new_name`.
    pub fn layer_to_material(
        &mut self,
        layer: LayerId,
        op_id: Option<&str>,
        new_name: Option<String>,
    ) {
        let Some(l) = self.doc.layer(layer).cloned() else {
            return;
        };
        let Some(d) = self.material_draft.as_mut() else {
            return;
        };
        let id = match (op_id, new_name) {
            (Some(id), _) => match d.op_by_id_mut(id) {
                Some(o) => {
                    o.take_from(&l);
                    o.enabled = true;
                    id.to_string()
                }
                None => return,
            },
            (None, Some(name)) => {
                let mut o = beamistry_core::MaterialOp {
                    name,
                    ..Default::default()
                };
                o.take_from(&l);
                let id = o.id.clone();
                d.ops.push(o);
                id
            }
            (None, None) => return,
        };
        if let Some(l) = self.doc.layer_mut(layer) {
            l.op_id = Some(id);
        }
    }

    /// Fills one layer with the material's operation `op_id`.
    pub fn apply_operation(&mut self, layer: LayerId, op_id: &str) {
        let Some(m) = self.material() else { return };
        let Some(op) = m.op_by_id(op_id).filter(|o| o.enabled).cloned() else {
            return self.error(tr(
                "This material can't do that (the operation is switched off).",
            ));
        };
        self.checkpoint();
        if let Some(l) = self.doc.layer_mut(layer) {
            op.apply_to(l);
        }
        self.touched();
    }

    // ---- per-frame ----------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // Esc stops a running job, wherever the focus is.
        if self.job_running && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.machine.send(Command::Stop);
            self.job_running = false;
            self.paused = false;
            self.error(tr("Stopped with Esc. The laser is off."));
            return;
        }
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        let pressed = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        // While typing, select all, undo and redo belong to the text field.
        let typing = ctx.egui_wants_keyboard_input();

        if !typing {
            if pressed(cmd_shift(Key::Z)) || pressed(cmd(Key::Y)) {
                self.redo();
            } else if pressed(cmd(Key::Z)) {
                self.undo();
            }
        }
        if pressed(cmd_shift(Key::S)) {
            self.save_project(true);
        } else if pressed(cmd(Key::S)) {
            self.save_project(false);
        }
        if pressed(cmd(Key::O)) {
            self.open_project();
        }
        if pressed(cmd(Key::I)) {
            self.import();
        }
        if pressed(cmd(Key::E)) {
            self.export_gcode();
        }
        if pressed(cmd_shift(Key::G)) {
            self.ungroup_selection();
        } else if pressed(cmd(Key::G)) {
            self.group_selection();
        }
        if pressed(cmd(Key::D)) {
            self.duplicate_selection();
        }
        if !typing && self.phase == Phase::Design {
            // The window turns Cmd+C/X/V into copy, cut and paste events
            // (paste only when the system clipboard has something).
            let (copy, cut, paste) = ctx.input(|i| {
                let mut out = (false, false, false);
                for e in &i.events {
                    match e {
                        egui::Event::Copy => out.0 = true,
                        egui::Event::Cut => out.1 = true,
                        egui::Event::Paste(_) | egui::Event::PasteImage(_) => out.2 = true,
                        _ => {}
                    }
                }
                out
            });
            if copy || pressed(cmd(Key::C)) {
                self.copy_selection();
            }
            if cut || pressed(cmd(Key::X)) {
                self.cut_selection();
            }
            if (copy || cut) && !self.clipboard.is_empty() {
                // Something on the system clipboard too, so the next Cmd+V
                // arrives as a paste.
                ctx.copy_text(format!("Beamistry: {} shapes", self.clipboard.len()));
            }
            if paste || pressed(cmd(Key::V)) {
                self.paste();
            }
        }
        if !typing && pressed(cmd(Key::A)) {
            self.selection = self.doc.shape_ids();
        }

        // Single keys only when no text field has focus.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (keys, shift) = ctx.input(|i| {
            // Plain keys only: Cmd+V is paste, not the Select tool.
            let k = |key| i.key_pressed(key) && !i.modifiers.command && !i.modifiers.ctrl;
            (
                [
                    k(Key::V),
                    k(Key::R),
                    k(Key::E),
                    k(Key::P),
                    k(Key::F),
                    k(Key::Delete) || k(Key::Backspace),
                    k(Key::Escape),
                    k(Key::ArrowLeft),
                    k(Key::ArrowRight),
                    k(Key::ArrowUp),
                    k(Key::ArrowDown),
                    k(Key::T),
                    k(Key::N),
                    k(Key::L),
                    k(Key::G),
                    k(Key::M),
                    k(Key::J),
                ],
                i.modifiers.shift,
            )
        });
        let [v, r, e, p, f, del, esc, left, right, up, down, t_key, n_key, l_key, g_key, m_key, j_key] =
            keys;
        if j_key {
            self.settings.dock_open = !self.settings.dock_open;
        }
        if l_key {
            self.tool = Tool::Line;
        }
        if g_key {
            self.tool = Tool::Polygon;
        }
        if m_key {
            self.tool = Tool::Measure;
        }
        if v {
            self.tool = Tool::Select;
        }
        if r {
            self.tool = Tool::Rect;
        }
        if e {
            self.tool = Tool::Ellipse;
        }
        if t_key {
            self.tool = Tool::Text;
        }
        if n_key {
            self.tool = Tool::Node;
            self.canvas.nodes.shape = self.selection.first().copied();
            self.canvas.nodes.selected.clear();
        }
        if p {
            self.preview = !self.preview;
        }
        if f {
            self.canvas.fit_requested = true;
        }
        if del {
            if self.tool == Tool::Node {
                crate::nodes::act(self, crate::nodes::NodeAction::Delete);
            } else {
                self.delete_selection();
            }
        }
        if esc {
            self.selection.clear();
            self.tool = Tool::Select;
            self.canvas.nodes = Default::default();
        }
        let step = if shift {
            self.settings.nudge_big_mm
        } else {
            self.settings.nudge_mm
        };
        let (dx, dy) = (
            (right as i32 - left as i32) as f64 * step,
            (up as i32 - down as i32) as f64 * step,
        );
        // In the preview the arrows step through the job instead.
        if (dx != 0.0 || dy != 0.0) && !self.preview {
            self.transform_selection(Affine::translate((dx, dy)));
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Untitled").into());
        let title = format!(
            "{}{} — Beamistry",
            name,
            if self.is_dirty() { " •" } else { "" }
        );
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Bounds of the current selection in mm, if any.
    pub fn selection_bounds(&self) -> Option<Rect> {
        self.doc.bounds_of(&self.selection)
    }

    /// Fits the view to the design, or the bed if the design is empty.
    pub fn fit_target(&self) -> Rect {
        let p = self.settings.profile();
        let bed = p.bed_rect();
        self.doc.bounds().map_or(bed, |b| b.union(bed))
    }

    pub fn add_shape(&mut self, path: kurbo::BezPath) {
        self.checkpoint();
        let layer = self.doc.layer_for_color(self.current_color);
        if let Ok(id) = self.doc.add_shape(layer, path) {
            self.selection = vec![id];
            self.selected_layer = Some(layer);
        }
        self.touched();
    }

    /// Adds an editable rectangle with the current corner radius.
    pub fn add_rect(&mut self, r: kurbo::Rect) {
        self.checkpoint();
        let layer = self.doc.layer_for_color(self.current_color);
        let d = beamistry_core::RectData::new(r, self.settings.rect_radius_mm);
        if let Ok(id) = self.doc.add_rect(layer, d) {
            self.selection = vec![id];
            self.selected_layer = Some(layer);
        }
        self.touched();
    }

    /// Changes a rectangle's size or corners, one undo step per pause.
    pub fn edit_rect(&mut self, id: ShapeId, d: beamistry_core::RectData) {
        let now = Instant::now();
        let coalesce = self
            .last_text_edit
            .is_some_and(|(sid, at)| sid == id && now.duration_since(at) < Duration::from_secs(1));
        if !coalesce {
            self.checkpoint();
        }
        self.last_text_edit = Some((id, now));
        self.doc.set_rect(id, d);
        self.touched();
    }

    /// New text at `at` (the left end of its baseline), selected for editing.
    pub fn add_text_at(&mut self, at: Point) {
        let family = self.fonts.default_family();
        let t = beamistry_core::text::TextData {
            family,
            transform: Affine::translate(at.to_vec2()).as_coeffs(),
            ..Default::default()
        };
        let outline = self.fonts.outline(&t);
        self.checkpoint();
        let layer = self.doc.layer_for_color(self.current_color);
        if let Ok(id) = self.doc.add_text(layer, t, outline) {
            self.selection = vec![id];
            self.selected_layer = Some(layer);
            self.focus_text = true;
        }
        self.tool = Tool::Select;
        self.touched();
    }

    /// Applies an edited text to a shape, with one undo step per pause in
    /// typing.
    pub fn edit_text(&mut self, id: ShapeId, t: beamistry_core::text::TextData) {
        let now = Instant::now();
        let coalesce = self
            .last_text_edit
            .is_some_and(|(sid, at)| sid == id && now.duration_since(at) < Duration::from_secs(1));
        if !coalesce {
            self.checkpoint();
        }
        self.last_text_edit = Some((id, now));
        let outline = self.fonts.outline(&t);
        self.doc.set_text(id, t, outline);
        self.touched();
    }

    /// The machine has a swappable head that shares pins with the print head.
    /// How far the page has faded in, 0..1 (pages ease in when the step
    /// changes). Always 1 in tests, so screenshots show whole pages.
    pub fn page_fade(&mut self, ctx: &egui::Context) -> f32 {
        if self.page_since.0 != self.phase {
            self.page_since = (self.phase, Instant::now());
        }
        if cfg!(test) || !theme::animations_on() {
            return 1.0;
        }
        let k = (self.page_since.1.elapsed().as_secs_f32() / 0.22).min(1.0);
        if k < 1.0 {
            ctx.request_repaint();
        }
        1.0 - (1.0 - k) * (1.0 - k)
    }

    /// Turns the laser on at a low power until turned off (or `minutes`).
    pub fn pointer_on(&mut self, power: f64, minutes: f64) {
        let p = self.settings.profile();
        let g = crate::laser_test::pointer_on_gcode(power, p.s_max);
        self.run_now(g);
        if self.is_connected() {
            let until = Instant::now()
                + std::time::Duration::from_secs_f64(minutes.clamp(0.5, 30.0) * 60.0);
            self.pointer = Some((until, power));
        }
    }

    /// Homes every axis (G28). Clears the motors-off lock.
    pub fn home_all(&mut self) {
        self.run_now("G28".into());
        self.must_home = None;
    }

    /// Homes X and Y. Clears the motors-off lock when only X and Y were off.
    pub fn home_xy(&mut self) {
        self.machine.send(Command::Home);
        if self.must_home == Some("xy") {
            self.must_home = None;
        }
    }

    /// Turns motors off so the head can be moved by hand. X and Y only, or
    /// all (Z may drop on some printers). Homing is needed afterwards.
    pub fn motors_off(&mut self, all: bool) {
        if !self.is_connected() || self.job_running {
            return;
        }
        if self.pointer.is_some() {
            self.laser_off_now();
        }
        if all {
            self.run_now("M5\nM84".into());
            self.must_home = Some("xyz");
        } else {
            self.run_now(
                "M5\nSET_STEPPER_ENABLE STEPPER=stepper_x ENABLE=0\nSET_STEPPER_ENABLE STEPPER=stepper_y ENABLE=0"
                    .into(),
            );
            if self.must_home.is_none() {
                self.must_home = Some("xy");
            }
        }
        self.info(tr(
            "Motors off: move the head by hand. Home before the next move or job.",
        ));
    }

    /// Refuses to move while motors were off and not homed since.
    fn blocked_by_motors_off(&mut self) -> bool {
        if self.must_home.is_some() {
            self.error(tr(
                "The motors were off: home first, so the position is right.",
            ));
            return true;
        }
        false
    }

    /// The macros shown as buttons: printing ones (extruder, filament,
    /// heaters) left out unless the settings say otherwise.
    pub fn filter_macros(&mut self) {
        let hide = !self.settings.show_print_macros;
        self.printer_macros = self
            .all_macros
            .iter()
            .filter(|m| !(hide && self.printing_macros.contains(m)))
            .cloned()
            .collect();
    }

    /// Moving the head counts as using the pointer: it stays on for at
    /// least another five minutes.
    pub fn keep_pointer(&mut self) {
        if let Some((until, power)) = self.pointer {
            let soon = Instant::now() + std::time::Duration::from_secs(300);
            self.pointer = Some((until.max(soon), power));
        }
    }

    /// Laser off at once (the pointer too).
    pub fn laser_off_now(&mut self) {
        self.pointer = None;
        let off = crate::laser_test::off_gcode();
        self.run_now(off.into());
    }

    /// The pointer's time is up, or the connection went: off.
    fn check_pointer(&mut self, ctx: &egui::Context) {
        if let Some((until, _)) = self.pointer {
            if !self.is_connected() {
                self.pointer = None;
            } else if Instant::now() >= until {
                self.laser_off_now();
                self.info(tr("The laser pointer turned itself off."));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
        }
    }

    /// Writes the settings file now if anything changed.
    pub fn save_settings_now(&mut self) {
        if let Some(store) = &mut self.store {
            store.sync(&mut self.settings);
        }
    }

    /// Klipper's travel limits: when the work area still starts at 0 but
    /// the head goes below it, use the real range (once, and say so).
    fn take_axis_limits(&mut self, [x0, y0, x1, y1]: [f64; 4]) {
        let p = self.settings.profile_mut();
        // Travel limits are for the nozzle; the laser's dot is offset.
        let [ox, oy] = p.laser_offset_mm;
        let (x0, y0, x1, y1) = (x0 + ox, y0 + oy, x1 + ox, y1 + oy);
        let below = x0 < -0.5 || y0 < -0.5;
        let untouched = p.bed_x0_mm == 0.0 && p.bed_y0_mm == 0.0 && !p.bed_calibrated;
        if below && untouched && x1 > x0 && y1 > y0 {
            p.bed_x0_mm = x0;
            p.bed_y0_mm = y0;
            p.bed_width_mm = x1 - x0;
            p.bed_height_mm = y1 - y0;
            self.info(tf(
                "The head reaches X {} and Y {}: the work area now uses the printer's real coordinates (Settings › Machine).",
                &[&format!("{x0:.0}"), &format!("{y0:.0}")],
            ));
        }
    }

    /// Removes a saved machine. The one in use stays in use (or the first
    /// one, if that was it); disconnects if it was connected.
    pub fn delete_machine(&mut self, idx: usize) {
        if idx >= self.settings.profiles.len() {
            return;
        }
        let active = self.settings.active_profile;
        if idx == active && self.is_connected() {
            self.disconnect();
        }
        self.settings.profiles.remove(idx);
        self.settings.active_profile = match active {
            a if a > idx => a - 1,
            a if a == idx => 0,
            a => a,
        }
        .min(self.settings.profiles.len().saturating_sub(1));
        if self.wizard.as_ref().is_some_and(|w| w.index.is_some()) {
            self.wizard = None;
        }
    }

    pub fn swappable_head(&self) -> bool {
        self.head_mode.is_some()
            || self
                .settings
                .profile()
                .klipper
                .as_ref()
                .is_some_and(|k| k.shared_pins && !k.head_sections.is_empty())
    }

    /// The printer is in laser mode: from its mode file, or (single-head
    /// setups and tests) Beamistry's macros being loaded.
    pub fn laser_config_loaded(&self) -> bool {
        match self.head_mode {
            Some(laser) => laser,
            None => self
                .printer_macros
                .iter()
                .any(|m| m.eq_ignore_ascii_case("OPENLASER_START")),
        }
    }

    /// "Laser mode" / "Printer mode" for a connected swappable head.
    pub fn head_mode_label(&self) -> Option<&'static str> {
        (self.is_connected() && self.swappable_head()).then(|| {
            if self.laser_config_loaded() {
                tr("Laser mode")
            } else {
                tr("Printer mode")
            }
        })
    }

    /// Switches a swappable head between printer and laser mode, in the
    /// background. Klipper restarts.
    pub fn switch_head(&mut self, laser: bool) {
        let url = self.settings.profile().connection.url().to_string();
        if url.is_empty() {
            return;
        }
        if self.job_running || self.head_task.is_some() {
            return;
        }
        let sections = self
            .settings
            .profile()
            .klipper
            .as_ref()
            .map(|k| k.head_sections.clone())
            .unwrap_or_default();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = beamistry_drivers::setup::Setup::new(&url)
                .and_then(|s| s.switch_mode(laser, &sections))
                .map_err(|e| e.to_string());
            let _ = tx.send(r);
        });
        self.head_task = Some(rx);
        self.log(format!(
            "Switching to {} mode: Klipper restarts…",
            if laser { "laser" } else { "printer" }
        ));
    }

    /// Repairs config files an older version switched to laser mode badly
    /// (Klipper: "Option 'z_offset' in section 'probe' must be specified",
    /// or "'maximum_mcu_duration' … must have maximum of 3.0").
    pub fn repair_head(&mut self) {
        let url = self.settings.profile().connection.url().to_string();
        if url.is_empty() {
            return;
        }
        self.repair_at(url);
    }

    /// Repairs the config files of the printer at `url` (see
    /// [`beamistry_drivers::setup::Setup::repair`]).
    pub fn repair_at(&mut self, url: String) {
        if self.repair_task.is_some() || self.head_task.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = beamistry_drivers::setup::Setup::new(&url)
                .and_then(|s| s.repair())
                .map_err(|e| e.to_string());
            let _ = tx.send(r);
        });
        self.repair_task = Some(rx);
        self.log(tr("Checking the config files…").to_string());
    }

    fn poll_repair(&mut self) {
        let Some(rx) = &self.repair_task else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.repair_task = None;
        match r {
            Ok(files) if files.is_empty() => {
                self.info(tr("The config files are fine: nothing to repair."))
            }
            Ok(files) => {
                self.info(tf(
                    "Repaired {} (backed up first) and restarted Klipper.",
                    &[&files.join(", ")],
                ));
                self.machine.send(Command::Disconnect);
                self.connect();
            }
            Err(e) => self.error(tf("Could not repair: {}", &[&e])),
        }
    }

    fn poll_head_switch(&mut self) {
        let Some(rx) = &self.head_task else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.head_task = None;
        match r {
            Ok(sw) => {
                let mode = if sw.laser { "Laser" } else { "Printer" };
                match (&sw.note, sw.rolled_back) {
                    (Some(n), true) => self.error(n.clone()),
                    (Some(n), false) => self.error(format!("{mode} mode: {n}")),
                    (None, _) => self.info(format!("{mode} mode is on. Klipper is ready.")),
                }
                self.log(format!("Files changed: {}", sw.changed.join(", ")));
                // Reconnect so the new set of macros and objects is read.
                self.machine.send(Command::Disconnect);
                self.connect();
            }
            Err(e) => self.error(tf("Could not switch modes: {}", &[&e])),
        }
    }

    pub fn world_center_of_bed(&self) -> Point {
        let p = self.settings.profile();
        p.bed_rect().center()
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(store) = &mut self.store {
            store.tick(&mut self.settings);
        }
        let ctx = ui.ctx().clone();
        let look = (self.settings.appearance, ctx.system_theme());
        if self.applied_look != Some(look) {
            theme::apply(&ctx, &self.settings.appearance);
            self.applied_look = Some(look);
        }
        if self.applied_lang != Some(self.settings.language) {
            apply_language(&ctx, self.settings.language, &mut self.cjk_loaded);
            self.applied_lang = Some(self.settings.language);
        }
        self.history.limit = self.settings.undo_steps.max(1);
        // A daily look for new versions while open.
        if self.settings.check_updates
            && self.settings.update_daily
            && !cfg!(test)
            && now_secs().saturating_sub(self.settings.update_last) > 86_400
        {
            self.settings.update_last = now_secs();
            self.updater.check(self.settings.update_prereleases);
        }
        let delay = self.settings.tooltip_delay_s.max(0.0);
        if (ctx.global_style().interaction.tooltip_delay - delay).abs() > 1e-3 {
            ctx.all_styles_mut(|st| st.interaction.tooltip_delay = delay);
        }
        beamistry_drivers::setup::KEEP_BACKUPS.store(
            self.settings.backups_keep,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.handle_machine_events();
        crate::remote_app::tick(self, &ctx);
        if self.reconnect.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.poll_head_switch();
        self.poll_repair();
        if self.head_task.is_some() || self.repair_task.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        self.shortcuts(&ctx);
        self.update_title(&ctx);

        panels::menu_bar(self, ui);
        workflow::phase_bar(self, ui);
        let fade = self.page_fade(&ctx);
        // Pages without a canvas ease in: fade up and settle a few points.
        let ease_in = |ui: &mut egui::Ui| {
            ui.set_opacity(fade);
            ui.add_space((1.0 - fade) * 10.0);
        };
        match self.phase {
            Phase::Machine => {
                let r = egui::CentralPanel::no_frame().show(ui, |ui| {
                    ease_in(ui);
                    pages::machine_page(self, ui)
                });
                crate::welcome::mark(&ctx, "page", r.response.rect);
            }
            Phase::Material => {
                let r = egui::CentralPanel::no_frame().show(ui, |ui| {
                    ease_in(ui);
                    pages::material_page(self, ui)
                });
                crate::welcome::mark(&ctx, "page", r.response.rect);
            }
            Phase::Design => {
                panels::status_bar(self, ui);
                panels::toolbar(self, ui);
                panels::right_panel(self, ui);
                crate::dock::attached(self, ui);
                let area = egui::CentralPanel::no_frame()
                    .show(ui, |ui| canvas::show(self, ui))
                    .response
                    .rect;
                crate::welcome::mark(&ctx, "canvas", area);
                crate::dock::show(self, &ctx, area);
            }
            Phase::Device => {
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    ease_in(ui);
                    crate::device_page::show(self, ui)
                });
            }
            Phase::Prepare | Phase::Run => {
                self.preview = true;
                workflow::side_panel(self, ui);
                crate::dock::attached(self, ui);
                let area = egui::CentralPanel::no_frame()
                    .show(ui, |ui| canvas::show(self, ui))
                    .response
                    .rect;
                crate::welcome::mark(&ctx, "canvas", area);
                crate::dock::show(self, &ctx, area);
            }
        }
        panels::dialogs(self, &ctx);
        crate::settings::window(self, &ctx);
        crate::help::window(self, &ctx);
        crate::pcb_dialog::window(self, &ctx);
        crate::tools::window(self, &ctx);
        crate::laser_test::window(self, &ctx);
        crate::bed_cal::window(self, &ctx);
        crate::stl_ui::window(self, &ctx);
        crate::beam_dir::window(self, &ctx);
        self.check_pointer(&ctx);
        crate::controls::head_confirm_dialog(self, &ctx);
        crate::remote_app::window(self, &ctx);
        crate::bed_points::popup(self, &ctx);
        crate::welcome::show(self, &ctx);
        crate::materials_ui::editor_window(self, &ctx);
        crate::edit::windows(self, &ctx);
        crate::make_ui::window(self, &ctx);
        crate::calibrate::window(self, &ctx);
        crate::templates::window(self, &ctx);
        crate::export_ui::window(self, &ctx);
        crate::focus_cal::window(self, &ctx);
        crate::position_guide::window(self, &ctx);
        crate::project_ui::window(self, &ctx);
        crate::macro_builder::window(self, &ctx);
        crate::history::track(self);
        if let Some(splash) = &mut self.splash {
            if !crate::splash::show(splash, &ctx) {
                self.splash = None;
            }
        }

        // Drop files anywhere to import them.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // Gerber and drill files dropped together: one PCB set.
        let (pcb, dropped): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| {
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            PCB_EXTS.contains(&ext.as_str())
        });
        if !pcb.is_empty() {
            self.phase = Phase::Design;
            crate::pcb_dialog::open_with(self, &pcb);
        }
        for path in dropped {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ext == beamistry_core::project::EXTENSION
                || ext == beamistry_core::project::LEGACY_EXTENSION
                || ext == beamistry_core::project::OLD_EXTENSION
            {
                self.open_project_path(&path);
                continue;
            }
            if self.phase != Phase::Design {
                self.phase = Phase::Design;
            }
            self.import_path(&path);
        }

        if let Some((_, _, at)) = &self.notice {
            if at.elapsed() > Duration::from_secs(5) {
                self.notice = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if self.is_connected() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.plan_task.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.save_settings_now();
        // Also where versions before 0.2.4 read them from.
        eframe::set_value(storage, eframe::APP_KEY, &self.settings);
    }

    fn on_exit(&mut self) {
        if self.pointer.is_some() {
            self.laser_off_now();
        }
        self.save_settings_now();
    }
}
