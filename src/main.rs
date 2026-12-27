use eframe::egui;
use eframe::egui_wgpu::wgpu::PresentMode;
use guake2::remote::{self, APP_ID, ServeError};
use guake2::{app::App, config};
use std::process::ExitCode;
use std::sync::mpsc;
use winit::platform::x11::EventLoopBuilderExtX11;

const USAGE: &str = "\
Usage: guake2 [COMMAND]

Without a command, starts guake2 in the background of your desktop,
or shows it if it is already running.

Commands:
  toggle   Show or hide the terminal
  show     Show the terminal
  hide     Hide the terminal
  quit     Close guake2 and its shells";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => run(),
        ["toggle"] => remote::call("Toggle"),
        ["show"] => remote::call("Show"),
        ["hide"] => remote::call("Hide"),
        ["quit"] => remote::call("Quit"),
        ["-h" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["-V" | "--version"] => {
            println!("guake2 {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => Err(format!("unknown arguments\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("guake2: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let config = match std::fs::read_to_string(config::path()) {
        Ok(text) => config::parse(&text)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => config::Config::default(),
        Err(e) => return Err(format!("{}: {e}", config::path().display())),
    };
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    let wake = ctx.clone();
    let remote = match remote::serve(tx, move || wake.request_repaint()) {
        Ok(remote) => remote,
        Err(ServeError::AlreadyRunning) => return remote::call("Show"),
        Err(ServeError::Other(e)) => return Err(e),
    };

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(APP_ID)
            .with_title("guake2")
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_inner_size([800.0, 400.0]),
        // Only X11 clients may place their own windows, so run through XWayland.
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_x11();
        })),
        // The shell needs Ctrl+C, Ctrl+V and Ctrl+X as plain keys.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    // Each key press makes a round trip to the input method. Waiting for the screen refresh in
    // between would let only one key event through per frame.
    options.wgpu_options.surface.present_mode = PresentMode::AutoNoVsync;
    eframe::run_native_ext(
        APP_ID,
        options,
        Some(ctx),
        Box::new(|cc| Ok(Box::new(App::new(config, rx, remote, &cc.egui_ctx)))),
    )
    .map_err(|e| e.to_string())
}
