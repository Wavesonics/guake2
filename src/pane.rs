//! One terminal: a shell, its screen and how it is drawn.
use crate::config::Config;
use crate::palettes;
use egui::{Color32, OutputCommand, Rect, Shape};
use egui_xterm::pty::{PtyBackend, PtyConfig};
use egui_xterm::{
    ColorScheme, CopyBehavior, SelectionKind, TerminalConfig, TerminalInput, TerminalRuntime, Theme,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Space between the terminal's text and the edge of its area, in points.
const MARGIN: f32 = 4.0;
/// Marks each shell so its process can be found again; the PTY library does not expose its pid.
const PANE_VAR: &str = "GUAKE2_PANE";
/// Longest time `pump` may take, so endless output cannot freeze the window.
const PUMP_TIME: Duration = Duration::from_millis(8);

pub struct Pane {
    id: u64,
    runtime: TerminalRuntime<PtyBackend>,
    buffer: Vec<u8>,
    opacity: u8,
    copy_on_select: bool,
    started: Instant,
}

impl Pane {
    /// Starts a shell. `id` must be unique in this process.
    pub fn spawn(
        id: u64,
        config: &Config,
        cwd: Option<&Path>,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        let shell = config
            .shell
            .clone()
            .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "/bin/sh".into());
        let ctx = ctx.clone();
        let pace = Mutex::new(Pace::default());
        let pty = PtyBackend::spawn_with_repaint(
            PtyConfig {
                shell: Some(shell.clone()),
                args: if config.login_shell { vec!["-l".into()] } else { vec![] },
                cwd: cwd.filter(|d| d.is_dir()).map(Into::into),
                env: vec![(PANE_VAR.into(), id.to_string())],
                ..Default::default()
            },
            Box::new(move || {
                let delay = pace.lock().unwrap_or_else(|e| e.into_inner()).delay(Instant::now());
                ctx.request_repaint_after(delay);
            }),
        )
        .map_err(|e| format!("cannot start {shell}: {e}"))?;

        let runtime = TerminalRuntime::with_config(
            pty,
            TerminalConfig {
                font_size: points(config.font_size),
                scrollback_limit: config.scrollback,
                theme: theme(config),
                idle_poll_interval_ms: 0,
                // Hitting the budget redraws at once, which would bypass `Pace`.
                read_budget_bytes_per_frame: 1 << 20,
                hyperlink_require_ctrl: true,
                osc52_write_enabled: false,
                copy_on_ctrl_c_when_selected: false,
                copy_behavior: CopyBehavior::AlwaysSendEtx,
                ..Default::default()
            },
        );
        Ok(Self {
            id,
            runtime,
            buffer: vec![0; 65536],
            opacity: config.opacity,
            copy_on_select: config.copy_on_select,
            started: Instant::now(),
        })
    }

    /// Applies changed settings. The scrollback limit only affects new panes.
    pub fn apply(&mut self, config: &Config) {
        self.opacity = config.opacity;
        self.copy_on_select = config.copy_on_select;
        let theme = theme(config);
        self.runtime.terminal_mut().set_theme(theme.clone());
        let settings = self.runtime.config_mut();
        settings.theme = theme;
        settings.font_size = points(config.font_size);
    }

    /// Reads the shell's output while the pane is not drawn, so programs never block on it.
    /// Returns whether it stopped early with more to read.
    pub fn pump(&mut self) -> bool {
        let start = Instant::now();
        let mut more = false;
        while let Ok(n @ 1..) = self.runtime.input_mut().poll_read(&mut self.buffer) {
            self.runtime.terminal_mut().advance(&self.buffer[..n]);
            if start.elapsed() > PUMP_TIME {
                more = true;
                break;
            }
        }
        let terminal = self.runtime.terminal_mut();
        terminal.drain_events();
        let replies = terminal.drain_outgoing();
        self.send(&replies);
        more
    }

    /// Draws the pane over all available space. Set `focus` once, not on every frame:
    /// asking again restarts the input method, which loses keyboard focus under XWayland.
    pub fn show(&mut self, ui: &mut egui::Ui, focus: bool) -> egui::Response {
        let area = ui.available_rect_before_wrap();
        let background = ui.painter().add(Shape::Noop);
        let layer = ui.layer_id();
        let next_shape = |ui: &egui::Ui| ui.ctx().graphics_mut(|g| g.entry(layer).next_idx().0);

        let first = next_shape(ui);
        let mut inner =
            ui.new_child(egui::UiBuilder::new().id_salt(self.id).max_rect(area.shrink(MARGIN)));
        let response = self.runtime.show(&mut inner).response;
        ui.advance_cursor_after_rect(area);
        let last = next_shape(ui);

        let mut color = None;
        ui.ctx().graphics_mut(|g| {
            let shapes = g.entry(layer);
            for i in first..last {
                shapes.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                    if color.is_none() {
                        color = take_background(&mut s.shape, response.rect);
                    }
                });
            }
        });
        if let Some(c) = color {
            let alpha = (u16::from(self.opacity) * 255 / 100) as u8;
            let fill = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha);
            ui.painter().set(background, Shape::rect_filled(area, 0.0, fill));
        }

        ui.output_mut(|o| {
            o.commands.retain(|c| !matches!(c, OutputCommand::OpenUrl(u) if !is_safe_link(&u.url)));
        });
        if focus && !ui.memory(|m| m.has_focus(response.id)) {
            response.request_focus();
        }
        if self.copy_on_select
            && (response.drag_stopped() || response.double_clicked() || response.triple_clicked())
        {
            self.copy(ui.ctx());
        }
        response
    }

    pub fn exited(&mut self) -> bool {
        !matches!(self.runtime.input_mut().try_wait(), Ok(None))
    }

    /// Time since the shell was started.
    pub fn age(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn title(&self) -> &str {
        self.runtime.terminal().title()
    }

    /// The shell's current directory.
    pub fn cwd(&self) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{}/cwd", self.shell_pid()?)).ok()
    }

    fn shell_pid(&self) -> Option<u32> {
        let mark = format!("{PANE_VAR}={}", self.id);
        let me = std::process::id().to_string();
        std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
            // The name before the last ')' may itself contain spaces and parentheses.
            let parent = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?;
            if parent != me {
                return None;
            }
            let env = std::fs::read(entry.path().join("environ")).ok()?;
            env.split(|b| *b == 0).any(|v| v == mark.as_bytes()).then_some(pid)
        })
    }

    pub fn send(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            // Fails only once the shell is gone, which `exited` reports.
            let _ = self.runtime.input_mut().write_bytes(bytes);
        }
    }

    /// The selection without trailing blank lines, which would press Enter when pasted.
    pub fn selected_text(&self) -> Option<String> {
        let text = self.runtime.terminal().selection_text()?;
        let text = text.trim_end_matches(['\n', '\r']);
        (!text.is_empty()).then(|| text.into())
    }

    pub fn copy(&self, ctx: &egui::Context) {
        if let Some(text) = self.selected_text() {
            ctx.copy_text(text);
        }
    }

    pub fn paste(&mut self, ctx: &egui::Context) {
        self.runtime.request_clipboard_paste(ctx);
    }

    pub fn select_all(&mut self) {
        let terminal = self.runtime.terminal_mut();
        let (cols, rows) = terminal.size();
        terminal.scroll_display(i32::MAX);
        terminal.selection_start(0, 0, SelectionKind::Stream);
        terminal.scroll_to_bottom();
        terminal.selection_update(rows.into(), cols.into());
        terminal.selection_finish();
    }

    pub fn open_search(&mut self) {
        self.runtime.open_search();
    }
}

/// Fonts are sized in typographic points like in Guake, 72 to the inch; egui uses 96.
fn points(font_size: f32) -> f32 {
    font_size * 96.0 / 72.0
}

/// Spreads out redraws caused by output. The window does not wait for the screen refresh, so
/// busy programs would otherwise redraw it as fast as they can.
#[derive(Default)]
struct Pace {
    last: Option<Instant>,
}

impl Pace {
    const FRAME: Duration = Duration::from_millis(16);

    fn delay(&mut self, now: Instant) -> Duration {
        let next = self.last.map_or(now, |last| last + Self::FRAME);
        if next <= now {
            self.last = Some(now);
        }
        next.saturating_duration_since(now)
    }
}

fn theme(config: &Config) -> Theme {
    let p = palettes::get(&config.palette).expect("config is validated");
    Theme {
        scheme: ColorScheme {
            foreground: p.foreground,
            background: p.background,
            cursor: p.foreground,
            cursor_text: p.background,
            selection_bg: p.foreground,
            selection_fg: Some(p.background),
            ansi: p.ansi,
        },
        bold_is_bright: config.bold_is_bright,
    }
}

/// The widget starts its first mesh with a rectangle in the background color. Clears it and
/// returns the color, so the caller can draw a translucent one instead.
fn take_background(shape: &mut Shape, area: Rect) -> Option<Color32> {
    let Shape::Mesh(mesh) = shape else { return None };
    let corners = mesh.vertices.get(..4)?;
    let color = corners[0].color;
    let covered =
        Rect::from_points(&[corners[0].pos, corners[1].pos, corners[2].pos, corners[3].pos]);
    if corners.iter().any(|v| v.color != color) || covered.area() < 0.8 * area.area() {
        return None;
    }
    for vertex in &mut Arc::make_mut(mesh).vertices[..4] {
        vertex.color = Color32::TRANSPARENT;
    }
    Some(color)
}

/// Programs can make any text a link, so only open kinds that cannot run something.
fn is_safe_link(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "ftp", "mailto", "file"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput, Rect, pos2, vec2};
    use std::path::Path;

    fn sh(id: u64, config: Config) -> Pane {
        let config = Config { shell: Some("/bin/sh".into()), ..config };
        Pane::spawn(id, &config, None, &egui::Context::default()).unwrap()
    }

    fn wait_for(secs: u64, mut done: impl FnMut() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Draws one frame without a window.
    fn frame(ctx: &egui::Context, pane: &mut Pane, events: Vec<Event>) -> egui::FullOutput {
        let modifiers = events.iter().find_map(|e| match e {
            Event::Key { modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 400.0))),
            events: std::iter::once(Event::ModifiersChanged(modifiers.unwrap_or_default()))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            pane.show(ui, true);
        });
        output.textures_delta.clear();
        output
    }

    fn press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL | Modifiers::COMMAND,
        }
    }

    #[test]
    fn hidden_output_does_not_stall_programs() {
        let dir = tempfile::tempdir().unwrap();
        let done = dir.path().join("done");
        let mut pane = sh(1, Config::default());
        pane.send(format!("seq 1 200000; touch {}\r", done.display()).as_bytes());
        assert!(wait_for(5, || {
            pane.pump();
            done.exists()
        }));
    }

    #[test]
    fn endless_output_does_not_freeze_the_app() {
        let mut pane = sh(9, Config::default());
        pane.send(b"yes\r");
        assert!(wait_for(5, || {
            let start = Instant::now();
            let more = pane.pump();
            assert!(start.elapsed() < Duration::from_millis(500), "{:?}", start.elapsed());
            more
        }));
    }

    #[test]
    fn output_redraws_at_most_once_per_frame() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut pace = Pace::default();
        assert_eq!(pace.delay(start), Duration::ZERO);
        assert_eq!(pace.delay(start + ms(4)), ms(12));
        assert_eq!(pace.delay(start + ms(10)), ms(6));
        assert_eq!(pace.delay(start + ms(40)), Duration::ZERO);
        assert_eq!(pace.delay(start + ms(41)), ms(15));
    }

    #[test]
    fn cwd_follows_the_shell() {
        let mut pane = sh(2, Config::default());
        pane.send(b"cd /usr/lib\r");
        assert!(wait_for(2, || {
            pane.pump();
            pane.cwd().as_deref() == Some(Path::new("/usr/lib"))
        }));
    }

    #[test]
    fn notices_when_the_shell_exits() {
        let mut pane = sh(3, Config::default());
        assert!(!pane.exited());
        pane.send(b"exit\r");
        assert!(wait_for(2, || {
            pane.pump();
            pane.exited()
        }));
    }

    #[test]
    fn a_missing_shell_is_an_error_naming_it() {
        let config = Config { shell: Some("/nope".into()), ..Config::default() };
        let error = Pane::spawn(4, &config, None, &egui::Context::default()).err().unwrap();
        assert!(error.contains("/nope"), "{error}");
    }

    #[test]
    fn starts_in_home_when_the_directory_is_gone() {
        let config = Config { shell: Some("/bin/sh".into()), ..Config::default() };
        let gone = Path::new("/no/such/dir");
        assert!(Pane::spawn(5, &config, Some(gone), &egui::Context::default()).is_ok());
    }

    #[test]
    fn plain_ctrl_c_v_x_reach_the_shell() {
        let dir = tempfile::tempdir().unwrap();
        let (ready, out) = (dir.path().join("ready"), dir.path().join("out"));
        let mut pane = sh(6, Config::default());
        let script = format!(
            "stty raw -echo; touch {}; head -c 3 | od -An -tx1 > {}\r",
            ready.display(),
            out.display()
        );
        pane.send(script.as_bytes());
        let ctx = egui::Context::default();
        assert!(wait_for(3, || {
            frame(&ctx, &mut pane, vec![]);
            ready.exists()
        }));
        for key in [Key::C, Key::V, Key::X] {
            frame(&ctx, &mut pane, vec![press(key)]);
        }
        let mut got = String::new();
        assert!(wait_for(3, || {
            pane.pump();
            got = std::fs::read_to_string(&out).unwrap_or_default();
            !got.is_empty()
        }));
        assert_eq!(got.trim(), "03 16 18");
    }

    #[test]
    fn select_all_includes_scrollback() {
        let mut pane = sh(7, Config::default());
        pane.send(b"seq 1 300\r");
        assert!(wait_for(3, || {
            pane.pump();
            pane.select_all();
            let text = pane.selected_text().unwrap_or_default();
            text.contains("1\n2\n3\n") && text.contains("\n299\n300\n")
        }));
    }

    #[test]
    fn copied_text_has_no_trailing_blank_lines() {
        let mut pane = sh(10, Config::default());
        assert!(wait_for(3, || {
            pane.pump();
            pane.select_all();
            pane.selected_text().is_some()
        }));
        assert!(!pane.selected_text().unwrap().ends_with('\n'));
    }

    #[test]
    fn programs_cannot_change_the_clipboard() {
        let dir = tempfile::tempdir().unwrap();
        let done = dir.path().join("done");
        let mut pane = sh(11, Config::default());
        let script = format!("printf '\\033]52;c;aGk=\\007'; touch {}\r", done.display());
        pane.send(script.as_bytes());
        let ctx = egui::Context::default();
        let mut copied = false;
        let mut draw = |pane: &mut Pane| {
            let commands = frame(&ctx, pane, vec![]).platform_output.commands;
            copied |= commands.iter().any(|c| matches!(c, OutputCommand::CopyText(_)));
        };
        assert!(wait_for(3, || {
            draw(&mut pane);
            done.exists()
        }));
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(10));
            draw(&mut pane);
        }
        assert!(!copied);
    }

    #[test]
    fn background_has_the_configured_opacity() {
        let config = Config { opacity: 50, ..Config::default() };
        let mut pane = sh(8, config);
        let ctx = egui::Context::default();
        frame(&ctx, &mut pane, vec![]);
        let output = frame(&ctx, &mut pane, vec![]);
        let mut fills = vec![];
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Rect(r) if r.rect.area() > 100_000.0 => fills.push(r.fill.a()),
                egui::Shape::Mesh(m) if m.vertices.len() >= 4 => {
                    let corners = m.vertices[..4].iter().map(|v| v.pos).collect::<Vec<_>>();
                    if Rect::from_points(&corners).area() > 100_000.0 {
                        fills.push(m.vertices[0].color.a());
                    }
                }
                _ => {}
            }
        }
        fills.retain(|a| *a > 0);
        assert_eq!(fills, [127]);
    }

    #[test]
    fn only_ordinary_links_open() {
        for good in ["http://a.b", "https://a.b/c?d", "ftp://a", "mailto:a@b.c", "FILE:///etc"] {
            assert!(is_safe_link(good), "{good}");
        }
        for bad in ["javascript:alert(1)", "ssh://host", "smb://host/x", "httpx://a", "a.b", ""] {
            assert!(!is_safe_link(bad), "{bad}");
        }
    }
}
