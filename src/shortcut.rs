use egui::{Event, Key};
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

/// Rewrites a valid shortcut in the syntax of the desktop's shortcut portal.
pub fn portal_trigger(shortcut: &str) -> String {
    let parts = shortcut.split(['<', '>']).filter(|p| !p.is_empty());
    let parts = parts.map(|part| match part.to_ascii_lowercase().as_str() {
        "control" | "ctrl" | "primary" => "CTRL",
        "shift" => "SHIFT",
        "alt" | "mod1" => "ALT",
        "super" | "mod4" => "LOGO",
        _ => part,
    });
    parts.collect::<Vec<_>>().join("+")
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

/// Finds shortcuts in the input, following Super, which egui only reports as a key.
#[derive(Debug, Default)]
pub struct Keys {
    logo: bool,
    skip_text: bool,
    held: Vec<Event>,
}

impl Keys {
    /// Removes the first shortcut from `events` and returns what it does. A shortcut can move the
    /// keyboard focus, which takes a frame, so the input after it is held for the next call.
    pub fn take_actions(&mut self, events: &mut Vec<Event>, bindings: &Bindings) -> Vec<Action> {
        let mut input = std::mem::take(&mut self.held);
        input.append(events);
        let mut input = input.into_iter();
        let mut actions = vec![];
        for event in input.by_ref() {
            let after_shortcut = std::mem::take(&mut self.skip_text);
            match &event {
                Event::Key { key: Key::SuperLeft | Key::SuperRight, pressed, .. } => {
                    self.logo = *pressed;
                }
                Event::WindowFocused(false) => self.logo = false,
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let mods = Mods { ctrl: m.ctrl, shift: m.shift, alt: m.alt, logo: self.logo };
                    if let Some(action) = find(bindings, mods, *key) {
                        actions.push(action);
                        self.skip_text = true;
                        break;
                    }
                }
                Event::Text(_) if after_shortcut => continue,
                _ => {}
            }
            events.push(event);
        }
        self.held = input.collect();
        actions
    }

    /// Whether input is held for the next frame.
    pub fn waiting(&self) -> bool {
        !self.held.is_empty()
    }
}

/// Restores Ctrl+C and Ctrl+X in text fields, since egui's own handling is off for the terminal's
/// sake. Removes Ctrl+V and returns whether it was there: egui must fetch the clipboard for it.
pub fn text_field_clipboard(events: &mut Vec<Event>) -> bool {
    let mut paste = false;
    events.retain_mut(|event| {
        if let Event::Key { key, pressed: true, modifiers, .. } = event
            && modifiers.command_only()
        {
            match key {
                Key::C => *event = Event::Copy,
                Key::X => *event = Event::Cut,
                Key::V => {
                    paste = true;
                    return false;
                }
                _ => {}
            }
        }
        true
    });
    paste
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
    Paste: ["<Control><Shift>v", "<Shift>Insert"],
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

    #[test]
    fn portal_triggers_use_its_own_syntax() {
        for (ours, portal) in [
            ("F12", "F12"),
            ("<Control><Shift>Page_Up", "CTRL+SHIFT+Page_Up"),
            ("<super><Alt>space", "LOGO+ALT+space"),
        ] {
            assert_eq!(portal_trigger(ours), portal);
        }
    }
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
    fn shift_insert_pastes() {
        let mods = Mods { shift: true, ..Mods::default() };
        assert_eq!(find(&default_bindings(), mods, Key::Insert), Some(Action::Paste));
    }

    #[test]
    fn defaults_do_not_conflict() {
        let all: Vec<_> = default_bindings().into_values().flatten().collect();
        for (i, s) in all.iter().enumerate() {
            assert!(!all[i + 1..].contains(s), "{s:?} is bound twice");
        }
    }

    fn key(key: Key, modifiers: egui::Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn bound_keys_are_taken_from_the_terminal() {
        let ctrl_shift = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        let mut keys = Keys::default();
        let mut events = vec![key(Key::T, ctrl_shift), key(Key::A, egui::Modifiers::CTRL)];
        assert_eq!(keys.take_actions(&mut events, &default_bindings()), [Action::NewTab]);
        assert_eq!(events, []);
        assert_eq!(keys.take_actions(&mut events, &default_bindings()), []);
        assert_eq!(events, [key(Key::A, egui::Modifiers::CTRL)]);
    }

    #[test]
    fn input_after_a_shortcut_waits_for_the_next_frame() {
        let ctrl_shift = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        let mut keys = Keys::default();
        let mut events = vec![
            Event::Text("a".into()),
            key(Key::ArrowLeft, ctrl_shift),
            Event::Text("b".into()),
            key(Key::ArrowUp, ctrl_shift),
            Event::Text("c".into()),
        ];
        let mut frame = |mut events: Vec<Event>| {
            let actions = keys.take_actions(&mut events, &default_bindings());
            (actions, events, keys.waiting())
        };
        let text = |t: &str| Event::Text(t.into());
        // Text directly after a shortcut is what its key would have typed.
        events.insert(2, text("<"));
        assert_eq!(frame(events), (vec![Action::FocusLeft], vec![text("a")], true));
        assert_eq!(frame(vec![]), (vec![Action::FocusUp], vec![text("b")], true));
        assert_eq!(frame(vec![text("d")]), (vec![], vec![text("d")], false));
    }

    #[test]
    fn super_shortcuts_do_not_type_their_letter() {
        let none = egui::Modifiers::NONE;
        let mut keys = Keys::default();
        keys.take_actions(&mut vec![key(Key::SuperLeft, none)], &default_bindings());
        let mut events = vec![key(Key::X, none), Event::Text("x".into())];
        assert_eq!(keys.take_actions(&mut events, &default_bindings()), [Action::ClosePane]);
        assert_eq!(events, []);
    }

    #[test]
    fn super_is_forgotten_when_the_window_loses_focus() {
        let none = egui::Modifiers::NONE;
        let mut keys = Keys::default();
        keys.take_actions(
            &mut vec![key(Key::SuperLeft, none), Event::WindowFocused(false)],
            &default_bindings(),
        );
        let mut events = vec![key(Key::X, none), Event::Text("x".into())];
        assert_eq!(keys.take_actions(&mut events, &default_bindings()), []);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn text_fields_keep_their_clipboard_keys() {
        let ctrl = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
        let mut events = vec![key(Key::C, ctrl), key(Key::X, ctrl), key(Key::V, ctrl)];
        assert!(text_field_clipboard(&mut events));
        assert_eq!(events, [Event::Copy, Event::Cut]);
        assert!(!text_field_clipboard(&mut events));
    }
}
