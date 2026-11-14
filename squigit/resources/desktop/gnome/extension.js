import Clutter from "gi://Clutter";
import Gio from "gi://Gio";
import GLib from "gi://GLib";
import Meta from "gi://Meta";
import Shell from "gi://Shell";
import { Extension } from "resource:///org/gnome/shell/extensions/extension.js";
import * as Main from "resource:///org/gnome/shell/ui/main.js";
import { GestureProbe } from "./gesture.js";

const BUS_NAME = "io.github.a7mddra.squigit.ShortcutProbe";
const OBJECT_PATH = "/io/github/a7mddra/squigit/ShortcutProbe";

export default class SquigitShortcutProbe extends Extension {
  enable() {
    this._owner = null;
    this._active = false;
    this._signals = [];
    this._filter = 0;
    this._timer = 0;
    this._action = 0;
    this._sequence = 0;
    this._watch = Gio.bus_watch_name(
      Gio.BusType.SESSION,
      BUS_NAME,
      Gio.BusNameWatcherFlags.NONE,
      (_connection, _name, owner) => {
        this._owner = owner;
        this._sync();
      },
      () => {
        this._stop();
        this._owner = null;
      },
    );
    this._sessionSignal = Main.sessionMode.connect("updated", () =>
      this._sync(),
    );
  }

  disable() {
    Gio.bus_unwatch_name(this._watch);
    Main.sessionMode.disconnect(this._sessionSignal);
    this._stop();
    this._owner = null;
  }

  _sync() {
    if (
      !this._owner ||
      Main.sessionMode.isLocked ||
      Main.sessionMode.isGreeter
    ) {
      this._stop();
      return;
    }
    if (this._active) return;
    try {
      this._start();
    } catch (error) {
      console.error(
        `Squigit probe could not start: ${error.stack ?? error.message}`,
      );
      this._stop();
    }
  }

  _report(kind, details = {}) {
    if (!this._owner) return;
    const payload = JSON.stringify({
      kind,
      sequence: ++this._sequence,
      monotonic_us: GLib.get_monotonic_time(),
      focus: this._focus(),
      ...details,
    });
    const cancellable = this._cancellable;
    Gio.DBus.session.call(
      this._owner,
      OBJECT_PATH,
      BUS_NAME,
      "Report",
      new GLib.Variant("(s)", [payload]),
      null,
      Gio.DBusCallFlags.NO_AUTO_START,
      1000,
      cancellable,
      (connection, result) => {
        try {
          connection.call_finish(result);
        } catch (error) {
          if (!cancellable.is_cancelled()) {
            if (!this._reportError)
              console.error(`Squigit probe: ${error.message}`);
            this._reportError = true;
          }
        }
      },
    );
  }

  _connect(object, signal, callback) {
    this._signals.push([object, object.connect(signal, callback)]);
  }

  _start() {
    this._active = true;
    this._cancellable = new Gio.Cancellable();
    this._reportError = false;
    this._counts = { stage: 0, filter: 0, accelerator: 0 };
    this._sample = "";
    this._stageProbe = new GestureProbe("stage", this._report.bind(this));
    this._filterProbe = new GestureProbe("filter", this._report.bind(this));
    this._connect(global.stage, "captured-event", (_actor, event) => {
      this._observe("stage", this._stageProbe, event);
      return Clutter.EVENT_PROPAGATE;
    });
    try {
      this._filter = Clutter.Event.add_filter(null, (event) => {
        this._observe("filter", this._filterProbe, event);
        return Clutter.EVENT_PROPAGATE;
      });
    } catch (error) {
      this._report("filter-unavailable", { message: error.message });
    }
    this._connect(global.display, "notify::focus-window", () => {
      this._stageProbe.reset("focus-changed");
      this._filterProbe.reset("focus-changed");
      this._snapshot();
    });
    this._connect(global.stage, "notify::key-focus", () => {
      this._stageProbe.reset("shell-focus-changed");
      this._filterProbe.reset("shell-focus-changed");
      this._snapshot();
    });
    this._connect(
      global.display,
      "accelerator-activated",
      (_display, action) => {
        if (action !== this._action) return;
        ++this._counts.accelerator;
        this._report("shortcut-pressed");
      },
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
    this._report("ready", {
      shell: "46",
      release_notifications: Meta.KeyBindingFlags.TRIGGER_RELEASE !== undefined,
      accelerator_registered: this._action !== Meta.KeyBindingAction.NONE,
      event_filter_registered: this._filter !== 0,
    });
    this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
      this._snapshot();
      return GLib.SOURCE_CONTINUE;
    });
    this._snapshot();
  }

  _observe(source, probe, event) {
    const type = event.type();
    if (
      type === Clutter.EventType.KEY_PRESS ||
      type === Clutter.EventType.KEY_RELEASE ||
      type === Clutter.EventType.BUTTON_PRESS
    ) {
      ++this._counts[source];
      probe.observe(event);
    }
  }

  _focus() {
    const actor = global.stage.get_key_focus();
    const window = global.display.focus_window;
    if ((actor && actor !== global.stage) || !window) return "shell";
    return window.get_client_type() === Meta.WindowClientType.WAYLAND
      ? "wayland-client"
      : "x11-client";
  }

  _snapshot() {
    const [x, y, modifiers] = global.get_pointer();
    const monitor = Main.layoutManager.monitors.find(
      (item) =>
        x >= item.x &&
        x < item.x + item.width &&
        y >= item.y &&
        y < item.y + item.height,
    );
    const state = {
      shift: Boolean(modifiers & Clutter.ModifierType.SHIFT_MASK),
      super: Boolean(
        modifiers &
        (Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK),
      ),
      buttons: Boolean(
        modifiers &
        (Clutter.ModifierType.BUTTON1_MASK |
          Clutter.ModifierType.BUTTON2_MASK |
          Clutter.ModifierType.BUTTON3_MASK),
      ),
      focus: this._focus(),
      monitor: monitor?.index ?? null,
      observed: { ...this._counts },
    };
    const signature = JSON.stringify(state);
    if (signature === this._sample) return;
    this._sample = signature;
    const area = monitor
      ? global.workspace_manager
          .get_active_workspace()
          .get_work_area_for_monitor(monitor.index)
      : null;
    this._report("sample", {
      ...state,
      pointer: { x, y },
      work_area: area
        ? { x: area.x, y: area.y, width: area.width, height: area.height }
        : null,
    });
  }

  _stop() {
    if (!this._active) return;
    this._active = false;
    if (this._timer) GLib.source_remove(this._timer);
    this._timer = 0;
    if (this._filter) Clutter.Event.remove_filter(this._filter);
    this._filter = 0;
    for (const [object, signal] of this._signals) object.disconnect(signal);
    this._signals = [];
    if (this._action !== Meta.KeyBindingAction.NONE) {
      Main.wm.allowKeybinding(
        Meta.external_binding_name_for_action(this._action),
        Shell.ActionMode.NONE,
      );
      global.display.ungrab_accelerator(this._action);
    }
    this._action = 0;
    this._stageProbe?.reset("probe-stopped");
    this._filterProbe?.reset("probe-stopped");
    this._cancellable.cancel();
  }
}
