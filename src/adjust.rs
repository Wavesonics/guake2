//! Steps for the settings that have shortcuts. `direction` is 1 or -1.

pub fn height(percent: u8, direction: i8) -> u8 {
    step(percent, direction, 10)
}

pub fn opacity(percent: u8, direction: i8) -> u8 {
    step(percent, direction, 0)
}

fn step(percent: u8, direction: i8, min: u8) -> u8 {
    percent.saturating_add_signed(direction * 2).clamp(min, 100)
}

pub fn zoom(font_size: f32, direction: i8) -> f32 {
    (font_size + f32::from(direction)).clamp(4.0, 72.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_moves_in_steps_of_two_percent() {
        assert_eq!(height(50, 1), 52);
        assert_eq!(height(50, -1), 48);
        assert_eq!(height(99, 1), 100);
        assert_eq!(height(100, 1), 100);
        assert_eq!(height(11, -1), 10);
        assert_eq!(height(10, -1), 10);
    }

    #[test]
    fn opacity_moves_in_steps_of_two_percent() {
        assert_eq!(opacity(90, 1), 92);
        assert_eq!(opacity(90, -1), 88);
        assert_eq!(opacity(99, 1), 100);
        assert_eq!(opacity(1, -1), 0);
        assert_eq!(opacity(0, -1), 0);
    }

    #[test]
    fn zoom_moves_in_steps_of_one_point() {
        assert_eq!(zoom(10.0, 1), 11.0);
        assert_eq!(zoom(10.5, -1), 9.5);
        assert_eq!(zoom(71.5, 1), 72.0);
        assert_eq!(zoom(4.0, -1), 4.0);
    }
}
