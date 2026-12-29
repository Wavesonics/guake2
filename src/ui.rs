//! The tab bar and messages. Each function draws and reports what the user did.
use crate::updater::Status;
use egui::text::{CCursor, CCursorRange};
use egui::{Align, Button, Id, Key, Label, Layout, ScrollArea, Sense, TextEdit};

/// Prepares egui for a terminal.
pub fn setup(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|options| {
        // egui would close the app on Ctrl+Q, and zoom itself on Ctrl+Shift+-.
        options.quit_shortcuts.clear();
        options.zoom_with_keyboard = false;
    });
}

const MAX_TAB_WIDTH: f32 = 220.0;
const MAX_UPDATE_WIDTH: f32 = 360.0;
const CLOSE: &str = "✕";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarEvent {
    New,
    Select(usize),
    Close(usize),
    Move { from: usize, to: usize },
    StartRename(usize),
    Rename(usize, String),
    CancelRename,
    Updater(UpdateEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    Update,
    Later,
    Dismiss,
    AskRestart,
    Restart,
    CancelRestart,
    OpenPage(String),
}

/// The open rename box.
#[derive(Debug)]
pub struct Rename {
    tab: usize,
    text: String,
    focused: bool,
}

impl Rename {
    pub fn new(tab: usize, label: &str) -> Self {
        Self { tab, text: label.into(), focused: false }
    }
}

fn tab_id(index: usize) -> Id {
    Id::unique(("tab", index))
}

fn new_tab_id() -> Id {
    Id::unique("new tab")
}

fn update_button_id(label: &str) -> Id {
    Id::unique(("update", label))
}

/// `shells` is how many a restart would close.
pub fn tab_bar(
    ui: &mut egui::Ui,
    labels: &[String],
    current: usize,
    rename: &mut Option<Rename>,
    status: &Status,
    shells: usize,
) -> Option<BarEvent> {
    let mut event = None;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let plus = ui.push_id("plus", |ui| ui.add(Button::new("+").sense(Sense::hover()))).inner;
        if ui.interact(plus.rect, new_tab_id(), Sense::click()).on_hover_text("New tab").clicked() {
            event = Some(BarEvent::New);
        }
        event = update_status(ui, status, shells).map(BarEvent::Updater).or(event.take());
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ScrollArea::horizontal().show(ui, |ui| {
                let mut tabs = vec![];
                for (i, label) in labels.iter().enumerate() {
                    if rename.as_ref().is_some_and(|r| r.tab == i) {
                        event = rename_box(ui, rename).or(event.take());
                        continue;
                    }
                    let tab = ui
                        .scope(|ui| {
                            ui.set_max_width(MAX_TAB_WIDTH);
                            let button = Button::selectable(i == current, label.as_str());
                            ui.add(button.truncate().sense(Sense::hover()))
                        })
                        .inner;
                    let tab = ui.interact(tab.rect, tab_id(i), Sense::click_and_drag());
                    if tab.double_clicked() {
                        event = Some(BarEvent::StartRename(i));
                    } else if tab.clicked() {
                        event = Some(BarEvent::Select(i));
                    } else if tab.middle_clicked() {
                        event = Some(BarEvent::Close(i));
                    }
                    tabs.push((i, tab));
                }
                let pointer = ui.input(|input| input.pointer.latest_pos());
                if let Some((from, _)) = tabs.iter().find(|(_, t)| t.drag_stopped())
                    && let Some(x) = pointer.map(|p| p.x)
                    && let Some((to, _)) = tabs.iter().find(|(_, t)| t.rect.x_range().contains(x))
                    && from != to
                {
                    event = Some(BarEvent::Move { from: *from, to: *to });
                }
            });
        });
    });
    event
}

/// Drawn from right to left.
fn update_status(ui: &mut egui::Ui, status: &Status, shells: usize) -> Option<UpdateEvent> {
    let text = update_text(status, shells)?;
    let buttons = match status {
        Status::Idle | Status::Checking | Status::Installing(_) => vec![],
        Status::UpToDate | Status::Unsupported => vec![(CLOSE, UpdateEvent::Dismiss)],
        Status::Available(_) => {
            vec![("Later", UpdateEvent::Later), ("Update", UpdateEvent::Update)]
        }
        Status::Installed => {
            vec![(CLOSE, UpdateEvent::Dismiss), ("Restart now", UpdateEvent::AskRestart)]
        }
        Status::ConfirmRestart => {
            vec![("Cancel", UpdateEvent::CancelRestart), ("Restart", UpdateEvent::Restart)]
        }
        Status::Failed { page_url, .. } => vec![
            (CLOSE, UpdateEvent::Dismiss),
            ("Open page", UpdateEvent::OpenPage(page_url.clone())),
        ],
    };
    let mut event = None;
    for (label, result) in buttons {
        let button = ui.push_id(label, |ui| ui.add(Button::new(label).sense(Sense::hover()))).inner;
        if ui.interact(button.rect, update_button_id(label), Sense::click()).clicked() {
            event = Some(result);
        }
    }
    ui.scope(|ui| {
        ui.set_max_width(MAX_UPDATE_WIDTH);
        // Shows the whole text on hover when it does not fit.
        ui.add(Label::new(text).truncate());
    });
    event
}

fn update_text(status: &Status, shells: usize) -> Option<String> {
    Some(match status {
        Status::Idle => return None,
        Status::Checking => "Checking for updates...".into(),
        Status::UpToDate => "guake2 is up to date".into(),
        Status::Unsupported => "This copy was not installed from a release".into(),
        Status::Available(release) => format!("guake2 {} is available", release.version),
        Status::Installing(release) => format!("Installing guake2 {}...", release.version),
        Status::Installed => "Updated, takes effect next start".into(),
        Status::ConfirmRestart if shells == 1 => "Restart and close 1 shell?".into(),
        Status::ConfirmRestart => format!("Restart and close {shells} shells?"),
        Status::Failed { error, .. } => error.clone(),
    })
}

fn rename_box(ui: &mut egui::Ui, rename: &mut Option<Rename>) -> Option<BarEvent> {
    let state = rename.as_mut()?;
    let mut output = TextEdit::singleline(&mut state.text).desired_width(MAX_TAB_WIDTH).show(ui);
    if !state.focused {
        state.focused = true;
        output.response.request_focus();
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(state.text.chars().count()));
        output.state.cursor.set_char_range(Some(all));
        output.state.store(ui.ctx(), output.response.id);
        return None;
    }
    if !output.response.lost_focus() {
        return None;
    }
    let Rename { tab, text, .. } = rename.take()?;
    Some(if ui.input(|i| i.key_pressed(Key::Enter)) {
        BarEvent::Rename(tab, text)
    } else {
        BarEvent::CancelRename
    })
}

/// Shows a message over the terminal. Returns true once the user closes it.
pub fn notice(ctx: &egui::Context, text: &str) -> bool {
    egui::Area::new(Id::unique("notice"))
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .show(ui, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(text);
                    ui.button("Close").clicked()
                })
                .inner
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::Release;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};

    #[test]
    fn egui_takes_no_keys_for_itself() {
        let ctx = egui::Context::default();
        setup(&ctx);
        for (key, modifiers) in [
            (Key::Q, Modifiers::CTRL),
            (Key::Minus, Modifiers::CTRL | Modifiers::SHIFT),
            (Key::Plus, Modifiers::CTRL),
            (Key::Num0, Modifiers::CTRL),
        ] {
            let modifiers = modifiers | Modifiers::COMMAND;
            let press =
                Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            let events = vec![Event::ModifiersChanged(modifiers), press];
            let mut output = ctx.run_ui(RawInput { events, ..Default::default() }, |_| {});
            output.textures_delta.clear();
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(!commands.contains(&egui::ViewportCommand::Close), "{key:?} closes the app");
            ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
            assert_eq!(ctx.zoom_factor(), 1.0, "{key:?} zooms");
        }
    }

    struct Bar {
        ctx: egui::Context,
        labels: Vec<String>,
        rename: Option<Rename>,
        status: Status,
    }

    impl Bar {
        fn new(labels: &[&str]) -> Self {
            let labels = labels.iter().map(|s| s.to_string()).collect();
            Self::with_status(labels, Status::Idle)
        }

        fn with_status(labels: Vec<String>, status: Status) -> Self {
            let mut bar = Self { ctx: egui::Context::default(), labels, rename: None, status };
            bar.frame(vec![]);
            bar.frame(vec![]);
            bar
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<BarEvent> {
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 30.0))),
                events,
                ..Default::default()
            };
            let mut event = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                event = tab_bar(ui, &self.labels, 0, &mut self.rename, &self.status, 3);
            });
            output.textures_delta.clear();
            event
        }

        fn center(&self, tab: usize) -> Pos2 {
            self.ctx.read_response(tab_id(tab)).unwrap().rect.center()
        }

        fn click_update(&mut self, label: &str) -> Option<BarEvent> {
            let button = self.ctx.read_response(update_button_id(label)).unwrap().rect.center();
            self.click(button, PointerButton::Primary)
        }

        fn button(&mut self, pos: Pos2, button: PointerButton, pressed: bool) -> Option<BarEvent> {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE },
            ])
        }

        fn click(&mut self, pos: Pos2, button: PointerButton) -> Option<BarEvent> {
            self.button(pos, button, true);
            self.button(pos, button, false)
        }

        fn key(&mut self, key: Key) -> Option<BarEvent> {
            let modifiers = Modifiers::NONE;
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }])
        }
    }

    #[test]
    fn clicks_select_and_middle_clicks_close() {
        let mut bar = Bar::new(&["one", "two"]);
        let two = bar.center(1);
        assert_eq!(bar.click(two, PointerButton::Primary), Some(BarEvent::Select(1)));
        assert_eq!(bar.click(two, PointerButton::Middle), Some(BarEvent::Close(1)));
    }

    #[test]
    fn plus_opens_a_tab() {
        let mut bar = Bar::new(&["one"]);
        let plus = bar.ctx.read_response(new_tab_id()).unwrap().rect.center();
        assert_eq!(bar.click(plus, PointerButton::Primary), Some(BarEvent::New));
    }

    fn release() -> Release {
        Release {
            version: "9.9.9".into(),
            url: String::new(),
            sha256: String::new(),
            page_url: "https://example.com".into(),
        }
    }

    fn updater(event: UpdateEvent) -> Option<BarEvent> {
        Some(BarEvent::Updater(event))
    }

    #[test]
    fn an_offer_can_be_taken_or_put_off() {
        let mut bar = Bar::with_status(vec!["one".into()], Status::Available(release()));
        assert_eq!(bar.click_update("Update"), updater(UpdateEvent::Update));
        assert_eq!(bar.click_update("Later"), updater(UpdateEvent::Later));
    }

    #[test]
    fn restarting_asks_first() {
        let mut bar = Bar::with_status(vec!["one".into()], Status::Installed);
        assert_eq!(bar.click_update("Restart now"), updater(UpdateEvent::AskRestart));
        assert_eq!(bar.click_update(CLOSE), updater(UpdateEvent::Dismiss));
        bar.status = Status::ConfirmRestart;
        bar.frame(vec![]);
        bar.frame(vec![]);
        assert_eq!(bar.click_update("Restart"), updater(UpdateEvent::Restart));
        assert_eq!(bar.click_update("Cancel"), updater(UpdateEvent::CancelRestart));
    }

    #[test]
    fn a_failure_links_to_the_release_page() {
        let failed =
            Status::Failed { error: "boom ".repeat(100), page_url: "https://example.com".into() };
        let mut bar = Bar::with_status(vec!["one".into()], failed);
        let page = UpdateEvent::OpenPage("https://example.com".into());
        assert_eq!(bar.click_update("Open page"), updater(page));
        assert_eq!(bar.click_update(CLOSE), updater(UpdateEvent::Dismiss));
    }

    #[test]
    fn update_messages() {
        assert_eq!(update_text(&Status::Idle, 1), None);
        let text = |status, shells| update_text(&status, shells).unwrap();
        assert_eq!(text(Status::Available(release()), 1), "guake2 9.9.9 is available");
        assert_eq!(text(Status::Installing(release()), 1), "Installing guake2 9.9.9...");
        assert_eq!(text(Status::Installed, 1), "Updated, takes effect next start");
        assert_eq!(text(Status::ConfirmRestart, 1), "Restart and close 1 shell?");
        assert_eq!(text(Status::ConfirmRestart, 3), "Restart and close 3 shells?");
        assert_eq!(text(Status::UpToDate, 1), "guake2 is up to date");
    }

    #[test]
    fn tabs_still_work_beside_an_offer() {
        let labels = vec!["one".into(), "two".into()];
        let mut bar = Bar::with_status(labels, Status::Available(release()));
        let two = bar.center(1);
        assert_eq!(bar.click(two, PointerButton::Primary), Some(BarEvent::Select(1)));
        let plus = bar.ctx.read_response(new_tab_id()).unwrap().rect.center();
        assert_eq!(bar.click(plus, PointerButton::Primary), Some(BarEvent::New));
    }

    #[test]
    fn dragging_moves_a_tab() {
        let mut bar = Bar::new(&["one", "two", "three"]);
        let (from, to) = (bar.center(0), bar.center(2));
        bar.button(from, PointerButton::Primary, true);
        bar.frame(vec![Event::PointerMoved(from + vec2(20.0, 0.0))]);
        bar.frame(vec![Event::PointerMoved(to)]);
        let event = bar.button(to, PointerButton::Primary, false);
        assert_eq!(event, Some(BarEvent::Move { from: 0, to: 2 }));
    }

    #[test]
    fn enter_saves_a_new_name() {
        let mut bar = Bar::new(&["one"]);
        bar.rename = Some(Rename::new(0, "one"));
        bar.frame(vec![]);
        // The old name starts out selected, so typing replaces it.
        bar.frame(vec![Event::Text("build".into())]);
        assert_eq!(bar.key(Key::Enter), Some(BarEvent::Rename(0, "build".into())));
        assert!(bar.rename.is_none());
    }

    #[test]
    fn escape_and_clicking_away_cancel_a_rename() {
        let mut bar = Bar::new(&["one"]);
        bar.rename = Some(Rename::new(0, "one"));
        bar.frame(vec![]);
        bar.frame(vec![Event::Text("build".into())]);
        assert_eq!(bar.key(Key::Escape), Some(BarEvent::CancelRename));
        assert!(bar.rename.is_none());

        bar.rename = Some(Rename::new(0, "one"));
        bar.frame(vec![]);
        bar.click(pos2(600.0, 15.0), PointerButton::Primary);
        bar.frame(vec![]);
        assert!(bar.rename.is_none());
    }
}
