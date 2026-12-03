//! Rain radar for the United Kingdom: the Met Office's composite of all
//! its radars, one small file for the whole country every few minutes.
//!
//! Contains public sector information licensed under CC BY-SA 4.0,
//! British Crown copyright, the Met Office.

use crate::radar::Polar;

/// What the radar screen calls the source, which is also its credit.
pub const STATION: &str = "Met Office";

const ARCHIVE: &str = "https://met-office-radar-obs-data.s3.eu-west-2.amazonaws.com";

/// How far from the place a picture reaches, in km.
const REACH_KM: usize = 500;

/// The composite's frame: the west and north edges in National Grid
/// metres, and its size in cells of one km.
const FRAME: (f64, f64, usize, usize) = (-405_000.0, 1_550_000.0, 1725, 2175);

/// Where a latitude and longitude fall on the British National Grid, in
/// metres east and north. The grid is drawn on the Airy ellipsoid and
/// the position is taken as it comes, which is within about 120 m: a
/// fraction of one radar cell.
pub fn national_grid(lat: f64, lon: f64) -> (f64, f64) {
    // the Ordnance Survey's transverse Mercator, as the composite's own
    // header gives it: Airy 1830, true origin 49 N 2 W
    const A: f64 = 6_377_563.396;
    const B: f64 = 6_356_256.909;
    const SCALE: f64 = 0.999_601;
    const EAST_0: f64 = 400_000.0;
    const NORTH_0: f64 = -100_000.0;
    let (lat_0, lon_0) = (49.0_f64.to_radians(), (-2.0_f64).to_radians());
    let (lat, lon) = (lat.to_radians(), lon.to_radians());
    let e2 = 1.0 - (B * B) / (A * A);
    let n = (A - B) / (A + B);
    let (sin, cos, tan) = (lat.sin(), lat.cos(), lat.tan());
    let nu = A * SCALE / (1.0 - e2 * sin * sin).sqrt();
    let rho = A * SCALE * (1.0 - e2) / (1.0 - e2 * sin * sin).powf(1.5);
    let eta2 = nu / rho - 1.0;
    let (d, sum) = (lat - lat_0, lat + lat_0);
    let arc = B
        * SCALE
        * ((1.0 + n + 1.25 * n.powi(2) + 1.25 * n.powi(3)) * d
            - (3.0 * n + 3.0 * n.powi(2) + 2.625 * n.powi(3)) * d.sin() * sum.cos()
            + (1.875 * n.powi(2) + 1.875 * n.powi(3)) * (2.0 * d).sin() * (2.0 * sum).cos()
            - 35.0 / 24.0 * n.powi(3) * (3.0 * d).sin() * (3.0 * sum).cos());
    let (t2, t4) = (tan * tan, tan.powi(4));
    let north = [
        arc + NORTH_0,
        nu / 2.0 * sin * cos,
        nu / 24.0 * sin * cos.powi(3) * (5.0 - t2 + 9.0 * eta2),
        nu / 720.0 * sin * cos.powi(5) * (61.0 - 58.0 * t2 + t4),
    ];
    let east = [
        nu * cos,
        nu / 6.0 * cos.powi(3) * (nu / rho - t2),
        nu / 120.0 * cos.powi(5) * (5.0 - 18.0 * t2 + t4 + 14.0 * eta2 - 58.0 * t2 * eta2),
    ];
    let l = lon - lon_0;
    (
        EAST_0 + east[0] * l + east[1] * l.powi(3) + east[2] * l.powi(5),
        north[0] + north[1] * l.powi(2) + north[2] * l.powi(4) + north[3] * l.powi(6),
    )
}

/// The reflectivity a rain rate in mm an hour stands for, by the
/// Marshall-Palmer rule the Met Office made the rate with. Dry is None.
pub fn rate_dbz(rate: f32) -> Option<f32> {
    (rate > 0.0).then(|| 10.0 * (200.0 * rate.powf(1.6)).log10())
}

/// One composite: rain rates in mm an hour on a grid of square cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    /// The west and north edges, in National Grid metres.
    pub west: f64,
    pub north: f64,
    /// The side of a cell in metres.
    pub cell: f64,
    /// Rows from the north, each from the west. Below zero is "no radar
    /// reaches here".
    pub rate: Vec<f32>,
}

impl Grid {
    /// Read a composite file.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let bad = |what: &str| format!("the Met Office radar file has no {what}");
        let file = hdf5_reader::Hdf5File::from_bytes(bytes)
            .map_err(|_| "the Met Office sent something that is not a radar file".to_string())?;
        let data = file
            .dataset("/dataset1/data1/data")
            .map_err(|_| bad("rain in it"))?;
        let &[h, w] = data.shape() else {
            return Err(bad("flat grid"));
        };
        let (w, h) = (w as usize, h as usize);
        let mut rate = vec![0.0_f32; w * h];
        data.read_into(&mut rate).map_err(|_| bad("rain rates"))?;
        let place = file.group("/where").map_err(|_| bad("frame"))?;
        let number = |name: &str| {
            place
                .attribute(name)
                .and_then(|a| a.read_as_f64())
                .map_err(|_| bad(name))
        };
        let cell = number("xscale")?;
        if cell.is_nan() || cell <= 0.0 {
            return Err(bad("cell size"));
        }
        // the corner comes as a latitude and longitude; cells sit on
        // whole steps of the grid
        let (east, north) = national_grid(number("UL_lat")?, number("UL_lon")?);
        Ok(Self {
            w,
            h,
            west: (east / cell).round() * cell,
            north: (north / cell).round() * cell,
            cell,
            rate,
        })
    }

    /// The rain rate at a place. None where no radar reaches.
    pub fn rate_at(&self, lat: f64, lon: f64) -> Option<f32> {
        let (east, north) = national_grid(lat, lon);
        let col = ((east - self.west) / self.cell).floor();
        let row = ((self.north - north) / self.cell).floor();
        if col < 0.0 || row < 0.0 || col >= self.w as f64 || row >= self.h as f64 {
            return None;
        }
        let rate = *self.rate.get(row as usize * self.w + col as usize)?;
        (rate >= 0.0).then_some(rate)
    }

    /// The rain round a place as a sweep from a radar standing there,
    /// so it is drawn like any other.
    pub fn round(&self, lat: f64, lon: f64) -> Polar {
        let mut polar = Polar::empty(STATION, lat, lon, 0.5, 1.0, REACH_KM);
        // the map is drawn with true north up, by the same rule of
        // thumb as `radar::offset_km`, so each gate is found by its
        // latitude and longitude and not by the grid's own north
        let km_east = 111.32 * lat.to_radians().cos().abs().max(0.01);
        for ray in 0..crate::radar::RAYS {
            let bearing = ((ray as f64 + 0.5) * 360.0 / crate::radar::RAYS as f64).to_radians();
            let (sin, cos) = bearing.sin_cos();
            for gate in 0..REACH_KM {
                let range = 0.5 + gate as f64;
                let at = (lat + range * cos / 110.57, lon + range * sin / km_east);
                if let Some(dbz) = self.rate_at(at.0, at.1).and_then(rate_dbz) {
                    polar.set(ray, gate, dbz);
                }
            }
        }
        polar
    }
}

/// True when a place is inside the composite's frame. Much of the frame
/// is sea and other countries, which only a composite itself can tell.
pub fn in_frame(lat: f64, lon: f64) -> bool {
    // the projection is only good near Britain: far away is out
    if !(40.0..=66.0).contains(&lat) || !(-25.0..=20.0).contains(&lon) {
        return false;
    }
    let (east, north) = national_grid(lat, lon);
    let (west, top, w, h) = FRAME;
    (west..west + w as f64 * 1000.0).contains(&east)
        && (top - h as f64 * 1000.0..top).contains(&north)
}

/// Where the composites of one day are listed.
pub fn list_url((year, month, day): (i32, u32, u32)) -> String {
    format!("{ARCHIVE}/?list-type=2&prefix=radar/{year:04}/{month:02}/{day:02}/&max-keys=1000")
}

/// When a composite is for, from its name. Seconds since 1970.
pub fn key_time(key: &str) -> Option<i64> {
    let stamp = key.rsplit('/').next()?.get(0..12)?;
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (y, mo, d, h, mi) = (
        num(0..4)?,
        num(4..6)?,
        num(6..8)?,
        num(8..10)?,
        num(10..12)?,
    );
    Some(crate::radar::days_from_civil(y, mo, d) * 86_400 + h * 3_600 + mi * 60)
}

/// Places a composite has shown to be beyond the radars, so the next
/// refresh does not download one to learn it again.
#[derive(Default)]
pub struct Outside {
    known: std::sync::Mutex<Vec<((i64, i64), std::time::Instant)>>,
}

impl Outside {
    /// A radar that is only down comes back, so the answer is good for
    /// an hour.
    const GOOD_FOR: std::time::Duration = std::time::Duration::from_secs(3600);

    fn key(place: (f64, f64)) -> (i64, i64) {
        (
            (place.0 * 100.0).round() as i64,
            (place.1 * 100.0).round() as i64,
        )
    }

    /// True when `place` was found outside within the last hour.
    pub fn knows(&self, place: (f64, f64), now: std::time::Instant) -> bool {
        let key = Self::key(place);
        self.known.lock().is_ok_and(|known| {
            known.iter().any(|(k, when)| {
                *k == key && now.saturating_duration_since(*when) <= Self::GOOD_FOR
            })
        })
    }

    /// Remember that `place` is outside.
    pub fn note(&self, place: (f64, f64), now: std::time::Instant) {
        let key = Self::key(place);
        if let Ok(mut known) = self.known.lock() {
            known.retain(|(k, _)| *k != key);
            known.push((key, now));
            let over = known.len().saturating_sub(64);
            known.drain(..over);
        }
    }
}

/// The last `n` composites round a place, oldest first, each as a sweep
/// from a radar standing there. None when the place is outside what the
/// Met Office's radars reach, which is no fault.
pub fn fetch_recent(lat: f64, lon: f64, n: usize) -> Result<Option<Vec<Polar>>, String> {
    const OUTSIDE: &str = "outside";
    static SHELF: std::sync::OnceLock<crate::radar::Shelf> = std::sync::OnceLock::new();
    static BEYOND: std::sync::OnceLock<Outside> = std::sync::OnceLock::new();
    let beyond = BEYOND.get_or_init(Default::default);
    if !in_frame(lat, lon) || beyond.knows((lat, lon), std::time::Instant::now()) {
        return Ok(None);
    }
    let shelf = SHELF.get_or_init(Default::default);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // just after midnight UTC the newest composites are under yesterday
    let mut keys: Vec<String> = Vec::new();
    for day in [now - 86_400, now] {
        if let Ok(listing) = crate::weather::get(&list_url(crate::radar::utc_date(day))) {
            let composites: String = listing
                .split("<Key>")
                .filter(|rest| {
                    rest.split("</Key>")
                        .next()
                        .is_some_and(|k| k.ends_with(".h5"))
                })
                .map(|rest| format!("<Key>{rest}"))
                .collect();
            keys.extend(crate::radar::recent_keys(&composites, n.max(1)));
        }
    }
    let from = keys.len().saturating_sub(n.max(1));
    let Some((newest, older)) = keys[from..].split_last() else {
        return Err("no recent radar from the Met Office".to_string());
    };
    let read = |key: &String| {
        // a sweep is cut for one place, so it is kept under both names
        let name = format!("{key}@{:.3},{:.3}", lat, lon);
        shelf.get_with(&name, |_| {
            let bytes = crate::weather::get_bytes(&crate::radar::file_url_at(ARCHIVE, key))?;
            let grid = Grid::from_bytes(&bytes)?;
            if grid.rate_at(lat, lon).is_none() {
                return Err(OUTSIDE.to_string());
            }
            let mut polar = grid.round(lat, lon);
            polar.taken = key_time(key);
            Ok(polar)
        })
    };
    let last = match read(newest) {
        Ok(polar) => polar,
        Err(why) if why == OUTSIDE => {
            beyond.note((lat, lon), std::time::Instant::now());
            return Ok(None);
        }
        Err(why) => return Err(why),
    };
    let mut scans: Vec<Polar> = older.iter().filter_map(|key| read(key).ok()).collect();
    scans.push(last);
    Ok(Some(scans))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_land_on_the_national_grid() {
        // the false origin, and the Ordnance Survey's own worked example
        let (e, n) = national_grid(49.0, -2.0);
        assert!(
            (e - 400_000.0).abs() < 1.0 && (n + 100_000.0).abs() < 1.0,
            "{e} {n}"
        );
        let (e, n) = national_grid(52.657_570_3, 1.717_921_6);
        assert!(
            (e - 651_409.9).abs() < 5.0 && (n - 313_177.3).abs() < 5.0,
            "{e} {n}"
        );
        // the corner the Met Office gives for its frame
        let (e, n) = national_grid(62.920_716_959_624_83, -17.973_932_221_553_792);
        assert!(
            (e - FRAME.0).abs() < 20.0 && (n - FRAME.1).abs() < 20.0,
            "{e} {n}"
        );
    }

    #[test]
    fn rain_rates_become_reflectivity() {
        assert_eq!(rate_dbz(0.0), None);
        assert_eq!(rate_dbz(-1.0), None);
        // 200 * 1^1.6 is 23 dBZ
        assert!((rate_dbz(1.0).unwrap() - 23.01).abs() < 0.01);
        // heavy rain, 50 mm an hour
        assert!((rate_dbz(50.0).unwrap() - 50.2).abs() < 0.1);
    }

    /// A frame of dry cells 400 km square whose north west corner is
    /// 200 km west and north of London.
    fn round_london() -> (Grid, (f64, f64)) {
        let london = (51.5074, -0.1278);
        let (e, n) = national_grid(london.0, london.1);
        let west = ((e / 1000.0).floor() - 200.0) * 1000.0;
        let north = ((n / 1000.0).floor() + 200.0) * 1000.0;
        let grid = Grid {
            w: 400,
            h: 400,
            west,
            north,
            cell: 1000.0,
            rate: vec![0.0; 400 * 400],
        };
        (grid, london)
    }

    #[test]
    fn a_grid_answers_for_a_place() {
        let (mut grid, london) = round_london();
        assert_eq!(grid.rate_at(london.0, london.1), Some(0.0));
        // London's own cell is column 200, row 199
        grid.rate[199 * 400 + 200] = 4.0;
        assert_eq!(grid.rate_at(london.0, london.1), Some(4.0));
        // no radar reaches a cell below zero, and none reaches Honolulu
        grid.rate[199 * 400 + 200] = -1.0;
        assert_eq!(grid.rate_at(london.0, london.1), None);
        assert_eq!(grid.rate_at(21.3, -157.86), None);
    }

    #[test]
    fn rain_north_of_a_place_is_north_on_its_sweep() {
        let (mut grid, london) = round_london();
        // a block of rain 5 km square, 50 km north on the grid
        for row in 147..152 {
            for col in 198..203 {
                grid.rate[row * 400 + col] = 1.0;
            }
        }
        let polar = grid.round(london.0, london.1);
        assert_eq!(polar.station, STATION);
        assert_eq!((polar.lat, polar.lon), london);
        // grid north at London is within a degree and a half of true north
        let found = (-6..=6).any(|half| polar.at(half as f32 * 0.5, 50.0) == Some(23.0));
        assert!(found);
        assert_eq!(polar.at(180.0, 50.0), None);
        assert_eq!(polar.at(90.0, 50.0), None);
        assert_eq!(polar.at(0.0, 20.0), None);
        // beyond the grid there is nothing, and no panic
        assert_eq!(polar.at(45.0, 450.0), None);
    }

    #[test]
    fn a_place_found_outside_is_remembered_for_a_while() {
        let outside = Outside::default();
        let t0 = std::time::Instant::now();
        assert!(!outside.knows((48.8534, 2.3488), t0));
        outside.note((48.8534, 2.3488), t0);
        assert!(outside.knows((48.8534, 2.3488), t0));
        assert!(outside.knows((48.8534, 2.3488), t0 + std::time::Duration::from_secs(600)));
        // another place is another matter
        assert!(!outside.knows((51.5074, -0.1278), t0));
        // and a radar that was only down comes back: ask again in an hour
        assert!(!outside.knows((48.8534, 2.3488), t0 + std::time::Duration::from_secs(3601)));
    }

    #[test]
    fn the_frame_holds_britain_and_not_america() {
        assert!(in_frame(51.5074, -0.1278));
        assert!(in_frame(60.15, -1.15));
        assert!(!in_frame(47.6, -122.3));
        assert!(!in_frame(21.3, -157.86));
        assert!(!in_frame(-33.87, 151.2));
    }

    #[test]
    fn composites_are_listed_by_day_and_timed_by_name() {
        assert_eq!(
            list_url((2026, 12, 3)),
            format!("{ARCHIVE}/?list-type=2&prefix=radar/2026/12/03/&max-keys=1000")
        );
        let key = "radar/2026/12/03/202612031500_ODIM_ng_radar_rainrate_composite_1km_UK.h5";
        // 15:00 UTC on the third of December 2026
        assert_eq!(key_time(key), Some(1_796_310_000));
        assert_eq!(key_time("radar/2026/12/03/index.html"), None);
    }

    /// A composite file four cells by three in the Met Office's layout.
    fn file(xscale: f64) -> Vec<u8> {
        use hdf5_writer::{
            AttributeBuilder, DatasetBuilder, Hdf5Builder, Hdf5Writer, WriteOptions,
        };
        let rates: [f32; 12] = [-1.0, 0.0, 0.0, 0.0, 0.0, 2.5, 0.0, 0.0, 0.0, 0.0, 0.0, 8.0];
        let plan = Hdf5Builder::new()
            .dataset(DatasetBuilder::typed_data("dataset1/data1/data", vec![3, 4], &rates).unwrap())
            .group_attribute(
                "where",
                AttributeBuilder::scalar("UL_lat", 62.920_716_959_624_83_f64).unwrap(),
            )
            .group_attribute(
                "where",
                AttributeBuilder::scalar("UL_lon", -17.973_932_221_553_792_f64).unwrap(),
            )
            .group_attribute("where", AttributeBuilder::scalar("xscale", xscale).unwrap())
            .into_plan()
            .unwrap();
        Hdf5Writer::new(std::io::Cursor::new(Vec::new()), WriteOptions::default())
            .finish(plan)
            .unwrap()
            .into_inner()
    }

    #[test]
    fn a_composite_file_is_read() {
        let grid = Grid::from_bytes(&file(1000.0)).unwrap();
        assert_eq!((grid.w, grid.h, grid.cell), (4, 3, 1000.0));
        assert_eq!((grid.west, grid.north), (FRAME.0, FRAME.1));
        assert_eq!(grid.rate[0], -1.0);
        assert_eq!(grid.rate[5], 2.5);
        assert_eq!(grid.rate[11], 8.0);
        assert!(Grid::from_bytes(b"not a radar file").is_err());
    }
}
