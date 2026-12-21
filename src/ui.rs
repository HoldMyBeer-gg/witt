//! The weather screen: a place box on top, the forecast painted below it.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use textual_rs::event::keybinding::KeyBinding;
use textual_rs::event::timer::{TimerId, TimerTick};
use textual_rs::image::ImageProtocol;
use textual_rs::reactive::Reactive;
use textual_rs::widget::checkbox::messages::Changed as Checked;
use textual_rs::widget::context::AppContext;
use textual_rs::widget::input::messages::Submitted;
use textual_rs::widget::list_view::messages::{Highlighted, Selected};
use textual_rs::widget::screen::ModalScreen;
use textual_rs::widget::{EventPropagation, WidgetId};
use textual_rs::{Checkbox, Footer, Header, Image, Input, Label, ListView, Widget, WorkerResult};

use crate::favorites::{self, Favorites};

use textual_rs::canvas::{
    blend_color, braille_cell, braille_dot_index, mcgugan_box, VERTICAL_BLOCKS,
};

use crate::gfx::{self, Canvas, Phase, Rgb};
use crate::radar::{self, Polar};
use crate::weather::{self, Day, Kind, Report};

pub const CSS: &str = r#"
WeatherScreen {
    background: $background;
    color: $foreground;
    layout-direction: vertical;
}
Header {
    height: 1;
    background: $panel;
    color: $primary;
}
Footer {
    height: 1;
    background: $panel;
    color: $text;
}
/* The top bar: the place box and the menu on one row, and a clear row
   between them and the sky. */
TopBar {
    height: 2;
    layout-direction: horizontal;
}
/* The place box is Textual's compact Input: one row, no frame, and only
   as wide as a city name needs. */
Input {
    border: none;
    height: 1;
    width: 34;
    padding: 0 1;
}
Input:focus { border: none; }
/* The saved places: a list that drops down under the place box, over
   the dashboard. The dashboard is left as it is: the framework's dimming
   cannot reach into the pictures, so it would dim the words and not the
   sky behind them. */
ModalScreen { background: transparent; }
SavedPlaces {
    width: 44;
    height: 14;
    margin: 2 0 0 1;
    padding: 0 1;
    background: $panel;
    border: round $primary;
    layout-direction: vertical;
}
SavedPlaces Label { height: 1; }
SavedPlaces ListView { flex-grow: 1; }
/* The menu: a row of switches beside the place box. Each one adds or
   removes a feature by putting a class on the screen. */
Menu {
    width: 87;
    height: 1;
    layout-direction: vertical;
}
MenuGap { display: none; }
MenuPad {
    width: 3;
    height: 1;
}
MenuRow {
    height: 1;
    layout-direction: horizontal;
}
Toggle {
    height: 1;
    width: 12;
}
@media (width < 122) {
    Menu { display: none; }
}
WeatherView {
    flex-grow: 1;
    layout-direction: vertical;
    color: $foreground;
}
Hero { height: 8; }
Today { height: 11; }
Cards {
    height: 8;
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
}
DayLines { height: 4; }

/* Breakpoints, in terminal cells. Five rows go to the header, the place
   box and the footer. Each panel paints to fit the box it is given. */
@media (height < 32) {
    Cards { height: 7; }
}
@media (height < 31) {
    Hero { height: 6; }
    Cards { display: none; }
}
@media (height < 26) {
    Today { height: 5; }
}
@media (width < 78) {
    Cards { display: none; }
}
@media (min-height: 31) and (min-width: 78) {
    DayLines { display: none; }
}

/* The dashboard: the sky, then tiles on the left and the days ahead in
   a column on the right. It takes over when the window has room for it,
   unless Ctrl+D has put the screen in compact. */
Dashboard {
    display: none;
    flex-grow: 1;
    layout-direction: vertical;
    color: $foreground;
}
DashBody { flex-grow: 1; layout-direction: horizontal; }
DashLeft { flex-grow: 1; layout-direction: vertical; }
/* With room for six hour cards or more, the left column is as wide as a
   whole number of them (13 columns each, and one of margin), so the
   hours, the tiles and the day cards all end on one edge. The columns
   left over go to the right. */
@media (min-width: 113) {
    DashLeft { flex-grow: 0; }
    DashRight { width: auto; flex-grow: 1; }
}
@media (min-width: 113) { DashLeft { width: 79; } }
@media (min-width: 126) { DashLeft { width: 92; } }
@media (min-width: 149) { DashLeft { width: 105; } }
@media (min-width: 162) { DashLeft { width: 118; } }
@media (min-width: 175) { DashLeft { width: 131; } }
@media (min-width: 188) { DashLeft { width: 144; } }
@media (min-width: 201) { DashLeft { width: 157; } }
Hours { height: 10; }
/* The tiles and the day cards are two rows of one three-column grid,
   so their edges line up whatever the width. */
TileRow {
    height: 9;
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
}
@media (min-width: 110) and (min-height: 32) {
    Dashboard { display: flex; }
    WeatherView { display: none; }
}
@media (max-height: 39) {
    Dashboard Cards { display: none; }
}
/* Too short for day cards but with four rows to spare: the day list. */
Dashboard DayLines { display: none; }
@media (min-height: 36) and (max-height: 39) {
    Dashboard DayLines { display: flex; }
}

WeatherScreen.compact Dashboard { display: none; }
WeatherScreen.compact WeatherView { display: flex; }

/* The right-hand column of the dashboard: a radar tile over the days
   ahead. */
DashRight {
    width: 34;
    layout-direction: vertical;
}
/* The map takes the rows the days do not need, and the column is
   capped so the map stays near square: a cell is twice as tall as wide. */
/* A column clear of the cards on its left, a row clear of the days. */
Radar { flex-grow: 1; margin: 0 0 1 1; }
Ahead { height: 21; }
@media (min-height: 50) { DashRight { max-width: 80; } }
@media (min-height: 70) { DashRight { max-width: 120; } }
@media (min-height: 100) { DashRight { max-width: 180; } }
/* A shorter window gets a short radar, and the days take what is left. */
@media (max-height: 49) {
    Radar { height: 12; flex-grow: 0; }
    Ahead { height: auto; flex-grow: 1; }
}
@media (max-height: 39) {
    Radar { height: 8; }
}

/* Ctrl+G gives the radar the whole screen. */
RadarScreen {
    display: none;
    flex-grow: 1;
    layout-direction: vertical;
}
RadarFull { flex-grow: 1; }
WeatherScreen.radar-full RadarScreen { display: flex; }
WeatherScreen.radar-full Dashboard { display: none; }
WeatherScreen.radar-full WeatherView { display: none; }

/* What the menu's switches take away. */
WeatherScreen.no-hours Hours { display: none; }
WeatherScreen.no-wind Wind { display: none; }
WeatherScreen.no-humidity Humidity { display: none; }
WeatherScreen.no-sun Sun { display: none; }
WeatherScreen.no-days Cards { display: none; }
WeatherScreen.no-days DayLines { display: none; }
WeatherScreen.no-days Ahead { display: none; }
WeatherScreen.no-radar Radar { display: none; }
"#;

/// What the forecast area is showing.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Waiting on a fetch for this place.
    Loading(String),
    Ready(Report),
    Failed(String),
}

/// What the radar panels are showing.
#[derive(Debug, Clone, PartialEq)]
pub enum RadarStatus {
    /// No radar to show, and why.
    Off(String),
    Loading,
    Ready(Arc<RadarShot>),
    Failed(String),
}

/// Radar sweeps, cleaned of specks, oldest first, and the place they
/// are shown around. One sweep, or the last few for a loop.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarShot {
    pub frames: Vec<Polar>,
    /// Latitude and longitude of the place at the middle of the picture.
    pub place: (f64, f64),
}

/// Something that gets the last so many radar sweeps for a latitude and
/// longitude, oldest first. The app uses [`radar::fetch_recent`]; tests
/// hand in their own.
pub type RadarFetcher = Arc<dyn Fn(f64, f64, usize) -> Result<Vec<Polar>, String> + Send + Sync>;

/// How many sweeps a loop plays: about an hour of weather.
pub const LOOP_FRAMES: usize = 6;

/// Which of `frames` sweeps a loop shows `t` seconds in: half a second
/// each, oldest first, then a second and a half more on the newest.
pub fn loop_frame(frames: usize, t: f32) -> usize {
    if frames < 2 {
        return 0;
    }
    let (step, rest) = (0.5, 1.5);
    let round = frames as f32 * step + rest;
    let at = t.max(0.0) % round;
    ((at / step) as usize).min(frames - 1)
}

/// How often the radar refreshes itself. A station starts a new volume
/// every five to ten minutes, and SAILS scans the lowest tilt again part
/// way through, so a new sweep can land every couple of minutes.
pub const RADAR_EVERY: Duration = Duration::from_secs(2 * 60);

/// Run slow work where it cannot hold the app open, and wait for its
/// answer. The work gets a thread of its own, not one of the runtime's:
/// a runtime will not close until its blocking tasks end, so a download
/// in flight used to keep the app from quitting.
pub async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (answer, waiting) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        // nobody waiting means the app has gone on without it
        let _ = answer.send(work());
    });
    waiting
        .await
        .unwrap_or_else(|_| Err("the fetch stopped without an answer".to_string()))
}

/// A finished radar fetch, tagged with the spot it was for.
struct RadarFetched {
    place: (f64, f64),
    /// How many scans were asked for.
    asked: usize,
    result: Result<Vec<Polar>, String>,
}

/// A switch in the menu was flipped.
struct FeatureToggled {
    feature: &'static str,
    on: bool,
}

/// The menu's switches: the label shown, the name the stylesheet knows
/// the feature by, and whether it starts switched on.
const FEATURES: [(&str, &str, bool); 7] = [
    ("Hours", "hours", true),
    ("Wind", "wind", true),
    ("Humidity", "humidity", true),
    ("Sun", "sun", true),
    ("Days", "days", true),
    ("Radar", "radar", true),
    // a loop downloads several scans of about 4 MB, so it is asked for
    (LOOP, LOOP_FEATURE, false),
];
const LOOP: &str = "Loop";
const LOOP_FEATURE: &str = "loop";

/// When the forecast on screen landed, shared by the screen and its view.
type Landed = Arc<Mutex<Instant>>;

/// Whole minutes since the forecast on screen landed.
fn minutes_since(landed: &Landed) -> u64 {
    landed
        .lock()
        .map(|then| then.elapsed().as_secs() / 60)
        .unwrap_or(0)
}

/// How often the forecast refreshes itself.
pub const REFRESH_EVERY: Duration = Duration::from_secs(15 * 60);

/// What to show once a fetch ends, and a short note to go with it.
/// A forecast already on screen outlives a failed refresh.
pub fn after_fetch(current: &Status, result: Result<Report, String>) -> (Status, String) {
    match (result, current) {
        (Ok(report), _) => (Status::Ready(report), String::new()),
        (Err(_), Status::Ready(_)) => (current.clone(), "refresh failed".to_string()),
        (Err(why), _) => (Status::Failed(why), String::new()),
    }
}

/// Something that gets a forecast for a typed place. The app uses
/// [`weather::fetch`]; tests hand in their own.
pub type Fetcher = Arc<dyn Fn(&str) -> Result<Report, String> + Send + Sync>;

/// A finished fetch, tagged with the place it was for so a slow answer
/// to an older request can be told apart from the current one.
struct Fetched {
    place: String,
    result: Result<Report, String>,
}

static BINDINGS: &[KeyBinding] = &[
    KeyBinding {
        key: KeyCode::Char('r'),
        modifiers: KeyModifiers::CONTROL,
        action: "refresh",
        description: "Refresh",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('t'),
        modifiers: KeyModifiers::CONTROL,
        action: "motion",
        description: "Motion",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('d'),
        modifiers: KeyModifiers::CONTROL,
        action: "view",
        description: "View",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('g'),
        modifiers: KeyModifiers::CONTROL,
        action: "radar",
        description: "Radar",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('q'),
        modifiers: KeyModifiers::CONTROL,
        action: "quit",
        description: "Quit",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('s'),
        modifiers: KeyModifiers::CONTROL,
        action: "save",
        description: "Save",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('f'),
        modifiers: KeyModifiers::CONTROL,
        action: "saved",
        description: "Saved",
        show: true,
    },
    KeyBinding {
        key: KeyCode::Char('u'),
        modifiers: KeyModifiers::CONTROL,
        action: "units",
        description: "Units",
        show: true,
    },
    saved_key('1', "saved_1"),
    saved_key('2', "saved_2"),
    saved_key('3', "saved_3"),
    saved_key('4', "saved_4"),
    saved_key('5', "saved_5"),
    saved_key('6', "saved_6"),
    saved_key('7', "saved_7"),
    saved_key('8', "saved_8"),
    saved_key('9', "saved_9"),
];

/// Alt and a number: straight to that saved place.
const fn saved_key(number: char, action: &'static str) -> KeyBinding {
    KeyBinding {
        key: KeyCode::Char(number),
        modifiers: KeyModifiers::ALT,
        action,
        description: "Saved place",
        show: false,
    }
}

/// How long a word of confirmation stays on the banner.
const FLASH_FOR: Duration = Duration::from_millis(2500);

/// A word of confirmation and when it was said. Shared with the view.
type Flash = Arc<Mutex<Option<(String, Instant)>>>;

/// The units a shared switch stands at.
fn units_at(place: &AtomicU8) -> weather::Units {
    let all = weather::Units::ALL;
    all[place.load(Ordering::Relaxed) as usize % all.len()]
}

/// Where these units stand in the round.
fn units_place(units: weather::Units) -> u8 {
    weather::Units::ALL
        .iter()
        .position(|u| *u == units)
        .unwrap_or(0) as u8
}

/// What the list of saved places was closed with: a place to go to, or
/// nothing.
struct Chosen(Option<String>);

/// The list of saved places, shown over the screen.
struct SavedPlaces {
    favorites: Arc<Reactive<Favorites>>,
    file: Option<PathBuf>,
    own_id: Cell<Option<WidgetId>>,
    /// Which place the bar is on.
    at: Cell<usize>,
}

impl SavedPlaces {
    /// Take the place under the bar off the list.
    fn drop_place(&self, ctx: &AppContext) {
        let mut kept = self.favorites.get_untracked();
        let Some(gone) = kept.names().get(self.at.get()).cloned() else {
            return;
        };
        kept.remove(&gone);
        self.at
            .set(self.at.get().min(kept.names().len().saturating_sub(1)));
        if let Some(file) = &self.file {
            let _ = favorites::save(file, &kept);
        }
        self.favorites.set(kept);
        if let Some(id) = self.own_id.get() {
            ctx.request_recompose(id);
        }
    }
}

impl Widget for SavedPlaces {
    fn widget_type_name(&self) -> &'static str {
        "SavedPlaces"
    }

    fn on_mount(&self, id: WidgetId) {
        self.own_id.set(Some(id));
    }

    fn on_unmount(&self, _id: WidgetId) {
        self.own_id.set(None);
    }

    fn compose(&self) -> Vec<Box<dyn Widget>> {
        let places = self.favorites.get_untracked().names();
        let mut inside: Vec<Box<dyn Widget>> = vec![Box::new(Label::new("Saved places"))];
        if places.is_empty() {
            inside.push(Box::new(Label::new("Nothing saved yet.")));
            inside.push(Box::new(Label::new("Ctrl+S saves the place on screen.")));
        } else {
            let list = ListView::new(places);
            list.selected.set(self.at.get());
            inside.push(Box::new(list));
            inside.push(Box::new(Label::new("Enter goes  Del drops  Esc closes")));
        }
        inside
    }

    fn on_event(&self, event: &dyn std::any::Any, ctx: &AppContext) -> EventPropagation {
        if let Some(picked) = event.downcast_ref::<Selected>() {
            // the list shows names; what goes back is what finds the place
            let kept = self.favorites.get_untracked();
            let ask = kept.asks_for(&picked.value).unwrap_or(&picked.value);
            ctx.pop_screen_with(Chosen(Some(ask.to_string())));
            return EventPropagation::Stop;
        }
        if let Some(moved) = event.downcast_ref::<Highlighted>() {
            self.at.set(moved.index);
            return EventPropagation::Stop;
        }
        EventPropagation::Continue
    }

    fn key_bindings(&self) -> &[KeyBinding] {
        SAVED_BINDINGS
    }

    fn on_action(&self, action: &str, ctx: &AppContext) {
        match action {
            "close" => ctx.pop_screen_with(Chosen(None)),
            "drop" => self.drop_place(ctx),
            _ => {}
        }
    }

    fn render(&self, _ctx: &AppContext, _area: Rect, _buf: &mut Buffer) {}
}

/// The list's own keys. The list inside it has the keyboard, and keys
/// it has no use for are looked up here next.
static SAVED_BINDINGS: &[KeyBinding] = &[
    KeyBinding {
        key: KeyCode::Esc,
        modifiers: KeyModifiers::NONE,
        action: "close",
        description: "Close",
        show: false,
    },
    KeyBinding {
        key: KeyCode::Delete,
        modifiers: KeyModifiers::NONE,
        action: "drop",
        description: "Drop",
        show: false,
    },
    KeyBinding {
        key: KeyCode::Backspace,
        modifiers: KeyModifiers::NONE,
        action: "drop",
        description: "Drop",
        show: false,
    },
];

/// Root screen. Owns the place and the fetches.
pub struct WeatherScreen {
    status: Arc<Reactive<Status>>,
    place: RefCell<String>,
    own_id: Cell<Option<WidgetId>>,
    /// Whether to fetch as soon as the screen is mounted.
    fetch_on_mount: Cell<bool>,
    fetcher: RefCell<Fetcher>,
    /// Whether rain and snow fall. Shared with the view.
    motion: Arc<AtomicBool>,
    /// Which units the figures are in: a place in `Units::ALL`. Shared
    /// with the view.
    units: Arc<AtomicU8>,
    /// Where the units are kept between runs, if anywhere.
    units_file: RefCell<Option<PathBuf>>,
    /// A word about the last refresh, shown beside the source.
    note: Arc<Reactive<String>>,
    refresh_every: Cell<Duration>,
    /// The timer that asks for a refresh.
    refresh_timer: Cell<Option<TimerId>>,
    /// True while a fetch is on its way.
    busy: Cell<bool>,
    radar: Arc<Reactive<RadarStatus>>,
    /// Whether the radar plays its last few sweeps. Shared with the view.
    /// The saved places. Shared with the view, which stars one.
    favorites: Arc<Reactive<Favorites>>,
    /// Where they are kept, if anywhere.
    favorites_file: RefCell<Option<PathBuf>>,
    /// What a key press just did, for the banner to say for a moment.
    flash: Flash,
    radar_loop: Arc<AtomicBool>,
    /// True while the older sweeps of a loop are being fetched.
    radar_loop_loading: Arc<AtomicBool>,
    /// True when the last refresh failed and the picture is an old one.
    radar_stale: Arc<AtomicBool>,
    radar_fetcher: RefCell<RadarFetcher>,
    /// Whether to fetch the radar at mount for a forecast that was
    /// handed in. Only when a radar fetcher was handed in too.
    radar_on_mount: Cell<bool>,
    radar_timer: Cell<Option<TimerId>>,
    radar_busy: Cell<bool>,
    /// When the forecast on screen landed. Shared with the view, which
    /// moves the time of day on by how long ago that was.
    landed: Landed,
}

impl WeatherScreen {
    /// A screen that fetches `place` as soon as it is on screen.
    /// An empty place means wherever the IP address is.
    pub fn new(place: &str) -> Self {
        let place = place.trim().to_string();
        Self {
            status: Arc::new(Reactive::new(Status::Loading(place.clone()))),
            place: RefCell::new(place),
            own_id: Cell::new(None),
            fetch_on_mount: Cell::new(true),
            fetcher: RefCell::new(Arc::new(weather::fetch)),
            motion: Arc::new(AtomicBool::new(true)),
            units: Arc::new(AtomicU8::new(0)),
            units_file: RefCell::new(None),
            note: Arc::new(Reactive::new(String::new())),
            refresh_every: Cell::new(REFRESH_EVERY),
            refresh_timer: Cell::new(None),
            busy: Cell::new(false),
            radar: Arc::new(Reactive::new(RadarStatus::Off("No radar yet.".into()))),
            favorites: Arc::new(Reactive::new(Favorites::default())),
            favorites_file: RefCell::new(None),
            flash: Flash::default(),
            radar_loop: Arc::new(AtomicBool::new(false)),
            radar_loop_loading: Arc::new(AtomicBool::new(false)),
            radar_stale: Arc::new(AtomicBool::new(false)),
            radar_fetcher: RefCell::new(Arc::new(radar::fetch_recent)),
            radar_on_mount: Cell::new(false),
            radar_timer: Cell::new(None),
            radar_busy: Cell::new(false),
            landed: Arc::new(Mutex::new(Instant::now())),
        }
    }

    /// Show the forecast as one that landed `age` ago.
    pub fn with_forecast_age(self, age: Duration) -> Self {
        if let (Ok(mut landed), Some(then)) = (self.landed.lock(), Instant::now().checked_sub(age))
        {
            *landed = then;
        }
        self
    }

    /// Keep the saved places in `file`, and start with what it holds.
    /// With no file they last as long as the app runs.
    pub fn with_favorites_file(self, file: Option<PathBuf>) -> Self {
        if let Some(file) = &file {
            self.favorites.set(favorites::load(file));
        }
        *self.favorites_file.borrow_mut() = file;
        self
    }

    /// Show the forecast for `place`.
    fn go(&self, place: &str, ctx: &AppContext) {
        *self.place.borrow_mut() = crate::geo::clean(place);
        self.load(ctx, false);
    }

    /// Save the place on screen, or unsave it if it is saved.
    fn save_place(&self) {
        let Status::Ready(report) = self.status.get_untracked() else {
            return;
        };
        let mut kept = self.favorites.get_untracked();
        // what was typed to find it is kept too: a zip finds the same spot
        // again, where the name it came back with may not
        let typed = self.place.borrow().clone();
        let full = kept.is_full() && !kept.contains(&report.place);
        let said = match kept.toggle_asked(&report.place, &typed) {
            true => format!("Saved {}", report.place),
            false if full => format!("The list is full at {} places", favorites::MOST),
            false => format!("Removed {}", report.place),
        };
        let wrote = match self.favorites_file.borrow().as_ref() {
            Some(file) => favorites::save(file, &kept),
            None => Ok(()),
        };
        // a key that did something says what, where the eye is
        let said = wrote.map(|()| said).unwrap_or_else(|why| why);
        if let Ok(mut flash) = self.flash.lock() {
            *flash = Some((said, Instant::now()));
        }
        self.favorites.set(kept);
    }

    /// Open the list of saved places and wait for what it is closed with.
    fn open_saved(&self, ctx: &AppContext) {
        let Some(id) = self.own_id.get() else { return };
        let list = SavedPlaces {
            favorites: self.favorites.clone(),
            file: self.favorites_file.borrow().clone(),
            own_id: Cell::new(None),
            at: Cell::new(0),
        };
        let closed = ctx.push_screen_wait(Box::new(ModalScreen::new(Box::new(list))));
        ctx.run_worker(id, async move {
            let chosen = closed
                .await
                .ok()
                .and_then(|with| with.downcast::<Chosen>().ok());
            chosen.map(|chosen| *chosen).unwrap_or(Chosen(None))
        });
    }

    /// Get radar sweeps from `fetcher` and not from the network, and
    /// fetch one as soon as the screen is up.
    pub fn with_radar(self, fetcher: RadarFetcher) -> Self {
        *self.radar_fetcher.borrow_mut() = fetcher;
        self.radar_on_mount.set(true);
        self
    }

    /// Fetch the radar for the place the forecast is for. A sweep
    /// already on screen stays until the new one arrives.
    fn load_radar(&self, ctx: &AppContext) {
        let Some(id) = self.own_id.get() else { return };
        let coords = match self.status.get_untracked() {
            Status::Ready(report) => report.coords,
            _ => None,
        };
        // no forecast yet: the radar waits for it, and is asked for again
        // when it lands
        if !matches!(self.status.get_untracked(), Status::Ready(_)) {
            return;
        }
        let Some(place) = coords else {
            self.radar.set(RadarStatus::Off(
                "No position is known for this place.".into(),
            ));
            return;
        };
        let showing = match self.radar.get_untracked() {
            RadarStatus::Ready(shot) if shot.place == place => shot.frames.len(),
            _ => 0,
        };
        let showing_this_place = showing > 0;
        if !showing_this_place {
            self.radar.set(RadarStatus::Loading);
        }
        if self.radar_busy.replace(true) {
            return;
        }
        // a place new to the screen gets its newest sweep first, which is
        // quick; the rest of a loop follows once that is up
        let frames = if showing_this_place && self.radar_loop.load(Ordering::Relaxed) {
            LOOP_FRAMES
        } else {
            1
        };
        // a loop already playing only gets its newest scan: no news
        self.radar_loop_loading
            .store(frames > 1 && showing < 2, Ordering::Relaxed);
        let fetch = self.radar_fetcher.borrow().clone();
        ctx.run_worker(id, async move {
            let result = off_thread(move || fetch(place.0, place.1, frames)).await;
            RadarFetched {
                place,
                asked: frames,
                result,
            }
        });
    }

    /// Get forecasts from `fetcher` and not from the network. The radar
    /// stays off the network too: it reports nothing unless
    /// [`WeatherScreen::with_radar`] gives it a source, before or after.
    pub fn with_fetcher(self, fetcher: Fetcher) -> Self {
        *self.fetcher.borrow_mut() = fetcher;
        if !self.radar_on_mount.get() {
            *self.radar_fetcher.borrow_mut() =
                Arc::new(|_, _, _| Err("no radar source was given".to_string()));
        }
        self
    }

    /// Refresh on a different beat than every fifteen minutes.
    pub fn with_refresh_every(self, every: Duration) -> Self {
        self.refresh_every.set(every);
        self
    }

    /// Start with falling rain and snow on or off. Ctrl+T flips it.
    /// Starts in these units. Ctrl+U goes round them.
    pub fn with_units(self, units: weather::Units) -> Self {
        self.units.store(units_place(units), Ordering::Relaxed);
        self
    }

    /// Keeps the units chosen with Ctrl+U in this file.
    pub fn with_units_file(self, file: Option<PathBuf>) -> Self {
        *self.units_file.borrow_mut() = file;
        self
    }

    /// Ctrl+U: the next units, said on the banner and kept for next time.
    fn next_units(&self) {
        let units = units_at(&self.units).next();
        self.units.store(units_place(units), Ordering::Relaxed);
        let kept = match self.units_file.borrow().as_ref() {
            Some(file) => crate::settings::keep_units(file, units),
            None => Ok(()),
        };
        let said = match kept {
            Ok(()) => units.said().to_string(),
            Err(why) => format!("{}, {why}", units.said()),
        };
        if let Ok(mut flash) = self.flash.lock() {
            *flash = Some((said, Instant::now()));
        }
    }

    pub fn with_motion(self, on: bool) -> Self {
        self.motion.store(on, Ordering::Relaxed);
        self
    }

    /// A screen that starts out showing `status` and fetches nothing
    /// until asked.
    pub fn with_status(place: &str, status: Status) -> Self {
        let screen = Self::new(place);
        screen.status.set(status);
        screen.fetch_on_mount.set(false);
        screen
    }

    /// Start a fetch. A quiet one leaves a forecast that is already on
    /// screen where it is until the new one arrives, so nothing blinks.
    fn load(&self, ctx: &AppContext, quiet: bool) {
        let place = self.place.borrow().clone();
        let showing = matches!(self.status.get_untracked(), Status::Ready(_));
        if !(quiet && showing) {
            self.status.set(Status::Loading(place.clone()));
            self.note.set(String::new());
        }
        let Some(id) = self.own_id.get() else { return };
        self.busy.set(true);
        let fetch = self.fetcher.borrow().clone();
        ctx.run_worker(id, async move {
            let asked = place.clone();
            let result = off_thread(move || fetch(&asked)).await;
            Fetched { place, result }
        });
    }
}

impl Widget for WeatherScreen {
    fn widget_type_name(&self) -> &'static str {
        "WeatherScreen"
    }

    fn on_mount(&self, id: WidgetId) {
        self.own_id.set(Some(id));
    }

    fn on_mounted(&self, id: WidgetId, ctx: &AppContext) {
        let timer = ctx.set_interval(id, self.refresh_every.get());
        self.refresh_timer.set(Some(timer.id()));
        let timer = ctx.set_interval(id, RADAR_EVERY);
        self.radar_timer.set(Some(timer.id()));
        if self.fetch_on_mount.get() {
            self.load(ctx, false);
        } else if self.radar_on_mount.get() {
            self.load_radar(ctx);
        }
    }

    fn on_unmount(&self, _id: WidgetId) {
        self.own_id.set(None);
    }

    fn compose(&self) -> Vec<Box<dyn Widget>> {
        let shared = Shared {
            status: self.status.clone(),
            motion: self.motion.clone(),
            units: self.units.clone(),
            note: self.note.clone(),
            radar: self.radar.clone(),
            radar_loop: self.radar_loop.clone(),
            radar_loop_loading: self.radar_loop_loading.clone(),
            radar_stale: self.radar_stale.clone(),
            favorites: self.favorites.clone(),
            flash: self.flash.clone(),
            landed: self.landed.clone(),
            ahead_scroll: Arc::new(AtomicUsize::new(0)),
        };
        vec![
            Box::new(Header::new("Weather")),
            Box::new(Group {
                name: "TopBar",
                nodes: vec![
                    Node::PlaceBox,
                    Node::Group(
                        "Menu",
                        vec![
                            Node::Group("MenuGap", Vec::new()),
                            Node::Group(
                                "MenuRow",
                                // a little air between the place box and
                                // the first switch
                                std::iter::once(Node::Group("MenuPad", Vec::new()))
                                    .chain(FEATURES.iter().map(|&(label, feature, on)| {
                                        Node::Toggle(label, feature, on)
                                    }))
                                    .collect(),
                            ),
                        ],
                    ),
                ],
                shared: shared.clone(),
            }),
            Box::new(Group {
                name: "WeatherView",
                nodes: vec![
                    Node::Panel(Part::Hero),
                    Node::Panel(Part::Today),
                    Node::Group(
                        "Cards",
                        (0..3).map(|i| Node::Panel(Part::DayCard(i))).collect(),
                    ),
                    Node::Panel(Part::DayLines),
                ],
                shared: shared.clone(),
            }),
            Box::new(Group {
                name: "Dashboard",
                nodes: vec![
                    Node::Panel(Part::Hero),
                    Node::Group(
                        "DashBody",
                        vec![
                            Node::Group(
                                "DashLeft",
                                vec![
                                    Node::Panel(Part::Hours),
                                    Node::Group(
                                        "TileRow",
                                        vec![
                                            Node::Panel(Part::Wind),
                                            Node::Panel(Part::Humidity),
                                            Node::Panel(Part::Sun),
                                        ],
                                    ),
                                    Node::Group(
                                        "Cards",
                                        (0..3).map(|i| Node::Panel(Part::DayCard(i))).collect(),
                                    ),
                                    Node::Panel(Part::DayLines),
                                ],
                            ),
                            Node::Group(
                                "DashRight",
                                vec![Node::Panel(Part::Radar), Node::Panel(Part::Ahead)],
                            ),
                        ],
                    ),
                ],
                shared: shared.clone(),
            }),
            Box::new(Group {
                name: "RadarScreen",
                nodes: vec![Node::Panel(Part::RadarFull)],
                shared,
            }),
            Box::new(Footer),
        ]
    }

    fn key_bindings(&self) -> &[KeyBinding] {
        BINDINGS
    }

    fn on_action(&self, action: &str, ctx: &AppContext) {
        match action {
            "refresh" => self.load(ctx, true),
            "motion" => {
                self.motion.fetch_xor(true, Ordering::Relaxed);
            }
            "units" => self.next_units(),
            "view" => {
                if let Some(id) = self.own_id.get() {
                    ctx.toggle_class(id, "compact");
                }
            }
            "radar" => {
                if let Some(id) = self.own_id.get() {
                    ctx.toggle_class(id, "radar-full");
                }
            }
            "quit" => ctx.quit(),
            "save" => self.save_place(),
            "saved" => self.open_saved(ctx),
            _ => {
                // "saved_3" is the third saved place, if there is one
                let nth = action
                    .strip_prefix("saved_")
                    .and_then(|n| n.parse::<usize>().ok());
                let kept = self.favorites.get_untracked();
                let place = nth
                    .and_then(|n| kept.asks(n.wrapping_sub(1)))
                    .map(str::to_string);
                if let Some(place) = place {
                    self.go(&place, ctx);
                }
            }
        }
    }

    fn on_event(&self, event: &dyn std::any::Any, ctx: &AppContext) -> EventPropagation {
        if let Some(submitted) = event.downcast_ref::<Submitted>() {
            self.go(&submitted.value, ctx);
            return EventPropagation::Stop;
        }
        if let Some(closed) = event.downcast_ref::<WorkerResult<Chosen>>() {
            if let Chosen(Some(place)) = &closed.value {
                self.go(place, ctx);
            }
            return EventPropagation::Stop;
        }
        if let Some(tick) = event.downcast_ref::<TimerTick>() {
            // a refresh still on its way is left to finish
            if Some(tick.timer) == self.refresh_timer.get() && !self.busy.get() {
                self.load(ctx, true);
            }
            if Some(tick.timer) == self.radar_timer.get() {
                self.load_radar(ctx);
            }
            return EventPropagation::Stop;
        }
        if let Some(toggled) = event.downcast_ref::<FeatureToggled>() {
            if toggled.feature == LOOP_FEATURE {
                self.radar_loop.store(toggled.on, Ordering::Relaxed);
                if toggled.on {
                    self.load_radar(ctx);
                }
                return EventPropagation::Stop;
            }
            if let Some(id) = self.own_id.get() {
                let class = format!("no-{}", toggled.feature);
                if toggled.on {
                    ctx.remove_class(id, &class);
                } else {
                    ctx.add_class(id, &class);
                }
            }
            return EventPropagation::Stop;
        }
        if let Some(done) = event.downcast_ref::<WorkerResult<RadarFetched>>() {
            self.radar_busy.set(false);
            self.radar_loop_loading.store(false, Ordering::Relaxed);
            let fetched = &done.value;
            let current = match self.status.get_untracked() {
                Status::Ready(report) => report.coords,
                _ => None,
            };
            if current == Some(fetched.place) {
                let had = match self.radar.get_untracked() {
                    RadarStatus::Ready(shot) if shot.place == fetched.place => shot.frames.len(),
                    _ => 0,
                };
                match &fetched.result {
                    Ok(frames) if !frames.is_empty() => {
                        self.radar_stale.store(false, Ordering::Relaxed);
                        self.radar.set(RadarStatus::Ready(Arc::new(RadarShot {
                            frames: frames.iter().map(Polar::despeckled).collect(),
                            place: fetched.place,
                        })));
                        // the newest is up: now the rest of the loop, once.
                        // A loop that came back one scan long is all there is
                        if fetched.asked == 1 && self.radar_loop.load(Ordering::Relaxed) {
                            self.load_radar(ctx);
                        }
                    }
                    Ok(_) => self
                        .radar
                        .set(RadarStatus::Failed("no recent scans".into())),
                    // a refresh that failed leaves the picture on screen,
                    // marked as an old one
                    Err(_) if had > 0 => self.radar_stale.store(true, Ordering::Relaxed),
                    Err(why) => self.radar.set(RadarStatus::Failed(why.clone())),
                }
            } else if current.is_some() {
                // the place changed while this was on its way, and its
                // own fetch was turned away as busy: ask now
                self.load_radar(ctx);
            }
            return EventPropagation::Stop;
        }
        if let Some(done) = event.downcast_ref::<WorkerResult<Fetched>>() {
            let fetched = &done.value;
            if fetched.place == *self.place.borrow() {
                self.busy.set(false);
                if let (Ok(_), Ok(mut landed)) = (&fetched.result, self.landed.lock()) {
                    *landed = Instant::now();
                }
                let (status, note) =
                    after_fetch(&self.status.get_untracked(), fetched.result.clone());
                self.status.set(status);
                self.note.set(note);
                self.load_radar(ctx);
            }
            return EventPropagation::Stop;
        }
        EventPropagation::Continue
    }

    fn render(&self, _ctx: &AppContext, _area: Rect, _buf: &mut Buffer) {}
}

/// What every panel reads: the forecast, the motion switch and the
/// note about the last refresh.
#[derive(Clone)]
struct Shared {
    status: Arc<Reactive<Status>>,
    motion: Arc<AtomicBool>,
    /// Which units the figures are in: a place in `Units::ALL`.
    units: Arc<AtomicU8>,
    note: Arc<Reactive<String>>,
    radar: Arc<Reactive<RadarStatus>>,
    radar_loop: Arc<AtomicBool>,
    radar_loop_loading: Arc<AtomicBool>,
    radar_stale: Arc<AtomicBool>,
    favorites: Arc<Reactive<Favorites>>,
    flash: Flash,
    landed: Landed,
    /// How many rows the days ahead are scrolled down.
    ahead_scroll: Arc<AtomicUsize>,
}

/// One entry in a group: a panel that paints, or a group inside it.
#[derive(Clone)]
enum Node {
    Panel(Part),
    Group(&'static str, Vec<Node>),
    /// The box a place is typed into.
    PlaceBox,
    /// A menu switch: its label, the feature it adds or removes, and
    /// whether it starts on.
    Toggle(&'static str, &'static str, bool),
}

/// A box of panels that paints nothing itself. Its name is its type in
/// the stylesheet, which says how it is laid out, how big each panel is
/// and which of them show.
struct Group {
    name: &'static str,
    nodes: Vec<Node>,
    shared: Shared,
}

impl Widget for Group {
    fn widget_type_name(&self) -> &'static str {
        self.name
    }

    fn compose(&self) -> Vec<Box<dyn Widget>> {
        self.nodes
            .iter()
            .map(|node| match node {
                Node::Panel(part) => Box::new(Panel {
                    part: *part,
                    status: self.shared.status.clone(),
                    own_id: Cell::new(None),
                    motion: self.shared.motion.clone(),
                    units: self.shared.units.clone(),
                    note: self.shared.note.clone(),
                    born: Instant::now(),
                    pictures: (0..PICTURES).map(|_| Picture::new()).collect(),
                    radar: self.shared.radar.clone(),
                    radar_loop: self.shared.radar_loop.clone(),
                    radar_loop_loading: self.shared.radar_loop_loading.clone(),
                    radar_stale: self.shared.radar_stale.clone(),
                    favorites: self.shared.favorites.clone(),
                    flash: self.shared.flash.clone(),
                    landed: self.shared.landed.clone(),
                    radar_drawn: RefCell::new(Vec::new()),
                    ahead_scroll: self.shared.ahead_scroll.clone(),
                    area: Cell::new(Rect::default()),
                }) as Box<dyn Widget>,
                Node::PlaceBox => Box::new(Input::new("Zip or city, then Enter")),
                Node::Toggle(label, feature, on) => Box::new(Toggle {
                    label,
                    feature,
                    on: *on,
                    own_id: Cell::new(None),
                }),
                Node::Group(name, nodes) => Box::new(Group {
                    name,
                    nodes: nodes.clone(),
                    shared: self.shared.clone(),
                }),
            })
            .collect()
    }

    fn render(&self, _ctx: &AppContext, _area: Rect, _buf: &mut Buffer) {}
}

/// One switch in the menu. It wraps a checkbox so that a change comes
/// out saying which feature it was for.
struct Toggle {
    label: &'static str,
    feature: &'static str,
    /// Whether it starts switched on.
    on: bool,
    own_id: Cell<Option<WidgetId>>,
}

impl Widget for Toggle {
    fn widget_type_name(&self) -> &'static str {
        "Toggle"
    }

    fn on_mount(&self, id: WidgetId) {
        self.own_id.set(Some(id));
    }

    fn on_unmount(&self, _id: WidgetId) {
        self.own_id.set(None);
    }

    fn compose(&self) -> Vec<Box<dyn Widget>> {
        vec![Box::new(Checkbox::new(self.label, self.on))]
    }

    fn on_event(&self, event: &dyn std::any::Any, ctx: &AppContext) -> EventPropagation {
        if let (Some(change), Some(id)) = (event.downcast_ref::<Checked>(), self.own_id.get()) {
            ctx.post_message(
                id,
                FeatureToggled {
                    feature: self.feature,
                    on: change.checked,
                },
            );
            return EventPropagation::Stop;
        }
        EventPropagation::Continue
    }

    fn render(&self, _ctx: &AppContext, _area: Rect, _buf: &mut Buffer) {}
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The sky with the current conditions. Also shows the loading and
    /// failure notes, being the one panel that is always there.
    Hero,
    Today,
    /// One day's card, by its place in the forecast.
    DayCard(usize),
    DayLines,
    /// Dashboard tiles.
    Hours,
    Wind,
    Humidity,
    Sun,
    /// The days after today, slot by slot.
    Ahead,
    /// The radar as a dashboard tile, and with the screen to itself.
    Radar,
    RadarFull,
}

/// One block of the forecast.
struct Panel {
    part: Part,
    status: Arc<Reactive<Status>>,
    own_id: Cell<Option<WidgetId>>,
    motion: Arc<AtomicBool>,
    /// Which units the figures are in: a place in `Units::ALL`.
    units: Arc<AtomicU8>,
    note: Arc<Reactive<String>>,
    /// Zero on the animation clock.
    born: Instant,
    /// The true-pixel pictures this panel can show.
    pictures: Vec<Picture>,
    radar: Arc<Reactive<RadarStatus>>,
    radar_loop: Arc<AtomicBool>,
    radar_loop_loading: Arc<AtomicBool>,
    radar_stale: Arc<AtomicBool>,
    favorites: Arc<Reactive<Favorites>>,
    flash: Flash,
    landed: Landed,
    /// Radar pictures already drawn, and what each was drawn from, so a
    /// sweep is worked out once and not on every frame it is shown.
    radar_drawn: RefCell<Vec<(u64, Canvas)>>,
    /// How many rows the days ahead are scrolled down, shared with the
    /// day list so that a click there can move it.
    ahead_scroll: Arc<AtomicUsize>,
    /// Where the panel was last drawn, to tell which line a click hit.
    area: Cell<Rect>,
}

/// The wheel and the arrows scroll the days ahead.
static AHEAD_KEYS: &[KeyBinding] = &[
    KeyBinding {
        key: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        action: "scroll_up",
        description: "Scroll up",
        show: false,
    },
    KeyBinding {
        key: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        action: "scroll_down",
        description: "Scroll down",
        show: false,
    },
];

/// Pictures a panel may need: the sky, an icon for each day card, or
/// an icon for each of the hours ahead.
const PICTURES: usize = 12;

/// One true-pixel picture and a mark of what was last put in it, so an
/// unchanged canvas is not handed over twice.
struct Picture {
    image: Image,
    sent: Cell<u64>,
}

impl Picture {
    fn new() -> Self {
        Self {
            image: Image::from_rgba(1, 1, vec![0, 0, 0, 255]),
            sent: Cell::new(0),
        }
    }
}

/// The size of a character cell in real dots when the terminal draws
/// true pixels, None when it only has half blocks.
fn pixel_scale(ctx: &AppContext) -> Option<(usize, usize)> {
    if ctx.image_protocol() == ImageProtocol::Halfblocks {
        return None;
    }
    let (w, h) = ctx.cell_pixel_size()?;
    Some((w.max(1) as usize, h.max(2) as usize))
}

impl Panel {
    /// Seconds on the animation clock, or None with motion switched off.
    /// Tests skip animations, so they always see the first frame.
    fn clock(&self, ctx: &AppContext) -> Option<f32> {
        if !self.motion.load(Ordering::Relaxed) {
            None
        } else if ctx.skip_animations {
            Some(0.0)
        } else {
            let t = self.born.elapsed().as_secs_f32();
            // a true-pixel frame is a whole picture to draw and send, so
            // those step fifteen times a second
            Some(if pixel_scale(ctx).is_some() {
                (t * 15.0).floor() / 15.0
            } else {
                t
            })
        }
    }
}

impl Widget for Panel {
    fn widget_type_name(&self) -> &'static str {
        match self.part {
            Part::Hero => "Hero",
            Part::Today => "Today",
            Part::DayCard(_) => "DayCard",
            Part::DayLines => "DayLines",
            Part::Hours => "Hours",
            Part::Wind => "Wind",
            Part::Humidity => "Humidity",
            Part::Sun => "Sun",
            Part::Ahead => "Ahead",
            Part::Radar => "Radar",
            Part::RadarFull => "RadarFull",
        }
    }

    fn on_mount(&self, id: WidgetId) {
        self.own_id.set(Some(id));
        for picture in &self.pictures {
            // the image looks for overlays by the id of the widget it is in
            picture.image.on_mount(id);
        }
    }

    fn on_unmount(&self, _id: WidgetId) {
        self.own_id.set(None);
    }

    fn key_bindings(&self) -> &[KeyBinding] {
        if self.part == Part::Ahead {
            AHEAD_KEYS
        } else {
            &[]
        }
    }

    fn on_action(&self, action: &str, _ctx: &AppContext) {
        // the panel keeps the offset within the days when it draws
        let scroll = self.ahead_scroll.load(Ordering::Relaxed);
        match action {
            "scroll_up" => self
                .ahead_scroll
                .store(scroll.saturating_sub(1), Ordering::Relaxed),
            "scroll_down" => self
                .ahead_scroll
                .store(scroll.saturating_add(1), Ordering::Relaxed),
            _ => {}
        }
    }

    fn on_event(&self, event: &dyn std::any::Any, _ctx: &AppContext) -> EventPropagation {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
        let Some(click) = event.downcast_ref::<MouseEvent>() else {
            return EventPropagation::Continue;
        };
        if self.part != Part::DayLines || click.kind != MouseEventKind::Down(MouseButton::Left) {
            return EventPropagation::Continue;
        }
        let Status::Ready(report) = self.status.get_untracked() else {
            return EventPropagation::Continue;
        };
        let line = click
            .row
            .checked_sub(self.area.get().y)
            .and_then(|row| row.checked_sub(DAY_LINES_TOP));
        match line {
            Some(day) if usize::from(day) < report.days.len() => {
                self.ahead_scroll
                    .store(ahead_start(&report, usize::from(day)), Ordering::Relaxed);
                EventPropagation::Stop
            }
            _ => EventPropagation::Continue,
        }
    }

    fn render(&self, ctx: &AppContext, area: Rect, buf: &mut Buffer) {
        self.area.set(area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let base = self
            .own_id
            .get()
            .map(|id| ctx.text_style(id))
            .unwrap_or_default();
        let mut pen = Pen {
            buf,
            area,
            base,
            ctx,
            pictures: &self.pictures,
            scale: pixel_scale(ctx),
            units: units_at(&self.units),
        };
        if matches!(self.part, Part::Radar | Part::RadarFull) {
            let full = self.part == Part::RadarFull;
            // the loop keeps its own time: a sweep changes twice a second
            // at most, and tests that skip animations still see it play
            let playing =
                self.radar_loop.load(Ordering::Relaxed) && self.motion.load(Ordering::Relaxed);
            let t = playing.then(|| self.born.elapsed().as_secs_f32());
            paint_radar(
                &mut pen,
                &self.radar.get_untracked(),
                full,
                t,
                // while the older sweeps come: how long this panel has
                // been up, to turn the spinner
                self.radar_loop_loading
                    .load(Ordering::Relaxed)
                    .then(|| self.born.elapsed().as_secs_f32()),
                self.radar_stale.load(Ordering::Relaxed),
                &self.radar_drawn,
            );
            return;
        }
        let report = match self.status.get_untracked() {
            // the time of day was set when the forecast landed, and the
            // day has gone on since
            Status::Ready(report) => report.later_by(minutes_since(&self.landed)),
            Status::Loading(place) if self.part == Part::Hero => {
                let what = if place.is_empty() {
                    "your location"
                } else {
                    place.as_str()
                };
                pen.put(1, 1, &format!("Loading {what}..."), base);
                return;
            }
            Status::Failed(why) if self.part == Part::Hero => {
                let mut y = 1;
                for line in why.lines() {
                    pen.put(1, y, line, base.fg(Color::Red));
                    y += 1;
                }
                pen.put(1, y + 1, "Type a zip or city above and press Enter.", base);
                return;
            }
            _ => return,
        };
        match self.part {
            Part::Hero => {
                let saved = self.favorites.get_untracked().contains(&report.place);
                let said = self.flash.lock().ok().and_then(|flash| {
                    flash
                        .as_ref()
                        .filter(|(_, when)| when.elapsed() < FLASH_FOR)
                        .map(|(said, _)| said.clone())
                });
                paint_hero(&mut pen, &report, saved, said.as_deref(), self.clock(ctx))
            }
            Part::Today => {
                if let Some(today) = report.days.first() {
                    paint_today(&mut pen, today);
                }
                paint_source(&mut pen, &report, &self.note.get_untracked(), 1);
            }
            Part::DayCard(index) => paint_day_card(&mut pen, &report, index),
            Part::DayLines => paint_day_lines(&mut pen, &report),
            Part::Hours => {
                paint_hours(&mut pen, &report);
                paint_source(&mut pen, &report, &self.note.get_untracked(), 0);
            }
            Part::Wind => paint_wind(&mut pen, &report),
            Part::Humidity => paint_humidity(&mut pen, &report),
            Part::Sun => paint_sun(&mut pen, &report),
            Part::Ahead => {
                let asked = self.ahead_scroll.load(Ordering::Relaxed);
                let shown = paint_ahead(&mut pen, &report, asked);
                // past the end is the end: the wheel cannot run on below it
                self.ahead_scroll.store(shown, Ordering::Relaxed);
            }
            Part::Radar | Part::RadarFull => {}
        }
    }
}

/// Clipped text drawing inside one area.
struct Pen<'a> {
    buf: &'a mut Buffer,
    area: Rect,
    base: Style,
    ctx: &'a AppContext,
    pictures: &'a [Picture],
    /// A character cell's size in real dots for true pixels; None for
    /// half blocks.
    scale: Option<(usize, usize)>,
    /// The units every figure is drawn in.
    units: weather::Units,
}

impl Pen<'_> {
    fn put(&mut self, x: u16, y: u16, text: &str, style: Style) {
        if y >= self.area.height || x >= self.area.width {
            return;
        }
        let room = (self.area.width - x) as usize;
        let clipped: String = text.chars().take(room).collect();
        self.buf
            .set_string(self.area.x + x, self.area.y + y, clipped, style);
    }
}

impl Pen<'_> {
    /// The cell size to draw for: the terminal's, or one dot by two for
    /// half blocks.
    fn cell(&self) -> (usize, usize) {
        self.scale.unwrap_or((1, 2))
    }

    /// A canvas `w` by `h` logical pixels, as fine as the terminal can
    /// show it.
    fn canvas(&self, w: usize, h: usize, fill: Rgb) -> Canvas {
        Canvas::for_cells(w, h, self.cell(), fill)
    }

    /// Draw a canvas with its top-left cell at (`x`, `y`): through
    /// picture `slot` as true pixels where the terminal has them, as
    /// half blocks where it has not.
    fn picture(&mut self, slot: usize, canvas: &Canvas, x: u16, y: u16) {
        self.picture_marked(slot, canvas, x, y, None);
    }

    /// As [`Pen::picture`], with a `mark` that changes when the canvas
    /// does, for a big picture the caller already keeps track of. It
    /// saves reading the whole canvas each frame to see if it changed.
    fn picture_marked(&mut self, slot: usize, canvas: &Canvas, x: u16, y: u16, mark: Option<u64>) {
        if x >= self.area.width || y >= self.area.height {
            return;
        }
        let (Some(_), Some(picture)) = (self.scale, self.pictures.get(slot)) else {
            canvas.paint(self.buf, self.area, x, y);
            return;
        };
        let cols = (canvas.width() as u16).min(self.area.width - x);
        let rows = (canvas.height().div_ceil(2) as u16).min(self.area.height - y);
        let mark = mark.unwrap_or_else(|| canvas.fingerprint());
        if picture.sent.replace(mark) != mark {
            let (w, h, bytes) = canvas.to_rgba();
            picture.image.set_rgba(w, h, bytes);
        }
        let rect = Rect::new(self.area.x + x, self.area.y + y, cols, rows);
        picture.image.render(self.ctx, rect, self.buf);
    }

    /// The colour already behind the bottom-left cell, which the screen
    /// painted before this widget. The widget's own style carries none.
    fn backdrop(&self) -> Color {
        if self.area.width == 0 || self.area.height == 0 {
            return Color::Reset;
        }
        let behind = self.buf[(self.area.x, self.area.bottom() - 1)].bg;
        self.base.bg.unwrap_or(behind)
    }
}

fn rgb(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// "2026-11-30" to "Mon 11/30".
fn day_label(date: &str) -> String {
    let short = date.get(5..).unwrap_or(date).replace('-', "/");
    match weather::weekday(date) {
        Some(name) => format!("{name} {short}"),
        None => short,
    }
}

/// The sky, the icon, the big temperature and the current readings.
/// `clock` is the animation time in seconds, None for a still picture.
fn paint_hero(pen: &mut Pen, report: &Report, saved: bool, said: Option<&str>, clock: Option<f32>) {
    // drawn for at least six rows; a shorter box clips it
    let hero_rows = pen.area.height.max(6);
    let big_temp = pen.area.width >= gfx::BIG_TEMP_COLS;
    let now = &report.now;
    let kind = weather::kind_for(now.code);
    let today = report.days.first();
    let sun_times = today.and_then(|d| {
        Some((
            weather::clock_minutes(&d.sunrise)?,
            weather::clock_minutes(&d.sunset)?,
        ))
    });
    let phase = match (report.local_minute, sun_times) {
        (Some(minute), Some((up, down))) => gfx::phase(minute, up, down),
        _ => Phase::Day,
    };
    let night = phase == Phase::Night;

    let height = hero_rows as usize * 2;
    let (top, bottom) = gfx::sky(kind, phase);
    let width = pen.area.width as usize;
    let mut sky = Canvas::gradient_for_cells(width, height, pen.cell(), top, bottom);
    // The sky has depth: stars barely move, far cloud drifts slowly and
    // nearer cloud faster, all the way the wind blows. With motion off
    // they hold where they start.
    let t = clock.unwrap_or(0.0);
    let drift = gfx::drift(now.wind_mph, &now.wind_dir);
    if night && matches!(kind, Kind::Sun | Kind::PartCloud) {
        gfx::draw_stars(
            &mut sky,
            gfx::layer_shift(gfx::Depth::Far, drift, t) * 0.2,
            t,
        );
    }
    gfx::draw_backdrop(&mut sky, kind, night, drift, t);
    // Text colours come from the sky with its cloud but before anything
    // falls through it, so rain does not make them flicker.
    let mut clear = Canvas::gradient(width, height, top, bottom);
    gfx::draw_backdrop(&mut clear, kind, night, drift, t);
    // lightning lights the whole sky for an instant, text backing too
    let lit = if kind == Kind::Thunder && clock.is_some() {
        gfx::flash(t)
    } else {
        0.0
    };
    if lit > 0.0 {
        sky.wash((255, 255, 255), 0.22 * lit);
        clear.wash((255, 255, 255), 0.22 * lit);
    }
    let fall = gfx::fall_for(kind, now.code, now.wind_mph, &now.wind_dir);
    if let (Some(fall), Some(t)) = (fall, clock) {
        gfx::draw_fall(&mut sky, &fall, t);
    }
    let size = height as f32 - 2.0;
    gfx::draw_icon_live(&mut sky, kind, night, 2.0, 1.0, size, t);
    let mut text_x = (size * 1.4).ceil() as usize + 4;

    if big_temp {
        let label = format!("{}°", pen.units.temp(now.temp_f));
        let y = (height - 10) / 2;
        let ink = gfx::ink_for(clear.cell_colour(text_x, y / 2 + 2));
        // a soft shadow lifts the digits off the sky
        gfx::draw_number_shadow(&mut sky, &label, text_x, y, 2, 0.5, 0.4);
        gfx::draw_number(&mut sky, &label, text_x, y, 2, ink);
        text_x += gfx::number_width(&label, 2) + 3;
    }
    // The readings are written over the sky. With true pixels textual-rs
    // keeps the picture whole around them.
    pen.picture(0, &sky, 0, 0);

    let u = pen.units;
    let feels = if big_temp {
        format!("feels {}°{}", u.temp(now.feels_f), u.letter())
    } else {
        format!(
            "{}°{}  feels {}°{}",
            u.temp(now.temp_f),
            u.letter(),
            u.temp(now.feels_f),
            u.letter()
        )
    };
    let wind = format!(
        "Wind {} {} {}   Humidity {}%",
        now.wind_dir,
        u.speed(now.wind_mph),
        u.speed_unit(),
        now.humidity
    );
    let sun = today
        .map(|d| format!("Sun up {}, down {}", d.sunrise, d.sunset))
        .unwrap_or_default();
    let first = (hero_rows - 6) / 2;
    // a saved place wears a star
    let name = match saved {
        true => format!("{} ★", report.place),
        false => report.place.clone(),
    };
    let mut lines = vec![
        (text_x, first, name.as_str(), true),
        (text_x, first + 2, now.desc.as_str(), true),
        (text_x, first + 3, feels.as_str(), false),
        (text_x, first + 4, wind.as_str(), false),
        (text_x, first + 5, sun.as_str(), false),
    ];
    // what a key just did, in the top left where the eye goes first
    let said = said.map(|said| format!(" {said} "));
    if let Some(said) = &said {
        lines.push((0, 0, said.as_str(), true));
    }
    for (x, row, text, bold) in lines {
        // one ink for the line, and under each letter the sky that is
        // behind it, so a cloud passing through does not leave a box
        let ink = rgb(gfx::ink_for(clear.cell_colour(x, row as usize)));
        let mut letter = [0u8; 4];
        for (i, ch) in text.chars().enumerate() {
            let bg = clear.cell_colour(x + i, row as usize);
            let mut style = Style::default().fg(ink).bg(rgb(bg));
            if bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            pen.put((x + i) as u16, row, ch.encode_utf8(&mut letter), style);
        }
    }
}

const CURVE_ROWS: u16 = 4;
const BAR_ROWS: u16 = 2;

/// Rows the full Today panel needs: a gap, the title, the curve, the
/// temperatures, the rain bars, then the chances and the hours.
const TODAY_FULL_ROWS: u16 = 2 + CURVE_ROWS + 1 + BAR_ROWS + 2;

/// Today in three-hour slots, with the curve and bars if they fit.
fn paint_today(pen: &mut Pen, today: &Day) {
    let top = 1;
    let full = pen.area.height >= TODAY_FULL_ROWS;
    let base = pen.base;
    let dim = base.add_modifier(Modifier::DIM);
    let slot = gfx::slot_w(pen.area.width);
    let left = 2u16;
    let centred = |text: String| format!("{:^width$}", text, width = slot as usize);

    pen.put(1, top, "Today", base.add_modifier(Modifier::BOLD));
    let mut y = top + 1;

    if full {
        paint_curve(pen, today, left, y, slot);
        y += CURVE_ROWS;
    }

    for (i, h) in today.hours.iter().enumerate() {
        let x = left + i as u16 * slot;
        let style = base
            .fg(rgb(gfx::temp_colour(h.temp_f)))
            .add_modifier(Modifier::BOLD);
        pen.put(
            x,
            y,
            &centred(format!("{}°", pen.units.temp(h.temp_f))),
            style,
        );
    }
    y += 1;

    if full {
        for (i, h) in today.hours.iter().enumerate() {
            let x = left + i as u16 * slot + 1;
            let eighths = gfx::rain_eighths(h.rain_pct, BAR_ROWS);
            let blue = gfx_mix_rain(h.rain_pct);
            for row in 0..BAR_ROWS {
                // row 0 is the top cell of the bar
                let below = (BAR_ROWS - 1 - row) * 8;
                let level = eighths.saturating_sub(below).min(8);
                let (symbol, style) = match level {
                    0 if row == BAR_ROWS - 1 => (VERTICAL_BLOCKS[0], dim),
                    0 => continue,
                    n => (VERTICAL_BLOCKS[n as usize - 1], base.fg(rgb(blue))),
                };
                pen.put(x, y + row, &symbol.repeat(slot as usize - 2), style);
            }
        }
        y += BAR_ROWS;
    }

    for (i, h) in today.hours.iter().enumerate() {
        let x = left + i as u16 * slot;
        pen.put(
            x,
            y,
            &centred(format!("{}%", h.rain_pct)),
            base.fg(rgb(RAIN)),
        );
        pen.put(x, y + 1, &centred(weather::hour_label(h.hour)), dim);
    }
}

const RAIN: Rgb = (120, 190, 255);

/// Light blue for a slim chance of rain, deeper as it climbs.
fn gfx_mix_rain(pct: u32) -> Rgb {
    let t = pct.min(100) as f64 / 100.0;
    match blend_color(rgb(RAIN), Color::Rgb(40, 110, 235), t) {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => RAIN,
    }
}

/// The temperature line in braille dots, coloured by how warm it is.
fn paint_curve(pen: &mut Pen, today: &Day, left: u16, top: u16, slot: u16) {
    let temps: Vec<i32> = today.hours.iter().map(|h| h.temp_f).collect();
    let cols = temps.len() * slot as usize;
    let dots_high = CURVE_ROWS as usize * 4;
    let ys = gfx::curve(&temps, cols * 2, dots_high);
    if ys.is_empty() {
        return;
    }
    let lo = *temps.iter().min().unwrap() as f32;
    let hi = *temps.iter().max().unwrap() as f32;
    let bg = pen.backdrop();

    for col in 0..cols {
        let mut cells = [0u8; CURVE_ROWS as usize];
        let mut mean = 0.0;
        for dx in 0..2 {
            let x = col * 2 + dx;
            let y = ys[x];
            mean += y as f32 / 2.0;
            // join to the previous column so steep parts have no gaps
            let prev = if x > 0 { ys[x - 1] } else { y };
            let (from, to) = if prev < y {
                (prev + 1, y)
            } else if prev > y {
                (y, prev - 1)
            } else {
                (y, y)
            };
            for dot in from..=to {
                cells[dot / 4] |= 1 << braille_dot_index(dx as u8, (dot % 4) as u8);
            }
        }
        let warmth = hi - mean / (dots_high - 1) as f32 * (hi - lo);
        let fg = rgb(gfx::temp_colour(warmth.round() as i32));
        for (row, dots) in cells.into_iter().enumerate() {
            let (x, y) = (left as usize + col, top as usize + row);
            if dots == 0 || x >= pen.area.width as usize || y >= pen.area.height as usize {
                continue;
            }
            braille_cell(
                pen.buf,
                pen.area.x + x as u16,
                pen.area.y + y as u16,
                dots,
                fg,
                bg,
            );
        }
    }
}

const CARD_INSIDE: Rgb = (28, 32, 44);
const CARD_BORDER: Rgb = (92, 102, 134);
const CARD_INK: Rgb = (230, 233, 240);

/// Text on a card.
fn on_card() -> Style {
    Style::default().fg(rgb(CARD_INK)).bg(rgb(CARD_INSIDE))
}

/// An empty bordered card with its top-left cell at (`x`, `y`). Nothing
/// is drawn if it would not fit in the panel.
fn card_box(pen: &mut Pen, x: u16, y: u16, w: u16, h: u16) -> bool {
    if w < 4 || h < 3 || x + w > pen.area.width || y + h > pen.area.height {
        return false;
    }
    let outside = pen.backdrop();
    let blank = " ".repeat(w as usize - 2);
    for row in 1..h - 1 {
        pen.put(x + 1, y + row, &blank, on_card());
    }
    mcgugan_box(
        pen.buf,
        pen.area.x + x,
        pen.area.y + y,
        w,
        h,
        rgb(CARD_BORDER),
        rgb(CARD_INSIDE),
        outside,
    );
    true
}

/// A tile filling the panel but for a one-cell margin, with its title.
/// Returns where the inside starts and how big it is, or None if the
/// panel is too small for a tile.
fn tile(pen: &mut Pen, title: &str) -> Option<(u16, u16, u16, u16)> {
    let (w, h) = (
        pen.area.width.saturating_sub(2),
        pen.area.height.saturating_sub(1),
    );
    if w < 18 || h < 6 || !card_box(pen, 1, 1, w, h) {
        return None;
    }
    pen.put(3, 2, title, on_card().add_modifier(Modifier::DIM));
    Some((3, 3, w - 4, h - 3))
}

/// The colour behind a radar picture.
const RADAR_BACK: Rgb = (10, 13, 20);

/// How far the radar view reaches from the place to its nearer edge.
const RADAR_TILE_KM: f32 = 100.0;
const RADAR_FULL_KM: f32 = 160.0;

/// The radar: map outlines, range rings every 50 km, the sweep, and a
/// mark where the place is. `full` is the whole-screen view. `drawn`
/// keeps the finished picture between frames.
fn paint_radar(
    pen: &mut Pen,
    status: &RadarStatus,
    full: bool,
    loop_t: Option<f32>,
    loading_t: Option<f32>,
    stale: bool,
    drawn: &RefCell<Vec<(u64, Canvas)>>,
) {
    let base = pen.base;
    pen.put(1, 0, "Radar", base.add_modifier(Modifier::BOLD));
    let shot = match status {
        RadarStatus::Ready(shot) => shot,
        RadarStatus::Loading => {
            pen.put(1, 2, "Loading the radar...", base);
            return;
        }
        RadarStatus::Off(why) => {
            pen.put(1, 2, why, base.add_modifier(Modifier::DIM));
            return;
        }
        RadarStatus::Failed(why) => {
            pen.put(1, 2, "No radar for this place.", base);
            let room = pen.area.width.saturating_sub(2) as usize;
            let mut y = 3;
            for line in why.lines() {
                let (first, second) = gfx::wrap2(line, room);
                for part in [first, second] {
                    if !part.is_empty() {
                        pen.put(1, y, &part, base.add_modifier(Modifier::DIM));
                        y += 1;
                    }
                }
            }
            return;
        }
    };
    let (w, h) = (pen.area.width, pen.area.height.saturating_sub(1));
    if w < 8 || h < 4 {
        return;
    }
    // the newest sweep, or the one a playing loop has got to
    let frame = match loop_t {
        Some(t) => loop_frame(shot.frames.len(), t),
        None => shot.frames.len().saturating_sub(1),
    };
    let Some(polar) = shot.frames.get(frame) else {
        return;
    };
    let radius = if full { RADAR_FULL_KM } else { RADAR_TILE_KM };
    let scale = pen.cell();

    // the picture depends on the sweep and on the size it is drawn at
    let key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        // a sweep is known by its radar and its time, so one kept from
        // an earlier fetch is not drawn again; without a time, by the
        // fetch it came in
        (
            &polar.station,
            polar.taken,
            shot.place.0.to_bits(),
            shot.place.1.to_bits(),
        )
            .hash(&mut hasher);
        if polar.taken.is_none() {
            (Arc::as_ptr(shot) as usize, frame).hash(&mut hasher);
        }
        (w, h, scale, full).hash(&mut hasher);
        hasher.finish()
    };
    let mut drawn = drawn.borrow_mut();
    if !drawn.iter().any(|(k, _)| *k == key) {
        let mut c = Canvas::for_cells(w as usize, h as usize * 2, scale, RADAR_BACK);
        let centre = radar::offset_km((polar.lat, polar.lon), shot.place);
        gfx::draw_outlines(&mut c, crate::map::outlines(), shot.place, radius);
        gfx::draw_rings(&mut c, radius, 50.0);
        gfx::draw_radar(&mut c, polar, centre, radius);
        gfx::draw_marker(&mut c);
        drawn.push((key, c));
        // room for a loop and a spare; the oldest picture goes first
        let over = drawn.len().saturating_sub(LOOP_FRAMES + 2);
        drawn.drain(..over);
    }
    if let Some((_, canvas)) = drawn.iter().find(|(k, _)| *k == key) {
        pen.picture_marked(0, canvas, 0, 1, Some(key));
    }

    // which radar and when, over the top-left corner of the picture
    let on_map = Style::default()
        .fg(rgb((214, 222, 240)))
        .bg(rgb(RADAR_BACK));
    let caption = match polar.taken {
        Some(taken) => {
            let minute = weather::utc_minute_of(taken);
            format!(
                " {} {:02}:{:02} UTC ",
                polar.station,
                minute / 60,
                minute % 60
            )
        }
        None => format!(" {} ", polar.station),
    };
    // a loop's older sweeps take a while: say they are on their way
    let caption = match loading_t {
        Some(t) => {
            const SPIN: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
            let turn = SPIN[(t * 10.0) as usize % SPIN.len()];
            format!("{caption} {turn} loading the loop ")
        }
        // the last refresh failed: this is the picture from before
        None if stale => format!("{}, not refreshed ", caption.trim_end()),
        None => caption,
    };
    pen.put(0, 1, &caption, on_map);

    // the row under the map in the map's colour, all the way across.
    // Konsole's Sixel spills the picture's last 6-pixel band into it, and
    // textual-rs paints over the spill by sending the row again after each
    // frame, which it can only do for a cell with a colour of its own
    let y = pen.area.height - 1;
    pen.put(0, y, &" ".repeat(w as usize), on_map);

    // the colour scale along the bottom, light to heavy
    if h >= 6 && w >= 30 {
        pen.put(0, y, " light ", on_map);
        let mut x = 7;
        for dbz in [12.0, 22.0, 30.0, 40.0, 48.0, 56.0, 68.0] {
            if let Some(colour) = gfx::dbz_colour(dbz) {
                pen.put(x, y, "\u{2588}\u{2588}", on_map.fg(rgb(colour)));
                x += 2;
            }
        }
        pen.put(x, y, " heavy ", on_map);
    }
}

/// Which service the forecast came from, and a word about the last
/// refresh if there is one, at the right end of `row`, the panel's
/// title row.
fn paint_source(pen: &mut Pen, report: &Report, note: &str, row: u16) {
    if report.source.is_empty() {
        return;
    }
    let via = if note.is_empty() {
        format!("via {}", report.source)
    } else {
        format!("via {}, {note}", report.source)
    };
    let x = pen
        .area
        .width
        .saturating_sub(via.chars().count() as u16 + 1);
    if x > 12 {
        let dim = pen.base.add_modifier(Modifier::DIM);
        pen.put(x, row, &via, dim);
    }
}

const HOUR_CARD_W: u16 = 12;

/// The next three-hour slots as a row of small cards.
fn paint_hours(pen: &mut Pen, report: &Report) {
    let base = pen.base;
    pen.put(1, 0, "Next hours", base.add_modifier(Modifier::BOLD));
    let fits = (pen.area.width.saturating_sub(1) / (HOUR_CARD_W + 1)) as usize;
    let on = on_card();
    let centred = |text: String| format!("{:^width$}", text, width = HOUR_CARD_W as usize - 2);
    for (i, (day, hour)) in report.upcoming(fits.min(PICTURES)).into_iter().enumerate() {
        let x = 1 + i as u16 * (HOUR_CARD_W + 1);
        if !card_box(pen, x, 1, HOUR_CARD_W, 9) {
            return;
        }
        let label = if i == 0 && day == 0 {
            "Now".to_string()
        } else {
            weather::hour_label(hour.hour)
        };
        pen.put(x + 1, 2, &centred(label), on.add_modifier(Modifier::BOLD));
        // the card for now goes by the time it is; the rest by their hour
        let minute = match (i == 0 && day == 0, report.local_minute) {
            (true, Some(now)) => now,
            _ => hour.hour * 60,
        };
        let dark = report
            .days
            .get(day)
            .is_some_and(|d| weather::is_night(minute, &d.sunrise, &d.sunset));
        let mut icon = pen.canvas(10, 8, CARD_INSIDE);
        gfx::draw_icon(&mut icon, weather::kind_for(hour.code), dark, 0.0, 0.5, 7.0);
        pen.picture(i, &icon, x + 1, 3);
        pen.put(
            x + 1,
            7,
            &centred(format!("{}°", pen.units.temp(hour.temp_f))),
            on.fg(rgb(gfx::temp_colour(hour.temp_f)))
                .add_modifier(Modifier::BOLD),
        );
        pen.put(
            x + 1,
            8,
            &centred(format!("{}%", hour.rain_pct)),
            on.fg(rgb(RAIN)),
        );
    }
}

/// Wind speed, a word for it, where it comes from and an arrow showing
/// where it is going.
fn paint_wind(pen: &mut Pen, report: &Report) {
    let now = &report.now;
    let Some((x, y, w, _)) = tile(pen, "Wind") else {
        return;
    };
    let on = on_card();
    pen.put(
        x,
        y,
        &format!(
            "{} {}",
            pen.units.speed(now.wind_mph),
            pen.units.speed_unit()
        ),
        on.add_modifier(Modifier::BOLD),
    );
    pen.put(x, y + 1, weather::wind_word(now.wind_mph), on);
    if !now.wind_dir.is_empty() {
        pen.put(x, y + 3, &format!("From {}", now.wind_dir), on);
    }
    // a big arrow where there is room, a small one in a narrow tile
    let size: u16 = if w >= 22 { 12 } else { 8 };
    if let Some(mb) = now.more.pressure_mb {
        let line = format!("Pressure {}", pen.units.pressure(mb));
        // the big arrow reaches down to this row
        let room = if size == 12 {
            w.saturating_sub(size + 1)
        } else {
            w
        };
        if line.len() <= room as usize {
            pen.put(x, y + 4, &line, on);
        }
    }
    let from = weather::bearing(&now.wind_dir);
    if let (Some(from), true, true) = (from, now.wind_mph > 0, w >= 18) {
        let mut arrow = pen.canvas(size as usize, size as usize, CARD_INSIDE);
        let mid = size as f32 / 2.0;
        gfx::draw_arrow(
            &mut arrow,
            mid,
            mid,
            mid - 1.4,
            from + 180.0,
            (255, 176, 64),
        );
        pen.picture(0, &arrow, x + w - size, y - 1);
    }
}

/// Humidity with a word, the dewpoint, and a gauge.
fn paint_humidity(pen: &mut Pen, report: &Report) {
    let now = &report.now;
    let Some((x, y, w, h)) = tile(pen, "Humidity") else {
        return;
    };
    let on = on_card();
    pen.put(
        x,
        y,
        &format!("{}%", now.humidity),
        on.add_modifier(Modifier::BOLD),
    );
    pen.put(x, y + 1, weather::humidity_word(now.humidity), on);
    let dew = weather::dewpoint_f(now.temp_f, now.humidity);
    let dew = format!("Dewpoint {}°{}", pen.units.temp(dew), pen.units.letter());
    pen.put(x, y + 3, &dew, on);
    if let Some(miles) = now.more.visibility_mi {
        let line = format!("Visibility {}", pen.units.distance(miles));
        if line.len() + 4 <= w as usize {
            pen.put(x, y + 4, &line, on);
        }
    }

    // a column that fills from the bottom, an eighth of a cell at a time
    let rows = h.min(5);
    let eighths = (now.humidity.min(100) * rows as u32 * 8 / 100) as u16;
    let (track, fill) = (rgb((46, 54, 74)), rgb((110, 200, 240)));
    for row in 0..rows {
        let below = (rows - 1 - row) * 8;
        let level = eighths.saturating_sub(below).min(8);
        let symbol = if level == 0 {
            " "
        } else {
            VERTICAL_BLOCKS[level as usize - 1]
        };
        let style = Style::default().fg(fill).bg(track);
        pen.put(x + w - 3, y - 1 + row, &symbol.repeat(2), style);
    }
}

/// Sunrise and sunset, and the sun on its arc.
fn paint_sun(pen: &mut Pen, report: &Report) {
    let Some(today) = report.days.first() else {
        return;
    };
    let Some((x, y, w, h)) = tile(pen, "Sun") else {
        return;
    };
    let on = on_card();
    pen.put(x, y, &format!("Sunrise {}", today.sunrise), on);
    pen.put(x, y + 1, &format!("Sunset  {}", today.sunset), on);
    // beside the times, against the tile's right edge, where there is room
    let more = &report.now.more;
    let beside = [
        more.uv
            .map(|uv| format!("UV index {uv} {}", weather::uv_word(uv))),
        more.cloud_pct.map(|pct| format!("Cloud {pct}%")),
    ];
    for (row, line) in beside.into_iter().enumerate() {
        let Some(line) = line else { continue };
        let len = line.chars().count() as u16;
        if len + 18 <= w {
            pen.put(x + w - len, y + row as u16, &line, on);
        }
    }
    let times = (
        report.local_minute,
        weather::clock_minutes(&today.sunrise),
        weather::clock_minutes(&today.sunset),
    );
    let frac = match times {
        (Some(now), Some(up), Some(down)) => gfx::day_fraction(now, up, down),
        _ => None,
    };
    let rows = h.saturating_sub(2).min(3);
    if rows >= 3 {
        let mut arc = pen.canvas(w as usize, rows as usize * 2, CARD_INSIDE);
        gfx::draw_sun_arc(&mut arc, frac);
        pen.picture(0, &arc, x, y + 2);
    }
}

/// The days after today, a line for each three-hour slot.
/// The row of the days ahead that `day` starts on.  Today's hours are
/// the cards, so today, and the first day ahead, start at the top.
fn ahead_start(report: &Report, day: usize) -> usize {
    report
        .days
        .iter()
        .skip(1)
        .take(day.saturating_sub(1))
        .map(|d| d.hours.len().saturating_add(2))
        .sum()
}

/// How many rows the days ahead take: a heading and the hours for each,
/// with a blank row between days.
fn ahead_rows(report: &Report) -> usize {
    ahead_start(report, report.days.len()).saturating_sub(1)
}

/// Paints the days after today, `scroll` rows down, with a scroll bar
/// when they do not fit.  Returns the scroll it painted at, which stops
/// where the last row meets the bottom.
fn paint_ahead(pen: &mut Pen, report: &Report, scroll: usize) -> usize {
    let base = pen.base;
    let dim = base.add_modifier(Modifier::DIM);
    let height = usize::from(pen.area.height);
    let total = ahead_rows(report);
    let scroll = scroll.min(total.saturating_sub(height));
    // the row on screen for row `y` of the days, if it shows
    let at = |y: usize| {
        y.checked_sub(scroll)
            .filter(|&row| row < height)
            .and_then(|row| u16::try_from(row).ok())
    };
    let mut y = 0usize;
    for day in report.days.iter().skip(1) {
        if let Some(row) = at(y) {
            pen.put(
                1,
                row,
                &day_label(&day.date),
                base.add_modifier(Modifier::BOLD),
            );
            pen.put(
                12,
                row,
                &format!(
                    "{}° / {}°",
                    pen.units.temp(day.max_f),
                    pen.units.temp(day.min_f)
                ),
                base.fg(rgb(gfx::temp_colour(day.max_f))),
            );
        }
        y = y.saturating_add(1);
        for hour in &day.hours {
            if let Some(row) = at(y) {
                pen.put(
                    1,
                    row,
                    &format!("{:>4}", weather::hour_label(hour.hour)),
                    dim,
                );
                pen.put(
                    7,
                    row,
                    &format!("{:>3}°", pen.units.temp(hour.temp_f)),
                    base.fg(rgb(gfx::temp_colour(hour.temp_f))),
                );
                pen.put(
                    13,
                    row,
                    &format!("{:>3}%", hour.rain_pct),
                    base.fg(rgb(RAIN)),
                );
                pen.put(19, row, &hour.desc, base);
            }
            y = y.saturating_add(1);
        }
        y = y.saturating_add(1);
    }
    paint_scroll_bar(pen, scroll, total);
    scroll
}

/// A bar down the right edge showing which part of `total` rows is in
/// view, from `scroll` down.  Nothing when they all fit.
fn paint_scroll_bar(pen: &mut Pen, scroll: usize, total: usize) {
    let height = usize::from(pen.area.height);
    if total <= height || height == 0 || pen.area.width == 0 {
        return;
    }
    let x = pen.area.width - 1;
    let thumb = (height * height / total).max(1);
    let top = (scroll * height / total).min(height - thumb);
    let track = pen.base.add_modifier(Modifier::DIM);
    for row in 0..height {
        let on = (top..top + thumb).contains(&row);
        if let Ok(y) = u16::try_from(row) {
            pen.put(
                x,
                y,
                if on { "┃" } else { "│" },
                if on { pen.base } else { track },
            );
        }
    }
}

/// One day as a bordered card. The stylesheet sets three of them side
/// by side on the same columns as the tiles.
fn paint_day_card(pen: &mut Pen, report: &Report, index: usize) {
    let Some(day) = report.days.get(index) else {
        return;
    };
    // the same box a tile gets: a cell of margin each side, a row above
    let (x, top) = (1, 1);
    let w = pen.area.width.saturating_sub(2);
    let rows = pen.area.height.saturating_sub(top).min(7);
    if rows < 6 || w < 16 || !card_box(pen, x, top, w, rows) {
        return;
    }
    let on_card = on_card();

    let mut icon = pen.canvas(11, 8, CARD_INSIDE);
    gfx::draw_icon(
        &mut icon,
        weather::kind_for(day.code()),
        false,
        0.6,
        // one dot of margin under the card's top edge
        1.0,
        7.0,
    );
    pen.picture(0, &icon, x + 1, top + 1);

    let tx = x + 13;
    let room = (w - 14) as usize;
    let fit = |text: String| text.chars().take(room).collect::<String>();
    pen.put(
        tx,
        top + 1,
        &fit(day_label(&day.date)),
        on_card.add_modifier(Modifier::BOLD),
    );
    pen.put(
        tx,
        top + 2,
        &fit(format!(
            "{}° / {}°",
            pen.units.temp(day.max_f),
            pen.units.temp(day.min_f)
        )),
        on_card.fg(rgb(gfx::temp_colour(day.max_f))),
    );
    pen.put(
        tx,
        top + 3,
        &fit(format!("rain {}%", day.rain_pct())),
        on_card.fg(rgb(RAIN)),
    );
    if rows >= 7 {
        let (first, second) = gfx::wrap2(day.desc(), room);
        pen.put(tx, top + 4, &first, on_card);
        pen.put(tx, top + 5, &second, on_card);
    } else {
        pen.put(tx, top + 4, &fit(day.desc().to_string()), on_card);
    }
}

/// One line per day, for screens too small for cards.
/// The row the day list starts on, under its gap.
const DAY_LINES_TOP: u16 = 1;

fn paint_day_lines(pen: &mut Pen, report: &Report) {
    let top = DAY_LINES_TOP;
    let base = pen.base;
    for (i, day) in report.days.iter().enumerate() {
        let y = top + i as u16;
        pen.put(
            1,
            y,
            &day_label(&day.date),
            base.add_modifier(Modifier::BOLD),
        );
        pen.put(
            13,
            y,
            &format!(
                "{}° / {}°",
                pen.units.temp(day.max_f),
                pen.units.temp(day.min_f)
            ),
            base.fg(rgb(gfx::temp_colour(day.max_f))),
        );
        pen.put(
            25,
            y,
            &format!("rain {:>3}%", day.rain_pct()),
            base.fg(rgb(RAIN)),
        );
        pen.put(37, y, day.desc(), base);
    }
}
