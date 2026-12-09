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

    let offset = days
        .first()
        .and_then(|today| zone_offset(area, today))
        .or_else(|| solar_offset(area));
    Ok(Report {
        place,
        now,
        days,
        local_minute: local_minute(cur, offset),
        utc_offset_min: offset,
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

/// The observation time is UTC; the local clock's lead on it moves it
/// to local time.
fn local_minute(cur: &Value, offset: Option<i32>) -> Option<u32> {
    let utc = clock_minutes(text(cur, "observation_time").ok()?)? as i64;
    Some((utc + offset? as i64).rem_euclid(1440) as u32)
}

/// The local clock's lead on UTC, with no time zone table: a day's sun
/// times are written by that clock, and when the sun is highest by UTC
/// follows from the longitude. To the nearest quarter of an hour, as
/// every zone is. None for a day without both times.
fn zone_offset(area: &Value, day: &Day) -> Option<i32> {
    let lon: f64 = number(area, "longitude").ok()?;
    let (up, down) = (clock_minutes(&day.sunrise)?, clock_minutes(&day.sunset)?);
    if down <= up {
        return None;
    }
    let mut date = day.date.split('-').map(str::parse::<u32>);
    let (year, month, date) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let highest = f64::from(up + down) / 2.0;
    let lead = highest - crate::sun::noon_utc(year as i32, month, date, lon);
    let quarters = (lead / 15.0).round() as i32;
    // only the time of day is wanted, so a zone a day ahead of another
    // counts as the same one
    Some((quarters * 15 + 720).rem_euclid(1440) - 720)
}

/// The sun's lead on UTC at a place, four minutes for each degree east,
/// for when its clock's lead cannot be worked out.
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

    /// The report as it stands `minutes` after its time of day was set:
    /// a forecast sits on screen between fetches, and the day goes on.
    pub fn later_by(mut self, minutes: u64) -> Self {
        self.local_minute = self
            .local_minute
            .map(|minute| ((minute as u64 + minutes) % 1440) as u32);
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

/// The name of the first source asked for a forecast.
pub const WTTR: &str = "wttr.in";

/// How long a download may take from start to finish, and how much of
/// it is read. A server that goes on longer or sends more has failed.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bounds {
    seconds: u64,
    bytes: u64,
}

const MB: u64 = 1024 * 1024;

/// A forecast, a place lookup, a list of radar files.
const PAGE: Bounds = Bounds {
    seconds: 20,
    bytes: 8 * MB,
};

/// A radar file. A scan of heavy weather is over 20 MB.
const FILE: Bounds = Bounds {
    seconds: 60,
    bytes: 64 * MB,
};

/// What every download is held to: https and nothing else, and never
/// on to another address that a server names. An error status comes
/// back as an answer, so that `download` can keep its body when that
/// is wanted.
fn held() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("witt/0.1")
}

/// The one client all downloads share, so that a connection to a server
/// can be used again.
fn client() -> &'static ureq::Agent {
    static CLIENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| held().build().into())
}

/// One line saying why a download failed.
fn brief(why: &ureq::Error, bounds: Bounds) -> String {
    let said = match why {
        ureq::Error::Timeout(_) => format!("took longer than {} seconds", bounds.seconds),
        ureq::Error::BodyExceedsLimit(_) => match bounds.bytes % MB {
            0 => format!("sent more than {} MB", bounds.bytes / MB),
            _ => format!("sent more than {} bytes", bounds.bytes),
        },
        ureq::Error::Io(io) => io.to_string(),
        other => other.to_string(),
    };
    // this goes on screen, and part of it can come from a server
    let line: String = said
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    match line.trim() {
        "" => "the download failed".to_string(),
        line => line.to_string(),
    }
}

/// Only an https address is ever asked for: not a file, not another
/// protocol, and nothing with a space or a line break in it.
fn https_only(url: &str) -> Result<(), String> {
    match url.starts_with("https://") && !url.chars().any(|c| c.is_control() || c == ' ') {
        true => Ok(()),
        false => Err("not an https address".to_string()),
    }
}

/// Download what is at `url`, within `bounds`. An error status is a
/// failure, and so is being sent elsewhere, unless `any_status` asks
/// for the body whatever the status.
fn download(
    agent: &ureq::Agent,
    url: &str,
    bounds: Bounds,
    any_status: bool,
) -> Result<Vec<u8>, String> {
    let mut answer = agent
        .get(url)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(bounds.seconds)))
        .build()
        .call()
        .map_err(|why| brief(&why, bounds))?;
    let status = answer.status();
    if !any_status && !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    answer
        .body_mut()
        .with_config()
        .limit(bounds.bytes)
        .read_to_vec()
        .map_err(|why| brief(&why, bounds))
}

/// Download a page as text. Bytes that are not text are replaced.
fn page(agent: &ureq::Agent, url: &str, any_status: bool) -> Result<String, String> {
    let bytes = download(agent, url, PAGE, any_status)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Download a file as bytes. An error status is a failure.
pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    https_only(url)?;
    download(client(), url, FILE, false)
}

/// Download a page. An error status from the server is a failure.
pub fn get(url: &str) -> Result<String, String> {
    https_only(url)?;
    page(client(), url, false)
}

/// Download a page, keeping the body even when the server answers with
/// an error status, for services that explain themselves there.
pub fn get_any(url: &str) -> Result<String, String> {
    https_only(url)?;
    page(client(), url, true)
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

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// A server on this machine for one request. It sends `reply` and
    /// hands back what it was asked.
    fn answering(reply: impl Into<Vec<u8>>) -> (String, mpsc::Receiver<String>) {
        let reply = reply.into();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let (tell, asked) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            let _ = tell.send(String::from_utf8_lossy(&head).into_owned());
            let _ = stream.write_all(&reply);
        });
        (at, asked)
    }

    /// A whole answer: the status line, more header lines, the body.
    fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    /// The client the app uses, but let onto this machine's plain http
    /// and past any proxy, so a test can stand in for a server.
    fn open() -> ureq::Agent {
        held().https_only(false).proxy(None).build().into()
    }

    /// True if the server was never asked anything.
    fn unasked(asked: &mpsc::Receiver<String>) -> bool {
        asked.recv_timeout(Duration::from_millis(300)).is_err()
    }

    #[test]
    fn a_page_comes_back_as_it_was_sent() {
        let (at, asked) = answering(reply("200 OK", "", "caf\u{e9} 12\u{b0}".as_bytes()));
        let got = page(&open(), &format!("{at}/x?y=1"), false);
        assert_eq!(got.as_deref(), Ok("caf\u{e9} 12\u{b0}"));
        let head = asked.recv().unwrap();
        assert!(head.starts_with("GET /x?y=1 HTTP/1.1\r\n"), "{head}");
        // it says who is asking
        assert!(
            head.to_lowercase().contains("\r\nuser-agent: witt/0.1\r\n"),
            "{head}"
        );
    }

    #[test]
    fn a_file_comes_back_byte_for_byte() {
        let every: Vec<u8> = (0..=255u8).chain(0..=255).collect();
        let (at, _asked) = answering(reply("200 OK", "", &every));
        assert_eq!(download(&open(), &at, FILE, false), Ok(every));
        // a page that is not clean text is still read, as before
        let (at, _asked) = answering(reply("200 OK", "", b"f\xffo"));
        assert_eq!(page(&open(), &at, false).as_deref(), Ok("f\u{fffd}o"));
    }

    #[test]
    fn an_error_status_fails_unless_its_body_is_wanted() {
        for status in ["404 Not Found", "500 Internal Server Error"] {
            let code = &status[..3];
            let (at, _asked) = answering(reply(status, "", b"{\"detail\":\"why\"}"));
            assert_eq!(page(&open(), &at, false), Err(format!("HTTP {code}")));
            let (at, _asked) = answering(reply(status, "", b"{\"detail\":\"why\"}"));
            assert_eq!(
                page(&open(), &at, true).as_deref(),
                Ok("{\"detail\":\"why\"}")
            );
            let (at, _asked) = answering(reply(status, "", b"x"));
            assert_eq!(
                download(&open(), &at, FILE, false),
                Err(format!("HTTP {code}"))
            );
        }
    }

    #[test]
    fn a_server_cannot_send_us_elsewhere() {
        for status in [
            "301 Moved Permanently",
            "302 Found",
            "307 Temporary Redirect",
        ] {
            let code = &status[..3];
            let (other, other_asked) = answering(reply("200 OK", "", b"elsewhere"));
            let moved = reply(status, &format!("Location: {other}/x\r\n"), b"moved");
            let (at, _asked) = answering(moved.clone());
            assert_eq!(page(&open(), &at, false), Err(format!("HTTP {code}")));
            // the body can be had, but the other address is still not asked
            let (at, _asked) = answering(moved);
            assert_eq!(page(&open(), &at, true).as_deref(), Ok("moved"));
            assert!(unasked(&other_asked), "{status} was followed");
        }
    }

    #[test]
    fn a_body_past_the_limit_is_refused() {
        let small = Bounds {
            seconds: 5,
            bytes: 1000,
        };
        let big = vec![b'a'; 5000];
        // with its length declared
        let (at, _asked) = answering(reply("200 OK", "", &big));
        let why = download(&open(), &at, small, false).unwrap_err();
        assert_eq!(why, "sent more than 1000 bytes");
        // and with no length, running until the server hangs up
        let mut endless = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        endless.extend_from_slice(&big);
        let (at, _asked) = answering(endless);
        let why = download(&open(), &at, small, false).unwrap_err();
        assert_eq!(why, "sent more than 1000 bytes");
        // a body of exactly the limit is taken
        let (at, _asked) = answering(reply("200 OK", "", &big[..1000]));
        assert_eq!(
            download(&open(), &at, small, false),
            Ok(big[..1000].to_vec())
        );
    }

    #[test]
    fn a_server_that_says_nothing_is_given_up_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let (done, wait) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let held_open = listener.accept();
            let _ = wait.recv_timeout(Duration::from_secs(30));
            drop(held_open);
        });
        let quick = Bounds {
            seconds: 2,
            bytes: 1000,
        };
        let began = Instant::now();
        let why = download(&open(), &at, quick, false).unwrap_err();
        assert_eq!(why, "took longer than 2 seconds");
        assert!(
            began.elapsed() < Duration::from_secs(6),
            "{:?}",
            began.elapsed()
        );
        drop(done);
    }

    #[test]
    fn an_answer_that_is_not_http_is_a_failure() {
        let (at, _asked) = answering(&b"\x00\xff\x1b[2J not http\r\n\r\n"[..]);
        let why = page(&open(), &at, false).unwrap_err();
        assert!(!why.is_empty());
        assert!(!why.chars().any(char::is_control), "{why:?}");
    }

    #[test]
    fn only_https_ever_leaves() {
        // an address that is not https is turned away before anything is sent
        assert!(get("file:///etc/hostname").is_err());
        assert!(get("-o/tmp/x").is_err());
        assert!(get("HTTP://example.com/").is_err());
        assert!(get_any("http://example.com/").is_err());
        assert!(get_bytes("http://example.com/").is_err());
        assert!(get_bytes("ftp://example.com/x").is_err());
        // and so is one that carries a second line or a space
        assert!(get("https://wttr.in/x\r\nHost: evil.example").is_err());
        assert!(get("https://wttr.in/x y").is_err());

        // the client refuses plain http by itself too
        let (at, asked) = answering(reply("200 OK", "", b"plain"));
        assert!(download(client(), &at, PAGE, false).is_err());
        assert!(unasked(&asked));
        let config = client().config();
        assert!(config.https_only());
        assert_eq!(config.max_redirects(), 0);
    }

    #[test]
    fn a_page_gets_twenty_seconds_and_a_file_sixty() {
        assert_eq!((PAGE.seconds, FILE.seconds), (20, 60));
        // the largest radar scan seen in the archive is 21.5 MB
        assert_eq!((PAGE.bytes, FILE.bytes), (8 * MB, 64 * MB));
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
    fn parse_works_out_the_local_time_by_the_zones_clock() {
        // observed 04:30 UTC, eight hours ahead of Seattle's clocks:
        // 270 - 480 minutes, wrapped
        let r = parse(SEATTLE).unwrap();
        assert_eq!(r.local_minute, Some(1230));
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
        use ureq::Error;
        assert_eq!(
            brief(&Error::Timeout(ureq::Timeout::Global), PAGE),
            "took longer than 20 seconds"
        );
        assert_eq!(
            brief(&Error::BodyExceedsLimit(PAGE.bytes), PAGE),
            "sent more than 8 MB"
        );
        assert_eq!(brief(&Error::HostNotFound, PAGE), "host not found");
        let refused = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
        assert_eq!(brief(&Error::Io(refused), PAGE), "refused");
        // one line, and nothing in it that could drive the terminal
        let why = brief(&Error::BadUri("x\u{1b}[2J\nsecond".to_string()), PAGE);
        assert_eq!(why, "bad uri: x[2J");
        assert_eq!(brief(&Error::Tls(""), PAGE), "the download failed");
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
        assert_eq!(report.local_minute, Some(1230));
        let offset = report.utc_offset_min.expect("no offset for Seattle");
        // Seattle is eight hours behind UTC
        assert_eq!(offset, -480);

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

    /// The Seattle fixture moved to another spot and day, with the sun
    /// times that place's clocks would show.
    fn moved(lat: f64, lon: f64, date: &str, sunrise: &str, sunset: &str) -> String {
        let mut root: Value = serde_json::from_str(SEATTLE).unwrap();
        root["nearest_area"][0]["latitude"] = lat.to_string().into();
        root["nearest_area"][0]["longitude"] = lon.to_string().into();
        root["weather"][0]["date"] = date.into();
        root["weather"][0]["astronomy"][0]["sunrise"] = sunrise.into();
        root["weather"][0]["astronomy"][0]["sunset"] = sunset.into();
        root.to_string()
    }

    #[test]
    fn the_time_of_day_is_by_the_zones_clock_as_the_sun_times_are() {
        // Seattle keeps Pacific time, eight hours behind UTC, though the
        // sun there is nine minutes later than that. Observed 04:30 UTC
        let seattle = parse(SEATTLE).unwrap();
        assert_eq!(seattle.utc_offset_min, Some(-480));
        assert_eq!(seattle.local_minute, Some(20 * 60 + 30));

        // London in July is on summer time, an hour ahead of UTC and of
        // its sun
        let london = parse(&moved(
            51.5074,
            -0.1278,
            "2026-07-01",
            "04:47 AM",
            "09:21 PM",
        ));
        assert_eq!(london.unwrap().utc_offset_min, Some(60));

        // Kashgar keeps Beijing time, three hours ahead of its sun
        let kashgar = parse(&moved(39.47, 75.99, "2026-12-09", "10:06 AM", "07:31 PM"));
        assert_eq!(kashgar.unwrap().utc_offset_min, Some(480));

        // Kathmandu is five and three quarter hours ahead of UTC
        let kathmandu = parse(&moved(
            27.7172,
            85.324,
            "2026-12-09",
            "06:44 AM",
            "05:09 PM",
        ));
        assert_eq!(kathmandu.unwrap().utc_offset_min, Some(345));
    }

    #[test]
    fn without_sun_times_the_time_of_day_goes_by_the_sun() {
        // midwinter in the far north, where the sun does not rise: the
        // service writes midnight for both times
        let tromso = parse(&moved(
            69.6492,
            18.9553,
            "2026-12-09",
            "12:00 AM",
            "12:00 AM",
        ));
        // four minutes for each degree east
        assert_eq!(tromso.unwrap().utc_offset_min, Some(76));
        // and times that are not times at all
        let unread = parse(&moved(
            69.6492,
            18.9553,
            "2026-06-21",
            "No sunrise",
            "No sunset",
        ));
        assert_eq!(unread.unwrap().utc_offset_min, Some(76));
    }

    #[test]
    fn a_forecast_that_has_sat_on_screen_is_that_much_later_in_the_day() {
        // the fixture was observed at 20:30, Seattle time
        let report = parse(SEATTLE).unwrap();
        assert_eq!(report.clone().later_by(0).local_minute, Some(1230));
        assert_eq!(report.clone().later_by(14).local_minute, Some(1244));
        // past midnight it wraps
        assert_eq!(report.clone().later_by(4 * 60).local_minute, Some(30));
        // more than a day old is still a time of day
        assert_eq!(
            report.clone().later_by(1440 * 3 + 5).local_minute,
            Some(1235)
        );
        // a report with no time of day stays without one
        let mut blank = report;
        blank.local_minute = None;
        assert_eq!(blank.later_by(30).local_minute, None);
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
