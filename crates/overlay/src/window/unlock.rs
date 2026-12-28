use std::time::{Duration, Instant};

// 所有显示器共享一次解锁。按下但未移动仍按原期限锁定。
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Unlock {
    #[default]
    Locked,
    Waiting(Instant),
    Dragging,
    Released(f32, f32),
}

impl Unlock {
    pub fn request(now: Instant) -> Self {
        Self::Waiting(now + Duration::from_secs(10))
    }

    pub fn active(self) -> bool {
        self != Self::Locked
    }

    pub fn deadline(self) -> Option<Instant> {
        match self {
            Self::Waiting(deadline) => Some(deadline),
            _ => None,
        }
    }

    pub fn can_start(self, now: Instant) -> bool {
        matches!(self, Self::Waiting(deadline) if now < deadline)
    }

    pub fn drag(self, now: Instant) -> Option<Self> {
        (self == Self::Dragging || self.can_start(now)).then_some(Self::Dragging)
    }

    pub fn release(self, offsets: impl FnOnce() -> (f32, f32)) -> Option<Self> {
        (self == Self::Dragging).then(|| {
            let (x, y) = offsets();
            Self::Released(x, y)
        })
    }

    pub fn finished(self, now: Instant) -> bool {
        matches!(self, Self::Released(..))
            || self.deadline().is_some_and(|deadline| now >= deadline)
    }
}
