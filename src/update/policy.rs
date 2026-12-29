//! When to check for updates and which releases to offer.

use super::{Release, State};
use semver::Version;

const DAY: i64 = 86_400;
const SNOOZE: i64 = 7 * DAY;

/// A `last_check` in the future (the clock moved back) counts as due.
pub fn check_due(state: &State, now: i64) -> bool {
    !(0..DAY).contains(&now.saturating_sub(state.last_check))
}

/// Whether `release` is a stable version above `current`.
pub fn is_newer(release: &Release, current: &str) -> bool {
    match (Version::parse(&release.version), Version::parse(current)) {
        (Ok(new), Ok(current)) => new.pre.is_empty() && new > current,
        _ => false,
    }
}

/// The remembered release, if it should be shown to the user at `now`.
pub fn offer(state: &State, current: &str, now: i64) -> Option<Release> {
    let release = state.latest.as_ref()?;
    let snoozed = release.version == state.snoozed_version
        && (1..=SNOOZE).contains(&state.snoozed_until.saturating_sub(now));
    (is_newer(release, current) && !snoozed).then(|| release.clone())
}

/// Stop offering `version` for a week.
pub fn snooze(state: &mut State, version: &str, now: i64) {
    state.snoozed_version = version.to_string();
    state.snoozed_until = now + SNOOZE;
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            url: String::new(),
            sha256: String::new(),
            page_url: String::new(),
        }
    }

    #[test]
    fn checks_once_a_day_and_after_a_clock_rollback() {
        let at = |last_check| State { last_check, ..Default::default() };
        assert!(check_due(&State::default(), NOW));
        assert!(!check_due(&at(NOW - DAY + 1), NOW));
        assert!(check_due(&at(NOW - DAY), NOW));
        assert!(check_due(&at(NOW + 1), NOW));
    }

    #[test]
    fn offers_only_newer_versions() {
        let with = |v| State { latest: Some(release(v)), ..Default::default() };
        assert!(offer(&with("3.10.0"), "3.9.0", NOW).is_some());
        assert!(offer(&with("3.9.0"), "3.9.0", NOW).is_none());
        assert!(offer(&with("3.8.0"), "3.9.0", NOW).is_none());
        assert!(offer(&with("4.0.0-rc.1"), "3.9.0", NOW).is_none());
        assert!(offer(&with("junk"), "3.9.0", NOW).is_none());
    }

    #[test]
    fn later_hides_that_version_for_a_week() {
        let mut state = State { latest: Some(release("3.2.0")), ..Default::default() };
        snooze(&mut state, "3.2.0", NOW);
        assert!(offer(&state, "3.1.1", NOW + 7 * DAY - 1).is_none());
        assert!(offer(&state, "3.1.1", NOW + 7 * DAY).is_some());
        state.latest = Some(release("3.3.0"));
        assert!(offer(&state, "3.1.1", NOW).is_some());
    }

    #[test]
    fn snooze_ends_after_a_clock_rollback() {
        let mut state = State { latest: Some(release("3.2.0")), ..Default::default() };
        snooze(&mut state, "3.2.0", NOW + 365 * DAY);
        assert!(offer(&state, "3.1.1", NOW).is_some());
    }
}
