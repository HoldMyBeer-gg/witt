//! Fetches the radar for a place and writes the picture to a PPM, to
//! look at without a terminal: `radar OUT.ppm RADIUS_KM place...`
use std::io::Write;
use witt::gfx::{self, Canvas};
use witt::{geo, radar};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .expect("usage: radar OUT.ppm RADIUS_KM place...");
    let radius: f32 = args.next().and_then(|r| r.parse().ok()).unwrap_or(120.0);
    let place = args.collect::<Vec<_>>().join(" ");
    let spot = geo::find(&place).expect("place lookup failed");
    let t0 = std::time::Instant::now();
    let polar = radar::fetch(spot.lat, spot.lon).expect("radar fetch failed");
    let centre = radar::offset_km((polar.lat, polar.lon), (spot.lat, spot.lon));
    println!(
        "{}: radar {} in {:.1?}, strongest {:?} dBZ, place is {:.0} km east and {:.0} km north of it",
        spot.label,
        polar.station,
        t0.elapsed(),
        polar.strongest(),
        centre.0,
        centre.1
    );
    let mut c = Canvas::scaled(90, 60, (10, 10), (10, 13, 20));
    gfx::draw_outlines(&mut c, witt::map::outlines(), (spot.lat, spot.lon), radius);
    gfx::draw_rings(&mut c, radius, 50.0);
    gfx::draw_radar(&mut c, &polar.despeckled(), centre, radius);
    gfx::draw_marker(&mut c);
    let (w, h, px) = c.to_rgba();
    let mut f = std::fs::File::create(out).unwrap();
    writeln!(f, "P6 {w} {h} 255").unwrap();
    for p in px.chunks(4) {
        f.write_all(&p[..3]).unwrap();
    }
}
