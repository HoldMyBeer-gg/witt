//! Sunrise and sunset from the date and the spot on the globe, for
//! sources that do not send them.

/// Which day of the year a date is, counting January the first as 1.
pub fn day_of_year(year: i32, month: u32, day: u32) -> u32 {
    const BEFORE: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let extra = u32::from(leap && month > 2);
    BEFORE[(month.clamp(1, 12) - 1) as usize] + day + extra
}

/// How many minutes the sun runs ahead of a steady clock, at `g`
/// radians through the year.
fn equation_of_time(g: f64) -> f64 {
    229.18
        * (0.000075 + 0.001868 * g.cos()
            - 0.032077 * g.sin()
            - 0.014615 * (2.0 * g).cos()
            - 0.040849 * (2.0 * g).sin())
}

/// Sunrise and sunset in minutes after local midnight, by the NOAA
/// formula, good to a couple of minutes. `offset_min` is the local
/// clock's lead on UTC. None when the sun does not rise or set that day.
pub fn times(
    year: i32,
    month: u32,
    day: u32,
    lat: f64,
    lon: f64,
    offset_min: i32,
) -> Option<(u32, u32)> {
    let n = day_of_year(year, month, day) as f64;
    let g = 2.0 * std::f64::consts::PI / 365.0 * (n - 1.0);
    let eqtime = equation_of_time(g);
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let lat = lat.to_radians();
    // 90.833 degrees: the sun's upper edge on the horizon, with refraction
    let cos_ha = 90.833f64.to_radians().cos() / (lat.cos() * decl.cos()) - lat.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha = cos_ha.acos().to_degrees();
    let local =
        |utc_minutes: f64| (utc_minutes + offset_min as f64).round().rem_euclid(1440.0) as u32;
    Some((
        local(720.0 - 4.0 * (lon + ha) - eqtime),
        local(720.0 - 4.0 * (lon - ha) - eqtime),
    ))
}

/// When the sun is highest at a longitude, in minutes after midnight
/// UTC of that date. East of Greenwich it can fall on the day before by
/// the UTC clock, and is then below zero.
pub fn noon_utc(year: i32, month: u32, day: u32, lon: f64) -> f64 {
    let n = day_of_year(year, month, day) as f64;
    let g = 2.0 * std::f64::consts::PI / 365.0 * (n - 1.0);
    720.0 - 4.0 * lon - equation_of_time(g)
}

/// Minutes after midnight as "07:36 AM".
pub fn clock(minutes: u32) -> String {
    let (h, m) = (minutes / 60 % 24, minutes % 60);
    let half = if h < 12 { "AM" } else { "PM" };
    let h12 = if h % 12 == 0 { 12 } else { h % 12 };
    format!("{h12:02}:{m:02} {half}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seattle_on_the_first_of_december() {
        // published times: up 07:36, down 16:19, Pacific standard time
        let (up, down) = times(2026, 12, 1, 47.6062, -122.3321, -480).unwrap();
        assert!(up.abs_diff(7 * 60 + 36) <= 3, "sunrise at minute {up}");
        assert!(down.abs_diff(16 * 60 + 19) <= 3, "sunset at minute {down}");
    }

    #[test]
    fn the_sun_is_highest_over_seattle_at_about_eight_in_the_evening_utc() {
        // published solar noon on the first of December: 11:58 Pacific
        // standard time, which is 19:58 UTC
        let noon = noon_utc(2026, 12, 1, -122.3321);
        assert!((noon - (19.0 * 60.0 + 58.0)).abs() <= 2.0, "noon at {noon}");
        // east of Greenwich it comes before midday UTC, and far enough
        // east it is on the day before by the UTC clock
        assert!(noon_utc(2026, 12, 1, 139.69) < 4.0 * 60.0);
    }

    #[test]
    fn the_pole_in_winter_has_no_sunrise() {
        assert_eq!(times(2026, 12, 21, 89.0, 0.0, 0), None);
    }

    #[test]
    fn minutes_read_as_a_twelve_hour_clock() {
        assert_eq!(clock(456), "07:36 AM");
        assert_eq!(clock(979), "04:19 PM");
        assert_eq!(clock(0), "12:00 AM");
        assert_eq!(clock(12 * 60 + 5), "12:05 PM");
    }

    #[test]
    fn days_are_counted_from_new_year() {
        assert_eq!(day_of_year(2026, 1, 1), 1);
        assert_eq!(day_of_year(2026, 12, 31), 365);
        assert_eq!(day_of_year(2028, 12, 31), 366);
    }
}
