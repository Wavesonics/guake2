use eframe::egui;
use eframe::egui_wgpu::wgpu::PresentMode;
use guake2::app::App;
use guake2::remote::{self, APP_ID, Command, ServeError};
use guake2::update;
use std::cell::Cell;
use std::os::unix::process::CommandExt;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc;
use winit::platform::x11::EventLoopBuilderExtX11;

/// Starts like no command, but shows the terminal.
const RESTARTED: &str = "--restarted";

const USAGE: &str = "\
Usage: guake2 [COMMAND]

Without a command, starts guake2 in the background of your desktop,
or shows it if it is already running.

Commands:
  toggle   Show or hide the terminal
  show     Show the terminal
  hide     Hide the terminal
  update   Check for a new version
  quit     Close guake2 and its shells";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        [] => run(false),
        [RESTARTED] => run(true),
        ["toggle"] => remote::call("Toggle"),
        ["show"] => remote::call("Show"),
        ["hide"] => remote::call("Hide"),
        ["update"] => remote::call("CheckForUpdates"),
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

fn run(show: bool) -> Result<(), String> {
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    if show {
        let _ = tx.send(Command::Show);
    }
    let wake = ctx.clone();
    let remote = match remote::serve(tx, move || wake.request_repaint()) {
        Ok(remote) => remote,
        Err(ServeError::AlreadyRunning) => return remote::call("Show"),
        Err(ServeError::Other(e)) => return Err(e),
    };

    guake2::x11::exit_with_display()?;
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
    let restart = Rc::new(Cell::new(false));
    let app_restart = restart.clone();
    eframe::run_native_ext(
        APP_ID,
        options,
        Some(ctx),
        Box::new(|cc| Ok(Box::new(App::new(rx, remote, app_restart, &cc.egui_ctx)))),
    )
    .map_err(|e| e.to_string())?;
    if restart.get() {
        // Not the current program, whose file the update replaced.
        let error = std::process::Command::new(update::installed_program()).arg(RESTARTED).exec();
        return Err(format!("cannot restart: {error}"));
    }
    Ok(())
}
