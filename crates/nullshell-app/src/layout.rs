//! One persistent BSP per work area. Preserve edits across unrelated events.
use crate::config::Config;
use nullshell_core::{Axis, Direction, Gaps, Rect, Size, Tile, WindowId, Workspace, neighbor};

pub struct Layout {
    tree: Workspace,
    area: Rect,
    gaps: Gaps,
    tiles: Vec<Tile>,
}

impl Layout {
    pub fn new(area: Rect, gaps: Gaps) -> Self {
        Self {
            area,
            gaps,
            tiles: vec![],
            tree: Workspace::default(),
        }
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    fn update(&mut self) {
        self.tiles = self.tree.layout(self.area, self.gaps);
    }

    pub fn retain(&mut self, mut keep: impl FnMut(WindowId) -> bool) {
        let mut dirty = false;
        for t in &self.tiles {
            if !keep(t.id) {
                dirty |= self.tree.remove(t.id);
            }
        }
        if dirty {
            self.update();
        }
    }

    /// If no space remains, leave the newcomer unmanaged instead of
    /// producing undersized rectangles or disturbing the current tree.
    pub fn admit(
        &mut self,
        id: WindowId,
        min: Size,
        cfg: &Config,
        split: Option<(WindowId, Axis)>,
    ) -> bool {
        if self.tiles.iter().any(|t| t.id == id) {
            return true;
        }
        let target = split
            .and_then(|(key, axis)| self.tiles.iter().find(|t| t.id == key).map(|_| (key, axis)))
            .or_else(|| {
                self.tiles
                    .iter()
                    .max_by_key(|t| u64::from(t.rect.width()) * u64::from(t.rect.height()))
                    .map(|t| (t.id, cfg.axis(t.rect)))
            });
        let mut trial = self.tree.clone();
        if !trial.insert(
            id,
            min,
            target.map(|t| t.0),
            target.map_or(self.area.long_axis(), |t| t.1),
            cfg.ratio,
        ) {
            return false;
        }
        let result = trial.layout(self.area, self.gaps);
        if result.iter().any(|t| !t.fits) {
            return false;
        }
        self.tree = trial;
        self.tiles = result;
        true
    }

    pub fn neighbor(&self, from: WindowId, direction: Direction) -> Option<WindowId> {
        neighbor(&self.tiles, from, direction)
    }

    pub fn swap(&mut self, from: WindowId, to: WindowId) {
        if self.tree.swap(from, to) {
            self.update();
            if self.tiles.iter().any(|t| !t.fits) {
                self.tree.swap(to, from);
                self.update();
            }
        }
    }

    pub fn grow(&mut self, id: WindowId, delta: f64) {
        if self.tree.grow(id, delta) {
            self.update();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_membership_preserves_edits_and_refuses_oversize() {
        let cfg = Config::default();
        let mut d = Layout::new(Rect::new(-1000, 0, 0, 800), cfg.gaps(96));
        let min = Size {
            width: 100,
            height: 100,
        };
        let (a, b, c) = (WindowId(1), WindowId(2), WindowId(3));
        assert!(d.admit(a, min, &cfg, None));
        assert!(d.admit(b, min, &cfg, None));
        d.grow(a, 0.1);
        d.swap(a, b);
        let edited = d.tiles.clone();
        assert_eq!(edited[0].id, b);
        assert!(d.admit(a, min, &cfg, None));
        assert!(d.admit(c, min, &cfg, Some((a, Axis::Horizontal))));
        assert_eq!(d.tiles[1].rect.left, d.tiles[2].rect.left);
        d.retain(|id| id != c);
        assert_eq!(d.tiles, edited);
        assert!(!d.admit(
            c,
            Size {
                width: 1024,
                height: 200
            },
            &cfg,
            None
        ));
        assert_eq!(d.tiles, edited);
        d.retain(|_| false);
        assert!(d.tiles.is_empty());
    }
}
