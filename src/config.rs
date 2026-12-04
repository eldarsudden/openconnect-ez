use crate::profile::Profile;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{fs, io::Write, path::PathBuf};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn preference(self) -> eframe::egui::ThemePreference {
        match self {
            Self::System => eframe::egui::ThemePreference::System,
            Self::Light => eframe::egui::ThemePreference::Light,
            Self::Dark => eframe::egui::ThemePreference::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayColorMode {
    #[default]
    None,
    Icon,
    Background,
}

impl TrayColorMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Icon => "Icon",
            Self::Background => "Background",
        }
    }

    fn deserialize_setting<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum SavedMode {
            Current(TrayColorMode),
            Legacy(bool),
        }

        Ok(match SavedMode::deserialize(deserializer)? {
            SavedMode::Current(mode) => mode,
            SavedMode::Legacy(false) => Self::None,
            SavedMode::Legacy(true) => Self::Icon,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub theme: Theme,
    #[serde(
        alias = "color_tray_icon",
        deserialize_with = "TrayColorMode::deserialize_setting"
    )]
    pub tray_color_mode: TrayColorMode,
    pub auto_connect: crate::startup::Settings,
    pub minimize_on_connect: bool,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            theme: Theme::System,
            tray_color_mode: TrayColorMode::None,
            auto_connect: crate::startup::Settings::default(),
            minimize_on_connect: false,
            profiles: vec![Profile::default()],
        }
    }
}

pub fn config_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
        .join("Library/Application Support/OpenConnect EZ");
    #[cfg(target_os = "linux")]
    let base = match std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| std::path::Path::new(p).is_absolute())
    {
        Some(path) => PathBuf::from(path).join("openconnect-ez"),
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
            .join(".config/openconnect-ez"),
    };
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is not set")?)
        .join("OpenConnect EZ");
    Ok(base.join("profiles.json"))
}

impl Config {
    pub fn save_minimize_on_connect(enabled: bool) -> Result<()> {
        Self::save_minimize_on_connect_to(enabled, &config_path()?)
    }
    fn save_minimize_on_connect_to(enabled: bool, path: &std::path::Path) -> Result<()> {
        let mut saved = Self::load_from(path)?;
        saved.minimize_on_connect = enabled;
        saved.save_to(path)
    }

    pub fn save_theme(theme: Theme) -> Result<()> {
        let mut saved = Self::load()?;
        saved.theme = theme;
        saved.save()
    }

    pub fn save_tray_color_mode(mode: TrayColorMode) -> Result<()> {
        Self::save_tray_color_mode_to(mode, &config_path()?)
    }

    fn save_tray_color_mode_to(mode: TrayColorMode, path: &std::path::Path) -> Result<()> {
        let mut saved = Self::load_from(path)?;
        saved.tray_color_mode = mode;
        saved.save_to(path)
    }

    pub fn save_auto_connect(settings: &crate::startup::Settings) -> Result<()> {
        Self::save_auto_connect_to(settings, &config_path()?)
    }
    fn save_auto_connect_to(
        settings: &crate::startup::Settings,
        path: &std::path::Path,
    ) -> Result<()> {
        let mut saved = Self::load_from(path)?;
        settings.validate(&saved.profiles)?;
        saved.auto_connect = settings.clone();
        saved.save_to(path)
    }
    pub fn load() -> Result<Self> {
        Self::load_from(&config_path()?)
    }
    fn load_from(path: &std::path::Path) -> Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error).context("Cannot read profiles"),
        };
        let config: Self = serde_json::from_slice(&bytes)
            .context("Cannot parse profiles.json; fix or move it before saving")?;
        if config.version != 1 {
            bail!(
                "Unsupported profile format {}; saving is disabled",
                config.version
            );
        }
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&config_path()?)
    }

    fn save_to(&self, path: &std::path::Path) -> Result<()> {
        let parent = path.parent().context("No profile directory")?;
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = (|| -> Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            let mut file = options.open(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            drop(file);
            #[cfg(unix)]
            fs::rename(&tmp, path)?;
            #[cfg(windows)]
            crate::helper::replace_file(&tmp, path)?;
            #[cfg(unix)]
            fs::File::open(parent)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.context("Cannot save profiles")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_external_binary_setting_is_ignored_and_not_saved() {
        let config: Config = serde_json::from_str(
            r#"{"version":1,"binary":"/old/external/openconnect","profiles":[]}"#,
        )
        .unwrap();
        assert!(!serde_json::to_string(&config).unwrap().contains("binary"));
        assert!(config.profiles.is_empty());
        assert!(!config.minimize_on_connect);
        assert_eq!(config.tray_color_mode, TrayColorMode::None);
    }

    #[test]
    fn tray_color_setting_reads_legacy_flags_and_round_trips_modes() {
        for (flag, expected) in [(false, TrayColorMode::None), (true, TrayColorMode::Icon)] {
            let config: Config = serde_json::from_value(serde_json::json!({
                "color_tray_icon": flag
            }))
            .unwrap();
            assert_eq!(config.tray_color_mode, expected);
        }

        for mode in [
            TrayColorMode::None,
            TrayColorMode::Icon,
            TrayColorMode::Background,
        ] {
            let config = Config {
                tray_color_mode: mode,
                ..Config::default()
            };
            let saved = serde_json::to_value(config).unwrap();
            assert!(saved.get("color_tray_icon").is_none());
            assert_eq!(
                serde_json::from_value::<Config>(saved)
                    .unwrap()
                    .tray_color_mode,
                mode
            );
        }
    }

    #[test]
    fn startup_and_window_settings_preserve_saved_profiles_and_theme() {
        let dir = std::env::temp_dir().join(format!("oc-ez-startup-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profiles.json");
        let mut saved = Config {
            theme: Theme::Dark,
            ..Default::default()
        };
        let profile = &mut saved.profiles[0];
        profile.server = "https://vpn.example.com".into();
        profile.username = "fixture".into();
        profile.remember_password = true;
        profile.batch_mode.enabled = true;
        let settings = crate::startup::Settings {
            enabled: true,
            profile_id: Some(profile.id.clone()),
        };
        saved.save_to(&path).unwrap();
        saved.profiles[0].name = "Unsaved draft".into();
        Config::save_auto_connect_to(&settings, &path).unwrap();
        let restored = Config::load_from(&path).unwrap();
        assert_eq!(restored.profiles[0].name, "New connection");
        assert!(restored.theme == Theme::Dark);
        assert!(restored.auto_connect == settings);
        Config::save_minimize_on_connect_to(true, &path).unwrap();
        Config::save_tray_color_mode_to(TrayColorMode::Background, &path).unwrap();
        let restored = Config::load_from(&path).unwrap();
        assert!(restored.minimize_on_connect);
        assert_eq!(restored.tray_color_mode, TrayColorMode::Background);
        assert_eq!(restored.profiles[0].name, "New connection");
        assert!(restored.theme == Theme::Dark);
        assert!(restored.auto_connect == settings);
        let invalid = crate::startup::Settings {
            enabled: true,
            profile_id: Some("deleted-profile".into()),
        };
        assert!(Config::save_auto_connect_to(&invalid, &path).is_err());
        assert!(Config::load_from(&path).unwrap().auto_connect == settings);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saves_private_profiles_and_replaces_atomically() {
        let dir = std::env::temp_dir().join(format!("oc-ez-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profiles.json");
        let mut config = Config::default();
        config.save_to(&path).unwrap();
        config.profiles[0].name = "Changed".into();
        config.theme = Theme::Dark;
        config.save_to(&path).unwrap();
        let loaded: Config = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(loaded.profiles[0].name, "Changed");
        assert!(loaded.theme == Theme::Dark);
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
