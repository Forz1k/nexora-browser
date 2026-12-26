//! Pure integer DIP geometry. Only native chrome owns pixels outside the content rect.
pub const ROWS: usize = 24;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Box2 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Box2 {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x,
            y,
            w: w.max(0),
            h: h.max(0),
        }
    }
    pub fn clipped(self, w: i32, h: i32) -> Self {
        let x = self.x.clamp(0, w.max(0));
        let y = self.y.clamp(0, h.max(0));
        Self::new(
            x,
            y,
            (self.x + self.w).clamp(x, w.max(0)) - x,
            (self.y + self.h).clamp(y, h.max(0)) - y,
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub web: Box2,
    pub row: i32,
    pub side: i32,
    pub toolbar: i32,
    pub status: i32,
    pub count: usize,
    pub compact: bool,
}
pub fn layout(w: i32, h: i32, mode: u8, requested_width: u16, density: u8) -> Layout {
    let w = w.max(0);
    let h = h.max(0);
    let row = match density {
        1 => 32,
        2 => 40,
        _ => 36,
    };
    let tabs = if mode == 0 { row + 8 } else { 0 };
    let toolbar = tabs + 4;
    let status = toolbar + row + 4;
    let top = status + 18;
    let side = match mode {
        1 => (requested_width as i32)
            .clamp(160, 360)
            .min((w - 360).max(56)),
        2 => 56,
        _ => 0,
    }
    .min(w);
    let count = if side == 0 {
        ((w - 170) / 150).clamp(1, ROWS as i32)
    } else {
        ((h - 148) / (row + 4)).clamp(1, ROWS as i32)
    } as usize;
    Layout {
        web: Box2::new(side, top, w - side, h - top).clipped(w, h),
        row,
        side,
        toolbar,
        status,
        count,
        compact: w - side < 820,
    }
}
pub fn anchored(start: usize, active: usize, len: usize, count: usize, follow: bool) -> usize {
    let count = count.max(1);
    let last = len.saturating_sub(count);
    let start = start.min(last);
    let active = active.min(len.saturating_sub(1));
    if follow && (active < start || active >= start.saturating_add(count)) {
        (active / count * count).min(last)
    } else {
        start
    }
}
pub fn chrome_label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(*c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(200).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_geometry_matrix() {
        for size in [
            (-2, -3),
            (0, 0),
            (480, 320),
            (1024, 600),
            (1280, 720),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ] {
            for dpi in [96, 120, 144, 192] {
                for m in 0..3 {
                    for d in 0..3 {
                        let w = (size.0 * 96 / dpi).max(0);
                        let h = (size.1 * 96 / dpi).max(0);
                        let g = layout(w, h, m, 224, d);
                        let r = g.web;
                        assert!((1..=ROWS).contains(&g.count));
                        assert!(
                            r.x >= g.side
                                && r.y >= g.status.min(h)
                                && r.x + r.w <= w
                                && r.y + r.h <= h
                                && r.w >= 0
                                && r.h >= 0
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn follow_without_materialization() {
        for len in 1..=100 {
            for i in 0..len {
                for c in 1..=ROWS {
                    let o = anchored(0, i, len, c, true);
                    assert!((o..o + c).contains(&i));
                    assert_eq!((len - o).min(c), len.min(c));
                }
            }
        }
        assert_eq!(anchored(24, 0, 100, 6, false), 24);
        assert_eq!(anchored(0, 10, 11, 5, true), 6);
        assert_eq!(anchored(6, 9, 11, 5, true), 6);
        assert_eq!(anchored(5, 5, 6, 5, true), 1);
        assert_eq!(anchored(999, 0, 11, 5, false), 6);
        assert_eq!(anchored(999, 0, 0, 5, false), 0);
    }
    #[test]
    fn chrome_label_does_not_spoof_origin() {
        assert_eq!(chrome_label("a\u{202e}bc\n"), "abc");
        assert_eq!(chrome_label(&"x".repeat(900)).len(), 200);
    }
}
