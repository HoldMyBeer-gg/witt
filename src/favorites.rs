//! Saved places: a short list the user keeps, in a plain text file of
//! one place to a line that can be edited by hand.

use std::path::{Path, PathBuf};

/// The places saved, in the order they were saved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Favorites {
    places: Vec<String>,
}

impl Favorites {
    /// Read the file's text. Blank lines and lines starting `#` are
    /// skipped, and a place written twice is kept once.
    pub fn parse(text: &str) -> Self {
        let mut favorites = Self::default();
        for line in text.lines() {
            let place = tidy(line);
            if !place.is_empty() && !place.starts_with('#') && !favorites.contains(&place) {
                favorites.places.push(place);
            }
        }
        favorites
    }

    /// The text of the file.
    pub fn to_text(&self) -> String {
        self.places
            .iter()
            .map(|place| format!("{place}\n"))
            .collect()
    }

    pub fn places(&self) -> &[String] {
        &self.places
    }

    /// True when `place` is saved, whatever its capitals and spacing.
    pub fn contains(&self, place: &str) -> bool {
        let want = key(place);
        self.places.iter().any(|have| key(have) == want)
    }

    /// Save `place`, or drop it if it is saved. True when it is saved
    /// afterwards. An empty place is never saved.
    pub fn toggle(&mut self, place: &str) -> bool {
        let place = tidy(place);
        if place.is_empty() {
            return false;
        }
        if self.contains(&place) {
            self.remove(&place);
            return false;
        }
        self.places.push(place);
        true
    }

    /// Drop `place` if it is saved.
    pub fn remove(&mut self, place: &str) {
        let gone = key(place);
        self.places.retain(|have| key(have) != gone);
    }
}

/// A place with its spare spaces taken out.
fn tidy(place: &str) -> String {
    place.split_whitespace().collect::<Vec<_>>().join(" ")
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
    fn the_file_is_one_place_to_a_line() {
        let text = "# my places\nSeattle, Washington\n\n  Bismarck, North Dakota  \n90210\nseattle,  washington\n";
        let favorites = Favorites::parse(text);
        assert_eq!(
            favorites.places(),
            ["Seattle, Washington", "Bismarck, North Dakota", "90210"]
        );
        assert_eq!(
            favorites.to_text(),
            "Seattle, Washington\nBismarck, North Dakota\n90210\n"
        );
        assert_eq!(Favorites::parse("").places().len(), 0);
        assert_eq!(Favorites::default().to_text(), "");
    }

    #[test]
    fn a_place_is_saved_and_unsaved_by_the_same_key() {
        let mut favorites = Favorites::default();
        assert!(favorites.toggle("Seattle, Washington"));
        assert!(favorites.toggle("  Juneau, Alaska "));
        assert_eq!(
            favorites.places(),
            ["Seattle, Washington", "Juneau, Alaska"]
        );
        assert!(favorites.contains("seattle, washington"));
        assert!(favorites.contains(" Juneau,  Alaska"));
        assert!(!favorites.contains("Tacoma, Washington"));
        // again takes it off
        assert!(!favorites.toggle("SEATTLE, WASHINGTON"));
        assert_eq!(favorites.places(), ["Juneau, Alaska"]);
        // nothing is not a place
        assert!(!favorites.toggle("   "));
        assert_eq!(favorites.places().len(), 1);
        favorites.remove("juneau, alaska");
        favorites.remove("never saved");
        assert_eq!(favorites.places().len(), 0);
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
