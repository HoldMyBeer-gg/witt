//! The weather screen: a place box on top, the forecast painted below it.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use textual_rs::event::keybinding::KeyBinding;
use textual_rs::event::timer::{TimerId, TimerTick};
use textual_rs::image::ImageProtocol;
use textual_rs::reactive::Reactive;
use textual_rs::widget::context::AppContext;
use textual_rs::widget::input::messages::Submitted;
use textual_rs::widget::{EventPropagation, WidgetId};
use textual_rs::{Footer, Header, Image, Input, Widget, WorkerResult};

use textual_rs::canvas::{
    blend_color, braille_cell, braille_dot_index, mcgugan_box, VERTICAL_BLOCKS,
};

use crate::gfx::{self, Canvas, Phase, Rgb};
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
/* The place box wears the same thin frame and inside colour as the
   cards, and its frame brightens while it has the keyboard. */
Input {
    border: inner #5c6686;
    border-title: "Place";
    background: #1c202c;
    height: 3;
    color: $foreground;
}
Input:focus {
    border: inner #8fa0d8;
}
WeatherView {
    flex-grow: 1;
    layout-direction: vertical;
    color: $foreground;
}
Hero { height: 8; }
Today { height: 11; }
Cards { height: 8; }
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
Hours { height: 10; }
TileRow { height: 9; layout-direction: horizontal; }
Wind { flex-grow: 1; }
Humidity { flex-grow: 1; }
Sun { flex-grow: 1; }
Ahead { width: 34; }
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
@media (min-width: 130) {
    Ahead { width: 44; }
}
WeatherScreen.compact Dashboard { display: none; }
WeatherScreen.compact WeatherView { display: flex; }
"#;

/// What the forecast area is showing.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Waiting on a fetch for this place.
    Loading(String),
    Ready(Report),
    Failed(String),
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
        key: KeyCode::Char('q'),
        modifiers: KeyModifiers::CONTROL,
        action: "quit",
        description: "Quit",
        show: true,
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
    /// A word about the last refresh, shown beside the source.
    note: Arc<Reactive<String>>,
    refresh_every: Cell<Duration>,
    /// The timer that asks for a refresh.
    refresh_timer: Cell<Option<TimerId>>,
    /// True while a fetch is on its way.
    busy: Cell<bool>,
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
            note: Arc::new(Reactive::new(String::new())),
            refresh_every: Cell::new(REFRESH_EVERY),
            refresh_timer: Cell::new(None),
            busy: Cell::new(false),
        }
    }

    /// Get forecasts from `fetcher` and not from the network.
    pub fn with_fetcher(self, fetcher: Fetcher) -> Self {
        *self.fetcher.borrow_mut() = fetcher;
        self
    }

    /// Refresh on a different beat than every fifteen minutes.
    pub fn with_refresh_every(self, every: Duration) -> Self {
        self.refresh_every.set(every);
        self
    }

    /// Start with falling rain and snow on or off. Ctrl+T flips it.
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
            let result = tokio::task::spawn_blocking(move || fetch(&asked))
                .await
                .unwrap_or_else(|e| Err(format!("fetch task failed: {e}")));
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
        if self.fetch_on_mount.get() {
            self.load(ctx, false);
        }
    }

    fn on_unmount(&self, _id: WidgetId) {
        self.own_id.set(None);
    }

    fn compose(&self) -> Vec<Box<dyn Widget>> {
        let shared = Shared {
            status: self.status.clone(),
            motion: self.motion.clone(),
            note: self.note.clone(),
        };
        vec![
            Box::new(Header::new("Weather")),
            Box::new(Input::new("Zip or city, then Enter")),
            Box::new(Group {
                name: "WeatherView",
                nodes: vec![
                    Node::Panel(Part::Hero),
                    Node::Panel(Part::Today),
                    Node::Panel(Part::Cards),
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
                                    Node::Panel(Part::Cards),
                                    Node::Panel(Part::DayLines),
                                ],
                            ),
                            Node::Panel(Part::Ahead),
                        ],
                    ),
                ],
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
            "view" => {
                if let Some(id) = self.own_id.get() {
                    ctx.toggle_class(id, "compact");
                }
            }
            "quit" => ctx.quit(),
            _ => {}
        }
    }

    fn on_event(&self, event: &dyn std::any::Any, ctx: &AppContext) -> EventPropagation {
        if let Some(submitted) = event.downcast_ref::<Submitted>() {
            *self.place.borrow_mut() = submitted.value.trim().to_string();
            self.load(ctx, false);
            return EventPropagation::Stop;
        }
        if let Some(tick) = event.downcast_ref::<TimerTick>() {
            // a refresh still on its way is left to finish
            if Some(tick.timer) == self.refresh_timer.get() && !self.busy.get() {
                self.load(ctx, true);
            }
            return EventPropagation::Stop;
        }
        if let Some(done) = event.downcast_ref::<WorkerResult<Fetched>>() {
            let fetched = &done.value;
            if fetched.place == *self.place.borrow() {
                self.busy.set(false);
                let (status, note) =
                    after_fetch(&self.status.get_untracked(), fetched.result.clone());
                self.status.set(status);
                self.note.set(note);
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
    note: Arc<Reactive<String>>,
}

/// One entry in a group: a panel that paints, or a group inside it.
#[derive(Clone)]
enum Node {
    Panel(Part),
    Group(&'static str, Vec<Node>),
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
                    note: self.shared.note.clone(),
                    born: Instant::now(),
                    pictures: (0..PICTURES).map(|_| Picture::new()).collect(),
                }) as Box<dyn Widget>,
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

#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The sky with the current conditions. Also shows the loading and
    /// failure notes, being the one panel that is always there.
    Hero,
    Today,
    Cards,
    DayLines,
    /// Dashboard tiles.
    Hours,
    Wind,
    Humidity,
    Sun,
    /// The days after today, slot by slot.
    Ahead,
}

/// One block of the forecast.
struct Panel {
    part: Part,
    status: Arc<Reactive<Status>>,
    own_id: Cell<Option<WidgetId>>,
    motion: Arc<AtomicBool>,
    note: Arc<Reactive<String>>,
    /// Zero on the animation clock.
    born: Instant,
    /// The true-pixel pictures this panel can show.
    pictures: Vec<Picture>,
}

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

/// Real dots for each logical canvas pixel when the terminal draws true
/// pixels, None when it only has half blocks. A cell is one logical
/// pixel wide and two tall.
fn pixel_scale(ctx: &AppContext) -> Option<(usize, usize)> {
    if ctx.image_protocol() == ImageProtocol::Halfblocks {
        return None;
    }
    let (w, h) = ctx.cell_pixel_size()?;
    Some((w.max(1) as usize, h.div_ceil(2).max(1) as usize))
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
            Part::Cards => "Cards",
            Part::DayLines => "DayLines",
            Part::Hours => "Hours",
            Part::Wind => "Wind",
            Part::Humidity => "Humidity",
            Part::Sun => "Sun",
            Part::Ahead => "Ahead",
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

    fn render(&self, ctx: &AppContext, area: Rect, buf: &mut Buffer) {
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
        };
        let report = match self.status.get_untracked() {
            Status::Ready(report) => report,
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
            Part::Hero => paint_hero(&mut pen, &report, self.clock(ctx)),
            Part::Today => {
                if let Some(today) = report.days.first() {
                    paint_today(&mut pen, today);
                }
                paint_source(&mut pen, &report, &self.note.get_untracked(), 1);
            }
            Part::Cards => paint_cards(&mut pen, &report),
            Part::DayLines => paint_day_lines(&mut pen, &report),
            Part::Hours => {
                paint_hours(&mut pen, &report);
                paint_source(&mut pen, &report, &self.note.get_untracked(), 0);
            }
            Part::Wind => paint_wind(&mut pen, &report),
            Part::Humidity => paint_humidity(&mut pen, &report),
            Part::Sun => paint_sun(&mut pen, &report),
            Part::Ahead => paint_ahead(&mut pen, &report),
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
    /// Dots per logical canvas pixel for true pixels; None for blocks.
    scale: Option<(usize, usize)>,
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
    /// A canvas `w` by `h` logical pixels, as fine as the terminal can
    /// show it.
    fn canvas(&self, w: usize, h: usize, fill: Rgb) -> Canvas {
        Canvas::scaled(w, h, self.scale.unwrap_or((1, 1)), fill)
    }

    /// Draw a canvas with its top-left cell at (`x`, `y`): through
    /// picture `slot` as true pixels where the terminal has them, as
    /// half blocks where it has not.
    fn picture(&mut self, slot: usize, canvas: &Canvas, x: u16, y: u16) {
        if x >= self.area.width || y >= self.area.height {
            return;
        }
        let (Some(_), Some(picture)) = (self.scale, self.pictures.get(slot)) else {
            canvas.paint(self.buf, self.area, x, y);
            return;
        };
        let cols = (canvas.width() as u16).min(self.area.width - x);
        let rows = (canvas.height().div_ceil(2) as u16).min(self.area.height - y);
        let mark = canvas.fingerprint();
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
fn paint_hero(pen: &mut Pen, report: &Report, clock: Option<f32>) {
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
    let scale = pen.scale.unwrap_or((1, 1));
    let mut sky = Canvas::gradient_scaled(width, height, scale, top, bottom);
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
        let label = format!("{}°", now.temp_f);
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

    let feels = if big_temp {
        format!("feels {}°F", now.feels_f)
    } else {
        format!("{}°F  feels {}°F", now.temp_f, now.feels_f)
    };
    let wind = format!(
        "Wind {} {} mph   Humidity {}%",
        now.wind_dir, now.wind_mph, now.humidity
    );
    let sun = today
        .map(|d| format!("Sun up {}, down {}", d.sunrise, d.sunset))
        .unwrap_or_default();
    let first = (hero_rows - 6) / 2;
    let lines = [
        (first, report.place.as_str(), true),
        (first + 2, now.desc.as_str(), true),
        (first + 3, feels.as_str(), false),
        (first + 4, wind.as_str(), false),
        (first + 5, sun.as_str(), false),
    ];
    for (row, text, bold) in lines {
        // one ink for the line, and under each letter the sky that is
        // behind it, so a cloud passing through does not leave a box
        let ink = rgb(gfx::ink_for(clear.cell_colour(text_x, row as usize)));
        let mut letter = [0u8; 4];
        for (i, ch) in text.chars().enumerate() {
            let bg = clear.cell_colour(text_x + i, row as usize);
            let mut style = Style::default().fg(ink).bg(rgb(bg));
            if bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            pen.put((text_x + i) as u16, row, ch.encode_utf8(&mut letter), style);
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
        pen.put(x, y, &centred(format!("{}°", h.temp_f)), style);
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

const CARD_GAP: u16 = 2;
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
            &centred(format!("{}°", hour.temp_f)),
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
        &format!("{} mph", now.wind_mph),
        on.add_modifier(Modifier::BOLD),
    );
    pen.put(x, y + 1, weather::wind_word(now.wind_mph), on);
    if !now.wind_dir.is_empty() {
        pen.put(x, y + 3, &format!("From {}", now.wind_dir), on);
    }
    // a big arrow where there is room, a small one in a narrow tile
    let size: u16 = if w >= 22 { 12 } else { 8 };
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
    pen.put(x, y + 3, &format!("Dewpoint {dew}°F"), on);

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
fn paint_ahead(pen: &mut Pen, report: &Report) {
    let base = pen.base;
    let dim = base.add_modifier(Modifier::DIM);
    let mut y = 0;
    for day in report.days.iter().skip(1) {
        if y + 2 > pen.area.height {
            return;
        }
        pen.put(
            1,
            y,
            &day_label(&day.date),
            base.add_modifier(Modifier::BOLD),
        );
        pen.put(
            12,
            y,
            &format!("{}° / {}°", day.max_f, day.min_f),
            base.fg(rgb(gfx::temp_colour(day.max_f))),
        );
        y += 1;
        for hour in &day.hours {
            pen.put(1, y, &format!("{:>4}", weather::hour_label(hour.hour)), dim);
            pen.put(
                7,
                y,
                &format!("{:>3}°", hour.temp_f),
                base.fg(rgb(gfx::temp_colour(hour.temp_f))),
            );
            pen.put(13, y, &format!("{:>3}%", hour.rain_pct), base.fg(rgb(RAIN)));
            pen.put(19, y, &hour.desc, base);
            y += 1;
        }
        y += 1;
    }
}

/// One bordered card per day, side by side.
fn paint_cards(pen: &mut Pen, report: &Report) {
    let top = 1;
    let w = gfx::card_w(pen.area.width);
    let rows = pen.area.height.saturating_sub(top).min(7);
    if rows < 6 || w < 16 {
        return;
    }
    let on_card = on_card();

    for (i, day) in report.days.iter().take(3).enumerate() {
        let x = 1 + i as u16 * (w + CARD_GAP);
        if x + w > pen.area.width || top + rows > pen.area.height {
            return;
        }
        card_box(pen, x, top, w, rows);

        let mut icon = pen.canvas(11, 8, CARD_INSIDE);
        gfx::draw_icon(
            &mut icon,
            weather::kind_for(day.code()),
            false,
            0.0,
            0.0,
            8.0,
        );
        pen.picture(i, &icon, x + 1, top + 1);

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
            &fit(format!("{}° / {}°", day.max_f, day.min_f)),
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
}

/// One line per day, for screens too small for cards.
fn paint_day_lines(pen: &mut Pen, report: &Report) {
    let top = 1;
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
            &format!("{}° / {}°", day.max_f, day.min_f),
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
