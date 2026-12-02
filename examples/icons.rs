//! Writes every icon, by day and by night, to a PPM image for checking
//! the shapes outside a terminal: cargo run --example icons -- out.ppm

use weather_tui::gfx::{self, Canvas, Phase};
use weather_tui::weather::Kind;

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icons.ppm".into());
    let kinds = [
        Kind::Sun,
        Kind::PartCloud,
        Kind::Cloud,
        Kind::Fog,
        Kind::Rain,
        Kind::Snow,
        Kind::Thunder,
    ];
    let (cw, ch) = (64usize, 16usize);
    let phases = [Phase::Day, Phase::Night, Phase::Dusk];
    let (w, h) = (cw * kinds.len(), ch * phases.len() + 8);
    let mut out = vec![(0u8, 0u8, 0u8); w * h];
    for (row, phase) in phases.into_iter().enumerate() {
        for (col, kind) in kinds.into_iter().enumerate() {
            let (top, bottom) = gfx::sky(kind, phase);
            let mut c = Canvas::gradient(cw, ch, top, bottom);
            let night = phase == Phase::Night;
            if night && matches!(kind, Kind::Sun | Kind::PartCloud) {
                gfx::draw_stars(&mut c, 0.0, 0.0);
            }
            gfx::draw_icon(&mut c, kind, night, 2.0, 1.0, 14.0);
            let ink = gfx::ink_for(c.cell_colour(26, 3));
            gfx::draw_number(&mut c, "-53°", 26, 3, 2, ink);
            for y in 0..ch {
                for x in 0..cw {
                    out[(row * ch + y) * w + col * cw + x] = c.get(x, y).unwrap();
                }
            }
        }
    }
    // the small card icons along the bottom
    for (col, kind) in kinds.into_iter().enumerate() {
        let mut c = Canvas::new(11, 8, (28, 32, 44));
        gfx::draw_icon(&mut c, kind, false, 0.0, 0.0, 8.0);
        for y in 0..8 {
            for x in 0..11 {
                out[(ch * phases.len() + y) * w + col * cw + x] = c.get(x, y).unwrap();
            }
        }
    }
    let mut bytes = format!("P6 {w} {h} 255\n").into_bytes();
    for (r, g, b) in out {
        bytes.extend([r, g, b]);
    }
    std::fs::write(&path, bytes).expect("write image");
}
