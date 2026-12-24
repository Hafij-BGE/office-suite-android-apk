//! The small coral on the Reefora app icons, drawn in code over an app's mark as on its launcher
//! icon. This file belongs to this fork, not to upstream; Writer, Slides (`deckcraft/`), Sheets
//! (`gridcraft/`) and the Android shell all build it.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

/// The coral's branches: where each starts, its Bézier segments and its width. The foot of the
/// coral is near (0, 0) and it grows upwards.
const BRANCHES: [([f32; 2], &[[f32; 6]], f32); 6] = [
    ([0.0, 40.0], &[[0.0, -20.0, 6.0, -60.0, 0.0, -108.0], [-4.0, -140.0, -14.0, -160.0, -12.0, -196.0]], 30.0),
    ([2.0, -20.0], &[[-34.0, -40.0, -66.0, -58.0, -76.0, -100.0], [-82.0, -126.0, -78.0, -140.0, -84.0, -160.0]], 26.0),
    ([4.0, -52.0], &[[40.0, -64.0, 62.0, -86.0, 66.0, -124.0], [68.0, -146.0, 64.0, -158.0, 70.0, -178.0]], 26.0),
    ([-58.0, -66.0], &[[-88.0, -66.0, -112.0, -76.0, -122.0, -104.0]], 22.0),
    ([56.0, -82.0], &[[84.0, -80.0, 106.0, -88.0, 116.0, -114.0]], 22.0),
    ([-2.0, -112.0], &[[14.0, -130.0, 24.0, -146.0, 26.0, -170.0]], 20.0),
];

/// Draws the coral in the lower left corner of the mark in `r`. `cream`: the light coral, for a
/// mark whose own colour is close to pink.
pub fn paint(p: &Painter, r: Rect, cream: bool) {
    let c = Color32::from_rgb;
    let (light, body) = if cream { (Color32::WHITE, c(0xFF, 0xE9, 0xDC)) } else { (c(0xFF, 0xC2, 0xB5), c(0xFF, 0x54, 0x70)) };
    // The mark is 512 units wide; the coral stands inside its rounded corner.
    let k = r.width() / 512.0;
    let scale = 0.72;
    let layers = [
        (vec2(3.0, 5.0), 1.12, 8.0, c(0x10, 0x14, 0x30).gamma_multiply(0.28)),
        (vec2(0.0, 0.0), 1.0, 0.0, body),
        (vec2(-4.0, -2.0), 0.36, 0.0, light),
    ];
    for (shift, grow, extra, color) in layers {
        let at = |x: f32, y: f32| r.min + (vec2(118.0, 474.0) + (vec2(x, y) + shift) * scale) * k;
        for (start, segments, width) in BRANCHES {
            let width = (width * grow + extra) * scale * k;
            let mut from = start;
            let mut points: Vec<Pos2> = vec![at(from[0], from[1])];
            for s in segments {
                for i in 1..=10 {
                    let t = i as f32 / 10.0;
                    let u = 1.0 - t;
                    let on = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                    points.push(at(on(from[0], s[0], s[2], s[4]), on(from[1], s[1], s[3], s[5])));
                }
                from = [s[4], s[5]];
            }
            // Round ends.
            p.circle_filled(at(start[0], start[1]), width / 2.0, color);
            p.circle_filled(at(from[0], from[1]), width / 2.0, color);
            p.add(Shape::line(points, Stroke::new(width, color)));
        }
    }
}
