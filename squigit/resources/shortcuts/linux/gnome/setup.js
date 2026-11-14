import Gio from "gi://Gio";

const [action, uuid] = ARGV;
if (ARGV.length !== 2 || !["enable", "disable"].includes(action))
  throw new Error("Invalid desktop setup action");
const settings = new Gio.Settings({ schema_id: "org.gnome.shell" });
if (action === "enable" && settings.get_boolean("disable-user-extensions"))
  throw new Error(
    "Enable user extensions in GNOME Extensions, then use Enable shortcut in the Squigit tray",
  );
const retired = "squigit-shortcut-probe@io.github.a7mddra.squigit";
const enabled = settings
  .get_strv("enabled-extensions")
  .filter((value) => value !== uuid && value !== retired);
if (action === "enable") enabled.push(uuid);
if (!settings.set_strv("enabled-extensions", enabled))
  throw new Error("GNOME extension settings are not writable");
if (
  !settings.set_strv(
    "disabled-extensions",
    settings
      .get_strv("disabled-extensions")
      .filter((value) => value !== uuid && value !== retired),
  )
)
  throw new Error("GNOME extension settings are not writable");
Gio.Settings.sync();
