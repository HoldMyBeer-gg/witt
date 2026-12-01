//! Renders the screen for a place off screen and prints every cell, so
//! a script can turn it into a picture.
use ratatui::style::{Color, Modifier};
use textual_rs::TestApp;
use weather_tui::ui::{Status, WeatherScreen, CSS};

fn hex(c: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("{r:02x}{g:02x}{b:02x}"),
        _ => "-".to_string(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let place = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let status = match weather_tui::weather::fetch(&place) {
        Ok(report) => Status::Ready(report),
        Err(why) => Status::Failed(why),
    };
    let (w, h) = (100u16, 34u16);
    let app = TestApp::new_styled(w, h, CSS, move || {
        Box::new(WeatherScreen::with_status(&place, status))
    });
    let buf = app.buffer();
    println!("{w} {h}");
    for y in 0..h {
        for x in 0..w {
            let c = &buf[(x, y)];
            let flags = u8::from(c.modifier.contains(Modifier::BOLD))
                + 2 * u8::from(c.modifier.contains(Modifier::DIM));
            println!("{} {} {} {}", hex(c.fg), hex(c.bg), flags, c.symbol());
        }
    }
}
