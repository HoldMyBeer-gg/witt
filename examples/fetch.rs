//! Fetches a place and prints what came back, to check the sources.
fn main() {
    let place = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    match weather_tui::weather::fetch(&place) {
        Ok(r) => {
            let clock = r
                .local_minute
                .map(|m| format!("{:02}:{:02}", m / 60, m % 60))
                .unwrap_or_else(|| "unknown".into());
            println!("{} via {}, local time about {clock}", r.place, r.source);
            println!(
                "{}°F feels {}°F, {}, wind {} {} mph, humidity {}%",
                r.now.temp_f,
                r.now.feels_f,
                r.now.desc,
                r.now.wind_dir,
                r.now.wind_mph,
                r.now.humidity
            );
            for d in &r.days {
                let slots: Vec<String> = d
                    .hours
                    .iter()
                    .map(|h| format!("{}:{}°/{}%", h.hour, h.temp_f, h.rain_pct))
                    .collect();
                println!(
                    "{} {}°/{}° sun {} to {}  {}",
                    d.date,
                    d.max_f,
                    d.min_f,
                    d.sunrise,
                    d.sunset,
                    slots.join(" ")
                );
            }
        }
        Err(why) => println!("failed:\n{why}"),
    }
}
