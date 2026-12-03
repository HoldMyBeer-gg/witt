//! Turning a typed place into a point on the map, with the Open-Meteo
//! geocoder. Used by the sources that need coordinates.

use serde_json::Value;

/// A place with a name to show and a point to ask about.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
}

/// The geocoder address for what the user typed.
pub fn url_for(place: &str) -> String {
    let place = place.trim();
    let name = place.split_whitespace().collect::<Vec<_>>().join("+");
    let country = if is_zip(place) { "&countryCode=US" } else { "" };
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={name}{country}&count=1&language=en&format=json"
    )
}

/// Five digits: a United States zip code.
pub fn is_zip(place: &str) -> bool {
    let place = place.trim();
    place.len() == 5 && place.bytes().all(|b| b.is_ascii_digit())
}

const NOT_FOUND: &str = "no place called ";

/// What to tell the user when `place` is a zip and the lookup answered
/// that there is no such place. A weather source asked for a zip it does
/// not know answers for the middle of the country, so it must not be
/// asked. A lookup that failed some other way says nothing either way.
pub fn unknown_zip(place: &str, looked_up: &Result<Spot, String>) -> Option<String> {
    match looked_up {
        Err(why) if is_zip(place) && why.starts_with(NOT_FOUND) => {
            Some(format!("no US zip code {}", place.trim()))
        }
        _ => None,
    }
}

/// Read the geocoder's answer. `place` is only for the error text.
pub fn parse(json: &str, place: &str) -> Result<Spot, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|_| "the place lookup sent nonsense".to_string())?;
    let hit = root
        .get("results")
        .and_then(|r| r.get(0))
        .ok_or_else(|| format!("{NOT_FOUND}{place}"))?;
    let num = |key: &str| {
        hit.get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("the place lookup left out {key}"))
    };
    let name = hit.get("name").and_then(Value::as_str).unwrap_or(place);
    let region = hit.get("admin1").and_then(Value::as_str).unwrap_or("");
    let label = if region.is_empty() || region == name {
        name.to_string()
    } else {
        format!("{name}, {region}")
    };
    Ok(Spot {
        label,
        lat: num("latitude")?,
        lon: num("longitude")?,
    })
}

/// Look a place up over the network.
pub fn find(place: &str) -> Result<Spot, String> {
    parse(&crate::weather::get(&url_for(place))?, place)
}

/// Places already looked up, so a refresh does not ask again and a
/// place keeps one name for as long as the app runs.
#[derive(Default)]
pub struct Book {
    found: std::sync::Mutex<std::collections::HashMap<String, Spot>>,
}

impl Book {
    /// The spot for `place`: remembered if it was found before,
    /// otherwise from `lookup`, which gets a second try if it fails.
    pub fn find_with(
        &self,
        place: &str,
        lookup: impl Fn(&str) -> Result<Spot, String>,
    ) -> Result<Spot, String> {
        let key = place.trim().to_lowercase();
        if let Some(spot) = self.found.lock().ok().and_then(|f| f.get(&key).cloned()) {
            return Ok(spot);
        }
        let spot = lookup(place).or_else(|_| lookup(place))?;
        if let Ok(mut found) = self.found.lock() {
            found.insert(key, spot.clone());
        }
        Ok(spot)
    }
}

/// Look a place up, remembering the answer for the rest of the run.
pub fn find_once(place: &str) -> Result<Spot, String> {
    static BOOK: std::sync::OnceLock<Book> = std::sync::OnceLock::new();
    BOOK.get_or_init(Book::default).find_with(place, find)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zip_the_lookup_does_not_know_is_an_error_not_a_guess() {
        let nothing = parse(r#"{"generationtime_ms":0.1}"#, "11922");
        assert_eq!(
            unknown_zip("11922", &nothing).as_deref(),
            Some("no US zip code 11922")
        );
        // a name the lookup misses may still be one a weather source knows
        let nothing = parse(r#"{"generationtime_ms":0.1}"#, "Springfield Gardens");
        assert_eq!(unknown_zip("Springfield Gardens", &nothing), None);
        // a lookup that could not be reached says nothing about the zip
        assert_eq!(unknown_zip("11922", &Err("timed out".into())), None);
        // and a zip that was found is fine
        let found = parse(
            r#"{"results":[{"name":"Beverly Hills","admin1":"California","latitude":34.09,"longitude":-118.41}]}"#,
            "90210",
        );
        assert_eq!(unknown_zip("90210", &found), None);
    }

    const SEATTLE: &str = include_str!("../tests/fixtures/om_geo_seattle.json");

    #[test]
    fn a_city_becomes_a_labelled_point() {
        let spot = parse(SEATTLE, "Seattle").unwrap();
        assert_eq!(spot.label, "Seattle, Washington");
        assert!((spot.lat - 47.60621).abs() < 1e-4);
        assert!((spot.lon + 122.33207).abs() < 1e-4);
    }

    #[test]
    fn an_unknown_place_says_so() {
        let err = parse(r#"{"generationtime_ms":0.1}"#, "Zzzq").unwrap_err();
        assert!(err.contains("Zzzq"), "{err}");
    }

    #[test]
    fn the_search_address_is_built_from_what_was_typed() {
        let url = url_for("Los Angeles");
        assert!(url.contains("name=Los+Angeles"), "{url}");
        assert!(!url.contains("countryCode"), "{url}");
        // a bare five digit code is a US zip
        assert!(url_for("98101").contains("name=98101&countryCode=US"));
    }

    #[test]
    fn a_place_found_once_is_remembered_and_a_failure_is_tried_again() {
        use std::cell::Cell;
        let book = Book::default();
        let calls = Cell::new(0);
        let spot = Spot {
            label: "Seattle, Washington".into(),
            lat: 47.6,
            lon: -122.3,
        };
        let down = |_: &str| {
            calls.set(calls.get() + 1);
            Err("timed out".to_string())
        };
        // a failed lookup gets a second try straight away, then gives up
        assert!(book.find_with("Seattle", down).is_err());
        assert_eq!(calls.get(), 2);
        // and is not remembered as a failure
        let up = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(spot.clone())
        };
        assert_eq!(book.find_with("Seattle", up).unwrap(), spot);
        assert_eq!(calls.get(), 3);
        // found once, it is not asked for again, however it is typed
        assert_eq!(book.find_with(" seattle ", up).unwrap(), spot);
        assert_eq!(calls.get(), 3);
    }
}
