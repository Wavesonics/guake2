use crate::palettes;
use crate::shortcut::{Bindings, Shortcut, default_bindings};
use serde::Deserialize;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;

/// Editors save in several steps; wait for them to finish.
const SAVE_TIME: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Percent of the usable screen width.
    pub width: u8,
    /// Percent of the usable screen height.
    pub height: u8,
    /// Background opacity in percent.
    pub opacity: u8,
    pub on_top: bool,
    pub hide_on_focus_loss: bool,
    pub start_fullscreen: bool,
    pub scrollback: usize,
    /// Defaults to `$SHELL`.
    pub shell: Option<String>,
    pub login_shell: bool,
    pub font: String,
    pub font_size: f32,
    pub palette: String,
    pub bold_is_bright: bool,
    pub copy_on_select: bool,
    /// Preferred show/hide key. GNOME owns the binding once the user accepts it.
    /// Empty for none.
    pub toggle: String,
    pub check_for_updates: bool,
    pub shortcuts: Bindings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            width: 100,
            height: 50,
            opacity: 90,
            on_top: true,
            hide_on_focus_loss: false,
            start_fullscreen: false,
            scrollback: 1000,
            shell: None,
            login_shell: false,
            font: "Monospace".into(),
            font_size: 10.0,
            palette: "Tango".into(),
            bold_is_bright: false,
            copy_on_select: false,
            toggle: "F12".into(),
            check_for_updates: true,
            shortcuts: default_bindings(),
        }
    }
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut shortcuts = default_bindings();
    shortcuts.append(&mut config.shortcuts);
    config.shortcuts = shortcuts;

    for (key, value, min) in
        [("width", config.width, 10), ("height", config.height, 10), ("opacity", config.opacity, 0)]
    {
        if !(min..=100).contains(&value) {
            return Err(format!("{key} must be between {min} and 100, not {value}"));
        }
    }
    if !(4.0..=72.0).contains(&config.font_size) {
        return Err(format!("font_size must be between 4 and 72, not {}", config.font_size));
    }
    if palettes::get(&config.palette).is_none() {
        return Err(format!("unknown palette \"{}\"", config.palette));
    }
    if !config.toggle.is_empty() {
        config.toggle.parse::<Shortcut>().map_err(|e| format!("toggle: {e}"))?;
    }
    Ok(config)
}

/// Reads the settings. A missing file means the defaults.
pub fn load(path: &Path) -> Result<Config, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    }
}

/// Stops watching when dropped.
pub struct Watcher {
    _watcher: notify::RecommendedWatcher,
}

/// Calls `on_change` with the new settings, from another thread, whenever the file is saved.
pub fn watch(
    path: &Path,
    on_change: impl Fn(Result<Config, String>) + Send + 'static,
) -> Result<Watcher, String> {
    // Watch folders, not the file: many editors save by replacing it.
    let mut files = vec![path.to_owned()];
    files.extend(path.canonicalize().ok().filter(|target| target != path));
    let folders: Vec<_> = files.iter().filter_map(|f| f.parent().map(Path::to_owned)).collect();

    let (tx, rx) = channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !event.kind.is_access()
            && event.paths.iter().any(|p| files.contains(p))
        {
            let _ = tx.send(());
        }
    })
    .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&folders[0]).map_err(|e| e.to_string())?;
    for folder in &folders {
        use notify::Watcher as _;
        watcher.watch(folder, notify::RecursiveMode::NonRecursive).map_err(|e| e.to_string())?;
    }

    let path = path.to_owned();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            while rx.recv_timeout(SAVE_TIME).is_ok() {}
            on_change(load(&path));
        }
    });
    Ok(Watcher { _watcher: watcher })
}

pub fn path() -> PathBuf {
    path_in(std::env::var_os("XDG_CONFIG_HOME"), std::env::var_os("HOME").unwrap_or_default())
}

fn path_in(xdg: Option<OsString>, home: OsString) -> PathBuf {
    let base = match xdg {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(home).join(".config"),
    };
    base.join("guake2/config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Action;

    #[test]
    fn update_checks_can_be_turned_off() {
        assert!(parse("").unwrap().check_for_updates);
        assert!(!parse("check_for_updates = false").unwrap().check_for_updates);
    }

    #[test]
    fn empty_file_gives_defaults() {
        let d = Config::default();
        assert_eq!(parse("").unwrap(), d);
        assert_eq!((d.width, d.height, d.opacity, d.scrollback), (100, 50, 90, 1000));
        assert_eq!(
            (d.palette.as_str(), d.font.as_str(), d.font_size, d.toggle.as_str()),
            ("Tango", "Monospace", 10.0, "F12")
        );
        assert!(d.on_top && !d.hide_on_focus_loss);
    }

    #[test]
    fn one_key_overrides_only_itself() {
        assert_eq!(parse("height = 70").unwrap(), Config { height: 70, ..Config::default() });
    }

    #[test]
    fn errors_name_the_bad_key_or_value() {
        for (text, needle) in [
            ("height = 0", "height"),
            ("width = 101", "width"),
            ("opacity = 101", "opacity"),
            ("font_size = 0.0", "font_size"),
            ("hieght = 70", "hieght"),
            ("palette = \"Nope\"", "Nope"),
            ("toggle = \"<Hyper>x\"", "toggle"),
            ("[shortcuts]\nnew-tab = [\"<Hyper>x\"]", "<Hyper>x"),
            ("[shortcuts]\nfly = [\"F1\"]", "fly"),
        ] {
            let err = parse(text).unwrap_err();
            assert!(err.contains(needle), "{text:?} gave {err:?}");
        }
    }

    #[test]
    fn overriding_a_shortcut_keeps_the_others() {
        let d = Config::default();
        let c = parse("[shortcuts]\nnew-tab = [\"<Control>n\"]\nquit = []").unwrap();
        assert_eq!(c.shortcuts[&Action::NewTab], vec!["<Control>n".parse().unwrap()]);
        assert!(c.shortcuts[&Action::Quit].is_empty());
        assert_eq!(c.shortcuts[&Action::CloseTab], d.shortcuts[&Action::CloseTab]);
    }

    #[test]
    fn path_follows_xdg() {
        assert_eq!(
            path_in(Some("/x".into()), "/home/u".into()),
            PathBuf::from("/x/guake2/config.toml")
        );
        assert_eq!(
            path_in(None, "/home/u".into()),
            PathBuf::from("/home/u/.config/guake2/config.toml")
        );
        assert_eq!(
            path_in(Some("".into()), "/home/u".into()),
            PathBuf::from("/home/u/.config/guake2/config.toml")
        );
    }

    #[test]
    fn the_toggle_key_can_be_turned_off() {
        assert_eq!(parse("toggle = \"\"").unwrap().toggle, "");
    }

    mod watching {
        use super::super::*;
        use std::fs;
        use std::sync::mpsc::{Receiver, channel};
        use std::time::Duration;

        type Reports = Receiver<Result<Config, String>>;

        fn start(path: &Path) -> (Watcher, Reports) {
            let (tx, rx) = channel();
            let send = move |result| drop(tx.send(result));
            (watch(path, send).unwrap(), rx)
        }

        fn next(rx: &Reports) -> Result<Config, String> {
            rx.recv_timeout(Duration::from_secs(2)).expect("a change is reported")
        }

        #[test]
        fn saving_in_place_and_by_rename_are_reported_once() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("guake2/config.toml");
            let (_watcher, rx) = start(&path);
            fs::write(&path, "height = 60").unwrap();
            assert_eq!(next(&rx).unwrap().height, 60);

            let new = path.with_extension("tmp");
            fs::write(&new, "height = 70").unwrap();
            fs::rename(&new, &path).unwrap();
            assert_eq!(next(&rx).unwrap().height, 70);
            assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        }

        #[test]
        fn removing_the_file_restores_the_defaults() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");
            assert_eq!(load(&path), Ok(Config::default()));
            fs::write(&path, "height = 60").unwrap();
            let (_watcher, rx) = start(&path);
            fs::remove_file(&path).unwrap();
            assert_eq!(next(&rx), Ok(Config::default()));
        }

        #[test]
        fn a_mistake_is_reported_with_its_line_and_can_be_fixed() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");
            let (_watcher, rx) = start(&path);
            fs::write(&path, "width = 80\nheight = = 60").unwrap();
            let error = next(&rx).unwrap_err();
            assert!(error.contains("line 2"), "{error}");
            fs::write(&path, "height = 60").unwrap();
            assert_eq!(next(&rx).unwrap().height, 60);
        }

        #[test]
        fn a_linked_file_is_followed() {
            let (dir, dotfiles) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let (path, target) = (dir.path().join("config.toml"), dotfiles.path().join("g.toml"));
            fs::write(&target, "").unwrap();
            std::os::unix::fs::symlink(&target, &path).unwrap();
            let (_watcher, rx) = start(&path);
            fs::write(&target, "height = 60").unwrap();
            assert_eq!(next(&rx).unwrap().height, 60);
        }
    }
}
