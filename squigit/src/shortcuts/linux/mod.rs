mod desktop;
pub(super) mod permission;
pub(super) mod settings;
pub(super) mod setup;

use super::{Control, Event};
use anyhow::{ensure, Context, Result};
use squigit_input::{Action, PROTOCOL, SOCKET};
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

pub(super) fn run(control: &Control, events: &Sender<Event>) -> Result<()> {
    let desktop = desktop::Desktop::detect()?;
    setup::install(&desktop, control)?;
    ensure!(
        desktop.ready()?,
        "Log out and back in to load Squigit's desktop helper, then start Squigit again"
    );
    let mut reported = false;
    while !control.stopped() && !control.retry.load(Ordering::Acquire) {
        match listen(control, events, &desktop) {
            Ok(()) => return Ok(()),
            Err(error) => {
                control.set_status(settings::Status::Disconnected);
                let _ = events.send(Event::Action(Action::Hide));
                if !reported {
                    let _ = events.send(Event::Unavailable(format!("{error:#}")));
                    reported = true;
                }
                for _ in 0..20 {
                    if control.stopped() {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    Ok(())
}

fn listen(control: &Control, events: &Sender<Event>, desktop: &desktop::Desktop) -> Result<()> {
    let metadata = std::fs::symlink_metadata(SOCKET).context(
        "The Squigit input service is not running; use Enable shortcut in General settings",
    )?;
    ensure!(
        metadata.file_type().is_socket() && metadata.uid() == 0,
        "The input service socket is not trusted"
    );
    let socket = UnixStream::connect(SOCKET)?;
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    ensure!(
        line.trim_end() == PROTOCOL,
        "The installed input helper needs an update"
    );
    let mut available = false;
    let mut placement_ready = true;
    let mut ticks = 0_u32;
    eprintln!("[squigit] Global shortcut connected: hold Left Shift and tap Left Super");
    while !control.stopped() && !control.retry.load(Ordering::Acquire) {
        line.clear();
        ensure!(
            reader.read_line(&mut line)? > 0,
            "The input service disconnected"
        );
        ensure!(line.len() <= 64, "Invalid input service message");
        match line.trim_end() {
            "ready" => {
                available = true;
                control.set_status(if placement_ready {
                    settings::Status::Connected
                } else {
                    settings::Status::Disconnected
                });
            }
            "suspended" => {
                available = false;
                control.set_status(settings::Status::Suspended);
                let _ = events.send(Event::Action(Action::Hide));
            }
            "show" if available && placement_ready => {
                events.send(Event::Action(Action::Show))?;
            }
            "hide" => {
                events.send(Event::Action(Action::Hide))?;
            }
            "ping" => {
                ticks += 1;
                if available && ticks % 10 == 0 {
                    placement_ready = desktop.ready().unwrap_or(false);
                    control.set_status(if placement_ready {
                        settings::Status::Connected
                    } else {
                        settings::Status::Disconnected
                    });
                    if !placement_ready {
                        events.send(Event::Action(Action::Hide))?;
                    }
                }
            }
            "show" => {}
            _ => anyhow::bail!("Invalid input service message"),
        }
    }
    let _ = events.send(Event::Action(Action::Hide));
    Ok(())
}
