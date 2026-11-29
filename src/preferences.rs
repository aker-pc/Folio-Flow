//! Per-user preferences, independent of the portable executable location.
use std::{io, path::PathBuf};

use crate::highlights;

pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|root| root.join("Folio Flow"))
}

fn path() -> Option<PathBuf> {
    config_dir().map(|root| root.join("theme.txt"))
}

pub fn load_light() -> bool {
    path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|value| value.trim() == "light")
}

pub fn save_light(light: bool) -> io::Result<()> {
    let path = path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user config directory"))?;
    write_theme(&path, light)
}

fn write_theme(path: &std::path::Path, light: bool) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, if light { "light\n" } else { "dark\n" })
}

fn legend_path() -> Option<PathBuf> {
    config_dir().map(|root| root.join("legend.txt"))
}

/// The reader's names for the highlight colours, one per line.
pub fn load_legend() -> [String; highlights::COUNT] {
    legend_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map_or_else(highlights::default_legend, |text| parse_legend(&text))
}

pub fn save_legend(names: &[String; highlights::COUNT]) -> io::Result<()> {
    let path = legend_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user config directory"))?;
    write_legend(&path, names)
}

fn write_legend(path: &std::path::Path, names: &[String; highlights::COUNT]) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;

    let mut text = String::new();
    for name in names {
        text.push_str(name.trim());
        text.push('\n');
    }

    std::fs::write(path, text)
}

fn parse_legend(text: &str) -> [String; highlights::COUNT] {
    let mut names = highlights::default_legend();
    for (slot, line) in names.iter_mut().zip(text.lines()) {
        *slot = line.trim().to_string();
    }
    names
}

#[cfg(test)]
mod tests {
    #[test]
    fn theme_survives_reopening_and_can_be_replaced() {
        let root = std::env::temp_dir().join(format!("folio-theme-{}", std::process::id()));
        let path = root.join("theme.txt");
        super::write_theme(&path, true).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "light");
        super::write_theme(&path, false).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim(), "dark");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legend_names_survive_a_round_trip() {
        let root = std::env::temp_dir().join(format!("folio-legend-{}", std::process::id()));
        let path = root.join("legend.txt");

        let mut names = crate::highlights::default_legend();
        names[0] = "主语".into();
        names[7] = String::new();

        super::write_legend(&path, &names).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(super::parse_legend(&text), names);

        // Missing lines keep their numbered defaults.
        assert_eq!(super::parse_legend("主语\n谓语\n")[2], "3");
        std::fs::remove_dir_all(root).unwrap();
    }
}
