import Clutter from "gi://Clutter";

export class GestureProbe {
  constructor(source, report) {
    this._source = source;
    this._report = report;
    this._pressed = new Set();
    this._phase = "idle";
    this._started = 0;
  }

  reset(reason) {
    if (this._phase !== "idle") this._change("idle", reason);
    this._pressed.clear();
  }

  _change(phase, reason) {
    this._phase = phase;
    this._report("gesture", { source: this._source, phase, reason });
  }

  observe(event) {
    const type = event.type();
    if (type === Clutter.EventType.BUTTON_PRESS) {
      this._report("input", {
        source: this._source,
        edge: "button-press",
      });
      if (["shift-held", "tap-pending"].includes(this._phase))
        this._change("cancelled", "mouse-button");
      return;
    }
    if (
      type !== Clutter.EventType.KEY_PRESS &&
      type !== Clutter.EventType.KEY_RELEASE
    )
      return;
    if (event.get_flags() & Clutter.EventFlags.FLAG_REPEATED) return;

    const pressed = type === Clutter.EventType.KEY_PRESS;
    const symbol = event.get_key_symbol();
    const code = event.get_key_code();
    const key =
      symbol === Clutter.KEY_Shift_L
        ? "left-shift"
        : symbol === Clutter.KEY_Super_L
          ? "left-super"
          : "other";
    if (key !== "other" || this._phase !== "idle")
      this._report("input", {
        source: this._source,
        edge: pressed ? "press" : "release",
        key,
      });

    if (pressed) {
      if (this._pressed.has(code)) return;
      this._pressed.add(code);
      if (key === "left-shift") {
        if (this._phase === "idle" && this._pressed.size === 1)
          this._change("shift-held", "left-shift-press");
      } else if (key === "left-super" && this._phase === "shift-held") {
        this._started = event.get_time();
        this._change("tap-pending", "left-super-press");
      } else if (["shift-held", "tap-pending"].includes(this._phase)) {
        this._change("cancelled", "additional-key");
      }
      return;
    }

    this._pressed.delete(code);
    if (key === "left-shift") {
      this.reset("left-shift-release");
    } else if (key === "left-super" && this._phase === "tap-pending") {
      const elapsed = (event.get_time() - this._started) >>> 0;
      const shiftHeld = Boolean(
        event.get_state() & Clutter.ModifierType.SHIFT_MASK,
      );
      const valid = shiftHeld && elapsed <= 300;
      this._change(
        valid ? "open" : "cancelled",
        !shiftHeld
          ? "shift-not-held"
          : valid
            ? "left-super-release"
            : "tap-too-long",
      );
    }
  }
}
