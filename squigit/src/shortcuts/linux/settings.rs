use crate::shortcuts::Control;
use anyhow::{bail, Result};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;
use zbus::blocking::{connection::Builder, fdo::DBusProxy, Connection, Proxy};

const NAME: &str = "io.github.a7mddra.squigit.Shortcuts";
const PATH: &str = "/io/github/a7mddra/squigit/Shortcuts";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Connecting,
    Connected,
    Suspended,
    Disconnected,
}

impl Status {
    fn wire(self) -> &'static str {
        match self {
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Suspended => "suspended",
            Self::Disconnected => "disconnected",
        }
    }
}

struct Settings {
    control: Arc<Control>,
}

#[zbus::interface(name = "io.github.a7mddra.squigit.Shortcuts")]
impl Settings {
    fn state(&self) -> String {
        self.control.status.lock().unwrap().wire().into()
    }

    fn enable(&self) {
        let mut status = self.control.status.lock().unwrap();
        if *status == Status::Disconnected && !self.control.stopped() {
            *status = Status::Connecting;
            self.control.retry.store(true, Ordering::Release);
        }
    }
}

pub(crate) fn serve(control: Arc<Control>) -> zbus::Result<Connection> {
    Builder::session()?
        .serve_at(PATH, Settings { control })?
        .name(NAME)?
        .build()
}

fn connection() -> zbus::Result<Connection> {
    Builder::session()?
        .method_timeout(Duration::from_secs(2))
        .build()
}

fn running(connection: &Connection) -> zbus::Result<bool> {
    Ok(DBusProxy::new(connection)?.name_has_owner(NAME.try_into()?)?)
}

pub(crate) fn status() -> Result<Status> {
    let connection = connection()?;
    if !running(&connection)? {
        return Ok(Status::Disconnected);
    }
    let proxy = Proxy::new(&connection, NAME, PATH, NAME)?;
    let state: String = proxy.call("State", &())?;
    Ok(match state.as_str() {
        "connecting" => Status::Connecting,
        "connected" => Status::Connected,
        "suspended" => Status::Suspended,
        "disconnected" => Status::Disconnected,
        _ => bail!("Unrecognized Squigit shortcut connection state"),
    })
}

pub(crate) fn enable() -> Result<()> {
    let connection = connection()?;
    if running(&connection)? {
        let proxy = Proxy::new(&connection, NAME, PATH, NAME)?;
        let _: () = proxy.call("Enable", &())?;
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(child.wait());
    });
    for _ in 0..100 {
        if running(&connection)? {
            return Ok(());
        }
        if receiver.try_recv().is_ok() {
            bail!("Could not start Squigit; start the tray application and try again");
        }
        thread::sleep(Duration::from_millis(100));
    }
    bail!("Squigit is still starting; try Enable shortcut again in a moment")
}
