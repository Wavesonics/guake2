use crate::palettes;
use crate::shortcut::{Bindings, Shortcut, default_bindings};
use serde::Deserialize;
use std::ffi::OsString;
use std::path::PathBuf;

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
    pub toggle: String,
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
    config.toggle.parse::<Shortcut>().map_err(|e| format!("toggle: {e}"))?;
    Ok(config)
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
}
