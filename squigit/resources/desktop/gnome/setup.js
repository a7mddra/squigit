import Gio from "gi://Gio";

const [action, uuid] = ARGV;
if (ARGV.length !== 2 || !["enable", "disable"].includes(action))
  throw new Error("Expected enable or disable and an extension UUID");

const settings = new Gio.Settings({ schema_id: "org.gnome.shell" });
if (action === "enable" && settings.get_boolean("disable-user-extensions"))
  throw new Error(
    "User extensions are disabled. Enable them in GNOME Extensions first.",
  );
const current = settings.get_strv("enabled-extensions");
const next = current.filter((entry) => entry !== uuid);
if (action === "enable") next.push(uuid);
if (!settings.set_strv("enabled-extensions", next))
  throw new Error("GNOME extension settings are not writable");
const disabled = settings
  .get_strv("disabled-extensions")
  .filter((entry) => entry !== uuid);
if (!settings.set_strv("disabled-extensions", disabled))
  throw new Error("GNOME extension settings are not writable");
Gio.Settings.sync();
