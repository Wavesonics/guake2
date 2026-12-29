//! The update flow: check, offer, install. Slow work runs on threads and reports back as events.
use crate::update::{self, Release, Result, State};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often to see whether a check is due, and so how soon a failed one is retried.
const TICK: Duration = Duration::from_secs(600);
/// "Restart" appears where "Restart now" was, so the second click of a double-click lands on it.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const RELEASES_PAGE: &str = "https://github.com/Wavesonics/guake2/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    /// This copy was not installed from a release.
    Unsupported,
    Available(Release),
    Installing(Release),
    /// The new version starts next time.
    Installed,
    ConfirmRestart,
    Failed {
        error: String,
        page_url: String,
    },
}

#[derive(Debug)]
enum Event {
    Tick,
    Checked(Result<Release>),
    Installed(Result<()>),
}

/// Work for another thread.
#[derive(Debug, PartialEq, Eq)]
enum Job {
    Check,
    Install(Release),
}

pub struct Updater {
    state: State,
    state_path: PathBuf,
    supported: bool,
    /// The version that starts next time.
    installed_version: String,
    status: Status,
    checking: bool,
    asked_restart: Option<Instant>,
    /// The user asked for the running check, so report how it ends.
    report: bool,
    tx: Sender<Event>,
    events: Receiver<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    /// `wake` runs on another thread whenever `poll` has something to do.
    pub fn new(
        state_path: PathBuf,
        supported: bool,
        enabled: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (tx, events) = channel();
        let mut updater = Self {
            state: State::load(&state_path),
            state_path,
            supported,
            installed_version: env!("CARGO_PKG_VERSION").into(),
            status: Status::Idle,
            checking: false,
            asked_restart: None,
            report: false,
            tx,
            events,
            wake: Arc::new(wake),
        };
        if enabled || updater.state.install_error.is_some() {
            updater.status = updater.remembered(unix_now());
        }
        updater
    }

    /// Checks now if one is due, and keeps checking daily.
    pub fn start(&self) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            while tx.send(Event::Tick).is_ok() {
                wake();
                std::thread::sleep(TICK);
            }
        });
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    pub fn installing(&self) -> bool {
        matches!(self.status, Status::Installing(_))
    }

    /// Handles what happened since the last call. `enabled` allows automatic checks.
    pub fn poll(&mut self, enabled: bool) {
        while let Ok(event) = self.events.try_recv() {
            let job = self.handle(event, enabled, unix_now());
            self.run(job);
        }
    }

    pub fn check_now(&mut self) {
        let job = self.request_check();
        self.run(job);
    }

    /// Installs the offered release.
    pub fn update(&mut self) {
        let job = self.request_install();
        self.run(job);
    }

    /// Stops offering this version for a week.
    pub fn later(&mut self) {
        if let Status::Available(release) = &self.status {
            update::snooze(&mut self.state, &release.version, unix_now());
            self.save();
            self.status = Status::Idle;
        }
    }

    pub fn dismiss(&mut self) {
        if self.state.install_error.take().is_some() {
            self.save();
        }
        self.status = match self.status {
            Status::Failed { .. } => self.remembered(unix_now()),
            _ => Status::Idle,
        };
    }

    pub fn ask_restart(&mut self, now: Instant) {
        if self.status == Status::Installed {
            self.asked_restart = Some(now);
            self.status = Status::ConfirmRestart;
        }
    }

    /// Whether to restart now that the user agreed.
    pub fn confirm_restart(&self, now: Instant) -> bool {
        self.status == Status::ConfirmRestart
            && self.asked_restart.is_some_and(|asked| now.duration_since(asked) >= DOUBLE_CLICK)
    }

    pub fn cancel_restart(&mut self) {
        if self.status == Status::ConfirmRestart {
            self.status = Status::Installed;
        }
    }

    fn request_check(&mut self) -> Option<Job> {
        if !self.supported {
            self.status = Status::Unsupported;
            return None;
        }
        if self.busy() {
            return None;
        }
        self.status = Status::Checking;
        self.report = true;
        (!std::mem::replace(&mut self.checking, true)).then_some(Job::Check)
    }

    fn request_install(&mut self) -> Option<Job> {
        let Status::Available(release) = &self.status else { return None };
        let release = release.clone();
        self.status = Status::Installing(release.clone());
        Some(Job::Install(release))
    }

    /// An install is running, or waits for a restart.
    fn busy(&self) -> bool {
        matches!(self.status, Status::Installing(_) | Status::Installed | Status::ConfirmRestart)
    }

    fn handle(&mut self, event: Event, enabled: bool, now: i64) -> Option<Job> {
        match event {
            Event::Tick => {
                let check = self.supported
                    && enabled
                    && !self.checking
                    && !self.installing()
                    && update::check_due(&self.state, now);
                self.checking |= check;
                return check.then_some(Job::Check);
            }
            Event::Checked(result) => self.checked(result, now),
            Event::Installed(result) => self.installed(result),
        }
        None
    }

    fn checked(&mut self, result: Result<Release>, now: i64) {
        self.checking = false;
        let report = std::mem::take(&mut self.report);
        if let Ok(release) = &result {
            if report || self.state.latest.as_ref() != Some(release) {
                self.state.install_error = None;
            }
            self.state.last_check = now;
            self.state.latest = Some(release.clone());
            self.save();
        }
        if self.busy() {
            return;
        }
        self.status = match result {
            Ok(release) if report && update::is_newer(&release, &self.installed_version) => {
                Status::Available(release)
            }
            Ok(_) if report => Status::UpToDate,
            Ok(_) => self.remembered(now),
            Err(error) if report => Status::Failed { error, page_url: RELEASES_PAGE.into() },
            Err(error) => {
                log(&format!("update check: {error}"));
                return;
            }
        };
    }

    fn installed(&mut self, result: Result<()>) {
        let Status::Installing(release) = &self.status else { return };
        self.status = match result {
            Ok(()) => {
                self.installed_version = release.version.clone();
                Status::Installed
            }
            Err(error) => {
                log(&format!("update: {error}"));
                self.state.install_error = Some(error.clone());
                let page_url = release.page_url.clone();
                self.save();
                Status::Failed { error, page_url }
            }
        };
    }

    /// What earlier checks and installs left to show.
    fn remembered(&self, now: i64) -> Status {
        if !self.supported {
            return Status::Idle;
        }
        if let (Some(error), Some(release)) = (&self.state.install_error, &self.state.latest)
            && update::is_newer(release, &self.installed_version)
        {
            return Status::Failed { error: error.clone(), page_url: release.page_url.clone() };
        }
        update::offer(&self.state, &self.installed_version, now)
            .map_or(Status::Idle, Status::Available)
    }

    fn save(&self) {
        if let Err(e) = self.state.save(&self.state_path) {
            log(&format!("cannot save {}: {e}", self.state_path.display()));
        }
    }

    fn run(&self, job: Option<Job>) {
        let Some(job) = job else { return };
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let event = match job {
                Job::Check => Event::Checked(finish_anyway(update::fetch_latest)),
                Job::Install(release) => {
                    Event::Installed(finish_anyway(|| update::install(&release)))
                }
            };
            let _ = tx.send(event);
            wake();
        });
    }
}

/// Turns a panic into an error: quitting waits for an install to report.
fn finish_anyway<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("The updater stopped unexpectedly".into()))
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Unlike `eprintln!`, does not panic when the terminal guake2 was started from is gone.
fn log(message: &str) {
    let _ = writeln!(std::io::stderr(), "guake2: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            url: String::new(),
            sha256: String::new(),
            page_url: "https://example.com".into(),
        }
    }

    fn updater(dir: &TempDir) -> Updater {
        Updater::new(dir.path().join("update.json"), true, true, || {})
    }

    fn checked(updater: &mut Updater, now: i64, result: Result<Release>) {
        assert_eq!(updater.handle(Event::Checked(result), true, now), None);
    }

    fn offered(dir: &TempDir) -> Updater {
        let mut updater = updater(dir);
        checked(&mut updater, NOW, Ok(release("999.0.0")));
        assert_eq!(updater.status(), &Status::Available(release("999.0.0")));
        updater
    }

    fn installing(dir: &TempDir) -> Updater {
        let mut updater = offered(dir);
        assert_eq!(updater.request_install(), Some(Job::Install(release("999.0.0"))));
        assert!(updater.installing());
        updater
    }

    #[test]
    fn a_failed_automatic_check_is_silent_and_retried() {
        let dir = TempDir::new().unwrap();
        let mut updater = updater(&dir);
        assert_eq!(updater.handle(Event::Tick, true, NOW), Some(Job::Check));
        assert_eq!(updater.handle(Event::Tick, true, NOW), None, "one check at a time");
        checked(&mut updater, NOW, Err("offline".into()));
        assert_eq!(updater.status(), &Status::Idle);
        assert_eq!(updater.handle(Event::Tick, true, NOW + 600), Some(Job::Check));
    }

    #[test]
    fn checks_again_after_a_day() {
        let dir = TempDir::new().unwrap();
        let mut updater = offered(&dir);
        assert_eq!(updater.handle(Event::Tick, true, NOW + 3600), None);
        assert_eq!(updater.handle(Event::Tick, true, NOW + DAY), Some(Job::Check));
    }

    #[test]
    fn ticks_do_nothing_when_turned_off_or_unsupported() {
        let dir = TempDir::new().unwrap();
        assert_eq!(updater(&dir).handle(Event::Tick, false, NOW), None);
        let mut unsupported = Updater::new(dir.path().join("update.json"), false, true, || {});
        assert_eq!(unsupported.handle(Event::Tick, true, NOW), None);
    }

    #[test]
    fn remembers_an_offer_until_the_next_start() {
        let dir = TempDir::new().unwrap();
        offered(&dir);
        assert_eq!(updater(&dir).status(), &Status::Available(release("999.0.0")));
        let off = Updater::new(dir.path().join("update.json"), true, false, || {});
        assert_eq!(off.status(), &Status::Idle);
    }

    #[test]
    fn the_current_version_is_up_to_date() {
        let dir = TempDir::new().unwrap();
        let mut updater = updater(&dir);
        checked(&mut updater, NOW, Ok(release(env!("CARGO_PKG_VERSION"))));
        assert_eq!(updater.status(), &Status::Idle);
        assert_eq!(updater.request_check(), Some(Job::Check));
        assert_eq!(updater.status(), &Status::Checking);
        checked(&mut updater, NOW, Ok(release(env!("CARGO_PKG_VERSION"))));
        assert_eq!(updater.status(), &Status::UpToDate);
    }

    #[test]
    fn a_requested_check_joins_one_already_running() {
        let dir = TempDir::new().unwrap();
        let mut updater = updater(&dir);
        assert_eq!(updater.handle(Event::Tick, true, NOW), Some(Job::Check));
        assert_eq!(updater.request_check(), None);
        assert_eq!(updater.status(), &Status::Checking);
        checked(&mut updater, NOW, Err("offline".into()));
        assert!(matches!(updater.status(), Status::Failed { error, .. } if error == "offline"));
    }

    #[test]
    fn a_check_does_not_interrupt_an_install() {
        let dir = TempDir::new().unwrap();
        let mut updater = installing(&dir);
        assert_eq!(updater.request_check(), None);
        checked(&mut updater, NOW, Ok(release("999.0.0")));
        assert!(updater.installing());
    }

    #[test]
    fn an_installed_version_is_not_offered_again() {
        let dir = TempDir::new().unwrap();
        let mut updater = installing(&dir);
        updater.handle(Event::Installed(Ok(())), true, NOW);
        assert_eq!(updater.status(), &Status::Installed);
        updater.dismiss();
        assert_eq!(updater.status(), &Status::Idle);
        checked(&mut updater, NOW + DAY, Ok(release("999.0.0")));
        assert_eq!(updater.status(), &Status::Idle);
        checked(&mut updater, NOW + DAY, Ok(release("999.1.0")));
        assert_eq!(updater.status(), &Status::Available(release("999.1.0")));
    }

    #[test]
    fn a_failed_manual_check_keeps_the_offer() {
        let dir = TempDir::new().unwrap();
        let mut updater = updater(&dir);
        checked(&mut updater, unix_now(), Ok(release("999.0.0")));
        updater.request_check();
        checked(&mut updater, unix_now(), Err("offline".into()));
        assert!(matches!(updater.status(), Status::Failed { .. }));
        updater.dismiss();
        assert_eq!(updater.status(), &Status::Available(release("999.0.0")));
    }

    #[test]
    fn an_install_failure_shows_until_dismissed() {
        let dir = TempDir::new().unwrap();
        installing(&dir).handle(Event::Installed(Err("boom".into())), true, NOW);
        let failed =
            Status::Failed { error: "boom".into(), page_url: "https://example.com".into() };

        let mut updater = updater(&dir);
        assert_eq!(updater.status(), &failed);
        checked(&mut updater, NOW + DAY, Ok(release("999.0.0")));
        assert_eq!(updater.status(), &failed);
        updater.dismiss();
        assert_eq!(updater.status(), &Status::Available(release("999.0.0")));
        assert_eq!(self::updater(&dir).status(), &Status::Available(release("999.0.0")));
    }

    #[test]
    fn later_hides_the_offer_but_not_from_a_requested_check() {
        let dir = TempDir::new().unwrap();
        let mut updater = offered(&dir);
        updater.later();
        assert_eq!(updater.status(), &Status::Idle);
        assert_eq!(self::updater(&dir).status(), &Status::Idle);
        checked(&mut updater, unix_now(), Ok(release("999.0.0")));
        assert_eq!(updater.status(), &Status::Idle);
        updater.request_check();
        checked(&mut updater, unix_now(), Ok(release("999.0.0")));
        assert_eq!(updater.status(), &Status::Available(release("999.0.0")));
    }

    #[test]
    fn restarting_is_confirmed_first() {
        let dir = TempDir::new().unwrap();
        let mut updater = installing(&dir);
        let asked = Instant::now();
        updater.ask_restart(asked);
        assert!(updater.installing(), "only once installed");
        updater.handle(Event::Installed(Ok(())), true, NOW);
        assert!(!updater.confirm_restart(asked));
        updater.ask_restart(asked);
        assert_eq!(updater.status(), &Status::ConfirmRestart);
        assert!(updater.confirm_restart(asked + Duration::from_secs(1)));
        updater.cancel_restart();
        assert_eq!(updater.status(), &Status::Installed);
    }

    #[test]
    fn a_double_click_does_not_confirm_a_restart() {
        let dir = TempDir::new().unwrap();
        let mut updater = installing(&dir);
        updater.handle(Event::Installed(Ok(())), true, NOW);
        let asked = Instant::now();
        updater.ask_restart(asked);
        assert!(!updater.confirm_restart(asked + Duration::from_millis(400)));
        assert_eq!(updater.status(), &Status::ConfirmRestart);
    }

    /// As when the terminal guake2 was started from has closed. Runs the tests that report
    /// failures again, in a process that cannot write to stderr.
    #[test]
    fn failures_without_a_working_stderr_do_not_crash() {
        for test in ["a_failed_automatic_check_is_silent", "an_install_failure_shows"] {
            let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([test, "--nocapture"])
                .stderr(full)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && text.contains("1 passed"), "{text}");
        }
    }

    #[test]
    fn unsupported_copies_say_so() {
        let dir = TempDir::new().unwrap();
        let mut updater = Updater::new(dir.path().join("update.json"), false, true, || {});
        assert_eq!(updater.request_check(), None);
        assert_eq!(updater.status(), &Status::Unsupported);
        updater.dismiss();
        assert_eq!(updater.status(), &Status::Idle);
    }

    #[test]
    fn a_crashed_job_still_reports() {
        let result: Result<()> = finish_anyway(|| panic!("this panic is part of the test"));
        assert!(result.is_err());
    }
}
