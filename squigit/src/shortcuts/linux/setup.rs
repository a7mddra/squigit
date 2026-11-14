use super::desktop::Desktop;
use crate::shortcuts::Control;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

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
        && service.is_ok_and(|current| {
            current == include_bytes!("../../../resources/shortcuts/linux/squigit-input.service")
        })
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
    let directory = tempfile::tempdir()?;
    let script = directory.path().join("install.sh");
    let unit = directory.path().join("squigit-input.service");
    std::fs::write(
        &script,
        include_bytes!("../../../resources/shortcuts/linux/install.sh"),
    )?;
    std::fs::write(
        &unit,
        include_bytes!("../../../resources/shortcuts/linux/squigit-input.service"),
    )?;
    let mut command = Command::new("pkexec");
    command.arg("/bin/sh").arg(&script);
    if let Some(source) = source {
        command.arg(source).arg(&unit);
    } else {
        command.arg("remove");
    }
    eprintln!("[squigit] Administrator authorization is needed to configure the global shortcut input service.");
    let mut child = command
        .spawn()
        .context("Could not request administrator authorization")?;
    loop {
        if control.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Shortcut setup cancelled");
        }
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Administrator setup was cancelled or failed; use Enable shortcut in the tray to retry");
            return Ok(());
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
