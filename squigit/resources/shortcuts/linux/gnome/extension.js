import Gio from "gi://Gio";
import GLib from "gi://GLib";
import Meta from "gi://Meta";
import Shell from "gi://Shell";
import { Extension } from "resource:///org/gnome/shell/extensions/extension.js";
import * as Main from "resource:///org/gnome/shell/ui/main.js";

const BUS = "io.github.a7mddra.squigit.Desktop";
const PATH = "/io/github/a7mddra/squigit/Desktop";
const REVISION = "__SQUIGIT_REVISION__";
const INTERFACE = `<node><interface name="${BUS}"><method name="Revision"><arg type="s" direction="out"/></method></interface></node>`;

export default class Squigit extends Extension {
  enable() {
    this._windows = new Map();
    this._laters = new Set();
    this._ring = null;
    this._displaySignal = global.display.connect(
      "window-created",
      (_display, window) => this._watch(window),
    );
    this._action = global.display.grab_accelerator(
      "<Shift>Super_L",
      Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
    );
    if (this._action !== Meta.KeyBindingAction.NONE)
      Main.wm.allowKeybinding(
        Meta.external_binding_name_for_action(this._action),
        Shell.ActionMode.NORMAL,
      );
    this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
    this._object.export(Gio.DBus.session, PATH);
    this._bus = Gio.bus_own_name_on_connection(
      Gio.DBus.session,
      BUS,
      Gio.BusNameOwnerFlags.NONE,
      null,
      null,
    );
  }

  Revision() {
    return REVISION;
  }

  _watch(window) {
    if (
      !String(window.get_wm_class() ?? "")
        .toLowerCase()
        .includes("squigit")
    )
      return;
    const signals = [];
    this._windows.set(window, signals);
    const place = () => this._place(window);
    signals.push(window.connect("notify::title", place));
    signals.push(
      window.connect("unmanaged", () => {
        if (this._ring === window) this._ring = null;
        this._forget(window);
      }),
    );
    place();
  }

  _place(window) {
    const title = window.get_title();
    if (!["Squigit Wheel", "Squigit Wheel Label"].includes(title)) return;
    const id = global.compositor
      .get_laters()
      .add(Meta.LaterType.BEFORE_REDRAW, () => {
        this._laters.delete(id);
        if (!this._windows.has(window) || !window.get_compositor_private())
          return GLib.SOURCE_REMOVE;
        const frame = window.get_frame_rect();
        if (title === "Squigit Wheel") {
          const [x, y] = global.get_pointer();
          const monitor = Main.layoutManager.monitors.find(
            (item) =>
              x >= item.x &&
              x < item.x + item.width &&
              y >= item.y &&
              y < item.y + item.height,
          );
          if (!monitor) return GLib.SOURCE_REMOVE;
          const area = global.workspace_manager
            .get_active_workspace()
            .get_work_area_for_monitor(monitor.index);
          const left = Math.round(
            Math.max(
              area.x,
              Math.min(x - frame.width / 2, area.x + area.width - frame.width),
            ),
          );
          const top = Math.round(
            Math.max(
              area.y,
              Math.min(
                y - frame.height / 2,
                area.y + area.height - frame.height,
              ),
            ),
          );
          window.move_frame(true, left, top);
          this._ring = window;
          window.activate(global.get_current_time());
        } else if (this._ring) {
          const ring = this._ring.get_frame_rect();
          window.move_frame(
            true,
            Math.round(ring.x + (ring.width - frame.width) / 2),
            Math.round(ring.y + (ring.height - frame.height) / 2),
          );
        }
        return GLib.SOURCE_REMOVE;
      });
    this._laters.add(id);
  }

  _forget(window) {
    for (const signal of this._windows.get(window) ?? [])
      window.disconnect(signal);
    this._windows.delete(window);
  }

  disable() {
    global.display.disconnect(this._displaySignal);
    for (const window of [...this._windows.keys()]) this._forget(window);
    for (const id of this._laters) global.compositor.get_laters().remove(id);
    this._laters.clear();
    if (this._action !== Meta.KeyBindingAction.NONE) {
      Main.wm.allowKeybinding(
        Meta.external_binding_name_for_action(this._action),
        Shell.ActionMode.NONE,
      );
      global.display.ungrab_accelerator(this._action);
    }
    this._object.unexport();
    Gio.bus_unown_name(this._bus);
    this._ring = null;
  }
}
