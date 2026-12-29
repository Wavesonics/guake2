//! Runs against a private session bus, never the user's own.
use guake2::remote::{self, Command};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::Duration;

struct Bus(Child);
impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn private_bus() -> Bus {
    let mut child = std::process::Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon is installed");
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut address).unwrap();
    // SAFETY: this file has a single test, so no other thread reads the environment.
    unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address.trim()) };
    Bus(child)
}

#[test]
fn commands_reach_the_single_running_instance() {
    let _bus = private_bus();
    assert_eq!(remote::call("Toggle").unwrap_err(), "guake2 is not running");

    let (tx, rx) = mpsc::channel();
    let (woke_tx, woke_rx) = mpsc::channel();
    let server = remote::serve(tx.clone(), move || woke_tx.send(()).unwrap()).unwrap();

    for (method, command) in [
        ("Toggle", Command::Toggle),
        ("Show", Command::Show),
        ("Hide", Command::Hide),
        ("CheckForUpdates", Command::CheckForUpdates),
        ("Quit", Command::Quit),
    ] {
        remote::call(method).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), command);
        woke_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    let second = remote::serve(tx, || {});
    assert!(matches!(second, Err(remote::ServeError::AlreadyRunning)), "{:?}", second.err());

    // This bus has no desktop to set up the shortcut.
    server.bind_toggle("F12");
    let Ok(Command::Notice(text)) = rx.recv_timeout(Duration::from_secs(2)) else {
        panic!("no notice about the shortcut")
    };
    assert!(text.contains("guake2 toggle"), "{text}");

    drop(server);
    assert_eq!(remote::call("Toggle").unwrap_err(), "guake2 is not running");
}
