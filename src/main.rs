use textual_rs::App;
use witt::ui::{WeatherScreen, CSS};
use witt::weather::Units;

const HELP: &str = "\
witt [place]

  place     a US zip code or a city name; leave it out to go by your IP address
  --still   start with the falling rain and snow switched off
  --metric  Celsius, km/h, hPa and km (also --celsius, -c)
  --uk      Celsius and hPa, with mph and miles
  --fahrenheit  Fahrenheit, mph, inHg and miles (also -f)

Without one of those three, the units are the ones you last chose with
Ctrl+U.

Pictures are drawn in true pixels on Kitty and on Konsole 26.04 or newer,
and in half blocks elsewhere. To choose, set TEXTUAL_IMAGE_PROTOCOL to
kitty, sixel, iterm2 or halfblocks.

Keys: Enter loads what you typed, Ctrl+R refreshes, Ctrl+T switches the
falling rain and snow on or off, Ctrl+S saves the place on screen or
unsaves it, Ctrl+F lists the saved places, Ctrl+U goes round Fahrenheit,
British and metric units, Ctrl+Q quits.";

/// What the command line asked for.
struct Options {
    place: String,
    still: bool,
    units: Units,
    /// Whether the units were asked for, or are only the default.
    units_asked: bool,
}

/// The units a switch asks for, if it is one of those.
fn units_switch(arg: &str) -> Option<Units> {
    match arg {
        "--metric" | "--celsius" | "-c" => Some(Units::Metric),
        "--uk" => Some(Units::Uk),
        "--fahrenheit" | "-f" => Some(Units::Imperial),
        _ => None,
    }
}

/// The switches, and the place made of every other word.
fn options(args: &[String]) -> Options {
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--still" && units_switch(a).is_none())
        .collect();
    let asked = args.iter().find_map(|a| units_switch(a));
    Options {
        place: witt::geo::clean(&words.join(" ")),
        still: args.iter().any(|a| a == "--still"),
        units: asked.unwrap_or_default(),
        units_asked: asked.is_some(),
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let asked = options(&args);
    let units_file = witt::favorites::path().map(|f| witt::settings::units_beside(&f));
    let units = match (&units_file, asked.units_asked) {
        (Some(file), false) => witt::settings::units(file).unwrap_or_default(),
        _ => asked.units,
    };
    let mut app = App::new(move || {
        Box::new(
            WeatherScreen::new(&asked.place)
                .with_motion(!asked.still)
                .with_units(units)
                .with_units_file(units_file.clone())
                .with_favorites_file(witt::favorites::path()),
        )
    })
    .with_css(CSS);
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_on_the_command_line_is_cleaned() {
        let args = [
            "Los".to_string(),
            "Angeles\x1b[2J".to_string(),
            "A".repeat(500),
        ];
        let place = options(&args).place;
        assert!(place.starts_with("Los Angeles[2J A"), "{place}");
        assert_eq!(place.chars().count(), witt::geo::LONGEST);
    }
    use witt::weather::Units;

    fn opts(line: &str) -> Options {
        options(
            &line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn the_switches_come_out_of_the_place() {
        let plain = opts("New York");
        assert_eq!(
            (plain.place.as_str(), plain.still, plain.units),
            ("New York", false, Units::Imperial)
        );
        let both = opts("--metric London --still");
        assert_eq!(
            (both.place.as_str(), both.still, both.units),
            ("London", true, Units::Metric)
        );
        assert_eq!(opts("--celsius Leeds").units, Units::Metric);
        assert_eq!(opts("-c Leeds").place, "Leeds");
        let uk = opts("--uk Leeds");
        assert_eq!((uk.place.as_str(), uk.units), ("Leeds", Units::Uk));
        // nothing asked: whatever was kept last time
        assert!(!opts("Leeds").units_asked && opts("--uk").units_asked);
        assert!(opts("--fahrenheit Leeds").units_asked);
        assert_eq!(opts("--fahrenheit Leeds").units, Units::Imperial);
    }
}
