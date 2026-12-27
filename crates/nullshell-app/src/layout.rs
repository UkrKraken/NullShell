//! One persistent BSP per work area. Edits are committed only when all
//! applications fit and pinned windows retain their exact visible rectangles.
use crate::config::Config;
use nullshell_core::{
    Axis, Direction, Gaps, Pattern, Rect, Size, Tile, WindowId, Workspace, neighbor,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Bsp,
    Master,
    Grid,
    Spiral,
    Monocle,
    Floating,
}

#[derive(Clone, Copy, Debug)]
pub enum Edit {
    Swap(WindowId, WindowId),
    Move(WindowId, WindowId, Direction),
    Edge(WindowId, Direction, i32),
    Grow(WindowId, f64),
    Orient(WindowId, Axis),
    Balance,
    Rotate,
    Mirror,
    Mode(Mode),
    Lock(WindowId),
}

#[derive(Clone, Debug, PartialEq, Default)]
struct State {
    tree: Workspace,
    pattern: Option<Pattern>,
    view: Option<Mode>,
    pins: BTreeSet<WindowId>,
}
impl State {
    fn arrange(&mut self) {
        if let Some(pattern) = self.pattern {
            self.tree.arrange(pattern)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Layout {
    state: State,
    area: Rect,
    gaps: Gaps,
    smart: bool,
    tiles: Vec<Tile>,
    history: Vec<State>,
}

impl Layout {
    pub fn new(area: Rect, gaps: Gaps) -> Self {
        Self {
            area,
            gaps,
            smart: false,
            state: State::default(),
            tiles: vec![],
            history: vec![],
        }
    }
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }
    pub fn tile(&self, id: WindowId) -> Option<Rect> {
        self.tiles.iter().find(|t| t.id == id).map(|t| t.rect)
    }
    pub fn mode(&self) -> Mode {
        self.state.view.unwrap_or(match self.state.pattern {
            Some(Pattern::Master) => Mode::Master,
            Some(Pattern::Spiral) => Mode::Spiral,
            Some(Pattern::Grid) => Mode::Grid,
            None => Mode::Bsp,
        })
    }
    pub fn pinned(&self, id: WindowId) -> bool {
        self.state.pins.contains(&id)
    }
    fn compute(&self, s: &State) -> Vec<Tile> {
        let mut result = s.tree.layout(self.area, self.gaps);
        if s.view == Some(Mode::Monocle) || (self.smart && result.len() == 1) {
            for t in &mut result {
                t.rect = self.area;
            }
        }
        result
    }
    pub fn retain(&mut self, mut keep: impl FnMut(WindowId) -> bool) {
        let mut dirty = false;
        for t in &self.tiles {
            if !keep(t.id) {
                self.state.pins.remove(&t.id);
                dirty |= self.state.tree.remove(t.id);
            }
        }
        if dirty {
            self.history.clear();
            let mut next = self.state.clone();
            next.arrange();
            let result = self.compute(&next);
            if result.iter().all(|t| t.fits) {
                self.state = next;
                self.tiles = result;
            } else {
                self.state.pattern = None;
                self.tiles = self.compute(&self.state);
            }
        }
    }

    fn valid(&self, state: &State) -> Option<Vec<Tile>> {
        let result = self.compute(state);
        if result
            .iter()
            .any(|t| !t.fits || (self.pinned(t.id) && self.tile(t.id) != Some(t.rect)))
        {
            None
        } else {
            Some(result)
        }
    }

    pub fn admit(
        &mut self,
        id: WindowId,
        min: Size,
        cfg: &Config,
        split: Option<(WindowId, Axis)>,
    ) -> bool {
        if self.tile(id).is_some() {
            return true;
        }
        self.smart = cfg.controls.smart_gaps;
        let target = split
            .filter(|(key, _)| self.tile(*key).is_some())
            .or_else(|| {
                self.tiles
                    .iter()
                    .filter(|t| !self.pinned(t.id))
                    .max_by_key(|t| u64::from(t.rect.width()) * u64::from(t.rect.height()))
                    .map(|t| (t.id, cfg.axis(t.rect)))
            });
        let mut next = self.state.clone();
        if !next.tree.insert(
            id,
            min,
            target.map(|t| t.0),
            target.map_or(self.area.long_axis(), |t| t.1),
            cfg.ratio,
        ) {
            return false;
        }
        if split.is_some() {
            next.pattern = None;
        }
        next.arrange();
        let Some(result) = self.valid(&next) else {
            return false;
        };
        self.state = next;
        self.tiles = result;
        self.history.clear();
        true
    }

    pub fn neighbor(&self, from: WindowId, direction: Direction) -> Option<WindowId> {
        neighbor(&self.tiles, from, direction)
    }
    pub fn swap(&mut self, from: WindowId, to: WindowId) {
        self.edit(Edit::Swap(from, to));
    }
    pub fn grow(&mut self, id: WindowId, delta: f64) {
        self.edit(Edit::Grow(id, delta));
    }
    fn commit(&mut self, next: State) -> bool {
        let Some(result) = self.valid(&next) else {
            return false;
        };
        if next != self.state {
            if self.history.len() >= 32 {
                self.history.remove(0);
            }
            self.history.push(std::mem::replace(&mut self.state, next));
            self.tiles = result;
        }
        true
    }
    pub fn undo(&mut self) -> bool {
        let Some(state) = self.history.pop() else {
            return false;
        };
        self.state = state;
        self.tiles = self.compute(&self.state);
        true
    }
    pub fn save(&self) -> String {
        self.state.tree.shape()
    }
    pub fn load(&mut self, text: &str) -> bool {
        let mut next = self.state.clone();
        next.pattern = None;
        next.view = None;
        next.tree.load_shape(text) && self.commit(next)
    }
    pub fn preview(&self, edit: Edit, id: WindowId) -> Option<Rect> {
        let mut draft = Self {
            state: self.state.clone(),
            area: self.area,
            gaps: self.gaps,
            smart: self.smart,
            tiles: self.tiles.clone(),
            history: vec![],
        };
        draft.edit(edit).then(|| draft.tile(id)).flatten()
    }
    pub fn edit(&mut self, edit: Edit) -> bool {
        use self::Mode as M;
        use Edit::*;
        let mut next = self.state.clone();
        if next.view.is_some() && !matches!(edit, Mode(_)) {
            return false;
        }
        let tree = &mut next.tree;
        match edit {
            Mode(mode) => {
                if !next.pins.is_empty() && matches!(mode, M::Monocle | M::Floating) {
                    return false;
                }
                match mode {
                    M::Monocle | M::Floating => {
                        next.view = (next.view != Some(mode)).then_some(mode);
                    }
                    _ => {
                        next.view = None;
                        next.pattern = match mode {
                            M::Master => Some(Pattern::Master),
                            M::Grid => Some(Pattern::Grid),
                            M::Spiral => Some(Pattern::Spiral),
                            _ => None,
                        };
                        next.arrange();
                    }
                }
            }
            Swap(a, b) => {
                if !tree.swap(a, b) {
                    return false;
                }
            }
            Move(a, b, side) => {
                if !tree.relocate(a, b, side) {
                    return false;
                }
                next.pattern = None;
            }
            Orient(id, axis) => {
                if !tree.orient(id, axis) {
                    return false;
                }
                next.pattern = None;
            }
            Rotate => {
                tree.rotate();
                next.pattern = None;
            }
            Mirror => {
                tree.mirror();
                next.pattern = None;
            }
            Balance => {
                tree.balance();
            }
            Lock(id) => {
                if self.tile(id).is_none() {
                    return false;
                }
                if !next.pins.remove(&id) {
                    next.pins.insert(id);
                }
            }
            Edge(id, side, pixels) => {
                if !tree.move_edge(self.area, self.gaps, id, side, pixels)
                    || self.compute(&next) == self.tiles
                {
                    return false;
                }
            }
            Grow(id, delta) => {
                if !tree.grow(id, delta) {
                    return false;
                }
                if self.compute(&next) == self.tiles || self.valid(&next).is_none() {
                    // If the direct parent has reached a minimum, try another side.
                    for side in [
                        Direction::Right,
                        Direction::Left,
                        Direction::Down,
                        Direction::Up,
                    ] {
                        let span = if side.axis() == Axis::Vertical {
                            self.area.width()
                        } else {
                            self.area.height()
                        };
                        if self.edit(Edge(id, side, (delta * f64::from(span)).round() as i32)) {
                            return true;
                        }
                    }
                    return false;
                }
            }
        }
        self.commit(next)
    }
}

pub fn drop_edit(id: WindowId, target: Tile, x: i32, y: i32) -> Option<Edit> {
    let r = target.rect;
    if target.id == id || x < r.left || x >= r.right || y < r.top || y >= r.bottom {
        return None;
    }
    let fx = f64::from(x.abs_diff(r.left)) / f64::from(r.width());
    let fy = f64::from(y.abs_diff(r.top)) / f64::from(r.height());
    let (distance, side) = [
        (fx, Direction::Left),
        (1. - fx, Direction::Right),
        (fy, Direction::Up),
        (1. - fy, Direction::Down),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(if distance < 0.25 {
        Edit::Move(id, target.id, side)
    } else {
        Edit::Swap(id, target.id)
    })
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

#[cfg(test)]
mod editing_tests {
    use super::*;
    use Direction::*;
    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);
    const C: WindowId = WindowId(3);
    fn three() -> Layout {
        let cfg = Config::default();
        let mut d = Layout::new(Rect::new(-1920, 0, 0, 1080), cfg.gaps(96));
        for (id, split) in [
            (A, None),
            (B, Some((A, Axis::Vertical))),
            (C, Some((B, Axis::Horizontal))),
        ] {
            assert!(d.admit(
                id,
                Size {
                    width: 90,
                    height: 70
                },
                &cfg,
                split
            ));
        }
        d
    }
    #[test]
    fn directional_resize_finds_ancestor_with_shared_edge() {
        let mut d = three();
        assert!(!d.edit(Edit::Edge(C, Right, 20)));
        let r = d.tile(C).unwrap();
        for (side, delta) in [(Left, 35), (Up, 55), (Left, -15), (Up, -15)] {
            assert!(d.edit(Edit::Edge(C, side, delta)));
        }
        assert_eq!(
            d.tile(C).unwrap(),
            Rect::new(r.left - 20, r.top - 40, r.right, r.bottom)
        );
        assert_eq!(d.tile(A).unwrap().right + 8, r.left - 20);
        assert_eq!(d.tile(B).unwrap().bottom + 8, r.top - 40);
        assert!(d.edit(Edit::Edge(B, Down, 10)));
        assert!(d.edit(Edit::Edge(A, Right, 10)));
    }
    #[test]
    fn immediate_orientation_and_undo_preserve_membership() {
        let mut d = three();
        let old = d.tiles.clone();
        assert!(d.edit(Edit::Orient(C, Axis::Vertical)));
        assert_eq!(d.tile(B).unwrap().right + 8, d.tile(C).unwrap().left);
        assert!(d.undo());
        assert_eq!(old, d.tiles);
        assert!(d.edit(Edit::Orient(A, Axis::Horizontal)));
        assert_eq!(d.tile(A).unwrap().bottom + 8, d.tile(B).unwrap().top);
        d.retain(|id| id != C);
        assert!(!d.undo());
    }
    #[test]
    fn drop_zones_predict_committed_geometry_without_moving_anything() {
        let d = three();
        let target = d.tiles[0];
        let r = target.rect;
        let x = (r.left + r.right) / 2;
        let y = (r.top + r.bottom) / 2;
        assert!(matches!(drop_edit(C, target, x, y), Some(Edit::Swap(C, A))));
        assert!(drop_edit(A, target, x, y).is_none());
        for (x, y, side) in [
            (r.left, y, Left),
            (r.right - 1, y, Right),
            (x, r.top, Up),
            (x, r.bottom - 1, Down),
        ] {
            let e = drop_edit(C, target, x, y).unwrap();
            assert!(matches!(e,Edit::Move(C,A,s) if s==side));
            let mut trial = d.clone();
            let next = trial.preview(e, C).unwrap();
            assert_eq!(trial.tiles, d.tiles);
            assert!(trial.edit(e));
            assert_eq!(trial.tile(C), Some(next));
            assert_eq!(trial.neighbor(A, side), Some(C));
        }
    }
    #[test]
    fn pin_rejects_collateral_edits_and_allows_independent_changes() {
        let mut d = three();
        let old = d.tiles.clone();
        assert!(d.edit(Edit::Lock(A)));
        for e in [
            Edit::Mirror,
            Edit::Mode(Mode::Monocle),
            Edit::Edge(C, Left, 55),
            Edit::Swap(A, C),
        ] {
            assert!(!d.edit(e));
            assert_eq!(d.tiles, old);
        }
        assert!(d.edit(Edit::Swap(B, C)));
        assert!(d.edit(Edit::Lock(A)));
        assert!(d.edit(Edit::Mirror));
    }
    #[test]
    fn spatial_transforms_and_views_are_reversible() {
        let mut d = three();
        let initial = d.tiles.clone();
        for _ in 0..4 {
            assert!(d.edit(Edit::Rotate));
        }
        assert_eq!(initial, d.tiles);
        for _ in 0..2 {
            assert!(d.edit(Edit::Mirror));
        }
        assert_eq!(initial, d.tiles);
        for mode in [Mode::Master, Mode::Grid, Mode::Spiral, Mode::Bsp] {
            assert!(d.edit(Edit::Mode(mode)));
            assert_eq!(d.mode(), mode);
            let tiled = d.tiles.clone();
            for view in [Mode::Monocle, Mode::Floating] {
                assert!(d.edit(Edit::Mode(view)));
                if view == Mode::Monocle {
                    assert!(d.tiles.iter().all(|t| t.rect == d.area))
                }
                assert!(d.edit(Edit::Mode(view)));
                assert_eq!(d.tiles, tiled);
                assert_eq!(d.mode(), mode);
            }
        }
    }
    #[test]
    fn portable_profiles_validate_structure_and_ids() {
        let mut d = three();
        d.edit(Edit::Swap(A, C));
        d.edit(Edit::Edge(B, Left, 41));
        let shape = d.save();
        let mut other = three();
        for invalid in [
            "",
            "v0.4 0 1",
            "v0.4 v0.5 1 1 2",
            "v0.4 vNaN 1 0 2",
            "v0.4 v0.5 1 0 7",
            &format!("{shape} extra"),
            &"v0.5 ".repeat(1000),
        ] {
            assert!(!other.load(invalid));
            assert_eq!(other.tiles, three().tiles);
        }
        assert!(other.load(&shape));
        assert_eq!(other.tiles, d.tiles);
        other.edit(Edit::Balance);
        let areas: Vec<_> = other
            .tiles
            .iter()
            .map(|t| t.rect.width() * t.rect.height())
            .collect();
        let min = areas.iter().min().unwrap();
        let max = areas.iter().max().unwrap();
        assert!(max - min < max / 50);
    }
    #[test]
    fn smart_gaps_remove_only_the_single_outer_margin() {
        let mut d = three();
        d.retain(|_| false);
        let mut cfg = Config::default();
        cfg.controls.smart_gaps = true;
        assert!(d.admit(A, Size::default(), &cfg, None));
        assert_eq!(d.tile(A), Some(d.area));
        assert!(d.admit(B, Size::default(), &cfg, None));
        assert_eq!(d.tile(A).unwrap().left, d.area.left + 8);
        d.retain(|key| key == B);
        assert_eq!(d.tile(B), Some(d.area));
    }
    #[test]
    fn modes_with_five_windows_keep_all_rectangles_disjoint() {
        let mut d = three();
        for id in [4, 5] {
            assert!(d.admit(
                WindowId(id),
                Size {
                    width: 80,
                    height: 80
                },
                &Config::default(),
                None
            ));
        }
        for mode in [Mode::Grid, Mode::Spiral, Mode::Master] {
            assert!(d.edit(Edit::Mode(mode)));
            assert_eq!(d.tiles.len(), 5);
            for (i, t) in d.tiles.iter().enumerate() {
                let a = t.rect;
                for u in &d.tiles[i + 1..] {
                    let b = u.rect;
                    assert!(
                        a.right <= b.left
                            || b.right <= a.left
                            || a.bottom <= b.top
                            || b.bottom <= a.top
                    );
                }
            }
        }
    }
}
