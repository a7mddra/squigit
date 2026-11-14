use super::App;
use crate::shortcuts::{self, Status};
use rune::{El, Tx, Waker};
use rune_kit::{Button, ControlSize, Kit};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) struct Shortcut {
    state: Option<Status>,
    busy: bool,
    next_check: Instant,
    pub(super) error: Option<String>,
    sender: mpsc::Sender<Result<Status, String>>,
    receiver: mpsc::Receiver<Result<Status, String>>,
    waker: Option<Waker>,
}

impl Shortcut {
    pub(super) fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            state: None,
            busy: false,
            next_check: Instant::now(),
            error: None,
            sender,
            receiver,
            waker: None,
        }
    }

    pub(super) fn setup(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    fn request(&mut self, enable: bool) {
        if self.busy {
            return;
        }
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.busy = true;
        if enable {
            self.state = Some(Status::Connecting);
            self.error = None;
        }
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if enable {
                    shortcuts::enable()?;
                }
                shortcuts::status()
            })();
            let _ = sender.send(result.map_err(|error| format!("{error:#}")));
            waker();
        });
    }

    pub(super) fn poll(&mut self, tx: &mut Tx, active: bool) -> bool {
        let mut changed = false;
        while let Ok(result) = self.receiver.try_recv() {
            self.busy = false;
            changed = true;
            self.next_check = Instant::now() + Duration::from_secs(1);
            match result {
                Ok(state) => {
                    self.state = Some(state);
                    self.error = None;
                }
                Err(error) => {
                    self.state = Some(Status::Disconnected);
                    self.error = Some(error);
                }
            }
        }
        if active && !self.busy {
            if Instant::now() >= self.next_check {
                self.request(false);
                changed = true;
            } else {
                tx.wake_after(self.next_check.saturating_duration_since(Instant::now()));
            }
        }
        changed
    }

    pub(super) fn control(&self, k: &Kit) -> El {
        let label = match self.state {
            None => "Checking…",
            Some(Status::Connecting) => "Connecting…",
            Some(Status::Connected) => "Connected",
            Some(Status::Suspended) => "Suspended",
            Some(Status::Disconnected) => "Enable shortcut",
        };
        Button::new(label)
            .control_size(ControlSize::Large)
            .disabled(self.busy || self.state != Some(Status::Disconnected))
            .on_press(|s: &mut App| s.general.shortcut.request(true))
            .build(k)
    }
}
