use super::desktop::Desktop;
use crate::shortcuts::Control;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

const INSTALLER_PATH: &str = "/usr/local/libexec/squigit-shortcut-setup";
const POLICY_PATH: &str = "/usr/share/polkit-1/actions/org.squigit.shortcuts.policy";
const INSTALLER: &[u8] = include_bytes!("../../../resources/polkit/squigit-shortcut-setup");
const POLICY: &[u8] = include_bytes!("../../../resources/polkit/org.squigit.shortcuts.policy");
const UNIT: &[u8] = include_bytes!("../../../resources/shortcuts/linux/squigit-input.service");

fn helper() -> Result<PathBuf> {
    let executable = std::env::current_exe()?;
    #[cfg(feature = "development")]
    let path = executable.with_file_name("squigit-input");
    #[cfg(not(feature = "development"))]
    let path = executable
        .parent()
        .context("Missing application directory")?
        .join("_internal/squigit-input");
    ensure!(
        path.is_file(),
        "The private Squigit input helper is missing from {}",
        path.display()
    );
    Ok(path)
}

pub fn install(desktop: &Desktop, control: &Control) -> Result<()> {
    desktop.install()?;
    let source = helper()?;
    let bytes = std::fs::read(&source)?;
    let current = std::fs::read("/usr/local/libexec/squigit-input");
    let service = std::fs::read("/etc/systemd/system/squigit-input.service");
    if current.is_ok_and(|current| Sha256::digest(current) == Sha256::digest(&bytes))
        && service.is_ok_and(|current| current == UNIT)
        && std::fs::read(INSTALLER_PATH).is_ok_and(|current| current == INSTALLER)
        && std::fs::read(POLICY_PATH).is_ok_and(|current| current == POLICY)
        && Command::new("systemctl")
            .args(["is-active", "--quiet", "squigit-input.service"])
            .status()
            .is_ok_and(|status| status.success())
    {
        return Ok(());
    }
    elevate(Some(source), control)
}

fn elevate(source: Option<PathBuf>, control: &Control) -> Result<()> {
    let bootstrap = ![INSTALLER_PATH, POLICY_PATH].iter().all(|path| {
        std::fs::symlink_metadata(path).is_ok_and(|metadata| {
            metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0
        })
    });
    let operation = if source.is_none() {
        "remove"
    } else if std::path::Path::new("/usr/local/libexec/squigit-input").is_file() {
        "update"
    } else {
        "install"
    };
    let mut permission = Command::new(std::env::current_exe()?);
    permission.args(["--shortcut-permission", operation]);
    if bootstrap {
        permission.arg("bootstrap");
    }
    ensure!(
        wait(permission.spawn()?, control)?,
        "Shortcut setup skipped; use Enable shortcut in the tray when you are ready"
    );
    let directory = tempfile::Builder::new()
        .prefix("squigit-shortcut-")
        .tempdir()?;
    let script = directory.path().join("squigit-shortcut-setup");
    std::fs::write(&script, INSTALLER)?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    let mut command = Command::new("pkexec");
    command.arg(if bootstrap {
        script.as_path()
    } else {
        std::path::Path::new(INSTALLER_PATH)
    });
    if let Some(source) = source {
        std::fs::copy(source, directory.path().join("squigit-input"))?;
        std::fs::write(directory.path().join("squigit-input.service"), UNIT)?;
        std::fs::write(
            directory.path().join("org.squigit.shortcuts.policy"),
            POLICY,
        )?;
        command.arg("install").arg(directory.path());
    } else {
        command.arg("remove");
    }
    eprintln!(
        "[squigit] Requesting administrator approval to {operation} the Squigit shortcut helper."
    );
    ensure!(
        wait(
            command
                .spawn()
                .context("Could not request administrator authorization")?,
            control
        )?,
        "Administrator setup was cancelled or failed; use Enable shortcut in the tray to retry"
    );
    Ok(())
}

fn wait(mut child: Child, control: &Control) -> Result<bool> {
    loop {
        if control.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Shortcut setup cancelled");
        }
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

pub fn command(arguments: &[String]) -> Result<()> {
    ensure!(
        arguments.len() <= 1,
        "Usage: squigit --shortcut-setup [install|remove|status]"
    );
    let desktop = Desktop::detect()?;
    let control = Control {
        stop: AtomicBool::new(false),
        retry: AtomicBool::new(false),
    };
    match arguments.first().map(String::as_str).unwrap_or("install") {
        "install" => {
            install(&desktop, &control)?;
            println!(
                "Shortcut setup complete. Desktop helper ready: {}",
                desktop.ready()?
            );
        }
        "remove" => {
            elevate(None, &control)?;
            desktop.remove()?;
            println!("Removed Squigit's shortcut helpers.");
        }
        "status" => {
            println!("Desktop helper ready: {}", desktop.ready()?);
            let output = Command::new("systemctl")
                .args(["is-active", "squigit-input.service"])
                .output()?;
            std::io::stdout().write_all(&output.stdout)?;
        }
        _ => anyhow::bail!("Usage: squigit --shortcut-setup [install|remove|status]"),
    }
    Ok(())
}
