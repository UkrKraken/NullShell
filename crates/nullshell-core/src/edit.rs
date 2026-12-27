//! Spatial edits operate on actual divider spans, including clamped minima.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pattern {
    Master,
    Grid,
    Spiral,
}

impl Direction {
    pub fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Vertical,
            Self::Up | Self::Down => Axis::Horizontal,
        }
    }
    pub fn leading(self) -> bool {
        matches!(self, Self::Left | Self::Up)
    }
}

impl Node {
    fn contains(&self, id: WindowId) -> bool {
        match self {
            Self::Leaf(k, _) => *k == id,
            Self::Split { first, second, .. } => first.contains(id) || second.contains(id),
        }
    }

    fn parent(&mut self, id: WindowId) -> Option<&mut Node> {
        if let Self::Split { first, second, .. } = self
            && (matches!(**first, Self::Leaf(k,_) if k==id)
                || matches!(**second, Self::Leaf(k,_) if k==id))
        {
            return Some(self);
        }
        match self {
            Self::Split { first, second, .. } => first.parent(id).or_else(|| second.parent(id)),
            _ => None,
        }
    }

    fn edge(&mut self, rect: Rect, gap: u32, id: WindowId, edge: Direction, pixels: i32) -> bool {
        let Self::Split {
            axis,
            ratio,
            first,
            second,
        } = self
        else {
            return false;
        };
        let (a, b) = rect.split(*axis, *ratio, gap, first.minimum(), second.minimum());
        let left = first.contains(id);
        let (child, area) = if left {
            (&mut *first, a)
        } else {
            (&mut *second, b)
        };
        if child.edge(area, gap, id, edge, pixels) {
            return true;
        }
        if *axis != edge.axis() || left == edge.leading() {
            return false;
        }
        let span = |r: Rect| {
            if *axis == Axis::Vertical {
                r.width()
            } else {
                r.height()
            }
        };
        let total = f64::from(span(a)) + f64::from(span(b));
        if total > 0.0 {
            let delta = if left {
                f64::from(pixels)
            } else {
                -f64::from(pixels)
            };
            *ratio = Ratio(((f64::from(span(a)) + delta) / total).clamp(0.15, 0.85));
        }
        true
    }

    fn transform(&mut self, rotate: bool) {
        if let Self::Split {
            axis,
            ratio,
            first,
            second,
        } = self
        {
            let reverse = if rotate {
                *axis == Axis::Horizontal
            } else {
                *axis == Axis::Vertical
            };
            if reverse {
                std::mem::swap(first, second);
                *ratio = Ratio((1.0 - ratio.get()).clamp(0.15, 0.85));
            }
            if rotate {
                *axis = match axis {
                    Axis::Vertical => Axis::Horizontal,
                    Axis::Horizontal => Axis::Vertical,
                };
            }
            first.transform(rotate);
            second.transform(rotate);
        }
    }

    fn balance(&mut self) -> usize {
        if let Self::Split {
            first,
            second,
            ratio,
            ..
        } = self
        {
            let a = first.balance();
            let b = second.balance();
            *ratio = Ratio((a as f64 / (a + b) as f64).clamp(0.15, 0.85));
            a + b
        } else {
            1
        }
    }
    fn ordered(&self, out: &mut Vec<Node>) {
        match self {
            Self::Leaf(..) => out.push(self.clone()),
            Self::Split { first, second, .. } => {
                first.ordered(out);
                second.ordered(out);
            }
        }
    }

    fn split(axis: Axis, r: f64, a: Node, b: Node) -> Self {
        Self::Split {
            axis,
            ratio: Ratio(r),
            first: Box::new(a),
            second: Box::new(b),
        }
    }
    fn line(nodes: &[Node], axis: Axis) -> Self {
        if nodes.len() == 1 {
            return nodes[0].clone();
        }
        let i = nodes.len() / 2;
        Self::split(
            axis,
            i as f64 / nodes.len() as f64,
            Self::line(&nodes[..i], axis),
            Self::line(&nodes[i..], axis),
        )
    }
    fn spiral(nodes: &[Node], step: usize) -> Self {
        if nodes.len() == 1 {
            return nodes[0].clone();
        }
        let axis = if step.is_multiple_of(2) {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        let a = nodes[0].clone();
        let b = Self::spiral(&nodes[1..], step + 1);
        if step % 4 < 2 {
            Self::split(axis, 0.5, a, b)
        } else {
            Self::split(axis, 0.5, b, a)
        }
    }
}

impl Workspace {
    pub fn orient(&mut self, id: WindowId, value: Axis) -> bool {
        let Some(Node::Split { axis, .. }) = self.root.as_mut().and_then(|n| n.parent(id)) else {
            return false;
        };
        *axis = value;
        true
    }
    pub fn move_edge(
        &mut self,
        area: Rect,
        gaps: Gaps,
        id: WindowId,
        edge: Direction,
        pixels: i32,
    ) -> bool {
        if !self.tiled.contains_key(&id) {
            return false;
        }
        self.root.as_mut().is_some_and(|n| {
            n.edge(
                area.inset(gaps.outer, n.minimum()),
                gaps.inner,
                id,
                edge,
                pixels,
            )
        })
    }
    pub fn relocate(&mut self, id: WindowId, target: WindowId, side: Direction) -> bool {
        if id == target || !self.tiled.contains_key(&target) || !self.float(id) {
            return false;
        }
        self.retile(id, Some(target), side.axis(), Ratio::HALF)
            && (!side.leading() || self.swap(id, target))
    }
    pub fn rotate(&mut self) {
        if let Some(n) = &mut self.root {
            n.transform(true)
        }
    }
    pub fn mirror(&mut self) {
        if let Some(n) = &mut self.root {
            n.transform(false)
        }
    }
    pub fn balance(&mut self) {
        if let Some(n) = &mut self.root {
            n.balance();
        }
    }
    pub fn arrange(&mut self, pattern: Pattern) {
        let Some(n) = &self.root else { return };
        let mut leaves = vec![];
        n.ordered(&mut leaves);
        let count = leaves.len();
        if count < 2 {
            return;
        }
        self.root = Some(match pattern {
            Pattern::Master => Node::split(
                Axis::Vertical,
                0.6,
                leaves[0].clone(),
                Node::line(&leaves[1..], Axis::Horizontal),
            ),
            Pattern::Grid => {
                let cols = (count as f64).sqrt().ceil() as usize;
                let rows = count.div_ceil(cols);
                let bands: Vec<_> = (0..rows)
                    .map(|i| {
                        let start = (i * count).div_ceil(rows);
                        let end = ((i + 1) * count).div_ceil(rows);
                        Node::line(&leaves[start..end], Axis::Vertical)
                    })
                    .collect();
                Node::line(&bands, Axis::Horizontal)
            }
            Pattern::Spiral => Node::spiral(&leaves, 0),
        })
    }

    /// Portable preorder, leaves reference admission order. No process metadata.
    pub fn shape(&self) -> String {
        fn emit(n: &Node, ids: &[WindowId], out: &mut Vec<String>) {
            match n {
                Node::Leaf(id, _) => out.push(ids.binary_search(id).expect("tiled id").to_string()),
                Node::Split {
                    axis,
                    ratio,
                    first,
                    second,
                } => {
                    out.push(format!(
                        "{}{}",
                        if *axis == Axis::Vertical { 'v' } else { 'h' },
                        ratio.get()
                    ));
                    emit(first, ids, out);
                    emit(second, ids, out);
                }
            }
        }
        let mut out = vec![];
        if let Some(n) = &self.root {
            emit(n, &self.tiled.keys().copied().collect::<Vec<_>>(), &mut out);
        }
        out.join(" ")
    }
    pub fn load_shape(&mut self, text: &str) -> bool {
        fn read(
            tokens: &mut std::str::SplitWhitespace<'_>,
            ids: &mut [Option<(WindowId, Size)>],
            depth: usize,
        ) -> Option<Node> {
            if depth >= MAX_WINDOWS {
                return None;
            }
            let t = tokens.next()?;
            if t.starts_with(['v', 'h']) {
                let axis = if t.starts_with('v') {
                    Axis::Vertical
                } else {
                    Axis::Horizontal
                };
                let ratio = Ratio::new(t[1..].parse().ok()?)?;
                Some(Node::split(
                    axis,
                    ratio.get(),
                    read(tokens, ids, depth + 1)?,
                    read(tokens, ids, depth + 1)?,
                ))
            } else {
                let (id, size) = ids.get_mut(t.parse::<usize>().ok()?)?.take()?;
                Some(Node::Leaf(id, size))
            }
        }
        let mut ids: Vec<_> = self.tiled.iter().map(|(&k, &v)| Some((k, v))).collect();
        let mut tokens = text.split_whitespace();
        let Some(node) = read(&mut tokens, &mut ids, 0) else {
            return false;
        };
        if tokens.next().is_some() || ids.iter().any(Option::is_some) {
            return false;
        }
        self.root = Some(node);
        true
    }
}
