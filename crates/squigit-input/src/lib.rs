use std::collections::HashSet;
use std::time::Duration;

pub const PROTOCOL: &str = "squigit-input/1";
pub const SOCKET: &str = "/run/squigit/input.sock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Show,
    Hide,
}

impl Action {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Show => "show\n",
            Self::Hide => "hide\n",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Shift,
    Trigger,
    Other,
}

enum Phase {
    Idle,
    Shift(u64),
    Tap {
        shift: u64,
        trigger: u64,
        started: Duration,
    },
    Open(u64),
    Blocked,
}

pub struct Gesture {
    pressed: HashSet<u64>,
    phase: Phase,
}

impl Default for Gesture {
    fn default() -> Self {
        Self {
            pressed: HashSet::new(),
            phase: Phase::Idle,
        }
    }
}

impl Gesture {
    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open(_))
    }

    pub fn synchronize(&mut self, pressed: impl IntoIterator<Item = u64>) -> Option<Action> {
        let action = self.cancel();
        self.pressed = pressed.into_iter().collect();
        self.phase = if self.pressed.is_empty() {
            Phase::Idle
        } else {
            Phase::Blocked
        };
        action
    }

    pub fn cancel(&mut self) -> Option<Action> {
        let action = self.is_open().then_some(Action::Hide);
        self.phase = Phase::Blocked;
        action
    }

    pub fn input(&mut self, id: u64, kind: Kind, down: bool, time: Duration) -> Option<Action> {
        if down {
            if !self.pressed.insert(id) {
                return None;
            }
            self.phase = match self.phase {
                Phase::Idle if kind == Kind::Shift && self.pressed.len() == 1 => Phase::Shift(id),
                Phase::Shift(shift) if kind == Kind::Trigger => Phase::Tap {
                    shift,
                    trigger: id,
                    started: time,
                },
                Phase::Open(shift) => Phase::Open(shift),
                _ => Phase::Blocked,
            };
            return None;
        }
        if !self.pressed.remove(&id) {
            return None;
        }
        match self.phase {
            Phase::Open(shift) if id == shift => {
                self.phase = if self.pressed.is_empty() {
                    Phase::Idle
                } else {
                    Phase::Blocked
                };
                return Some(Action::Hide);
            }
            Phase::Tap {
                shift,
                trigger,
                started,
            } if id == trigger => {
                if self.pressed.contains(&shift)
                    && time
                        .checked_sub(started)
                        .is_some_and(|elapsed| elapsed <= Duration::from_millis(300))
                {
                    self.phase = Phase::Open(shift);
                    return Some(Action::Show);
                }
                self.phase = Phase::Blocked;
            }
            Phase::Shift(shift) | Phase::Tap { shift, .. } if id == shift => {
                self.phase = Phase::Blocked
            }
            _ => {}
        }
        if self.pressed.is_empty() {
            self.phase = Phase::Idle;
        }
        None
    }
}
