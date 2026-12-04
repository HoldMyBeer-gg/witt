//! The US National Weather Service, the fallback for places in the
//! United States. Free, no key, and it gives a real chance of rain.

use serde_json::Value;

pub use crate::geo::Spot;
use crate::sun;
use crate::weather::{Day, Hour, Now, Report};

pub const NAME: &str = "weather.gov";

/// The address that says which forecast grid a point falls in.
pub fn points_url(lat: f64, lon: f64) -> String {
    // the service turns away more than four decimals
    format!("https://api.weather.gov/points/{lat:.4},{lon:.4}")
}

/// Pull the hourly forecast address out of the point lookup.
pub fn hourly_url(points_json: &str) -> Result<String, String> {
    let root: Value = serde_json::from_str(points_json)
        .map_err(|_| "weather.gov sent nonsense for the point".to_string())?;
    if let Some(url) = root
        .pointer("/properties/forecastHourly")
        .and_then(Value::as_str)
    {
        // the address comes from the network; it is followed only if it
        // is the forecast service's own
        let ours = url.starts_with("https://api.weather.gov/")
            && !url.chars().any(|c| c.is_control() || " {}[]".contains(c));
        return match ours {
            true => Ok(url.to_string()),
            false => Err("weather.gov named a forecast address that is not its own".to_string()),
        };
    }
    let why = root
        .get("detail")
        .or_else(|| root.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("no hourly forecast for that point");
    Err(why.to_string())
}

/// "12 mph" or "5 to 10 mph" as the larger number.
pub fn wind_mph(words: &str) -> u32 {
    words
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .max()
        .unwrap_or(0)
}

/// What the air feels like: wind chill in the cold, heat index in the
/// heat, the plain temperature in between. Both by the service's own
/// formulas.
pub fn feels_like(temp_f: i32, mph: u32, humidity: u32) -> i32 {
    let (t, v, rh) = (temp_f as f64, mph as f64, humidity as f64);
    let felt = if t <= 50.0 && v > 3.0 {
        let p = v.powf(0.16);
        35.74 + 0.6215 * t - 35.75 * p + 0.4275 * t * p
    } else if t >= 80.0 {
        -42.379 + 2.04901523 * t + 10.14333127 * rh
            - 0.22475541 * t * rh
            - 0.00683783 * t * t
            - 0.05481717 * rh * rh
            + 0.00122874 * t * t * rh
            + 0.00085282 * t * rh * rh
            - 0.00000199 * t * t * rh * rh
    } else {
        t
    };
    felt.round() as i32
}

/// The service's icon name for an hour, out of an address such as
/// `.../icons/land/day/rain,40?size=small`. An hour with two icons
/// gives the first.
fn icon_name(url: &str) -> &str {
    let path = url.split('?').next().unwrap_or("");
    let mut parts = path.split('/').skip_while(|p| *p != "day" && *p != "night");
    parts.next();
    let first = parts.next().unwrap_or("");
    first.split(',').next().unwrap_or("")
}

/// The condition code, in the numbering the rest of the app uses.
/// The service's own icon says what kind of weather it is; the forecast
/// phrase says how hard it is coming down, and stands in when the icon
/// is missing or new.
pub fn code_for(icon_url: &str, words: &str) -> u32 {
    let w = words.to_lowercase();
    let has = |needle: &str| w.contains(needle);
    let light = has("light") || has("drizzle") || has("flurries") || has("patchy");
    let heavy = has("heavy");
    let by_weight = |light_code, plain, heavy_code| match (light, heavy) {
        (_, true) => heavy_code,
        (true, _) => light_code,
        _ => plain,
    };
    let (sun, part, cloud, fog, sleet) = (113, 116, 122, 248, 320);
    let rain = by_weight(296, 302, 308);
    let snow = by_weight(326, 332, 338);
    let thunder = if heavy { 389 } else { 200 };

    let name = icon_name(icon_url);
    match name.strip_prefix("wind_").unwrap_or(name) {
        // "few" is a few clouds, which the service's own words call sunny
        "skc" | "few" | "hot" | "cold" => return sun,
        "sct" => return part,
        "bkn" | "ovc" => return cloud,
        "fog" | "dust" | "smoke" | "haze" => return fog,
        "rain" | "rain_showers" | "rain_showers_hi" | "hurricane" | "tropical_storm" => {
            return rain
        }
        "fzra" | "rain_fzra" => return by_weight(311, 311, 314),
        "snow" | "snow_sleet" | "snow_fzra" => return snow,
        "blizzard" => return 338,
        "rain_snow" | "rain_sleet" | "sleet" => return sleet,
        "tsra" | "tsra_sct" | "tsra_hi" | "tornado" => return thunder,
        _ => {}
    }

    if has("thunder") {
        thunder
    } else if has("snow") || has("flurries") || has("blizzard") {
        snow
    } else if has("sleet") || has("wintry") || has("ice") {
        sleet
    } else if has("rain") || has("shower") || has("drizzle") {
        rain
    } else if has("fog") || has("haze") || has("mist") || has("smoke") {
        fog
    } else if has("partly") || has("mostly sunny") || has("mostly clear") {
        part
    } else if has("sunny") || has("clear") {
        sun
    } else {
        cloud
    }
}

/// One hour of the service's forecast.
struct Period {
    date: String,
    hour: u32,
    /// The local clock's lead on UTC, in minutes.
    offset_min: i32,
    temp_f: i32,
    rain_pct: u32,
    humidity: u32,
    wind_mph: u32,
    wind_dir: String,
    words: String,
    /// The address of the service's icon for the hour.
    icon: String,
}

/// Read "2026-12-01T08:00:00-08:00".
fn stamp(s: &str) -> Option<(String, u32, i32)> {
    let date = s.get(0..10)?.to_string();
    let hour = s.get(11..13)?.parse().ok()?;
    let zone = s.get(19..)?;
    let offset_min = if zone.starts_with('Z') {
        0
    } else {
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let h: i32 = zone.get(1..3)?.parse().ok()?;
        let m: i32 = zone.get(4..6)?.parse().ok()?;
        sign * (h * 60 + m)
    };
    Some((date, hour, offset_min))
}

fn period(p: &Value) -> Option<Period> {
    let (date, hour, offset_min) = stamp(p.get("startTime")?.as_str()?)?;
    let percent = |key: &str| {
        p.pointer(&format!("/{key}/value"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .round() as u32
    };
    Some(Period {
        date,
        hour,
        offset_min,
        temp_f: p.get("temperature")?.as_f64()?.round() as i32,
        rain_pct: percent("probabilityOfPrecipitation"),
        humidity: percent("relativeHumidity"),
        wind_mph: wind_mph(p.get("windSpeed").and_then(Value::as_str).unwrap_or("")),
        wind_dir: p
            .get("windDirection")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        words: p
            .get("shortForecast")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        icon: p
            .get("icon")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

fn slot(p: &Period) -> Hour {
    Hour {
        hour: p.hour,
        temp_f: p.temp_f,
        rain_pct: p.rain_pct,
        desc: p.words.clone(),
        code: code_for(&p.icon, &p.words),
    }
}

/// Build a report from the hourly forecast. `now_epoch` is the time in
/// seconds since 1970, for the clock on the wall where the place is.
pub fn parse(hourly_json: &str, spot: &Spot, now_epoch: i64) -> Result<Report, String> {
    let root: Value = serde_json::from_str(hourly_json)
        .map_err(|_| "weather.gov sent nonsense for the forecast".to_string())?;
    let periods: Vec<Period> = root
        .pointer("/properties/periods")
        .and_then(Value::as_array)
        .ok_or("weather.gov sent no hours")?
        .iter()
        .filter_map(period)
        .collect();
    let first = periods.first().ok_or("weather.gov sent no hours")?;

    let now = Now {
        temp_f: first.temp_f,
        feels_f: feels_like(first.temp_f, first.wind_mph, first.humidity),
        desc: first.words.clone(),
        humidity: first.humidity,
        wind_mph: first.wind_mph,
        wind_dir: first.wind_dir.clone(),
        code: code_for(&first.icon, &first.words),
        // the hourly forecast carries none of these
        more: Default::default(),
    };

    let mut days: Vec<Day> = Vec::new();
    let mut dates: Vec<&str> = periods.iter().map(|p| p.date.as_str()).collect();
    dates.dedup();
    for date in dates.into_iter().take(3) {
        let of_day: Vec<&Period> = periods.iter().filter(|p| p.date == date).collect();
        let mut hours: Vec<Hour> = of_day
            .iter()
            .filter(|p| p.hour % 3 == 0)
            .map(|p| slot(p))
            .collect();
        if hours.is_empty() {
            // late evening: no three-hour mark is left, show the hour itself
            hours.push(slot(of_day[0]));
        }
        let ymd = (
            date.get(0..4).and_then(|s| s.parse().ok()),
            date.get(5..7).and_then(|s| s.parse().ok()),
            date.get(8..10).and_then(|s| s.parse().ok()),
        );
        let sun_times = match ymd {
            (Some(y), Some(m), Some(d)) => {
                sun::times(y, m, d, spot.lat, spot.lon, of_day[0].offset_min)
            }
            _ => None,
        };
        let (sunrise, sunset) = match sun_times {
            Some((up, down)) => (sun::clock(up), sun::clock(down)),
            None => (String::new(), String::new()),
        };
        days.push(Day {
            date: date.to_string(),
            max_f: of_day.iter().map(|p| p.temp_f).max().unwrap_or(0),
            min_f: of_day.iter().map(|p| p.temp_f).min().unwrap_or(0),
            sunrise,
            sunset,
            hours,
        });
    }

    let local = (now_epoch + first.offset_min as i64 * 60).rem_euclid(86_400) / 60;
    Ok(Report {
        place: spot.label.clone(),
        now,
        days,
        local_minute: Some(local as u32),
        utc_offset_min: Some(first.offset_min),
        coords: Some((spot.lat, spot.lon)),
        source: NAME.to_string(),
    })
}

/// Fetch a forecast for a typed place.
pub fn fetch(place: &str) -> Result<Report, String> {
    if place.trim().is_empty() {
        return Err("needs a zip or city typed in".to_string());
    }
    fetch_at(&crate::geo::find(place)?)
}

/// Fetch a forecast for a place already looked up.
pub fn fetch_at(spot: &Spot) -> Result<Report, String> {
    let points = crate::weather::get_any(&points_url(spot.lat, spot.lon))?;
    let hourly = crate::weather::get(&hourly_url(&points)?)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    parse(&hourly, spot, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hourly_forecast_must_be_at_weather_gov() {
        for bad in [
            "file:///etc/passwd",
            "http://api.weather.gov/gridpoints/SEW/125,68/forecast/hourly",
            "https://api.weather.gov.evil.example/x",
            "https://evil.example/https://api.weather.gov/",
            "https://api.weather.gov/x{1,2}",
        ] {
            let body = format!(r#"{{"properties":{{"forecastHourly":"{bad}"}}}}"#);
            assert!(hourly_url(&body).is_err(), "{bad}");
        }
    }
    use crate::weather::{kind_for, Kind};

    const POINTS: &str = include_str!("../tests/fixtures/nws_points_seattle.json");
    const HOURLY: &str = include_str!("../tests/fixtures/nws_hourly_seattle.json");
    /// 2026-12-01 17:45 UTC, 9:45 in the morning in Seattle.
    const NOW: i64 = 1_796_147_100;

    fn seattle() -> crate::weather::Report {
        let spot = Spot {
            label: "Seattle, Washington".into(),
            lat: 47.6062,
            lon: -122.3321,
        };
        parse(HOURLY, &spot, NOW).unwrap()
    }

    #[test]
    fn the_point_lookup_names_the_hourly_forecast() {
        assert_eq!(
            hourly_url(POINTS).unwrap(),
            "https://api.weather.gov/gridpoints/SEW/125,68/forecast/hourly"
        );
    }

    #[test]
    fn a_point_outside_the_us_says_why() {
        let body = r#"{"title":"Data Unavailable For Requested Point","status":404,
            "detail":"Unable to provide data for requested point 51.5074,-0.1278"}"#;
        let err = hourly_url(body).unwrap_err();
        assert!(err.contains("Unable to provide data"), "{err}");
    }

    #[test]
    fn the_point_address_keeps_four_decimals() {
        assert_eq!(
            points_url(47.60621, -122.33207),
            "https://api.weather.gov/points/47.6062,-122.3321"
        );
    }

    #[test]
    fn the_first_hour_is_now() {
        let r = seattle();
        assert_eq!(r.place, "Seattle, Washington");
        assert_eq!(r.source, "weather.gov");
        assert_eq!(r.now.temp_f, 49);
        assert_eq!(r.now.humidity, 89);
        assert_eq!(r.now.wind_mph, 12);
        assert_eq!(r.now.wind_dir, "S");
        assert_eq!(r.now.desc, "Chance Light Rain");
        // 49 degrees in a 12 mph wind feels colder
        assert!(
            r.now.feels_f < 49 && r.now.feels_f > 38,
            "{}",
            r.now.feels_f
        );
        assert_eq!(r.local_minute, Some(9 * 60 + 45));
    }

    #[test]
    fn hours_are_grouped_into_three_days_of_three_hour_slots() {
        let r = seattle();
        assert_eq!(r.days.len(), 3);
        assert_eq!(r.days[0].date, "2026-12-01");
        assert_eq!(r.days[2].date, "2026-12-03");
        // the service starts at the current hour, 8 in the morning here
        let today: Vec<u32> = r.days[0].hours.iter().map(|h| h.hour).collect();
        assert_eq!(today, [9, 12, 15, 18, 21]);
        assert_eq!(r.days[1].hours.len(), 8);
        let noon = &r.days[0].hours[1];
        assert_eq!((noon.temp_f, noon.rain_pct), (49, 35));
        assert_eq!((r.days[0].max_f, r.days[0].min_f), (50, 45));
    }

    #[test]
    fn sun_times_are_worked_out_for_each_day() {
        let r = seattle();
        let up = crate::weather::clock_minutes(&r.days[0].sunrise).unwrap();
        let down = crate::weather::clock_minutes(&r.days[0].sunset).unwrap();
        assert!(up.abs_diff(7 * 60 + 36) <= 3, "{}", r.days[0].sunrise);
        assert!(down.abs_diff(16 * 60 + 19) <= 3, "{}", r.days[0].sunset);
    }

    const ICONS: &str = "https://api.weather.gov/icons/land";

    #[test]
    fn the_services_own_icon_picks_the_picture() {
        for (icon, kind) in [
            ("day/skc", Kind::Sun),
            // the service says "Sunny" for a few clouds as often as for none
            ("night/few", Kind::Sun),
            ("day/sct", Kind::PartCloud),
            ("day/bkn", Kind::Cloud),
            ("night/ovc", Kind::Cloud),
            ("day/wind_few", Kind::Sun),
            ("day/wind_sct", Kind::PartCloud),
            ("day/fog", Kind::Fog),
            ("day/rain,40", Kind::Rain),
            ("day/rain_showers,70", Kind::Rain),
            ("night/fzra,30", Kind::Rain),
            ("day/snow,90", Kind::Snow),
            ("day/blizzard", Kind::Snow),
            ("night/rain_snow,60", Kind::Snow),
            ("day/tsra_sct,60", Kind::Thunder),
            // two icons for one hour: the first one counts
            ("day/rain_showers,30/tsra,60", Kind::Rain),
        ] {
            let url = format!("{ICONS}/{icon}?size=small");
            assert_eq!(kind_for(code_for(&url, "")), kind, "{icon}");
        }
    }

    #[test]
    fn a_chance_of_rain_is_drawn_as_the_service_draws_it() {
        let url = format!("{ICONS}/day/rain,40?size=small");
        assert_eq!(kind_for(code_for(&url, "Chance Light Rain")), Kind::Rain);
    }

    #[test]
    fn the_words_say_how_hard_and_stand_in_for_a_missing_icon() {
        use crate::weather::heaviness;
        let rain = format!("{ICONS}/day/rain,90");
        assert!(heaviness(code_for(&rain, "Heavy Rain")) > heaviness(code_for(&rain, "Rain")));
        assert!(heaviness(code_for(&rain, "Rain")) > heaviness(code_for(&rain, "Light Rain")));
        for (words, kind) in [
            ("Sunny", Kind::Sun),
            ("Mostly Clear", Kind::PartCloud),
            ("Mostly Cloudy", Kind::Cloud),
            ("Patchy Fog", Kind::Fog),
            ("Chance Light Rain", Kind::Rain),
            ("Heavy Snow", Kind::Snow),
            ("Showers And Thunderstorms", Kind::Thunder),
        ] {
            assert_eq!(kind_for(code_for("", words)), kind, "{words}");
            assert_eq!(
                kind_for(code_for("https://example.invalid/new_thing", words)),
                kind
            );
        }
    }

    #[test]
    fn the_fixture_reads_as_rain_now() {
        // its first hour is "Chance Light Rain" with the icon rain,40
        assert_eq!(kind_for(seattle().now.code), Kind::Rain);
    }

    #[test]
    fn wind_and_heat_change_how_it_feels() {
        assert!(feels_like(30, 15, 50) < 30);
        assert_eq!(feels_like(60, 10, 50), 60);
        assert!(feels_like(95, 5, 70) > 95);
    }

    #[test]
    fn wind_speed_is_read_from_words() {
        assert_eq!(wind_mph("12 mph"), 12);
        assert_eq!(wind_mph("5 to 10 mph"), 10);
        assert_eq!(wind_mph("calm"), 0);
    }

    #[test]
    fn late_in_the_evening_today_still_has_a_slot() {
        // 23:10 local: no three-hour slot is left in the day
        let late = HOURLY.replace("2026-12-01T", "2026-11-30T");
        let hour = |h: u32| format!("2026-11-30T{h:02}:00:00-08:00");
        let mut doc: serde_json::Value = serde_json::from_str(&late).unwrap();
        let periods = doc["properties"]["periods"].as_array_mut().unwrap();
        periods.retain(|p| {
            let start = p["startTime"].as_str().unwrap();
            !start.starts_with("2026-11-30T") || start == hour(23)
        });
        let spot = Spot {
            label: "Seattle".into(),
            lat: 47.6,
            lon: -122.3,
        };
        let r = parse(&doc.to_string(), &spot, NOW).unwrap();
        assert_eq!(r.days[0].date, "2026-11-30");
        assert_eq!(r.days[0].hours.len(), 1);
        assert_eq!(r.days[0].hours[0].hour, 23);
    }
}
