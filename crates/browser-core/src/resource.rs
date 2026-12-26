//! No webpage signal grants permission to unload. Only an immutable native-issued
//! document, in a controller locked to that document for its whole lifetime, qualifies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Balanced,
    Office,
    Custom,
}
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: u64,
    pub safe: bool,
    pub background: bool,
    pub pinned: bool,
    pub silent: Option<bool>,
    pub hidden: bool,
    pub pending: bool,
    pub idle_since: u64,
}
impl Candidate {
    pub fn hold(&self) -> Option<&'static str> {
        if !self.background || !self.hidden {
            Some("visible/not ready")
        } else if self.pinned {
            Some("pinned")
        } else if self.pending {
            Some("operation pending")
        } else if self.silent != Some(true) {
            Some("audio active / unknown")
        } else if !self.safe {
            Some("unknown document state")
        } else {
            None
        }
    }
}
#[derive(Default, Debug)]
pub struct Budget {
    pub constrained: bool,
    changed: Option<u64>,
    last_discard: Option<u64>,
}
impl Budget {
    pub fn observe(&mut self, total: u64, free: u64, commit: u64, now: u64) {
        let reserve = (total / 5).clamp(768, 2048);
        if !self.constrained && (free < reserve || commit < 512) {
            self.constrained = true;
            self.changed = Some(now);
        } else if self.constrained
            && free > reserve + 384
            && commit > 768
            && self.changed.is_none_or(|t| now.saturating_sub(t) >= 30)
        {
            self.constrained = false;
            self.changed = Some(now);
        }
    }
    pub fn warm_limit(&self, mode: Mode, total: u64, slow_restore: bool) -> usize {
        if mode == Mode::Balanced {
            return usize::MAX;
        }
        if mode == Mode::Custom || self.constrained || total <= 4608 {
            return 1;
        }
        if slow_restore {
            3
        } else {
            2
        }
    }
    pub fn next(&self, tabs: &[Candidate], limit: usize, now: u64) -> Option<u64> {
        if limit == usize::MAX || self.last_discard.is_some_and(|t| now.saturating_sub(t) < 2) {
            return None;
        }
        let eligible = tabs.iter().filter(|t| t.hold().is_none());
        if eligible.clone().count() <= limit {
            return None;
        }
        eligible
            .filter(|t| now.saturating_sub(t.idle_since) >= 6)
            .min_by_key(|t| (t.idle_since, t.id))
            .map(|t| t.id)
    }
    pub fn recorded(&mut self, now: u64) {
        self.last_discard = Some(now);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tab(id: u64) -> Candidate {
        Candidate {
            id,
            safe: true,
            background: true,
            pinned: false,
            silent: Some(true),
            hidden: true,
            pending: false,
            idle_since: id,
        }
    }
    #[test]
    fn every_guard_fails_closed() {
        let t = tab(1);
        for flag in 0..7 {
            let mut x = t;
            match flag {
                0 => x.safe = false,
                1 => x.background = false,
                2 => x.pinned = true,
                3 => x.silent = None,
                4 => x.silent = Some(false),
                5 => x.hidden = false,
                _ => x.pending = true,
            };
            assert!(x.hold().is_some());
            assert_eq!(Budget::default().next(&[x, tab(2)], 1, 20), None);
        }
    }
    #[test]
    fn idle_order_cooldown_mode() {
        let mut b = Budget::default();
        let ts = [tab(2), tab(1), tab(3)];
        assert_eq!(b.next(&ts, 1, 5), None);
        assert_eq!(b.next(&ts, 1, 10), Some(1));
        b.recorded(10);
        assert_eq!(b.next(&ts, 1, 11), None);
        assert_eq!(b.next(&ts, usize::MAX, 20), None);
        assert_eq!(b.next(&ts, 2, 20), Some(1));
    }
    #[test]
    fn headroom_hysteresis() {
        let mut b = Budget::default();
        b.observe(8192, 4000, 300, 4);
        assert!(b.constrained);
        b.observe(8192, 4000, 3000, 5);
        assert!(b.constrained);
        b.observe(8192, 4000, 3000, 35);
        assert!(!b.constrained);
        assert_eq!(b.warm_limit(Mode::Office, 4096, true), 1);
        assert_eq!(b.warm_limit(Mode::Office, 8192, true), 3);
    }
}
