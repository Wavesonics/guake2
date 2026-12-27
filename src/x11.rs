//! Screen queries egui has no API for, asked of XWayland directly.
use crate::placement::{self, Rect};
use std::error::Error;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};

/// The usable area, without panels and docks, of the monitor under the pointer.
pub fn target_work_area() -> Result<Rect, String> {
    query().map_err(|e| format!("cannot read the screen layout: {e}"))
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
    let pointer = conn.query_pointer(root)?.reply()?;
    let at = (pointer.root_x.into(), pointer.root_y.into());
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

fn cardinals(conn: &impl Connection, root: Window, name: &str) -> Result<Vec<u32>, Box<dyn Error>> {
    let atom = conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
    let reply = conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1024)?.reply()?;
    Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
}
