//! Loads the terminal font from the system.
use egui::{FontData, FontDefinitions, FontFamily};
use fontdb::{Database, Family, Query, Weight};
use std::process::Command;
use std::sync::Arc;

const NAME: &str = "terminal";
const BOLD: &str = "terminal bold";

/// The family `egui_xterm` uses for bold text, if it exists.
fn bold_family() -> FontFamily {
    FontFamily::Name("monospace_bold".into())
}

/// egui's fonts with `name` first for monospaced text, or `None` if it is not installed.
/// `Monospace` is the desktop's default.
pub fn load(name: &str) -> Option<FontDefinitions> {
    let mut db = Database::new();
    db.load_system_fonts();
    let default;
    let family = if name.eq_ignore_ascii_case("monospace") {
        default = default_family()?;
        &default
    } else {
        name
    };
    let find = |weight| {
        let families = &[Family::Name(family)];
        let id = db.query(&Query { families, weight, ..Default::default() })?;
        let data = db.with_face_data(id, |bytes, index| FontData {
            index,
            ..FontData::from_owned(bytes.to_vec())
        })?;
        Some((id, Arc::new(data)))
    };
    let (regular_id, regular) = find(Weight::NORMAL)?;

    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(NAME.into(), regular);
    let monospace = fonts.families.entry(FontFamily::Monospace).or_default();
    monospace.insert(0, NAME.into());
    let mut bold_fonts = monospace.clone();
    if let Some((id, bold)) = find(Weight::BOLD)
        && id != regular_id
    {
        fonts.font_data.insert(BOLD.into(), bold);
        bold_fonts.insert(0, BOLD.into());
        fonts.families.insert(bold_family(), bold_fonts);
    }
    Some(fonts)
}

/// Asks fontconfig, because fontdb can pick a preferred family that is not installed.
fn default_family() -> Option<String> {
    let output =
        Command::new("fc-match").args(["-f", "%{family[0]}", "monospace"]).output().ok()?;
    String::from_utf8(output.stdout).ok().filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_font_is_found_and_monospaced() {
        let fonts = load("Monospace").unwrap();
        let first = &fonts.families[&egui::FontFamily::Monospace][0];
        assert_eq!(first, NAME);
        assert!(fonts.families[&bold_family()].len() > 1);
        assert_ne!(fonts.font_data[NAME], fonts.font_data[BOLD]);
    }

    #[test]
    fn a_missing_font_is_reported() {
        assert!(load("No Such Font 123").is_none());
    }
}
