// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use kurbo::Shape;

/// A small board as KiCad 8 writes it: two round-rect pads joined by a
/// 0.25 mm trace, a round via, a filled zone, and a 20 × 10 mm outline.
const COPPER: &str = "%TF.GenerationSoftware,KiCad,Pcbnew,8.0.0*%
%TF.FileFunction,Copper,L1,Top*%
%FSLAX46Y46*%
G04 Gerber Fmt 4.6, Leading zero omitted, Abs format (unit mm)*
%MOMM*%
%LPD*%
G01*
G04 APERTURE LIST*
%AMRoundRect*
0 Rectangle with rounded corners*
0 $1 Rounding radius*
0 $2 $3 $4 $5 $6 $7 $8 $9 X,Y pos of 4 corners*
0 Add a 4 corners polygon primitive as box body*
4,1,4,$2,$3,$4,$5,$6,$7,$8,$9,$2,$3,0*
0 Add four circle primitives for the rounded corners*
1,1,$1+$1,$2,$3*
1,1,$1+$1,$4,$5*
1,1,$1+$1,$6,$7*
1,1,$1+$1,$8,$9*
0 Add four rect primitives between the rounded corners*
20,1,$1+$1,$2,$3,$4,$5,0*
20,1,$1+$1,$4,$5,$6,$7,0*
20,1,$1+$1,$6,$7,$8,$9,0*
20,1,$1+$1,$8,$9,$2,$3,0*%
%ADD10RoundRect,0.250000X-0.600000X-0.750000X0.600000X-0.750000X0.600000X0.750000X-0.600000X0.750000X0*%
%ADD11C,0.250000*%
%ADD12C,0.800000*%
G04 APERTURE END LIST*
D10*
X5000000Y-5000000D03*
X15000000Y-5000000D03*
D11*
X5000000Y-5000000D02*
X15000000Y-5000000D01*
D12*
X10000000Y-2000000D03*
G36*
X2000000Y-9500000D02*
X8000000Y-9500000D01*
X8000000Y-8000000D01*
X2000000Y-8000000D01*
X2000000Y-9500000D01*
G37*
M02*
";

const OUTLINE: &str = "%FSLAX46Y46*%
%MOMM*%
%ADD10C,0.100000*%
D10*
X0Y0D02*
X20000000Y0D01*
X20000000Y-10000000D01*
X0Y-10000000D01*
X0Y0D01*
M02*
";

const DRILLS: &str = "M48\nMETRIC\nT1C0.800\n%\nT1\nX5.0Y-5.0\nX15.0Y-5.0\nM30\n";

fn files() -> PcbFiles {
    PcbFiles {
        copper: COPPER.into(),
        outline: Some(OUTLINE.into()),
        drills: Some(DRILLS.into()),
        silkscreen: None,
    }
}

#[test]
fn silkscreen_stays_on_the_board() {
    let mut f = files();
    // A line across the board and a pad far outside it.
    f.silkscreen = Some(
        "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.300000*%\n%ADD11C,1.000000*%\nD10*\nX2000000Y-2000000D02*\nX8000000Y-2000000D01*\nD11*\nX500000000Y500000000D03*\nM02*\n"
            .into(),
    );
    let r = build(&f, &PcbSettings::default()).unwrap();
    assert!(!r.silk.is_empty(), "the line is engraved");
    for p in &r.silk {
        let b = kurbo::Shape::bounding_box(p);
        assert!(
            b.x1 <= r.board.x1 + 0.1 && b.y1 <= r.board.y1 + 0.1,
            "kept to the board: {b:?}"
        );
    }
    assert!(build(&files(), &PcbSettings::default())
        .unwrap()
        .silk
        .is_empty());
}

#[test]
fn reads_kicad_copper() {
    let layer = gerber::parse(COPPER).unwrap();
    let b = layer.bounds().unwrap();
    // The zone starts at x = 2; pads are 1.2 × 1.5 mm plus a 0.25 mm corner
    // radius around (5,-5) and (15,-5).
    assert!((b.x0 - 2.0).abs() < 0.01, "{b:?}");
    assert!((b.x1 - (15.0 + 0.6 + 0.25)).abs() < 0.01, "{b:?}");
    assert!((b.y0 - (-9.5)).abs() < 0.01, "zone bottom: {b:?}");
    assert!((b.y1 - (-1.6)).abs() < 0.01, "via top: {b:?}");
}

#[test]
fn copper_area_is_close_to_drawn() {
    let layer = gerber::parse(COPPER).unwrap();
    let mut m = raster::Mask::new(layer.bounds().unwrap().inflate(1.0, 1.0), 0.02);
    m.paint_layer(&layer);
    // Two pads (1.7 × 2.0 minus rounded corners), trace, via, zone 6 × 1.5.
    let pad = 1.7 * 2.0 - (4.0 - std::f64::consts::PI) * 0.25 * 0.25;
    let trace = (10.0 - 1.7) * 0.25; // only the part between the pads
    let via = std::f64::consts::PI * 0.4 * 0.4;
    let expect = 2.0 * pad + trace + via + 9.0;
    assert!(
        (m.area() - expect).abs() / expect < 0.03,
        "area {} vs {}",
        m.area(),
        expect
    );
}

#[test]
fn isolation_keeps_away_from_copper_and_stays_in_board() {
    let s = PcbSettings::default();
    let r = build(&files(), &s).unwrap();
    assert!(
        (r.board.width() - 20.0).abs() < 0.2 && (r.board.height() - 10.0).abs() < 0.2,
        "{:?}",
        r.board
    );
    assert!(!r.ablate.is_empty());
    assert_eq!(r.drill_count, 2);
    // The band is roughly copper perimeter × isolation width (corners round off).
    assert!(
        r.ablate_area_mm2 > 15.0 && r.ablate_area_mm2 < 40.0,
        "{}",
        r.ablate_area_mm2
    );
    // A point on the trace must not be ablated; the pad centre is a drill mark.
    let ablated = |p: Point| r.ablate.iter().filter(|c| c.winding(p) != 0).count() % 2 == 1;
    assert!(
        !ablated(Point::new(10.0, 5.0)),
        "trace centre (board coords)"
    );
    assert!(ablated(Point::new(5.0, 5.0)), "drill mark in the pad");
    assert!(
        !ablated(Point::new(18.0, 8.0)),
        "far from copper stays (isolation only)"
    );
    assert!(
        !ablated(Point::new(0.02, 5.0)),
        "never outside the board edge"
    );
}

#[test]
fn full_clear_removes_more_than_isolation() {
    let iso = build(&files(), &PcbSettings::default()).unwrap();
    let all = build(
        &files(),
        &PcbSettings {
            process: Process::FullClear,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(all.ablate_area_mm2 > iso.ablate_area_mm2 * 2.0);
    // Board ~203 mm² (the 0.1 mm outline line counts) minus ~18 mm² copper
    // minus the half-dot keep-outs.
    assert!(
        all.ablate_area_mm2 > 170.0 && all.ablate_area_mm2 < 190.0,
        "{}",
        all.ablate_area_mm2
    );
}

#[test]
fn mirror_flips_left_and_right() {
    let s = PcbSettings {
        mirror: true,
        drill_marks: false,
        ..Default::default()
    };
    let r = build(&files(), &s).unwrap();
    let b = r
        .copper
        .iter()
        .map(|p| p.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap();
    // Copper spans x 4.15–15.85 on a 20 mm board: mirrored it's 4.15–15.85 too
    // (symmetric pads), but the via at x=10 and the zone at x=2–8 move.
    let zone_left = r
        .copper
        .iter()
        .map(|p| p.bounding_box())
        .find(|bb| (bb.width() - 6.0).abs() < 0.1)
        .expect("zone outline");
    assert!(
        zone_left.x0 > 11.0,
        "zone moved to the right: {zone_left:?}"
    );
    assert!(b.x1 <= 20.0 + 1e-6);
}

#[test]
fn missing_copper_is_an_error() {
    let f = PcbFiles {
        copper: "%FSLAX46Y46*%\n%MOMM*%\nM02*\n".into(),
        ..Default::default()
    };
    assert!(build(&f, &PcbSettings::default()).is_err());
}

#[test]
fn step_repeat_blocks_quadrants_and_aperture_transforms() {
    // A 1 mm square flashed in a 3 × 2 step and repeat, 5 mm apart.
    let sr = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10R,1X1*%\n%SRX3Y2I5J5*%\nD10*\nX0Y0D03*\n%SR*%\nM02*\n";
    let l = gerber::parse(sr).unwrap();
    assert_eq!(l.prims.len(), 6);
    let b = l.bounds().unwrap();
    assert!(
        (b.x1 - 10.5).abs() < 1e-9 && (b.y1 - 5.5).abs() < 1e-9,
        "{b:?}"
    );

    // A block aperture (two circles) flashed twice.
    let ab =
        "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,1*%\n%ABD20*%\nD10*\nX0Y0D03*\nX2000000Y0D03*\n%AB*%\n\
              D20*\nX10000000Y0D03*\nX20000000Y0D03*\nM02*\n";
    let l = gerber::parse(ab).unwrap();
    assert_eq!(l.prims.len(), 4, "the block itself doesn't draw");
    let b = l.bounds().unwrap();
    assert!(
        (b.x0 - 9.5).abs() < 1e-9 && (b.x1 - 22.5).abs() < 1e-9,
        "{b:?}"
    );

    // G74: a quarter circle with unsigned I/J.
    let q = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.1*%\nD10*\nG74*\nX10000000Y0D02*\nG03X0Y10000000I10000000J0D01*\nM02*\n";
    let l = gerber::parse(q).unwrap();
    let b = l.bounds().unwrap();
    assert!(
        b.x0 > -0.1 && b.y0 > -0.1 && (b.x1 - 10.05).abs() < 0.01,
        "centre at 0,0: {b:?}"
    );

    // LR rotates a 2 × 1 rectangle to stand up.
    let lr = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10R,2X1*%\n%LR90*%\nD10*\nX0Y0D03*\nM02*\n";
    let b = gerber::parse(lr).unwrap().bounds().unwrap();
    assert!(
        (b.width() - 1.0).abs() < 1e-9 && (b.height() - 2.0).abs() < 1e-9,
        "{b:?}"
    );

    // A thermal macro: four quarters.
    let th =
        "%FSLAX46Y46*%\n%MOMM*%\n%AMTH*\n7,0,0,2,1,0.2,0*%\n%ADD11TH*%\nD11*\nX0Y0D03*\nM02*\n";
    let l = gerber::parse(th).unwrap();
    assert_eq!(l.prims.len(), 4);
    assert!((l.bounds().unwrap().width() - 2.0).abs() < 0.05);
}
