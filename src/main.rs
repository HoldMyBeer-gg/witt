use textual_rs::App;
use witt::ui::{WeatherScreen, CSS};
use witt::weather::Units;

const HELP: &str = "\
witt [place]

  place     a US zip code or a city name; leave it out to go by your IP address
  --still   start with the falling rain and snow switched off
  --metric  start in Celsius, km/h, hPa and km (also --celsius, -c)

Pictures are drawn in true pixels on Kitty and on Konsole 26.04 or newer,
and in half blocks elsewhere. To choose, set TEXTUAL_IMAGE_PROTOCOL to
kitty, sixel, iterm2 or halfblocks.

Keys: Enter loads what you typed, Ctrl+R refreshes, Ctrl+T switches the
falling rain and snow on or off, Ctrl+S saves the place on screen or
unsaves it, Ctrl+F lists the saved places, Ctrl+U switches between
Fahrenheit and Celsius, Ctrl+Q quits.";

/// What the command line asked for.
struct Options {
    place: String,
    still: bool,
    units: Units,
}

/// The switches, and the place made of every other word.
fn options(args: &[String]) -> Options {
    let metric = |a: &str| matches!(a, "--metric" | "--celsius" | "-c");
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--still" && !metric(a))
        .collect();
    Options {
        place: words.join(" "),
        still: args.iter().any(|a| a == "--still"),
        units: if args.iter().any(|a| metric(a)) {
            Units::Metric
        } else {
            Units::Imperial
        },
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let asked = options(&args);
    let mut app = App::new(move || {
        Box::new(
            WeatherScreen::new(&asked.place)
                .with_motion(!asked.still)
                .with_units(asked.units)
                .with_favorites_file(witt::favorites::path()),
        )
    })
    .with_css(CSS);
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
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
    }
}
