//! The panes of one tab.
use crate::config::Config;
use crate::layout::{Dir, Layout, Side};
use crate::pane::Pane;
use egui::{Color32, CursorIcon, Id, Rect, Sense};
use std::collections::BTreeMap;

const UNFOCUSED_SHADE: Color32 = Color32::from_black_alpha(60);
const DIVIDER_COLOR: Color32 = Color32::from_gray(70);
/// Extra points on each side of a divider that also grab it.
const GRAB: f32 = 2.0;

pub struct Tab {
    layout: Layout,
    panes: BTreeMap<u64, Pane>,
    focused: u64,
    area: Rect,
}

impl Tab {
    pub fn new((id, pane): (u64, Pane)) -> Self {
        Self {
            layout: Layout::new(id),
            panes: BTreeMap::from([(id, pane)]),
            focused: id,
            area: Rect::ZERO,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.panes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.panes.len()
    }

    pub fn focused(&self) -> u64 {
        self.focused
    }

    pub fn pane(&self) -> Option<&Pane> {
        self.panes.get(&self.focused)
    }

    pub fn pane_mut(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(&self.focused)
    }

    pub fn apply(&mut self, config: &Config) {
        self.panes.values_mut().for_each(|p| p.apply(config));
    }

    /// Splits the focused pane.
    pub fn split(&mut self, (id, pane): (u64, Pane), dir: Dir) {
        self.layout.split(self.focused, id, dir);
        self.panes.insert(id, pane);
        self.focused = id;
    }

    pub fn close(&mut self, id: u64) -> Option<Pane> {
        let pane = self.panes.remove(&id)?;
        if let Some(next) = self.layout.close(id)
            && self.focused == id
        {
            self.focused = next;
        }
        Some(pane)
    }

    /// Returns whether there was a pane on that side.
    pub fn focus_side(&mut self, side: Side) -> bool {
        let next = self.layout.neighbor(self.area, self.focused, side);
        self.focused = next.unwrap_or(self.focused);
        next.is_some()
    }

    /// Reads all shells. Returns whether any stopped early with more to read.
    pub fn pump(&mut self) -> bool {
        self.panes.values_mut().filter_map(|p| p.pump().then_some(())).count() > 0
    }

    pub fn exited(&mut self) -> Vec<u64> {
        self.panes.iter_mut().filter_map(|(id, p)| p.exited().then_some(*id)).collect()
    }

    /// Draws all panes. `focus` gives the keyboard to the focused one.
    pub fn show(&mut self, ui: &mut egui::Ui, focus: bool) {
        self.area = ui.available_rect_before_wrap();
        let mut focus = focus;
        for (id, rect) in self.layout.rects(self.area) {
            let Some(pane) = self.panes.get_mut(&id) else { continue };
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            let response = pane.show(&mut child, focus && id == self.focused);
            if response.is_pointer_button_down_on() && self.focused != id {
                self.focused = id;
                focus = false;
            }
            if id != self.focused {
                child.painter().rect_filled(rect, 0.0, UNFOCUSED_SHADE);
            }
        }
        for (i, divider) in self.layout.dividers(self.area).into_iter().enumerate() {
            ui.painter().rect_filled(divider.rect, 0.0, DIVIDER_COLOR);
            let id = Id::unique(("divider", i));
            let handle = ui.interact(divider.rect.expand(GRAB), id, Sense::drag());
            let cursor = match divider.dir {
                Dir::Vertical => CursorIcon::ResizeHorizontal,
                Dir::Horizontal => CursorIcon::ResizeVertical,
            };
            if let Some(pos) = handle.on_hover_cursor(cursor).interact_pointer_pos() {
                self.layout.set_ratio(&divider, divider.ratio_at(pos));
            }
        }
        ui.advance_cursor_after_rect(self.area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};

    fn pane(id: u64) -> (u64, Pane) {
        let config = Config { shell: Some("/bin/sh".into()), ..Default::default() };
        (id, Pane::spawn(id, &config, None, &egui::Context::default()).unwrap())
    }

    fn frame(ctx: &egui::Context, tab: &mut Tab, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| tab.show(ui, false)).textures_delta.clear();
    }

    fn press(pos: Pos2, pressed: bool) -> Vec<Event> {
        let button = PointerButton::Primary;
        let modifiers = Modifiers::NONE;
        vec![Event::PointerMoved(pos), Event::PointerButton { pos, button, pressed, modifiers }]
    }

    #[test]
    fn a_split_focuses_the_new_pane_and_closing_goes_back() {
        let mut tab = Tab::new(pane(20));
        tab.split(pane(21), Dir::Vertical);
        assert_eq!(tab.focused, 21);
        assert!(tab.close(21).is_some());
        assert_eq!(tab.focused, 20);
        assert!(!tab.is_empty());
        tab.close(20);
        assert!(tab.is_empty());
    }

    #[test]
    fn closing_another_pane_keeps_the_focus() {
        let mut tab = Tab::new(pane(22));
        tab.split(pane(23), Dir::Vertical);
        tab.close(22);
        assert_eq!(tab.focused, 23);
    }

    #[test]
    fn clicking_and_shortcuts_move_the_focus() {
        let ctx = egui::Context::default();
        let mut tab = Tab::new(pane(24));
        tab.split(pane(25), Dir::Vertical);
        frame(&ctx, &mut tab, vec![]);
        frame(&ctx, &mut tab, press(pos2(100.0, 100.0), true));
        frame(&ctx, &mut tab, press(pos2(100.0, 100.0), false));
        assert_eq!(tab.focused, 24);
        assert!(tab.focus_side(Side::Right));
        assert_eq!(tab.focused, 25);
        assert!(!tab.focus_side(Side::Right));
    }

    #[test]
    fn dragging_a_divider_resizes() {
        let ctx = egui::Context::default();
        let mut tab = Tab::new(pane(26));
        tab.split(pane(27), Dir::Vertical);
        frame(&ctx, &mut tab, vec![]);
        frame(&ctx, &mut tab, press(pos2(400.0, 200.0), true));
        frame(&ctx, &mut tab, vec![Event::PointerMoved(pos2(300.0, 200.0))]);
        frame(&ctx, &mut tab, vec![Event::PointerMoved(pos2(202.0, 200.0))]);
        frame(&ctx, &mut tab, press(pos2(202.0, 200.0), false));
        let width = tab.layout.rects(tab.area)[0].1.width();
        assert!((195.0..205.0).contains(&width), "{width}");
    }
}
