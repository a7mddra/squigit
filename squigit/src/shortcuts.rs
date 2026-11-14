#[cfg(target_os = "linux")]
mod linux;

pub fn probe(arguments: &[String]) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::probe(arguments)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = arguments;
        anyhow::bail!("The shortcut feasibility probe requires GNOME on Linux Wayland")
    }
}
