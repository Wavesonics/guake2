/// A rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Index of the monitor under the pointer, or 0 if there is none.
pub fn monitor_at(monitors: &[Rect], (x, y): (i32, i32)) -> usize {
    monitors
        .iter()
        .position(|m| (m.x..m.x + m.w).contains(&x) && (m.y..m.y + m.h).contains(&y))
        .unwrap_or(0)
}

/// The part of `monitor` covered by the area that overlaps it most.
pub fn best_overlap(areas: &[Rect], monitor: Rect) -> Option<Rect> {
    areas
        .iter()
        .filter_map(|a| {
            let (x, y) = (a.x.max(monitor.x), a.y.max(monitor.y));
            let w = (a.x + a.w).min(monitor.x + monitor.w) - x;
            let h = (a.y + a.h).min(monitor.y + monitor.h) - y;
            (w > 0 && h > 0).then_some(Rect { x, y, w, h })
        })
        .max_by_key(|r| i64::from(r.w) * i64::from(r.h))
}

/// The window for a work area, sized in percent and centered horizontally at the top.
pub fn window(work: Rect, width: u8, height: u8) -> Rect {
    let w = work.w * i32::from(width) / 100;
    Rect { x: work.x + (work.w - w) / 2, y: work.y, w, h: work.h * i32::from(height) / 100 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn window_fills_the_top_of_the_work_area() {
        assert_eq!(window(rect(134, 64, 3706, 2336), 100, 50), rect(134, 64, 3706, 1168));
    }

    #[test]
    fn narrow_window_is_centered() {
        assert_eq!(window(rect(0, 0, 1000, 800), 60, 25), rect(200, 0, 600, 200));
    }

    #[test]
    fn picks_the_monitor_under_the_pointer() {
        let two = [rect(0, 0, 1920, 1080), rect(1920, 0, 2560, 1440)];
        assert_eq!(monitor_at(&two, (1919, 5)), 0);
        assert_eq!(monitor_at(&two, (1920, 5)), 1);
        assert_eq!(monitor_at(&two, (9999, 9999)), 0);
    }

    #[test]
    fn picks_the_work_area_that_overlaps_most() {
        let areas = [rect(0, 32, 1920, 1048), rect(1920, 0, 2560, 1440)];
        assert_eq!(best_overlap(&areas, rect(1920, 0, 2560, 1440)), Some(areas[1]));
        assert_eq!(best_overlap(&areas, rect(0, 0, 1920, 1080)), Some(areas[0]));
        assert_eq!(best_overlap(&areas, rect(9000, 0, 100, 100)), None);
        // One area spanning both monitors is cut down to the monitor.
        assert_eq!(
            best_overlap(&[rect(0, 32, 4480, 1048)], areas[1]),
            Some(rect(1920, 32, 2560, 1048))
        );
    }
}
