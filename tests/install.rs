//! Runs install.sh in a temporary home with a stand-in program.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

const DESKTOP_FILE: &str = "io.github.guake2.Guake2.desktop";

struct Release(TempDir);

impl Release {
    fn new() -> Self {
        let release = Self(TempDir::new().unwrap());
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        fs::create_dir(release.path("data")).unwrap();
        fs::create_dir(release.path("home")).unwrap();
        for file in ["install.sh", &format!("data/{DESKTOP_FILE}")] {
            fs::copy(repo.join(file), release.path(file)).unwrap();
        }
        release.bundle("old");
        release
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn bundle(&self, program: &str) {
        fs::write(self.path("guake2"), program).unwrap();
        fs::set_permissions(self.path("guake2"), fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Whether the installer succeeded.
    fn install(&self, args: &[&str]) -> bool {
        // A cargo that only leaves a mark, in case the installer builds the source.
        let bin = self.path("bin");
        fs::create_dir_all(&bin).unwrap();
        let cargo = bin.join("cargo");
        fs::write(&cargo, format!("#!/bin/sh\ntouch '{}'\n", self.path("cargo-ran").display()))
            .unwrap();
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
        Command::new("sh")
            .arg(self.path("install.sh"))
            .args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .unwrap()
            .status
            .success()
    }

    fn installed(&self) -> PathBuf {
        self.path("home/.local/bin/guake2")
    }

    fn launcher(&self) -> PathBuf {
        self.path("home/.local/share/applications").join(DESKTOP_FILE)
    }

    fn autostart(&self) -> PathBuf {
        self.path("home/.config/autostart").join(DESKTOP_FILE)
    }
}

#[test]
fn installs_and_starts_at_login() {
    let release = Release::new();
    assert!(release.install(&[]));
    assert_eq!(fs::read_to_string(release.installed()).unwrap(), "old");
    let exec = format!("Exec=\"{}\"", release.installed().display());
    assert!(fs::read_to_string(release.launcher()).unwrap().contains(&exec));
    assert!(release.autostart().exists());
}

#[test]
fn update_replaces_the_program_only() {
    let release = Release::new();
    assert!(release.install(&[]));
    fs::remove_file(release.autostart()).unwrap();
    release.bundle("new");
    assert!(release.install(&["--update"]));
    assert_eq!(fs::read_to_string(release.installed()).unwrap(), "new");
    assert!(release.launcher().exists());
    assert!(!release.autostart().exists());
    assert_eq!(fs::read_dir(release.path("home/.local/bin")).unwrap().count(), 1);
}

#[test]
fn update_keeps_a_disabled_autostart_file() {
    let release = Release::new();
    assert!(release.install(&[]));
    let disabled = "[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n";
    fs::write(release.autostart(), disabled).unwrap();
    assert!(release.install(&["--update"]));
    assert_eq!(fs::read_to_string(release.autostart()).unwrap(), disabled);
}

#[test]
fn update_needs_a_bundled_program() {
    let release = Release::new();
    fs::remove_file(release.path("guake2")).unwrap();
    assert!(!release.install(&["--update"]));
    assert!(!release.path("cargo-ran").exists());
    assert!(!release.launcher().exists());
}
