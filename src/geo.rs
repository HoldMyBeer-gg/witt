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
    let zip = place.len() == 5 && place.bytes().all(|b| b.is_ascii_digit());
    let country = if zip { "&countryCode=US" } else { "" };
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={name}{country}&count=1&language=en&format=json"
    )
}

/// Read the geocoder's answer. `place` is only for the error text.
pub fn parse(json: &str, place: &str) -> Result<Spot, String> {
    let root: Value =
        serde_json::from_str(json).map_err(|_| "the place lookup sent nonsense".to_string())?;
    let hit = root
        .get("results")
        .and_then(|r| r.get(0))
        .ok_or_else(|| format!("no place called {place}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
