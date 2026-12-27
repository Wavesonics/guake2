use std::time::{Duration, Instant};

/// Held keys, one bit per keycode, as X11 reports them.
pub type Keymap = [u8; 32];

/// How long to look for held keys after the window opens or after they were last pressed.
const WATCH: Duration = Duration::from_secs(1);

/// Finds the keys of the hotkey that opened the window. GNOME keeps their release to itself, so
/// XWayland would repeat them until another key is pressed. While they are held, GNOME can press
/// them again.
pub struct HeldKeys {
    hotkey: Option<Keymap>,
    down: Keymap,
    until: Instant,
}

impl HeldKeys {
    pub fn new(now: Instant) -> Self {
        Self { hotkey: None, down: [0; 32], until: now + WATCH }
    }

    /// Takes the keys held now and returns the ones whose repeat must stop.
    pub fn update(&mut self, held: Keymap, now: Instant) -> Option<Keymap> {
        let before = std::mem::replace(&mut self.down, held);
        if held == [0; 32] {
            return None;
        }
        let hotkey = *self.hotkey.get_or_insert(held);
        let pressed: Keymap = std::array::from_fn(|i| held[i] & !before[i] & hotkey[i]);
        if pressed == [0; 32] {
            return None;
        }
        self.until = now + WATCH;
        Some(pressed)
    }

    pub fn watching(&self, now: Instant) -> bool {
        now < self.until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Keymap = [0; 32];

    fn keys(codes: &[usize]) -> Keymap {
        let mut map = NONE;
        codes.iter().for_each(|c| map[c / 8] |= 1 << (c % 8));
        map
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn stops_the_hotkey_once_per_press() {
        let t = Instant::now();
        let mut held = HeldKeys::new(t);
        assert_eq!(held.update(NONE, t), None);
        assert_eq!(held.update(keys(&[96]), t + ms(70)), Some(keys(&[96])));
        assert_eq!(held.update(keys(&[96]), t + ms(80)), None);
        assert_eq!(held.update(NONE, t + ms(500)), None);
        assert_eq!(held.update(keys(&[96]), t + ms(540)), Some(keys(&[96])));
    }

    #[test]
    fn stops_every_key_of_a_combination() {
        let t = Instant::now();
        assert_eq!(HeldKeys::new(t).update(keys(&[49, 133]), t), Some(keys(&[49, 133])));
    }

    #[test]
    fn leaves_keys_typed_afterwards_alone() {
        let t = Instant::now();
        let mut held = HeldKeys::new(t);
        held.update(keys(&[96]), t);
        assert_eq!(held.update(keys(&[96, 38]), t + ms(200)), None);
        assert_eq!(held.update(keys(&[38]), t + ms(300)), None);
    }

    #[test]
    fn watches_until_the_hotkey_is_quiet() {
        let t = Instant::now();
        let mut held = HeldKeys::new(t);
        assert!(held.watching(t + ms(999)));
        assert!(!held.watching(t + ms(1000)));
        held.update(keys(&[96]), t + ms(900));
        assert!(held.watching(t + ms(1899)));
        held.update(keys(&[96]), t + ms(1800));
        assert!(!held.watching(t + ms(1900)));
    }
}
