#!/usr/bin/env python3
"""Generate src/palettes.rs from a Guake checkout: gen_palettes.py <checkout> > src/palettes.rs"""
import ast
import json
import pathlib
import sys

tree = ast.parse((pathlib.Path(sys.argv[1]) / "guake/palettes.py").read_text())
palettes = next(
    ast.literal_eval(n.value)
    for n in tree.body
    if isinstance(n, ast.Assign) and n.targets[0].id == "PALETTES"
)


def rgb(color):
    return "[" + ", ".join(f"0x{color[i:i + 2].lower()}" for i in (1, 5, 9)) + "]"


print("""// Generated from Guake by scripts/gen_palettes.py. Do not edit.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [[u8; 3]; 16],
    pub foreground: [u8; 3],
    pub background: [u8; 3],
}

pub fn get(name: &str) -> Option<Palette> {
    PALETTES.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

pub fn names() -> impl Iterator<Item = &'static str> {
    PALETTES.iter().map(|(n, _)| *n)
}

#[rustfmt::skip]
static PALETTES: &[(&str, Palette)] = &[""")
for name, value in palettes.items():
    c = [rgb(x) for x in value.split(":")]
    assert len(c) == 18, name
    print(f"    ({json.dumps(name)}, Palette {{ ansi: [{', '.join(c[:16])}], foreground: {c[16]}, background: {c[17]} }}),")
print("""];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_all_of_guakes_palettes() {
        assert_eq!(names().count(), 169);
        assert_eq!(get("Nope"), None);
    }

    #[test]
    fn tango_matches_guake() {
        let t = get("Tango").unwrap();
        assert_eq!(t.ansi[1], [0xcc, 0x00, 0x00]);
        assert_eq!(t.ansi[4], [0x34, 0x65, 0xa4]);
        assert_eq!((t.foreground, t.background), ([0xff; 3], [0x00; 3]));
    }
}""")
