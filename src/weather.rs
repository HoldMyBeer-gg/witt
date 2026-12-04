//! Forecast model, wttr.in JSON parsing, and the fetch call.

/// Conditions right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Now {
    pub temp_f: i32,
    pub feels_f: i32,
    pub desc: String,
    pub humidity: u32,
    pub wind_mph: u32,
    pub wind_dir: String,
    pub code: u32,
    pub more: More,
}

/// Readings that only some sources send. What is missing is left out
/// of the screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct More {
    /// Pressure in millibars.
    pub pressure_mb: Option<u32>,
    /// UV index.
    pub uv: Option<u32>,
    pub visibility_mi: Option<u32>,
    /// How much of the sky is cloud, in percent.
    pub cloud_pct: Option<u32>,
}

/// One three-hour slot of a day.
#[derive(Debug, Clone, PartialEq)]
pub struct Hour {
    /// Hour of day, 0 to 23.
    pub hour: u32,
    pub temp_f: i32,
    pub rain_pct: u32,
    pub desc: String,
    pub code: u32,
}

/// One forecast day.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    /// ISO date, for example 2026-11-30.
    pub date: String,
    pub max_f: i32,
    pub min_f: i32,
    pub sunrise: String,
    pub sunset: String,
    pub hours: Vec<Hour>,
}

/// A parsed forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub place: String,
    pub now: Now,
    pub days: Vec<Day>,
    /// Rough local time of the observation, in minutes after midnight,
    /// worked out from the longitude.
    pub local_minute: Option<u32>,
    /// Minutes to add to UTC for the time on the wall there. Exact when
    /// the source says; otherwise worked out from the longitude.
    pub utc_offset_min: Option<i32>,
    /// Latitude and longitude of the place, if known.
    pub coords: Option<(f64, f64)>,
    /// Which service the forecast came from.
    pub source: String,
}

/// Broad kind of weather, used to pick art and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sun,
    PartCloud,
    Cloud,
    Fog,
    Rain,
    Snow,
    Thunder,
}

/// The wttr.in location string for what the user typed.
///
/// A bare five-digit number gets `,US` added: without it wttr.in matches
/// some other place that shares the number.
pub fn query_for(place: &str) -> String {
    let place = place.trim();
    if place.len() == 5 && place.bytes().all(|b| b.is_ascii_digit()) {
        return format!("{place},US");
    }
    // a comma parts a town from its region, and is safe in a path
    crate::geo::encoded(place).replace("%2C", ",")
}

/// The JSON forecast URL for what the user typed.
pub fn url_for(place: &str) -> String {
    format!("https://wttr.in/{}?format=j1", query_for(place))
}

use serde_json::Value;

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("forecast is missing {key}"))
}

fn number<T: std::str::FromStr>(v: &Value, key: &str) -> Result<T, String> {
    text(v, key)?
        .trim()
        .parse()
        .map_err(|_| format!("forecast has a bad {key}"))
}

/// wttr.in wraps some strings as `[{"value": "..."}]`.
fn wrapped<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(|a| a.get(0))
        .and_then(|o| o.get("value"))
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or_else(|| format!("forecast is missing {key}"))
}

fn first<'a>(v: &'a Value, key: &str) -> Result<&'a Value, String> {
    v.get(key)
        .and_then(|a| a.get(0))
        .ok_or_else(|| format!("forecast is missing {key}"))
}

/// Parse a wttr.in `format=j1` body.
pub fn parse(json: &str) -> Result<Report, String> {
    let root: Value = serde_json::from_str(json).map_err(|_| {
        let line = json.lines().next().unwrap_or("").trim();
        if line.is_empty() {
            "the weather service sent nothing back".to_string()
        } else {
            line.chars().take(80).collect()
        }
    })?;

    let area = first(&root, "nearest_area")?;
    let name = wrapped(area, "areaName")?;
    let region = wrapped(area, "region").unwrap_or("");
    let place = if region.is_empty() || region == name {
        name.to_string()
    } else {
        format!("{name}, {region}")
    };

    let cur = first(&root, "current_condition")?;
    let now = Now {
        temp_f: number(cur, "temp_F")?,
        feels_f: number(cur, "FeelsLikeF")?,
        desc: wrapped(cur, "weatherDesc")?.to_string(),
        humidity: number(cur, "humidity")?,
        wind_mph: number(cur, "windspeedMiles")?,
        wind_dir: text(cur, "winddir16Point")?.to_string(),
        code: number(cur, "weatherCode")?,
        more: More {
            pressure_mb: number(cur, "pressure").ok(),
            uv: number(cur, "uvIndex").ok(),
            visibility_mi: number(cur, "visibilityMiles").ok(),
            cloud_pct: number(cur, "cloudcover").ok(),
        },
    };

    let mut days = Vec::new();
    let list = root
        .get("weather")
        .and_then(Value::as_array)
        .ok_or("forecast is missing weather")?;
    for d in list {
        let astro = first(d, "astronomy")?;
        let mut hours = Vec::new();
        let slots = d
            .get("hourly")
            .and_then(Value::as_array)
            .ok_or("forecast is missing hourly")?;
        for h in slots {
            // "time" is 0, 300, 600 ... 2100
            let time: u32 = number(h, "time")?;
            hours.push(Hour {
                hour: time / 100,
                temp_f: number(h, "tempF")?,
                rain_pct: number(h, "chanceofrain")?,
                desc: wrapped(h, "weatherDesc")?.to_string(),
                code: number(h, "weatherCode")?,
            });
        }
        days.push(Day {
            date: text(d, "date")?.to_string(),
            max_f: number(d, "maxtempF")?,
            min_f: number(d, "mintempF")?,
            sunrise: text(astro, "sunrise")?.to_string(),
            sunset: text(astro, "sunset")?.to_string(),
            hours,
        });
    }

    Ok(Report {
        place,
        now,
        days,
        local_minute: local_minute(cur, area),
        utc_offset_min: solar_offset(area),
        coords: number::<f64>(area, "latitude")
            .ok()
            .zip(number::<f64>(area, "longitude").ok()),
        source: WTTR.to_string(),
    })
}

/// "07:36 AM" to minutes after midnight.
pub fn clock_minutes(s: &str) -> Option<u32> {
    let mut parts = s.split_whitespace();
    let (h, m) = parts.next()?.split_once(':')?;
    let half = parts.next()?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    if h == 0 || h > 12 || m > 59 {
        return None;
    }
    match half {
        "AM" => Some(h % 12 * 60 + m),
        "PM" => Some((h % 12 + 12) * 60 + m),
        _ => None,
    }
}

/// The observation time is UTC; four minutes of clock per degree of
/// longitude moves it to rough local time, with no time zone table.
fn local_minute(cur: &Value, area: &Value) -> Option<u32> {
    let utc = clock_minutes(text(cur, "observation_time").ok()?)? as i64;
    Some((utc + solar_offset(area)? as i64).rem_euclid(1440) as u32)
}

/// The sun's lead on UTC at a place, four minutes for each degree east.
fn solar_offset(area: &Value) -> Option<i32> {
    let lon: f64 = number(area, "longitude").ok()?;
    Some((lon * 4.0).round() as i32)
}

/// Minutes after midnight UTC for a time in seconds since 1970.
pub fn utc_minute_of(epoch_secs: i64) -> u32 {
    (epoch_secs.rem_euclid(86_400) / 60) as u32
}

/// Minutes after midnight UTC right now.
pub fn utc_minute_now() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| utc_minute_of(d.as_secs() as i64))
        .unwrap_or(0)
}

/// Weekday name for an ISO date, for example "Mon".
pub fn weekday(date: &str) -> Option<&'static str> {
    let mut parts = date.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: usize = parts.next()?.parse().ok()?;
    let d: i32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Sakamoto's method
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + d).rem_euclid(7);
    Some(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize])
}

/// Clock label for an hour of day, for example "3pm".
pub fn hour_label(hour: u32) -> String {
    let half = if hour % 24 < 12 { "am" } else { "pm" };
    let h = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}{half}")
}

/// Map a WorldWeatherOnline condition code to a kind.
pub fn kind_for(code: u32) -> Kind {
    match code {
        113 => Kind::Sun,
        116 => Kind::PartCloud,
        143 | 248 | 260 => Kind::Fog,
        200 | 386 | 389 | 392 | 395 => Kind::Thunder,
        179 | 182 | 227 | 230 | 317 | 320 | 323 | 326 | 329 | 332 | 335 | 338 | 350 | 362 | 365
        | 368 | 371 | 374 | 377 => Kind::Snow,
        176 | 185 | 263 | 266 | 281 | 284 | 293 | 296 | 299 | 302 | 305 | 308 | 311 | 314 | 353
        | 356 | 359 => Kind::Rain,
        _ => Kind::Cloud,
    }
}

/// How hard it is coming down for a condition code: about 0.5 for
/// light, 1.0 for moderate, 1.6 for heavy.
pub fn heaviness(code: u32) -> f32 {
    match code {
        230 | 305 | 308 | 314 | 335 | 338 | 359 | 371 | 377 | 389 | 395 => 1.6,
        176 | 179 | 182 | 185 | 263 | 266 | 281 | 293 | 296 | 311 | 317 | 323 | 326 | 353 | 362
        | 368 | 374 | 386 | 392 => 0.5,
        _ => 1.0,
    }
}

/// The compass bearing, in degrees clockwise from north, of a point
/// such as "SSW".
pub fn bearing(dir: &str) -> Option<f32> {
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    let dir = dir.trim().to_uppercase();
    POINTS
        .iter()
        .position(|p| *p == dir)
        .map(|i| i as f32 * 22.5)
}

/// The dewpoint for a temperature and relative humidity, by the Magnus
/// formula.
pub fn dewpoint_f(temp_f: i32, humidity: u32) -> i32 {
    let c = (temp_f as f64 - 32.0) / 1.8;
    let rh = (humidity.clamp(1, 100) as f64) / 100.0;
    let gamma = rh.ln() + 17.625 * c / (243.04 + c);
    let dew_c = 243.04 * gamma / (17.625 - gamma);
    (dew_c * 1.8 + 32.0).round() as i32
}

/// A word for a wind speed.
pub fn wind_word(mph: u32) -> &'static str {
    match mph {
        0 => "Calm",
        1..=7 => "Light",
        8..=19 => "Breezy",
        20..=34 => "Windy",
        _ => "Strong",
    }
}

/// Millibars as inches of mercury, to two places.
pub fn pressure_inhg(mb: u32) -> String {
    format!("{:.2}", mb as f32 * 0.02953)
}

/// The units the figures are shown in. The forecast is kept in the
/// units it arrives in; these turn a figure as it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    /// Fahrenheit, miles an hour, inches of mercury, miles.
    #[default]
    Imperial,
    /// As in Britain: Celsius and hectopascals, with miles kept.
    Uk,
    /// Celsius, kilometres an hour, hectopascals, kilometres.
    Metric,
}

impl Units {
    /// Every kind, in the order Ctrl+U goes round them.
    pub const ALL: [Units; 3] = [Units::Imperial, Units::Uk, Units::Metric];

    /// The kind after this one, round to the first again.
    pub fn next(self) -> Units {
        let at = Units::ALL.iter().position(|u| *u == self).unwrap_or(0);
        Units::ALL[(at + 1) % Units::ALL.len()]
    }

    /// The word this kind is kept under in a file.
    pub fn name(self) -> &'static str {
        match self {
            Units::Imperial => "us",
            Units::Uk => "uk",
            Units::Metric => "metric",
        }
    }

    /// The kind a kept word stands for.
    pub fn named(word: &str) -> Option<Units> {
        let word = word.trim().to_lowercase();
        Units::ALL.into_iter().find(|u| u.name() == word)
    }

    /// What to tell someone who has just switched to this kind.
    pub fn said(self) -> &'static str {
        match self {
            Units::Imperial => "Fahrenheit, mph",
            Units::Uk => "Celsius, mph",
            Units::Metric => "Celsius, km/h",
        }
    }

    fn celsius(self) -> bool {
        self != Units::Imperial
    }

    fn kilometres(self) -> bool {
        self == Units::Metric
    }

    /// A temperature kept in Fahrenheit, in these units.
    pub fn temp(self, f: i32) -> i32 {
        if self.celsius() {
            ((f - 32) as f32 / 1.8).round() as i32
        } else {
            f
        }
    }

    /// The letter after the degree sign.
    pub fn letter(self) -> char {
        if self.celsius() {
            'C'
        } else {
            'F'
        }
    }

    /// A wind kept in miles an hour, in these units.
    pub fn speed(self, mph: u32) -> u32 {
        if self.kilometres() {
            (mph as f32 * 1.609_344).round() as u32
        } else {
            mph
        }
    }

    pub fn speed_unit(self) -> &'static str {
        if self.kilometres() {
            "km/h"
        } else {
            "mph"
        }
    }

    /// A pressure kept in millibars, with its unit.
    pub fn pressure(self, mb: u32) -> String {
        if self.celsius() {
            format!("{mb} hPa")
        } else {
            format!("{} inHg", pressure_inhg(mb))
        }
    }

    /// A distance kept in miles, with its unit.
    pub fn distance(self, miles: u32) -> String {
        if self.kilometres() {
            format!("{} km", (miles as f32 * 1.609_344).round() as u32)
        } else {
            format!("{miles} mi")
        }
    }
}

/// The usual word for a UV index.
pub fn uv_word(uv: u32) -> &'static str {
    match uv {
        0..=2 => "Low",
        3..=5 => "Moderate",
        6..=7 => "High",
        8..=10 => "Very high",
        _ => "Extreme",
    }
}

/// A word for a relative humidity.
pub fn humidity_word(pct: u32) -> &'static str {
    match pct {
        0..=29 => "Dry",
        30..=59 => "Comfortable",
        _ => "High",
    }
}

/// Whether `minute` after midnight is night, going by that day's
/// sunrise and sunset as the sources write them ("06:43 AM"). Twilight
/// counts as day. Without sun times, night is before 7 and from 7 on.
pub fn is_night(minute: u32, sunrise: &str, sunset: &str) -> bool {
    match (clock_minutes(sunrise), clock_minutes(sunset)) {
        (Some(up), Some(down)) => crate::gfx::phase(minute, up, down) == crate::gfx::Phase::Night,
        _ => !(7 * 60..19 * 60).contains(&minute),
    }
}

impl Report {
    /// The report with its time of day taken from the clock: `utc_minute`
    /// minutes after midnight UTC. A source's own reading can be an hour
    /// or two old, which would leave the sun up after dark.
    pub fn at_utc_minute(mut self, utc_minute: u32) -> Self {
        if let Some(offset) = self.utc_offset_min {
            self.local_minute = Some((utc_minute as i32 + offset).rem_euclid(1440) as u32);
        }
        self
    }

    /// The next `n` three-hour slots, starting with the one in progress,
    /// each with the index of its day.
    pub fn upcoming(&self, n: usize) -> Vec<(usize, &Hour)> {
        let now = self.local_minute.unwrap_or(0);
        self.days
            .iter()
            .enumerate()
            .flat_map(|(i, day)| day.hours.iter().map(move |h| (i, h)))
            .filter(|(i, h)| *i > 0 || h.hour * 60 + 180 > now)
            .take(n)
            .collect()
    }
}

impl Day {
    /// Highest rain chance across the day's slots.
    pub fn rain_pct(&self) -> u32 {
        self.hours.iter().map(|h| h.rain_pct).max().unwrap_or(0)
    }

    /// The condition code nearest midday.
    pub fn code(&self) -> u32 {
        self.hours
            .iter()
            .min_by_key(|h| h.hour.abs_diff(12))
            .map(|h| h.code)
            .unwrap_or(0)
    }

    /// The description nearest midday.
    pub fn desc(&self) -> &str {
        self.hours
            .iter()
            .min_by_key(|h| h.hour.abs_diff(12))
            .map(|h| h.desc.as_str())
            .unwrap_or("")
    }
}

/// Fetch and parse the forecast. Blocks; call it off the UI thread.
///
/// Uses the system `curl`, so the build needs no TLS library.
pub const WTTR: &str = "wttr.in";

/// One line saying why a download failed, from what curl printed.
pub fn brief(curl_stderr: &str) -> String {
    let line = curl_stderr.lines().next().unwrap_or("").trim();
    let line = match line.split_once(") ") {
        Some((head, rest)) if head.starts_with("curl: (") => rest,
        _ => line,
    };
    if let Some(status) = line.strip_prefix("The requested URL returned error: ") {
        return format!("HTTP {status}");
    }
    if line.is_empty() {
        "the download failed".to_string()
    } else {
        line.to_string()
    }
}

/// What curl is run with to get `url`: one address, read as written
/// (`-g`, so braces and brackets are not ranges of addresses), over
/// https and nothing else, wherever the server sends it on.
fn curl_args(url: &str, fail_on_error_status: bool) -> Vec<String> {
    curl_args_within(url, fail_on_error_status, 20)
}

fn curl_args_within(url: &str, fail_on_error_status: bool, seconds: u32) -> Vec<String> {
    let mut args: Vec<String> = ["-sS", "-g", "--proto", "=https", "--proto-redir", "=https"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    args.extend(["-m".to_string(), seconds.to_string()]);
    args.extend(["-A".to_string(), "witt/0.1".to_string()]);
    if fail_on_error_status {
        args.push("-f".to_string());
    }
    args.push(url.to_string());
    args
}

/// Only an https address is ever handed to curl: not a file, not a
/// switch, not another protocol.
fn https_only(url: &str) -> Result<(), String> {
    match url.starts_with("https://") && !url.chars().any(|c| c.is_control() || c == ' ') {
        true => Ok(()),
        false => Err("not an https address".to_string()),
    }
}

fn curl(url: &str, fail_on_error_status: bool) -> Result<String, String> {
    https_only(url)?;
    let out = std::process::Command::new("curl")
        .args(curl_args(url, fail_on_error_status))
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !out.status.success() {
        return Err(brief(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Download a file as bytes. An error status is a failure.
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    https_only(url)?;
    let out = std::process::Command::new("curl")
        .args(curl_args_within(url, true, 60))
        .output()
        .map_err(|e| format!("could not run curl: {e}"))?;
    if !out.status.success() {
        return Err(brief(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

/// Download a page. An error status from the server is a failure.
pub fn get(url: &str) -> Result<String, String> {
    curl(url, true)
}

/// Download a page, keeping the body even when the server answers with
/// an error status, for services that explain themselves there.
pub fn get_any(url: &str) -> Result<String, String> {
    curl(url, false)
}

fn fetch_wttr(place: &str) -> Result<Report, String> {
    Ok(parse(&get(&url_for(place))?)?.at_utc_minute(utc_minute_now()))
}

/// A named way of getting a forecast for a typed place.
pub type Source<'a> = (&'a str, &'a dyn Fn(&str) -> Result<Report, String>);

/// Ask each source in turn and keep the first forecast. If none
/// answers, the error has one line per source saying why.
pub fn first_good(sources: &[Source], place: &str) -> Result<Report, String> {
    let mut reasons = Vec::new();
    for (name, ask) in sources {
        match ask(place) {
            Ok(mut report) => {
                report.source = name.to_string();
                return Ok(report);
            }
            Err(why) => reasons.push(format!("{name}: {why}")),
        }
    }
    Err(reasons.join("\n"))
}

/// Name a forecast after the place as the place lookup knows it, when
/// there is one. Sources name places their own way: wttr.in gives the
/// area of the nearest weather station, which can be an obscure
/// neighbourhood and can change between requests.
pub fn named(mut report: Report, spot: Option<&crate::geo::Spot>) -> Report {
    if let Some(spot) = spot {
        report.place = spot.label.clone();
        report.coords = Some((spot.lat, spot.lon));
    }
    report
}

/// Fetch a forecast: wttr.in first, then the US weather service. A
/// typed place is looked up once, for its name and for the service that
/// needs coordinates.
pub fn fetch(place: &str) -> Result<Report, String> {
    // every source is asked for the same place: a state's capital
    let place = &crate::geo::settled(place);
    let spot = if place.trim().is_empty() {
        None
    } else {
        let looked_up = crate::geo::find_once(place);
        if let Some(why) = crate::geo::unknown_zip(place, &looked_up) {
            return Err(why);
        }
        looked_up.ok()
    };
    let nws = |typed: &str| match &spot {
        Some(spot) => crate::nws::fetch_at(spot),
        // looks the place up again, so the error says why that failed
        None => crate::nws::fetch(typed),
    };
    first_good(&[(WTTR, &fetch_wttr), (crate::nws::NAME, &nws)], place)
        .map(|report| named(report, spot.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_place_cannot_change_the_forecast_address() {
        let url = url_for("../v2/x?format=evil#frag");
        assert_eq!(
            url,
            "https://wttr.in/..%2Fv2%2Fx%3Fformat%3Devil%23frag?format=j1"
        );
        assert!(!url_for("x{a,b}[1-9]").contains(['{', '}', '[', ']']));
        // what a place is written with stays readable
        assert_eq!(query_for("Paris, France"), "Paris,+France");
        assert_eq!(query_for("90210"), "90210,US");
        assert_eq!(query_for("Coeur d'Alene"), "Coeur+d%27Alene");
    }

    #[test]
    fn curl_is_held_to_one_https_address() {
        let args = curl_args("https://wttr.in/x", true);
        // no reading braces and brackets as ranges of addresses
        assert!(args.iter().any(|a| a == "-g"), "{args:?}");
        // and nothing but https, however the server redirects
        let at = args.iter().position(|a| a == "--proto").unwrap();
        assert_eq!(args[at + 1], "=https");
        let at = args.iter().position(|a| a == "--proto-redir").unwrap();
        assert_eq!(args[at + 1], "=https");
        assert_eq!(args.last().unwrap(), "https://wttr.in/x");
        assert!(args.iter().any(|a| a == "-f"));
        assert!(!curl_args("https://wttr.in/x", false)
            .iter()
            .any(|a| a == "-f"));
        // an address that is not https is never handed to curl
        assert!(get("file:///etc/hostname").is_err());
        assert!(get("-o/tmp/x").is_err());
        assert!(get_bytes("http://example.com/").is_err());
    }

    const SEATTLE: &str = include_str!("../tests/fixtures/seattle.json");

    #[test]
    fn keeps_the_extra_readings_wttr_sends() {
        let more = parse(SEATTLE).unwrap().now.more;
        assert_eq!(more.pressure_mb, Some(999));
        assert_eq!(more.uv, Some(0));
        assert_eq!(more.visibility_mi, Some(10));
        assert_eq!(more.cloud_pct, Some(100));
    }

    #[test]
    fn a_forecast_without_the_extras_still_parses() {
        let mut root: serde_json::Value = serde_json::from_str(SEATTLE).unwrap();
        let cur = root["current_condition"][0].as_object_mut().unwrap();
        for key in ["pressure", "uvIndex", "visibilityMiles", "cloudcover"] {
            cur.remove(key);
        }
        let more = parse(&root.to_string()).unwrap().now.more;
        assert_eq!(more, More::default());
    }

    #[test]
    fn pressure_reads_in_inches_of_mercury() {
        assert_eq!(pressure_inhg(999), "29.50");
        assert_eq!(pressure_inhg(1013), "29.91");
    }

    #[test]
    fn uv_has_a_word() {
        assert_eq!(uv_word(0), "Low");
        assert_eq!(uv_word(2), "Low");
        assert_eq!(uv_word(5), "Moderate");
        assert_eq!(uv_word(7), "High");
        assert_eq!(uv_word(9), "Very high");
        assert_eq!(uv_word(11), "Extreme");
    }

    #[test]
    fn a_us_zip_gets_the_country_added() {
        assert_eq!(query_for("98101"), "98101,US");
        assert_eq!(query_for(" 98101 "), "98101,US");
    }

    #[test]
    fn a_city_keeps_its_name_with_spaces_as_plus() {
        assert_eq!(query_for("Los Angeles"), "Los+Angeles");
        assert_eq!(query_for("981011"), "981011");
    }

    #[test]
    fn an_empty_place_means_wherever_the_ip_is() {
        assert_eq!(query_for(""), "");
        assert_eq!(url_for(""), "https://wttr.in/?format=j1");
        assert_eq!(url_for("98101"), "https://wttr.in/98101,US?format=j1");
    }

    #[test]
    fn parse_reads_the_place_and_current_conditions() {
        let r = parse(SEATTLE).unwrap();
        assert_eq!(r.place, "Seattle, Washington");
        assert_eq!(r.now.temp_f, 53);
        assert_eq!(r.now.feels_f, 48);
        assert_eq!(r.now.desc, "Overcast");
        assert_eq!(r.now.humidity, 77);
        assert_eq!(r.now.wind_mph, 19);
        assert_eq!(r.now.wind_dir, "S");
        assert_eq!(r.now.code, 122);
    }

    #[test]
    fn parse_works_out_the_local_time_from_the_longitude() {
        // observed 04:30 UTC at 122.331 W: 270 - 489 minutes, wrapped
        let r = parse(SEATTLE).unwrap();
        assert_eq!(r.local_minute, Some(1221));
    }

    #[test]
    fn a_day_takes_its_code_from_midday() {
        let r = parse(SEATTLE).unwrap();
        assert_eq!(r.days[0].code(), r.days[0].hours[4].code);
    }

    #[test]
    fn parse_reads_three_days_of_eight_slots() {
        let r = parse(SEATTLE).unwrap();
        assert_eq!(r.days.len(), 3);
        let d = &r.days[0];
        assert_eq!(d.date, "2026-11-30");
        assert_eq!((d.max_f, d.min_f), (52, 45));
        assert_eq!(d.sunrise, "07:36 AM");
        assert_eq!(d.sunset, "04:20 PM");
        assert_eq!(d.hours.len(), 8);
        assert_eq!(d.hours[0].hour, 0);
        assert_eq!(d.hours[0].temp_f, 45);
        assert_eq!(d.hours[0].rain_pct, 38);
        assert_eq!(d.hours[0].desc, "Patchy rain nearby");
        assert_eq!(d.hours[4].hour, 12);
        assert_eq!(d.hours[7].hour, 21);
    }

    #[test]
    fn a_day_reports_its_worst_rain_chance_and_midday_words() {
        let r = parse(SEATTLE).unwrap();
        let d = &r.days[0];
        let worst = d.hours.iter().map(|h| h.rain_pct).max().unwrap();
        assert_eq!(d.rain_pct(), worst);
        assert_eq!(d.desc(), d.hours[4].desc);
    }

    #[test]
    fn parse_rejects_a_body_that_is_not_a_forecast() {
        assert!(parse("Unknown location; please try ~47.6,-122.3").is_err());
        assert!(parse("{}").is_err());
    }

    #[test]
    fn weekday_names_the_day() {
        assert_eq!(weekday("2026-11-30"), Some("Mon"));
        assert_eq!(weekday("2026-12-01"), Some("Tue"));
        assert_eq!(weekday("2024-02-29"), Some("Thu"));
        assert_eq!(weekday("nonsense"), None);
    }

    #[test]
    fn hour_labels_use_a_twelve_hour_clock() {
        assert_eq!(hour_label(0), "12am");
        assert_eq!(hour_label(3), "3am");
        assert_eq!(hour_label(12), "12pm");
        assert_eq!(hour_label(21), "9pm");
    }

    #[test]
    fn codes_map_to_kinds() {
        assert_eq!(kind_for(113), Kind::Sun);
        assert_eq!(kind_for(116), Kind::PartCloud);
        assert_eq!(kind_for(122), Kind::Cloud);
        assert_eq!(kind_for(248), Kind::Fog);
        assert_eq!(kind_for(176), Kind::Rain);
        assert_eq!(kind_for(353), Kind::Rain);
        assert_eq!(kind_for(338), Kind::Snow);
        assert_eq!(kind_for(389), Kind::Thunder);
        assert_eq!(kind_for(999), Kind::Cloud);
    }

    #[test]
    fn heavy_codes_weigh_more_than_light_ones() {
        // 308 heavy rain, 296 light rain, 302 moderate rain
        assert!(heaviness(308) > heaviness(302));
        assert!(heaviness(302) > heaviness(296));
        // 338 heavy snow, 326 light snow
        assert!(heaviness(338) > heaviness(326));
    }

    #[test]
    fn the_first_source_that_answers_wins() {
        let report = parse(SEATTLE).unwrap();
        let good = move |_: &str| Ok(report.clone());
        let down = |_: &str| Err("HTTP 500".to_string());
        let sources: [Source; 2] = [("first", &down), ("second", &good)];
        let got = first_good(&sources, "Seattle").unwrap();
        assert_eq!(got.source, "second");
    }

    #[test]
    fn when_every_source_fails_each_reason_is_listed() {
        let down = |_: &str| Err("HTTP 500".to_string());
        let lost = |_: &str| Err("no place called Zzzq".to_string());
        let sources: [Source; 2] = [("first", &down), ("second", &lost)];
        let why = first_good(&sources, "Zzzq").unwrap_err();
        assert_eq!(why, "first: HTTP 500\nsecond: no place called Zzzq");
    }

    #[test]
    fn a_report_from_wttr_says_so() {
        assert_eq!(parse(SEATTLE).unwrap().source, "wttr.in");
    }

    #[test]
    fn a_failed_download_is_put_briefly() {
        let curl = "curl: (22) The requested URL returned error: 500";
        assert_eq!(brief(curl), "HTTP 500");
        assert_eq!(
            brief("curl: (28) Connection timed out after 20002 milliseconds"),
            "Connection timed out after 20002 milliseconds"
        );
        assert_eq!(brief(""), "the download failed");
    }

    #[test]
    fn compass_points_become_degrees() {
        assert_eq!(bearing("N"), Some(0.0));
        assert_eq!(bearing("E"), Some(90.0));
        assert_eq!(bearing("SSW"), Some(202.5));
        assert_eq!(bearing("NNW"), Some(337.5));
        assert_eq!(bearing(""), None);
        assert_eq!(bearing("calm"), None);
    }

    #[test]
    fn dewpoint_follows_the_temperature_and_the_damp() {
        // saturated air: the dewpoint is the temperature
        assert_eq!(dewpoint_f(60, 100), 60);
        // 70 degrees at half humidity is close to 50
        assert!(
            (dewpoint_f(70, 50) - 50).abs() <= 1,
            "{}",
            dewpoint_f(70, 50)
        );
        assert!(dewpoint_f(70, 20) < dewpoint_f(70, 50));
    }

    #[test]
    fn wind_and_humidity_get_a_word() {
        assert_eq!(wind_word(0), "Calm");
        assert_eq!(wind_word(5), "Light");
        assert_eq!(wind_word(13), "Breezy");
        assert_eq!(wind_word(25), "Windy");
        assert_eq!(wind_word(45), "Strong");
        assert_eq!(humidity_word(20), "Dry");
        assert_eq!(humidity_word(45), "Comfortable");
        assert_eq!(humidity_word(96), "High");
    }

    #[test]
    fn the_hours_ahead_start_from_now_and_run_into_tomorrow() {
        // the fixture's observation is early afternoon, local time
        let mut report = parse(SEATTLE).unwrap();
        report.local_minute = Some(13 * 60 + 20);
        let ahead = report.upcoming(6);
        let hours: Vec<(usize, u32)> = ahead.iter().map(|(day, h)| (*day, h.hour)).collect();
        // the slot in progress, then the rest of today, then tomorrow
        assert_eq!(hours, [(0, 12), (0, 15), (0, 18), (0, 21), (1, 0), (1, 3)]);
        // with no clock to go by, the whole day is ahead
        report.local_minute = None;
        assert_eq!(report.upcoming(2)[0].1.hour, 0);
    }

    #[test]
    fn a_typed_place_is_named_by_the_place_lookup_not_the_source() {
        use crate::geo::Spot;
        // wttr.in names the nearest weather station's area, which can be
        // a neighbourhood nobody would call the place by
        let report = parse(SEATTLE).unwrap();
        let spot = Spot {
            label: "North Hollywood, California".into(),
            lat: 34.17,
            lon: -118.38,
        };
        assert_eq!(
            named(report.clone(), Some(&spot)).place,
            "North Hollywood, California"
        );
        // nothing typed, or the lookup failed: the source's own name stays
        assert_eq!(named(report, None).place, "Seattle, Washington");
    }

    #[test]
    fn night_is_told_by_the_sun_not_by_the_clock() {
        // Baton Rouge in December: the sun is down by 5:03
        let (up, down) = ("06:43 AM", "05:03 PM");
        assert!(is_night(18 * 60, up, down), "6pm is after dark there");
        assert!(is_night(18 * 60 + 36, up, down));
        assert!(!is_night(12 * 60, up, down));
        assert!(is_night(3 * 60, up, down));
        // twilight still counts as day, as it does for the sky
        assert!(!is_night(17 * 60 + 10, up, down));
        // with no sun times to go by, fall back on the hour
        assert!(is_night(22 * 60, "", ""));
        assert!(!is_night(13 * 60, "", ""));
    }

    #[test]
    fn the_time_of_day_comes_from_the_clock_not_from_a_stale_reading() {
        // the fixture was observed in the early evening, Seattle time
        let report = parse(SEATTLE).unwrap();
        assert_eq!(report.local_minute, Some(1221));
        let offset = report.utc_offset_min.expect("no offset for Seattle");
        // Seattle is about eight hours behind UTC by the sun
        assert!((-500..=-470).contains(&offset), "{offset}");

        // three in the morning UTC is early evening there, whatever the
        // reading says
        let later = report.clone().at_utc_minute(3 * 60);
        assert_eq!(
            later.local_minute,
            Some((3 * 60 + offset).rem_euclid(1440) as u32)
        );
        // and it wraps past midnight
        let wrapped = report.at_utc_minute(60);
        assert!(wrapped.local_minute.unwrap() > 16 * 60);
    }

    #[test]
    fn minutes_of_the_day_are_read_off_the_epoch() {
        assert_eq!(utc_minute_of(0), 0);
        assert_eq!(utc_minute_of(3_600 * 5 + 60 * 7 + 59), 5 * 60 + 7);
        // 2026-12-01 17:45 UTC
        assert_eq!(utc_minute_of(1_796_147_100), 17 * 60 + 45);
    }

    #[test]
    fn a_forecast_knows_where_its_place_is() {
        // wttr.in gives the nearest area's position
        let (lat, lon) = parse(SEATTLE).unwrap().coords.expect("no coords");
        assert!(
            (lat - 47.6).abs() < 0.3 && (lon + 122.3).abs() < 0.3,
            "{lat},{lon}"
        );

        // a typed place is put where the place lookup found it
        let spot = crate::geo::Spot {
            label: "Tacoma, Washington".into(),
            lat: 47.2529,
            lon: -122.4443,
        };
        let report = named(parse(SEATTLE).unwrap(), Some(&spot));
        assert_eq!(report.coords, Some((47.2529, -122.4443)));
    }

    #[test]
    fn metric_turns_each_figure_into_the_unit_the_rest_of_the_world_reads() {
        let (f, c) = (Units::Imperial, Units::Metric);
        assert_eq!((f.temp(48), c.temp(48)), (48, 9));
        assert_eq!((c.temp(32), c.temp(-40), c.temp(5)), (0, -40, -15));
        // wttr.in's Fahrenheit is whole Celsius converted, and comes back whole
        for whole in -30..=45 {
            let there = (whole as f32 * 1.8 + 32.0).round() as i32;
            assert_eq!(c.temp(there), whole);
        }
        assert_eq!((f.letter(), c.letter()), ('F', 'C'));
        assert_eq!((f.speed(19), c.speed(19)), (19, 31));
        assert_eq!((f.speed_unit(), c.speed_unit()), ("mph", "km/h"));
        assert_eq!(
            (f.pressure(1018), c.pressure(1018)),
            ("30.06 inHg".into(), "1018 hPa".into())
        );
        assert_eq!(
            (f.distance(6), c.distance(6)),
            ("6 mi".into(), "10 km".into())
        );
    }

    #[test]
    fn british_units_are_celsius_with_miles() {
        let uk = Units::Uk;
        assert_eq!((uk.temp(48), uk.letter()), (9, 'C'));
        assert_eq!((uk.speed(19), uk.speed_unit()), (19, "mph"));
        assert_eq!(uk.pressure(1018), "1018 hPa");
        assert_eq!(uk.distance(6), "6 mi");
    }

    #[test]
    fn the_units_go_round_and_have_names() {
        assert_eq!(Units::Imperial.next(), Units::Uk);
        assert_eq!(Units::Uk.next(), Units::Metric);
        assert_eq!(Units::Metric.next(), Units::Imperial);
        for units in [Units::Imperial, Units::Uk, Units::Metric] {
            assert_eq!(Units::named(units.name()), Some(units));
        }
        assert_eq!(Units::named(" UK\n"), Some(Units::Uk));
        assert_eq!(Units::named("furlongs"), None);
        assert_eq!(Units::Imperial.said(), "Fahrenheit, mph");
        assert_eq!(Units::Uk.said(), "Celsius, mph");
        assert_eq!(Units::Metric.said(), "Celsius, km/h");
    }
}
