//! Pure drawing helpers: sky colours, a pixel canvas, icons, big digits,
//! the temperature curve and the screen plan. Nothing here touches the
//! terminal except `Canvas::paint`.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use textual_rs::canvas::half_block_cell;

use crate::weather::Kind;

pub type Rgb = (u8, u8, u8);

/// Part of the day, for tinting the sky.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Night,
    Dawn,
    Day,
    Dusk,
}

/// A grid of square pixels, two per terminal cell vertically.
///
/// Drawing is done in those logical pixels whatever the scale. A scaled
/// canvas holds several real dots for each one, so the same shapes come
/// out sharper on a terminal that can show true pixels.
#[derive(Clone)]
pub struct Canvas {
    /// Size in logical pixels.
    w: usize,
    h: usize,
    /// Real dots across for each logical pixel.
    sx: usize,
    /// Real dots down for each pair of logical pixels, which is one
    /// terminal cell. It may be odd, and then the two pixels of a pair
    /// differ in height by one dot.
    cell_h: usize,
    /// The real dots, `w * sx` to a row.
    px: Vec<Rgb>,
}

pub use crate::weather::clock_minutes;

/// Minutes either side of sunrise or sunset that count as dawn or dusk.
const TWILIGHT: u32 = 45;

/// Which part of the day `now` falls in. All three are minutes after midnight.
pub fn phase(now: u32, sunrise: u32, sunset: u32) -> Phase {
    if now.abs_diff(sunrise) <= TWILIGHT {
        Phase::Dawn
    } else if now.abs_diff(sunset) <= TWILIGHT {
        Phase::Dusk
    } else if now > sunrise && now < sunset {
        Phase::Day
    } else {
        Phase::Night
    }
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

fn day_sky(kind: Kind) -> (Rgb, Rgb) {
    match kind {
        Kind::Sun | Kind::PartCloud => ((38, 110, 200), (125, 185, 238)),
        Kind::Cloud => ((96, 108, 124), (150, 160, 172)),
        Kind::Fog => ((140, 146, 152), (186, 190, 194)),
        Kind::Rain => ((70, 84, 104), (120, 134, 150)),
        Kind::Snow => ((150, 165, 186), (212, 222, 232)),
        Kind::Thunder => ((52, 54, 74), (96, 98, 116)),
    }
}

fn night_sky(kind: Kind) -> (Rgb, Rgb) {
    match kind {
        Kind::Sun | Kind::PartCloud => ((6, 8, 30), (26, 32, 78)),
        Kind::Cloud => ((16, 18, 26), (44, 48, 60)),
        Kind::Fog => ((30, 32, 38), (62, 66, 72)),
        Kind::Rain => ((12, 16, 28), (36, 44, 60)),
        Kind::Snow => ((34, 40, 54), (78, 86, 100)),
        Kind::Thunder => ((10, 10, 20), (34, 34, 50)),
    }
}

/// Top and bottom colours of the sky behind the current conditions.
pub fn sky(kind: Kind, phase: Phase) -> (Rgb, Rgb) {
    match phase {
        Phase::Day => day_sky(kind),
        Phase::Night => night_sky(kind),
        Phase::Dawn | Phase::Dusk => {
            if matches!(kind, Kind::Sun | Kind::PartCloud) {
                ((52, 58, 120), (244, 150, 88))
            } else {
                let (dt, db) = day_sky(kind);
                let (nt, nb) = night_sky(kind);
                (
                    mix(dt, nt, 0.5),
                    mix(mix(db, nb, 0.5), (220, 140, 100), 0.3),
                )
            }
        }
    }
}

/// A colour for a Fahrenheit temperature, blue when cold through red when hot.
pub fn temp_colour(f: i32) -> Rgb {
    const STOPS: [(i32, Rgb); 7] = [
        (10, (120, 150, 255)),
        (32, (90, 190, 255)),
        (50, (90, 220, 190)),
        (65, (150, 225, 110)),
        (78, (250, 215, 80)),
        (90, (255, 150, 60)),
        (105, (250, 80, 70)),
    ];
    if f <= STOPS[0].0 {
        return STOPS[0].1;
    }
    for pair in STOPS.windows(2) {
        let ((lo, a), (hi, b)) = (pair[0], pair[1]);
        if f <= hi {
            return mix(a, b, (f - lo) as f32 / (hi - lo) as f32);
        }
    }
    STOPS[STOPS.len() - 1].1
}

fn luma(c: Rgb) -> u32 {
    (c.0 as u32 * 3 + c.1 as u32 * 6 + c.2 as u32) / 10
}

/// A text colour that reads on `bg`.
pub fn ink_for(bg: Rgb) -> Rgb {
    if luma(bg) > 150 {
        (20, 24, 32)
    } else {
        (245, 247, 250)
    }
}

/// The dot row of the temperature line for each dot column.
///
/// `width` and `height` are in dots. Row 0 is the top. The points sit at
/// the centre of equal slots and are joined with an eased blend.
pub fn curve(temps: &[i32], width: usize, height: usize) -> Vec<usize> {
    if temps.is_empty() || width == 0 || height == 0 {
        return Vec::new();
    }
    let n = temps.len();
    let lo = *temps.iter().min().unwrap() as f32;
    let hi = *temps.iter().max().unwrap() as f32;
    (0..width)
        .map(|x| {
            if hi == lo {
                return height / 2;
            }
            let p = ((x as f32 + 0.5) * n as f32 / width as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            let i = (p.floor() as usize).min(n - 1);
            let j = (i + 1).min(n - 1);
            let t = p - i as f32;
            let eased = (1.0 - (std::f32::consts::PI * t).cos()) / 2.0;
            let v = temps[i] as f32 + (temps[j] - temps[i]) as f32 * eased;
            let y = ((hi - v) / (hi - lo) * (height - 1) as f32).round() as usize;
            y.min(height - 1)
        })
        .collect()
}

/// How many eighths of a cell a rain bar of `rows` cells fills for `pct`.
/// Any chance above zero shows at least a sliver.
pub fn rain_eighths(pct: u32, rows: u16) -> u16 {
    let total = rows as u32 * 8;
    let pct = pct.min(100);
    if pct == 0 {
        return 0;
    }
    ((pct * total + 50) / 100).max(1) as u16
}

/// The big pixel temperature needs at least this many columns.
pub const BIG_TEMP_COLS: u16 = 70;

/// Columns for each of the eight three-hour slots.
pub fn slot_w(width: u16) -> u16 {
    (width.saturating_sub(4) / 8).clamp(5, 28)
}

/// Split `text` over two lines of at most `room` characters, breaking
/// between words where it can. What still does not fit is cut.
pub fn wrap2(text: &str, room: usize) -> (String, String) {
    let cut = |s: &str| s.chars().take(room).collect::<String>();
    if text.chars().count() <= room {
        return (text.to_string(), String::new());
    }
    let mut first = String::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        let gap = usize::from(!first.is_empty());
        if first.chars().count() + gap + word.chars().count() > room {
            break;
        }
        if gap == 1 {
            first.push(' ');
        }
        first.push_str(word);
        words.next();
    }
    if first.is_empty() {
        // the first word alone is too long: cut it across both lines
        let all: Vec<char> = text.chars().collect();
        let rest: String = all[room.min(all.len())..].iter().collect();
        return (cut(text), cut(&rest));
    }
    let rest = words.collect::<Vec<_>>().join(" ");
    (first, cut(&rest))
}

/// Three by five pixel glyphs, one row per entry, high bit on the left.
fn glyph(ch: char) -> [u8; 5] {
    match ch {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b001, 0b001],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '°' => [0b111, 0b101, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

/// Width in pixels of `text` drawn with `draw_number`.
pub fn number_width(text: &str, scale: usize) -> usize {
    let n = text.chars().count();
    if n == 0 {
        return 0;
    }
    (n * 3 + (n - 1)) * scale
}

/// The shadow a number drawn by [`draw_number`] at the same place would
/// cast: its shape in black, `offset` logical pixels down and to the
/// right, `alpha` strong. Draw it first, then the number over it.
pub fn draw_number_shadow(
    c: &mut Canvas,
    text: &str,
    x: usize,
    y: usize,
    scale: usize,
    offset: f32,
    alpha: f32,
) {
    let glyphs: Vec<[u8; 5]> = text.chars().map(glyph).collect();
    let (left, top, size) = (x as f32 + offset, y as f32 + offset, scale as f32);
    let width = number_width(text, scale) as f32;
    let bounds = (left, top, left + width, top + 5.0 * size);
    // one shape for the whole number, so strokes that touch do not
    // darken twice where their shadows meet
    fill(c, bounds, (0, 0, 0), alpha, |px, py| {
        let (gx, gy) = ((px - left) / size, (py - top) / size);
        if gx < 0.0 || gy < 0.0 {
            return false;
        }
        let (cell, row) = (gx as usize, gy as usize);
        let (index, col) = (cell / 4, cell % 4);
        col < 3 && row < 5 && index < glyphs.len() && glyphs[index][row] & (0b100 >> col) != 0
    });
}

/// Draw digits, a minus sign and a degree sign as blocky pixels.
pub fn draw_number(c: &mut Canvas, text: &str, x: usize, y: usize, scale: usize, ink: Rgb) {
    for (i, ch) in text.chars().enumerate() {
        let gx = x + i * 4 * scale;
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..3 {
                if bits & (0b100 >> col) == 0 {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = gx + col * scale + sx;
                        let py = y + row * scale + sy;
                        c.blend(px as i32, py as i32, ink, 1.0);
                    }
                }
            }
        }
    }
}

/// Fill every pixel in the box that `inside` accepts, with soft edges
/// from four samples per pixel.
fn fill(
    c: &mut Canvas,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    colour: Rgb,
    alpha: f32,
    inside: impl Fn(f32, f32) -> bool,
) {
    if c.w == 0 || c.h == 0 {
        return;
    }
    let (sx, sy) = (c.sx as f32, c.dots_down());
    let lo_x = (x0 * sx).floor().max(0.0) as usize;
    let lo_y = (y0 * sy).floor().max(0.0) as usize;
    let hi_x = ((x1 * sx).ceil().max(0.0) as usize).min(c.w * c.sx - 1);
    let hi_y = ((y1 * sy).ceil().max(0.0) as usize).min(c.rows() - 1);
    let row = c.w * c.sx;
    for py in lo_y..=hi_y {
        for px in lo_x..=hi_x {
            let mut hits = 0;
            for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                if inside((px as f32 + ox) / sx, (py as f32 + oy) / sy) {
                    hits += 1;
                }
            }
            if hits > 0 {
                let i = py * row + px;
                c.px[i] = mix(c.px[i], colour, alpha * hits as f32 / 4.0);
            }
        }
    }
}

fn in_disc(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// A disc `r` logical pixels across its half width, and as many real
/// dots down as across, so it is round whatever the shape of a cell.
fn disc(c: &mut Canvas, cx: f32, cy: f32, r: f32, colour: Rgb, alpha: f32) {
    let tall = c.tallness();
    fill(
        c,
        (cx - r, cy - r / tall, cx + r, cy + r / tall),
        colour,
        alpha,
        |x, y| in_disc(x, cy + (y - cy) * tall, cx, cy, r),
    );
}

/// A line with round ends, `thick` pixels across.
fn stroke(c: &mut Canvas, a: (f32, f32), b: (f32, f32), thick: f32, colour: Rgb, alpha: f32) {
    let r = (thick / 2.0).max(0.35);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let bounds = (
        a.0.min(b.0) - r,
        a.1.min(b.1) - r,
        a.0.max(b.0) + r,
        a.1.max(b.1) + r,
    );
    fill(c, bounds, colour, alpha, |x, y| {
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0)
        };
        in_disc(x, y, a.0 + dx * t, a.1 + dy * t, r)
    });
}

/// Light that is strongest at (`cx`, `cy`) and fades smoothly to nothing
/// `r` away, with no edge.
fn glow(c: &mut Canvas, cx: f32, cy: f32, r: f32, colour: Rgb, alpha: f32) {
    if c.w == 0 || c.h == 0 || r <= 0.0 {
        return;
    }
    let (sx, sy) = (c.sx as f32, c.dots_down());
    let row = c.w * c.sx;
    let x0 = ((cx - r) * sx).floor().max(0.0) as usize;
    let y0 = ((cy - r) * sy).floor().max(0.0) as usize;
    let x1 = (((cx + r) * sx).ceil().max(0.0) as usize).min(row.saturating_sub(1));
    let y1 = (((cy + r) * sy).ceil().max(0.0) as usize).min(c.rows().saturating_sub(1));
    for py in y0..=y1 {
        for px in x0..=x1 {
            let (x, y) = ((px as f32 + 0.5) / sx, (py as f32 + 0.5) / sy);
            let near = 1.0 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / r;
            if near > 0.0 {
                let i = py * row + px;
                c.px[i] = mix(c.px[i], colour, alpha * near * near);
            }
        }
    }
}

/// Where ray `k` of the sun's eight starts and ends, in logical pixels
/// that are `tall` times as tall as wide: the rays stand in a circle of
/// real dots round the disc, which is round in real dots too.
fn sun_ray(cx: f32, cy: f32, r: f32, tall: f32, k: usize, spin: f32) -> ((f32, f32), (f32, f32)) {
    let a = k as f32 * std::f32::consts::FRAC_PI_4 + spin;
    let (s, co) = a.sin_cos();
    (
        (cx + co * r * 1.5, cy + s * r * 1.5 / tall),
        (cx + co * r * 2.0, cy + s * r * 2.0 / tall),
    )
}

/// The sun, its rays turned `t` seconds round and its glow breathing.
fn sun(c: &mut Canvas, cx: f32, cy: f32, r: f32, t: f32) {
    let gold = (255, 205, 64);
    glow(
        c,
        cx,
        cy,
        r * (2.8 + 0.2 * (t * 0.8).sin()),
        (255, 226, 130),
        0.22,
    );
    let (spin, tall) = (t * 0.12, c.tallness());
    for k in 0..8 {
        let (from, to) = sun_ray(cx, cy, r, tall, k, spin);
        stroke(c, from, to, r * 0.3, gold, 0.9);
    }
    disc(c, cx, cy, r, gold, 1.0);
    disc(
        c,
        cx - r * 0.25,
        cy - r * 0.25,
        r * 0.5,
        (255, 236, 150),
        0.6,
    );
}

/// The moon, with a faint halo that swells and fades over `t`.
fn moon(c: &mut Canvas, cx: f32, cy: f32, r: f32, t: f32) {
    glow(
        c,
        cx,
        cy,
        r * 2.0,
        (210, 220, 255),
        0.14 + 0.05 * (t * 0.5).sin(),
    );
    let tall = c.tallness();
    fill(
        c,
        (cx - r, cy - r / tall, cx + r, cy + r / tall),
        (236, 236, 214),
        1.0,
        |x, y| {
            let y = cy + (y - cy) * tall;
            in_disc(x, y, cx, cy, r) && !in_disc(x, y, cx + r * 0.55, cy - r * 0.3, r * 0.8)
        },
    );
}

/// A cloud `w` pixels wide centred near (`cx`, `cy`).
/// Whether (`x`, `y`) is inside a cloud `w` wide centred on (`cx`, `cy`).
fn in_cloud(x: f32, y: f32, cx: f32, cy: f32, w: f32) -> bool {
    in_disc(x, y, cx - 0.26 * w, cy + 0.02 * w, 0.17 * w)
        || in_disc(x, y, cx - 0.02 * w, cy - 0.10 * w, 0.24 * w)
        || in_disc(x, y, cx + 0.24 * w, cy, 0.19 * w)
        || in_disc(x, y, cx - 0.30 * w, cy + 0.08 * w, 0.11 * w)
        || in_disc(x, y, cx + 0.30 * w, cy + 0.08 * w, 0.11 * w)
        || (x >= cx - 0.30 * w && x <= cx + 0.30 * w && y >= cy && y <= cy + 0.19 * w)
}

fn cloud(c: &mut Canvas, cx: f32, cy: f32, w: f32, colour: Rgb) {
    let bounds = (cx - 0.5 * w, cy - 0.4 * w, cx + 0.5 * w, cy + 0.3 * w);
    let shade = mix(colour, (0, 0, 0), 0.25);
    fill(c, bounds, shade, 1.0, |x, y| {
        in_cloud(x, y - 0.04 * w, cx, cy, w)
    });
    fill(c, bounds, colour, 1.0, |x, y| in_cloud(x, y, cx, cy, w));
}

/// How far back a moving layer of the sky is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Far,
    Mid,
    Near,
}

/// How fast the sky drifts sideways, in logical pixels a second for the
/// nearest layer. `dir` is where the wind comes from, as for [`slant`].
/// Still air drifts a little too.
pub fn drift(mph: u32, dir: &str) -> f32 {
    let speed = 0.25 + mph.min(50) as f32 * 0.055;
    if dir.contains('E') {
        -speed
    } else {
        speed
    }
}

/// How far a layer has moved after `t` seconds. Far layers move less,
/// which is what makes the sky look deep.
pub fn layer_shift(depth: Depth, drift: f32, t: f32) -> f32 {
    let share = match depth {
        Depth::Far => 0.25,
        Depth::Mid => 0.6,
        Depth::Near => 1.0,
    };
    drift * share * t
}

/// When lightning lights the sky at `t` seconds, and how strongly, from
/// 0 to 1. Strikes come at uneven intervals, each a bright flash and a
/// weaker one just after. The same `t` always gives the same answer.
pub fn flash(t: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    // one chance of a strike in every three seconds
    let window = (t / 3.0).floor();
    let n = window as u32;
    if unit(n, 77) >= 0.45 {
        return 0.0;
    }
    let since = t - (window * 3.0 + unit(n, 78) * 2.4);
    if (0.0..0.06).contains(&since) {
        1.0
    } else if (0.14..0.22).contains(&since) {
        0.6
    } else {
        0.0
    }
}

/// Mist: haze that thickens toward the ground, with long soft bands
/// that drift at different depths and slowly thicken and thin.
fn draw_mist(c: &mut Canvas, night: bool, drift: f32, t: f32) {
    let (w, h) = (c.w as f32, c.h as f32);
    let tint = if night {
        (150, 160, 190)
    } else {
        (238, 240, 244)
    };
    // the haze itself, nothing at the top and most at the bottom
    let rows = c.rows();
    let down = c.dots_down();
    for row in 0..rows {
        let y0 = row as f32 / down;
        let depth = ((y0 / h - 0.25) / 0.75).max(0.0);
        if depth > 0.0 {
            let (y1, alpha) = (y0 + 1.0 / down, 0.20 * depth);
            fill(c, (0.0, y0, w, y1), tint, alpha, |_, y| y >= y0 && y < y1);
        }
    }
    let depths = [
        Depth::Far,
        Depth::Mid,
        Depth::Near,
        Depth::Far,
        Depth::Mid,
        Depth::Near,
    ];
    for (i, depth) in depths.into_iter().enumerate() {
        let i = i as u32;
        let len = w * (0.30 + 0.35 * unit(i, 60));
        let thick = h * (0.10 + 0.10 * unit(i, 61));
        let track = w + len;
        let start = (i as f32 + unit(i, 62) * 0.6) / depths.len() as f32 * track;
        let cx = (start + layer_shift(depth, drift, t)).rem_euclid(track) - len / 2.0;
        let cy = h * (0.35 + 0.55 * unit(i, 63));
        // each band breathes on its own slow beat
        let period = 9.0 + 8.0 * unit(i, 64);
        let beat = t / period * std::f32::consts::TAU + unit(i, 65) * std::f32::consts::TAU;
        let alpha = 0.15 * (0.55 + 0.45 * beat.sin());
        let half = (len - thick) / 2.0;
        stroke(c, (cx - half, cy), (cx + half, cy), thick, tint, alpha);
    }
}

/// Pale cloud drifting across the sky behind everything else: a far
/// layer and, under heavier skies, a nearer one that moves faster. A
/// clear sky gets none. `t` is the animation time in seconds.
pub fn draw_backdrop(c: &mut Canvas, kind: Kind, night: bool, drift: f32, t: f32) {
    if c.w == 0 || c.h == 0 {
        return;
    }
    if kind == Kind::Fog {
        draw_mist(c, night, drift, t);
        return;
    }
    let layers: &[(Depth, u32)] = match kind {
        Kind::Sun | Kind::Fog => &[],
        Kind::PartCloud => &[(Depth::Far, 3)],
        Kind::Cloud | Kind::Rain | Kind::Snow | Kind::Thunder => {
            &[(Depth::Far, 5), (Depth::Mid, 4)]
        }
    };
    let (w, h) = (c.w as f32, c.h as f32);
    let tint = if night {
        (150, 160, 190)
    } else {
        (255, 255, 255)
    };
    for (n, &(depth, count)) in layers.iter().enumerate() {
        let (size, alpha, top, band) = match depth {
            Depth::Far => (0.75 * h, 0.09, 0.22, 0.30),
            _ => (1.15 * h, 0.13, 0.40, 0.35),
        };
        let shift = layer_shift(depth, drift, t);
        for i in 0..count {
            let stream = 40 + n as u32 * 10;
            let cloud_w = size * (0.8 + 0.5 * unit(i, stream));
            // spread along a track a cloud wider than the canvas, so each
            // one slides fully off one side before coming on at the other
            let track = w + cloud_w;
            let start = (i as f32 + unit(i, stream + 1) * 0.6) / count as f32 * track;
            let cx = (start + shift).rem_euclid(track) - cloud_w / 2.0;
            let cy = h * (top + band * unit(i, stream + 2));
            let bounds = (
                cx - 0.5 * cloud_w,
                cy - 0.4 * cloud_w,
                cx + 0.5 * cloud_w,
                cy + 0.3 * cloud_w,
            );
            fill(c, bounds, tint, alpha, |x, y| {
                in_cloud(x, y, cx, cy, cloud_w)
            });
        }
    }
}

fn dim(colour: Rgb, night: bool) -> Rgb {
    if night {
        mix(colour, (0, 0, 0), 0.3)
    } else {
        colour
    }
}

/// Draw the icon for `kind` in a box 1.4 `size` wide and `size` tall
/// whose top-left corner is at (`ox`, `oy`).
pub fn draw_icon(c: &mut Canvas, kind: Kind, night: bool, ox: f32, oy: f32, size: f32) {
    draw_icon_live(c, kind, night, ox, oy, size, 0.0);
}

/// The icon as it is `t` seconds in: the sun turns and glows, the moon's
/// halo breathes, lightning lights its bolt, and on a canvas fine enough
/// to show it the clouds bob a little.
pub fn draw_icon_live(
    c: &mut Canvas,
    kind: Kind,
    night: bool,
    ox: f32,
    oy: f32,
    size: f32,
    t: f32,
) {
    let s = size;
    // a bob of a fraction of a pixel only reads on a scaled canvas
    let bob = if c.is_fine() {
        0.18 * (t * 0.9).sin()
    } else {
        0.0
    };
    let oy = if matches!(kind, Kind::Sun) {
        oy
    } else {
        oy + bob
    };
    let at = |ux: f32, uy: f32| (ox + ux * s, oy + uy * s);
    let light = |c: &mut Canvas, ux: f32, uy: f32, r: f32| {
        let (x, y) = at(ux, uy);
        if night {
            moon(c, x, y, r * s * 1.3, t);
        } else {
            sun(c, x, y, r * s, t);
        }
    };
    match kind {
        Kind::Sun => light(c, 0.7, 0.5, 0.22),
        Kind::PartCloud => {
            light(c, 0.46, 0.36, 0.16);
            let (x, y) = at(0.8, 0.6);
            cloud(c, x, y, 0.85 * s, dim((245, 246, 250), night));
        }
        Kind::Cloud => {
            let (x, y) = at(0.5, 0.4);
            cloud(c, x, y, 0.7 * s, dim((176, 182, 192), night));
            let (x, y) = at(0.8, 0.6);
            cloud(c, x, y, 0.9 * s, dim((232, 235, 240), night));
        }
        Kind::Fog => {
            let mist = dim((222, 226, 230), night);
            for (i, uy) in [0.24, 0.42, 0.6, 0.78].into_iter().enumerate() {
                let shift = if i % 2 == 0 { 0.0 } else { 0.15 };
                stroke(
                    c,
                    at(0.15 + shift, uy),
                    at(1.1 + shift, uy),
                    0.09 * s,
                    mist,
                    0.8,
                );
            }
        }
        Kind::Rain => {
            let (x, y) = at(0.7, 0.36);
            cloud(c, x, y, s, dim((150, 158, 170), night));
            for i in 0..4 {
                let ux = 0.44 + i as f32 * 0.19;
                stroke(
                    c,
                    at(ux, 0.66),
                    at(ux - 0.07, 0.92),
                    0.06 * s,
                    (110, 175, 255),
                    1.0,
                );
            }
        }
        Kind::Snow => {
            let (x, y) = at(0.7, 0.36);
            cloud(c, x, y, s, dim((180, 188, 202), night));
            for (ux, uy) in [(0.4, 0.7), (0.6, 0.88), (0.8, 0.72), (1.0, 0.88)] {
                let (x, y) = at(ux, uy);
                disc(c, x, y, (0.055 * s).max(0.6), (255, 255, 255), 1.0);
            }
        }
        Kind::Thunder => {
            let (x, y) = at(0.7, 0.34);
            cloud(c, x, y, s, dim((96, 100, 116), night));
            let lit = flash(t);
            if lit > 0.0 {
                let (gx, gy) = at(0.68, 0.76);
                disc(c, gx, gy, 0.32 * s, (255, 244, 190), 0.35 * lit);
            }
            let bolt = (255, 222, 70);
            let thick = 0.07 * s;
            stroke(c, at(0.76, 0.56), at(0.6, 0.76), thick, bolt, 1.0);
            stroke(c, at(0.6, 0.76), at(0.76, 0.76), thick, bolt, 1.0);
            stroke(c, at(0.76, 0.76), at(0.6, 0.98), thick, bolt, 1.0);
        }
    }
}

/// An arrow centred on (`cx`, `cy`), `r` long each way, pointing
/// `toward` degrees clockwise from straight up.
pub fn draw_arrow(c: &mut Canvas, cx: f32, cy: f32, r: f32, toward: f32, colour: Rgb) {
    let a = toward.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let (px, py) = (-dy, dx);
    let at = |along: f32, across: f32| {
        (
            cx + r * (along * dx + across * px),
            cy + r * (along * dy + across * py),
        )
    };
    stroke(c, at(-1.0, 0.0), at(0.3, 0.0), r * 0.24, colour, 1.0);
    let (tip, left, right) = (at(1.0, 0.0), at(0.1, -0.62), at(0.1, 0.62));
    let side = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| {
        (p.0 - b.0) * (a.1 - b.1) - (a.0 - b.0) * (p.1 - b.1)
    };
    let xs = [tip.0, left.0, right.0];
    let ys = [tip.1, left.1, right.1];
    let bounds = (
        xs.iter().cloned().fold(f32::MAX, f32::min),
        ys.iter().cloned().fold(f32::MAX, f32::min),
        xs.iter().cloned().fold(f32::MIN, f32::max),
        ys.iter().cloned().fold(f32::MIN, f32::max),
    );
    fill(c, bounds, colour, 1.0, |x, y| {
        let p = (x, y);
        let (d1, d2, d3) = (
            side(p, tip, left),
            side(p, left, right),
            side(p, right, tip),
        );
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    });
}

/// How far through the daylight `now` is, 0 at sunrise and 1 at sunset.
/// None at night. All three are minutes after midnight.
pub fn day_fraction(now: u32, sunrise: u32, sunset: u32) -> Option<f32> {
    if sunset <= sunrise || now < sunrise || now > sunset {
        return None;
    }
    Some((now - sunrise) as f32 / (sunset - sunrise) as f32)
}

/// The sun's path as a dotted arc over a horizon line, filling the
/// canvas, with the sun on it `frac` of the way across. None leaves the
/// arc empty, for night.
pub fn draw_sun_arc(c: &mut Canvas, frac: Option<f32>) {
    if c.w < 6 || c.h < 6 {
        return;
    }
    let (w, h) = (c.w as f32, c.h as f32);
    let base = h - 2.5;
    let (cx, rx, ry) = (w / 2.0, w / 2.0 - 2.5, base - 2.5);
    let on_arc = |f: f32| {
        let a = f * std::f32::consts::PI;
        (cx - rx * a.cos(), base - ry * a.sin())
    };
    let dim = (112, 124, 156);
    stroke(c, (0.5, base + 1.0), (w - 0.5, base + 1.0), 0.6, dim, 0.8);
    let dots = (rx * 1.6) as usize;
    for i in 0..=dots {
        let (x, y) = on_arc(i as f32 / dots as f32);
        disc(c, x, y, 0.45, dim, 0.9);
    }
    if let Some(f) = frac {
        let (x, y) = on_arc(f.clamp(0.0, 1.0));
        disc(c, x, y, 2.6, (255, 190, 60), 0.35);
        disc(c, x, y, 1.8, (255, 214, 90), 1.0);
    }
}

/// The colour for a radar echo of `dbz`, on the usual scale: blue and
/// green for light rain, yellow and orange for heavy, red for a
/// downpour, magenta for hail. Echoes under 8 dBZ are not drawn.
pub fn dbz_colour(dbz: f32) -> Option<Rgb> {
    const STOPS: [(f32, Rgb); 8] = [
        (8.0, (70, 110, 170)),
        (18.0, (60, 150, 190)),
        (25.0, (40, 190, 70)),
        (33.0, (20, 140, 40)),
        (40.0, (245, 225, 50)),
        (48.0, (245, 150, 35)),
        (56.0, (225, 45, 40)),
        (68.0, (215, 60, 200)),
    ];
    if dbz < STOPS[0].0 {
        return None;
    }
    for pair in STOPS.windows(2) {
        let ((lo, a), (hi, b)) = (pair[0], pair[1]);
        if dbz <= hi {
            return Some(mix(a, b, (dbz - lo) / (hi - lo)));
        }
    }
    Some(STOPS[STOPS.len() - 1].1)
}

/// How many km one logical pixel covers, across and down, for a view
/// reaching `radius_km` to its nearer edge. The two differ on a true
/// pixel canvas, where a logical pixel is half a character cell and a
/// cell is rarely exactly twice as tall as it is wide.
fn km_per_pixel(c: &Canvas, radius_km: f32) -> (f32, f32) {
    let (sx, sy) = (c.sx as f32, c.dots_down());
    let (dots_w, dots_h) = (c.w as f32 * sx, c.h as f32 * sy);
    let per_dot = 2.0 * radius_km / dots_w.min(dots_h).max(1.0);
    (per_dot * sx, per_dot * sy)
}

/// Paint a radar sweep. `centre` is how far east and north of the radar
/// the middle of the canvas is, in km, and `radius_km` is how far the
/// view reaches from there to the nearer edge. North is up and a km is
/// the same length both ways.
pub fn draw_radar(c: &mut Canvas, polar: &crate::radar::Polar, centre: (f32, f32), radius_km: f32) {
    if c.w == 0 || c.h == 0 || radius_km <= 0.0 {
        return;
    }
    let (kx, ky) = km_per_pixel(c, radius_km);
    let (sx, sy) = (c.sx as f32, c.dots_down());
    let (mid_x, mid_y) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    let row = c.w * c.sx;
    for py in 0..c.rows() {
        let north = centre.1 - ((py as f32 + 0.5) / sy - mid_y) * ky;
        for px in 0..row {
            let east = centre.0 + ((px as f32 + 0.5) / sx - mid_x) * kx;
            let range = (east * east + north * north).sqrt();
            let bearing = east.atan2(north).to_degrees();
            if let Some(colour) = polar.at(bearing, range).and_then(dbz_colour) {
                let i = py * row + px;
                c.px[i] = mix(c.px[i], colour, 0.9);
            }
        }
    }
}

/// Draw map outlines under a view centred on `origin` (latitude,
/// longitude) and reaching `radius_km` to its nearer edge. North is up.
pub fn draw_outlines(
    c: &mut Canvas,
    rings: &[crate::map::Ring],
    origin: (f64, f64),
    radius_km: f32,
) {
    if c.w == 0 || c.h == 0 || radius_km <= 0.0 {
        return;
    }
    let (kx, ky) = km_per_pixel(c, radius_km);
    let (mid_x, mid_y) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    // how far the view reaches in degrees, with a little to spare
    let reach_km = (c.w as f32 * kx).max(c.h as f32 * ky) / 2.0 * 1.1;
    let north_south = reach_km / 110.57;
    let east_west = reach_km / (111.32 * (origin.0 as f32).to_radians().cos().abs().max(0.1));
    let (lat, lon) = (origin.0 as f32, origin.1 as f32);
    let place = |point: (f32, f32)| {
        let (east, north) = crate::radar::offset_km(origin, (point.0 as f64, point.1 as f64));
        (mid_x + east / kx, mid_y - north / ky)
    };
    let (w, h) = (c.w as f32, c.h as f32);
    for ring in rings {
        let (south, west, north, east) = ring.bounds;
        if north < lat - north_south
            || south > lat + north_south
            || east < lon - east_west
            || west > lon + east_west
        {
            continue;
        }
        for pair in ring.points.windows(2) {
            let (a, b) = (place(pair[0]), place(pair[1]));
            let outside = (a.0 < -2.0 && b.0 < -2.0)
                || (a.1 < -2.0 && b.1 < -2.0)
                || (a.0 > w + 2.0 && b.0 > w + 2.0)
                || (a.1 > h + 2.0 && b.1 > h + 2.0);
            if !outside {
                stroke(c, a, b, 0.5, (120, 136, 170), 0.75);
            }
        }
    }
}

/// A small mark at the middle of the canvas for the place being looked
/// at: a white dot in a dark ring, so it shows over any echo.
pub fn draw_marker(c: &mut Canvas) {
    let (x, y) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    disc(c, x, y, 1.5, (10, 12, 20), 0.85);
    disc(c, x, y, 0.9, (255, 255, 255), 1.0);
}

/// Faint rings round the middle of the canvas every `every_km`, out to
/// the corners, so distance can be read off a radar picture.
pub fn draw_rings(c: &mut Canvas, radius_km: f32, every_km: f32) {
    if c.w == 0 || c.h == 0 || radius_km <= 0.0 || every_km <= 0.0 {
        return;
    }
    let (kx, ky) = km_per_pixel(c, radius_km);
    let (sx, sy) = (c.sx as f32, c.dots_down());
    let (mid_x, mid_y) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    let row = c.w * c.sx;
    // about a third of a logical pixel thick, and never thinner than one
    // real dot, or a coarse canvas would miss it between dots
    let half = (0.17 * kx.min(ky)).max(0.55 * kx / sx);
    for py in 0..c.rows() {
        let dy = ((py as f32 + 0.5) / sy - mid_y) * ky;
        for px in 0..row {
            let dx = ((px as f32 + 0.5) / sx - mid_x) * kx;
            let range = (dx * dx + dy * dy).sqrt();
            let nearest = (range / every_km).round() * every_km;
            if nearest > 0.0 && (range - nearest).abs() <= half {
                let i = py * row + px;
                c.px[i] = mix(c.px[i], (150, 165, 200), 0.28);
            }
        }
    }
}

/// Rain or snow coming down across the sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    pub snow: bool,
    /// Pixels sideways per pixel fallen. Positive leans to the right.
    pub slant: f32,
    /// About 0.5 for a drizzle, 1.0 for steady, 1.6 for a downpour.
    pub heavy: f32,
}

/// How far the wind pushes falling drops sideways. `dir` is the compass
/// point the wind comes from, so a west wind leans drops to the right.
pub fn slant(mph: u32, dir: &str) -> f32 {
    let lean = (mph as f32 / 20.0).min(1.5);
    if dir.contains('E') {
        -lean
    } else {
        // north and south winds have no side to take, so they share one
        lean
    }
}

/// What falls from the sky for this weather, if anything.
pub fn fall_for(kind: Kind, code: u32, wind_mph: u32, wind_dir: &str) -> Option<Fall> {
    let snow = match kind {
        Kind::Rain | Kind::Thunder => false,
        Kind::Snow => true,
        _ => return None,
    };
    Some(Fall {
        snow,
        slant: slant(wind_mph, wind_dir),
        heavy: crate::weather::heaviness(code),
    })
}

fn scramble(n: u32) -> u32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x
}

/// A steady number from 0 to 1 for drop `i`, a different one per `stream`, so each use draws its own sequence.
fn unit(i: u32, stream: u32) -> f32 {
    (scramble(i ^ stream.wrapping_mul(0x51ED_270B)) % 10_000) as f32 / 10_000.0
}

/// Draw the drops or flakes as they are `t` seconds in, at two depths.
/// The same `t` always gives the same picture.
pub fn draw_fall(c: &mut Canvas, fall: &Fall, t: f32) {
    draw_fall_layer(c, fall, t, Depth::Far);
    draw_fall_layer(c, fall, t, Depth::Near);
}

/// One depth of rain or snow. Far drops are smaller, fainter and slower.
pub fn draw_fall_layer(c: &mut Canvas, fall: &Fall, t: f32, depth: Depth) {
    if c.w == 0 || c.h == 0 {
        return;
    }
    let far = depth == Depth::Far;
    // (share of the drops, size, speed, strength, where its numbers start)
    let (share, size, pace_of, strength, first) = if far {
        (0.45, 0.6, 0.55, 0.55, 50_000)
    } else {
        (0.55, 1.1, 1.0, 1.0, 0)
    };
    let (w, h) = (c.w as f32, c.h as f32);
    let per = if fall.snow { 26.0 } else { 34.0 };
    let count = (w * h / per * fall.heavy * share).ceil() as u32;
    for i in first..first + count {
        let (start, phase, pace) = (unit(i, 1) * w, unit(i, 2), unit(i, 3));
        if fall.snow {
            let speed = (3.5 + pace * 3.0) * pace_of;
            let y = (phase * h + speed * t).rem_euclid(h);
            let sway = (t * 1.1 + phase * 6.3).sin() * 1.3 * size;
            let x = (start + fall.slant * 2.5 * y + sway).rem_euclid(w);
            dot(c, x, y, (255, 255, 255), (0.55 + pace * 0.35) * strength);
        } else {
            let len = (2.0 + fall.heavy) * size;
            let speed = (20.0 + pace * 12.0) * (0.8 + 0.25 * fall.heavy) * pace_of;
            let span = h + len;
            let y = (phase * span + speed * t).rem_euclid(span);
            let x = (start + fall.slant * y).rem_euclid(w);
            stroke(
                c,
                (x, y),
                (x - fall.slant * len, y - len),
                0.7 * size,
                (176, 210, 255),
                (0.3 + pace * 0.25) * strength,
            );
        }
    }
}

/// Scatter a fixed pattern of stars over the whole canvas, slid
/// `offset` logical pixels to the right and wrapping round, twinkling
/// as they are `t` seconds in.
pub fn draw_stars(c: &mut Canvas, offset: f32, t: f32) {
    let whole = offset.floor();
    let part = offset - whole;
    let (w, scaled) = (c.w as i64, c.is_fine());
    for y in 0..c.h {
        for x in 0..c.w {
            // which star, if any, has slid to this column
            let from = (x as i64 - whole as i64).rem_euclid(w) as u32;
            let mut hash = from.wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663);
            // stir it, or the stars fall in rows and come out too few
            hash ^= hash >> 15;
            hash = hash.wrapping_mul(0x2c1b_3c6d);
            hash ^= hash >> 12;
            if hash.is_multiple_of(28) {
                // each star twinkles on its own beat and never goes out
                let beat = t * (1.5 + (hash % 5) as f32 * 0.4) + (hash % 13) as f32;
                let alpha = (0.35 + (hash % 7) as f32 * 0.08) * (0.8 + 0.2 * beat.sin());
                if scaled {
                    // true pixels can show the part of a pixel it has moved
                    let (sx, sy) = (x as f32 + 0.5 + part, y as f32 + 0.5);
                    // two in three are small, so a full sky has depth
                    let r = if (hash / 28).is_multiple_of(3) {
                        0.42
                    } else {
                        0.27
                    };
                    disc(c, sx, sy, r, (255, 255, 255), alpha);
                } else {
                    c.blend(x as i32, y as i32, (255, 255, 255), alpha);
                }
            }
        }
    }
}

/// One speck, a star or a snowflake: a whole pixel on a plain canvas,
/// a small round dot on a scaled one.
fn dot(c: &mut Canvas, x: f32, y: f32, colour: Rgb, alpha: f32) {
    if !c.is_fine() {
        c.blend(x as i32, y as i32, colour, alpha);
    } else {
        disc(c, x.floor() + 0.5, y.floor() + 0.5, 0.42, colour, alpha);
    }
}

impl Canvas {
    pub fn new(w: usize, h: usize, fill: Rgb) -> Self {
        Self::scaled(w, h, (1, 1), fill)
    }

    /// A canvas `w` by `h` logical pixels with `scale` real dots across
    /// and down for each.
    pub fn scaled(w: usize, h: usize, scale: (usize, usize), fill: Rgb) -> Self {
        Self::for_cells(w, h, (scale.0, scale.1.max(1) * 2), fill)
    }

    /// A canvas `w` by `h` logical pixels for a terminal whose character
    /// cell is `cell` real dots wide and tall. A cell holds one logical
    /// pixel across and two down, so the picture is exactly `w` cells
    /// wide and `h / 2` cells tall, whatever the cell's height.
    pub fn for_cells(w: usize, h: usize, cell: (usize, usize), fill: Rgb) -> Self {
        let (sx, cell_h) = (cell.0.max(1), cell.1.max(2));
        let mut c = Self {
            w,
            h,
            sx,
            cell_h,
            px: Vec::new(),
        };
        c.px = vec![fill; w * sx * c.rows()];
        c
    }

    /// Rows of real dots in the canvas.
    fn rows(&self) -> usize {
        (self.h * self.cell_h).div_ceil(2)
    }

    /// The row of real dots where logical row `y` starts.
    fn row_start(&self, y: usize) -> usize {
        y * self.cell_h / 2
    }

    /// Real dots down for each logical pixel, which may end in a half.
    fn dots_down(&self) -> f32 {
        self.cell_h as f32 / 2.0
    }

    /// How many times taller than wide a logical pixel is in real dots.
    /// One when a cell is exactly twice as tall as it is wide.
    fn tallness(&self) -> f32 {
        self.dots_down() / self.sx as f32
    }

    /// True when there is more than one real dot to a logical pixel.
    fn is_fine(&self) -> bool {
        self.sx > 1 || self.cell_h > 2
    }

    /// Width in logical pixels.
    pub fn width(&self) -> usize {
        self.w
    }

    /// Height in logical pixels.
    pub fn height(&self) -> usize {
        self.h
    }

    /// A canvas filled with a top-to-bottom blend.
    pub fn gradient(w: usize, h: usize, top: Rgb, bottom: Rgb) -> Self {
        Self::gradient_scaled(w, h, (1, 1), top, bottom)
    }

    /// A scaled canvas filled with a top-to-bottom blend, one shade for
    /// each row of real dots.
    pub fn gradient_scaled(
        w: usize,
        h: usize,
        scale: (usize, usize),
        top: Rgb,
        bottom: Rgb,
    ) -> Self {
        Self::gradient_for_cells(w, h, (scale.0, scale.1.max(1) * 2), top, bottom)
    }

    /// As [`Canvas::for_cells`], filled with a top-to-bottom blend.
    pub fn gradient_for_cells(
        w: usize,
        h: usize,
        cell: (usize, usize),
        top: Rgb,
        bottom: Rgb,
    ) -> Self {
        let mut c = Self::for_cells(w, h, cell, top);
        let (row, rows) = (c.w * c.sx, c.rows());
        for y in 0..rows {
            let t = if rows > 1 {
                y as f32 / (rows - 1) as f32
            } else {
                0.0
            };
            let colour = mix(top, bottom, t);
            c.px[y * row..(y + 1) * row].fill(colour);
        }
        c
    }

    /// The colour at the middle of a logical pixel.
    pub fn get(&self, x: usize, y: usize) -> Option<Rgb> {
        if x < self.w && y < self.h {
            let px = x * self.sx + self.sx / 2;
            let py = (self.row_start(y) + self.row_start(y + 1)) / 2;
            Some(self.px[py.min(self.rows() - 1) * self.w * self.sx + px])
        } else {
            None
        }
    }

    /// Mix `colour` into one logical pixel. Pixels off the canvas are
    /// ignored.
    pub fn blend(&mut self, x: i32, y: i32, colour: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let row = self.w * self.sx;
        let rows = self.row_start(y as usize)..self.row_start(y as usize + 1).min(self.rows());
        for py in rows {
            for px in x as usize * self.sx..(x as usize + 1) * self.sx {
                let i = py * row + px;
                self.px[i] = mix(self.px[i], colour, alpha);
            }
        }
    }

    /// The average colour of the two pixels behind one terminal cell,
    /// for text drawn over the canvas.
    pub fn cell_colour(&self, col: usize, row: usize) -> Rgb {
        if self.w == 0 || self.h == 0 {
            return (0, 0, 0);
        }
        let x = col.min(self.w - 1);
        let at = |y: usize| self.get(x, y.min(self.h - 1)).unwrap_or((0, 0, 0));
        mix(at(row * 2), at(row * 2 + 1), 0.5)
    }

    /// Tint every dot toward `colour`, as a flash of lightning does.
    pub fn wash(&mut self, colour: Rgb, alpha: f32) {
        for px in &mut self.px {
            *px = mix(*px, colour, alpha);
        }
    }

    /// A number that changes when the picture does.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self.w, self.h, self.sx, self.cell_h).hash(&mut hasher);
        self.px.hash(&mut hasher);
        hasher.finish()
    }

    /// The real dots as RGBA bytes: width, height, then four bytes a dot.
    pub fn to_rgba(&self) -> (u32, u32, Vec<u8>) {
        let mut bytes = Vec::with_capacity(self.px.len() * 4);
        for &(r, g, b) in &self.px {
            bytes.extend_from_slice(&[r, g, b, 255]);
        }
        ((self.w * self.sx) as u32, self.rows() as u32, bytes)
    }

    /// Draw the canvas with half blocks, its top-left cell at (`x`, `y`)
    /// inside `area`. Cells outside `area` are skipped.
    pub fn paint(&self, buf: &mut Buffer, area: Rect, x: u16, y: u16) {
        let rows = self.h.div_ceil(2);
        for row in 0..rows {
            let ay = y as usize + row;
            if ay >= area.height as usize {
                break;
            }
            for col in 0..self.w {
                let ax = x as usize + col;
                if ax >= area.width as usize {
                    break;
                }
                let top = self.get(col, row * 2).unwrap_or((0, 0, 0));
                let bottom = self.get(col, row * 2 + 1).unwrap_or(top);
                half_block_cell(
                    buf,
                    area.x + ax as u16,
                    area.y + ay as u16,
                    Color::Rgb(top.0, top.1, top.2),
                    Color::Rgb(bottom.0, bottom.1, bottom.2),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn differing(a: &Canvas, b: &Canvas) -> usize {
        a.px.iter().zip(&b.px).filter(|(x, y)| x != y).count()
    }

    fn rain(heavy: f32, slant: f32) -> Fall {
        Fall {
            snow: false,
            slant,
            heavy,
        }
    }

    #[test]
    fn only_wet_weather_falls() {
        for kind in [Kind::Sun, Kind::PartCloud, Kind::Cloud, Kind::Fog] {
            assert!(fall_for(kind, 113, 10, "W").is_none(), "{kind:?}");
        }
        assert!(!fall_for(Kind::Rain, 308, 10, "W").unwrap().snow);
        assert!(!fall_for(Kind::Thunder, 389, 10, "W").unwrap().snow);
        assert!(fall_for(Kind::Snow, 338, 10, "W").unwrap().snow);
    }

    #[test]
    fn wind_leans_the_rain_the_way_it_blows() {
        assert_eq!(slant(0, "W"), 0.0);
        // a west wind blows toward the east, the right of the screen
        assert!(slant(20, "W") > 0.0);
        assert!(slant(20, "ENE") < 0.0);
        assert!(slant(30, "WSW") > slant(10, "WSW"));
        // no east or west in it: still lean, to the right
        assert!(slant(19, "S") > 0.0);
        assert!(slant(200, "W") <= 1.5);
    }

    #[test]
    fn falling_rain_moves_and_repeats_exactly() {
        let blank = Canvas::new(80, 16, (10, 20, 30));
        let draw = |t: f32| {
            let mut c = Canvas::new(80, 16, (10, 20, 30));
            draw_fall(&mut c, &rain(1.0, 0.5), t);
            c
        };
        assert!(differing(&blank, &draw(0.0)) > 0);
        assert_eq!(differing(&draw(1.25), &draw(1.25)), 0);
        assert!(differing(&draw(0.0), &draw(0.1)) > 0);
    }

    #[test]
    fn heavier_rain_covers_more_of_the_sky() {
        let blank = Canvas::new(80, 16, (10, 20, 30));
        let wet = |heavy: f32| {
            let mut c = Canvas::new(80, 16, (10, 20, 30));
            draw_fall(&mut c, &rain(heavy, 0.0), 0.4);
            differing(&blank, &c)
        };
        assert!(wet(1.6) > wet(0.5), "{} vs {}", wet(1.6), wet(0.5));
    }

    #[test]
    fn snow_falls_slower_than_rain() {
        let moved = |snow: bool| {
            let fall = Fall {
                snow,
                slant: 0.0,
                heavy: 1.0,
            };
            let mut a = Canvas::new(80, 16, (10, 20, 30));
            let mut b = Canvas::new(80, 16, (10, 20, 30));
            draw_fall(&mut a, &fall, 0.0);
            draw_fall(&mut b, &fall, 0.04);
            differing(&a, &b)
        };
        assert!(
            moved(true) < moved(false),
            "{} vs {}",
            moved(true),
            moved(false)
        );
    }

    #[test]
    fn falling_on_an_empty_canvas_does_not_panic() {
        let mut c = Canvas::new(0, 0, (0, 0, 0));
        draw_fall(&mut c, &rain(1.0, 1.5), 3.0);
    }

    #[test]
    fn long_words_wrap_onto_a_second_line() {
        assert_eq!(wrap2("Sunny", 11), ("Sunny".into(), String::new()));
        assert_eq!(
            wrap2("Moderate rain", 11),
            ("Moderate".into(), "rain".into())
        );
        assert_eq!(
            wrap2("Patchy light rain with thunder", 12),
            ("Patchy light".into(), "rain with th".into())
        );
        // one word too long for the line is cut, not dropped
        assert_eq!(
            wrap2("Thunderstorms", 6),
            ("Thunde".into(), "rstorm".into())
        );
        assert_eq!(wrap2("anything", 0), (String::new(), String::new()));
    }

    #[test]
    fn a_scaled_canvas_keeps_its_logical_size_and_holds_more_dots() {
        let c = Canvas::scaled(10, 6, (12, 11), (1, 2, 3));
        assert_eq!((c.width(), c.height()), (10, 6));
        let (w, h, bytes) = c.to_rgba();
        assert_eq!((w, h), (120, 66));
        assert_eq!(bytes.len(), 120 * 66 * 4);
        assert_eq!(&bytes[..4], &[1, 2, 3, 255]);
        assert_eq!(c.get(9, 5), Some((1, 2, 3)));
        assert_eq!(c.get(10, 0), None);
    }

    #[test]
    fn shapes_are_the_same_size_at_any_scale_and_smoother() {
        let covered = |scale: usize| {
            let mut c = Canvas::scaled(20, 20, (scale, scale), (0, 0, 0));
            disc(&mut c, 10.0, 10.0, 6.0, (255, 255, 255), 1.0);
            let lit = c.px.iter().filter(|p| p.0 > 127).count();
            let shades: std::collections::HashSet<u8> = c.px.iter().map(|p| p.0).collect();
            (lit as f32 / (scale * scale) as f32, shades.len())
        };
        let (coarse, _) = covered(1);
        let (fine, _) = covered(8);
        // both near the true area of the disc, pi r squared
        let area = std::f32::consts::PI * 36.0;
        assert!((coarse - area).abs() < 8.0, "{coarse}");
        assert!((fine - area).abs() < 3.0, "{fine}");
        // the centre of the disc is solid either way
        let mut c = Canvas::scaled(20, 20, (8, 8), (0, 0, 0));
        disc(&mut c, 10.0, 10.0, 6.0, (255, 255, 255), 1.0);
        assert_eq!(c.get(10, 10), Some((255, 255, 255)));
        assert_eq!(c.get(1, 1), Some((0, 0, 0)));
    }

    #[test]
    fn a_blended_dot_fills_its_whole_logical_pixel() {
        let mut c = Canvas::scaled(4, 4, (3, 5), (0, 0, 0));
        c.blend(1, 2, (255, 0, 0), 1.0);
        assert_eq!(c.px.iter().filter(|p| p.0 == 255).count(), 15);
        assert_eq!(c.get(1, 2), Some((255, 0, 0)));
    }

    #[test]
    fn a_scaled_gradient_is_smooth_between_logical_rows() {
        let c = Canvas::gradient_scaled(2, 4, (1, 10), (0, 0, 0), (200, 200, 200));
        let column: Vec<u8> = (0..40).map(|y| c.px[y * 2].0).collect();
        assert!(column.windows(2).all(|w| w[0] <= w[1]), "{column:?}");
        let distinct: std::collections::HashSet<u8> = column.iter().copied().collect();
        assert!(distinct.len() > 20, "{}", distinct.len());
    }

    #[test]
    fn the_same_rain_falls_at_any_scale() {
        let wet = |scale: usize| {
            let mut c = Canvas::scaled(80, 16, (scale, scale), (10, 20, 30));
            draw_fall(&mut c, &rain(1.0, 0.5), 0.4);
            let n = c.px.iter().filter(|&&p| p != (10, 20, 30)).count();
            n as f32 / (scale * scale) as f32
        };
        let (coarse, fine) = (wet(1), wet(6));
        assert!(
            fine > coarse * 0.4 && fine < coarse * 1.6,
            "{coarse} vs {fine}"
        );
    }

    #[test]
    fn a_scaled_canvas_still_paints_as_half_blocks() {
        let mut c = Canvas::scaled(3, 4, (4, 4), (9, 9, 9));
        c.blend(0, 0, (255, 0, 0), 1.0);
        let area = Rect::new(0, 0, 3, 2);
        let mut buf = Buffer::empty(area);
        c.paint(&mut buf, area, 0, 0);
        assert_eq!(buf[(0, 0)].fg, Color::Rgb(255, 0, 0));
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(9, 9, 9));
    }

    /// Where the lit pixels sit, on average.
    fn centre_of(c: &Canvas, sky: Rgb) -> (f32, f32) {
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for y in 0..c.height() {
            for x in 0..c.width() {
                if c.get(x, y) != Some(sky) {
                    sx += x as f32;
                    sy += y as f32;
                    n += 1.0;
                }
            }
        }
        (sx / n, sy / n)
    }

    #[test]
    fn the_arrow_points_where_it_is_told() {
        let sky = (0, 0, 0);
        let tip_side = |toward: f32| {
            let mut c = Canvas::new(24, 24, sky);
            draw_arrow(&mut c, 12.0, 12.0, 10.0, toward, (255, 255, 255));
            // the head is the heavy end, so the lit pixels lean that way
            let (x, y) = centre_of(&c, sky);
            (x - 11.5, y - 11.5)
        };
        let (x, y) = tip_side(0.0);
        assert!(y < -0.5 && x.abs() < 0.5, "north: {x}, {y}");
        let (x, y) = tip_side(90.0);
        assert!(x > 0.5 && y.abs() < 0.5, "east: {x}, {y}");
        let (x, y) = tip_side(180.0);
        assert!(y > 0.5 && x.abs() < 0.5, "south: {x}, {y}");
        let (x, y) = tip_side(225.0);
        assert!(x < -0.3 && y > 0.3, "south-west: {x}, {y}");
    }

    #[test]
    fn the_day_is_measured_from_sunrise_to_sunset() {
        assert_eq!(day_fraction(6 * 60, 6 * 60, 18 * 60), Some(0.0));
        assert_eq!(day_fraction(12 * 60, 6 * 60, 18 * 60), Some(0.5));
        assert_eq!(day_fraction(18 * 60, 6 * 60, 18 * 60), Some(1.0));
        assert_eq!(day_fraction(5 * 60, 6 * 60, 18 * 60), None);
        assert_eq!(day_fraction(23 * 60, 6 * 60, 18 * 60), None);
        assert_eq!(day_fraction(600, 700, 700), None);
    }

    #[test]
    fn the_sun_rides_its_arc_from_left_to_right() {
        let sky = (0, 0, 0);
        let brightest_x = |frac: Option<f32>| {
            let mut c = Canvas::new(40, 16, sky);
            draw_sun_arc(&mut c, frac);
            let mut best = (0, 0u32);
            for x in 0..40 {
                let lit: u32 = (0..16)
                    .map(|y| c.get(x, y).map(|p| p.0 as u32 + p.1 as u32).unwrap_or(0))
                    .sum();
                if lit > best.1 {
                    best = (x, lit);
                }
            }
            best.0
        };
        assert!(brightest_x(Some(0.1)) < 14, "{}", brightest_x(Some(0.1)));
        let noon = brightest_x(Some(0.5));
        assert!((17..=22).contains(&noon), "{noon}");
        assert!(brightest_x(Some(0.9)) > 26, "{}", brightest_x(Some(0.9)));
        // at night the arc is still drawn
        let mut c = Canvas::new(40, 16, sky);
        draw_sun_arc(&mut c, None);
        assert!((0..40).any(|x| (0..16).any(|y| c.get(x, y) != Some(sky))));
    }

    #[test]
    fn a_number_can_cast_a_shadow_down_and_to_the_right() {
        let sky = (120, 150, 200);
        let white = (255, 255, 255);
        let lit = |c: &Canvas| c.px.iter().filter(|&&p| p == white).count();
        let dark = |c: &Canvas| c.px.iter().filter(|&&p| p.0 < sky.0 && p != white).count();

        let mut plain = Canvas::scaled(20, 14, (8, 8), sky);
        draw_number(&mut plain, "1", 4, 2, 2, white);
        let mut shadowed = Canvas::scaled(20, 14, (8, 8), sky);
        draw_number_shadow(&mut shadowed, "1", 4, 2, 2, 0.5, 0.5);
        draw_number(&mut shadowed, "1", 4, 2, 2, white);

        // the digit itself is untouched
        assert_eq!(lit(&plain), lit(&shadowed));
        // and darker sky shows beside it, where the plain one has none
        assert_eq!(dark(&plain), 0);
        assert!(dark(&shadowed) > 50, "{}", dark(&shadowed));
        // below and right of the digit, not above and left of it
        let (mut right_below, mut left_above) = (0, 0);
        let row = 20 * 8;
        for (i, &p) in shadowed.px.iter().enumerate() {
            if p.0 < sky.0 && p != white {
                let (x, y) = (i % row, i / row);
                // the digit's box starts at logical (4, 2): real dot (32, 16)
                if x < 32 || y < 16 {
                    left_above += 1;
                } else {
                    right_below += 1;
                }
            }
        }
        assert_eq!(left_above, 0);
        assert!(right_below > 50);
    }

    #[test]
    fn the_sky_drifts_the_way_the_wind_blows() {
        // a west wind carries things to the right
        assert!(drift(10, "W") > 0.0);
        assert!(drift(10, "ENE") < 0.0);
        assert!(drift(30, "W") > drift(5, "W"));
        // still air still drifts, slowly, so the sky is never frozen
        assert!(drift(0, "") > 0.0 && drift(0, "") < drift(5, "W"));
        assert!(drift(500, "W") <= 3.0);
    }

    #[test]
    fn nearer_layers_move_further_in_the_same_time() {
        let (far, mid, near) = (
            layer_shift(Depth::Far, 2.0, 10.0),
            layer_shift(Depth::Mid, 2.0, 10.0),
            layer_shift(Depth::Near, 2.0, 10.0),
        );
        assert!(far > 0.0 && far < mid && mid < near, "{far} {mid} {near}");
        assert_eq!(layer_shift(Depth::Near, 2.0, 0.0), 0.0);
        assert!(layer_shift(Depth::Mid, -2.0, 10.0) < 0.0);
    }

    fn backdrop(kind: Kind, t: f32) -> Canvas {
        let (top, bottom) = sky(kind, Phase::Day);
        let mut c = Canvas::gradient(120, 16, top, bottom);
        draw_backdrop(&mut c, kind, false, 1.5, t);
        c
    }

    #[test]
    fn cloudy_skies_get_drifting_cloud_behind_and_a_clear_one_does_not() {
        let (top, bottom) = sky(Kind::Sun, Phase::Day);
        let clear = Canvas::gradient(120, 16, top, bottom);
        assert_eq!(differing(&clear, &backdrop(Kind::Sun, 0.0)), 0);
        for kind in [
            Kind::PartCloud,
            Kind::Cloud,
            Kind::Rain,
            Kind::Snow,
            Kind::Thunder,
        ] {
            let (top, bottom) = sky(kind, Phase::Day);
            let bare = Canvas::gradient(120, 16, top, bottom);
            assert!(differing(&bare, &backdrop(kind, 0.0)) > 40, "{kind:?}");
            // it moves, and the same moment always looks the same
            assert!(
                differing(&backdrop(kind, 0.0), &backdrop(kind, 8.0)) > 0,
                "{kind:?}"
            );
            assert_eq!(differing(&backdrop(kind, 3.0), &backdrop(kind, 3.0)), 0);
        }
    }

    #[test]
    fn backdrop_cloud_stays_pale_so_text_reads_over_it() {
        let (top, bottom) = sky(Kind::Cloud, Phase::Day);
        let bare = Canvas::gradient(120, 16, top, bottom);
        let clouded = backdrop(Kind::Cloud, 0.0);
        let biggest = bare
            .px
            .iter()
            .zip(&clouded.px)
            .map(|(a, b)| (a.0 as i32 - b.0 as i32).abs())
            .max()
            .unwrap();
        assert!(
            biggest > 0 && biggest <= 60,
            "a pixel moved {biggest} levels"
        );
    }

    #[test]
    fn a_night_sky_is_well_scattered_with_stars() {
        let mut c = Canvas::new(100, 16, (0, 0, 0));
        draw_stars(&mut c, 0.0, 0.0);
        let lit = c.px.iter().filter(|p| p.0 > 0).count();
        // about one cell in twenty eight, all the way down
        assert!((45..=75).contains(&lit), "{lit} stars");
    }

    /// How many real dots across and down the lit part of a canvas spans.
    fn lit_span(c: &Canvas, back: Rgb) -> (usize, usize) {
        let row = c.w * c.sx;
        let lit: Vec<(usize, usize)> = (0..c.rows())
            .flat_map(|y| (0..row).map(move |x| (x, y)))
            .filter(|(x, y)| c.px[y * row + x] != back)
            .collect();
        let across =
            lit.iter().map(|p| p.0).max().unwrap() - lit.iter().map(|p| p.0).min().unwrap();
        let down = lit.iter().map(|p| p.1).max().unwrap() - lit.iter().map(|p| p.1).min().unwrap();
        (across + 1, down + 1)
    }

    #[test]
    fn the_suns_rays_stand_as_far_off_above_as_beside() {
        // a cell 8 dots by 19: a logical pixel is 8 dots by 9.5
        let tall = 9.5 / 8.0;
        // the ray pointing right, and the one pointing down
        let (right, _) = sun_ray(20.0, 20.0, 6.0, tall, 0, 0.0);
        let (down, _) = sun_ray(20.0, 20.0, 6.0, tall, 2, 0.0);
        let across_dots = (right.0 - 20.0) * 8.0;
        let down_dots = (down.1 - 20.0) * 9.5;
        assert!(
            (across_dots - down_dots).abs() < 0.01,
            "{across_dots} across, {down_dots} down"
        );
        // square pixels are left as they were
        let (down, _) = sun_ray(20.0, 20.0, 6.0, 1.0, 2, 0.0);
        assert!((down.1 - 29.0).abs() < 1e-4);
    }

    #[test]
    fn a_disc_is_round_whatever_the_shape_of_a_cell() {
        for cell in [(8, 19), (10, 20), (9, 23), (10, 18), (1, 2)] {
            let back = (0, 0, 0);
            let mut c = Canvas::for_cells(40, 40, cell, back);
            disc(&mut c, 20.0, 20.0, 12.0, (255, 255, 255), 1.0);
            let (across, down) = lit_span(&c, back);
            assert!(
                across.abs_diff(down) <= 2,
                "{cell:?}: {across} dots across, {down} down"
            );
        }
    }

    #[test]
    fn the_moon_is_round_whatever_the_shape_of_a_cell() {
        for cell in [(8, 19), (10, 20), (9, 23)] {
            let back = (0, 0, 0);
            let mut c = Canvas::for_cells(40, 40, cell, back);
            moon(&mut c, 20.0, 20.0, 12.0, 0.0);
            // the solid part only, not the halo round it
            let row = c.w * c.sx;
            let solid: Vec<usize> = (0..c.rows())
                .filter(|y| (0..row).any(|x| c.px[y * row + x] == (236, 236, 214)))
                .collect();
            let down = solid.last().unwrap() - solid[0] + 1;
            // its height is the full circle's: 24 logical pixels of width
            let want = 24 * cell.0;
            assert!(
                down.abs_diff(want) <= 3,
                "{cell:?}: {down} dots down, wanted {want}"
            );
        }
    }

    #[test]
    fn range_rings_are_round_whatever_the_shape_of_a_cell() {
        // a cell 8 dots by 19: half a cell is not a square
        for cell in [(8, 19), (10, 20), (9, 23), (1, 2)] {
            let back = (0, 0, 0);
            let mut c = Canvas::for_cells(60, 60, cell, back);
            draw_rings(&mut c, 100.0, 50.0);
            let row = c.w * c.sx;
            let (mid_x, mid_y) = (row / 2, c.rows() / 2);
            // from the middle out to the first ring, in real dots
            let right = (mid_x..row)
                .find(|x| c.px[mid_y * row + x] != back)
                .unwrap()
                - mid_x;
            let down = (mid_y..c.rows())
                .find(|y| c.px[y * row + mid_x] != back)
                .unwrap()
                - mid_y;
            let off = (right as f32 - down as f32).abs() / right as f32;
            assert!(off < 0.04, "{cell:?}: {right} dots across, {down} down");
        }
    }

    #[test]
    fn the_coast_and_the_rain_share_the_rings_scale() {
        let cell = (8, 19);
        // rain 50 km due north and 50 km due east of the middle
        let mut polar = crate::radar::Polar::empty("KTST", 40.0, -100.0, 0.0, 1.0, 100);
        for ray in [0, 180] {
            polar.set(ray, 50, 45.0);
        }
        let mut c = Canvas::for_cells(60, 60, cell, (0, 0, 0));
        draw_radar(&mut c, &polar, (0.0, 0.0), 100.0);
        let row = c.w * c.sx;
        let lit: Vec<(usize, usize)> = (0..c.rows())
            .flat_map(|y| (0..row).map(move |x| (x, y)))
            .filter(|(x, y)| c.px[y * row + x] != (0, 0, 0))
            .collect();
        let (mid_x, mid_y) = (row as f32 / 2.0, c.rows() as f32 / 2.0);
        let east = lit
            .iter()
            .map(|(x, _)| *x as f32 - mid_x)
            .fold(0.0, f32::max);
        let north = lit
            .iter()
            .map(|(_, y)| mid_y - *y as f32)
            .fold(0.0, f32::max);
        assert!(
            (east - north).abs() / east < 0.06,
            "{east} dots east, {north} north"
        );
    }

    #[test]
    fn stars_reach_the_foot_of_the_sky() {
        let back = (0, 0, 0);
        let mut c = Canvas::new(120, 40, back);
        draw_stars(&mut c, 0.0, 0.0);
        let lit = |rows: std::ops::Range<usize>| {
            rows.flat_map(|y| (0..120).map(move |x| (x, y)))
                .filter(|(x, y)| c.px[y * 120 + x] != back)
                .count()
        };
        // the bottom quarter has its share, near enough
        let (top, foot) = (lit(0..10), lit(30..40));
        assert!(
            foot * 2 > top,
            "{top} stars in the top quarter, {foot} in the bottom"
        );
    }

    #[test]
    fn stars_can_slide_and_stay_as_many() {
        let lit = |offset: f32| {
            let mut c = Canvas::new(60, 12, (0, 0, 0));
            draw_stars(&mut c, offset, 0.0);
            c
        };
        let count = |c: &Canvas| c.px.iter().filter(|p| p.0 > 0).count() as i32;
        assert!(differing(&lit(0.0), &lit(7.0)) > 0);
        assert!((count(&lit(0.0)) - count(&lit(7.0))).abs() <= 3);
        assert_eq!(differing(&lit(4.0), &lit(4.0)), 0);
    }

    #[test]
    fn rain_falls_at_two_depths() {
        // far drops are fainter and slower than near ones
        let sky = (10, 20, 30);
        let layer = |depth: Depth, t: f32| {
            let mut c = Canvas::new(80, 16, sky);
            draw_fall_layer(&mut c, &rain(1.0, 0.0), t, depth);
            c
        };
        let brightest = |c: &Canvas| c.px.iter().map(|p| p.0).max().unwrap();
        assert!(brightest(&layer(Depth::Far, 0.3)) < brightest(&layer(Depth::Near, 0.3)));
        let moved = |depth: Depth| differing(&layer(depth, 0.0), &layer(depth, 0.05));
        assert!(moved(Depth::Far) < moved(Depth::Near));
    }

    fn mist(drift: f32, t: f32) -> Canvas {
        let (top, bottom) = sky(Kind::Fog, Phase::Day);
        let mut c = Canvas::gradient(120, 16, top, bottom);
        draw_backdrop(&mut c, Kind::Fog, false, drift, t);
        c
    }

    #[test]
    fn mist_lies_in_bands_that_drift_and_breathe() {
        let (top, bottom) = sky(Kind::Fog, Phase::Day);
        let bare = Canvas::gradient(120, 16, top, bottom);
        assert!(differing(&bare, &mist(1.0, 0.0)) > 200);
        // it drifts with the wind
        assert!(differing(&mist(1.0, 0.0), &mist(1.0, 6.0)) > 0);
        // and with no wind at all it still thickens and thins
        assert!(differing(&mist(0.0, 0.0), &mist(0.0, 5.0)) > 0);
        assert_eq!(differing(&mist(1.0, 2.5), &mist(1.0, 2.5)), 0);
    }

    #[test]
    fn mist_is_thicker_near_the_ground() {
        let (top, bottom) = sky(Kind::Fog, Phase::Day);
        let bare = Canvas::gradient(120, 16, top, bottom);
        let misty = mist(1.0, 0.0);
        let lift = |rows: std::ops::Range<usize>| -> i32 {
            rows.flat_map(|y| (0..120).map(move |x| (x, y)))
                .map(|(x, y)| misty.get(x, y).unwrap().0 as i32 - bare.get(x, y).unwrap().0 as i32)
                .sum()
        };
        assert!(
            lift(11..16) > lift(0..5),
            "{} vs {}",
            lift(11..16),
            lift(0..5)
        );
    }

    #[test]
    fn stars_twinkle_where_they_are() {
        let at = |t: f32| {
            let mut c = Canvas::new(60, 12, (0, 0, 0));
            draw_stars(&mut c, 0.0, t);
            c
        };
        let (a, b) = (at(0.0), at(1.3));
        let lit = |c: &Canvas| -> Vec<bool> { c.px.iter().map(|p| p.0 > 0).collect() };
        // the same stars, at different brightness
        assert_eq!(lit(&a), lit(&b));
        assert!(differing(&a, &b) > 0);
        // none ever goes out
        for t in [0.0, 0.7, 1.9, 3.3, 8.1] {
            assert_eq!(lit(&at(t)), lit(&a), "at {t}");
        }
    }

    #[test]
    fn the_sun_turns_and_the_other_icons_hold_still_at_low_resolution() {
        let frame = |kind: Kind, night: bool, t: f32| {
            let mut c = Canvas::new(24, 16, (1, 2, 3));
            draw_icon_live(&mut c, kind, night, 0.0, 0.0, 16.0, t);
            c
        };
        assert!(differing(&frame(Kind::Sun, false, 0.0), &frame(Kind::Sun, false, 2.0)) > 0);
        // a still icon is what draw_icon gives
        let mut still = Canvas::new(24, 16, (1, 2, 3));
        draw_icon(&mut still, Kind::Sun, false, 0.0, 0.0, 16.0);
        assert_eq!(differing(&still, &frame(Kind::Sun, false, 0.0)), 0);
        for kind in [Kind::Cloud, Kind::Rain, Kind::Fog] {
            let moved = differing(&frame(kind, false, 0.0), &frame(kind, false, 2.0));
            assert_eq!(moved, 0, "{kind:?} moved at half-block size");
        }
    }

    #[test]
    fn lightning_comes_in_brief_double_flashes() {
        let steps = 20_000;
        let strengths: Vec<f32> = (0..steps).map(|i| flash(i as f32 * 0.01)).collect();
        assert!(strengths.iter().all(|s| (0.0..=1.0).contains(s)));
        let lit = strengths.iter().filter(|s| **s > 0.0).count();
        // there, but rare: a few percent of the time
        assert!(lit > 0 && lit * 100 < steps * 6, "lit {lit} of {steps}");
        // flashes begin more than once, and not on a fixed beat
        let starts: Vec<usize> = (1..steps)
            .filter(|&i| strengths[i] > 0.0 && strengths[i - 1] == 0.0)
            .collect();
        assert!(starts.len() >= 10, "{}", starts.len());
        let gaps: std::collections::HashSet<usize> =
            starts.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.len() > 3, "{gaps:?}");
        assert_eq!(flash(12.34), flash(12.34));
    }

    #[test]
    fn a_wash_tints_the_whole_canvas() {
        let mut c = Canvas::new(4, 4, (100, 100, 100));
        c.wash((255, 255, 255), 0.2);
        assert_eq!(c.get(0, 0), Some((131, 131, 131)));
        assert_eq!(c.get(3, 3), Some((131, 131, 131)));
    }

    #[test]
    fn a_glow_fades_outward_with_no_edge() {
        let mut c = Canvas::scaled(40, 40, (4, 4), (0, 0, 0));
        glow(&mut c, 20.0, 20.0, 15.0, (255, 255, 255), 0.5);
        let along: Vec<u8> = (20..36).map(|x| c.get(x, 20).unwrap().0).collect();
        // brightest in the middle, dimmer at every step out, dark at the rim
        assert!(along.windows(2).all(|w| w[0] >= w[1]), "{along:?}");
        assert!(along[0] > 100 && *along.last().unwrap() == 0, "{along:?}");
        // and no step big enough to see as a ring
        let jump = along.windows(2).map(|w| w[0] - w[1]).max().unwrap();
        assert!(jump <= 20, "{along:?}");
    }

    #[test]
    fn echoes_run_from_cool_colours_to_hot_ones() {
        assert_eq!(dbz_colour(2.0), None);
        assert_eq!(dbz_colour(7.9), None);
        let (r, g, b) = dbz_colour(22.0).unwrap();
        assert!(g > r && g > b, "light rain should be green: {r} {g} {b}");
        let (r, g, b) = dbz_colour(40.0).unwrap();
        assert!(
            r > 200 && g > 150 && b < 120,
            "heavy rain should be yellow: {r} {g} {b}"
        );
        let (r, g, b) = dbz_colour(55.0).unwrap();
        assert!(
            r > 200 && g < 110 && b < 110,
            "a downpour should be red: {r} {g} {b}"
        );
        let (r, _, b) = dbz_colour(70.0).unwrap();
        assert!(r > 180 && b > 150, "hail should be magenta");
        // nothing past the top of the scale goes dark
        assert!(dbz_colour(95.0).is_some());
    }

    fn one_cell(bearing: f32, range_km: f32) -> crate::radar::Polar {
        let mut p = crate::radar::Polar::empty("KTST", 40.0, -100.0, 0.0, 1.0, 200);
        // a block of strong echo a few km across
        for ray in -6..=6i32 {
            for gate in -3..=3i32 {
                let r = ((bearing * 2.0) as i32 + ray).rem_euclid(720) as usize;
                p.set(r, (range_km as i32 + gate) as usize, 50.0);
            }
        }
        p
    }

    fn hot(c: &Canvas) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for y in 0..c.height() {
            for x in 0..c.width() {
                if c.get(x, y).is_some_and(|p| p.0 > 180 && p.2 < 120) {
                    out.push((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn an_echo_east_of_the_radar_is_drawn_to_the_right() {
        let mut c = Canvas::new(80, 80, (8, 10, 16));
        draw_radar(&mut c, &one_cell(90.0, 50.0), (0.0, 0.0), 100.0);
        let cells = hot(&c);
        assert!(!cells.is_empty());
        // 50 km east on a view 100 km to each edge: three quarters across
        let (x, y) = cells[cells.len() / 2];
        assert!((58..=62).contains(&x) && (38..=42).contains(&y), "{x},{y}");

        // north is up
        let mut c = Canvas::new(80, 80, (8, 10, 16));
        draw_radar(&mut c, &one_cell(0.0, 50.0), (0.0, 0.0), 100.0);
        let cells = hot(&c);
        let (x, y) = cells[cells.len() / 2];
        assert!((38..=42).contains(&x) && (18..=22).contains(&y), "{x},{y}");
    }

    #[test]
    fn the_view_can_be_centred_away_from_the_radar() {
        // looking from 50 km east of the radar, an echo there is dead centre
        let mut c = Canvas::new(80, 80, (8, 10, 16));
        draw_radar(&mut c, &one_cell(90.0, 50.0), (50.0, 0.0), 100.0);
        let cells = hot(&c);
        let (x, y) = cells[cells.len() / 2];
        assert!((38..=42).contains(&x) && (38..=42).contains(&y), "{x},{y}");
    }

    #[test]
    fn a_finer_canvas_draws_the_same_echo_in_the_same_place() {
        let mut c = Canvas::scaled(80, 80, (5, 5), (8, 10, 16));
        draw_radar(&mut c, &one_cell(90.0, 50.0), (0.0, 0.0), 100.0);
        let cells = hot(&c);
        let (x, y) = cells[cells.len() / 2];
        assert!((58..=62).contains(&x) && (38..=42).contains(&y), "{x},{y}");
    }

    #[test]
    fn a_wide_view_keeps_km_square() {
        // twice as wide as tall: the same echo still sits 50 km right of
        // centre, which is a quarter of the way from centre to the edge
        let mut c = Canvas::new(160, 80, (8, 10, 16));
        draw_radar(&mut c, &one_cell(90.0, 50.0), (0.0, 0.0), 100.0);
        let cells = hot(&c);
        let (x, y) = cells[cells.len() / 2];
        assert!((98..=102).contains(&x) && (38..=42).contains(&y), "{x},{y}");
    }

    #[test]
    fn range_rings_mark_out_the_distance() {
        let mut c = Canvas::new(80, 80, (8, 10, 16));
        draw_rings(&mut c, 100.0, 50.0);
        // a ring 50 km out crosses the row through the centre at a quarter
        // and three quarters of the way across
        let lit = |x: usize| c.get(x, 40) != Some((8, 10, 16));
        assert!(lit(20) || lit(19) || lit(21));
        assert!(lit(60) || lit(59) || lit(61));
        assert!(!lit(30) && !lit(50));
    }

    #[test]
    fn outlines_are_drawn_where_the_land_is() {
        let dark = (8, 10, 16);
        let lit = |c: &Canvas| c.px.iter().filter(|p| **p != dark).count();
        // a square island one degree across, centred on the view
        let island = crate::map::Ring {
            points: vec![
                (40.5, -100.5),
                (40.5, -99.5),
                (39.5, -99.5),
                (39.5, -100.5),
                (40.5, -100.5),
            ],
            bounds: (39.5, -100.5, 40.5, -99.5),
        };
        let mut c = Canvas::new(80, 80, dark);
        draw_outlines(&mut c, std::slice::from_ref(&island), (40.0, -100.0), 100.0);
        assert!(lit(&c) > 100, "{}", lit(&c));
        // its north edge is 55 km up: a little over half way to the top
        let column: Vec<bool> = (0..80).map(|y| c.get(40, y) != Some(dark)).collect();
        let top = column.iter().position(|l| *l).unwrap();
        assert!((16..=20).contains(&top), "north edge at row {top}");
        // the middle of the island is left empty: outlines, not fills
        assert_eq!(c.get(40, 40), Some(dark));

        // seen from far away it is off the canvas and nothing is drawn
        let mut c = Canvas::new(80, 80, dark);
        draw_outlines(&mut c, std::slice::from_ref(&island), (10.0, -60.0), 100.0);
        assert_eq!(lit(&c), 0);
    }

    #[test]
    fn a_marker_sits_in_the_middle_of_the_view() {
        let dark = (8, 10, 16);
        let mut c = Canvas::new(40, 40, dark);
        draw_marker(&mut c);
        assert_ne!(c.get(20, 20), Some(dark));
        assert_eq!(c.get(5, 5), Some(dark));
        assert_eq!(c.get(34, 20), Some(dark));
    }

    #[test]
    fn a_canvas_for_cells_is_exactly_as_big_as_the_cells() {
        // a cell 9 dots wide and 23 tall: the two logical pixels in it
        // cannot be the same height, and the picture must still be 23
        let c = Canvas::for_cells(10, 8, (9, 23), (1, 2, 3));
        assert_eq!((c.width(), c.height()), (10, 8));
        let (w, h, bytes) = c.to_rgba();
        assert_eq!((w, h), (90, 4 * 23));
        assert_eq!(bytes.len(), 90 * 92 * 4);
        // an even cell height is the same as a whole-number scale
        let (w, h, _) = Canvas::for_cells(10, 8, (9, 20), (0, 0, 0)).to_rgba();
        assert_eq!((w, h), (90, 80));
    }

    #[test]
    fn logical_pixels_in_an_odd_cell_share_out_its_height() {
        let mut c = Canvas::for_cells(4, 4, (3, 23), (0, 0, 0));
        c.blend(1, 0, (255, 0, 0), 1.0);
        c.blend(1, 1, (0, 255, 0), 1.0);
        let reds = c.px.iter().filter(|p| p.0 == 255).count();
        let greens = c.px.iter().filter(|p| p.1 == 255).count();
        // 11 rows and 12 rows of 3 dots: together the whole 23
        assert_eq!((reds, greens), (33, 36));
        assert_eq!(c.get(1, 0), Some((255, 0, 0)));
        assert_eq!(c.get(1, 1), Some((0, 255, 0)));
        assert_eq!(c.get(1, 2), Some((0, 0, 0)));
    }

    #[test]
    fn shapes_land_in_the_same_place_in_an_odd_cell() {
        let mut c = Canvas::for_cells(20, 20, (8, 17), (0, 0, 0));
        disc(&mut c, 10.0, 10.0, 6.0, (255, 255, 255), 1.0);
        assert_eq!(c.get(10, 10), Some((255, 255, 255)));
        assert_eq!(c.get(10, 5), Some((255, 255, 255)));
        assert_eq!(c.get(10, 2), Some((0, 0, 0)));
        assert_eq!(c.get(10, 17), Some((0, 0, 0)));
        let gradient = Canvas::gradient_for_cells(2, 4, (1, 17), (0, 0, 0), (200, 200, 200));
        let column: Vec<u8> = (0..34).map(|y| gradient.px[y * 2].0).collect();
        assert!(column.windows(2).all(|w| w[0] <= w[1]), "{column:?}");
        assert_eq!((column[0], column[33]), (0, 200));
    }

    const ALL: [Kind; 7] = [
        Kind::Sun,
        Kind::PartCloud,
        Kind::Cloud,
        Kind::Fog,
        Kind::Rain,
        Kind::Snow,
        Kind::Thunder,
    ];

    #[test]
    fn clock_strings_become_minutes() {
        assert_eq!(clock_minutes("07:36 AM"), Some(456));
        assert_eq!(clock_minutes("12:05 AM"), Some(5));
        assert_eq!(clock_minutes("12:30 PM"), Some(750));
        assert_eq!(clock_minutes("04:20 PM"), Some(980));
        assert_eq!(clock_minutes("soon"), None);
    }

    #[test]
    fn the_phase_follows_the_sun() {
        let (up, down) = (456, 980);
        assert_eq!(phase(100, up, down), Phase::Night);
        assert_eq!(phase(450, up, down), Phase::Dawn);
        assert_eq!(phase(700, up, down), Phase::Day);
        assert_eq!(phase(1000, up, down), Phase::Dusk);
        assert_eq!(phase(1221, up, down), Phase::Night);
    }

    fn luma(c: Rgb) -> u32 {
        (c.0 as u32 * 3 + c.1 as u32 * 6 + c.2 as u32) / 10
    }

    #[test]
    fn night_sky_is_darker_than_day_sky() {
        for kind in ALL {
            let (dt, db) = sky(kind, Phase::Day);
            let (nt, nb) = sky(kind, Phase::Night);
            assert!(luma(nt) < luma(dt), "{kind:?} top");
            assert!(luma(nb) < luma(db), "{kind:?} bottom");
        }
    }

    #[test]
    fn cold_is_blue_and_hot_is_red() {
        let cold = temp_colour(15);
        let hot = temp_colour(100);
        assert!(cold.2 > cold.0);
        assert!(hot.0 > hot.2);
    }

    #[test]
    fn ink_contrasts_with_its_background() {
        assert!(luma(ink_for((10, 10, 30))) > 200);
        assert!(luma(ink_for((230, 235, 240))) < 60);
    }

    #[test]
    fn the_curve_puts_the_high_at_the_top_and_the_low_at_the_bottom() {
        let ys = curve(&[40, 50, 60, 50, 40], 50, 16);
        assert_eq!(ys.len(), 50);
        assert_eq!(*ys.iter().min().unwrap(), 0);
        assert_eq!(*ys.iter().max().unwrap(), 15);
        assert_eq!(ys[25], 0);
        assert_eq!(ys[0], 15);
        assert_eq!(ys[49], 15);
    }

    #[test]
    fn a_flat_day_draws_a_level_line_in_the_middle() {
        let ys = curve(&[50, 50, 50], 30, 16);
        assert!(ys.iter().all(|&y| y == 8), "{ys:?}");
    }

    #[test]
    fn the_curve_of_nothing_is_empty() {
        assert!(curve(&[], 30, 16).is_empty());
        assert!(curve(&[50], 0, 16).is_empty());
        assert!(curve(&[50], 30, 0).is_empty());
    }

    #[test]
    fn rain_bars_fill_in_eighths() {
        assert_eq!(rain_eighths(0, 2), 0);
        assert_eq!(rain_eighths(50, 2), 8);
        assert_eq!(rain_eighths(100, 2), 16);
        assert_eq!(rain_eighths(250, 2), 16);
        assert_eq!(rain_eighths(1, 2), 1);
    }

    #[test]
    fn slots_share_out_the_width() {
        assert_eq!(slot_w(60), 7);
        assert_eq!(slot_w(10), 5);
        // eight slots reach most of the way across a wide screen
        for width in [100u16, 140, 200] {
            let slots = 8 * slot_w(width) + 4;
            assert!(slots * 10 >= width * 9, "{width}: slots end at {slots}");
        }
        // but are not stretched without limit on a huge one
        assert_eq!(slot_w(400), 28);
    }

    #[test]
    fn a_gradient_runs_from_top_to_bottom() {
        let c = Canvas::gradient(4, 10, (0, 0, 0), (200, 100, 50));
        assert_eq!(c.get(0, 0), Some((0, 0, 0)));
        assert_eq!(c.get(3, 9), Some((200, 100, 50)));
        assert_eq!(c.get(4, 0), None);
        assert_eq!(c.get(0, 10), None);
    }

    #[test]
    fn blending_mixes_and_ignores_pixels_off_the_canvas() {
        let mut c = Canvas::new(2, 2, (0, 0, 0));
        c.blend(0, 0, (200, 100, 50), 0.5);
        assert_eq!(c.get(0, 0), Some((100, 50, 25)));
        c.blend(-1, 0, (255, 255, 255), 1.0);
        c.blend(0, 9, (255, 255, 255), 1.0);
        assert_eq!(c.get(1, 1), Some((0, 0, 0)));
    }

    fn changed(kind: Kind, night: bool) -> usize {
        let sky = (1, 2, 3);
        let mut c = Canvas::new(24, 16, sky);
        draw_icon(&mut c, kind, night, 0.0, 0.0, 16.0);
        (0..16)
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .filter(|&(x, y)| c.get(x, y) != Some(sky))
            .count()
    }

    #[test]
    fn every_icon_draws_something_by_day_and_by_night() {
        for kind in ALL {
            assert!(changed(kind, false) > 20, "{kind:?} day");
            assert!(changed(kind, true) > 20, "{kind:?} night");
        }
    }

    #[test]
    fn the_moon_is_not_the_sun() {
        let draw = |night| {
            let mut c = Canvas::new(24, 16, (0, 0, 0));
            draw_icon(&mut c, Kind::Sun, night, 0.0, 0.0, 16.0);
            c.px.clone()
        };
        assert_ne!(draw(false), draw(true));
    }

    #[test]
    fn icons_fit_canvases_of_any_size() {
        for (w, h) in [(0, 0), (1, 1), (3, 40), (40, 3)] {
            let mut c = Canvas::new(w, h, (0, 0, 0));
            for kind in ALL {
                draw_icon(&mut c, kind, false, -5.0, -5.0, 16.0);
                draw_icon(&mut c, kind, true, 30.0, 30.0, 8.0);
            }
        }
    }

    #[test]
    fn big_digits_have_a_known_width_and_draw_ink() {
        // three columns per glyph, one column between glyphs
        assert_eq!(number_width("53", 1), 7);
        assert_eq!(number_width("53°", 2), 22);
        assert_eq!(number_width("", 2), 0);
        let mut c = Canvas::new(30, 12, (0, 0, 0));
        draw_number(&mut c, "-18°", 1, 1, 2, (255, 255, 255));
        let lit = c.px.iter().filter(|&&p| p == (255, 255, 255)).count();
        assert!(lit > 40, "{lit}");
        // off the edge is fine
        draw_number(&mut c, "888", 25, 8, 2, (255, 255, 255));
    }

    #[test]
    fn painting_clips_to_the_area() {
        let c = Canvas::new(10, 8, (9, 9, 9));
        let area = Rect::new(2, 2, 4, 2);
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 6));
        c.paint(&mut buf, area, 1, 1);
        assert_eq!(buf[(3, 3)].symbol(), "▀");
        assert_eq!(buf[(5, 3)].symbol(), "▀");
        assert_eq!(buf[(6, 3)].symbol(), " ");
        assert_eq!(buf[(3, 4)].symbol(), " ");
        assert_eq!(buf[(2, 3)].symbol(), " ");
        // an offset outside the area paints nothing and does not panic
        c.paint(&mut buf, area, 9, 9);
    }
}
