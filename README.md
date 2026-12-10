# witt

Weather in the terminal: a forecast screen built on [textual-rs](https://github.com/HoldMyBeer-gg/textual-rs).

![The dashboard in Kitty: a sunny morning in Bismarck, with the radar tile](docs/dashboard-day.png)

It shows the sky for the current conditions, the hours ahead, wind, humidity,
sunrise and sunset, and the next days. Rain and snow fall across the sky and
lean with the wind.

![The dashboard at night: Seattle in the rain](docs/dashboard-night.png)

## Run it

```
cargo install witt
witt 98101
witt "San Antonio"
witt
```

From a checkout, `cargo run --release -- 98101` does the same.

Give it a US zip code or a city name. With no place it goes by your IP
address.

Everything is fetched over https by the program itself, with nothing else
to install. A proxy named in `ALL_PROXY`, `HTTPS_PROXY` or `HTTP_PROXY` is
used, and `NO_PROXY` is honoured. Certificates are checked against the
Mozilla root list built into the program, not the system's list.

Building it compiles some C, for the TLS library, so a C compiler and the
C library's headers are needed. SteamOS on a Steam Deck has the compiler
but not the headers. With Homebrew installed, its headers will do:

```sh
brew install glibc linux-headers
export CC=/usr/bin/gcc
export CFLAGS="-isystem $(brew --prefix glibc)/include -isystem $(brew --prefix linux-headers)/include"
cargo install witt
```

Without Homebrew, build in a container (distrobox comes with SteamOS).

| Key | What it does |
|-----|--------------|
| Enter | Load the place typed in the box |
| Ctrl+R | Refresh now |
| Ctrl+T | Switch falling rain and snow on or off |
| Ctrl+D | Switch between the dashboard and the compact screen |
| Ctrl+G | Give the radar the whole screen, and take it back |
| Tab, then Space | Move to the menu and switch a feature off or on |
| Ctrl+S | Save the place on screen, or unsave it. A saved place wears a ★ |
| Ctrl+F | List the saved places: Enter goes to one, Del drops it, Esc closes |
| Alt+1 to Alt+9 | Go straight to that saved place |
| Ctrl+U | Go round the units: Fahrenheit with mph, British (Celsius with mph), metric (Celsius with km/h) |
| Ctrl+Q | Quit |

`--still` starts with the motion off. The units you choose with Ctrl+U are
remembered for next time, in a file named `units` beside the saved places;
`--metric`, `--uk` and `--fahrenheit` choose them for one run. The forecast refreshes by itself every
fifteen minutes, and the old one stays on screen until the new one arrives.

Saved places are kept in a plain text file, one place to a line, that you
can edit by hand: `~/.config/witt/favorites` on Linux,
`~/Library/Application Support/witt/favorites` on a Mac and
`%APPDATA%\witt\favorites` on Windows. Set `WITT_FAVORITES` to keep it
somewhere else.

A place found by zip code is saved with its zip, so going back to it
finds the same spot and not another town of that name. Its line reads
`Beverly Hills, California = 90210`: the name shown, then what is looked
up.

The file is read with care, since anyone can edit it: a line over 80
characters is skipped, characters that are not for reading are dropped,
and the list stops at 50 places.

## Sizes

The layout is one textual-rs stylesheet with `@media` rules, counted in
terminal cells.

| Terminal | What you get |
|----------|--------------|
| 110 x 40 or larger | The full dashboard |
| 110 x 36 to 39 rows | The dashboard with a three-line day list |
| 110 x 32 to 35 rows | The dashboard without the days row |
| Smaller | The compact screen: sky, today's curve and rain bars, day cards |
| Smaller still | The compact screen drops the cards, then the curve |

![The compact screen: Sydney on a sunny day](docs/compact.png)

## True pixels

Pictures are drawn as shapes at whatever resolution the terminal offers, and
go out through the textual-rs `Image` widget.

- **Kitty and terminals that speak its graphics protocol:** true pixels, with
  no setup.
- **Konsole 26.04 or newer:** true pixels over Sixel, with no setup.
- **Other Sixel terminals, and Konsole inside tmux:** half blocks by default.
  Start with `TEXTUAL_IMAGE_PROTOCOL=sixel` for true pixels.
- **Everything else:** half blocks, two per character cell.

The readings are written over the sky in every mode. textual-rs keeps a
true-pixel picture whole around text drawn on it.

## Radar

For places in the United States, witt shows the latest scan from the nearest
NEXRAD weather radar: light rain in blue and green, heavy in yellow and
orange, a downpour in red. The picture is centred on your place, with rings
every 50 km and the outlines of the states and coast.

![The radar full screen: rain coming in over Seattle](docs/radar.png)

- Ctrl+G shows it full screen at any window size.
- The dashboard carries it as a tile that grows with the window.

witt reads the raw scan (NOAA NEXRAD Level II) and draws it itself, so it is
as sharp as the terminal allows. It takes the scan while it is still under way,
from the real-time feed on AWS, which publishes each volume in chunks a few
seconds apart: the lowest sweep is ready about half a minute after the radar
starts it. If the real-time feed has nothing recent, witt falls back to the
archive of finished scans. The radar refreshes every two minutes, and only new
chunks are downloaded.

For places in the United Kingdom, the picture comes from the Met Office's
composite of all its radars: one file of about 120 KB for the whole country,
a new one every fifteen minutes. It is drawn the same way, in the same
colours.

The UK radar contains public sector information licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), British
Crown copyright, the Met Office, from its
[open archive on AWS](https://registry.opendata.aws/met-office-uk-radar-observations/).

## The menu

In a window 122 columns or wider, a row of switches sits beside the place
box: Hours, Wind, Humidity, Sun, Days, Radar, Loop. Press Tab to reach them
and Space to switch a feature off or on.

Loop starts off. Switched on, the radar plays its last six scans, about an
hour of weather, and rests on the newest. That is five more scans to
download, about 20 MB, once: after that each refresh fetches only the new
one.

## Where the weather comes from

1. [wttr.in](https://wttr.in), which also finds you by IP address.
2. The US National Weather Service ([weather.gov](https://www.weather.gov)),
   if wttr.in does not answer. It covers the United States only and needs a
   place typed in. Place names are looked up with the
   [Open-Meteo](https://open-meteo.com) geocoder.

The source in use is named on screen. With weather.gov the app works out
feels-like temperature and sun times itself, since that service sends
neither.

Map outlines are from [Natural Earth](https://www.naturalearthdata.com),
which is in the public domain. `tools/make_outlines.py` rebuilds them.

## Tests

```
cargo test
```

The tests use recorded forecasts and a fake fetcher, so they need no network.

## License

MIT. See [LICENSE](LICENSE).
