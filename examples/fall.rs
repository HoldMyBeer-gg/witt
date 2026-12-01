//! Writes a few frames of falling rain and snow to a PPM, to look at.
use std::io::Write;
use weather_tui::gfx::{self, Canvas, Fall, Phase};
use weather_tui::weather::Kind;

fn main() {
    let out = std::env::args().nth(1).expect("usage: fall OUT.ppm");
    let (w, h) = (200usize, 16usize);
    let mut rows: Vec<Canvas> = Vec::new();
    for (kind, snow, slant, heavy) in [
        (Kind::Rain, false, 0.95, 1.6),
        (Kind::Rain, false, 0.2, 0.5),
        (Kind::Snow, true, 0.4, 1.0),
    ] {
        for t in [0.0, 0.08, 0.16] {
            let (top, bottom) = gfx::sky(kind, Phase::Day);
            let mut c = Canvas::gradient(w, h, top, bottom);
            gfx::draw_fall(&mut c, &Fall { snow, slant, heavy }, t);
            gfx::draw_icon(&mut c, kind, false, 2.0, 1.0, 14.0);
            rows.push(c);
        }
    }
    let mut f = std::fs::File::create(out).unwrap();
    writeln!(f, "P6 {} {} 255", w, (h + 2) * rows.len()).unwrap();
    for c in &rows {
        for y in 0..h + 2 {
            for x in 0..w {
                let (r, g, b) = c.get(x, y).unwrap_or((0, 0, 0));
                f.write_all(&[r, g, b]).unwrap();
            }
        }
    }
}
