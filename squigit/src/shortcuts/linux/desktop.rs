use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::process::Command;
use zbus::blocking::{Connection, Proxy};

const UUID: &str = "squigit@io.github.a7mddra.squigit";
const GNOME: &[(&str, &str)] = &[
    (
        "metadata.json",
        include_str!("../../../resources/shortcuts/linux/gnome/metadata.json"),
    ),
    (
        "extension.js",
        include_str!("../../../resources/shortcuts/linux/gnome/extension.js"),
    ),
];
const KDE: &[(&str, &str)] = &[
    (
        "metadata.json",
        include_str!("../../../resources/shortcuts/linux/kde/metadata.json"),
    ),
    (
        "contents/code/main.js",
        include_str!("../../../resources/shortcuts/linux/kde/main.js"),
    ),
];

pub enum Desktop {
    Gnome,
    Kde,
    X11,
}

impl Desktop {
    pub fn detect() -> Result<Self> {
        let release = std::fs::read_to_string("/etc/os-release")?;
        let id = release
            .lines()
            .find_map(|line| line.strip_prefix("ID="))
            .unwrap_or("")
            .trim_matches(['\'', '"']);
        ensure!(
            matches!(id, "ubuntu" | "fedora"),
            "Automatic Linux setup supports Ubuntu and Fedora"
        );
        if std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "x11") {
            return Ok(Self::X11);
        }
        let desktop = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"]
            .map(|key| std::env::var(key).unwrap_or_default())
            .join(":")
            .to_lowercase();
        if desktop.contains("gnome") || desktop.contains("ubuntu") {
            return Ok(Self::Gnome);
        }
        if desktop.contains("kde") || desktop.contains("plasma") {
            return Ok(Self::Kde);
        }
        anyhow::bail!("Automatic Wayland placement supports GNOME and KDE Plasma")
    }

    fn directory(&self) -> Result<PathBuf> {
        let root = dirs::data_dir().context("Could not locate the user data directory")?;
        Ok(match self {
            Self::Gnome => root.join("gnome-shell/extensions").join(UUID),
            Self::Kde => root.join("kwin/scripts/squigit"),
            Self::X11 => root.join("squigit"),
        })
    }

    pub fn install(&self) -> Result<()> {
        if matches!(self, Self::X11) {
            return Ok(());
        }
        let files = match self {
            Self::Gnome => GNOME,
            _ => KDE,
        };
        let root = self.directory()?;
        let mut changed = false;
        for (name, contents) in files {
            let path = root.join(name);
            let contents = contents.replace("__SQUIGIT_REVISION__", &gnome_revision());
            if std::fs::read_to_string(&path).is_ok_and(|value| value == contents) {
                continue;
            }
            std::fs::create_dir_all(path.parent().context("Missing helper directory")?)?;
            let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            use std::io::Write;
            file.write_all(contents.as_bytes())?;
            file.persist(path)?;
            changed = true;
        }
        match self {
            Self::Gnome => {
                gnome_settings("enable")?;
                let connection = Connection::session()?;
                let proxy = Proxy::new(
                    &connection,
                    "org.gnome.Shell",
                    "/org/gnome/Shell",
                    "org.gnome.Shell.Extensions",
                )?;
                let _: bool = proxy.call("EnableExtension", &(UUID,))?;
                if changed {
                    eprintln!("[squigit] Desktop helper installed. Log out and back in before testing the shortcut.");
                }
            }
            Self::Kde => {
                let connection = Connection::session()?;
                let proxy = Proxy::new(
                    &connection,
                    "org.kde.KWin",
                    "/Scripting",
                    "org.kde.kwin.Scripting",
                )?;
                let loaded: bool = proxy.call("isScriptLoaded", &("squigit",))?;
                if loaded && changed {
                    let _: bool = proxy.call("unloadScript", &("squigit",))?;
                    for _ in 0..20 {
                        let running: bool = proxy.call("isScriptLoaded", &("squigit",))?;
                        if !running {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
                if !loaded || changed {
                    let script = root.join("contents/code/main.js");
                    let id: i32 = proxy.call(
                        "loadScript",
                        &(script.to_string_lossy().as_ref(), "squigit"),
                    )?;
                    ensure!(id >= 0, "Could not load the KWin placement script");
                    let path = format!("/Scripting/Script{id}");
                    let script_proxy = Proxy::new(
                        &connection,
                        "org.kde.KWin",
                        path.as_str(),
                        "org.kde.kwin.Script",
                    )?;
                    let _: () = script_proxy.call("run", &())?;
                }
            }
            Self::X11 => {}
        }
        Ok(())
    }

    pub fn ready(&self) -> Result<bool> {
        if matches!(self, Self::X11) {
            return Ok(true);
        }
        let connection = Connection::session()?;
        match self {
            Self::Gnome => {
                let proxy = Proxy::new(
                    &connection,
                    "io.github.a7mddra.squigit.Desktop",
                    "/io/github/a7mddra/squigit/Desktop",
                    "io.github.a7mddra.squigit.Desktop",
                )?;
                let revision: String = proxy.call("Revision", &()).unwrap_or_default();
                Ok(revision == gnome_revision())
            }
            Self::Kde => {
                let proxy = Proxy::new(
                    &connection,
                    "org.kde.KWin",
                    "/Scripting",
                    "org.kde.kwin.Scripting",
                )?;
                Ok(proxy.call("isScriptLoaded", &("squigit",))?)
            }
            Self::X11 => Ok(true),
        }
    }

    pub fn remove(&self) -> Result<()> {
        let connection = Connection::session()?;
        match self {
            Self::Gnome => {
                let proxy = Proxy::new(
                    &connection,
                    "org.gnome.Shell",
                    "/org/gnome/Shell",
                    "org.gnome.Shell.Extensions",
                )?;
                let _: zbus::Result<bool> = proxy.call("DisableExtension", &(UUID,));
                gnome_settings("disable")?;
            }
            Self::Kde => {
                let proxy = Proxy::new(
                    &connection,
                    "org.kde.KWin",
                    "/Scripting",
                    "org.kde.kwin.Scripting",
                )?;
                let _: bool = proxy.call("unloadScript", &("squigit",))?;
            }
            Self::X11 => return Ok(()),
        }
        let files = match self {
            Self::Gnome => GNOME,
            _ => KDE,
        };
        for (name, _) in files {
            let path = self.directory()?.join(name);
            if path.is_file() {
                std::fs::remove_file(path)?;
            }
        }
        Ok(())
    }
}

fn gnome_revision() -> String {
    let mut digest = Sha256::new();
    for (name, contents) in GNOME {
        digest.update(name.as_bytes());
        digest.update(contents.as_bytes());
    }
    format!("{:x}", digest.finalize())
}

fn gnome_settings(action: &str) -> Result<()> {
    use std::io::Write;
    let mut script = tempfile::Builder::new().suffix(".js").tempfile()?;
    script.write_all(include_bytes!(
        "../../../resources/shortcuts/linux/gnome/setup.js"
    ))?;
    let output = Command::new("gjs")
        .arg("--module")
        .arg(script.path())
        .args([action, UUID])
        .output()?;
    ensure!(
        output.status.success(),
        "GNOME helper setup failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}
