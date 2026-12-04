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

/// The most characters a place is typed or saved with.
pub const LONGEST: usize = 80;

/// What was typed, made fit to show and to look up: characters that are
/// not for reading are dropped, spaces of any kind become one space, and
/// it is cut at [`LONGEST`]. Everything typed, read from the saved places
/// or given on the command line goes through here first.
pub fn clean(typed: &str) -> String {
    let unseen = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let readable: String = typed
        .chars()
        .filter(|&c| c.is_whitespace() || !(c.is_control() || unseen(c)))
        .collect();
    let spaced = readable.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = spaced.chars().take(LONGEST).collect();
    cut.trim_end().to_string()
}

/// `text` written so that it is one part of a web address and nothing
/// more: every byte but letters, digits and `-._~` is percent-encoded,
/// and spaces between words become `+`.
pub fn encoded(text: &str) -> String {
    let word = |word: &str| {
        let mut out = String::new();
        for byte in word.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    out.push(byte as char)
                }
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    };
    let words: Vec<String> = text.split_whitespace().map(word).collect();
    words.join("+")
}

/// The geocoder address for what the user typed.
pub fn url_for(place: &str) -> String {
    let place = place.trim();
    // the lookup takes a name alone; what follows a comma chooses among
    // the places of that name, in `parse`
    let name = place.split(',').next().unwrap_or(place);
    let name = encoded(name);
    let country = if is_zip(place) { "&countryCode=US" } else { "" };
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={name}{country}&count=10&language=en&format=json"
    )
}

/// What to look up for what was typed: a US state means its capital.
pub fn settled(place: &str) -> String {
    let typed = place.split_whitespace().collect::<Vec<_>>().join(" ");
    match STATES
        .iter()
        .find(|(state, _)| state.eq_ignore_ascii_case(&typed))
    {
        Some((state, capital)) => format!("{capital}, {state}"),
        None => typed,
    }
}

/// What a region after a comma may be called in the lookup's answers,
/// likeliest first: "TX" is Texas, "UK" is GB, and anything is itself.
fn region_names(region: &str) -> Vec<String> {
    let mut names = Vec::new();
    if let Some((_, state)) = POSTAL
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(region))
    {
        names.push(state.to_string());
    }
    match region.to_ascii_lowercase().as_str() {
        "uk" | "britain" | "great britain" => names.push("GB".to_string()),
        "usa" | "america" => names.push("US".to_string()),
        _ => {}
    }
    names.push(region.to_string());
    names
}

/// The two letters the post office gives each state.
const POSTAL: [(&str, &str); 51] = [
    ("AL", "Alabama"),
    ("AK", "Alaska"),
    ("AZ", "Arizona"),
    ("AR", "Arkansas"),
    ("CA", "California"),
    ("CO", "Colorado"),
    ("CT", "Connecticut"),
    ("DE", "Delaware"),
    ("DC", "District of Columbia"),
    ("FL", "Florida"),
    ("GA", "Georgia"),
    ("HI", "Hawaii"),
    ("ID", "Idaho"),
    ("IL", "Illinois"),
    ("IN", "Indiana"),
    ("IA", "Iowa"),
    ("KS", "Kansas"),
    ("KY", "Kentucky"),
    ("LA", "Louisiana"),
    ("ME", "Maine"),
    ("MD", "Maryland"),
    ("MA", "Massachusetts"),
    ("MI", "Michigan"),
    ("MN", "Minnesota"),
    ("MS", "Mississippi"),
    ("MO", "Missouri"),
    ("MT", "Montana"),
    ("NE", "Nebraska"),
    ("NV", "Nevada"),
    ("NH", "New Hampshire"),
    ("NJ", "New Jersey"),
    ("NM", "New Mexico"),
    ("NY", "New York"),
    ("NC", "North Carolina"),
    ("ND", "North Dakota"),
    ("OH", "Ohio"),
    ("OK", "Oklahoma"),
    ("OR", "Oregon"),
    ("PA", "Pennsylvania"),
    ("RI", "Rhode Island"),
    ("SC", "South Carolina"),
    ("SD", "South Dakota"),
    ("TN", "Tennessee"),
    ("TX", "Texas"),
    ("UT", "Utah"),
    ("VT", "Vermont"),
    ("VA", "Virginia"),
    ("WA", "Washington"),
    ("WV", "West Virginia"),
    ("WI", "Wisconsin"),
    ("WY", "Wyoming"),
];

/// The states and their capitals. The place lookup knows towns, not
/// states: asked for one it answers with a park or a village abroad.
/// Left out are the names that are a well known city first: New York,
/// Washington, and Georgia, which is also a country.
const STATES: [(&str, &str); 47] = [
    ("Alabama", "Montgomery"),
    ("Alaska", "Juneau"),
    ("Arizona", "Phoenix"),
    ("Arkansas", "Little Rock"),
    ("California", "Sacramento"),
    ("Colorado", "Denver"),
    ("Connecticut", "Hartford"),
    ("Delaware", "Dover"),
    ("Florida", "Tallahassee"),
    ("Hawaii", "Honolulu"),
    ("Idaho", "Boise"),
    ("Illinois", "Springfield"),
    ("Indiana", "Indianapolis"),
    ("Iowa", "Des Moines"),
    ("Kansas", "Topeka"),
    ("Kentucky", "Frankfort"),
    ("Louisiana", "Baton Rouge"),
    ("Maine", "Augusta"),
    ("Maryland", "Annapolis"),
    ("Massachusetts", "Boston"),
    ("Michigan", "Lansing"),
    ("Minnesota", "Saint Paul"),
    ("Mississippi", "Jackson"),
    ("Missouri", "Jefferson City"),
    ("Montana", "Helena"),
    ("Nebraska", "Lincoln"),
    ("Nevada", "Carson City"),
    ("New Hampshire", "Concord"),
    ("New Jersey", "Trenton"),
    ("New Mexico", "Santa Fe"),
    ("North Carolina", "Raleigh"),
    ("North Dakota", "Bismarck"),
    ("Ohio", "Columbus"),
    ("Oklahoma", "Oklahoma City"),
    ("Oregon", "Salem"),
    ("Pennsylvania", "Harrisburg"),
    ("Rhode Island", "Providence"),
    ("South Carolina", "Columbia"),
    ("South Dakota", "Pierre"),
    ("Tennessee", "Nashville"),
    ("Texas", "Austin"),
    ("Utah", "Salt Lake City"),
    ("Vermont", "Montpelier"),
    ("Virginia", "Richmond"),
    ("West Virginia", "Charleston"),
    ("Wisconsin", "Madison"),
    ("Wyoming", "Cheyenne"),
];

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
    let hits = root.get("results").and_then(Value::as_array);
    let first = hits
        .and_then(|hits| hits.first())
        .ok_or_else(|| format!("{NOT_FOUND}{place}"))?;
    // "Paris, Texas": the one whose state or country is what follows
    // the comma, if there is one
    let region = place
        .split_once(',')
        .map(|(_, region)| region.trim())
        .filter(|region| !region.is_empty());
    let hit = match region {
        None => first,
        Some(region) => {
            let in_region = |want: &str| {
                hits.into_iter().flatten().find(|hit| {
                    ["admin1", "country", "country_code"].iter().any(|key| {
                        hit.get(key)
                            .and_then(Value::as_str)
                            .is_some_and(|have| have.eq_ignore_ascii_case(want))
                    })
                })
            };
            // none of them there: say so, and not the first of the name,
            // which would put the wrong town's name on the forecast
            region_names(region)
                .iter()
                .find_map(|want| in_region(want))
                .ok_or_else(|| format!("{NOT_FOUND}{place}"))?
        }
    };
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
    let place = &settled(place);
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
    fn what_is_typed_is_cleaned_before_it_is_used() {
        // spare spaces go, and so does anything that is not for reading
        assert_eq!(clean("  Los   Angeles \t"), "Los Angeles");
        assert_eq!(clean("Tacoma\x1b[31m\x07\0\r\nWA"), "Tacoma[31m WA");
        assert_eq!(clean("\u{202e}Paris\u{200b}"), "Paris");
        // and it is no longer than a place name needs
        let long = "A".repeat(10_000);
        assert_eq!(clean(&long).chars().count(), LONGEST);
        let wide = "é".repeat(500);
        assert_eq!(clean(&wide).chars().count(), LONGEST);
        assert_eq!(clean(""), "");
    }

    #[test]
    fn a_typed_place_cannot_change_the_lookup_it_goes_into() {
        let url = url_for("x&count=999#frag?y=1%00");
        let query = url.split_once('?').unwrap().1;
        assert!(
            query.starts_with("name=x%26count%3D999%23frag%3Fy%3D1%2500&count=10"),
            "{url}"
        );
        // curl reads braces and brackets as many addresses in one
        let url = url_for("x{a,b}[1-9]");
        assert!(!url.contains(['{', '}', '[', ']']), "{url}");
        assert!(url_for("Zürich").contains("name=Z%C3%BCrich&"));
    }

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

    #[test]
    fn a_state_means_its_capital() {
        assert_eq!(settled("North Dakota"), "Bismarck, North Dakota");
        assert_eq!(settled("  texas "), "Austin, Texas");
        assert_eq!(settled("new   mexico"), "Santa Fe, New Mexico");
        // a city is left alone, and so are names that are a city first
        assert_eq!(settled("Seattle"), "Seattle");
        assert_eq!(settled("New York"), "New York");
        assert_eq!(settled("Washington"), "Washington");
        assert_eq!(settled("90210"), "90210");
    }

    #[test]
    fn a_region_after_a_comma_picks_among_namesakes() {
        let paris = r#"{"results":[
            {"name":"Paris","admin1":"Ile-de-France","country":"France","latitude":48.85,"longitude":2.35},
            {"name":"Paris","admin1":"Texas","country":"United States","latitude":33.66,"longitude":-95.55}]}"#;
        assert_eq!(parse(paris, "Paris").unwrap().label, "Paris, Ile-de-France");
        assert_eq!(parse(paris, "Paris, texas").unwrap().label, "Paris, Texas");
        assert_eq!(
            parse(paris, "Paris, France").unwrap().label,
            "Paris, Ile-de-France"
        );
        // a state may be its two letters, and a country its short name
        assert_eq!(parse(paris, "Paris, TX").unwrap().label, "Paris, Texas");
        assert_eq!(parse(paris, "paris,tx").unwrap().label, "Paris, Texas");
        let london = r#"{"results":[
            {"name":"London","admin1":"Ontario","country":"Canada","country_code":"CA","latitude":42.98,"longitude":-81.23},
            {"name":"London","admin1":"England","country":"United Kingdom","country_code":"GB","latitude":51.51,"longitude":-0.13}]}"#;
        assert_eq!(
            parse(london, "London, UK").unwrap().label,
            "London, England"
        );
        assert_eq!(
            parse(london, "London, GB").unwrap().label,
            "London, England"
        );
        // a region none of them is in is no place at all: better that
        // than the wrong Paris under the right weather
        let nowhere = parse(paris, "Paris, Mars").unwrap_err();
        assert!(nowhere.starts_with(NOT_FOUND), "{nowhere}");
        // only the name goes to the lookup, and it is asked for namesakes
        let url = url_for("Bismarck, North Dakota");
        assert!(
            url.contains("name=Bismarck&") && url.contains("count=10"),
            "{url}"
        );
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
