use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::mpsc::{self, SyncSender};
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, Proxy};

const UUID: &str = "squigit-shortcut-probe@io.github.a7mddra.squigit";
const BUS_NAME: &str = "io.github.a7mddra.squigit.ShortcutProbe";
const OBJECT_PATH: &str = "/io/github/a7mddra/squigit/ShortcutProbe";
const FILES: &[(&str, &str)] = &[
    (
        "metadata.json",
        include_str!("../../resources/desktop/gnome/metadata.json"),
    ),
    (
        "extension.js",
        include_str!("../../resources/desktop/gnome/extension.js"),
    ),
    (
        "gesture.js",
        include_str!("../../resources/desktop/gnome/gesture.js"),
    ),
    (
        "setup.js",
        include_str!("../../resources/desktop/gnome/setup.js"),
    ),
];

pub fn probe(arguments: &[String]) -> Result<()> {
    ensure!(
        arguments.len() <= 1,
        "Usage: squigit --shortcut-probe [install|listen|status|remove]"
    );
    match arguments.first().map(String::as_str).unwrap_or("listen") {
        "install" => install(),
        "listen" => listen(),
        "status" => status(),
        "remove" => remove(),
        _ => anyhow::bail!("Usage: squigit --shortcut-probe [install|listen|status|remove]"),
    }
}

fn extension_dir() -> Result<PathBuf> {
    Ok(dirs::data_dir()
        .context("Could not find the user data directory")?
        .join("gnome-shell/extensions")
        .join(UUID))
}

fn require_session() -> Result<()> {
    let release = std::fs::read_to_string("/etc/os-release")?;
    let distribution = release
        .lines()
        .find_map(|line| line.strip_prefix("ID="))
        .unwrap_or("")
        .trim_matches(['\'', '"']);
    ensure!(
        matches!(distribution, "ubuntu" | "fedora"),
        "Automatic shortcut integration is limited to Ubuntu and Fedora"
    );
    let desktop = [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ]
    .map(|key| std::env::var(key).unwrap_or_default())
    .join(":")
    .to_lowercase();
    ensure!(
        desktop.contains("gnome") || desktop.contains("ubuntu"),
        "This feasibility probe requires a GNOME desktop session"
    );
    ensure!(
        std::env::var("XDG_SESSION_TYPE").is_ok_and(|value| value == "wayland"),
        "This feasibility probe requires a Wayland session"
    );
    let output = checked(Command::new("gnome-shell").arg("--version"))?;
    let version = String::from_utf8_lossy(&output.stdout);
    let metadata: Value = serde_json::from_str(FILES[0].1)?;
    let supported = metadata["shell-version"]
        .as_array()
        .context("Missing prototype GNOME versions")?;
    let major = version
        .split_whitespace()
        .find_map(|part| {
            part.split('.')
                .next()
                .filter(|part| part.parse::<u32>().is_ok())
        })
        .context("Could not determine the GNOME Shell version")?;
    ensure!(
        supported.iter().any(|value| value.as_str() == Some(major)),
        "The current prototype targets GNOME 46; {version} needs a separate API review"
    );
    Ok(())
}

fn checked(command: &mut Command) -> Result<Output> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .output()
        .with_context(|| format!("Could not run {program}"))?;
    ensure!(
        output.status.success(),
        "{program} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output)
}

fn configure(action: &str) -> Result<()> {
    let mut script = tempfile::Builder::new().suffix(".js").tempfile()?;
    script.write_all(FILES[3].1.as_bytes())?;
    script.flush()?;
    checked(
        Command::new("gjs")
            .arg("--module")
            .arg(script.path())
            .args([action, UUID]),
    )?;
    Ok(())
}

fn extension_action(method: &str) -> Result<bool> {
    let connection = Connection::session()?;
    let proxy = Proxy::new(
        &connection,
        "org.gnome.Shell",
        "/org/gnome/Shell",
        "org.gnome.Shell.Extensions",
    )?;
    Ok(proxy.call(method, &(UUID,))?)
}

fn install() -> Result<()> {
    require_session()?;
    let directory = extension_dir()?;
    std::fs::create_dir_all(&directory)?;
    let mut changed = false;
    for (name, contents) in FILES {
        let destination = directory.join(name);
        if std::fs::read_to_string(&destination).is_ok_and(|current| current == *contents) {
            continue;
        }
        let mut file = tempfile::NamedTempFile::new_in(&directory)?;
        file.write_all(contents.as_bytes())?;
        file.flush()?;
        file.persist(&destination)
            .with_context(|| format!("Could not install {}", destination.display()))?;
        changed = true;
    }
    configure("enable")?;
    let enabled = extension_action("EnableExtension").unwrap_or(false);
    println!(
        "Installed the Squigit shortcut probe in {}",
        directory.display()
    );
    if enabled && !changed {
        println!("The extension is enabled. Run squigit --shortcut-probe listen.");
    } else {
        println!("Log out and back into Wayland, then run squigit --shortcut-probe listen.");
    }
    println!("Input observation is active only while the probe listener runs.");
    Ok(())
}

fn status() -> Result<()> {
    let directory = extension_dir()?;
    let current = FILES.iter().all(|(name, contents)| {
        std::fs::read_to_string(directory.join(name)).is_ok_and(|current| current == *contents)
    });
    println!("Prototype files current: {current}");
    println!("Prototype directory: {}", directory.display());
    let output = Command::new("gnome-extensions")
        .args(["info", UUID])
        .output()
        .context("Could not inspect GNOME extensions")?;
    io::stdout().write_all(&output.stdout)?;
    if !output.status.success() {
        println!("The prototype is not loaded in this Shell session. Installation may require a logout/login.");
        io::stderr().write_all(&output.stderr)?;
    }
    Ok(())
}

fn remove() -> Result<()> {
    if let Err(error) = extension_action("DisableExtension") {
        eprintln!("[squigit] The running extension could not be disabled: {error:#}. Log out to unload it.");
    }
    configure("disable")?;
    let directory = extension_dir()?;
    for (name, _) in FILES {
        match std::fs::remove_file(directory.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    if directory.is_dir() && std::fs::read_dir(&directory)?.next().is_none() {
        std::fs::remove_dir(&directory)?;
    }
    println!("Removed the Squigit shortcut probe and its enabled-extension entry.");
    Ok(())
}

struct Probe {
    sender: SyncSender<Value>,
}

#[zbus::interface(name = "io.github.a7mddra.squigit.ShortcutProbe")]
impl Probe {
    fn report(&self, payload: &str) -> zbus::fdo::Result<()> {
        if payload.len() > 16_384 {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "Probe report is too large".into(),
            ));
        }
        let value = serde_json::from_str::<Value>(payload)
            .map_err(|error| zbus::fdo::Error::InvalidArgs(error.to_string()))?;
        if !value.is_object() {
            return Err(zbus::fdo::Error::InvalidArgs(
                "Expected a JSON object".into(),
            ));
        }
        self.sender
            .try_send(value)
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))
    }
}

fn listen() -> Result<()> {
    require_session()?;
    let directory = extension_dir()?;
    ensure!(
        FILES.iter().all(|(name, contents)| {
            std::fs::read_to_string(directory.join(name)).is_ok_and(|current| current == *contents)
        }),
        "Install the current prototype with squigit --shortcut-probe install first"
    );
    let (sender, receiver) = mpsc::sync_channel(256);
    let _connection = Builder::session()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, Probe { sender })?
        .build()
        .context("Could not start the shortcut probe; another listener may already be running")?;
    eprintln!("[squigit] Shortcut probe listening. Press Ctrl+C to stop.");
    eprintln!("[squigit] Focus a native Wayland app, hold Left Shift, tap Left Super, then release Shift.");
    eprintln!("[squigit] This is an input diagnostic; it does not open the wheel. No text or application titles are recorded.");
    eprintln!("[squigit] No reports means the extension is not active. Check squigit --shortcut-probe status.");
    let stdout = io::stdout();
    let mut output = stdout.lock();
    for report in receiver {
        serde_json::to_writer(&mut output, &report)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}
