// SPDX-License-Identifier: GPL-3.0-or-later
//! Problems with the design or the job, found before they waste material:
//! shown as a chip on the canvas, as badges on shapes, and in a list that
//! selects and zooms to what's wrong.

use kurbo::{PathEl, Rect, Shape as _};
use openlaser_core::{LayerMode, ShapeId};

use crate::app::{App, Phase};
use crate::i18n::{tf, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub level: Level,
    pub title: String,
    pub detail: String,
    /// Shapes it's about (selected and zoomed to when clicked).
    pub shapes: Vec<ShapeId>,
}

/// "1 thing" or "{} things".
fn count(n: usize, one: &'static str, many: &'static str) -> String {
    if n == 1 {
        tr(one).to_string()
    } else {
        tf(many, &[&n])
    }
}

fn closed(path: &kurbo::BezPath) -> bool {
    let els = path.elements();
    if els.is_empty() {
        return true;
    }
    if els.iter().any(|e| matches!(e, PathEl::ClosePath)) {
        return true;
    }
    // Paths whose ends meet count as closed (the planner does the same).
    let start = els.iter().find_map(|e| match e {
        PathEl::MoveTo(p) => Some(*p),
        _ => None,
    });
    let end = els.iter().rev().find_map(|e| match e {
        PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => Some(*p),
        _ => None,
    });
    matches!((start, end), (Some(a), Some(b)) if a.distance(b) < 0.01)
}

/// Every problem worth telling the user about, worst first.
pub fn collect(app: &App, families: Option<&[String]>) -> Vec<Issue> {
    let mut out = Vec::new();
    let prof = app.settings.profile();
    let bed = Rect::new(0.0, 0.0, prof.bed_width_mm, prof.bed_height_mm);
    let placing = matches!(app.phase, Phase::Prepare | Phase::Run);
    let off = if placing {
        app.job_offset().unwrap_or_default()
    } else {
        kurbo::Vec2::ZERO
    };

    let mut outside = Vec::new();
    let mut open_fill = Vec::new();
    let mut tiny = Vec::new();
    let mut seen: std::collections::HashMap<(openlaser_core::LayerId, [i64; 4], usize), ShapeId> =
        std::collections::HashMap::new();
    let mut dupes = Vec::new();
    let mut missing_font = Vec::new();
    let mut off_layers: std::collections::BTreeMap<String, usize> = Default::default();

    for (id, s) in app.doc.shapes() {
        let Some(layer) = app.doc.layer(s.layer) else {
            continue;
        };
        if !layer.enabled {
            *off_layers.entry(layer.name.clone()).or_default() += 1;
            continue;
        }
        let b = s.path.bounding_box() + off;
        let eps = 1e-6;
        if b.x0 < bed.x0 - eps || b.y0 < bed.y0 - eps || b.x1 > bed.x1 + eps || b.y1 > bed.y1 + eps
        {
            outside.push(id);
        }
        if layer.mode == LayerMode::Fill && s.image.is_none() && !closed(&s.path) {
            open_fill.push(id);
        }
        if s.image.is_none() && b.width().max(b.height()) < 0.2 {
            tiny.push(id);
        }
        let key = (
            s.layer,
            [
                (b.x0 * 100.0).round() as i64,
                (b.y0 * 100.0).round() as i64,
                (b.x1 * 100.0).round() as i64,
                (b.y1 * 100.0).round() as i64,
            ],
            s.path.elements().len(),
        );
        match seen.get(&key) {
            Some(first) => {
                if !dupes.contains(first) {
                    dupes.push(*first);
                }
                dupes.push(id);
            }
            None => {
                seen.insert(key, id);
            }
        }
        if let Some(t) = &s.text {
            if !t.family.is_empty() && t.family != openlaser_core::text::SINGLE_LINE {
                missing_font.push((id, t.family.clone()));
            }
        }
    }

    if !outside.is_empty() {
        out.push(Issue {
            level: Level::Error,
            title: count(
                outside.len(),
                "1 shape is outside the work area",
                "{} shapes are outside the work area",
            ),
            detail: tr(
                "The laser can't reach them. Move them onto the bed (red hatching shows where).",
            )
            .into(),
            shapes: outside,
        });
    }
    if !open_fill.is_empty() {
        out.push(Issue {
            level: Level::Warning,
            title: count(open_fill.len(), "1 open shape on a Fill layer", "{} open shapes on Fill layers"),
            detail: tr("Fills need closed outlines; these won't be filled. Close them, or put them on a Line layer.").into(),
            shapes: open_fill,
        });
    }
    if !dupes.is_empty() {
        out.push(Issue {
            level: Level::Warning,
            title: tf(
                "{} shapes lie exactly on top of each other",
                &[&dupes.len()],
            ),
            detail: tr(
                "Each copy burns again: usually a duplicate by mistake. Delete the extra ones.",
            )
            .into(),
            shapes: dupes,
        });
    }
    if !tiny.is_empty() {
        out.push(Issue {
            level: Level::Info,
            title: count(
                tiny.len(),
                "1 shape is smaller than 0.2 mm",
                "{} shapes are smaller than 0.2 mm",
            ),
            detail: tr("Too small to show up; often stray points from an import.").into(),
            shapes: tiny,
        });
    }
    // Text in a font this computer doesn't have (opened from another one).
    if let Some(fams) = families {
        let mut by_font: std::collections::BTreeMap<String, Vec<ShapeId>> = Default::default();
        for (id, fam) in missing_font {
            if !fams.iter().any(|f| f.eq_ignore_ascii_case(&fam)) {
                by_font.entry(fam).or_default().push(id);
            }
        }
        for (fam, ids) in by_font {
            out.push(Issue {
                level: Level::Warning,
                title: tf("Font {} isn't installed", &[&fam]),
                detail: tr(
                    "The text keeps its current shape, but editing it will switch to another font.",
                )
                .into(),
                shapes: ids,
            });
        }
    }
    for (name, n) in off_layers {
        out.push(Issue {
            level: Level::Info,
            title: tf("Layer {} is off: {} shapes won't burn", &[&name, &n]),
            detail: tr(
                "Turn on \"Send to machine\" in the layer's settings if that's not intended.",
            )
            .into(),
            shapes: Vec::new(),
        });
    }
    // Settings that are risky or likely mistakes.
    for (_, l) in app.doc.used_layers() {
        if !l.enabled {
            continue;
        }
        let s = &l.settings;
        if s.power_pct >= 90.0 && s.speed_mm_min < 300.0 && l.mode == LayerMode::Fill {
            out.push(Issue {
                level: Level::Warning,
                title: tf("Layer {}: full power at low speed on a fill", &[&l.name]),
                detail: tr("Fills at this power and speed can scorch or catch fire. Check the settings, and stay at the machine.").into(),
                shapes: Vec::new(),
            });
        }
    }
    if app.doc.shape_count() > 0 && app.doc.material.is_none() && !app.settings.materials.is_empty()
    {
        out.push(Issue {
            level: Level::Info,
            title: tr("No material chosen").into(),
            detail: tr("Choose one in the Material step or at the top of the layer panel to fill in settings.").into(),
            shapes: Vec::new(),
        });
    }
    if app.material_modified() {
        out.push(Issue {
            level: Level::Info,
            title: tr("Material settings changed but not saved").into(),
            detail: tr("Save them in the material bar if you want to keep them for next time.")
                .into(),
            shapes: Vec::new(),
        });
    }
    out.sort_by_key(|i| i.level);
    out
}

/// The cached list for the current state.
pub fn current(app: &mut App) -> &[Issue] {
    let off = app.job_offset().map(|v| [v.x.to_bits(), v.y.to_bits()]);
    let scanning = app.fonts.is_scanning();
    let key = (
        app.rev,
        scanning,
        off,
        app.phase as u8,
        app.settings.active_profile,
        app.material_modified(),
        app.doc.material.is_some(),
    );
    if app.issues_cache.as_ref().is_none_or(|(k, _)| *k != key) {
        let fams = (!app.fonts.is_scanning()).then(|| app.fonts.families());
        let list = collect(app, fams.as_deref());
        app.issues_cache = Some((key, list));
    }
    &app.issues_cache.as_ref().expect("just set").1
}

/// Cache key: (revision, fonts scanning, offset, phase, profile, modified, has material).
pub type CacheKey = (u64, bool, Option<[u64; 2]>, u8, usize, bool, bool);

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::BezPath;

    #[test]
    fn open_and_closed_paths() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((10.0, 0.0));
        assert!(!closed(&p));
        p.line_to((0.0, 0.0));
        assert!(closed(&p), "ends meet");
        let r = openlaser_core::primitives::rect(Rect::new(0.0, 0.0, 1.0, 1.0));
        assert!(closed(&r));
    }

    fn app() -> App {
        App::with_parts(
            crate::app::Settings::default(),
            openlaser_drivers::MachineHandle::spawn(|| {}),
        )
    }

    #[test]
    fn finds_shapes_off_the_bed_and_duplicates() {
        let mut app = app();
        assert!(
            collect(&app, None).is_empty(),
            "empty design has no problems"
        );
        let (w, _) = {
            let p = app.settings.profile();
            (p.bed_width_mm, p.bed_height_mm)
        };
        app.add_shape(openlaser_core::primitives::rect(Rect::new(
            10.0, 10.0, 20.0, 20.0,
        )));
        assert!(collect(&app, None).iter().all(|i| i.level != Level::Error));
        app.add_shape(openlaser_core::primitives::rect(Rect::new(
            w - 5.0,
            10.0,
            w + 5.0,
            20.0,
        )));
        let list = collect(&app, None);
        assert_eq!(list[0].level, Level::Error, "worst first");
        assert_eq!(list[0].shapes.len(), 1);
        app.add_shape(openlaser_core::primitives::rect(Rect::new(
            10.0, 10.0, 20.0, 20.0,
        )));
        let list = collect(&app, None);
        assert!(list
            .iter()
            .any(|i| i.shapes.len() == 2 && i.level == Level::Warning));
    }

    #[test]
    fn open_shapes_on_fill_layers() {
        let mut app = app();
        let mut p = kurbo::BezPath::new();
        p.move_to((10.0, 10.0));
        p.line_to((30.0, 10.0));
        p.line_to((30.0, 30.0));
        app.add_shape(p);
        let layer = app.doc.layer_for_color(app.current_color);
        assert!(
            collect(&app, None).is_empty(),
            "open is fine on a Line layer"
        );
        app.doc.layer_mut(layer).unwrap().mode = LayerMode::Fill;
        assert!(collect(&app, None)
            .iter()
            .any(|i| i.level == Level::Warning));
    }
}
