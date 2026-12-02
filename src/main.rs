use textual_rs::App;
use witt::ui::{WeatherScreen, CSS};

const HELP: &str = "\
witt [place]

  place     a US zip code or a city name; leave it out to go by your IP address
  --still   start with the falling rain and snow switched off

Pictures are drawn in true pixels on Kitty and on Konsole 26.04 or newer,
and in half blocks elsewhere. To choose, set TEXTUAL_IMAGE_PROTOCOL to
kitty, sixel, iterm2 or halfblocks.

Keys: Enter loads what you typed, Ctrl+R refreshes, Ctrl+T switches the
falling rain and snow on or off, Ctrl+Q quits.";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let still = args.iter().any(|a| a == "--still");
    let words: Vec<&str> = args
        .iter()
        .filter(|a| *a != "--still")
        .map(String::as_str)
        .collect();
    let place = words.join(" ");
    let mut app =
        App::new(move || Box::new(WeatherScreen::new(&place).with_motion(!still))).with_css(CSS);
    // Konsole draws true pixels well from 26.04 on, but has to be asked
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    if witt::term::konsole_wants_sixel(
        env("KONSOLE_VERSION").as_deref(),
        env("TMUX").is_some(),
        env("TEXTUAL_IMAGE_PROTOCOL").is_some(),
    ) {
        app = app.with_image_protocol(textual_rs::image::ImageProtocol::Sixel);
    }
    app.run()
}
