# Hold-to-show radial menu

## Current milestone

The first milestone is an opt-in GNOME 46 input diagnostic for Ubuntu 24.04
Wayland. It installs a per-user Shell extension and sends reports to Squigit
over the session D-Bus. It does not open or reposition the wheel.

The user's Ubuntu 24.04 Wayland run on 2026-11-14 failed the Linux feasibility
gate for the current GNOME 46 helper APIs. The native shortcut fired and D-Bus
reports arrived, but neither input observer received the gesture's events while
a native Wayland or XWayland client had focus. Modifier polling is insufficient
evidence of success. Stop before implementing tray integration, Windows/macOS backends,
or the KDE helper and revise the input approach or gesture requirements.

## Intended interaction

| Platform        | Hold       | Tap and release while holding |
| --------------- | ---------- | ----------------------------- |
| Windows         | Left Shift | Left Windows                  |
| macOS           | Left Shift | Left Command                  |
| Ubuntu / Fedora | Left Shift | Left Super                    |

Press Shift first. Press and release the second key within 300 ms. Only its
release opens the wheel; Shift must remain held. Releasing Shift immediately
hides the wheel and its center label. Release alone does not activate a petal.
Hover highlights a petal; click, Enter, or Space activates it.

Any additional key or mouse-button press while arming cancels the gesture until
Shift is released. Key repeat cannot arm it again. Ordinary shortcuts such as
Win+Shift+S must not briefly open the wheel, regardless of release order.
An overlong tap, focus/session loss, lock, helper loss, or cancellation resets
the gesture. No reopening is allowed until a fresh Shift press.

While the wheel is invoked through this gesture, its retained Shift must not
reverse Tab navigation. Tab cycles forward and arrows provide both directions.
The tray's Show menu / Hide menu remain available, including normal Shift+Tab
behavior for a manually opened menu.

## Platform direction after the gate

| Platform     | Planned integration                                                                       | Current state                                                             |
| ------------ | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| Windows      | Resident Rust keyboard hook, press/release state machine, pointer monitor/work-area query | Pending Ubuntu gate; Windows 10 manual validation planned                 |
| macOS        | Native event tap for modifier transitions, permission handling, pointer/display query     | Pending Ubuntu gate; best effort, no macOS host available                 |
| Ubuntu GNOME | Per-user Shell helper installed during onboarding; session D-Bus to resident Rust         | GNOME 46 manual probe failed the exact-gesture gate with the current APIs |
| Fedora GNOME | Shell helper reviewed against each supported GNOME major                                  | Pending Ubuntu gate and Fedora installation                               |
| Fedora KDE   | Plasma 6 KWin helper/effect and session D-Bus                                             | Pending Ubuntu gate; ordinary shortcut registration alone is insufficient |

Detect the distribution from `/etc/os-release`, then the running desktop and
session. Ubuntu and Fedora are the distribution scope, but desktop/API versions
determine helper selection. Do not assume every Fedora installation uses GNOME.
Do not reuse KHotKeys or kded5 integration for Plasma 6.

The installer must own only Squigit's helper files and shortcut entries,
preserve other extensions and bindings, explain any required logout/login, and
support removal and upgrade. The original direction uses per-user installation.
A system input helper and raw input-device access would expand that scope;
the proposal below awaits the user's decision. Input-group membership for the
user and desktop input reinjection remain excluded.

The wheel's center should use the pointer location on each invocation and clamp
its bounds to that display's work area. Handle negative desktop coordinates,
mixed scaling, docks/panels, monitor changes, and the center label together.
Windows/macOS use their native desktop coordinates with an explicit conversion
to Qt coordinates. Linux placement comes from the compositor helper. The
existing capture sidecar uses XWayland; pointer coordinates reported by this
probe do not prove Qt window placement or focus behavior.

Hook callbacks must stay short and enqueue events to the application. Hide the
wheel on backend disconnect, session lock, permission loss, or shutdown. Do not
consume unrelated shortcuts or replay input into another application.

## Proposed Linux revision: kernel input helper

Status: proposed after the failed GNOME 46 probe; not implemented or installed.
The recommendation is to preserve the exact gesture and review a small system
input helper rather than approximate the missing events through polling.

Linux's [evdev interface](https://docs.kernel.org/input/input.html#evdev) delivers
timestamped kernel input events to authorized readers. Its
[key event protocol](https://docs.kernel.org/input/event-codes.html#ev-key)
distinguishes presses, releases, and repeat. This is a suitable input source to
prototype for physical keyboard gestures independently of Wayland client focus.
The helper needs permission to read the device nodes; a tray process running
continuously does not acquire that permission automatically.

The proposed division of responsibility is:

1. A private Rust helper, `squigit-input`, reads the active seat's keyboard and
   relevant pointer-button events and recognizes the complete gesture. It
   observes devices without exclusive grabs or input injection. It emits only
   fixed show/hide/cancel messages to the authenticated active user's Squigit
   process. It does not forward keystrokes or record typed text.
2. Squigit remains an ordinary user application. It owns the wheel, navigation,
   actions, and helper connection. The system helper cannot execute arbitrary
   commands or receive arbitrary file paths from clients.
3. The per-user GNOME extension and Plasma helper provide pointer/display
   geometry, placement, and activation. Keep any necessary desktop shortcut
   reservation separate from gesture recognition and validate its interaction
   with other shortcuts manually.

Onboarding would request administrator authorization to install a root-owned
helper and systemd service. Installation must not grant the whole application
or user broad input-group access. The service must restrict input observation
to an authenticated active, unlocked local session while Squigit is connected,
and stop observation on disconnect or lock. It must handle seat changes,
hotplug, multiple keyboards, dropped events, and device loss by cancelling and
hiding the wheel before accepting a fresh gesture. Service hardening must be
reviewed against Ubuntu 24.04 and Fedora, including Fedora's SELinux policy.

The implementation would add `crates/squigit-input/`, Linux systemd/installer
resources under `squigit/resources/input/`, and an authenticated helper client
in `squigit/src/shortcuts/linux.rs`. Start with a manual Ubuntu 24.04 event and
cancellation probe before connecting the wheel. Kernel input semantics make
this route plausible; they do not replace validation of the helper, session
authorization, native shortcut behavior, or window placement.

If administrator setup is unacceptable, the remaining product choices are to
relax the Linux gesture to a conventional registered shortcut, or explicitly
accept sampled modifiers with weaker cancellation and left/right guarantees.
Neither would meet the original exact-gesture contract unchanged.

The old AT-SPI keystroke-listener interface is not another GNOME 46 solution:
[GNOME's accessibility documentation](https://gnome.pages.gitlab.gnome.org/at-spi2-core/devel-docs/doc-org.a11y.atspi.DeviceEventListener.html)
explicitly excludes Wayland support for that interface. Modern portal or
accessibility APIs need separate version-specific reviews and cannot be
assumed present on the user's GNOME 46 installation.

## Ubuntu 24.04 findings

The installed GNOME 46 `Meta-14.gir` has `accelerator-activated` and
`IGNORE_AUTOREPEAT`, but no `TRIGGER_RELEASE` flag or
`accelerator-deactivated` signal. A registered shortcut callback alone cannot
identify the required tap release and final Shift release.

Shell stage signals are not global keyboard monitoring. Mutter routes client
input and compositor shortcuts before normal Clutter event delivery. A later
Clutter filter also cannot recover events already consumed by Mutter. See the
[GNOME maintainer's explanation](https://discourse.gnome.org/t/how-to-bind-modifier-mousebutton-in-gjs/3743/2),
[GNOME 46 input routing](https://github.com/GNOME/mutter/blob/gnome-46/src/core/events.c),
and [Clutter filter dispatch](https://github.com/GNOME/mutter/blob/gnome-46/clutter/clutter/clutter-event.c).
The user's native Wayland and XWayland client runs confirmed incomplete event
coverage on the actual GNOME 46 session.

`global.get_pointer()` exposes sampled modifier state and pointer position.
Shell also provides monitor/work-area geometry. Sampling every 20 ms can miss a tap,
does not distinguish left/right Shift, and cannot reliably detect another key
between samples. It must not drive the production recognizer.

The prototype deliberately targets GNOME 46 only. Ubuntu 26 and Fedora need a
fresh API review and explicit metadata update rather than disabling extension
version checks or assuming their APIs match.

### Recorded manual result: 2026-11-14

The user supplied one run with `focus: "wayland-client"` throughout, followed by
a second run that switched to `focus: "x11-client"` for the gesture. Their
reports contained:

| Observation                 | Result                                                                    |
| --------------------------- | ------------------------------------------------------------------------- |
| Extension and session D-Bus | `ready` and subsequent reports arrived                                    |
| Native accelerator          | `accelerator_registered: true`; one `shortcut-pressed` report in each run |
| Clutter filter registration | `event_filter_registered: true`                                           |
| Release notification API    | `release_notifications: false`                                            |
| Observed key/button events  | Both `filter` and `stage` counts remained zero                            |
| Sampled modifiers           | Shift down, Super down, Super up with Shift held, then Shift up           |
| Pointer/work-area query     | Both monitors reported distinct pointer and work-area geometry            |

The native shortcut press was reported at sequence 17. Samples 18 and 19
showed Super change from held to released while Shift remained held; sample 20
showed Shift released. Those samples demonstrate access to current modifier
state, not delivery of the corresponding release events. There were no
`input` or `gesture` reports in either supplied run. The XWayland-focused run
likewise reported the native shortcut at sequence 33, followed by sampled
Super down/up at sequences 34/35 and Shift up at sequence 36, with both event
observer counts still zero. Mouse-button samples also changed without any
corresponding observed button events.

Monitor 1 reported a work area of `(0, 32, 1280, 992)` and monitor 0 reported
`(1280, 471, 1366, 768)`. Compositor pointer/display lookup worked in both runs;
actual wheel placement, mixed scaling, and keyboard focus remain unvalidated.

This result validates the OS-shortcut-to-helper-to-Squigit signal path and
rejects using these GNOME 46 event observers for the exact gesture. It does
not establish that every possible GNOME integration is impossible. A different
input mechanism needs its own API review and feasibility check. Treating the
sampled modifier transitions as a production solution would leave fast taps,
left/right distinction, and additional-key cancellation unresolved.

The remaining manual steps below are available for reproduction and comparison
with Shell UI. Repeating the same client-focused run is not required to record
this failure.

## Manual validation on Ubuntu 24.04 Wayland

Run from the repository root. Build without starting the application:

```bash
cargo xtask build --debug
cargo xtask run -- --shortcut-probe install
```

The install command writes four files under
`~/.local/share/gnome-shell/extensions/squigit-shortcut-probe@io.github.a7mddra.squigit`
(respecting `XDG_DATA_HOME`) and enables only this extension. It uses GNOME's
installed `gjs` and session D-Bus. If user extensions are globally disabled,
enable them in GNOME Extensions first. Do not use sudo.

Log out and log back into the Ubuntu Wayland session after installation or a
helper update. Then inspect and start the probe:

```bash
cargo xtask run -- --shortcut-probe status
target/debug/squigit --shortcut-probe listen | tee /tmp/squigit-shortcut-probe.jsonl
```

The listener runs separately from the tray, so the tray can remain open. No
wheel appears during this diagnostic. Observation and its temporary native
accelerator are active only while the listener owns its session bus name.
Stopping it releases the accelerator and input observers. Locking the session
also stops observation; unlocking restarts it if the listener is still running.

Perform these checks manually, starting each attempt with all keys released:

1. Focus a native Wayland application such as GNOME Settings. Hold Left Shift,
   tap Left Super within 300 ms, hold Shift another second, then release it.
   Repeat with fast taps. Repeat in an XWayland application if available.
2. Repeat while Shell UI has keyboard focus, such as the Activities search
   field. This compares Shell input coverage with client input coverage.
3. Hold the second key longer than 300 ms; release Shift before Super; try
   Right Shift and Right Super. These must not recognize the chosen gesture.
4. While arming, press an additional key, or click the mouse. Try an ordinary
   Shift+Super+letter shortcut and vary the release order. A cancellation must
   remain in effect until Shift is released.
5. With a second monitor, move the pointer between displays and repeat. Check
   the reported monitor and work area, including displays left of the primary
   and mixed scaling if available.
6. Lock/unlock the session, stop the listener with Ctrl+C, and restart it. Check
   that ordinary keyboard behavior remains intact afterward.

Reports are JSON lines:

| Kind                 | Meaning                                                                                            |
| -------------------- | -------------------------------------------------------------------------------------------------- |
| `ready`              | API/registration availability; GNOME 46 should report `release_notifications: false`               |
| `shortcut-pressed`   | Native accelerator fired on press; this is not tap recognition                                     |
| `input`              | Event observed by `stage` or `filter`; only left modifiers or generic `other` are identified       |
| `gesture`            | State derived solely from that source's observed events; `open` is diagnostic, not a visible wheel |
| `sample`             | Polled modifier state, pointer, monitor/work area, focus route, and observed-event counts          |
| `filter-unavailable` | Clutter filter could not register; its error needs review before interpreting missing events       |

No typed text, individual non-modifier key identities, application titles, or
screenshots are logged. Focus is classified as `shell`, `wayland-client`, or
`x11-client`. Pointer coordinates are logged on state or monitor changes rather
than every mouse movement.

Success requires one usable source to observe the complete ordered gesture,
its final Shift release, and cancellation inputs while a native Wayland app
has focus. An `open` report in Shell UI alone is insufficient. Native shortcut
callbacks plus changing `sample` values are also insufficient. If these are all
the client-focused run produces, the exact Ubuntu 24.04 gesture remains blocked
and the full implementation stops at this milestone.

Share the log and whether the native accelerator registered. If no `ready`
appears, inspect `status`; helper errors can also be found in the session's
GNOME Shell journal. Lack of a loaded extension must not be mistaken for an
input-routing result.

After stopping the listener, remove the prototype with:

```bash
cargo xtask run -- --shortcut-probe remove
```

Removal deletes only Squigit's four owned files and settings entries. It leaves
other extension settings intact. If Shell cannot unload it immediately, log out
and back in.

## Code ownership and remaining milestones

Implemented for this diagnostic:

- `squigit/src/main.rs`: explicit `--shortcut-probe` dispatch before tray startup.
- `squigit/src/shortcuts.rs`: Linux-only diagnostic entry point.
- `squigit/src/shortcuts/linux.rs`: distribution/session checks, install/status/
  remove commands, and bounded session D-Bus report receiver.
- `squigit/resources/desktop/gnome/{metadata.json,extension.js,gesture.js,setup.js}`:
  GNOME 46 helper, separate event-source recognizers, and settings installation.

After passing or revising the Ubuntu gate:

1. Replace the diagnostic with the production shortcut service in
   `shortcuts.rs` and `shortcuts/linux.rs`; add `shortcuts/windows.rs` and
   `shortcuts/macos.rs`. Wire service lifecycle and failure handling into the
   resident tray. Add version-reviewed GNOME and Plasma 6 helper resources.
2. Extend `crates/squigit-qt/src/instance.rs` and the Qt runtime command handler
   together for positioned show/hide and invocation state. Update the runtime
   protocol in `AGENTS.md` with the final command contract.
3. Update `native/qt/src/menu/RadialMenu.{h,cpp}` and the radial QML to apply
   pointer-relative placement, work-area clamping, immediate dismissal, and
   retained-Shift keyboard navigation.
4. Add production helper installation/removal to onboarding and packaging.
   Replace this probe's diagnostics rather than shipping both integration
   formats indefinitely.
5. Ask the user to validate Ubuntu 24.04 Wayland first, Ubuntu 26 after upgrade,
   Windows 10, then Fedora GNOME/Plasma. Keep macOS explicitly untested until a
   real macOS run is available; documentation alone cannot confirm operation.

Repository policy allows formatting, compilation, and static diagnostics here.
No test suite or automated runtime/UI validation is added or run. The agent
does not install or enable the helper in the user's desktop session.
