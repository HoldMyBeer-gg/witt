//! Outlines of the US states, the Canadian provinces, Mexico and the
//! British Isles with the coasts facing them, for drawing under a radar
//! picture. The data is Natural Earth at 1:50m,
//! which is in the public domain; `tools/make_outlines.py` packs it.

use std::sync::OnceLock;

static PACKED: &[u8] = include_bytes!("../assets/outlines.bin");

/// One closed or open line on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    /// Points as (latitude, longitude) in degrees.
    pub points: Vec<(f32, f32)>,
    /// The box round them: south, west, north, east.
    pub bounds: (f32, f32, f32, f32),
}

/// Unpack rings: a little-endian u16 count, then that many points as
/// i16 latitude and i16 longitude in hundredths of a degree.
pub fn unpack(bytes: &[u8]) -> Vec<Ring> {
    let mut rings = Vec::new();
    let mut at = 0;
    while at + 2 <= bytes.len() {
        let count = u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
        at += 2;
        if at + count * 4 > bytes.len() {
            break;
        }
        let mut points = Vec::with_capacity(count);
        let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for i in 0..count {
            let p = &bytes[at + i * 4..at + i * 4 + 4];
            let lat = i16::from_le_bytes([p[0], p[1]]) as f32 / 100.0;
            let lon = i16::from_le_bytes([p[2], p[3]]) as f32 / 100.0;
            bounds = (
                bounds.0.min(lat),
                bounds.1.min(lon),
                bounds.2.max(lat),
                bounds.3.max(lon),
            );
            points.push((lat, lon));
        }
        at += count * 4;
        rings.push(Ring { points, bounds });
    }
    rings
}

/// The outlines, unpacked the first time they are asked for.
pub fn outlines() -> &'static [Ring] {
    static RINGS: OnceLock<Vec<Ring>> = OnceLock::new();
    RINGS.get_or_init(|| unpack(PACKED))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nearest_km(lat: f32, lon: f32) -> f32 {
        outlines()
            .iter()
            .flat_map(|r| r.points.iter())
            .map(|&(la, lo)| {
                let north = (la - lat) * 110.57;
                let east = (lo - lon) * 111.32 * lat.to_radians().cos();
                (north * north + east * east).sqrt()
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn the_packed_outlines_unpack() {
        let rings = outlines();
        assert!(rings.len() > 100, "{}", rings.len());
        let points: usize = rings.iter().map(|r| r.points.len()).sum();
        assert!(points > 10_000, "{points}");
        for ring in rings {
            assert!(ring.points.len() >= 2);
            let (south, west, north, east) = ring.bounds;
            assert!(south <= north && west <= east);
            assert!((-90.0..=90.0).contains(&south) && (-180.0..=180.0).contains(&west));
        }
    }

    #[test]
    fn well_known_shores_and_borders_are_on_the_map() {
        // Puget Sound by Seattle, Biscayne Bay by Miami, the south shore of
        // Lake Erie by Buffalo, and the Four Corners
        for (name, lat, lon) in [
            ("Seattle", 47.60, -122.34),
            ("Miami", 25.77, -80.19),
            ("Buffalo", 42.88, -78.88),
            ("Four Corners", 37.0, -109.05),
            ("Tijuana border", 32.53, -117.12),
            ("Vancouver", 49.28, -123.12),
        ] {
            let km = nearest_km(lat, lon);
            assert!(km < 25.0, "{name} is {km:.0} km from any outline");
        }
        // and the middle of the Pacific is not
        assert!(nearest_km(35.0, -150.0) > 500.0);
    }

    #[test]
    fn a_short_or_broken_file_gives_what_it_can() {
        assert!(unpack(&[]).is_empty());
        // one ring of two points, then a count with no points behind it
        let mut bytes = vec![2, 0];
        bytes.extend(4760i16.to_le_bytes());
        bytes.extend((-12234i16).to_le_bytes());
        bytes.extend(4770i16.to_le_bytes());
        bytes.extend((-12230i16).to_le_bytes());
        bytes.extend([9, 0, 1, 2]);
        let rings = unpack(&bytes);
        assert_eq!(rings.len(), 1);
        assert_eq!(rings[0].points, vec![(47.6, -122.34), (47.7, -122.3)]);
        assert_eq!(rings[0].bounds, (47.6, -122.34, 47.7, -122.3));
    }
}
