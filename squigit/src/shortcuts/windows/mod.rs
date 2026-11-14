use super::{Control, Event};
use anyhow::{ensure, Result};
use squigit_input::{Action, Gesture, Kind};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::Duration;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS, UOI_NAME,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, MOD_SHIFT, VK_LSHIFT, VK_LWIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Context {
    gesture: Gesture,
    events: Sender<Event>,
    last_tick: u32,
    epoch: u64,
    active: bool,
}

impl Context {
    fn input(&mut self, key: u64, kind: Kind, down: bool, tick: u32) {
        if !self.active {
            return;
        }
        if tick < self.last_tick && self.last_tick.wrapping_sub(tick) > u32::MAX / 2 {
            self.epoch += 1_u64 << 32;
        }
        self.last_tick = tick;
        let time = Duration::from_millis(self.epoch + u64::from(tick));
        if let Some(action) = self.gesture.input(key, kind, down, time) {
            let _ = self.events.send(Event::Action(action));
        }
    }

    fn reset(&mut self) {
        if let Some(action) = self.gesture.synchronize(pressed()) {
            let _ = self.events.send(Event::Action(action));
        }
    }
}

thread_local! { static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) }; }

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = &*(data as *const KBDLLHOOKSTRUCT);
        if event.flags & LLKHF_INJECTED == 0 {
            let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let up = matches!(message as u32, WM_KEYUP | WM_SYSKEYUP);
            if down || up {
                CONTEXT.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(context) = slot.as_mut() {
                            let key = match event.vkCode {
                                0x10 => {
                                    if event.scanCode == 0x36 {
                                        0xa1
                                    } else {
                                        0xa0
                                    }
                                }
                                0x11 => {
                                    if event.flags & LLKHF_EXTENDED != 0 {
                                        0xa3
                                    } else {
                                        0xa2
                                    }
                                }
                                0x12 => {
                                    if event.flags & LLKHF_EXTENDED != 0 {
                                        0xa5
                                    } else {
                                        0xa4
                                    }
                                }
                                key => key,
                            };
                            let kind = match key {
                                0xa0 => Kind::Shift,
                                0x5b => Kind::Trigger,
                                _ => Kind::Other,
                            };
                            context.input(u64::from(key), kind, down, event.time);
                        }
                    }
                });
            }
        }
    }
    CallNextHookEx(null_mut(), code, message, data)
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = &*(data as *const MSLLHOOKSTRUCT);
        if event.flags & LLMHF_INJECTED == 0 {
            let button = match message as u32 {
                WM_LBUTTONDOWN | WM_LBUTTONUP => Some((1, message as u32 == WM_LBUTTONDOWN)),
                WM_RBUTTONDOWN | WM_RBUTTONUP => Some((2, message as u32 == WM_RBUTTONDOWN)),
                WM_MBUTTONDOWN | WM_MBUTTONUP => Some((4, message as u32 == WM_MBUTTONDOWN)),
                WM_XBUTTONDOWN | WM_XBUTTONUP => Some((
                    if event.mouseData >> 16 == 1 { 5 } else { 6 },
                    message as u32 == WM_XBUTTONDOWN,
                )),
                _ => None,
            };
            if let Some((key, down)) = button {
                CONTEXT.with(|slot| {
                    if let Ok(mut slot) = slot.try_borrow_mut() {
                        if let Some(context) = slot.as_mut() {
                            context.input(0x10000 | key, Kind::Other, down, event.time);
                        }
                    }
                });
            }
        }
    }
    CallNextHookEx(null_mut(), code, message, data)
}

fn pressed() -> Vec<u64> {
    let mut keys = (8..256)
        .filter(|key| !matches!(key, 16..=18))
        .filter(|key| unsafe { GetAsyncKeyState(*key) } < 0)
        .map(|key| key as u64)
        .collect::<Vec<_>>();
    for key in [1, 2, 4, 5, 6] {
        if unsafe { GetAsyncKeyState(key) } < 0 {
            keys.push(0x10000 | key as u64);
        }
    }
    keys
}

fn active_desktop() -> bool {
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return false;
        }
        let mut name = [0_u16; 128];
        let mut needed = 0;
        let success = GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
            &mut needed,
        );
        CloseDesktop(desktop);
        success != 0
            && String::from_utf16_lossy(
                &name[..name
                    .iter()
                    .position(|value| *value == 0)
                    .unwrap_or(name.len())],
            ) == "Default"
    }
}

struct Hooks {
    keyboard: HHOOK,
    mouse: HHOOK,
    timer: usize,
    reserved: bool,
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            if !self.keyboard.is_null() {
                UnhookWindowsHookEx(self.keyboard);
            }
            if !self.mouse.is_null() {
                UnhookWindowsHookEx(self.mouse);
            }
            if self.timer != 0 {
                KillTimer(null_mut(), self.timer);
            }
            if self.reserved {
                UnregisterHotKey(null_mut(), 0x5351);
            }
        }
        CONTEXT.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

pub(super) fn run(control: &Control, events: &Sender<Event>) -> Result<()> {
    unsafe {
        let mut queue: MSG = std::mem::zeroed();
        PeekMessageW(&mut queue, null_mut(), 0, 0, PM_NOREMOVE);
        let mut context = Context {
            gesture: Gesture::default(),
            events: events.clone(),
            last_tick: 0,
            epoch: 0,
            active: active_desktop(),
        };
        context.reset();
        CONTEXT.with(|slot| *slot.borrow_mut() = Some(context));
        let mut hooks = Hooks {
            keyboard: null_mut(),
            mouse: null_mut(),
            timer: 0,
            reserved: false,
        };
        hooks.keyboard =
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
        ensure!(
            !hooks.keyboard.is_null(),
            "Could not install the Windows keyboard hook: {}",
            std::io::Error::last_os_error()
        );
        hooks.mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null()), 0);
        ensure!(
            !hooks.mouse.is_null(),
            "Could not install the Windows mouse hook: {}",
            std::io::Error::last_os_error()
        );
        hooks.reserved =
            RegisterHotKey(null_mut(), 0x5351, MOD_SHIFT | MOD_NOREPEAT, VK_LWIN as u32) != 0;
        hooks.timer = SetTimer(null_mut(), 0, 150, None);
        ensure!(
            hooks.timer != 0,
            "Could not start the Windows shortcut watchdog"
        );
        eprintln!("[squigit] Global shortcut ready: hold Left Shift and tap Left Windows");
        while !control.stopped() && !control.retry.load(Ordering::Acquire) {
            let result = GetMessageW(&mut queue, null_mut(), 0, 0);
            ensure!(result >= 0, "The Windows shortcut message loop failed");
            if result == 0 {
                break;
            }
            if queue.message == WM_TIMER {
                let active = active_desktop();
                CONTEXT.with(|slot| {
                    if let Some(context) = slot.borrow_mut().as_mut() {
                        if active != context.active
                            || (context.gesture.is_open()
                                && GetAsyncKeyState(VK_LSHIFT as i32) >= 0)
                        {
                            context.reset();
                            context.active = active;
                        }
                    }
                });
            }
            TranslateMessage(&queue);
            DispatchMessageW(&queue);
        }
        let _ = events.send(Event::Action(Action::Hide));
    }
    Ok(())
}
