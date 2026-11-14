use anyhow::Result;
use evdev::{raw_stream::RawDevice, EventType, InputEvent};
use std::collections::{HashMap, HashSet};
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;

pub struct Device {
    pub raw: RawDevice,
    pub id: u64,
    pub seat: String,
}

pub fn discover(
    devices: &mut HashMap<PathBuf, Device>,
    next_id: &mut u64,
    seats: &HashSet<String>,
) -> Result<bool> {
    let mut enumerator = udev::Enumerator::new()?;
    enumerator.match_subsystem("input")?;
    let mut present = Vec::new();
    let mut changed = false;
    for item in enumerator.scan_devices()? {
        let Some(node) = item.devnode() else { continue };
        if !node
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"event"))
        {
            continue;
        }
        let seat = item
            .property_value("ID_SEAT")
            .and_then(|value| value.to_str())
            .unwrap_or("seat0");
        if !seats.contains(seat) {
            continue;
        }
        present.push(node.to_owned());
        if devices.contains_key(node) {
            continue;
        }
        let raw = match std::fs::OpenOptions::new()
            .read(true)
            .open(node)
            .and_then(|file| RawDevice::from_fd(file.into()))
        {
            Ok(raw) => raw,
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || matches!(error.raw_os_error(), Some(libc::ENODEV | libc::ENXIO)) =>
            {
                continue
            }
            Err(error) => return Err(error.into()),
        };
        if !raw.supported_events().contains(EventType::KEY) {
            continue;
        }
        let fd = raw.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error().into());
        }
        let clock: libc::c_int = libc::CLOCK_MONOTONIC;
        let request = libc::_IOW::<libc::c_int>(b'E' as u32, 0xa0);
        if unsafe { libc::ioctl(fd, request as libc::c_ulong, &clock) } < 0 {
            return Err(io::Error::last_os_error().into());
        }
        *next_id += 1;
        devices.insert(
            node.to_owned(),
            Device {
                raw,
                id: *next_id,
                seat: seat.to_owned(),
            },
        );
        changed = true;
    }
    devices.retain(|path, _| {
        let keep = present.contains(path);
        changed |= !keep;
        keep
    });
    Ok(changed)
}

pub fn identity(device: u64, code: u16) -> u64 {
    (device << 16) | u64::from(code)
}

pub fn relevant(code: u16) -> bool {
    code < 0x100 || code >= 0x160 || (0x110..=0x117).contains(&code)
}

pub fn baseline(devices: &HashMap<PathBuf, Device>, seat: &str) -> Result<Vec<u64>> {
    let mut keys = Vec::new();
    for device in devices.values().filter(|device| device.seat == seat) {
        keys.extend(
            device
                .raw
                .get_key_state()?
                .iter()
                .filter(|key| relevant(key.0))
                .map(|key| identity(device.id, key.0)),
        );
    }
    Ok(keys)
}

pub fn read(devices: &mut HashMap<PathBuf, Device>) -> io::Result<Vec<(u64, String, InputEvent)>> {
    let mut events = Vec::new();
    for device in devices.values_mut() {
        match device.raw.fetch_events() {
            Ok(batch) => events.extend(batch.map(|event| (device.id, device.seat.clone(), event))),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error),
        }
    }
    events.sort_by_key(|event| event.2.timestamp());
    Ok(events)
}
