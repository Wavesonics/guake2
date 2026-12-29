use crate::adjust;
use crate::config::{self, Config, Watcher};
use crate::font;
use crate::layout::{Dir, Side};
use crate::pane::Pane;
use crate::placement::{self, Rect};
use crate::remote::{Command, Remote};
use crate::shortcut::{Action, Keys, text_field_clipboard};
use crate::tab::Tab;
use crate::tabs::Tabs;
use crate::ui::{self, BarEvent, Rename, UpdateEvent};
use crate::update;
use crate::updater::Updater;
use crate::visibility::{Change, Visibility};
use crate::x11;
use eframe::egui::{self, ViewportCommand, WindowLevel, pos2, vec2};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// GNOME places a window itself when it is mapped, and ignores moves that do not fit the old
/// size, so geometry is sent again on these frames.
const SETTLE_FRAMES: u8 = 3;
/// GNOME maximizes a window that nearly fills the screen when it appears, which overrides its size
/// and loses keyboard focus. Larger ones appear at this height and grow on the next frame.
const SHOW_HEIGHT: u8 = 75;
/// A shell that ends sooner than this is broken, and starting it again would loop.
const BROKEN_SHELL: Duration = Duration::from_millis(500);

pub struct App {
    config: Config,
    commands: Receiver<Command>,
    visibility: Visibility,
    fullscreen: bool,
    /// Usable area of the monitor the window is shown on.
    work_area: Option<Rect>,
    settle: u8,
    had_focus: bool,
    tabs: Tabs<Tab>,
    next_pane: u64,
    rename: Option<Rename>,
    notice: Option<String>,
    /// Shown until the settings file is saved without mistakes.
    settings_error: Option<String>,
    saved_settings: Receiver<Result<Config, String>>,
    /// Give the terminal keyboard focus on the next frame.
    focus_terminal: bool,
    keys: Keys,
    actions: Vec<Action>,
    updater: Updater,
    /// Quit when the running install ends.
    closing: bool,
    /// Tells `main` to start guake2 again after it quits.
    restart: Rc<Cell<bool>>,
    /// Serves D-Bus until dropped.
    remote: Remote,
    _watcher: Option<Watcher>,
}

impl App {
    pub fn new(
        commands: Receiver<Command>,
        remote: Remote,
        restart: Rc<Cell<bool>>,
        ctx: &egui::Context,
    ) -> Self {
        ui::setup(ctx);
        let path = config::path();
        let (tx, saved_settings) = channel();
        let wake = ctx.clone();
        let watcher = config::watch(&path, move |result| {
            let _ = tx.send(result);
            wake.request_repaint();
        });
        let (config, settings_error) = match config::load(&path) {
            Ok(config) => (config, None),
            Err(e) => (Config::default(), Some(settings_message(&e))),
        };
        let wake = ctx.clone();
        let updater = Updater::new(
            update::state_path(),
            update::supported(),
            config.check_for_updates,
            move || wake.request_repaint(),
        );
        updater.start();
        let mut app = Self {
            updater,
            closing: false,
            restart,
            tabs: Tabs::default(),
            next_pane: 0,
            rename: None,
            notice: watcher.as_ref().err().map(|e| format!("Settings will not reload: {e}")),
            settings_error,
            saved_settings,
            focus_terminal: false,
            keys: Keys::default(),
            actions: vec![],
            visibility: Visibility::new(config.hide_on_focus_loss),
            fullscreen: config.start_fullscreen,
            work_area: None,
            settle: 0,
            had_focus: false,
            commands,
            config,
            remote,
            _watcher: watcher.ok(),
        };
        app.load_font(ctx);
        if !app.config.toggle.is_empty() {
            app.remote.bind_toggle(&app.config.toggle);
        }
        app.open_tab(ctx);
        app
    }

    fn load_font(&mut self, ctx: &egui::Context) {
        match font::load(&self.config.font) {
            Some(fonts) => ctx.set_fonts(fonts),
            None => {
                ctx.set_fonts(egui::FontDefinitions::default());
                self.notice = Some(format!("Font \"{}\" was not found.", self.config.font));
            }
        }
    }

    fn settings_saved(&mut self, ctx: &egui::Context, result: Result<Config, String>) {
        let config = match result {
            Ok(config) => config,
            Err(e) => {
                self.settings_error = Some(settings_message(&e));
                return;
            }
        };
        self.settings_error = None;
        let old = std::mem::replace(&mut self.config, config);
        if self.config.font != old.font {
            self.load_font(ctx);
        }
        self.visibility.set_hide_on_focus_loss(self.config.hide_on_focus_loss);
        self.apply_to_panes();
        self.settle = SETTLE_FRAMES;
        ctx.request_repaint();
    }

    /// Starts a shell in the current one's directory, or shows why it cannot.
    fn spawn(&mut self, ctx: &egui::Context) -> Option<(u64, Pane)> {
        let cwd = self.tabs.current_mut().and_then(|t| t.pane()?.cwd());
        let id = self.next_pane;
        self.next_pane += 1;
        self.focus_terminal = true;
        match Pane::spawn(id, &self.config, cwd.as_deref(), ctx) {
            Ok(pane) => Some((id, pane)),
            Err(e) => {
                self.notice = Some(e);
                None
            }
        }
    }

    fn open_tab(&mut self, ctx: &egui::Context) {
        if let Some(pane) = self.spawn(ctx) {
            self.tabs.open(Tab::new(pane));
        }
    }

    fn split(&mut self, ctx: &egui::Context, dir: Dir) {
        if self.tabs.is_empty() {
            return;
        }
        if let Some(pane) = self.spawn(ctx)
            && let Some(tab) = self.tabs.current_mut()
        {
            tab.split(pane, dir);
        }
    }

    fn close_pane(&mut self, ctx: &egui::Context, index: usize, pane: u64) {
        let Some(tab) = self.tabs.iter_mut().nth(index) else { return };
        let broken = tab.close(pane).is_some_and(|p| p.age() < BROKEN_SHELL);
        self.focus_terminal = true;
        if tab.is_empty() {
            self.close_tab(index);
            if self.tabs.is_empty() && broken {
                self.notice = Some("The shell ended as soon as it started.".into());
            } else {
                self.replace_last_tab(ctx);
            }
        }
    }

    fn close_tab(&mut self, index: usize) {
        self.tabs.close(index);
        self.rename = None;
        self.focus_terminal = true;
    }

    /// Hides once all tabs are closed, with a new one ready for next time.
    fn replace_last_tab(&mut self, ctx: &egui::Context) {
        if self.tabs.is_empty() {
            self.open_tab(ctx);
            let change = self.visibility.hide();
            self.apply(ctx, change);
        }
    }

    fn select_tab(&mut self, index: usize) {
        self.tabs.select(index);
        self.focus_terminal = true;
    }

    fn zoom(&mut self, direction: i8) {
        self.config.font_size = adjust::zoom(self.config.font_size, direction);
        self.apply_to_panes();
    }

    fn change_opacity(&mut self, direction: i8) {
        self.config.opacity = adjust::opacity(self.config.opacity, direction);
        self.apply_to_panes();
    }

    fn change_height(&mut self, ctx: &egui::Context, direction: i8) {
        self.config.height = adjust::height(self.config.height, direction);
        self.place(ctx, self.fullscreen, 100);
    }

    fn apply_to_panes(&mut self) {
        self.tabs.iter_mut().for_each(|t| t.apply(&self.config));
    }

    fn focus_side(&mut self, side: Side) {
        if self.tabs.current_mut().is_some_and(|t| t.focus_side(side)) {
            self.focus_terminal = true;
        }
    }

    fn start_rename(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.rename = Some(Rename::new(index, &self.tabs.label(index)));
        }
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        let current = self.tabs.current();
        match action {
            Action::NewTab => self.open_tab(ctx),
            Action::CloseTab if !self.tabs.is_empty() => {
                self.close_tab(current);
                self.replace_last_tab(ctx);
            }
            Action::SplitVertical => self.split(ctx, Dir::Vertical),
            Action::SplitHorizontal => self.split(ctx, Dir::Horizontal),
            Action::ClosePane => {
                if let Some(pane) = self.tabs.current_mut().map(|t| t.focused()) {
                    self.close_pane(ctx, current, pane);
                }
            }
            Action::FocusUp => self.focus_side(Side::Up),
            Action::FocusDown => self.focus_side(Side::Down),
            Action::FocusLeft => self.focus_side(Side::Left),
            Action::FocusRight => self.focus_side(Side::Right),
            Action::PreviousTab => self.tabs.previous(),
            Action::NextTab => self.tabs.next(),
            Action::MoveTabLeft => self.tabs.move_by(-1),
            Action::MoveTabRight => self.tabs.move_by(1),
            Action::RenameTab => self.start_rename(current),
            Action::SwitchTab1 => self.select_tab(0),
            Action::SwitchTab2 => self.select_tab(1),
            Action::SwitchTab3 => self.select_tab(2),
            Action::SwitchTab4 => self.select_tab(3),
            Action::SwitchTab5 => self.select_tab(4),
            Action::SwitchTab6 => self.select_tab(5),
            Action::SwitchTab7 => self.select_tab(6),
            Action::SwitchTab8 => self.select_tab(7),
            Action::SwitchTab9 => self.select_tab(8),
            Action::SwitchTab10 => self.select_tab(9),
            Action::SwitchTabLast => self.select_tab(self.tabs.len().saturating_sub(1)),
            Action::ZoomIn => self.zoom(1),
            Action::ZoomOut => self.zoom(-1),
            Action::IncreaseHeight => self.change_height(ctx, 1),
            Action::DecreaseHeight => self.change_height(ctx, -1),
            Action::IncreaseTransparency => self.change_opacity(-1),
            Action::DecreaseTransparency => self.change_opacity(1),
            Action::ToggleHideOnFocusLoss => {
                let on = !self.config.hide_on_focus_loss;
                self.config.hide_on_focus_loss = on;
                self.visibility.set_hide_on_focus_loss(on);
                let state = if on { "on" } else { "off" };
                self.notice = Some(format!("Hiding when the window loses focus is {state}."));
            }
            Action::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                self.settle = SETTLE_FRAMES;
            }
            Action::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {
                let Some(pane) = self.tabs.current_mut().and_then(Tab::pane_mut) else { return };
                match action {
                    Action::Copy => pane.copy(ctx),
                    Action::Paste => pane.paste(ctx),
                    Action::SelectAll => pane.select_all(),
                    Action::Search => pane.open_search(),
                    _ => {}
                }
            }
        }
        if self.tabs.current() != current {
            self.focus_terminal = true;
        }
    }

    fn bar_event(&mut self, ctx: &egui::Context, event: BarEvent) {
        self.focus_terminal = true;
        match event {
            BarEvent::New => self.open_tab(ctx),
            BarEvent::Select(i) => self.select_tab(i),
            BarEvent::Close(i) => {
                self.close_tab(i);
                self.replace_last_tab(ctx);
            }
            BarEvent::Move { from, to } => self.tabs.move_to(from, to),
            BarEvent::StartRename(i) => self.start_rename(i),
            BarEvent::Rename(i, name) => self.tabs.rename(i, &name),
            BarEvent::CancelRename => {}
            BarEvent::Updater(event) => self.update_event(ctx, event),
        }
    }

    fn update_event(&mut self, ctx: &egui::Context, event: UpdateEvent) {
        match event {
            UpdateEvent::Update => self.updater.update(),
            UpdateEvent::Later => self.updater.later(),
            UpdateEvent::Dismiss => self.updater.dismiss(),
            UpdateEvent::AskRestart => self.updater.ask_restart(Instant::now()),
            UpdateEvent::CancelRestart => self.updater.cancel_restart(),
            UpdateEvent::Restart => {
                if self.updater.confirm_restart(Instant::now()) {
                    self.restart.set(true);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            UpdateEvent::OpenPage(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        }
    }

    /// Puts off quitting, however it was asked for, until a running install ends.
    fn finish_update_before_closing(&mut self, ctx: &egui::Context) {
        if self.updater.installing() {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.closing = true;
                let change = self.visibility.hide();
                self.apply(ctx, change);
            }
        } else if std::mem::take(&mut self.closing) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Reads shells that are not on screen, and closes the tabs of those that ended.
    fn update_panes(&mut self, ctx: &egui::Context) {
        let shown = self.visibility.visible().then_some(self.tabs.current());
        let mut titles = vec![];
        let mut exited = vec![];
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if shown != Some(i) && tab.pump() {
                ctx.request_repaint();
            }
            titles.push(tab.pane().map_or("", Pane::title).to_owned());
            exited.extend(tab.exited().into_iter().map(|pane| (i, pane)));
        }
        for (i, title) in titles.iter().enumerate() {
            self.tabs.set_title(i, title);
        }
        for (i, pane) in exited.into_iter().rev() {
            self.close_pane(ctx, i, pane);
        }
    }

    fn command(&mut self, ctx: &egui::Context, command: Command) {
        let change = match command {
            Command::Toggle => self.visibility.toggle(Instant::now()),
            Command::Show => self.visibility.show(),
            Command::Hide => self.visibility.hide(),
            Command::CheckForUpdates => {
                self.updater.check_now();
                self.visibility.show()
            }
            Command::Quit => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                None
            }
            Command::Notice(text) => {
                self.notice = Some(text);
                None
            }
        };
        self.apply(ctx, change);
    }

    fn apply(&mut self, ctx: &egui::Context, change: Option<Change>) {
        match change {
            Some(Change::Show) => {
                self.closing = false;
                if self.tabs.is_empty() {
                    self.open_tab(ctx);
                }
                match x11::target_work_area() {
                    Ok(area) => self.work_area = Some(area),
                    Err(e) => self.notice = Some(e),
                }
                self.place(ctx, false, SHOW_HEIGHT);
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                x11::silence_hotkey();
                self.settle = SETTLE_FRAMES;
                self.focus_terminal = true;
            }
            Some(Change::Hide) => {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            None => {}
        }
    }

    fn place(&mut self, ctx: &egui::Context, fullscreen: bool, max_height: u8) {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(fullscreen));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.config.on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        }));
        if fullscreen {
            return;
        }
        let Some(work) = self.work_area else { return };
        let r = placement::window(work, self.config.width, self.config.height.min(max_height));
        let scale = ctx.pixels_per_point();
        let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(x / scale, y / scale)));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w / scale, h / scale)));
    }

    fn watch_focus(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused != self.had_focus {
            self.had_focus = focused;
            self.visibility.focus(focused, Instant::now());
        }
        let change = self.visibility.tick(Instant::now());
        self.apply(ctx, change);
        if self.visibility.pending() {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
    }
}

fn settings_message(error: &str) -> String {
    format!("Mistake in {}:\n{error}", config::path().display())
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(command) = self.commands.try_recv() {
            self.command(ctx, command);
        }
        while let Ok(result) = self.saved_settings.try_recv() {
            self.settings_saved(ctx, result);
        }
        for action in std::mem::take(&mut self.actions) {
            self.act(ctx, action);
        }
        self.updater.poll(self.config.check_for_updates);
        self.finish_update_before_closing(ctx);
        self.watch_focus(ctx);
        self.update_panes(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.actions = self.keys.take_actions(&mut input.events, &self.config.shortcuts);
        if self.keys.waiting() {
            ctx.request_repaint();
        }
        if ctx.text_edit_focused() && text_field_clipboard(&mut input.events) {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.visibility.visible() {
            // eframe always maps the window after its first frame.
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }
        if self.settle > 0 {
            self.settle -= 1;
            self.place(&ctx, self.fullscreen, 100);
            ctx.request_repaint();
        }
        let labels: Vec<_> = (0..self.tabs.len()).map(|i| self.tabs.label(i)).collect();
        let shells = self.tabs.iter_mut().map(|tab| tab.len()).sum();
        let (current, status) = (self.tabs.current(), self.updater.status());
        let event = egui::Panel::bottom("tabs")
            .show(ui, |ui| ui::tab_bar(ui, &labels, current, &mut self.rename, status, shells))
            .inner;
        if let Some(event) = event {
            self.bar_event(&ctx, event);
        }
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        let focus = std::mem::take(&mut self.focus_terminal) || nothing_focused;
        if let Some(tab) = self.tabs.current_mut() {
            tab.show(ui, focus && self.rename.is_none());
        }
        let notice =
            if self.settings_error.is_some() { &mut self.settings_error } else { &mut self.notice };
        if notice.as_ref().is_some_and(|text| ui::notice(&ctx, text)) {
            *notice = None;
        }
    }
}
