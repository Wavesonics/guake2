use std::time::{Duration, Instant};

/// Focus can flicker while GNOME maps the window or grabs the hotkey.
const FOCUS_LOSS_DELAY: Duration = Duration::from_millis(100);
/// A hotkey press takes focus first, so it can arrive just after the window hid itself.
const REOPEN_GUARD: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Show,
    Hide,
}

#[derive(Debug)]
pub struct Visibility {
    visible: bool,
    hide_on_focus_loss: bool,
    focus_lost: Option<Instant>,
    hid_on_focus_loss: Option<Instant>,
}

impl Visibility {
    pub fn new(hide_on_focus_loss: bool) -> Self {
        Self { visible: false, hide_on_focus_loss, focus_lost: None, hid_on_focus_loss: None }
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn toggle(&mut self, now: Instant) -> Option<Change> {
        if self.visible {
            return self.hide();
        }
        match self.hid_on_focus_loss.take() {
            Some(hid) if now.duration_since(hid) < REOPEN_GUARD => None,
            _ => self.show(),
        }
    }

    pub fn show(&mut self) -> Option<Change> {
        self.focus_lost = None;
        self.hid_on_focus_loss = None;
        (!std::mem::replace(&mut self.visible, true)).then_some(Change::Show)
    }

    pub fn hide(&mut self) -> Option<Change> {
        self.focus_lost = None;
        std::mem::replace(&mut self.visible, false).then_some(Change::Hide)
    }

    pub fn focus(&mut self, focused: bool, now: Instant) {
        self.focus_lost = (!focused && self.visible && self.hide_on_focus_loss).then_some(now);
    }

    /// Hides once focus has been gone long enough. Call again after `FOCUS_LOSS_DELAY`.
    pub fn tick(&mut self, now: Instant) -> Option<Change> {
        if now.duration_since(self.focus_lost?) < FOCUS_LOSS_DELAY {
            return None;
        }
        self.hid_on_focus_loss = Some(now);
        self.hide()
    }

    /// Whether `tick` is waiting on a focus loss.
    pub fn pending(&self) -> bool {
        self.focus_lost.is_some()
    }

    pub fn set_hide_on_focus_loss(&mut self, on: bool) {
        self.hide_on_focus_loss = on;
        if !on {
            self.focus_lost = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Clock(Instant);
    impl Clock {
        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }
    }

    fn shown(hide_on_focus_loss: bool) -> (Visibility, Clock) {
        let clock = Clock(Instant::now());
        let mut v = Visibility::new(hide_on_focus_loss);
        assert_eq!(v.show(), Some(Change::Show));
        v.focus(true, clock.at(0));
        (v, clock)
    }

    #[test]
    fn toggles() {
        let (mut v, t) = shown(false);
        assert_eq!(v.toggle(t.at(10)), Some(Change::Hide));
        assert!(!v.visible());
        assert_eq!(v.toggle(t.at(20)), Some(Change::Show));
        assert!(v.visible());
    }

    #[test]
    fn show_and_hide_report_only_real_changes() {
        let (mut v, _) = shown(false);
        assert_eq!(v.show(), None);
        assert_eq!(v.hide(), Some(Change::Hide));
        assert_eq!(v.hide(), None);
    }

    #[test]
    fn hides_after_losing_focus() {
        let (mut v, t) = shown(true);
        v.focus(false, t.at(50));
        assert_eq!(v.tick(t.at(100)), None);
        assert_eq!(v.tick(t.at(151)), Some(Change::Hide));
    }

    #[test]
    fn brief_focus_loss_is_ignored() {
        let (mut v, t) = shown(true);
        v.focus(false, t.at(0));
        v.focus(true, t.at(30));
        assert_eq!(v.tick(t.at(500)), None);
    }

    #[test]
    fn hotkey_that_steals_focus_hides_once() {
        let (mut v, t) = shown(true);
        v.focus(false, t.at(0));
        assert_eq!(v.toggle(t.at(40)), Some(Change::Hide));
        assert_eq!(v.tick(t.at(500)), None);
    }

    #[test]
    fn hotkey_right_after_a_focus_hide_does_not_reopen() {
        let (mut v, t) = shown(true);
        v.focus(false, t.at(0));
        assert_eq!(v.tick(t.at(101)), Some(Change::Hide));
        assert_eq!(v.toggle(t.at(150)), None);
        assert_eq!(v.toggle(t.at(400)), Some(Change::Show));
    }

    #[test]
    fn focus_loss_is_ignored_when_the_option_is_off() {
        let (mut v, t) = shown(false);
        v.focus(false, t.at(0));
        assert_eq!(v.tick(t.at(500)), None);
    }

    #[test]
    fn turning_the_option_off_cancels_a_pending_hide() {
        let (mut v, t) = shown(true);
        v.focus(false, t.at(0));
        v.set_hide_on_focus_loss(false);
        assert_eq!(v.tick(t.at(500)), None);
    }
}
