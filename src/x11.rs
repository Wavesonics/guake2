//! Screen and keyboard requests egui has no API for, made to XWayland directly.
use crate::held::{HeldKeys, Keymap};
use crate::placement::{self, Rect};
use std::borrow::Cow;
use std::error::Error;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xkb::{ConnectionExt as _, Control, ID, SetControlsRequest};
use x11rb::protocol::xproto::{
    AtomEnum, ColormapAlloc, ConnectionExt as _, CreateWindowAux, EventMask, Screen, VisualClass,
    Window, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

const POINTER_WAIT: Duration = Duration::from_millis(60);
/// Shorter than any key repeat delay.
const HELD_KEYS_POLL: Duration = Duration::from_millis(10);

/// The usable area, without panels and docks, of the monitor under the pointer.
pub fn target_work_area() -> Result<Rect, String> {
    query().map_err(|e| format!("cannot read the screen layout: {e}"))
}

/// Ends the app when the display goes away, as at logout. Xlib exits too, but its cleanup often
/// never finishes and keeps a processor core busy.
pub fn exit_with_display() -> Result<(), String> {
    let (conn, _) = x11rb::connect(None).map_err(|e| format!("cannot connect to X11: {e}"))?;
    std::thread::spawn(move || {
        while conn.wait_for_event().is_ok() {}
        // SAFETY: only ends the process. Shells are told by their terminals closing.
        unsafe { libc::_exit(1) }
    });
    Ok(())
}

/// Stops the hotkey that opened the window from repeating into the shell. Call when showing it.
pub fn silence_hotkey() {
    std::thread::spawn(|| {
        if let Err(e) = watch_held_keys() {
            eprintln!("guake2: cannot stop the hotkey from repeating: {e}");
        }
    });
}

fn watch_held_keys() -> Result<(), Box<dyn Error>> {
    let (conn, _) = x11rb::connect(None)?;
    conn.xkb_use_extension(1, 0)?.reply()?;
    let mut keys = HeldKeys::new(Instant::now());
    while keys.watching(Instant::now()) {
        let held = conn.query_keymap()?.reply()?.keys;
        if let Some(pressed) = keys.update(held, Instant::now()) {
            stop_repeat(&conn, pressed)?;
        }
        std::thread::sleep(HELD_KEYS_POLL);
    }
    Ok(())
}

/// Turning a key's repeat off ends one in progress, and turning it back on does not resume it.
fn stop_repeat(conn: &impl Connection, keys: Keymap) -> Result<(), Box<dyn Error>> {
    // Another thread must not read the setting while it is off and restore that.
    static SETTING: Mutex<()> = Mutex::new(());
    let _guard = SETTING.lock();
    let device_spec = ID::USE_CORE_KBD.into();
    let on = conn.xkb_get_controls(device_spec)?.reply()?.per_key_repeat;
    let off = std::array::from_fn(|i| on[i] & !keys[i]);
    for per_key_repeat in [off, on] {
        conn.send_trait_request_without_reply(SetControlsRequest {
            device_spec,
            change_controls: Control::PER_KEY_REPEAT,
            per_key_repeat: Cow::Owned(per_key_repeat),
            ..Default::default()
        })?;
    }
    conn.sync()?;
    Ok(())
}

fn query() -> Result<Rect, Box<dyn Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let monitors: Vec<Rect> = conn
        .randr_get_monitors(root, true)?
        .reply()?
        .monitors
        .iter()
        .map(|m| Rect { x: m.x.into(), y: m.y.into(), w: m.width.into(), h: m.height.into() })
        .collect();
    if monitors.is_empty() {
        return Err("no monitors".into());
    }
    let at = if monitors.len() > 1 { pointer(&conn, &conn.setup().roots[screen])? } else { (0, 0) };
    let monitor = monitors[placement::monitor_at(&monitors, at)];

    let desktop = cardinals(&conn, root, "_NET_CURRENT_DESKTOP")?.first().copied().unwrap_or(0);
    // GNOME lists one area per monitor in the GTK property; the standard one spans them all.
    for name in [format!("_GTK_WORKAREAS_D{desktop}"), "_NET_WORKAREA".into()] {
        let areas: Vec<Rect> = cardinals(&conn, root, &name)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| c.map(|v| v as i32))
            .map(|[x, y, w, h]| Rect { x, y, w, h })
            .collect();
        if let Some(area) = placement::best_overlap(&areas, monitor) {
            return Ok(area);
        }
    }
    Ok(monitor)
}

/// XWayland only learns where the pointer is while it is over an X11 window, so this puts an
/// invisible one under it for a moment.
fn pointer(conn: &impl Connection, screen: &Screen) -> Result<(i32, i32), Box<dyn Error>> {
    let visual = screen
        .allowed_depths
        .iter()
        .find(|d| d.depth == 32)
        .and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR));
    if let Some(visual) = visual {
        let (window, colormap) = (conn.generate_id()?, conn.generate_id()?);
        conn.create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual.visual_id)?;
        let options = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(colormap)
            .override_redirect(1)
            .event_mask(EventMask::ENTER_WINDOW);
        let (w, h) = (screen.width_in_pixels, screen.height_in_pixels);
        let class = WindowClass::INPUT_OUTPUT;
        conn.create_window(
            32,
            window,
            screen.root,
            0,
            0,
            w,
            h,
            0,
            class,
            visual.visual_id,
            &options,
        )?;
        conn.map_window(window)?;
        conn.flush()?;
        let end = Instant::now() + POINTER_WAIT;
        // Entering the window reports the current position.
        while conn.poll_for_event()?.is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        let at = conn.query_pointer(screen.root)?.reply()?;
        conn.destroy_window(window)?;
        conn.flush()?;
        return Ok((at.root_x.into(), at.root_y.into()));
    }
    let at = conn.query_pointer(screen.root)?.reply()?;
    Ok((at.root_x.into(), at.root_y.into()))
}

fn cardinals(conn: &impl Connection, root: Window, name: &str) -> Result<Vec<u32>, Box<dyn Error>> {
    let atom = conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
    let reply = conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1024)?.reply()?;
    Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
}
