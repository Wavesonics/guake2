//! Finds new releases on GitHub and installs them. Calls block, so run them on their own thread.
mod github;
mod install;
mod policy;

pub use github::fetch_latest;
pub use install::install;
pub use policy::{check_due, is_newer, offer, snooze};

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Errors are messages for the user.
pub type Result<T> = std::result::Result<T, String>;

/// A published release that can be installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// Tarball download URL.
    pub url: String,
    /// Hex digest of the tarball.
    pub sha256: String,
    /// The release's page on GitHub.
    pub page_url: String,
}

/// What is remembered between runs. Times are Unix seconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Last successful check.
    pub last_check: i64,
    /// Release found by the last successful check.
    pub latest: Option<Release>,
    pub snoozed_version: String,
    pub snoozed_until: i64,
    /// Why installing `latest` failed, if the user has not seen it yet.
    pub install_error: Option<String>,
}

impl State {
    /// Starts over when the file is missing or damaged.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Replaces the file in one step, so it is never half written.
    pub fn save(&self, path: &Path) -> Result<()> {
        let write = || {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let temporary = path.with_extension("tmp");
            std::fs::write(&temporary, serde_json::to_string_pretty(self)?)?;
            std::fs::rename(temporary, path)
        };
        write().map_err(|e| e.to_string())
    }
}

pub fn state_path() -> PathBuf {
    state_path_in(std::env::var_os("XDG_STATE_HOME"), home())
}

fn state_path_in(state_home: Option<OsString>, home: OsString) -> PathBuf {
    let base = state_home
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| Path::new(&home).join(".local/state"));
    base.join("guake2/update.json")
}

fn home() -> OsString {
    std::env::var_os("HOME").unwrap_or_default()
}

/// Where `install.sh` puts a release.
pub fn installed_program() -> PathBuf {
    installed_path(Path::new(&home()))
}

fn installed_path(home: &Path) -> PathBuf {
    home.join(".local/bin/guake2")
}

/// Whether this program was installed from a release. Call it at startup: an update replaces the
/// file. Releases are built for one platform only.
pub fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && std::env::current_exe().is_ok_and(|exe| is_installed_release(&exe, Path::new(&home())))
}

fn is_installed_release(exe: &Path, home: &Path) -> bool {
    match (exe.canonicalize(), installed_path(home).canonicalize()) {
        (Ok(exe), Ok(installed)) => exe == installed,
        _ => false,
    }
}

/// An HTTP client that gives up on the whole request after `seconds`.
fn http_agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn state_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("guake2/update.json");
        let state = State {
            last_check: 5,
            latest: Some(Release {
                version: "3.2.0".into(),
                url: "https://example.com/guake2.tar.gz".into(),
                sha256: "abc".into(),
                page_url: "https://example.com".into(),
            }),
            snoozed_version: "3.2.0".into(),
            snoozed_until: 6,
            install_error: Some("boom".into()),
        };
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);
    }

    #[test]
    fn missing_or_corrupt_state_loads_as_default() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("update.json");
        assert_eq!(State::load(&path), State::default());
        std::fs::write(&path, "{oops").unwrap();
        assert_eq!(State::load(&path), State::default());
    }

    #[test]
    fn state_path_follows_xdg() {
        let path = state_path_in(Some("/state".into()), "/home/me".into());
        assert_eq!(path, PathBuf::from("/state/guake2/update.json"));
        let path = state_path_in(None, "/home/me".into());
        assert_eq!(path, PathBuf::from("/home/me/.local/state/guake2/update.json"));
    }

    #[test]
    fn only_the_installed_release_is_supported() {
        let dir = TempDir::new().unwrap();
        let installed = installed_path(dir.path());
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "").unwrap();
        let other = dir.path().join("guake2");
        std::fs::write(&other, "").unwrap();
        assert!(is_installed_release(&installed, dir.path()));
        assert!(!is_installed_release(&other, dir.path()));
    }
}
