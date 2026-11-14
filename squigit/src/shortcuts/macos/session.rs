use anyhow::{Context, Result};
use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSWorkspaceSessionDidResignActiveNotification: *const AnyObject;
    static NSWorkspaceSessionDidBecomeActiveNotification: *const AnyObject;
    static NSWorkspaceWillSleepNotification: *const AnyObject;
    static NSWorkspaceDidWakeNotification: *const AnyObject;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

pub struct Session {
    center: Retained<AnyObject>,
    observers: Vec<Retained<AnyObject>>,
    active: Arc<AtomicBool>,
}

impl Session {
    pub fn watch() -> Result<Self> {
        autoreleasepool(|_| unsafe {
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let center: *mut AnyObject = msg_send![workspace, notificationCenter];
            let center = Retained::retain(center)
                .context("The macOS workspace notification center is unavailable")?;
            let mut session = Self {
                center,
                observers: Vec::new(),
                active: Arc::new(AtomicBool::new(true)),
            };
            for (name, value) in [
                (NSWorkspaceSessionDidResignActiveNotification, false),
                (NSWorkspaceSessionDidBecomeActiveNotification, true),
                (NSWorkspaceWillSleepNotification, false),
                (NSWorkspaceDidWakeNotification, true),
            ] {
                let active = session.active.clone();
                let block = RcBlock::new(move |_notification: *mut AnyObject| {
                    active.store(value, Ordering::Release);
                });
                let observer: *mut AnyObject = msg_send![&*session.center,
                    addObserverForName: name,
                    object: null::<AnyObject>(),
                    queue: null::<AnyObject>(),
                    usingBlock: &*block
                ];
                session
                    .observers
                    .push(Retained::retain(observer).context("Could not watch the macOS session")?);
            }
            Ok(session)
        })
    }

    pub fn available(&self) -> bool {
        self.active.load(Ordering::Acquire) && unsafe { IsSecureEventInputEnabled() } == 0
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for observer in &self.observers {
            let _: () = unsafe { msg_send![&*self.center, removeObserver: &**observer] };
        }
    }
}
