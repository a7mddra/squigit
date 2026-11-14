use anyhow::{ensure, Context, Result};
use std::time::Duration;
use zbus::blocking::{connection::Builder, Connection, Proxy};
use zbus::zvariant::OwnedObjectPath;

pub struct Sessions(Connection);

pub struct Session {
    pub path: OwnedObjectPath,
    pub seat: String,
}

impl Sessions {
    pub fn connect() -> Result<Self> {
        Ok(Self(
            Builder::system()?
                .method_timeout(Duration::from_secs(1))
                .build()?,
        ))
    }

    pub fn resolve(&self, uid: u32, pid: u32) -> Result<Session> {
        let manager = Proxy::new(
            &self.0,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )?;
        let by_pid: zbus::Result<OwnedObjectPath> = manager.call("GetSessionByPID", &(pid,));
        if let Ok(path) = by_pid {
            if let Ok(session) = self.inspect(path, uid) {
                return Ok(session);
            }
        }
        let entries: Vec<(String, u32, String, String, OwnedObjectPath)> =
            manager.call("ListSessions", &())?;
        let mut matches = entries
            .into_iter()
            .filter(|entry| entry.1 == uid)
            .filter_map(|entry| self.inspect(entry.4, uid).ok())
            .collect::<Vec<_>>();
        ensure!(
            matches.len() == 1,
            "No unique active local graphical session"
        );
        matches.pop().context("No graphical session")
    }

    fn inspect(&self, path: OwnedObjectPath, uid: u32) -> Result<Session> {
        let proxy = self.proxy(&path)?;
        let user: (u32, OwnedObjectPath) = proxy.get_property("User")?;
        let remote: bool = proxy.get_property("Remote")?;
        let active: bool = proxy.get_property("Active")?;
        let kind: String = proxy.get_property("Type")?;
        let seat: (String, OwnedObjectPath) = proxy.get_property("Seat")?;
        ensure!(
            user.0 == uid
                && !remote
                && active
                && matches!(kind.as_str(), "wayland" | "x11")
                && !seat.0.is_empty(),
            "Not an active local graphical session"
        );
        drop(proxy);
        Ok(Session { path, seat: seat.0 })
    }

    pub fn allowed(&self, session: &Session, uid: u32) -> bool {
        (|| -> Result<bool> {
            let proxy = self.proxy(&session.path)?;
            let active: bool = proxy.get_property("Active")?;
            let locked: bool = proxy.get_property("LockedHint")?;
            let user: (u32, OwnedObjectPath) = proxy.get_property("User")?;
            Ok(active && !locked && user.0 == uid)
        })()
        .unwrap_or(false)
    }

    fn proxy<'a>(&'a self, path: &'a OwnedObjectPath) -> Result<Proxy<'a>> {
        Ok(Proxy::new(
            &self.0,
            "org.freedesktop.login1",
            path.as_str(),
            "org.freedesktop.login1.Session",
        )?)
    }
}
