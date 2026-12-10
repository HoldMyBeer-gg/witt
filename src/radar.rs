//! Weather radar: the latest scan from the nearest NEXRAD station, read
//! from the public Level II archive and reduced to its lowest sweep of
//! reflectivity.

use nexrad_model::data::{MomentValue, Scan, Sweep};

/// Rays in a [`Polar`] sweep, one every half degree.
pub const RAYS: usize = 720;

/// The stored value for a gate with nothing in it.
const NONE: i8 = i8::MIN;

/// One sweep of reflectivity around a radar, in dBZ, as rays and gates.
#[derive(Debug, Clone, PartialEq)]
pub struct Polar {
    /// The station's four letters, for example KATX.
    pub station: String,
    pub lat: f64,
    pub lon: f64,
    /// When the scan began, in seconds since 1970, if known.
    pub taken: Option<i64>,
    /// Distance to the middle of the first gate.
    pub first_km: f32,
    /// Distance from one gate to the next.
    pub gate_km: f32,
    /// Gates along each ray.
    pub gates: usize,
    /// `RAYS` rays of `gates` values, whole dBZ, `NONE` where empty.
    dbz: Vec<i8>,
}

impl Polar {
    /// A sweep with nothing in it.
    pub fn empty(
        station: &str,
        lat: f64,
        lon: f64,
        first_km: f32,
        gate_km: f32,
        gates: usize,
    ) -> Self {
        Self {
            station: station.to_string(),
            lat,
            lon,
            taken: None,
            first_km,
            gate_km,
            gates,
            dbz: vec![NONE; RAYS * gates],
        }
    }

    /// Which ray a bearing falls in. Bearings are degrees clockwise from
    /// north and wrap round.
    fn ray(bearing_deg: f32) -> usize {
        // each ray is a half-degree bin starting at its own bearing.
        // Beams are aimed at quarter degrees, the middle of a bin, so a
        // little wobble does not tip two beams into one bin
        ((bearing_deg.rem_euclid(360.0) * RAYS as f32 / 360.0).floor() as usize) % RAYS
    }

    /// Record `dbz` at a ray and gate. Out of range is ignored.
    pub fn set(&mut self, ray: usize, gate: usize, dbz: f32) {
        if ray < RAYS && gate < self.gates {
            self.dbz[ray * self.gates + gate] = dbz.round().clamp(-100.0, 100.0) as i8;
        }
    }

    /// The reflectivity `range_km` out along `bearing_deg`, if the radar
    /// saw anything there.
    pub fn at(&self, bearing_deg: f32, range_km: f32) -> Option<f32> {
        if self.gates == 0 || self.gate_km <= 0.0 {
            return None;
        }
        let gate = ((range_km - self.first_km) / self.gate_km).round();
        if gate < 0.0 || gate >= self.gates as f32 {
            return None;
        }
        match self.dbz[Self::ray(bearing_deg) * self.gates + gate as usize] {
            NONE => None,
            value => Some(value as f32),
        }
    }

    /// The sweep without its specks: a gate is kept only if at least
    /// three of the eight gates round it also hold an echo. Rain comes in
    /// patches; ground clutter and noise come as lone dots.
    pub fn despeckled(&self) -> Self {
        let mut clean = self.clone();
        let filled = |ray: usize, gate: usize| self.dbz[ray * self.gates + gate] != NONE;
        for ray in 0..RAYS {
            for gate in 0..self.gates {
                if !filled(ray, gate) {
                    continue;
                }
                let mut neighbours = 0;
                for dr in [RAYS - 1, 0, 1] {
                    for dg in [-1i64, 0, 1] {
                        let g = gate as i64 + dg;
                        if (dr == 0 && dg == 0) || g < 0 || g >= self.gates as i64 {
                            continue;
                        }
                        if filled((ray + dr) % RAYS, g as usize) {
                            neighbours += 1;
                        }
                    }
                }
                if neighbours < 3 {
                    clean.dbz[ray * self.gates + gate] = NONE;
                }
            }
        }
        clean
    }

    /// The farthest the sweep reaches.
    pub fn reach_km(&self) -> f32 {
        self.first_km + self.gate_km * self.gates as f32
    }

    /// The strongest echo in the sweep.
    pub fn strongest(&self) -> Option<f32> {
        self.dbz
            .iter()
            .filter(|v| **v != NONE)
            .max()
            .map(|v| *v as f32)
    }

    /// Read one sweep's reflectivity into rays and gates.
    pub fn from_sweep(sweep: &Sweep, station: &str, lat: f64, lon: f64) -> Option<Self> {
        let shape = sweep.radials().iter().find_map(|r| r.reflectivity())?;
        let mut polar = Self::empty(
            station,
            lat,
            lon,
            shape.first_gate_range_km() as f32,
            shape.gate_interval_km() as f32,
            shape.gate_count(),
        );
        let mut sent = vec![false; RAYS];
        for radial in sweep.radials() {
            let Some(moment) = radial.reflectivity() else {
                continue;
            };
            let ray = Self::ray(radial.azimuth_angle_degrees());
            sent[ray] = true;
            for (gate, value) in moment.iter().enumerate() {
                if let MomentValue::Value(dbz) = value {
                    polar.set(ray, gate, dbz);
                }
            }
        }
        // a ray no beam landed in takes its neighbour's: some radars
        // send one beam a degree, not two, and any radar's aim wanders.
        // Left empty, it is a black stripe through the rain. The ray
        // after it comes first: a beam a degree wide lands in the later
        // half of the degree it covers
        let gates = polar.gates;
        for ray in 0..RAYS {
            if sent[ray] {
                continue;
            }
            let (before, after) = ((ray + RAYS - 1) % RAYS, (ray + 1) % RAYS);
            let from = if sent[after] {
                after
            } else if sent[before] {
                before
            } else {
                continue;
            };
            polar
                .dbz
                .copy_within(from * gates..(from + 1) * gates, ray * gates);
        }
        polar.taken = sweep
            .radials()
            .first()
            .map(|r| r.collection_timestamp_millis() / 1000)
            .filter(|secs| *secs > 0);
        Some(polar)
    }

    /// A compact form for keeping a sweep in a file: a line of text with
    /// the numbers, then the values as bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let head = format!(
            "{} {} {} {} {} {} {}\n",
            self.station,
            self.lat,
            self.lon,
            self.taken.unwrap_or(0),
            self.first_km,
            self.gate_km,
            self.gates
        );
        let mut out = head.into_bytes();
        out.extend(self.dbz.iter().map(|v| *v as u8));
        out
    }

    /// Read back what [`Polar::to_bytes`] wrote.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let split = bytes.iter().position(|b| *b == b'\n')?;
        let head = std::str::from_utf8(&bytes[..split]).ok()?;
        let mut parts = head.split(' ');
        let station = parts.next()?;
        let lat = parts.next()?.parse().ok()?;
        let lon = parts.next()?.parse().ok()?;
        let taken: i64 = parts.next()?.parse().ok()?;
        let first_km = parts.next()?.parse().ok()?;
        let gate_km = parts.next()?.parse().ok()?;
        let gates: usize = parts.next()?.parse().ok()?;
        let body = &bytes[split + 1..];
        if body.len() != RAYS * gates {
            return None;
        }
        let mut polar = Self::empty(station, lat, lon, first_km, gate_km, gates);
        polar.taken = (taken > 0).then_some(taken);
        polar.dbz = body.iter().map(|b| *b as i8).collect();
        Some(polar)
    }
}

/// A sweep that went all the way round: its last radial says so. A
/// volume still arriving can end part way round one.
fn finished(sweep: &Sweep) -> bool {
    use nexrad_model::data::RadialStatus::{ElevationEnd, ScanEnd};
    sweep
        .radials()
        .last()
        .is_some_and(|r| matches!(r.radial_status(), ElevationEnd | ScanEnd))
}

/// The sweep to show: the lowest tilt, and of the finished passes at
/// that tilt the one that reaches farthest, the later of two that reach
/// as far.
pub fn pick_sweep(scan: &Scan) -> Option<&Sweep> {
    let reach = |sweep: &Sweep| {
        sweep
            .radials()
            .iter()
            .find_map(|r| r.reflectivity())
            .map(|m| m.gate_count())
            .unwrap_or(0)
    };
    let lowest = scan
        .sweeps()
        .iter()
        .filter(|s| finished(s) && reach(s) > 0)
        .filter_map(|s| s.elevation_angle_degrees())
        .fold(f32::MAX, f32::min);
    scan.sweeps()
        .iter()
        .filter(|s| finished(s))
        .filter(|s| {
            s.elevation_angle_degrees()
                .is_some_and(|e| (e - lowest).abs() < 0.2)
        })
        .max_by_key(|s| reach(s))
}

/// Decode a Level II volume file into its lowest reflectivity sweep.
pub fn decode(bytes: Vec<u8>) -> Result<Polar, String> {
    let file = nexrad_data::volume::File::new(bytes);
    let station = file
        .header()
        .and_then(|h| h.icao_of_radar().map(str::to_string))
        .unwrap_or_default();
    let scan = file
        .scan()
        .map_err(|e| format!("could not read the radar scan: {e}"))?;
    let (lat, lon) = scan
        .site()
        .map(|s| (s.latitude(), s.longitude()))
        .ok_or("the radar scan does not say where the radar is")?;
    let sweep = pick_sweep(&scan).ok_or("the radar scan has no reflectivity")?;
    Polar::from_sweep(sweep, &station, lat, lon).ok_or_else(|| "the radar sweep is empty".into())
}

/// The radar that covers a point, from the weather.gov point lookup.
pub fn station_for(points_json: &str) -> Result<String, String> {
    let root: serde_json::Value = serde_json::from_str(points_json)
        .map_err(|_| "weather.gov sent nonsense for the point".to_string())?;
    if let Some(station) = root
        .pointer("/properties/radarStation")
        .and_then(serde_json::Value::as_str)
    {
        return Ok(station.to_string());
    }
    let why = root
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("no radar is listed for that point");
    Err(why.to_string())
}

const ARCHIVE: &str = "https://unidata-nexrad-level2.s3.amazonaws.com";

/// The address that lists a station's scans for one UTC day.
pub fn list_url(station: &str, (year, month, day): (i32, u32, u32)) -> String {
    format!("{ARCHIVE}/?list-type=2&prefix={year:04}/{month:02}/{day:02}/{station}/&max-keys=1000")
}

/// The newest scan in a listing. Files ending `_MDM` are metadata, not
/// scans.
pub fn latest_key(listing_xml: &str) -> Option<String> {
    listing_xml
        .split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split("</Key>").next())
        .filter(|key| !key.ends_with("_MDM"))
        .max()
        .map(str::to_string)
}

/// The last `n` scans in a listing, oldest first.
pub fn recent_keys(listing_xml: &str, n: usize) -> Vec<String> {
    let mut keys: Vec<&str> = listing_xml
        .split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split("</Key>").next())
        .filter(|key| !key.ends_with("_MDM"))
        .collect();
    keys.sort_unstable();
    let from = keys.len().saturating_sub(n);
    keys[from..].iter().map(|key| key.to_string()).collect()
}

/// Scans already read, by name, so a loop of them costs one download
/// each and a refresh fetches only what is new.
#[derive(Default)]
pub struct Shelf {
    kept: std::sync::Mutex<Vec<(String, Polar)>>,
}

impl Shelf {
    /// How many scans stay on the shelf: a loop and a little over.
    const ROOM: usize = 8;

    /// The scan called `key`: from the shelf, or from `read`, whose
    /// answer is kept unless it failed.
    pub fn get_with(
        &self,
        key: &str,
        read: impl FnOnce(&str) -> Result<Polar, String>,
    ) -> Result<Polar, String> {
        let on_shelf = |kept: &Vec<(String, Polar)>| {
            kept.iter().find(|(k, _)| k == key).map(|(_, p)| p.clone())
        };
        if let Some(polar) = self.kept.lock().ok().and_then(|kept| on_shelf(&kept)) {
            return Ok(polar);
        }
        let polar = read(key)?;
        if let Ok(mut kept) = self.kept.lock() {
            kept.push((key.to_string(), polar.clone()));
            let over = kept.len().saturating_sub(Self::ROOM);
            kept.drain(..over);
        }
        Ok(polar)
    }
}

/// The address of one scan.
pub fn file_url(key: &str) -> String {
    file_url_at(ARCHIVE, key)
}

/// Where a file called `key` is in a public archive.
pub fn file_url_at(archive: &str, key: &str) -> String {
    format!("{archive}/{key}")
}

/// When a scan began, from its name: `.../KATX20261202_143512_V06` is
/// 14:35:12 UTC on the second of December 2026. Seconds since 1970.
pub fn key_time(key: &str) -> Option<i64> {
    let name = key.rsplit('/').next()?;
    let stamp = name.get(4..19)?;
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(4..6)?, num(6..8)?);
    let (h, mi, s) = (num(9..11)?, num(11..13)?, num(13..15)?);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3_600 + mi * 60 + s)
}

/// Days from 1970-01-01 to a date.
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The UTC date for a time in seconds since 1970.
pub fn utc_date(epoch_secs: i64) -> (i32, u32, u32) {
    let z = epoch_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year as i32, month as u32, day as u32)
}

/// How far east and north `to` is from `from`, in km. Both are
/// (latitude, longitude). Good enough over a radar's reach.
pub fn offset_km(from: (f64, f64), to: (f64, f64)) -> (f32, f32) {
    let east = (to.1 - from.1) * 111.32 * from.0.to_radians().cos();
    let north = (to.0 - from.0) * 110.57;
    (east as f32, north as f32)
}

/// Fetch the latest scan from the radar covering a point.
pub fn fetch(lat: f64, lon: f64) -> Result<Polar, String> {
    fetch_recent(lat, lon, 1)?
        .pop()
        .ok_or_else(|| "no recent scans".to_string())
}

/// The last `n` scans from the radar nearest a point, oldest first. The
/// newest must arrive; an older one that fails is left out.
pub fn fetch_recent(lat: f64, lon: f64, n: usize) -> Result<Vec<Polar>, String> {
    static SHELF: std::sync::OnceLock<Shelf> = std::sync::OnceLock::new();
    let shelf = SHELF.get_or_init(Shelf::default);
    // Britain has its own radars, and one picture of all of them
    if let Some(scans) = crate::ukradar::fetch_recent(lat, lon, n)? {
        return Ok(scans);
    }
    let points = crate::weather::get_any(&crate::nws::points_url(lat, lon))?;
    let station = station_for(&points)?;
    // the scan still under way, when the real-time feed has it, is
    // minutes newer than the archive's newest
    if let Ok(scans) = crate::live::fetch_recent(&station, n) {
        return Ok(scans);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // just after midnight UTC the newest scans are still under yesterday
    let mut keys: Vec<String> = Vec::new();
    for day in [now - 86_400, now] {
        if let Ok(listing) = crate::weather::get(&list_url(&station, utc_date(day))) {
            keys.extend(recent_keys(&listing, n.max(1)));
        }
    }
    let from = keys.len().saturating_sub(n.max(1));
    let keys = &keys[from..];
    let (newest, older) = keys
        .split_last()
        .ok_or_else(|| format!("no recent scans from {station}"))?;
    let read = |key: &str| {
        shelf.get_with(key, |key| {
            let mut polar = decode(crate::weather::get_bytes(&file_url(key))?)?;
            if polar.station.is_empty() {
                polar.station = station.clone();
            }
            polar.taken = key_time(key).or(polar.taken);
            Ok(polar)
        })
    };
    let mut scans: Vec<Polar> = older.iter().filter_map(|key| read(key).ok()).collect();
    scans.push(read(newest)?);
    Ok(scans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexrad_model::data::{MomentData, Product, Radial, RadialStatus, VcpNumber};

    const POINTS: &str = include_str!("../tests/fixtures/nws_points_seattle.json");

    #[test]
    fn the_last_scans_in_a_listing_come_oldest_first() {
        let listing = "<Key>2026/12/02/KATX/KATX20261202_010000_V06</Key>\
            <Key>2026/12/02/KATX/KATX20261202_011000_V06</Key>\
            <Key>2026/12/02/KATX/KATX20261202_011000_V06_MDM</Key>\
            <Key>2026/12/02/KATX/KATX20261202_012000_V06</Key>\
            <Key>2026/12/02/KATX/KATX20261202_013000_V06</Key>";
        let keys = recent_keys(listing, 3);
        let times: Vec<&str> = keys.iter().map(|k| &k[k.len() - 10..k.len() - 4]).collect();
        assert_eq!(times, ["011000", "012000", "013000"]);
        // fewer scans than asked for is not an error
        assert_eq!(recent_keys(listing, 9).len(), 4);
        assert_eq!(recent_keys(listing, 1), [latest_key(listing).unwrap()]);
    }

    #[test]
    fn a_scan_already_read_is_not_fetched_again() {
        let shelf = Shelf::default();
        let calls = std::cell::Cell::new(0);
        let read = |key: &str| {
            calls.set(calls.get() + 1);
            Ok(Polar::empty(key, 0.0, 0.0, 2.0, 1.0, 10))
        };
        let first = shelf.get_with("a", read).unwrap();
        let again = shelf.get_with("a", read).unwrap();
        assert_eq!(first, again);
        assert_eq!(calls.get(), 1);
        // a failure is not remembered: the next ask tries again
        assert!(shelf.get_with("b", |_| Err("down".into())).is_err());
        assert!(shelf.get_with("b", read).is_ok());
        // the shelf keeps only the newest few
        for key in ["c", "d", "e", "f", "g", "h", "i", "j", "k"] {
            shelf.get_with(key, read).unwrap();
        }
        let before = calls.get();
        shelf.get_with("a", read).unwrap();
        assert_eq!(
            calls.get(),
            before + 1,
            "the oldest should have been dropped"
        );
    }

    #[test]
    fn a_gate_is_found_by_bearing_and_range() {
        let mut p = Polar::empty("KTST", 40.0, -100.0, 2.0, 0.5, 100);
        p.set(180, 20, 42.4); // ray 180 is due east, gate 20 is 12 km out
        assert_eq!(p.at(90.0, 12.0), Some(42.0));
        assert_eq!(p.at(90.1, 12.1), Some(42.0));
        assert_eq!(p.at(91.0, 12.0), None);
        assert_eq!(p.at(90.0, 20.0), None);
        // nothing before the first gate or past the last
        assert_eq!(p.at(90.0, 0.5), None);
        assert_eq!(p.at(90.0, 500.0), None);
        assert_eq!(p.strongest(), Some(42.0));
        assert!((p.reach_km() - 52.0).abs() < 0.01);
    }

    #[test]
    fn bearings_wrap_round_north() {
        let mut p = Polar::empty("KTST", 40.0, -100.0, 0.0, 1.0, 10);
        // ray 0 is the half degree from north eastward, ray 719 the
        // half degree up to north
        p.set(0, 5, 30.0);
        p.set(719, 5, 20.0);
        assert_eq!(p.at(0.0, 5.0), Some(30.0));
        assert_eq!(p.at(0.4, 5.0), Some(30.0));
        assert_eq!(p.at(360.0, 5.0), Some(30.0));
        assert_eq!(p.at(360.3, 5.0), Some(30.0));
        assert_eq!(p.at(359.9, 5.0), Some(20.0));
        assert_eq!(p.at(-0.1, 5.0), Some(20.0));
    }

    /// A radial at `azimuth` whose gates hold these raw values. With
    /// scale 2 and offset 66, raw 0 is "nothing" and raw 100 is 17 dBZ.
    fn radial(azimuth: f32, elevation: (u8, f32), raw: Vec<u8>) -> Radial {
        let moment = MomentData::builder(Product::Reflectivity, raw)
            .first_gate_range_meters(2125)
            .gate_interval_meters(250)
            .scale(2.0)
            .offset(66.0)
            .build()
            .unwrap();
        Radial::builder(1, azimuth, elevation.0, elevation.1)
            .moment(moment)
            .build()
            .unwrap()
    }

    #[test]
    fn a_sweep_becomes_rays_and_gates() {
        let sweep = Sweep::new(
            1,
            vec![
                radial(90.0, (1, 0.5), vec![0, 100, 166, 0]),
                radial(270.25, (1, 0.5), vec![0, 0, 0, 186]),
            ],
        )
        .unwrap();
        let p = Polar::from_sweep(&sweep, "KTST", 40.0, -100.0).unwrap();
        assert_eq!(p.gates, 4);
        assert!((p.first_km - 2.125).abs() < 1e-4 && (p.gate_km - 0.25).abs() < 1e-4);
        // east: 17 dBZ in the second gate, 50 in the third
        assert_eq!(p.at(90.0, 2.375), Some(17.0));
        assert_eq!(p.at(90.0, 2.625), Some(50.0));
        // a gate below the radar's threshold is empty
        assert_eq!(p.at(90.0, 2.125), None);
        // west: 60 dBZ in the last gate
        assert_eq!(p.at(270.3, 2.875), Some(60.0));
        assert_eq!(p.strongest(), Some(60.0));
    }

    #[test]
    fn a_radar_that_sends_one_beam_a_degree_leaves_no_gaps() {
        let radials = (0..360)
            .map(|deg| radial(deg as f32 + 0.5, (1, 0.5), vec![0, 166, 166, 166]))
            .collect();
        let sweep = Sweep::new(1, radials).unwrap();
        let p = Polar::from_sweep(&sweep, "PACG", 56.85, -135.53).unwrap();
        // every half degree all the way round has rain in it
        for half in 0..720 {
            let bearing = half as f32 * 0.5 + 0.25;
            assert_eq!(
                p.at(bearing, 2.625),
                Some(50.0),
                "nothing at {bearing} degrees"
            );
        }
    }

    #[test]
    fn a_beam_a_degree_wide_fills_its_own_degree() {
        // one beam a degree, and rain in the one aimed at 10.5 only:
        // it covers 10 to 11, not 10.5 to 11.5
        let radials = (0..360)
            .map(|deg| {
                let gates = if deg == 10 {
                    vec![0, 166, 166, 166]
                } else {
                    vec![0, 0, 0, 0]
                };
                radial(deg as f32 + 0.5, (1, 0.5), gates)
            })
            .collect();
        let p =
            Polar::from_sweep(&Sweep::new(1, radials).unwrap(), "PACG", 56.85, -135.53).unwrap();
        assert_eq!(p.at(10.25, 2.625), Some(50.0));
        assert_eq!(p.at(10.75, 2.625), Some(50.0));
        assert_eq!(p.at(11.25, 2.625), None);
        assert_eq!(p.at(9.75, 2.625), None);
    }

    #[test]
    fn a_radar_that_sends_two_beams_a_degree_is_left_as_it_came() {
        // one beam only: its neighbours stay empty
        let sweep = Sweep::new(
            1,
            (0..720)
                .map(|half| {
                    let gates = if half == 180 {
                        vec![0, 166, 166, 166]
                    } else {
                        vec![0, 0, 0, 0]
                    };
                    radial(half as f32 * 0.5 + 0.25, (1, 0.5), gates)
                })
                .collect(),
        )
        .unwrap();
        let p = Polar::from_sweep(&sweep, "KTST", 40.0, -100.0).unwrap();
        assert_eq!(p.at(90.25, 2.625), Some(50.0));
        assert_eq!(p.at(90.75, 2.625), None);
        assert_eq!(p.at(89.75, 2.625), None);
    }

    #[test]
    fn beams_a_little_off_their_marks_still_fill_every_ray() {
        // real radars aim beams at quarter degrees, give or take a
        // twentieth: 0.26, 0.75, 1.24, 1.76...
        let radials = (0..720)
            .map(|half| {
                let wobble = if half % 3 == 0 { 0.04 } else { -0.03 };
                radial(
                    half as f32 * 0.5 + 0.25 + wobble,
                    (1, 0.5),
                    vec![0, 166, 166, 166],
                )
            })
            .collect();
        let sweep = Sweep::new(1, radials).unwrap();
        let p = Polar::from_sweep(&sweep, "PACG", 56.85, -135.53).unwrap();
        for half in 0..720 {
            let bearing = half as f32 * 0.5 + 0.25;
            assert_eq!(
                p.at(bearing, 2.625),
                Some(50.0),
                "nothing at {bearing} degrees"
            );
        }
    }

    /// A sweep of one radial that is also its last, as a finished
    /// sweep's last radial is marked.
    fn finished(number: u8, elevation: f32, raw: Vec<u8>) -> Sweep {
        Sweep::new(number, vec![ending(radial(0.0, (number, elevation), raw))]).unwrap()
    }

    fn ending(r: Radial) -> Radial {
        let moment = r.reflectivity().unwrap().clone();
        Radial::builder(
            1,
            r.azimuth_angle_degrees(),
            r.elevation_number(),
            r.elevation_angle_degrees(),
        )
        .moment(moment)
        .radial_status(RadialStatus::ElevationEnd)
        .build()
        .unwrap()
    }

    #[test]
    fn the_lowest_tilt_with_the_longest_reach_is_shown() {
        let sweeps = vec![
            finished(1, 0.48, vec![100; 8]),
            finished(2, 0.48, vec![100; 4]),
            finished(3, 0.88, vec![100; 12]),
        ];
        let scan = Scan::new(VcpNumber::from(212), None, sweeps);
        assert_eq!(pick_sweep(&scan).unwrap().elevation_number(), 1);
    }

    #[test]
    fn a_sweep_still_being_scanned_is_not_shown() {
        // a volume caught part way round its lowest tilt
        let partial = Sweep::new(
            3,
            vec![
                radial(0.0, (3, 0.48), vec![100; 8]),
                radial(1.0, (3, 0.48), vec![100; 8]),
            ],
        )
        .unwrap();
        let sweeps = vec![
            finished(1, 0.48, vec![100; 8]),
            finished(2, 0.48, vec![100; 4]),
            partial,
        ];
        let scan = Scan::new(VcpNumber::from(212), None, sweeps);
        assert_eq!(pick_sweep(&scan).unwrap().elevation_number(), 1);
        let only_partial = Scan::new(
            VcpNumber::from(212),
            None,
            vec![Sweep::new(1, vec![radial(0.0, (1, 0.48), vec![100; 8])]).unwrap()],
        );
        assert!(pick_sweep(&only_partial).is_none());
    }

    #[test]
    fn of_two_full_passes_at_the_lowest_tilt_the_later_is_shown() {
        // SAILS goes back down to the lowest tilt part way through a volume
        let sweeps = vec![
            finished(1, 0.48, vec![100; 8]),
            finished(2, 1.32, vec![100; 8]),
            finished(3, 0.48, vec![100; 8]),
        ];
        let scan = Scan::new(VcpNumber::from(212), None, sweeps);
        assert_eq!(pick_sweep(&scan).unwrap().elevation_number(), 3);
    }

    #[test]
    fn a_sweep_survives_being_written_and_read_back() {
        let mut p = Polar::empty("KATX", 48.1946, -122.4957, 2.125, 0.5, 30);
        p.taken = Some(1_796_222_112);
        p.set(3, 4, -12.0);
        p.set(719, 29, 63.0);
        assert_eq!(Polar::from_bytes(&p.to_bytes()), Some(p.clone()));
        assert_eq!(Polar::from_bytes(b"junk"), None);
        let mut short = p.to_bytes();
        short.pop();
        assert_eq!(Polar::from_bytes(&short), None);
    }

    #[test]
    fn the_point_lookup_names_the_radar() {
        assert_eq!(station_for(POINTS).unwrap(), "KATX");
        let abroad = r#"{"status":404,"detail":"Unable to provide data for requested point"}"#;
        assert!(station_for(abroad)
            .unwrap_err()
            .contains("Unable to provide"));
    }

    #[test]
    fn the_newest_scan_is_picked_from_a_listing() {
        let xml = "<ListBucketResult><Contents><Key>2026/12/02/KATX/KATX20261202_141740_V06</Key></Contents>\
            <Contents><Key>2026/12/02/KATX/KATX20261202_143512_V06</Key></Contents>\
            <Contents><Key>2026/12/02/KATX/KATX20261202_143512_V06_MDM</Key></Contents>\
            <Contents><Key>2026/12/02/KATX/KATX20261202_142626_V06</Key></Contents></ListBucketResult>";
        assert_eq!(
            latest_key(xml).as_deref(),
            Some("2026/12/02/KATX/KATX20261202_143512_V06")
        );
        assert_eq!(latest_key("<ListBucketResult></ListBucketResult>"), None);
    }

    #[test]
    fn addresses_are_built_for_the_archive() {
        assert_eq!(
            list_url("KATX", (2026, 12, 2)),
            "https://unidata-nexrad-level2.s3.amazonaws.com/?list-type=2&prefix=2026/12/02/KATX/&max-keys=1000"
        );
        assert_eq!(
            file_url("2026/12/02/KATX/KATX20261202_143512_V06"),
            "https://unidata-nexrad-level2.s3.amazonaws.com/2026/12/02/KATX/KATX20261202_143512_V06"
        );
    }

    #[test]
    fn dates_and_scan_times_come_from_the_epoch() {
        assert_eq!(utc_date(0), (1970, 1, 1));
        assert_eq!(utc_date(1_796_147_100), (2026, 12, 1));
        assert_eq!(utc_date(1_796_147_100 + 86_400), (2026, 12, 2));
        assert_eq!(utc_date(951_782_400), (2000, 2, 29));
        // 2026-12-01 17:45:00 UTC
        assert_eq!(
            key_time("2026/12/01/KATX/KATX20261201_174500_V06"),
            Some(1_796_147_100)
        );
        assert_eq!(key_time("nonsense"), None);
    }

    #[test]
    fn a_place_is_so_many_km_east_and_north_of_the_radar() {
        let (east, north) = offset_km((47.0, -122.0), (48.0, -122.0));
        assert!(
            east.abs() < 0.01 && (north - 110.57).abs() < 0.1,
            "{east} {north}"
        );
        let (east, north) = offset_km((47.0, -122.0), (47.0, -121.0));
        assert!(
            (east - 75.9).abs() < 0.5 && north.abs() < 0.01,
            "{east} {north}"
        );
        let (east, _) = offset_km((47.0, -122.0), (47.0, -123.0));
        assert!(east < -75.0);
    }

    #[test]
    fn lone_specks_are_cleared_and_rain_is_kept() {
        let mut p = Polar::empty("KTST", 40.0, -100.0, 0.0, 1.0, 60);
        // a patch of rain, five rays by five gates
        for ray in 100..105 {
            for gate in 20..25 {
                p.set(ray, gate, 30.0);
            }
        }
        // and two specks of clutter on their own
        p.set(400, 3, 25.0);
        p.set(0, 40, 18.0);
        let clean = p.despeckled();
        assert_eq!(clean.at(51.0, 22.0), Some(30.0));
        assert_eq!(clean.at(200.0, 3.0), None);
        assert_eq!(clean.at(0.0, 40.0), None);
        // the patch keeps its middle and its edges
        assert_eq!(clean.at(50.0, 20.0), Some(30.0));
        assert_eq!(clean.at(52.0, 24.0), Some(30.0));
        // the original is untouched
        assert_eq!(p.at(200.0, 3.0), Some(25.0));
    }
}
