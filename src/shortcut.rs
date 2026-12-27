use egui::Key;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::str::FromStr;

pub type Bindings = BTreeMap<Action, Vec<Shortcut>>;

/// Held modifiers. egui's own type cannot express Super on Linux.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub logo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Shortcut {
    pub mods: Mods,
    pub key: Key,
}

impl TryFrom<String> for Shortcut {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl FromStr for Shortcut {
    type Err = String;

    /// Parses Guake's (GTK's) syntax, such as `<Control><Shift>Page_Up`.
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid shortcut \"{s}\"");
        let mut mods = Mods::default();
        let mut rest = s;
        while let Some(tail) = rest.strip_prefix('<') {
            let (name, tail) = tail.split_once('>').ok_or_else(bad)?;
            match name.to_ascii_lowercase().as_str() {
                "control" | "ctrl" | "primary" => mods.ctrl = true,
                "shift" => mods.shift = true,
                "alt" | "mod1" => mods.alt = true,
                "super" | "mod4" => mods.logo = true,
                _ => return Err(bad()),
            }
            rest = tail;
        }
        let key = parse_key(rest).ok_or_else(bad)?;
        Ok(Self { mods, key })
    }
}

fn parse_key(name: &str) -> Option<Key> {
    let name = match name {
        "Page_Up" => "PageUp",
        "Page_Down" => "PageDown",
        "Return" => "Enter",
        _ => name,
    };
    let mut chars = name.chars();
    let first = chars.next()?.to_uppercase();
    Key::from_name(&first.chain(chars).collect::<String>())
}

/// Symbols that need Shift on common layouts, so Shift cannot be required or refused.
fn is_shifted_symbol(key: Key) -> bool {
    matches!(
        key,
        Key::Plus
            | Key::Colon
            | Key::Pipe
            | Key::Questionmark
            | Key::Exclamationmark
            | Key::OpenCurlyBracket
            | Key::CloseCurlyBracket
    )
}

pub fn find(bindings: &Bindings, mods: Mods, key: Key) -> Option<Action> {
    let matches = |s: &Shortcut| {
        s.key == key
            && (s.mods == mods
                || is_shifted_symbol(key) && s.mods == Mods { shift: s.mods.shift, ..mods })
    };
    bindings.iter().find(|(_, all)| all.iter().any(matches)).map(|(action, _)| *action)
}

macro_rules! actions {
    ($($(#[$meta:meta])* $action:ident: [$($shortcut:literal),*],)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum Action { $($(#[$meta])* $action,)* }

        pub fn default_bindings() -> Bindings {
            BTreeMap::from([$((
                Action::$action,
                vec![$($shortcut.parse().expect("default shortcut is valid")),*],
            ),)*])
        }
    };
}

actions! {
    NewTab: ["<Control><Shift>t"],
    CloseTab: ["<Control><Shift>w"],
    PreviousTab: ["<Control>Page_Up", "<Control><Shift>Tab"],
    NextTab: ["<Control>Page_Down", "<Control>Tab"],
    MoveTabLeft: ["<Control><Shift>Page_Up"],
    MoveTabRight: ["<Control><Shift>Page_Down"],
    RenameTab: ["<Control><Shift>r"],
    #[serde(rename = "switch-tab-1")] SwitchTab1: ["<Control>F1"],
    #[serde(rename = "switch-tab-2")] SwitchTab2: ["<Control>F2"],
    #[serde(rename = "switch-tab-3")] SwitchTab3: ["<Control>F3"],
    #[serde(rename = "switch-tab-4")] SwitchTab4: ["<Control>F4"],
    #[serde(rename = "switch-tab-5")] SwitchTab5: ["<Control>F5"],
    #[serde(rename = "switch-tab-6")] SwitchTab6: ["<Control>F6"],
    #[serde(rename = "switch-tab-7")] SwitchTab7: ["<Control>F7"],
    #[serde(rename = "switch-tab-8")] SwitchTab8: ["<Control>F8"],
    #[serde(rename = "switch-tab-9")] SwitchTab9: ["<Control>F9"],
    #[serde(rename = "switch-tab-10")] SwitchTab10: ["<Control>F10"],
    SwitchTabLast: ["<Control>F12"],
    SplitVertical: ["<Super><Shift>comma"],
    SplitHorizontal: ["<Super>minus"],
    ClosePane: ["<Super>x"],
    FocusUp: ["<Control><Shift>Up"],
    FocusDown: ["<Control><Shift>Down"],
    FocusLeft: ["<Control><Shift>Left"],
    FocusRight: ["<Control><Shift>Right"],
    Copy: ["<Control><Shift>c"],
    Paste: ["<Control><Shift>v"],
    SelectAll: ["<Control><Shift>a"],
    Search: ["<Control><Shift>f"],
    ZoomIn: ["<Control>plus", "<Control>equal"],
    ZoomOut: ["<Control>minus"],
    IncreaseHeight: ["<Control>Down"],
    DecreaseHeight: ["<Control>Up"],
    IncreaseTransparency: ["<Control><Shift>b"],
    DecreaseTransparency: ["<Control><Shift>n"],
    Fullscreen: ["F11"],
    ToggleHideOnFocusLoss: ["<Control><Shift>F1"],
    Quit: ["<Control><Shift>q"],
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false, logo: false };
    const CTRL_SHIFT: Mods = Mods { ctrl: true, shift: true, alt: false, logo: false };

    #[test]
    fn parses_guake_syntax() {
        assert_eq!(
            "<Control><Shift>Page_Up".parse(),
            Ok(Shortcut { mods: CTRL_SHIFT, key: Key::PageUp })
        );
        assert_eq!("<Primary>plus".parse(), Ok(Shortcut { mods: CTRL, key: Key::Plus }));
        assert_eq!("F11".parse(), Ok(Shortcut { mods: Mods::default(), key: Key::F11 }));
        assert_eq!(
            "<Super><Alt>x".parse(),
            Ok(Shortcut { mods: Mods { alt: true, logo: true, ..Mods::default() }, key: Key::X })
        );
    }

    #[test]
    fn rejects_unknown_parts() {
        for bad in ["<Hyper>x", "<Control>", "", "<Control", "<Control>nokey"] {
            assert!(bad.parse::<Shortcut>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn finds_by_exact_modifiers() {
        let b = default_bindings();
        assert_eq!(find(&b, CTRL_SHIFT, Key::T), Some(Action::NewTab));
        assert_eq!(find(&b, CTRL, Key::T), None);
        assert_eq!(find(&b, CTRL, Key::F10), Some(Action::SwitchTab10));
        assert_eq!(
            find(&b, Mods { logo: true, ..Mods::default() }, Key::X),
            Some(Action::ClosePane)
        );
    }

    #[test]
    fn shift_is_optional_for_symbols_typed_with_it() {
        assert_eq!(find(&default_bindings(), CTRL_SHIFT, Key::Plus), Some(Action::ZoomIn));
        assert_eq!(find(&default_bindings(), CTRL_SHIFT, Key::Minus), None);
    }

    #[test]
    fn defaults_do_not_conflict() {
        let all: Vec<_> = default_bindings().into_values().flatten().collect();
        for (i, s) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(s), "{s:?} is bound twice");
        }
    }
}
