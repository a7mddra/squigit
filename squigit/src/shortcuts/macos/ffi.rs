use std::ffi::c_void;

pub type Object = *mut c_void;
pub type Callback = unsafe extern "C" fn(Object, u32, Object, Object) -> Object;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    pub fn CGPreflightListenEventAccess() -> bool;
    pub fn CGRequestListenEventAccess() -> bool;
    pub fn CGEventTapCreate(
        location: u32,
        placement: u32,
        options: u32,
        mask: u64,
        callback: Callback,
        data: Object,
    ) -> Object;
    pub fn CGEventTapEnable(tap: Object, enabled: bool);
    pub fn CGEventTapIsEnabled(tap: Object) -> bool;
    pub fn CGEventGetIntegerValueField(event: Object, field: u32) -> i64;
    pub fn CGEventGetTimestamp(event: Object) -> u64;
    pub fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    pub fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    pub static kCFRunLoopDefaultMode: Object;
    pub fn CFMachPortCreateRunLoopSource(allocator: Object, port: Object, order: isize) -> Object;
    pub fn CFMachPortInvalidate(port: Object);
    pub fn CFRunLoopGetCurrent() -> Object;
    pub fn CFRunLoopAddSource(run_loop: Object, source: Object, mode: Object);
    pub fn CFRunLoopRemoveSource(run_loop: Object, source: Object, mode: Object);
    pub fn CFRunLoopRunInMode(mode: Object, seconds: f64, return_after_source: bool) -> i32;
    pub fn CFRelease(object: Object);
}
