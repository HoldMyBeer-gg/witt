//! What is kept between one run and the next, beside the saved places.

use crate::weather::Units;
use std::path::{Path, PathBuf};

/// The file the units are kept in: `units`, in the folder the saved
/// places are in.
pub fn units_beside(favorites: &Path) -> PathBuf {
    favorites.with_file_name("units")
}

/// The units kept last time, if the file is there and says so.
pub fn units(path: &Path) -> Option<Units> {
    Units::named(&std::fs::read_to_string(path).ok()?)
}

/// Keeps the units for next time.
pub fn keep_units(path: &Path, units: Units) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not save to {}: {e}", path.display());
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    std::fs::write(path, format!("{}\n", units.name())).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_units_file_sits_beside_the_saved_places() {
        let beside = units_beside(Path::new("/home/me/.config/witt/favorites"));
        assert_eq!(beside, Path::new("/home/me/.config/witt/units"));
    }

    #[test]
    fn units_are_kept_and_read_back() {
        let file = std::env::temp_dir()
            .join(format!("witt-settings-{}", std::process::id()))
            .join("units");
        assert_eq!(units(&file), None);
        keep_units(&file, Units::Metric).unwrap();
        assert_eq!(units(&file), Some(Units::Metric));
        std::fs::write(&file, "cubits").unwrap();
        assert_eq!(units(&file), None);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}
