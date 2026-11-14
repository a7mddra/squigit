mod devices;
mod sessions;

use anyhow::{ensure, Result};
use evdev::EventType;
use sessions::{Session, Sessions};
use squigit_input::{Action, Gesture, Kind, PROTOCOL, SOCKET};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant, UNIX_EPOCH};

struct Client {
    socket: UnixStream,
    uid: u32,
    session: Session,
    allowed: bool,
    alive: bool,
    gesture: Gesture,
}

impl Client {
    fn send(&mut self, value: &str) {
        if self.alive && self.socket.write_all(value.as_bytes()).is_err() {
            self.alive = false;
        }
    }

    fn action(&mut self, action: Option<Action>) {
        if let Some(action) = action {
            self.send(action.wire());
        }
    }

    fn reset(&mut self, devices: &HashMap<std::path::PathBuf, devices::Device>) {
        match devices::baseline(devices, &self.session.seat) {
            Ok(keys) => {
                let action = self.gesture.synchronize(keys);
                self.action(action);
            }
            Err(_) => {
                self.send("hide\n");
                let _ = self.gesture.cancel();
            }
        }
    }
}

fn credentials(socket: &UnixStream) -> Result<libc::ucred> {
    let mut value: libc::ucred = unsafe { std::mem::zeroed() };
    let mut length = size_of::<libc::ucred>() as libc::socklen_t;
    ensure!(
        unsafe {
            libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut value as *mut libc::ucred).cast(),
                &mut length,
            )
        } == 0,
        "Could not authenticate input client"
    );
    ensure!(
        value.uid != 0 && value.pid > 0,
        "Input client must be a desktop user"
    );
    Ok(value)
}

pub fn run() -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "The input helper must run through its system service"
    );
    fs::create_dir_all("/run/squigit")?;
    let directory = fs::symlink_metadata("/run/squigit")?;
    ensure!(
        directory.is_dir() && directory.uid() == 0 && directory.mode() & 0o022 == 0,
        "Unsafe input runtime directory"
    );
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open("/run/squigit/input.lock")?;
    ensure!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
        "The input helper is already running"
    );
    if let Ok(metadata) = fs::symlink_metadata(SOCKET) {
        ensure!(
            metadata.file_type().is_socket() && metadata.uid() == 0,
            "Unsafe input socket"
        );
        fs::remove_file(SOCKET)?;
    }
    let listener = UnixListener::bind(SOCKET)?;
    fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o666))?;
    listener.set_nonblocking(true)?;
    let sessions = Sessions::connect()?;
    let mut clients: Vec<Client> = Vec::new();
    let mut devices = HashMap::new();
    let mut next_id = 0;
    let mut session_check = Instant::now();
    let mut device_check: Option<Instant> = None;
    loop {
        for _ in 0..16 {
            let socket = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            let Ok(peer) = credentials(&socket) else {
                continue;
            };
            if clients.len() >= 16
                || clients
                    .iter()
                    .any(|client| client.uid == peer.uid && client.alive)
            {
                continue;
            }
            let Ok(session) = sessions.resolve(peer.uid, peer.pid as u32) else {
                continue;
            };
            socket.set_nonblocking(true)?;
            let allowed = sessions.allowed(&session, peer.uid);
            let mut client = Client {
                socket,
                uid: peer.uid,
                session,
                allowed,
                alive: true,
                gesture: Gesture::default(),
            };
            client.send(&format!("{PROTOCOL}\n"));
            client.send(if allowed { "ready\n" } else { "suspended\n" });
            client.reset(&devices);
            clients.push(client);
            device_check = None;
        }
        if session_check.elapsed() >= Duration::from_millis(200) {
            session_check = Instant::now();
            for client in &mut clients {
                let allowed = sessions.allowed(&client.session, client.uid);
                if allowed != client.allowed {
                    client.allowed = allowed;
                    let action = client.gesture.cancel();
                    client.action(action);
                    client.send(if allowed { "ready\n" } else { "suspended\n" });
                    if allowed {
                        client.reset(&devices);
                    }
                }
                client.send("ping\n");
            }
            clients.retain(|client| client.alive);
        }
        let seats = clients
            .iter()
            .filter(|client| client.allowed && client.alive)
            .map(|client| client.session.seat.clone())
            .collect::<HashSet<_>>();
        devices.retain(|_, device: &mut devices::Device| seats.contains(&device.seat));
        if seats.is_empty() {
            devices.clear();
            device_check = None;
            wait(&listener, &devices)?;
            continue;
        }
        if device_check.is_none_or(|last| last.elapsed() >= Duration::from_secs(2)) {
            device_check = Some(Instant::now());
            match devices::discover(&mut devices, &mut next_id, &seats) {
                Ok(changed) if changed => {
                    for client in &mut clients {
                        client.reset(&devices);
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    for client in &mut clients {
                        client.send("hide\n");
                    }
                    return Err(error.context("Could not observe input devices"));
                }
            }
        }
        let batch = match devices::read(&mut devices) {
            Ok(batch) => batch,
            Err(_) => {
                for client in &mut clients {
                    let action = client.gesture.cancel();
                    client.action(action);
                }
                devices.clear();
                device_check = None;
                continue;
            }
        };
        if batch.iter().any(|(_, _, event)| {
            event.event_type() == EventType::SYNCHRONIZATION && event.code() == 3
        }) {
            for client in &mut clients {
                let action = client.gesture.cancel();
                client.action(action);
            }
            devices.clear();
            device_check = None;
            continue;
        }
        for (device, seat, event) in batch {
            if event.event_type() != EventType::KEY
                || !devices::relevant(event.code())
                || !matches!(event.value(), 0 | 1)
            {
                continue;
            }
            let kind = match event.code() {
                42 => Kind::Shift,
                125 => Kind::Trigger,
                _ => Kind::Other,
            };
            let time = event
                .timestamp()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            for client in clients
                .iter_mut()
                .filter(|client| client.alive && client.allowed && client.session.seat == seat)
            {
                let action = client.gesture.input(
                    devices::identity(device, event.code()),
                    kind,
                    event.value() == 1,
                    time,
                );
                client.action(action);
            }
        }
        wait(&listener, &devices)?;
    }
}

fn wait(
    listener: &UnixListener,
    devices: &HashMap<std::path::PathBuf, devices::Device>,
) -> io::Result<()> {
    let mut descriptors = Vec::with_capacity(devices.len() + 1);
    descriptors.push(libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    });
    descriptors.extend(devices.values().map(|device| libc::pollfd {
        fd: device.raw.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    }));
    if unsafe {
        libc::poll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            200,
        )
    } < 0
    {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(())
}
