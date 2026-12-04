//! User configuration and the generated Nautilus `.thumbnailer` entry.
//!
//! Nautilus runs thumbnailers inside a bubblewrap sandbox that may not expose
//! `$HOME`, so the settings app bakes every option into the `Exec=` line of the
//! `.thumbnailer` file as well as writing the config file. Command-line flags
//! always win over the config file.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Installed CLI location. Must be under `/usr` for the Nautilus sandbox.
pub const BINARY_PATH: &str = "/usr/local/bin/apk-thumbnailer";

/// Absolute upper bound accepted for the requested thumbnail size.
pub const HARD_MAX_SIZE: u32 = 1024;

/// Options consumed by the thumbnailer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Extract the base APK from `.xapk`/`.apks`/`.apkm` bundles.
    pub bundles: bool,
    /// Clamp for the size requested by Nautilus (16-1024).
    pub max_thumbnail_size: u32,
    /// Refuse to extract a bundle base APK larger than this.
    pub bundle_max_mib: u64,
    /// Require at least this much free space before extracting a base APK.
    pub free_space_margin_mib: u64,
    /// Print external commands and failures to stderr.
    pub debug: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bundles: true,
            max_thumbnail_size: HARD_MAX_SIZE,
            bundle_max_mib: 512,
            free_space_margin_mib: 512,
            debug: false,
        }
    }
}

impl Config {
    /// Base-APK limit in bytes.
    pub fn bundle_max_bytes(&self) -> u64 {
        self.bundle_max_mib.saturating_mul(1024 * 1024)
    }

    /// Free-space margin in bytes.
    pub fn free_space_margin_bytes(&self) -> u64 {
        self.free_space_margin_mib.saturating_mul(1024 * 1024)
    }

    /// Effective requested size, clamped like the Python implementation.
    pub fn clamp_size(&self, requested: u32) -> u32 {
        requested
            .max(16)
            .min(self.max_thumbnail_size.clamp(16, HARD_MAX_SIZE))
    }

    /// Resolve a human-readable config path (`$XDG_CONFIG_HOME` aware).
    pub fn path() -> Option<PathBuf> {
        xdg_dir("XDG_CONFIG_HOME", ".config").map(|dir| dir.join("apk-thumbnailer/config.toml"))
    }

    /// Resolve the per-user thumbnailer definition path.
    pub fn thumbnailer_path() -> Option<PathBuf> {
        xdg_dir("XDG_DATA_HOME", ".local/share").map(|dir| dir.join("thumbnailers/apk.thumbnailer"))
    }

    /// Load a config file. A missing file yields defaults; malformed files are
    /// reported only when `debug` is requested by the caller.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| Error::Config(error.to_string())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Error::Io(error)),
        }
    }

    /// Load the default config path, falling back to defaults.
    pub fn load_default() -> Self {
        match Self::path() {
            Some(path) => Self::load(&path).unwrap_or_default(),
            None => Self::default(),
        }
    }

    /// Persist the config, creating parent directories as needed.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text =
            toml::to_string_pretty(self).map_err(|error| Error::Config(error.to_string()))?;
        fs::write(path, text)?;
        Ok(())
    }

    /// The generated `apk.thumbnailer` file with current options baked into
    /// `Exec=`, so the sandboxed process never needs to read `$HOME`.
    pub fn thumbnailer_entry(&self) -> String {
        let mut args = vec![
            "--max-size".to_string(),
            self.max_thumbnail_size.to_string(),
            "--bundle-max-mib".to_string(),
            self.bundle_max_mib.to_string(),
            "--free-space-margin-mib".to_string(),
            self.free_space_margin_mib.to_string(),
        ];
        if !self.bundles {
            args.push("--no-bundles".to_string());
        }
        if self.debug {
            args.push("--debug".to_string());
        }
        format!(
            "[Thumbnailer Entry]\nTryExec={binary}\nExec={binary} {args} %i %o %s\n\
             MimeType=application/vnd.android.package-archive;application/x-xapk;\
             application/x-apks;application/x-apkm;\n",
            binary = BINARY_PATH,
            args = args.join(" "),
        )
    }

    /// Write the generated thumbnailer entry.
    pub fn write_thumbnailer(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, self.thumbnailer_entry())?;
        Ok(())
    }
}

/// Environment overrides applied after the config file and before CLI flags.
pub fn apply_env(config: &mut Config) {
    if let Ok(value) = std::env::var("APK_THUMBNAILER_DEBUG") {
        config.debug = !matches!(value.as_str(), "" | "0" | "false");
    }
}

fn xdg_dir(variable: &str, fallback: &str) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(fallback))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_documented_values() {
        let config = Config::default();
        assert_eq!(config.bundle_max_mib, 512);
        assert_eq!(config.bundle_max_bytes(), 512 * 1024 * 1024);
        assert_eq!(config.free_space_margin_mib, 512);
        assert!(config.bundles);
        assert!(!config.debug);
    }

    #[test]
    fn clamp_size_matches_legacy_behaviour() {
        let config = Config::default();
        assert_eq!(config.clamp_size(1), 16);
        assert_eq!(config.clamp_size(256), 256);
        assert_eq!(config.clamp_size(4096), 1024);

        let small = Config {
            max_thumbnail_size: 128,
            ..Config::default()
        };
        assert_eq!(small.clamp_size(512), 128);
    }

    #[test]
    fn thumbnailer_entry_bakes_flags() {
        let config = Config {
            bundles: false,
            debug: true,
            max_thumbnail_size: 256,
            bundle_max_mib: 512,
            ..Config::default()
        };
        let entry = config.thumbnailer_entry();
        assert!(entry.contains("Exec=/usr/local/bin/apk-thumbnailer"));
        assert!(entry.contains("--max-size 256"));
        assert!(entry.contains("--bundle-max-mib 512"));
        assert!(entry.contains("--no-bundles"));
        assert!(entry.contains("--debug"));
        assert!(entry.contains("%i %o %s"));
    }

    #[test]
    fn round_trips_through_toml() {
        let config = Config {
            bundles: false,
            max_thumbnail_size: 512,
            bundle_max_mib: 128,
            free_space_margin_mib: 64,
            debug: true,
        };
        let text = toml::to_string_pretty(&config).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed, config);
    }

    #[test]
    fn saves_and_reloads_config_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested/config.toml");
        let config = Config {
            bundles: false,
            max_thumbnail_size: 512,
            bundle_max_mib: 128,
            free_space_margin_mib: 64,
            debug: true,
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
    }

    #[test]
    fn writes_thumbnailer_entry() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("thumbnailers/apk.thumbnailer");
        Config::default().write_thumbnailer(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[Thumbnailer Entry]"));
        assert!(text.contains("Exec=/usr/local/bin/apk-thumbnailer"));
    }
}
