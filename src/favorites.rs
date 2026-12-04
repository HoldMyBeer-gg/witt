//! Saved places: a short list the user keeps, in a plain text file of
//! one place to a line that can be edited by hand. A line is a name, or
//! `name = what was typed to find it`.

use std::path::{Path, PathBuf};

use crate::geo::{clean, LONGEST};

/// The most places the list holds. A longer file is read this far.
pub const MOST: usize = 50;

/// One saved place: the name it goes by, and what to ask the forecast
/// for to find it again. A place found by zip code keeps its zip, since
/// its name alone may find somewhere else.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    name: String,
    ask: String,
}

impl Place {
    /// A line of the file: `name`, or `name = what to ask for`.
    fn parse(line: &str) -> Option<Self> {
        let (name, ask) = match line.split_once('=') {
            Some((name, ask)) => (name, ask),
            None => (line, ""),
        };
        // the file is anyone's to edit: a line too long to be a place is
        // skipped whole, not cut into some other place
        let fits = |part: &str| part.trim().chars().count() <= LONGEST;
        if !fits(name) || !fits(ask) {
            return None;
        }
        let (name, ask) = (tidy(name), tidy(ask));
        if name.is_empty() || name.starts_with('#') {
            return None;
        }
        Some(Self::found_by(name, &ask))
    }

    /// `name`, found by asking for `ask`. Nothing asked, or the name
    /// itself in other capitals, is the name.
    fn found_by(name: String, ask: &str) -> Self {
        let ask = match key(ask) == key(&name) || tidy(ask).is_empty() {
            true => name.clone(),
            false => tidy(ask),
        };
        Self { name, ask }
    }

    fn line(&self) -> String {
        match self.ask == self.name {
            true => format!("{}\n", self.name),
            false => format!("{} = {}\n", self.name, self.ask),
        }
    }
}

/// The places saved, in the order they were saved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Favorites {
    places: Vec<Place>,
}

impl Favorites {
    /// Read the file's text. Blank lines and lines starting `#` are
    /// skipped, and a place written twice is kept once.
    pub fn parse(text: &str) -> Self {
        let mut favorites = Self::default();
        for place in text.lines().filter_map(Place::parse) {
            if favorites.is_full() {
                break;
            }
            if !favorites.contains(&place.name) {
                favorites.places.push(place);
            }
        }
        favorites
    }

    /// The text of the file.
    pub fn to_text(&self) -> String {
        self.places.iter().map(Place::line).collect()
    }

    /// True when the list holds all it can.
    pub fn is_full(&self) -> bool {
        self.places.len() >= MOST
    }

    /// The names of the places, in order.
    pub fn names(&self) -> Vec<String> {
        self.places.iter().map(|p| p.name.clone()).collect()
    }

    /// What to ask the forecast for to get the place at `index`.
    pub fn asks(&self, index: usize) -> Option<&str> {
        self.places.get(index).map(|p| p.ask.as_str())
    }

    /// What to ask the forecast for to get the place named `name`.
    pub fn asks_for(&self, name: &str) -> Option<&str> {
        let want = key(name);
        let place = self.places.iter().find(|have| key(&have.name) == want);
        place.map(|p| p.ask.as_str())
    }

    /// True when `place` is saved, whatever its capitals and spacing.
    pub fn contains(&self, place: &str) -> bool {
        self.asks_for(place).is_some()
    }

    /// Save `place`, or drop it if it is saved. True when it is saved
    /// afterwards. An empty place is never saved.
    pub fn toggle(&mut self, place: &str) -> bool {
        self.toggle_asked(place, "")
    }

    /// Save the place named `name` that was found by asking for `ask`,
    /// or drop it if it is saved. True when it is saved afterwards.
    pub fn toggle_asked(&mut self, name: &str, ask: &str) -> bool {
        let name = tidy(name);
        if name.is_empty() {
            return false;
        }
        if self.contains(&name) {
            self.remove(&name);
            return false;
        }
        if self.is_full() {
            return false;
        }
        self.places.push(Place::found_by(name, ask));
        true
    }

    /// Drop `place` if it is saved.
    pub fn remove(&mut self, place: &str) {
        let gone = key(place);
        self.places.retain(|have| key(&have.name) != gone);
    }
}

/// A place with its spare spaces taken out.
fn tidy(place: &str) -> String {
    clean(place)
}

/// What two spellings of one place have in common.
fn key(place: &str) -> String {
    tidy(place).to_lowercase()
}

/// Where the list is kept, from the environment: `WITT_FAVORITES` if
/// set, or `witt/favorites` in the user's configuration folder.
pub fn path_from(var: impl Fn(&str) -> Option<String>, os: &str) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    if let Some(said) = set("WITT_FAVORITES") {
        return Some(PathBuf::from(said));
    }
    let folder = match os {
        "windows" => PathBuf::from(set("APPDATA")?),
        "macos" => PathBuf::from(set("HOME")?)
            .join("Library")
            .join("Application Support"),
        _ => match set("XDG_CONFIG_HOME") {
            Some(config) => PathBuf::from(config),
            None => PathBuf::from(set("HOME")?).join(".config"),
        },
    };
    Some(folder.join("witt").join("favorites"))
}

/// Where the list is kept on this machine.
pub fn path() -> Option<PathBuf> {
    path_from(|name| std::env::var(name).ok(), std::env::consts::OS)
}

/// The list in `path`. A file that is not there is an empty list.
pub fn load(path: &Path) -> Favorites {
    std::fs::read_to_string(path)
        .map(|text| Favorites::parse(&text))
        .unwrap_or_default()
}

/// Write the list to `path`, making its folder if need be.
pub fn save(path: &Path, favorites: &Favorites) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not save to {}: {e}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::write(path, favorites.to_text()).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_not_trusted() {
        let long = "A".repeat(10_000);
        let text = format!(
            "Tacoma\x1b[2J, Washington\n{long} = 999999\nJuneau, Alaska = {long}\nOrlando,\tFlorida = 32825\n"
        );
        let favorites = Favorites::parse(&text);
        // a line too long to be a place is no place; the rest is cleaned
        assert_eq!(
            favorites.names(),
            ["Tacoma[2J, Washington", "Orlando, Florida"]
        );
        // and a file of any length is a short list
        let many: String = (0..5000).map(|n| format!("Place {n}\n")).collect();
        assert_eq!(Favorites::parse(&many).names().len(), MOST);
        // one more than the list holds is not saved
        let mut full = Favorites::parse(&many);
        assert!(!full.toggle("One Too Many"));
        assert_eq!(full.names().len(), MOST);
    }

    #[test]
    fn the_file_is_one_place_to_a_line() {
        let text = "# my places\nSeattle, Washington\n\n  Bismarck, North Dakota  \n90210\nseattle,  washington\n";
        let favorites = Favorites::parse(text);
        assert_eq!(
            favorites.names(),
            ["Seattle, Washington", "Bismarck, North Dakota", "90210"]
        );
        assert_eq!(
            favorites.to_text(),
            "Seattle, Washington\nBismarck, North Dakota\n90210\n"
        );
        assert_eq!(Favorites::parse("").names().len(), 0);
        assert_eq!(Favorites::default().to_text(), "");
    }

    #[test]
    fn a_place_is_saved_and_unsaved_by_the_same_key() {
        let mut favorites = Favorites::default();
        assert!(favorites.toggle("Seattle, Washington"));
        assert!(favorites.toggle("  Juneau, Alaska "));
        assert_eq!(favorites.names(), ["Seattle, Washington", "Juneau, Alaska"]);
        assert!(favorites.contains("seattle, washington"));
        assert!(favorites.contains(" Juneau,  Alaska"));
        assert!(!favorites.contains("Tacoma, Washington"));
        // again takes it off
        assert!(!favorites.toggle("SEATTLE, WASHINGTON"));
        assert_eq!(favorites.names(), ["Juneau, Alaska"]);
        // nothing is not a place
        assert!(!favorites.toggle("   "));
        assert_eq!(favorites.names().len(), 1);
        favorites.remove("juneau, alaska");
        favorites.remove("never saved");
        assert_eq!(favorites.names().len(), 0);
    }

    #[test]
    fn a_place_keeps_what_was_typed_to_find_it() {
        let mut favorites = Favorites::default();
        // found by zip: the name is shown, the zip is what is asked again
        assert!(favorites.toggle_asked("Beverly Hills, California", " 90210 "));
        // typed as it is named: nothing more to keep
        assert!(favorites.toggle_asked("Juneau, Alaska", "juneau,  alaska"));
        assert_eq!(
            favorites.names(),
            ["Beverly Hills, California", "Juneau, Alaska"]
        );
        assert_eq!(favorites.asks(0), Some("90210"));
        assert_eq!(favorites.asks(1), Some("Juneau, Alaska"));
        assert_eq!(favorites.asks(2), None);
        assert_eq!(
            favorites.asks_for("beverly hills, california"),
            Some("90210")
        );
        assert_eq!(favorites.asks_for("Tacoma, Washington"), None);
        let text = favorites.to_text();
        assert_eq!(text, "Beverly Hills, California = 90210\nJuneau, Alaska\n");
        assert_eq!(Favorites::parse(&text), favorites);
        // a hand-written line is forgiven its spacing, and half a line is no place
        let by_hand = Favorites::parse("Beverly Hills, California=90210\n = 90210\nTacoma =\n");
        assert_eq!(by_hand.names(), ["Beverly Hills, California", "Tacoma"]);
        assert_eq!(by_hand.asks(0), Some("90210"));
        assert_eq!(by_hand.asks(1), Some("Tacoma"));
        // it is one place whichever way it was found
        assert!(favorites.contains("Beverly Hills, California"));
        assert!(!favorites.toggle_asked("Beverly Hills, California", "Beverly Hills"));
        assert_eq!(favorites.names(), ["Juneau, Alaska"]);
    }

    #[test]
    fn the_file_lives_in_the_configuration_folder() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        let home = env(&[("HOME", "/home/me")]);
        assert_eq!(
            path_from(home, "linux"),
            Some(PathBuf::from("/home/me/.config/witt/favorites"))
        );
        let xdg = env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "/cfg")]);
        assert_eq!(
            path_from(xdg, "linux"),
            Some(PathBuf::from("/cfg/witt/favorites"))
        );
        let mac = env(&[("HOME", "/Users/me")]);
        assert_eq!(
            path_from(mac, "macos"),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/witt/favorites"
            ))
        );
        let windows = env(&[("APPDATA", "C:\\Users\\me\\AppData\\Roaming")]);
        assert_eq!(
            path_from(windows, "windows"),
            Some(
                PathBuf::from("C:\\Users\\me\\AppData\\Roaming")
                    .join("witt")
                    .join("favorites")
            )
        );
        // said outright, it is wherever it is said to be
        let said = env(&[("HOME", "/home/me"), ("WITT_FAVORITES", "/tmp/mine")]);
        assert_eq!(path_from(said, "linux"), Some(PathBuf::from("/tmp/mine")));
        // and with nothing to go on there is nowhere
        assert_eq!(path_from(env(&[]), "linux"), None);
    }

    #[test]
    fn a_list_survives_being_written_and_read_back() {
        let folder = std::env::temp_dir().join(format!("witt-fav-{}", std::process::id()));
        let path = folder.join("deeper").join("favorites");
        // no file yet is an empty list, not an error
        assert_eq!(load(&path), Favorites::default());
        let mut favorites = Favorites::default();
        favorites.toggle("Seattle, Washington");
        favorites.toggle("London, England");
        save(&path, &favorites).unwrap();
        assert_eq!(load(&path), favorites);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
