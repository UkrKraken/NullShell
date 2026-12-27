//! Pure BSP for one work area. IDs are opaque and supplied by the caller.
#![forbid(unsafe_code)]

mod geometry;
pub use geometry::{Rect, Size};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WindowId(pub u64);

/// Direction of the divider, not the direction in which children grow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ratio(f64);

impl Ratio {
    pub const HALF: Self = Self(0.5);
    pub fn new(value: f64) -> Option<Self> {
        (0.15..=0.85).contains(&value).then_some(Self(value))
    }
    pub fn get(self) -> f64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gaps {
    pub inner: u32,
    pub outer: u32,
}

impl Default for Gaps {
    fn default() -> Self {
        Self { inner: 8, outer: 8 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub id: WindowId,
    pub rect: Rect,
    pub fits: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(WindowId, Size),
    Split {
        axis: Axis,
        ratio: Ratio,
        first: Box<Node>,
        second: Box<Node>,
    },
}

impl Node {
    fn leaf_mut(&mut self, id: WindowId) -> Option<&mut Self> {
        match self {
            Self::Leaf(key, _) if *key == id => Some(self),
            Self::Leaf(..) => None,
            Self::Split { first, second, .. } => first.leaf_mut(id).or_else(|| second.leaf_mut(id)),
        }
    }

    fn minimum(&self) -> Size {
        match self {
            Self::Leaf(_, size) => *size,
            Self::Split {
                axis,
                first,
                second,
                ..
            } => first.minimum().joined(*axis, second.minimum()),
        }
    }

    fn adjust(&mut self, id: WindowId, value: Ratio) -> bool {
        let Self::Split {
            ratio,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        if matches!(**first, Self::Leaf(key, _) if key == id)
            || matches!(**second, Self::Leaf(key, _) if key == id)
        {
            *ratio = value;
            true
        } else {
            first.adjust(id, value) || second.adjust(id, value)
        }
    }

    fn without(self, id: WindowId) -> Option<Self> {
        match self {
            Self::Leaf(key, _) => (key != id).then_some(self),
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => match (first.without(id), second.without(id)) {
                (Some(a), Some(b)) => Some(Self::Split {
                    axis,
                    ratio,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (a, b) => a.or(b),
            },
        }
    }

    fn place(&self, rect: Rect, inner: u32, out: &mut Vec<Tile>) {
        match self {
            Self::Leaf(id, min) => out.push(Tile {
                id: *id,
                rect,
                fits: rect.width() >= min.width && rect.height() >= min.height,
            }),
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let (a, b) = rect.split(*axis, *ratio, inner, first.minimum(), second.minimum());
                first.place(a, inner, out);
                second.place(b, inner, out);
            }
        }
    }
}

/// Bounded to keep recursion and preview costs predictable even for a chain.
pub const MAX_WINDOWS: usize = 128;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    root: Option<Node>,
    tiled: BTreeMap<WindowId, Size>,
    floating: BTreeMap<WindowId, Size>,
}

impl Workspace {
    pub fn insert(
        &mut self,
        id: WindowId,
        min: Size,
        beside: Option<WindowId>,
        axis: Axis,
        ratio: Ratio,
    ) -> bool {
        if self.tiled.len() + self.floating.len() >= MAX_WINDOWS
            || self.tiled.contains_key(&id)
            || self.floating.contains_key(&id)
        {
            return false;
        }
        let leaf = Node::Leaf(id, min);
        match (&mut self.root, beside) {
            (None, None) => self.root = Some(leaf),
            (Some(root), Some(target)) => {
                let Some(old) = root.leaf_mut(target) else {
                    return false;
                };
                *old = Node::Split {
                    axis,
                    ratio,
                    first: Box::new(old.clone()),
                    second: Box::new(leaf),
                };
            }
            _ => return false,
        }
        self.tiled.insert(id, min);
        true
    }

    pub fn remove(&mut self, id: WindowId) -> bool {
        if self.floating.remove(&id).is_some() {
            return true;
        }
        if self.tiled.remove(&id).is_none() {
            return false;
        }
        self.root = self.root.take().and_then(|tree| tree.without(id));
        true
    }

    pub fn float(&mut self, id: WindowId) -> bool {
        let Some(&min) = self.tiled.get(&id) else {
            return false;
        };
        self.remove(id);
        self.floating.insert(id, min);
        true
    }

    pub fn retile(
        &mut self,
        id: WindowId,
        beside: Option<WindowId>,
        axis: Axis,
        ratio: Ratio,
    ) -> bool {
        let Some(min) = self.floating.remove(&id) else {
            return false;
        };
        if self.insert(id, min, beside, axis, ratio) {
            return true;
        }
        self.floating.insert(id, min);
        false
    }

    pub fn swap(&mut self, a: WindowId, b: WindowId) -> bool {
        if a == b || !self.tiled.contains_key(&a) || !self.tiled.contains_key(&b) {
            return false;
        }
        fn exchange(node: &mut Node, a: WindowId, b: WindowId, sizes: &BTreeMap<WindowId, Size>) {
            match node {
                Node::Leaf(id, min) => {
                    if *id == a {
                        *id = b;
                    } else if *id == b {
                        *id = a;
                    }
                    *min = sizes[id];
                }
                Node::Split { first, second, .. } => {
                    exchange(first, a, b, sizes);
                    exchange(second, a, b, sizes);
                }
            }
        }
        if let Some(root) = &mut self.root {
            exchange(root, a, b, &self.tiled);
        }
        true
    }

    /// Change the closest parent divider.
    pub fn resize(&mut self, id: WindowId, ratio: Ratio) -> bool {
        self.root.as_mut().is_some_and(|r| r.adjust(id, ratio))
    }

    pub fn layout(&self, area: Rect, gaps: Gaps) -> Vec<Tile> {
        let mut out = Vec::with_capacity(self.tiled.len());
        if let Some(root) = &self.root {
            root.place(area.inset(gaps.outer, root.minimum()), gaps.inner, &mut out);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Down,
    Up,
    Right,
}

/// Prefer a shared edge over a diagonal, then the nearest edge and centre.
pub fn neighbor(tiles: &[Tile], from: WindowId, direction: Direction) -> Option<WindowId> {
    let src = tiles.iter().find(|t| t.id == from)?.rect;
    let axes = |r: Rect| match direction {
        Direction::Left | Direction::Right => (r.left, r.right, r.top, r.bottom),
        Direction::Up | Direction::Down => (r.top, r.bottom, r.left, r.right),
    };
    let (start, end, lo, hi) = axes(src);
    tiles
        .iter()
        .filter(|t| t.id != from)
        .filter_map(|t| {
            let (a, b, c, d) = axes(t.rect);
            let gap = match direction {
                Direction::Left | Direction::Up if b <= start => b.abs_diff(start),
                Direction::Right | Direction::Down if a >= end => a.abs_diff(end),
                _ => return None,
            };
            let overlap = lo.max(c) < hi.min(d);
            let offset = (i64::from(lo) + i64::from(hi)).abs_diff(i64::from(c) + i64::from(d));
            Some((!overlap, gap, offset, t.id))
        })
        .min()
        .map(|key| key.3)
}

impl Node {
    fn grow(&mut self, id: WindowId, delta: f64) -> bool {
        let Self::Split {
            first,
            second,
            ratio,
            ..
        } = self
        else {
            return false;
        };
        let change = if matches!(**first,Self::Leaf(key,_) if key==id) {
            delta
        } else if matches!(**second,Self::Leaf(key,_) if key==id) {
            -delta
        } else {
            return first.grow(id, delta) || second.grow(id, delta);
        };
        *ratio = Ratio((ratio.get() + change).clamp(0.15, 0.85));
        true
    }
}

impl Workspace {
    /// Positive delta increases the selected child's share on either side.
    pub fn grow(&mut self, id: WindowId, delta: f64) -> bool {
        delta.is_finite() && self.root.as_mut().is_some_and(|r| r.grow(id, delta))
    }
}
mod edit;
pub use edit::Pattern;
