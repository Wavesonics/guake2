use crate::config::Config;
use crate::placement;
use crate::remote::{Command, Remote};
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
    _remote: Remote,
}

impl App {
    pub fn new(config: Config, commands: Receiver<Command>, remote: Remote) -> Self {
        Self {
            visibility: Visibility::new(config.hide_on_focus_loss),
            fullscreen: config.start_fullscreen,
            settle: 0,
            had_focus: false,
            commands,
            config,
            _remote: remote,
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
        self.watch_focus(ctx);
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
        let alpha = (u16::from(self.config.opacity) * 255 / 100) as u8;
        ui.painter().rect_filled(ui.max_rect(), 0.0, egui::Color32::from_black_alpha(alpha));
    }
}
