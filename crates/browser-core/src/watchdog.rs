//! A deadline ends waiting, not the SDK request. Keep its exact ticket until completion
//! or disposal of that exact controller. Never issue another suspend on the uncertain view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Waiting,
    GuardedAwake,
    Unproven,
}
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub ticket: u64,
    pub nav: u64,
    pub wake: bool,
    pub phase: Phase,
    pub completed: bool,
    until_ms: u64,
}
pub const SUSPEND_MS: u64 = 8_000;
pub const CREATE_MS: u64 = 25_000;
impl Flight {
    pub fn new(ticket: u64, nav: u64, now_ms: u64) -> Self {
        Self {
            ticket,
            nav,
            wake: false,
            phase: Phase::Waiting,
            completed: false,
            until_ms: now_ms.saturating_add(SUSPEND_MS),
        }
    }
    /// The SDK operation has completed, but its final wake state is unknown.
    /// Unlike a timed-out request, a proven recovery can release this guard entirely.
    pub fn settled_failure(ticket: u64, nav: u64) -> Self {
        let mut f = Self::new(ticket, nav, 0);
        f.recovery(false);
        f.completed = true;
        f
    }
    pub fn accepts(&self, ticket: u64) -> bool {
        !self.completed && self.ticket == ticket
    }
    pub fn expired(&self, now_ms: u64) -> bool {
        self.phase == Phase::Waiting && now_ms >= self.until_ms
    }
    pub fn blocks_display(&self) -> bool {
        self.phase != Phase::GuardedAwake
    }
    pub fn recovery(&mut self, awake: bool) {
        self.wake = true;
        self.phase = if awake {
            Phase::GuardedAwake
        } else {
            Phase::Unproven
        };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeout_is_not_completion() {
        let mut f = Flight::new(31, 8, 7);
        assert!(f.blocks_display());
        assert!(!f.expired(8006));
        assert!(f.expired(8007));
        f.recovery(false);
        assert!(f.blocks_display());
        assert!(!f.expired(u64::MAX));
        f.recovery(true);
        assert!(!f.blocks_display());
        assert!(f.wake);
        assert_eq!((f.ticket, f.nav), (31, 8));
        assert!(f.accepts(31));
        assert!(!f.accepts(30));
        let mut done = Flight::settled_failure(31, 8);
        assert!(done.blocks_display());
        assert!(!done.accepts(31));
        done.recovery(true);
        assert!(done.completed && !done.blocks_display());
    }
}
