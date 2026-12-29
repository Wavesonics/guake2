//! D-Bus control of the running instance. Owning the bus name makes the app single-instance.
use crate::shortcut::portal_trigger;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use tokio::runtime::Runtime;
use zbus::{Connection, connection};

pub const APP_ID: &str = "io.github.guake2.Guake2";
const OBJECT_PATH: &str = "/io/github/guake2/Guake2";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Hide,
    CheckForUpdates,
    Quit,
    /// A message to show the user.
    Notice(String),
}

#[derive(Debug)]
pub enum ServeError {
    AlreadyRunning,
    Other(String),
}

/// Sends commands to the app and wakes its event loop.
#[derive(Clone)]
pub struct Outbox {
    tx: Sender<Command>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Outbox {
    fn send(&self, command: Command) {
        if self.tx.send(command).is_ok() {
            (self.wake)();
        }
    }
}

struct Service(Outbox);

#[zbus::interface(name = "io.github.guake2.Guake2")]
impl Service {
    fn toggle(&self) {
        self.0.send(Command::Toggle);
    }
    fn show(&self) {
        self.0.send(Command::Show);
    }
    fn hide(&self) {
        self.0.send(Command::Hide);
    }
    fn check_for_updates(&self) {
        self.0.send(Command::CheckForUpdates);
    }
    fn quit(&self) {
        self.0.send(Command::Quit);
    }
}

/// Keeps the service on the bus until dropped.
pub struct Remote {
    connection: Option<Connection>,
    runtime: Runtime,
    outbox: Outbox,
}

impl Remote {
    /// Asks the desktop to toggle the window on `shortcut`. GNOME asks the user the first time.
    pub fn bind_toggle(&self, shortcut: &str) {
        let Some(connection) = self.connection.clone() else { return };
        let outbox = self.outbox.clone();
        let shortcut = shortcut.to_owned();
        self.runtime.spawn(async move {
            if let Err(e) = forward_toggles(connection, &shortcut, &outbox).await {
                eprintln!("guake2: shortcut portal: {e}");
                outbox.send(Command::Notice(format!(
                    "Could not set up the {shortcut} shortcut. In GNOME Settings > Keyboard, \
                     add a custom shortcut that runs: guake2 toggle"
                )));
            }
        });
    }
}

/// Runs until the desktop ends the session.
async fn forward_toggles(
    connection: Connection,
    shortcut: &str,
    outbox: &Outbox,
) -> Result<(), ashpd::Error> {
    let app_id = APP_ID.parse().expect("the app id is valid");
    ashpd::register_host_app_with_connection(connection.clone(), app_id).await?;
    let portal = GlobalShortcuts::with_connection(connection).await?;
    let session = portal.create_session(Default::default()).await?;
    let mut activated = portal.receive_activated().await?;
    let trigger = portal_trigger(shortcut);
    let toggle =
        NewShortcut::new("toggle", "Show or hide the terminal").preferred_trigger(&*trigger);
    let bound = portal.bind_shortcuts(&session, &[toggle], None, Default::default()).await?;
    if bound.response()?.shortcuts().is_empty() {
        return Err(ashpd::Error::NoResponse);
    }
    while activated.next().await.is_some() {
        outbox.send(Command::Toggle);
    }
    Ok(())
}

impl Drop for Remote {
    fn drop(&mut self) {
        if let Some(connection) = self.connection.take() {
            let _ = self.runtime.block_on(connection.close());
        }
    }
}

pub fn serve(
    tx: Sender<Command>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<Remote, ServeError> {
    let other = |e: &dyn std::fmt::Display| ServeError::Other(e.to_string());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|e| other(&e))?;
    let outbox = Outbox { tx, wake: Arc::new(wake) };
    let connection = runtime
        .block_on(
            connection::Builder::session()
                .serve_at(OBJECT_PATH, Service(outbox.clone()))
                .name(APP_ID)
                .allow_name_replacements(false)
                .replace_existing_names(false)
                .build(),
        )
        .map_err(|e| match e {
            zbus::Error::NameTaken => ServeError::AlreadyRunning,
            e => other(&e),
        })?;
    Ok(Remote { connection: Some(connection), runtime, outbox })
}

/// Calls a method on the running instance.
pub fn call(method: &str) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let result = runtime.block_on(async {
        Connection::session()
            .await?
            .call_method(Some(APP_ID), OBJECT_PATH, Some(APP_ID), method, &())
            .await
    });
    match result {
        Ok(_) => Ok(()),
        Err(e) if e.to_string().contains("DBus.Error.ServiceUnknown") => {
            Err("guake2 is not running".into())
        }
        Err(e) => Err(e.to_string()),
    }
}
