mod ffi;
mod session;

use super::{Control, Event};
use anyhow::{ensure, Result};
use ffi::*;
use squigit_input::{Action, Gesture, Kind};
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;

struct Context {
    gesture: Gesture,
    events: Sender<Event>,
    tap: Object,
    active: bool,
}

impl Context {
    fn reset(&mut self) {
        if let Some(action) = self.gesture.synchronize(pressed()) {
            let _ = self.events.send(Event::Action(action));
        }
    }

    fn input(&mut self, id: u64, kind: Kind, down: bool, time: Duration) {
        if !self.active {
            return;
        }
        if let Some(action) = self.gesture.input(id, kind, down, time) {
            let _ = self.events.send(Event::Action(action));
        }
    }
}

fn pressed() -> Vec<u64> {
    let mut keys = (0..128_u16)
        .filter(|key| *key != 57 && unsafe { CGEventSourceKeyState(1, *key) })
        .map(u64::from)
        .collect::<Vec<_>>();
    for button in 0..8 {
        if unsafe { CGEventSourceButtonState(1, button) } {
            keys.push(0x10000 | u64::from(button));
        }
    }
    keys
}

unsafe extern "C" fn callback(_proxy: Object, kind: u32, event: Object, data: Object) -> Object {
    let context = &mut *(data as *mut Context);
    if kind >= 0xffff_fffe {
        context.reset();
        if CGPreflightListenEventAccess() {
            CGEventTapEnable(context.tap, true);
        }
        return event;
    }
    let time = Duration::from_nanos(CGEventGetTimestamp(event));
    match kind {
        10 | 11 | 12 => {
            if kind == 10 && CGEventGetIntegerValueField(event, 8) != 0 {
                return event;
            }
            let key = CGEventGetIntegerValueField(event, 9) as u16;
            let down = if kind == 12 {
                CGEventSourceKeyState(1, key)
            } else {
                kind == 10
            };
            let role = match key {
                56 => Kind::Shift,
                55 => Kind::Trigger,
                _ => Kind::Other,
            };
            if key == 57 {
                context.input(u64::from(key), Kind::Other, true, time);
                context.input(u64::from(key), Kind::Other, false, time);
            } else {
                context.input(u64::from(key), role, down, time);
            }
        }
        1 | 2 | 3 | 4 | 25 | 26 => {
            let button = CGEventGetIntegerValueField(event, 3) as u64;
            context.input(
                0x10000 | button,
                Kind::Other,
                matches!(kind, 1 | 3 | 25),
                time,
            );
        }
        _ => {}
    }
    event
}

struct Tap {
    port: Object,
    source: Object,
    run_loop: Object,
}

impl Drop for Tap {
    fn drop(&mut self) {
        unsafe {
            CGEventTapEnable(self.port, false);
            CFRunLoopRemoveSource(self.run_loop, self.source, kCFRunLoopDefaultMode);
            CFMachPortInvalidate(self.port);
            CFRelease(self.source);
            CFRelease(self.port);
        }
    }
}

pub(super) fn run(control: &Control, events: &Sender<Event>) -> Result<()> {
    unsafe {
        if !CGPreflightListenEventAccess() {
            CGRequestListenEventAccess();
        }
        ensure!(CGPreflightListenEventAccess(), "Allow Squigit in System Settings > Privacy & Security > Input Monitoring, then use Enable shortcut in the tray");
        let mut context = Box::new(Context {
            gesture: Gesture::default(),
            events: events.clone(),
            tap: null_mut(),
            active: true,
        });
        let session = session::Session::watch()?;
        context.active = session.available();
        context.reset();
        let mask = [1_u32, 2, 3, 4, 10, 11, 12, 25, 26]
            .into_iter()
            .fold(0_u64, |mask, event| mask | (1 << event));
        let port = CGEventTapCreate(
            1,
            0,
            1,
            mask,
            callback,
            (&mut *context as *mut Context).cast(),
        );
        ensure!(
            !port.is_null(),
            "Could not create the macOS event tap; verify Squigit's Input Monitoring permission"
        );
        context.tap = port;
        let source = CFMachPortCreateRunLoopSource(null_mut(), port, 0);
        if source.is_null() {
            CFRelease(port);
            anyhow::bail!("Could not create the macOS shortcut event source");
        }
        let run_loop = CFRunLoopGetCurrent();
        let tap = Tap {
            port,
            source,
            run_loop,
        };
        CFRunLoopAddSource(run_loop, source, kCFRunLoopDefaultMode);
        CGEventTapEnable(port, true);
        eprintln!("[squigit] Global shortcut ready: hold Left Shift and tap Left Command");
        while !control.stopped() && !control.retry.load(Ordering::Acquire) {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.15, false);
            let active = session.available();
            if active != context.active {
                context.reset();
                context.active = active;
            }
            if context.gesture.is_open() && !CGEventSourceKeyState(1, 56) {
                context.reset();
            }
            if !CGPreflightListenEventAccess() || !CGEventTapIsEnabled(port) {
                context.reset();
                ensure!(
                    CGPreflightListenEventAccess(),
                    "Squigit's Input Monitoring permission was revoked"
                );
                CGEventTapEnable(port, true);
            }
        }
        drop(tap);
        context.reset();
        let _ = events.send(Event::Action(Action::Hide));
    }
    Ok(())
}
