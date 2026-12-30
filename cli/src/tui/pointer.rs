//! Clicks. Targets live for one frame. A click needs its press and release
//! on the same target, so a drag or a screen that changed in between does
//! nothing.
use ratatui::layout::Rect;

pub(super) struct Pointer<T> {
    targets: Vec<(Rect, T)>,
    down: Option<T>,
}
impl<T> Default for Pointer<T> {
    fn default() -> Self {
        Self {
            targets: vec![],
            down: None,
        }
    }
}
impl<T: Copy + PartialEq> Pointer<T> {
    /// Call before each frame. A press survives it, because a running job
    /// redraws several times during one click.
    pub fn redraw(&mut self) {
        self.targets.clear();
    }
    pub fn forget(&mut self) {
        self.targets.clear();
        self.down = None;
    }
    pub fn add(&mut self, area: Rect, target: T) {
        if !area.is_empty() {
            self.targets.push((area, target));
        }
    }
    fn hit(&self, at: (u16, u16)) -> Option<T> {
        // The last one drawn is on top.
        let hit = self
            .targets
            .iter()
            .rev()
            .find(|(r, _)| r.contains(at.into()));
        hit.map(|(_, target)| *target)
    }
    pub fn press(&mut self, at: (u16, u16)) {
        self.down = self.hit(at);
    }
    pub fn release(&mut self, at: (u16, u16)) -> Option<T> {
        let down = self.down.take()?;
        (self.hit(at) == Some(down)).then_some(down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_click_needs_both_halves_on_one_target() {
        let mut p = Pointer::default();
        p.add(Rect::new(0, 0, 10, 2), 'a');
        p.add(Rect::new(4, 0, 4, 1), 'b');
        p.press((5, 0));
        p.redraw();
        p.add(Rect::new(4, 0, 4, 1), 'b');
        assert_eq!(p.release((6, 0)), Some('b'));
        assert_eq!(p.release((6, 0)), None);
        p.press((5, 0));
        assert_eq!(p.release((20, 0)), None);
        p.press((5, 0));
        p.forget();
        assert_eq!(p.release((5, 0)), None);
    }
}
