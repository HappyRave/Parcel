use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::home::HomeLocation;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Follows Windows' light / dark setting.
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GraphMode {
    /// Download and upload split by app.
    #[default]
    Apps,
    /// Plain in / out.
    Two,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scale {
    #[default]
    Linear,
    Log,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layers {
    /// R9 G2: apps stacked.
    #[default]
    Stacked,
    /// R9 G1: each app's own hill, overlapping.
    Overlap,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Palette {
    /// R5 P3 Postal inks.
    #[default]
    Postal,
    /// R5 P4 Vivid.
    Vivid,
}

/// The user's choices on the settings sheet and map home; a missing field takes its default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: Theme,
    pub graph: GraphMode,
    pub scale: Scale,
    pub layers: Layers,
    /// Live graph blur strength in seconds (3 ≈ σ 2.5 s); 0 is off.
    pub smoothing: u8,
    pub palette: Palette,
    pub home: Option<HomeLocation>,
    pub skipped_update: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            graph: GraphMode::default(),
            scale: Scale::default(),
            layers: Layers::default(),
            smoothing: 3,
            palette: Palette::default(),
            home: None,
            skipped_update: None,
        }
    }
}

impl Settings {
    /// Reads `path`; the defaults when it doesn't exist yet.
    ///
    /// # Errors
    /// When the file exists but can't be read or parsed.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| format!("{} is not valid: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("can't read {}: {e}", path.display())),
        }
    }

    /// Writes to `path`, creating its folder.
    ///
    /// # Errors
    /// When the folder or file can't be written.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, serde_json::to_vec_pretty(self)?)
        };
        write().map_err(|e| format!("can't save {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir()
            .join(format!("parcel-settings-{name}-{}", std::process::id()))
            .join("settings.json")
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let s = Settings::load(&temp("missing")).unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!(
            (s.theme, s.graph, s.scale, s.layers, s.smoothing, s.palette),
            (
                Theme::System,
                GraphMode::Apps,
                Scale::Linear,
                Layers::Stacked,
                3,
                Palette::Postal
            )
        );
    }

    #[test]
    fn settings_round_trip() {
        let path = temp("round");
        let s = Settings {
            theme: Theme::Light,
            graph: GraphMode::Two,
            scale: Scale::Log,
            layers: Layers::Overlap,
            smoothing: 10,
            palette: Palette::Vivid,
            home: Some(HomeLocation {
                label: "Antwerp".into(),
                country: "BE".into(),
                lat: 51.22,
                lon: 4.40,
            }),
            skipped_update: Some("0.2.0".into()),
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(back, Ok(s));
    }

    #[test]
    fn missing_fields_take_their_default() {
        let s: Settings = serde_json::from_str(r#"{"palette":"vivid"}"#).unwrap();
        assert_eq!(
            s,
            Settings {
                palette: Palette::Vivid,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let r = Settings::load(&path);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert!(r.is_err());
    }
}
