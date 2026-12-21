use crossterm::event::{KeyCode, KeyModifiers};
use std::sync::Arc;
use textual_rs::TestApp;
use witt::ui::{Fetcher, Status, WeatherScreen, CSS};
use witt::weather;

const SEATTLE: &str = include_str!("fixtures/seattle.json");

fn screen_text(app: &TestApp) -> String {
    let buf = app.buffer();
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A fetcher for tests: no network, always this answer.
fn answering(result: Result<weather::Report, String>) -> Fetcher {
    Arc::new(move |_place: &str| result.clone())
}

fn offline() -> Fetcher {
    answering(Err("no network in tests".into()))
}

fn app_with(cols: u16, rows: u16, status: Status) -> TestApp {
    TestApp::new_styled(cols, rows, CSS, move || {
        Box::new(WeatherScreen::with_status("Seattle", status).with_fetcher(offline()))
    })
}

/// Workers need a LocalSet to run on.
async fn local<F: std::future::Future>(body: F) -> F::Output {
    tokio::task::LocalSet::new().run_until(body).await
}

/// Let workers finish and the screen settle until `want` shows up.
async fn wait_for(app: &mut TestApp, want: &str) -> String {
    let seen = app
        .pilot()
        .settle_until(
            |app| screen_text(app).contains(want),
            std::time::Duration::from_secs(2),
        )
        .await;
    assert!(seen, "never saw {want:?} in:\n{}", screen_text(app));
    screen_text(app)
}

/// A card's right edge anywhere below the place box, which has a
/// frame of the same kind on rows 1 to 3.
fn has_card_frames(text: &str) -> bool {
    text.lines().skip(4).any(|line| line.contains('▕'))
}

fn has_braille(text: &str) -> bool {
    text.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c))
}

#[tokio::test]
async fn a_roomy_screen_shows_the_sky_the_curve_and_three_cards() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(100, 34, Status::Ready(report));
        let text = screen_text(&app);
        for want in [
            "Seattle, Washington",
            "feels 48°F",
            "Overcast",
            "Wind S 19 mph",
            "Humidity 77%",
            "12am",
            "12pm",
            "9pm",
            "82%",
            "Mon 11/30",
            "Tue 12/01",
            "Wed 12/02",
            "52° / 45°",
        ] {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
        // the temperature is drawn as big pixels, not typed
        assert!(!text.contains("53°F"), "{text}");
        assert!(text.contains('▀'), "no sky in:\n{text}");
        assert!(has_braille(&text), "no curve in:\n{text}");
        assert_eq!(text.matches("° / ").count(), 3, "{text}");
        assert!(has_card_frames(&text), "no card border in:\n{text}");
    })
    .await;
}

#[tokio::test]
async fn the_sky_is_painted_in_true_colour() {
    local(async {
        use ratatui::style::Color;
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(100, 34, Status::Ready(report));
        // row 4 is the first forecast row, under the header and the place box
        let cell = &app.buffer()[(98, 4)];
        assert_eq!(cell.symbol(), "▀");
        assert!(matches!(cell.fg, Color::Rgb(..)), "{:?}", cell.fg);
        assert!(matches!(cell.bg, Color::Rgb(..)), "{:?}", cell.bg);
    })
    .await;
}

#[tokio::test]
async fn a_short_screen_keeps_the_numbers_and_drops_the_curve() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(100, 24, Status::Ready(report));
        let text = screen_text(&app);
        for want in [
            "Seattle, Washington",
            "12pm",
            "82%",
            "Mon 11/30",
            "Wed 12/02",
        ] {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
        assert!(!has_braille(&text), "{text}");
        assert!(!has_card_frames(&text), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_narrow_screen_types_the_temperature() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(60, 34, Status::Ready(report));
        let text = screen_text(&app);
        assert!(text.contains("53°F  feels 48°F"), "{text}");
        assert!(text.contains("Mon 11/30"), "{text}");
        assert!(!has_card_frames(&text), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_failed_fetch_shows_the_reason() {
    local(async {
        let app = app_with(90, 30, Status::Failed("Unknown location".into()));
        let text = screen_text(&app);
        assert!(text.contains("Unknown location"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn enter_in_the_place_box_loads_that_place() {
    local(async {
        // the fetch waits at a gate, so "Loading" can be seen first
        let (open, gate) = std::sync::mpsc::channel::<()>();
        let gate = std::sync::Mutex::new(gate);
        let mut tacoma = weather::parse(SEATTLE).unwrap();
        tacoma.place = "Tacoma, Washington".into();
        let fetcher: Fetcher = Arc::new(move |place: &str| {
            let _ = gate.lock().unwrap().recv();
            assert_eq!(place, "Tacoma");
            Ok(tacoma.clone())
        });
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = TestApp::new_styled(90, 30, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report)).with_fetcher(fetcher),
            )
        });
        {
            let mut pilot = app.pilot();
            pilot.type_text("Tacoma").await;
            pilot.press(KeyCode::Enter).await;
        }
        let text = screen_text(&app);
        assert!(text.contains("Loading Tacoma"), "{text}");
        assert!(!text.contains("Seattle, Washington"), "{text}");

        open.send(()).unwrap();
        wait_for(&mut app, "Tacoma, Washington").await;
    })
    .await;
}

#[tokio::test]
async fn the_first_forecast_is_fetched_when_the_screen_appears() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = TestApp::new_styled(100, 34, CSS, move || {
            Box::new(WeatherScreen::new("Seattle").with_fetcher(answering(Ok(report))))
        });
        let text = wait_for(&mut app, "Seattle, Washington").await;
        assert!(text.contains("via wttr.in"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_failed_refresh_leaves_the_forecast_up_with_a_note() {
    use crossterm::event::KeyModifiers;
    local(async {
        let mut app = app_with(100, 34, Status::Ready(weather::parse(SEATTLE).unwrap()));
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        let text = wait_for(&mut app, "refresh failed").await;
        assert!(text.contains("Seattle, Washington"), "{text}");
        assert!(!text.contains("no network in tests"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_footer_lists_the_screens_keys() {
    local(async {
        let app = app_with(100, 34, Status::Ready(weather::parse(SEATTLE).unwrap()));
        let text = screen_text(&app);
        let footer = text.lines().last().unwrap();
        for want in [
            "Ctrl+R", "Refresh", "Ctrl+T", "Motion", "Ctrl+D", "View", "Ctrl+Q", "Quit",
        ] {
            assert!(footer.contains(want), "no {want} in footer: {footer:?}");
        }
        // the header no longer has to carry them
        assert!(!text.lines().next().unwrap().contains("Ctrl+R"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_tiny_terminal_does_not_panic() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        for (w, h) in [(12, 6), (1, 1), (200, 6), (30, 60), (71, 31), (79, 26)] {
            let _ = app_with(w, h, Status::Ready(report.clone()));
        }
    })
    .await;
}

fn hero_cells(app: &TestApp) -> Vec<String> {
    let buf = app.buffer();
    let mut cells = Vec::new();
    for y in 3..11 {
        for x in 0..buf.area.width {
            let c = &buf[(x, y)];
            cells.push(format!("{}{:?}{:?}", c.symbol(), c.fg, c.bg));
        }
    }
    cells
}

fn pouring() -> weather::Report {
    let mut report = weather::parse(SEATTLE).unwrap();
    report.now.code = 308;
    report.now.desc = "Heavy rain".into();
    report
}

#[tokio::test]
async fn ctrl_t_switches_the_falling_rain_off_and_on() {
    local(async {
        use crossterm::event::KeyModifiers;
        let mut app = app_with(100, 34, Status::Ready(pouring()));
        let raining = hero_cells(&app);
        app.pilot()
            .press_with_modifiers(KeyCode::Char('t'), KeyModifiers::CONTROL)
            .await;
        let still = hero_cells(&app);
        assert_ne!(raining, still, "the rain did not stop");
        app.pilot()
            .press_with_modifiers(KeyCode::Char('t'), KeyModifiers::CONTROL)
            .await;
        assert_eq!(raining, hero_cells(&app));
        assert!(screen_text(&app).contains("Motion"));
    })
    .await;
}

#[tokio::test]
async fn a_still_screen_has_no_rain_in_the_sky() {
    local(async {
        let moving = app_with(100, 34, Status::Ready(pouring()));
        let still = TestApp::new_styled(100, 34, CSS, || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(pouring()))
                    .with_motion(false)
                    .with_fetcher(offline()),
            )
        });
        assert_ne!(hero_cells(&moving), hero_cells(&still));
    })
    .await;
}

#[tokio::test]
async fn the_readings_stay_readable_in_the_rain() {
    local(async {
        let app = app_with(100, 34, Status::Ready(pouring()));
        let text = screen_text(&app);
        for want in ["Seattle, Washington", "Heavy rain", "Wind S 19 mph"] {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
    })
    .await;
}

#[tokio::test]
async fn the_curve_and_the_cards_sit_on_the_panel_colour() {
    local(async {
        use ratatui::style::Color;
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(100, 34, Status::Ready(report));
        let buf = app.buffer();
        // the last column of the forecast is never drawn on
        let panel = buf[(99, 14)].bg;
        assert_ne!(panel, Color::Reset);
        let mut curve = 0;
        for y in 12..33 {
            for x in 0..100 {
                let cell = &buf[(x, y)];
                let ch = cell.symbol().chars().next().unwrap_or(' ');
                if ('\u{2801}'..='\u{28FF}').contains(&ch) {
                    curve += 1;
                    assert_eq!(cell.bg, panel, "curve cell at {x},{y}");
                }
                assert_ne!(cell.bg, Color::Reset, "bare background at {x},{y}");
                if ('\u{2580}'..='\u{259F}').contains(&ch) && cell.fg == Color::Reset {
                    // a dim empty rain bar is the only block left in plain ink
                    assert_eq!(ch, '▁', "bare ink at {x},{y}: {ch:?}");
                }
            }
        }
        assert!(curve > 0);
    })
    .await;
}

#[tokio::test]
async fn a_long_description_wraps_inside_a_narrow_card() {
    local(async {
        let mut report = weather::parse(SEATTLE).unwrap();
        for hour in &mut report.days[0].hours {
            hour.desc = "Moderate rain".into();
        }
        let app = app_with(84, 34, Status::Ready(report));
        let text = screen_text(&app);
        let lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
        let (row, col) = lines
            .iter()
            .enumerate()
            .skip(12)
            .find_map(|(y, l)| {
                let line: String = l.iter().collect();
                line.find("Moderate")
                    .map(|b| (y, line[..b].chars().count()))
            })
            .expect("no Moderate on a card");
        let below: String = lines[row + 1][col..col + 4].iter().collect();
        assert_eq!(below, "rain", "{text}");
    })
    .await;
}

#[tokio::test]
async fn resizing_reflows_the_forecast() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(100, 34, Status::Ready(report));
        assert!(screen_text(&app).contains('▕'), "cards at 100x34");

        app.resize(100, 24);
        let short = screen_text(&app);
        assert!(!has_card_frames(&short), "{short}");
        assert!(!has_braille(&short), "{short}");
        assert!(short.contains("Mon 11/30"), "{short}");

        app.resize(60, 34);
        let narrow = screen_text(&app);
        assert!(narrow.contains("53°F  feels 48°F"), "{narrow}");
        assert!(has_braille(&narrow), "{narrow}");
        assert!(!has_card_frames(&narrow), "{narrow}");

        app.resize(100, 34);
        let back = screen_text(&app);
        assert!(has_card_frames(&back) && has_braille(&back), "{back}");
        assert_eq!(back.matches("° / ").count(), 3, "{back}");
    })
    .await;
}

#[test]
fn the_layout_breakpoints_live_in_the_stylesheet() {
    assert!(CSS.contains("@media"), "{CSS}");
}

#[tokio::test]
async fn the_source_is_named_and_each_failure_gets_a_line() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let text = screen_text(&app_with(100, 34, Status::Ready(report)));
        assert!(text.contains("via wttr.in"), "{text}");

        let why = "wttr.in: HTTP 500\nweather.gov: no place called Zzzq";
        let text = screen_text(&app_with(90, 30, Status::Failed(why.into())));
        let rows: Vec<&str> = text.lines().collect();
        let first = rows
            .iter()
            .position(|r| r.contains("wttr.in: HTTP 500"))
            .unwrap();
        assert!(
            rows[first + 1].contains("weather.gov: no place called Zzzq"),
            "{text}"
        );
        assert!(text.contains("Type a zip or city"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn three_words_fit_on_the_narrowest_card() {
    local(async {
        let mut report = weather::parse(SEATTLE).unwrap();
        for hour in &mut report.days[2].hours {
            hour.desc = "Chance Light Rain".into();
        }
        // 78 columns is the narrowest screen that still shows cards
        let text = screen_text(&app_with(78, 34, Status::Ready(report)));
        assert!(text.contains("Light Rain"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_refresh_keeps_the_forecast_on_screen_while_it_loads() {
    local(async {
        use crossterm::event::KeyModifiers;
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(100, 34, Status::Ready(report));
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        let text = screen_text(&app);
        assert!(text.contains("Seattle, Washington"), "{text}");
        assert!(!text.contains("Loading"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_timed_refresh_does_not_blank_the_screen() {
    local(async {
        use std::time::Duration;
        let report = weather::parse(SEATTLE).unwrap();
        // due at once, so the very first frame starts a refresh
        let mut app = TestApp::new_styled(100, 34, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_refresh_every(Duration::from_millis(1))
                    .with_fetcher(offline()),
            )
        });
        app.pilot().settle().await;
        let text = screen_text(&app);
        assert!(text.contains("Seattle, Washington"), "{text}");
        assert!(!text.contains("Loading"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_forecast_refreshes_itself_on_a_timer() {
    local(async {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;
        assert_eq!(witt::ui::REFRESH_EVERY, Duration::from_secs(15 * 60));

        let fetches = Arc::new(AtomicUsize::new(0));
        let counter = fetches.clone();
        let report = weather::parse(SEATTLE).unwrap();
        let fresh = report.clone();
        let fetcher: Fetcher = Arc::new(move |_place: &str| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(fresh.clone())
        });
        // starts with a forecast, so the only fetches are the timer's
        let mut app = TestApp::new_styled(100, 34, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_refresh_every(Duration::from_millis(20))
                    .with_fetcher(fetcher),
            )
        });
        assert_eq!(
            fetches.load(Ordering::SeqCst),
            0,
            "fetched before the first tick"
        );
        let ticked = app
            .pilot()
            .settle_until(
                |_| fetches.load(Ordering::SeqCst) >= 3,
                Duration::from_secs(2),
            )
            .await;
        assert!(ticked, "only {} fetches", fetches.load(Ordering::SeqCst));
        assert!(!screen_text(&app).contains("Loading"));
    })
    .await;
}

#[test]
fn a_failed_refresh_keeps_the_old_forecast_and_says_so() {
    use witt::ui::after_fetch;
    let old = Status::Ready(weather::parse(SEATTLE).unwrap());
    let (status, note) = after_fetch(&old, Err("wttr.in: HTTP 500".into()));
    assert_eq!(status, old);
    assert_eq!(note, "refresh failed");

    // nothing to keep: the failure is shown
    let (status, note) = after_fetch(&Status::Loading("Seattle".into()), Err("down".into()));
    assert_eq!(status, Status::Failed("down".into()));
    assert_eq!(note, "");

    let mut fresh = weather::parse(SEATTLE).unwrap();
    fresh.now.temp_f = 60;
    let (status, note) = after_fetch(&old, Ok(fresh.clone()));
    assert_eq!(status, Status::Ready(fresh));
    assert_eq!(note, "");
}

/// The screen as a terminal that speaks the Kitty picture protocol.
fn pixel_app(cols: u16, rows: u16, report: weather::Report) -> TestApp {
    use textual_rs::image::ImageProtocol;
    let app = textual_rs::App::new(move || {
        Box::new(
            WeatherScreen::with_status("Seattle", Status::Ready(report)).with_fetcher(offline()),
        )
    })
    .with_css(CSS)
    .with_image_protocol(ImageProtocol::Kitty);
    TestApp::from_app(cols, rows, app)
}

/// Kitty draws a picture wherever this character sits.
const PICTURE: char = '\u{10EEEE}';

fn is_picture(app: &TestApp, x: u16, y: u16) -> bool {
    app.buffer()[(x, y)].symbol().contains(PICTURE)
}

/// Column where `needle` starts on row `y`, counted in cells.
fn column_of(app: &TestApp, y: u16, needle: &str) -> Option<u16> {
    let buf = app.buffer();
    let row: Vec<String> = (0..buf.area.width)
        .map(|x| buf[(x, y)].symbol().to_string())
        .collect();
    let want: Vec<String> = needle.chars().map(|c| c.to_string()).collect();
    (0..row.len().saturating_sub(want.len()))
        .find(|&x| row[x..x + want.len()] == want[..])
        .map(|x| x as u16)
}

#[tokio::test]
async fn on_kitty_the_readings_sit_on_the_pixel_sky() {
    local(async {
        let app = pixel_app(100, 34, weather::parse(SEATTLE).unwrap());
        // rows 3 to 10 are the sky banner: a picture from edge to edge
        for y in 3..11 {
            assert!(is_picture(&app, 0, y), "no picture at the start of row {y}");
            assert!(is_picture(&app, 99, y), "no picture at the end of row {y}");
        }
        // the place name is written over it, not pushed off to a strip
        let (y, x) = (3..11)
            .find_map(|y| column_of(&app, y, "Seattle, Washington").map(|x| (y, x)))
            .expect("no place name on the sky");
        assert!(x < 60, "the place name is at column {x}, off to the side");
        let end = x + "Seattle, Washington".chars().count() as u16;
        // and the picture picks up again straight after it, saying where
        // it is: placeholder, row mark, column mark, picture mark
        let after = app.buffer()[(end, y)].symbol().to_string();
        assert!(after.contains(PICTURE), "{after:?}");
        assert!(
            after.chars().count() >= 4,
            "the run was not mended: {after:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn on_sixel_the_readings_sit_on_the_pixel_sky_too() {
    local(async {
        use textual_rs::image::ImageProtocol;
        let report = weather::parse(SEATTLE).unwrap();
        let app = textual_rs::App::new(move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_fetcher(offline()),
            )
        })
        .with_css(CSS)
        .with_image_protocol(ImageProtocol::Sixel);
        let app = TestApp::from_app(100, 34, app);
        let x = (3..11)
            .find_map(|y| column_of(&app, y, "Seattle, Washington"))
            .expect("no place name");
        assert!(x < 60, "the place name is at column {x}, off to the side");
    })
    .await;
}

#[tokio::test]
async fn true_pixels_draw_the_card_icons_too() {
    local(async {
        let app = pixel_app(100, 34, weather::parse(SEATTLE).unwrap());
        let buf = app.buffer();
        let in_cards = (24..32)
            .flat_map(|y| (0..100).map(move |x| (x, y)))
            .filter(|&(x, y)| buf[(x, y)].symbol().contains(PICTURE))
            .count();
        // three icons, eleven cells wide and four tall
        assert_eq!(in_cards, 3 * 11 * 4, "{}", screen_text(&app));
    })
    .await;
}

#[tokio::test]
async fn without_a_picture_protocol_nothing_is_sent_as_pixels() {
    local(async {
        let app = app_with(100, 34, Status::Ready(weather::parse(SEATTLE).unwrap()));
        let any = (0..34).any(|y| (0..100).any(|x| is_picture(&app, x, y)));
        assert!(!any);
    })
    .await;
}

/// Words only the dashboard shows.
const TILES: [&str; 5] = ["Next hours", "Dewpoint", "Sunrise", "Breezy", "From S"];

#[tokio::test]
async fn a_big_window_gets_the_dashboard() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let text = screen_text(&app_with(130, 44, Status::Ready(report)));
        for want in TILES {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
        // the sky, the day cards and the days ahead are all there
        for want in [
            "Seattle, Washington",
            "Tue 12/01",
            "Wed 12/02",
            "19 mph",
            "77%",
        ] {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
        // highs and lows: three day cards, plus the two days in the column
        assert_eq!(text.matches("° / ").count(), 5, "{text}");
        // and it says where the forecast came from
        assert!(text.contains("via wttr.in"), "{text}");
        // the compact screen's curve is not
        assert!(!has_braille(&text), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_middling_window_gets_the_dashboard_without_day_cards() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let text = screen_text(&app_with(130, 34, Status::Ready(report)));
        for want in TILES {
            assert!(text.contains(want), "missing {want:?} in:\n{text}");
        }
        // only the two days in the column are left
        assert_eq!(text.matches("° / ").count(), 2, "{text}");
        assert!(
            !has_card_frames(&text) || !text.contains("Mon 11/30"),
            "{text}"
        );
    })
    .await;
}

#[tokio::test]
async fn four_spare_rows_under_the_tiles_hold_the_day_lines() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        for rows in [36, 39] {
            let text = screen_text(&app_with(130, rows, Status::Ready(report.clone())));
            assert!(text.contains("Dewpoint"), "{rows} rows:\n{text}");
            // three day lines, plus the two days in the column
            assert_eq!(text.matches("° / ").count(), 5, "{rows} rows:\n{text}");
            let line = text
                .lines()
                .find(|l| l.contains("Mon 11/30"))
                .unwrap_or_else(|| panic!("no day line at {rows} rows:\n{text}"));
            assert!(
                line.contains("52° / 45°") && line.contains("Light rain"),
                "{line}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn a_small_window_keeps_the_compact_screen() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        for (w, h) in [(100, 44), (130, 30)] {
            let text = screen_text(&app_with(w, h, Status::Ready(report.clone())));
            assert!(!text.contains("Dewpoint"), "{w}x{h}:\n{text}");
            assert!(text.contains("Today"), "{w}x{h}:\n{text}");
        }
    })
    .await;
}

#[tokio::test]
async fn ctrl_d_flips_between_the_dashboard_and_the_compact_screen() {
    local(async {
        use crossterm::event::KeyModifiers;
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(130, 44, Status::Ready(report));
        assert!(screen_text(&app).contains("Dewpoint"));
        app.pilot()
            .press_with_modifiers(KeyCode::Char('d'), KeyModifiers::CONTROL)
            .await;
        let compact = screen_text(&app);
        assert!(!compact.contains("Dewpoint"), "{compact}");
        assert!(has_braille(&compact), "{compact}");
        app.pilot()
            .press_with_modifiers(KeyCode::Char('d'), KeyModifiers::CONTROL)
            .await;
        assert!(screen_text(&app).contains("Dewpoint"));
        assert!(screen_text(&app).lines().last().unwrap().contains("View"));
    })
    .await;
}

#[tokio::test]
async fn shrinking_the_window_drops_from_dashboard_to_compact_and_back() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(130, 44, Status::Ready(report));
        app.resize(100, 34);
        let small = screen_text(&app);
        assert!(
            !small.contains("Dewpoint") && has_braille(&small),
            "{small}"
        );
        app.resize(130, 44);
        assert!(screen_text(&app).contains("Dewpoint"));
    })
    .await;
}

#[tokio::test]
async fn the_dashboard_survives_awkward_sizes() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        for (w, h) in [(110, 32), (111, 33), (300, 32), (110, 90), (250, 70)] {
            let _ = app_with(w, h, Status::Ready(report.clone()));
            let _ = pixel_app(w, h, report.clone());
        }
    })
    .await;
}

#[tokio::test]
async fn the_wind_tile_keeps_its_arrow_at_the_narrowest_dashboard() {
    local(async {
        // 110 columns is the narrowest window that shows the dashboard
        let app = app_with(110, 33, Status::Ready(weather::parse(SEATTLE).unwrap()));
        let text = screen_text(&app);
        let row = text
            .lines()
            .position(|l| l.contains("19 mph") && l.contains("77%"))
            .expect("no wind tile row");
        let line: Vec<char> = text.lines().nth(row).unwrap().chars().collect();
        let wind_tile: String = line[..24].iter().collect();
        assert!(
            wind_tile.contains('▀') || wind_tile.contains('▄'),
            "{wind_tile:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn a_wide_dashboard_has_room_for_long_descriptions_in_the_days_ahead() {
    local(async {
        let mut report = weather::parse(SEATTLE).unwrap();
        report.days[2].hours[0].desc = "Slight Chance Light Rain".into();
        let text = screen_text(&app_with(140, 44, Status::Ready(report)));
        assert!(text.contains("Slight Chance Light Rain"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_place_box_is_one_short_row_with_a_gap_under_it() {
    local(async {
        let app = app_with(100, 34, Status::Ready(weather::parse(SEATTLE).unwrap()));
        let text = screen_text(&app);
        let rows: Vec<&str> = text.lines().collect();
        // row 1 is the whole box: no frame, just the field
        assert!(rows[1].contains("Zip or city"), "{:?}", rows[1]);
        assert!(
            !text.contains('▔') || !rows[1].contains('▔'),
            "{:?}",
            rows[1]
        );
        assert!(!rows[1].contains('▊'), "{:?}", rows[1]);
        // a clear row, then the sky
        assert!(rows[2].trim().is_empty(), "{:?}", rows[2]);
        assert!(rows[3].contains('▀'), "{:?}", rows[3]);
        // wide enough for a city, not the whole window
        let buf = app.buffer();
        let field = buf[(5, 1)].bg;
        assert_eq!(buf[(30, 1)].bg, field);
        assert_ne!(buf[(45, 1)].bg, field, "{text}");
        assert_ne!(buf[(5, 2)].bg, field, "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_place_box_changes_colour_when_the_keyboard_leaves_it() {
    local(async {
        let mut app = app_with(140, 44, Status::Ready(weather::parse(SEATTLE).unwrap()));
        // the box has the keyboard from the start
        let with_keyboard = app.buffer()[(5, 1)].bg;
        app.pilot().press(KeyCode::Tab).await;
        assert_ne!(app.buffer()[(5, 1)].bg, with_keyboard);
    })
    .await;
}

#[tokio::test]
async fn text_on_the_sky_takes_the_colour_of_the_cloud_behind_each_letter() {
    local(async {
        use ratatui::style::Color;
        use witt::gfx::{self, Canvas};
        let report = weather::parse(SEATTLE).unwrap();
        let app = app_with(100, 34, Status::Ready(report.clone()));

        // the sky as it is behind the text: gradient and drifting cloud,
        // with nothing falling, at the first frame
        let kind = weather::kind_for(report.now.code);
        let today = &report.days[0];
        let phase = gfx::phase(
            report.local_minute.unwrap(),
            weather::clock_minutes(&today.sunrise).unwrap(),
            weather::clock_minutes(&today.sunset).unwrap(),
        );
        let (top, bottom) = gfx::sky(kind, phase);
        let mut behind = Canvas::gradient(100, 16, top, bottom);
        let drift = gfx::drift(report.now.wind_mph, &report.now.wind_dir);
        gfx::draw_backdrop(&mut behind, kind, phase == gfx::Phase::Night, drift, 0.0);

        let line = "Wind S 19 mph   Humidity 77%";
        let (y, x) = (3..11)
            .find_map(|y| column_of(&app, y, line).map(|x| (y, x)))
            .expect("no wind line on the sky");
        let mut shades = std::collections::HashSet::new();
        for i in 0..line.chars().count() as u16 {
            let (r, g, b) = behind.cell_colour((x + i) as usize, (y - 3) as usize);
            assert_eq!(
                app.buffer()[(x + i, y)].bg,
                Color::Rgb(r, g, b),
                "letter {i} of the wind line"
            );
            shades.insert((r, g, b));
        }
        // and there is cloud behind part of that line, or this proves little
        assert!(shades.len() > 1, "no cloud crosses the wind line");
    })
    .await;
}

/// The sky follows the clock between fetches: a forecast that landed at
/// night and has sat on screen until mid-morning is drawn with the sky
/// of one that landed in mid-morning.
#[tokio::test]
async fn the_sky_moves_on_while_a_forecast_sits_on_screen() {
    local(async {
        use std::time::Duration;
        // the top rows of the hero, where the sky is
        let sky = |app: &TestApp| -> Vec<ratatui::style::Color> {
            (3..9u16)
                .flat_map(|y| (0..100u16).map(move |x| (x, y)))
                .map(|at| app.buffer()[at].bg)
                .collect()
        };
        // the fixture lands at 20:30, with the sun up at 07:36 and down
        // at 16:20
        let night = weather::parse(SEATTLE).unwrap();
        assert_eq!(night.local_minute, Some(20 * 60 + 30));
        let mut morning = night.clone();
        morning.local_minute = Some(10 * 60 + 30);

        let at_night = app_with(100, 34, Status::Ready(night.clone()));
        let in_the_morning = app_with(100, 34, Status::Ready(morning));
        assert_ne!(sky(&at_night), sky(&in_the_morning));

        let status = Status::Ready(night);
        let fourteen_hours_on = TestApp::new_styled(100, 34, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", status)
                    .with_forecast_age(Duration::from_secs(14 * 3600))
                    .with_fetcher(offline()),
            )
        });
        assert!(
            sky(&fourteen_hours_on) == sky(&in_the_morning),
            "the sky stayed where it was when the forecast landed"
        );
    })
    .await;
}

/// A radar sweep with one patch of rain 40 km east of the radar.
fn rain_patch() -> witt::radar::Polar {
    let mut polar = witt::radar::Polar::empty("KTST", 47.6, -122.3, 2.0, 1.0, 200);
    for ray in 170..190 {
        for gate in 34..44 {
            polar.set(ray, gate, 45.0);
        }
    }
    polar
}

/// The screen with a forecast already up and a radar that answers `radar`.
fn radar_app(cols: u16, rows: u16, radar: Result<witt::radar::Polar, String>) -> TestApp {
    let report = weather::parse(SEATTLE).unwrap();
    TestApp::new_styled(cols, rows, CSS, move || {
        Box::new(
            WeatherScreen::with_status("Seattle", Status::Ready(report))
                .with_fetcher(offline())
                .with_radar(Arc::new(move |_lat: f64, _lon: f64, _frames: usize| {
                    radar.clone().map(|polar| vec![polar])
                })),
        )
    })
}

async fn ctrl(app: &mut TestApp, key: char) {
    use crossterm::event::KeyModifiers;
    app.pilot()
        .press_with_modifiers(KeyCode::Char(key), KeyModifiers::CONTROL)
        .await;
}

#[tokio::test]
async fn a_tall_dashboard_has_a_radar_tile() {
    local(async {
        let mut app = radar_app(140, 52, Ok(rain_patch()));
        let text = wait_for(&mut app, "KTST").await;
        assert!(text.contains("Radar"), "{text}");
        // the rest of the dashboard is still there beside it
        assert!(
            text.contains("Dewpoint") && text.contains("Next hours"),
            "{text}"
        );
    })
    .await;
}

#[tokio::test]
async fn a_shorter_dashboard_keeps_a_smaller_radar_tile() {
    local(async {
        // every height the dashboard shows at, down to its shortest
        for rows in [48, 44, 40, 36, 32] {
            let mut app = radar_app(140, rows, Ok(rain_patch()));
            let text = wait_for(&mut app, "KTST").await;
            assert!(text.contains("Dewpoint"), "{rows} rows:\n{text}");
            // the days ahead keep at least a day under it
            assert!(text.contains("° / "), "{rows} rows:\n{text}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_big_window_gets_a_big_radar_tile_that_is_not_a_strip() {
    local(async {
        let mut app = radar_app(300, 90, Ok(rain_patch()));
        let text = wait_for(&mut app, "KTST").await;
        let lines: Vec<&str> = text.lines().collect();
        let top = lines.iter().position(|l| l.contains("KTST")).unwrap();
        let bottom = lines.iter().position(|l| l.contains("heavy")).unwrap();
        // the spare rows go to the map
        assert!(bottom - top >= 40, "{} rows of map\n{text}", bottom - top);
        // and it stays near square: a cell is about twice as tall as wide
        let from = lines[top].chars().position(|c| c == 'K').unwrap();
        let row: Vec<char> = lines[top + 2].chars().collect();
        let left = from + row[from..].iter().position(|c| *c == '▀').unwrap();
        let right = row.iter().rposition(|c| *c == '▀').unwrap();
        let (wide, tall) = (right - left + 1, bottom - top + 1);
        assert!(wide <= tall * 3, "{wide} by {tall}\n{text}");
        // two whole days still fit under it
        assert!(text.matches("° / ").count() >= 2, "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_radar_tile_stands_clear_of_the_cards_and_the_days() {
    local(async {
        for (cols, rows) in [(140, 36), (140, 52), (300, 90)] {
            let mut app = radar_app(cols, rows, Ok(rain_patch()));
            let text = wait_for(&mut app, "KTST").await;
            let lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
            let top = lines
                .iter()
                .position(|l| String::from_iter(l).contains("KTST"))
                .unwrap();
            let bottom = lines
                .iter()
                .position(|l| String::from_iter(l).contains("heavy"))
                .unwrap();
            let from = lines[top].iter().position(|c| *c == 'K').unwrap();
            // the map's own left edge, on a row of nothing but map
            let row = &lines[top + 2];
            assert_eq!(row[from], '▀', "{cols}x{rows}\n{text}");
            let map = (0..=from)
                .rev()
                .take_while(|x| row[*x] == '▀')
                .last()
                .unwrap();
            // two clear columns between the last hour card and the map
            let before: String = lines[top + 2][map - 2..map].iter().collect();
            assert_eq!(before, "  ", "{cols}x{rows}\n{text}");
            let card_edge = lines[top + 2][..map]
                .iter()
                .rposition(|c| *c != ' ')
                .unwrap();
            assert!(
                map - card_edge >= 3,
                "{cols}x{rows}: {card_edge} then {map}\n{text}"
            );
            // and a clear row between the map and the first day
            let under: String = lines[bottom + 1][map..].iter().collect();
            assert!(under.trim().is_empty(), "{cols}x{rows}: {under:?}\n{text}");
        }
    })
    .await;
}

/// The screen with a radar that answers as many scans as it is asked
/// for, ten minutes apart, and notes each count it was asked for.
fn loop_app(asked: Arc<std::sync::Mutex<Vec<usize>>>) -> TestApp {
    let report = weather::parse(SEATTLE).unwrap();
    TestApp::new_styled(140, 52, CSS, move || {
        let asked = asked.clone();
        Box::new(
            WeatherScreen::with_status("Seattle", Status::Ready(report.clone()))
                .with_fetcher(offline())
                .with_radar(Arc::new(move |_lat: f64, _lon: f64, frames: usize| {
                    asked.lock().unwrap().push(frames);
                    if frames > 1 {
                        // the older scans take a while to come
                        std::thread::sleep(std::time::Duration::from_millis(400));
                    }
                    Ok((0..frames)
                        .map(|i| {
                            let mut polar = rain_patch();
                            // the newest is 02:50 UTC, each one before it
                            // ten minutes older
                            polar.taken = Some(10_200 - 600 * (frames - 1 - i) as i64);
                            polar
                        })
                        .collect())
                })),
        )
    })
}

/// The screen with a forecast up and a radar that answers by `script`,
/// which is told how many times it has been asked before and for how
/// many scans.
fn scripted_radar_app(
    script: impl Fn(usize, usize) -> Result<Vec<witt::radar::Polar>, String> + Send + Sync + 'static,
) -> (TestApp, Arc<std::sync::Mutex<Vec<usize>>>) {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let report = weather::parse(SEATTLE).unwrap();
    let script = Arc::new(script);
    let log = asked.clone();
    let app = TestApp::new_styled(140, 52, CSS, move || {
        let (log, script) = (log.clone(), script.clone());
        Box::new(
            WeatherScreen::with_status("Seattle", Status::Ready(report.clone()))
                .with_fetcher(offline())
                .with_radar(Arc::new(move |_lat: f64, _lon: f64, frames: usize| {
                    let before = {
                        let mut log = log.lock().unwrap();
                        log.push(frames);
                        log.len() - 1
                    };
                    script(before, frames)
                })),
        )
    });
    (app, asked)
}

/// Scans ten minutes apart, the newest at 02:50 UTC.
fn scans(n: usize) -> Vec<witt::radar::Polar> {
    (0..n)
        .map(|i| {
            let mut polar = rain_patch();
            polar.taken = Some(10_200 - 600 * (n - 1 - i) as i64);
            polar
        })
        .collect()
}

async fn switch_the_loop_on(app: &mut TestApp) {
    for _ in 0..7 {
        app.pilot().press(KeyCode::Tab).await;
    }
    app.pilot().press(KeyCode::Char(' ')).await;
}

/// Let the app run for a while and say whether `want` ever showed.
async fn ever_saw(app: &mut TestApp, want: &'static str, millis: u64) -> bool {
    app.pilot()
        .settle_until(
            |app| screen_text(app).contains(want),
            std::time::Duration::from_millis(millis),
        )
        .await
}

#[tokio::test]
async fn a_loop_whose_older_scans_never_come_is_asked_for_once() {
    local(async {
        // only ever the newest scan, however many are asked for
        let (mut app, asked) = scripted_radar_app(|_, _| Ok(scans(1)));
        wait_for(&mut app, "KTST 02:50 UTC").await;
        switch_the_loop_on(&mut app).await;
        ever_saw(&mut app, "never on the screen", 600).await;
        assert_eq!(*asked.lock().unwrap(), [1, witt::ui::LOOP_FRAMES]);
    })
    .await;
}

#[tokio::test]
async fn a_refresh_that_fails_keeps_the_picture_and_says_so() {
    local(async {
        let (mut app, _) = scripted_radar_app(|before, _| match before {
            0 => Ok(scans(1)),
            _ => Err("the archive is down".into()),
        });
        let text = wait_for(&mut app, "KTST 02:50 UTC").await;
        assert!(!text.contains("not refreshed"), "{text}");
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        let text = wait_for(&mut app, "not refreshed").await;
        let line = text.lines().find(|l| l.contains("not refreshed")).unwrap();
        assert!(line.contains("KTST 02:50 UTC"), "{line}");
    })
    .await;
}

#[tokio::test]
async fn a_refresh_that_works_again_clears_the_failed_note() {
    local(async {
        let (mut app, _) = scripted_radar_app(|before, _| match before {
            1 => Err("the archive is down".into()),
            _ => Ok(scans(1)),
        });
        wait_for(&mut app, "KTST 02:50 UTC").await;
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        wait_for(&mut app, "not refreshed").await;
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("not refreshed"),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
    })
    .await;
}

#[tokio::test]
async fn a_loop_already_playing_is_not_called_loading_when_it_refreshes() {
    local(async {
        let (mut app, asked) = scripted_radar_app(|before, frames| {
            if before >= 2 {
                // the refresh takes a while
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Ok(scans(frames))
        });
        wait_for(&mut app, "KTST 02:50 UTC").await;
        switch_the_loop_on(&mut app).await;
        ever_saw(&mut app, "never on the screen", 400).await;
        assert_eq!(asked.lock().unwrap().len(), 2);
        app.pilot()
            .press_with_modifiers(KeyCode::Char('r'), KeyModifiers::CONTROL)
            .await;
        assert!(!ever_saw(&mut app, "loading the loop", 500).await);
        assert_eq!(asked.lock().unwrap().len(), 3);
    })
    .await;
}

#[tokio::test]
async fn switching_the_loop_on_before_the_forecast_is_in_says_nothing_of_position() {
    local(async {
        let mut app = TestApp::new_styled(140, 52, CSS, || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Loading("Seattle".into()))
                    .with_fetcher(Arc::new(|_: &str| {
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        Err("slow and then nothing".into())
                    }))
                    .with_radar(Arc::new(|_, _, n| Ok(scans(n)))),
            )
        });
        app.pilot().settle().await;
        switch_the_loop_on(&mut app).await;
        assert!(
            !ever_saw(&mut app, "No position", 300).await,
            "{}",
            screen_text(&app)
        );
    })
    .await;
}

#[tokio::test]
async fn a_radar_fetch_overtaken_by_a_new_place_is_followed_by_one_for_it() {
    local(async {
        let seattle = weather::parse(SEATTLE).unwrap();
        let mut denver = seattle.clone();
        denver.coords = Some((39.74, -104.99));
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let mut app = TestApp::new_styled(140, 52, CSS, move || {
            let (log, denver) = (log.clone(), denver.clone());
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(seattle.clone()))
                    .with_fetcher(Arc::new(move |_: &str| Ok(denver.clone())))
                    .with_radar(Arc::new(move |lat: f64, _lon: f64, n: usize| {
                        let first = {
                            let mut log = log.lock().unwrap();
                            log.push(lat);
                            log.len() == 1
                        };
                        if first {
                            // Seattle's radar is slow today
                            std::thread::sleep(std::time::Duration::from_millis(500));
                        }
                        Ok(scans(n))
                    })),
            )
        });
        app.pilot().settle().await;
        {
            let mut pilot = app.pilot();
            pilot.type_text("Denver").await;
            pilot.press(KeyCode::Enter).await;
        }
        // Seattle's answer lands after Denver's forecast, and is no use
        wait_for(&mut app, "KTST 02:50 UTC").await;
        let lats = asked.lock().unwrap().clone();
        assert_eq!(lats.len(), 2, "{lats:?}");
        assert!((lats[1] - 39.74).abs() < 1e-6, "{lats:?}");
    })
    .await;
}

#[tokio::test]
async fn the_radar_shows_one_scan_until_the_loop_is_switched_on() {
    local(async {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut app = loop_app(asked.clone());
        let text = wait_for(&mut app, "KTST 02:50 UTC").await;
        assert_eq!(*asked.lock().unwrap(), [1]);
        // the switch is there, and off
        let menu = text.lines().nth(1).unwrap();
        let at = menu.find("Loop").expect("no Loop switch");
        assert!(!menu[..at].trim_end().ends_with('✓'), "{menu}");
        // with one scan there is nothing to play
        let moved = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("KTST 02:50 UTC"),
                std::time::Duration::from_millis(1500),
            )
            .await;
        assert!(!moved, "{}", screen_text(&app));
    })
    .await;
}

#[tokio::test]
async fn switching_the_loop_on_fetches_the_last_scans_and_plays_them() {
    local(async {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut app = loop_app(asked.clone());
        wait_for(&mut app, "KTST 02:50 UTC").await;
        // Tab from the place box to the seventh switch, Loop
        for _ in 0..7 {
            app.pilot().press(KeyCode::Tab).await;
        }
        app.pilot().press(KeyCode::Char(' ')).await;
        // an older scan comes round: the loop is playing
        let older = app
            .pilot()
            .settle_until(
                |app| {
                    let text = screen_text(app);
                    text.contains("KTST 02:") && !text.contains("KTST 02:50 UTC")
                },
                std::time::Duration::from_secs(6),
            )
            .await;
        assert!(older, "{}", screen_text(&app));
        assert_eq!(*asked.lock().unwrap(), [1, witt::ui::LOOP_FRAMES]);
    })
    .await;
}

#[tokio::test]
async fn the_radar_says_so_while_the_loop_is_on_its_way() {
    local(async {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut app = loop_app(asked.clone());
        let text = wait_for(&mut app, "KTST 02:50 UTC").await;
        assert!(!text.contains("loading the loop"), "{text}");
        for _ in 0..7 {
            app.pilot().press(KeyCode::Tab).await;
        }
        app.pilot().press(KeyCode::Char(' ')).await;
        // at once, beside the radar's name and time
        let text = wait_for(&mut app, "loading the loop").await;
        let line = text
            .lines()
            .find(|l| l.contains("loading the loop"))
            .unwrap();
        assert!(line.contains("KTST 02:50 UTC"), "{line}");
        // and gone when the scans are in
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("loading the loop"),
                std::time::Duration::from_secs(4),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        assert_eq!(*asked.lock().unwrap(), [1, witt::ui::LOOP_FRAMES]);
    })
    .await;
}

#[test]
fn a_loop_steps_through_its_scans_and_rests_on_the_newest() {
    use witt::ui::loop_frame;
    // half a second a scan
    assert_eq!(loop_frame(6, 0.0), 0);
    assert_eq!(loop_frame(6, 0.6), 1);
    assert_eq!(loop_frame(6, 2.6), 5);
    // the newest holds for a second and a half more, then it starts over
    assert_eq!(loop_frame(6, 4.4), 5);
    assert_eq!(loop_frame(6, 4.6), 0);
    // one scan, or none, is no loop
    assert_eq!(loop_frame(1, 3.3), 0);
    assert_eq!(loop_frame(0, 3.3), 0);
}

#[tokio::test]
async fn on_sixel_the_row_under_the_radar_map_is_painted_all_the_way_across() {
    // Konsole's Sixel spills the picture's last 6-pixel band into the
    // row below. textual-rs paints over the spill by sending that row
    // again after each frame, which it can only do for a cell with a
    // colour of its own: a bare cell kept a stripe of radar colours
    use ratatui::style::Color;
    use textual_rs::image::ImageProtocol;
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let polar = rain_patch();
        let app = textual_rs::App::new(move || {
            let polar = polar.clone();
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_fetcher(offline())
                    .with_radar(Arc::new(move |_lat: f64, _lon: f64, _frames: usize| {
                        Ok(vec![polar.clone()])
                    })),
            )
        })
        .with_css(CSS)
        .with_image_protocol(ImageProtocol::Sixel);
        let mut app = TestApp::from_app(100, 34, app);
        app.pilot().settle().await;
        ctrl(&mut app, 'g').await;
        let text = wait_for(&mut app, "heavy").await;
        let row = text.lines().position(|l| l.contains("heavy")).unwrap() as u16;
        let buf = app.buffer();
        let bare: Vec<u16> = (0..buf.area.width)
            .filter(|&x| {
                let cell = &buf[(x, row)];
                cell.symbol() == " " && !matches!(cell.bg, Color::Rgb(..))
            })
            .collect();
        assert!(
            bare.is_empty(),
            "bare cells on row {row} at {bare:?}\n{text}"
        );
    })
    .await;
}

#[tokio::test]
async fn ctrl_g_gives_the_radar_the_whole_screen_and_gives_it_back() {
    local(async {
        // a window too small for the dashboard still gets the full radar
        let mut app = radar_app(100, 34, Ok(rain_patch()));
        app.pilot().settle().await;
        assert!(screen_text(&app).contains("Today"));
        ctrl(&mut app, 'g').await;
        let text = wait_for(&mut app, "KTST").await;
        assert!(
            !text.contains("Today") && !text.contains("feels 48°F"),
            "{text}"
        );
        assert!(text.lines().last().unwrap().contains("Radar"), "{text}");
        ctrl(&mut app, 'g').await;
        let text = screen_text(&app);
        assert!(text.contains("Today") && !text.contains("KTST"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn a_place_with_no_radar_says_why() {
    local(async {
        let why = "Unable to provide data for requested point 51.5,-0.1";
        let mut app = radar_app(100, 34, Err(why.into()));
        ctrl(&mut app, 'g').await;
        let text = wait_for(&mut app, "No radar").await;
        assert!(text.contains("Unable to provide data"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_menu_at_the_top_switches_features_off_and_on() {
    local(async {
        let mut app = radar_app(140, 52, Ok(rain_patch()));
        let text = wait_for(&mut app, "KTST").await;
        // the menu shares the top band with the place box
        let band: String = text.lines().skip(1).take(3).collect::<Vec<_>>().join("\n");
        for label in ["Hours", "Wind", "Humidity", "Sun", "Days", "Radar", "Loop"] {
            assert!(band.contains(label), "no {label} in the menu:\n{band}");
        }
        assert!(text.contains("Next hours"));

        // Tab moves from the place box to the first switch, Hours
        app.pilot().press(KeyCode::Tab).await;
        app.pilot().press(KeyCode::Char(' ')).await;
        let text = screen_text(&app);
        assert!(!text.contains("Next hours"), "{text}");
        assert!(
            text.contains("Dewpoint"),
            "the other tiles should stay:\n{text}"
        );

        app.pilot().press(KeyCode::Char(' ')).await;
        assert!(screen_text(&app).contains("Next hours"));
    })
    .await;
}

#[tokio::test]
async fn a_narrow_window_has_no_room_for_the_menu() {
    local(async {
        let app = radar_app(100, 34, Ok(rain_patch()));
        let band: String = screen_text(&app).lines().skip(1).take(3).collect();
        assert!(!band.contains("Humidity"), "{band}");
    })
    .await;
}

#[tokio::test]
async fn the_menu_stands_clear_of_the_place_box() {
    local(async {
        let app = radar_app(140, 52, Ok(rain_patch()));
        let text = screen_text(&app);
        // the switches share the box's row
        let row: Vec<char> = text.lines().nth(1).unwrap().chars().collect();
        let first = row.iter().position(|c| *c == '✓').expect("no switch");
        let buf = app.buffer();
        let field = buf[(5, 1)].bg;
        let edge = (0..first as u16)
            .rev()
            .find(|x| buf[(*x, 1)].bg == field)
            .unwrap();
        assert!(
            first >= edge as usize + 3,
            "the first switch is {} cells from the box",
            first - edge as usize
        );
    })
    .await;
}

#[tokio::test]
async fn day_card_icons_leave_a_margin_under_the_top_edge() {
    local(async {
        use ratatui::style::Color;
        let app = app_with(100, 34, Status::Ready(weather::parse(SEATTLE).unwrap()));
        let text = screen_text(&app);
        // the date is on the first row inside each card, level with the
        // top of the icon
        let y = text.lines().position(|l| l.contains("Mon 11/30")).unwrap() as u16;
        let inside = Color::Rgb(28, 32, 44);
        for x in 2..13 {
            let cell = &app.buffer()[(x, y)];
            // the upper half of the cell is the top row of the icon's dots
            assert_eq!(cell.fg, inside, "the icon touches the top at column {x}");
        }
        // and the icon is still there below
        let drawn = (2..13).any(|x| app.buffer()[(x, y + 1)].fg != inside);
        assert!(drawn, "no icon under the margin");
    })
    .await;
}

/// The columns where card edges sit on the row that holds `needle`.
fn edges_on_row_with(text: &str, needle: &str) -> (Vec<usize>, Vec<usize>) {
    let row = text
        .lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no row with {needle:?} in:\n{text}"));
    let at = |edge: char| -> Vec<usize> {
        row.chars()
            .enumerate()
            .filter(|(_, c)| *c == edge)
            .map(|(x, _)| x)
            .collect()
    };
    (at('▎'), at('▕'))
}

#[tokio::test]
async fn the_tiles_and_the_day_cards_share_one_set_of_columns() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        // widths that do and do not divide by three
        for cols in [130, 140, 151, 170] {
            let text = screen_text(&app_with(cols, 44, Status::Ready(report.clone())));
            let tiles = edges_on_row_with(&text, "Breezy");
            let cards = edges_on_row_with(&text, "52° / 45°");
            assert_eq!(tiles.0.len(), 3, "{cols} columns: {:?}", tiles.0);
            assert_eq!(
                tiles, cards,
                "{cols} columns: tiles and cards do not line up"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn the_compact_day_cards_fill_the_width_in_three_equal_columns() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let text = screen_text(&app_with(100, 34, Status::Ready(report)));
        let (left, right) = edges_on_row_with(&text, "52° / 45°");
        assert_eq!(left.len(), 3, "{left:?}");
        // the same width each, give or take the cell a division leaves over
        let widths: Vec<usize> = left.iter().zip(&right).map(|(l, r)| r - l).collect();
        assert!(
            widths.iter().max().unwrap() - widths.iter().min().unwrap() <= 1,
            "{widths:?}"
        );
        assert!(
            *right.last().unwrap() >= 95,
            "the cards stop at column {:?}",
            right.last()
        );
    })
    .await;
}

#[tokio::test]
async fn the_hour_cards_end_where_the_tiles_and_day_cards_end() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        for cols in [113, 125, 131, 150, 170, 192, 213, 240] {
            let text = screen_text(&app_with(cols, 44, Status::Ready(report.clone())));
            let hours = edges_on_row_with(&text, "Now").1;
            let tiles = edges_on_row_with(&text, "Breezy").1;
            let cards = edges_on_row_with(&text, "52° / 45°").1;
            assert_eq!(hours.last(), tiles.last(), "{cols} columns\n{text}");
            assert_eq!(tiles.last(), cards.last(), "{cols} columns");
            // what the left side gives up goes to the days ahead
            let right = cols as usize - 1 - hours.last().unwrap();
            assert!(right >= 34, "{cols} columns leave {right} at the right");
        }
    })
    .await;
}

#[tokio::test]
async fn wide_tiles_carry_the_extra_readings() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let text = screen_text(&app_with(170, 44, Status::Ready(report.clone())));
        for want in [
            "Pressure 29.50 inHg",
            "Cloud 100%",
            "Visibility 10 mi",
            "UV index 0 Low",
        ] {
            assert!(text.contains(want), "no {want:?} in:\n{text}");
        }
        // a narrow tile keeps to what it always showed
        let text = screen_text(&app_with(113, 44, Status::Ready(report)));
        assert!(!text.contains("UV index"), "{text}");
        assert!(text.contains("Sunset  04:20 PM"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn readings_a_source_does_not_send_are_left_out() {
    local(async {
        let mut report = weather::parse(SEATTLE).unwrap();
        report.now.more = Default::default();
        let text = screen_text(&app_with(170, 44, Status::Ready(report)));
        for gone in ["Pressure", "Visibility", "UV index"] {
            assert!(!text.contains(gone), "{gone:?} in:\n{text}");
        }
    })
    .await;
}

#[test]
fn quitting_does_not_wait_for_a_fetch_in_flight() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let started = std::time::Instant::now();
    runtime.block_on(async {
        tokio::spawn(witt::ui::off_thread(|| {
            // a download on a slow line
            std::thread::sleep(std::time::Duration::from_secs(2));
            Ok(())
        }));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    });
    // the app closes: its runtime goes
    drop(runtime);
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(1),
        "quitting took {took:?}"
    );
}

#[tokio::test]
async fn work_off_the_thread_hands_back_its_answer() {
    assert_eq!(witt::ui::off_thread(|| Ok(7)).await, Ok(7));
    let failed: Result<(), String> = witt::ui::off_thread(|| Err("no".into())).await;
    assert_eq!(failed, Err("no".into()));
}

/// A file for one test's saved places, holding `text` if there is any.
fn places_file(name: &str, text: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("witt-ui-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let path = folder.join("favorites");
    if !text.is_empty() {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    path
}

/// Seattle on screen, saved places in `file`, and a record of every
/// place a forecast is asked for.
fn saving_app(file: &std::path::Path) -> (TestApp, Arc<std::sync::Mutex<Vec<String>>>) {
    saving_app_found_by(file, "Seattle, Washington")
}

/// The same, with Seattle found by typing `typed`. Whatever is asked
/// for next comes back named Seattle too.
fn saving_app_found_by(
    file: &std::path::Path,
    typed: &'static str,
) -> (TestApp, Arc<std::sync::Mutex<Vec<String>>>) {
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = asked.clone();
    let file = file.to_path_buf();
    let report = weather::parse(SEATTLE).unwrap();
    let app = TestApp::new_styled(140, 52, CSS, move || {
        let (log, answer) = (log.clone(), report.clone());
        Box::new(
            WeatherScreen::with_status(typed, Status::Ready(report.clone()))
                .with_fetcher(Arc::new(move |place: &str| {
                    log.lock().unwrap().push(place.to_string());
                    let mut answer = answer.clone();
                    // a zip comes back as the town it is in
                    if !place.chars().all(|c| c.is_ascii_digit()) {
                        answer.place = place.to_string();
                    }
                    Ok(answer)
                }))
                .with_favorites_file(Some(file.clone())),
        )
    });
    (app, asked)
}

#[tokio::test]
async fn ctrl_s_saves_the_place_on_screen_and_stars_it() {
    local(async {
        let file = places_file("star", "");
        let (mut app, _) = saving_app(&file);
        app.pilot().settle().await;
        assert!(!screen_text(&app).contains('★'), "{}", screen_text(&app));
        ctrl(&mut app, 's').await;
        wait_for(&mut app, "Seattle, Washington ★").await;
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "Seattle, Washington\n"
        );
        // and again takes it off
        ctrl(&mut app, 's').await;
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains('★'),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
    })
    .await;
}

#[tokio::test]
async fn a_place_found_by_zip_is_saved_with_its_zip() {
    local(async {
        let file = places_file("zip", "Tacoma, Washington\n");
        let (mut app, asked) = saving_app_found_by(&file, "98101");
        app.pilot().settle().await;
        ctrl(&mut app, 's').await;
        wait_for(&mut app, "Seattle, Washington ★").await;
        // the name to read, and the zip to ask for again
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "Tacoma, Washington\nSeattle, Washington = 98101\n"
        );
        // the list shows the name alone
        ctrl(&mut app, 'f').await;
        wait_for(&mut app, "Saved places").await;
        let text = screen_text(&app);
        assert!(!text.contains("98101"), "{text}");
        // and choosing it asks for the zip
        app.pilot().press(KeyCode::Down).await;
        app.pilot().press(KeyCode::Enter).await;
        let went = app
            .pilot()
            .settle_until(
                |_| !asked.lock().unwrap().is_empty(),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(went, "{}", screen_text(&app));
        // so does its number
        app.pilot()
            .press_with_modifiers(KeyCode::Char('2'), KeyModifiers::ALT)
            .await;
        app.pilot().settle().await;
        assert_eq!(*asked.lock().unwrap(), ["98101", "98101"]);
        // found by zip again, it is still the saved place
        wait_for(&mut app, "Seattle, Washington ★").await;
    })
    .await;
}

#[tokio::test]
async fn what_is_typed_in_the_box_is_cleaned_before_it_is_looked_up() {
    local(async {
        let file = places_file("typed", "");
        let (mut app, asked) = saving_app(&file);
        app.pilot().settle().await;
        {
            let mut pilot = app.pilot();
            pilot
                .type_text(&format!("  Tacoma   {}", "A".repeat(300)))
                .await;
            pilot.press(KeyCode::Enter).await;
        }
        let went = app
            .pilot()
            .settle_until(
                |_| !asked.lock().unwrap().is_empty(),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(went, "{}", screen_text(&app));
        let asked = asked.lock().unwrap()[0].clone();
        assert!(asked.starts_with("Tacoma AAAA"), "{asked}");
        assert_eq!(asked.chars().count(), witt::geo::LONGEST);
    })
    .await;
}

#[tokio::test]
async fn the_list_says_when_it_is_full() {
    local(async {
        let many: String = (0..witt::favorites::MOST)
            .map(|n| format!("Place {n}\n"))
            .collect();
        let file = places_file("full", &many);
        let (mut app, _) = saving_app(&file);
        app.pilot().settle().await;
        ctrl(&mut app, 's').await;
        wait_for(&mut app, "The list is full").await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), many);
    })
    .await;
}

#[tokio::test]
async fn a_place_saved_before_is_starred_from_the_start() {
    local(async {
        let file = places_file("kept", "Tacoma, Washington\nseattle, washington\n");
        let (mut app, _) = saving_app(&file);
        wait_for(&mut app, "Seattle, Washington ★").await;
    })
    .await;
}

#[tokio::test]
async fn ctrl_f_lists_the_saved_places_and_enter_goes_to_one() {
    local(async {
        let file = places_file("list", "Tacoma, Washington\nJuneau, Alaska\n");
        let (mut app, asked) = saving_app(&file);
        app.pilot().settle().await;
        assert!(!screen_text(&app).contains("Saved places"));
        ctrl(&mut app, 'f').await;
        let text = wait_for(&mut app, "Saved places").await;
        assert!(
            text.contains("Tacoma, Washington") && text.contains("Juneau, Alaska"),
            "{text}"
        );
        app.pilot().press(KeyCode::Down).await;
        app.pilot().press(KeyCode::Enter).await;
        wait_for(&mut app, "Juneau, Alaska").await;
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("Saved places"),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        assert_eq!(*asked.lock().unwrap(), ["Juneau, Alaska"]);
    })
    .await;
}

#[tokio::test]
async fn esc_closes_the_saved_places_and_goes_nowhere() {
    local(async {
        let file = places_file("esc", "Tacoma, Washington\n");
        let (mut app, asked) = saving_app(&file);
        ctrl(&mut app, 'f').await;
        wait_for(&mut app, "Saved places").await;
        app.pilot().press(KeyCode::Esc).await;
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("Saved places"),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        assert!(asked.lock().unwrap().is_empty());
        // the dashboard is back, and its keys with it
        wait_for(&mut app, "Seattle, Washington").await;
    })
    .await;
}

#[tokio::test]
async fn delete_drops_a_saved_place_from_the_list() {
    local(async {
        let file = places_file("drop", "Tacoma, Washington\nJuneau, Alaska\n");
        let (mut app, _) = saving_app(&file);
        ctrl(&mut app, 'f').await;
        wait_for(&mut app, "Tacoma, Washington").await;
        app.pilot().press(KeyCode::Delete).await;
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("Tacoma, Washington"),
                std::time::Duration::from_secs(2),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        assert!(screen_text(&app).contains("Juneau, Alaska"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Juneau, Alaska\n");
    })
    .await;
}

#[tokio::test]
async fn with_nothing_saved_the_list_says_how_to_save() {
    local(async {
        let file = places_file("none", "");
        let (mut app, _) = saving_app(&file);
        ctrl(&mut app, 'f').await;
        let text = wait_for(&mut app, "Saved places").await;
        assert!(text.contains("Ctrl+S saves the place on screen"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn alt_and_a_number_goes_straight_to_a_saved_place() {
    local(async {
        let file = places_file("alt", "Tacoma, Washington\nJuneau, Alaska\n");
        let (mut app, asked) = saving_app(&file);
        app.pilot().settle().await;
        app.pilot()
            .press_with_modifiers(KeyCode::Char('2'), KeyModifiers::ALT)
            .await;
        wait_for(&mut app, "Juneau, Alaska").await;
        // a number with nothing saved under it does nothing
        app.pilot()
            .press_with_modifiers(KeyCode::Char('7'), KeyModifiers::ALT)
            .await;
        app.pilot().settle().await;
        assert_eq!(*asked.lock().unwrap(), ["Juneau, Alaska"]);
    })
    .await;
}

#[tokio::test]
async fn the_footer_shows_the_keys_for_saved_places() {
    local(async {
        let file = places_file("foot", "");
        let (mut app, _) = saving_app(&file);
        app.pilot().settle().await;
        let text = screen_text(&app);
        let footer = text.lines().last().unwrap();
        for word in ["Ctrl+S", "Save", "Ctrl+F", "Saved"] {
            assert!(footer.contains(word), "no {word} in {footer}");
        }
    })
    .await;
}

#[tokio::test]
async fn the_saved_places_hide_what_is_under_them() {
    local(async {
        let file = places_file("solid", "Tacoma, Washington\n");
        let (mut app, _) = saving_app(&file);
        ctrl(&mut app, 'f').await;
        let text = wait_for(&mut app, "Saved places").await;
        // every row between the top and bottom of the box: nothing of
        // the banner or the hour cards shows between its sides
        let top = text.lines().position(|l| l.contains('╭')).expect("no box");
        let bottom = text
            .lines()
            // the box's own bottom edge: the focused list wears a border too
            .position(|l| l.starts_with(" ╰"))
            .expect("no bottom");
        assert_eq!(bottom - top, 13, "{text}");
        for line in text.lines().skip(top + 1).take(bottom - top - 1) {
            let cells: Vec<char> = line.chars().collect();
            let left = cells.iter().position(|c| *c == '│').expect("no side");
            let right = cells.iter().rposition(|c| *c == '│').expect("no side");
            assert_eq!(right - left, 43, "{line}");
            let inside: String = cells[left + 1..right].iter().collect();
            assert!(
                !inside.contains(['▀', '▁', '▎', '▕']),
                "the screen shows through: {inside:?}"
            );
        }
        // and the box is one colour inside
        let buf = app.buffer();
        let (x0, y0) = (3u16, top as u16 + 1);
        let fill = buf[(x0, y0)].bg;
        for y in y0..bottom as u16 {
            for x in x0..x0 + 40 {
                assert_eq!(buf[(x, y)].bg, fill, "at {x},{y}");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn saving_and_unsaving_say_so_at_the_top_left_of_the_banner() {
    local(async {
        let file = places_file("flash", "");
        let (mut app, _) = saving_app(&file);
        app.pilot().settle().await;
        ctrl(&mut app, 's').await;
        let text = wait_for(&mut app, "Saved Seattle, Washington").await;
        // the banner's first row, hard against its left edge
        let banner_top = text.lines().position(|l| l.contains('▀')).unwrap();
        let line = text.lines().nth(banner_top).unwrap();
        let at = line
            .chars()
            .collect::<String>()
            .find("Saved Seattle")
            .unwrap_or(99);
        assert!(
            line.contains("Saved Seattle, Washington") && at <= 6,
            "{line}"
        );
        // it does not stay
        let gone = app
            .pilot()
            .settle_until(
                |app| !screen_text(app).contains("Saved Seattle, Washington"),
                std::time::Duration::from_secs(5),
            )
            .await;
        assert!(gone, "{}", screen_text(&app));
        // taking it off says so too
        ctrl(&mut app, 's').await;
        wait_for(&mut app, "Removed Seattle, Washington").await;
    })
    .await;
}

#[tokio::test]
async fn ctrl_q_quits_with_the_saved_places_open() {
    local(async {
        let file = places_file("quit", "Tacoma, Washington\n");
        let (mut app, _) = saving_app(&file);
        ctrl(&mut app, 'f').await;
        wait_for(&mut app, "Saved places").await;
        assert!(!app.quit_requested());
        ctrl(&mut app, 'q').await;
        assert!(app.quit_requested(), "Ctrl+Q did nothing under the list");
    })
    .await;
}

#[tokio::test]
async fn ctrl_u_goes_round_fahrenheit_british_and_metric() {
    local(async {
        let file = places_file("units", "");
        let (mut app, _) = saving_app(&file);
        app.pilot().settle().await;
        let before = screen_text(&app);
        assert!(before.contains("feels 48°F"), "{before}");
        assert!(before.contains("19 mph"), "{before}");

        // British: Celsius, and the miles stay
        ctrl(&mut app, 'u').await;
        let text = wait_for(&mut app, "feels 9°C").await;
        for want in ["19 mph", "Dewpoint 8°C", "Visibility 10 mi", "Celsius, mph"] {
            assert!(text.contains(want), "no {want} in:\n{text}");
        }
        assert!(!text.contains("°F") && !text.contains("km"), "{text}");

        // metric: everything
        ctrl(&mut app, 'u').await;
        let text = wait_for(&mut app, "31 km/h").await;
        for want in ["feels 9°C", "Visibility 16 km", "Celsius, km/h"] {
            assert!(text.contains(want), "no {want} in:\n{text}");
        }
        for gone in ["°F", "mph", "inHg", " mi "] {
            assert!(!text.contains(gone), "still {gone} in:\n{text}");
        }
        // the pressure line is only drawn where the wind tile has room
        assert_eq!(text.contains("hPa"), before.contains("inHg"), "{text}");
        // the hour cards and the days follow
        assert!(!text.contains("53°"), "{text}");

        ctrl(&mut app, 'u').await;
        let text = wait_for(&mut app, "feels 48°F").await;
        assert!(text.contains("Fahrenheit, mph"), "{text}");
    })
    .await;
}

#[tokio::test]
async fn the_units_chosen_are_kept_in_a_file() {
    local(async {
        let file = std::env::temp_dir().join(format!("witt-units-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let report = weather::parse(SEATTLE).unwrap();
        let kept = file.clone();
        let mut app = TestApp::new_styled(140, 52, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_fetcher(offline())
                    .with_units_file(Some(kept.clone())),
            )
        });
        ctrl(&mut app, 'u').await;
        wait_for(&mut app, "feels 9°C").await;
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "uk");
        assert_eq!(witt::settings::units(&file), Some(weather::Units::Uk));
        let _ = std::fs::remove_file(&file);
    })
    .await;
}

#[tokio::test]
async fn the_screen_can_start_in_metric() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let app = TestApp::new_styled(140, 52, CSS, move || {
            Box::new(
                WeatherScreen::with_status("Seattle", Status::Ready(report))
                    .with_fetcher(offline())
                    .with_units(weather::Units::Metric),
            )
        });
        let text = screen_text(&app);
        assert!(text.contains("feels 9°C"), "{text}");
        assert!(text.lines().last().unwrap().contains("Units"), "{text}");
    })
    .await;
}

/// Where `needle` starts on screen, as (column, row), for every time it
/// shows.
fn spots(text: &str, needle: &str) -> Vec<(u16, u16)> {
    text.lines()
        .enumerate()
        .flat_map(|(row, line)| {
            let chars: Vec<char> = line.chars().collect();
            let want: Vec<char> = needle.chars().collect();
            (0..chars.len().saturating_sub(want.len() - 1))
                .filter(move |&col| chars[col..col + want.len()] == want[..])
                .map(move |col| (col as u16, row as u16))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The rightmost place `needle` shows: in the dashboard, the column of
/// days ahead.
fn in_column(text: &str, needle: &str) -> Option<(u16, u16)> {
    spots(text, needle).into_iter().max_by_key(|&(col, _)| col)
}

async fn wheel(app: &mut TestApp, at: (u16, u16), down: bool, times: usize) {
    use crossterm::event::{MouseEvent, MouseEventKind};
    for _ in 0..times {
        app.process_event(textual_rs::event::AppEvent::Mouse(MouseEvent {
            kind: if down {
                MouseEventKind::ScrollDown
            } else {
                MouseEventKind::ScrollUp
            },
            column: at.0,
            row: at.1,
            modifiers: KeyModifiers::NONE,
        }));
    }
    app.pilot().settle().await;
}

/// The days ahead run off the bottom of a short dashboard. The wheel
/// over the column brings the rest into view, and no further.
#[tokio::test]
async fn the_wheel_scrolls_the_days_ahead() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(130, 36, Status::Ready(report));
        let before = screen_text(&app);
        let tue = in_column(&before, "Tue 12/01").expect("Tue in the column");
        let rows = before.lines().count();
        // Wednesday's last hours are off the bottom
        let wed = in_column(&before, "Wed 12/02").expect("Wed in the column");
        assert!(
            usize::from(wed.1) + 9 > rows - 2,
            "the column does not overflow at this size:\n{before}"
        );

        wheel(&mut app, (tue.0 + 2, tue.1 + 2), true, 40).await;
        let after = screen_text(&app);
        // Tuesday has scrolled out of the column, Wednesday is all there
        let tue_now = in_column(&after, "Tue 12/01");
        assert!(tue_now.is_none_or(|(col, _)| col < tue.0), "{after}");
        let wed_now = in_column(&after, "Wed 12/02").expect("Wed still shows");
        assert!(wed_now.1 < wed.1, "{after}");
        // and it stops where the last hour meets the bottom: nothing past it
        assert!(
            usize::from(wed_now.1) + 9 <= rows,
            "scrolled past the end:\n{after}"
        );

        wheel(&mut app, (tue.0 + 2, tue.1 + 2), false, 40).await;
        assert_eq!(in_column(&screen_text(&app), "Tue 12/01"), Some(tue));
    })
    .await;
}

/// Clicking a day in the list under the tiles scrolls the column to that
/// day's hours: to its top, or as near as the column goes for the last
/// day.
#[tokio::test]
async fn clicking_a_day_shows_its_hours_in_the_column() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(130, 36, Status::Ready(report));
        let before = screen_text(&app);
        let tue = in_column(&before, "Tue 12/01").expect("Tue in the column");
        // the list is the leftmost Wed
        let wed_line = spots(&before, "Wed 12/02")
            .into_iter()
            .min_by_key(|&(col, _)| col)
            .expect("Wed in the list");

        let wed = in_column(&before, "Wed 12/02").expect("Wed in the column");
        app.pilot().click(wed_line.0 + 2, wed_line.1).await;
        let after = screen_text(&app);
        let wed_now = in_column(&after, "Wed 12/02").expect("Wed in the column");
        assert!(wed_now.1 < wed.1, "Wed did not come up:\n{after}");
        // Tuesday's heading has gone up out of the column
        assert!(
            in_column(&after, "Tue 12/01").is_none_or(|(col, _)| col < tue.0),
            "{after}"
        );
        // and it went as far as the column goes: the wheel takes it no further
        wheel(&mut app, (tue.0 + 2, tue.1 + 2), true, 5).await;
        assert_eq!(screen_text(&app), after);

        // today's hours are the cards, so today goes back to the top
        let mon_line = spots(&after, "Mon 11/30")
            .into_iter()
            .min_by_key(|&(col, _)| col)
            .expect("Mon in the list");
        app.pilot().click(mon_line.0 + 2, mon_line.1).await;
        assert_eq!(in_column(&screen_text(&app), "Tue 12/01"), Some(tue));
    })
    .await;
}

/// When everything fits, the wheel leaves the column alone.
#[tokio::test]
async fn a_column_that_fits_does_not_scroll() {
    local(async {
        let report = weather::parse(SEATTLE).unwrap();
        let mut app = app_with(130, 60, Status::Ready(report));
        let before = screen_text(&app);
        let tue = in_column(&before, "Tue 12/01").expect("Tue in the column");
        wheel(&mut app, (tue.0 + 2, tue.1 + 2), true, 10).await;
        assert_eq!(screen_text(&app), before);
    })
    .await;
}
