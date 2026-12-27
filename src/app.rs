use crate::config::Config;
use crate::pane::Pane;
use crate::placement;
use crate::remote::{Command, Remote};
use crate::shortcut::{Action, Keys, text_field_clipboard};
use crate::visibility::{Change, Visibility};
use crate::x11;
use eframe::egui::{self, ViewportCommand, WindowLevel, pos2, vec2};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// GNOME places a window itself when it is mapped, so geometry is sent again on these frames.
const SETTLE_FRAMES: u8 = 3;

pub struct App {
    config: Config,
    commands: Receiver<Command>,
    visibility: Visibility,
    fullscreen: bool,
    settle: u8,
    had_focus: bool,
    pane: Pane,
    next_pane: u64,
    /// Give the terminal keyboard focus on the next frame.
    focus_terminal: bool,
    keys: Keys,
    actions: Vec<Action>,
    _remote: Remote,
}

impl App {
    pub fn new(
        config: Config,
        commands: Receiver<Command>,
        remote: Remote,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        Ok(Self {
            pane: Pane::spawn(0, &config, None, ctx)?,
            next_pane: 1,
            focus_terminal: false,
            keys: Keys::default(),
            actions: vec![],
            visibility: Visibility::new(config.hide_on_focus_loss),
            fullscreen: config.start_fullscreen,
            settle: 0,
            had_focus: false,
            commands,
            config,
            _remote: remote,
        })
    }

    fn act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Copy => self.pane.copy(ctx),
            Action::Paste => self.pane.paste(ctx),
            Action::SelectAll => self.pane.select_all(),
            Action::Search => self.pane.open_search(),
            Action::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                self.settle = SETTLE_FRAMES;
            }
            Action::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {}
        }
    }

    fn replace_exited_shell(&mut self, ctx: &egui::Context) {
        if !self.pane.exited() {
            return;
        }
        match Pane::spawn(self.next_pane, &self.config, None, ctx) {
            Ok(pane) => {
                self.pane = pane;
                self.next_pane += 1;
                let change = self.visibility.hide();
                self.apply(ctx, change);
            }
            Err(e) => {
                eprintln!("guake2: {e}");
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn command(&mut self, ctx: &egui::Context, command: Command) {
        let change = match command {
            Command::Toggle => self.visibility.toggle(Instant::now()),
            Command::Show => self.visibility.show(),
            Command::Hide => self.visibility.hide(),
            Command::Quit => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                None
            }
            Command::Notice(text) => {
                eprintln!("guake2: {text}");
                None
            }
        };
        self.apply(ctx, change);
    }

    fn apply(&mut self, ctx: &egui::Context, change: Option<Change>) {
        match change {
            Some(Change::Show) => {
                self.place(ctx);
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.settle = SETTLE_FRAMES;
                self.focus_terminal = true;
            }
            Some(Change::Hide) => ctx.send_viewport_cmd(ViewportCommand::Visible(false)),
            None => {}
        }
    }

    fn place(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.config.on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        }));
        if self.fullscreen {
            return;
        }
        match x11::target_work_area() {
            Ok(work) => {
                let r = placement::window(work, self.config.width, self.config.height);
                let scale = ctx.pixels_per_point();
                let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(x / scale, y / scale)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w / scale, h / scale)));
            }
            Err(e) => eprintln!("guake2: {e}"),
        }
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

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok(command) = self.commands.try_recv() {
            self.command(ctx, command);
        }
        for action in std::mem::take(&mut self.actions) {
            self.act(ctx, action);
        }
        self.watch_focus(ctx);
        if !self.visibility.visible() && self.pane.pump() {
            ctx.request_repaint();
        }
        self.replace_exited_shell(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.actions = self.keys.take_actions(&mut input.events, &self.config.shortcuts);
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
            self.place(&ctx);
            ctx.request_repaint();
        }
        self.pane.show(ui, std::mem::take(&mut self.focus_terminal));
    }
}
