# weather-tui

A weather screen for the terminal, built on [textual-rs](https://github.com/HoldMyBeer-gg/textual-rs).

![The dashboard in Kitty](docs/dashboard.png)

It shows the sky for the current conditions, the hours ahead, wind, humidity,
sunrise and sunset, and the next days. Rain and snow fall across the sky and
lean with the wind.

## Run it

```
cargo run --release -- 98101
cargo run --release -- "San Antonio"
cargo run --release
```

Give it a US zip code or a city name. With no place it goes by your IP
address. `curl` must be installed; the app uses it to fetch forecasts.

| Key | What it does |
|-----|--------------|
| Enter | Load the place typed in the box |
| Ctrl+R | Refresh now |
| Ctrl+T | Switch falling rain and snow on or off |
| Ctrl+D | Switch between the dashboard and the compact screen |
| Ctrl+Q | Quit |

`--still` starts with the motion off. The forecast refreshes by itself every
fifteen minutes, and the old one stays on screen until the new one arrives.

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

## True pixels

Pictures are drawn as shapes at whatever resolution the terminal offers, and
go out through the textual-rs `Image` widget.

- **Kitty and terminals that speak its graphics protocol:** true pixels, with
  no setup.
- **Konsole and other Sixel terminals:** half blocks by default. Start with
  `TEXTUAL_IMAGE_PROTOCOL=sixel` for true pixels.
- **Everything else:** half blocks, two per character cell.

The readings sit on the sky with half blocks and on the Kitty protocol.
With Sixel they sit in a strip beside it, because text drawn over a Sixel
picture does not show.

## Where the weather comes from

1. [wttr.in](https://wttr.in), which also finds you by IP address.
2. The US National Weather Service ([weather.gov](https://www.weather.gov)),
   if wttr.in does not answer. It covers the United States only and needs a
   place typed in. Place names are looked up with the
   [Open-Meteo](https://open-meteo.com) geocoder.

The source in use is named on screen. With weather.gov the app works out
feels-like temperature and sun times itself, since that service sends
neither.

## Tests

```
cargo test
```

The tests use recorded forecasts and a fake fetcher, so they need no network.

## License

MIT. See [LICENSE](LICENSE).
