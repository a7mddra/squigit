#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

use squigit_input::Action;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[cfg(target_os = "linux")]
pub(crate) use linux::settings::{enable, status, Status};

pub(super) struct Control {
    stop: AtomicBool,
    retry: AtomicBool,
    #[cfg(target_os = "linux")]
    status: std::sync::Mutex<Status>,
}

impl Control {
    fn new() -> Self {
        Self {
            stop: AtomicBool::new(false),
            retry: AtomicBool::new(true),
            #[cfg(target_os = "linux")]
            status: std::sync::Mutex::new(Status::Connecting),
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    #[cfg(target_os = "linux")]
    fn set_status(&self, status: Status) {
        *self.status.lock().unwrap() = status;
    }
}

pub(super) enum Event {
    Action(Action),
    Unavailable(String),
}

pub struct Service {
    control: Arc<Control>,
    workers: Vec<JoinHandle<()>>,
    #[cfg(target_os = "linux")]
    _settings: Option<zbus::blocking::Connection>,
}

impl Service {
    pub fn start(menu: squigit_qt::Handle, sounds: crate::audio::Player) -> Self {
        let control = Arc::new(Control::new());
        #[cfg(target_os = "linux")]
        let settings = match linux::settings::serve(control.clone()) {
            Ok(connection) => Some(connection),
            Err(error) => {
                eprintln!("[squigit] Could not connect shortcut settings: {error:#}");
                None
            }
        };
        let (sender, receiver) = mpsc::channel();
        let input_control = control.clone();
        let worker = thread::spawn(move || {
            while !input_control.stopped() {
                if !input_control.retry.swap(false, Ordering::AcqRel) {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                #[cfg(target_os = "linux")]
                input_control.set_status(Status::Connecting);
                if let Err(error) = platform::run(&input_control, &sender) {
                    #[cfg(target_os = "linux")]
                    input_control.set_status(Status::Disconnected);
                    let _ = sender.send(Event::Action(Action::Hide));
                    let _ = sender.send(Event::Unavailable(format!("{error:#}")));
                }
            }
        });
        let output_control = control.clone();
        let dispatcher = thread::spawn(move || {
            for event in receiver {
                match event {
                    Event::Action(Action::Show) if !output_control.stopped() => {
                        if let Err(error) = menu.show_held_menu() {
                            eprintln!("[squigit] {error:#}");
                        }
                    }
                    Event::Action(_) => {
                        let _ = menu.hide_held_menu();
                    }
                    Event::Unavailable(error) if !output_control.stopped() => {
                        eprintln!("[squigit] Global shortcut unavailable: {error}");
                        crate::notifications::shortcut_unavailable(&error, sounds.clone());
                    }
                    _ => {}
                }
            }
            let _ = menu.hide_held_menu();
        });
        Self {
            control,
            workers: vec![worker, dispatcher],
            #[cfg(target_os = "linux")]
            _settings: settings,
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.control.stop.store(true, Ordering::Release);
        #[cfg(target_os = "linux")]
        self.control.set_status(Status::Disconnected);
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

pub fn setup(arguments: &[String]) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        linux::setup::command(arguments)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = arguments;
        anyhow::bail!("Shortcut helper setup is only needed on Linux")
    }
}

#[cfg(target_os = "linux")]
pub fn permission(arguments: &[String]) -> anyhow::Result<std::process::ExitCode> {
    linux::permission::run(arguments)
}
