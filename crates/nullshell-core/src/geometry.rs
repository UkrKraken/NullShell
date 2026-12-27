use crate::{Axis, Ratio};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub(crate) fn joined(self, axis: Axis, other: Self) -> Self {
        match axis {
            Axis::Vertical => Self {
                width: self.width.saturating_add(other.width),
                height: self.height.max(other.height),
            },
            Axis::Horizontal => Self {
                width: self.width.max(other.width),
                height: self.height.saturating_add(other.height),
            },
        }
    }

    fn span(self, axis: Axis) -> u32 {
        match axis {
            Axis::Vertical => self.width,
            Axis::Horizontal => self.height,
        }
    }
}

/// Half-open physical pixel bounds. Inverted input becomes empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right: right.max(left),
            bottom: bottom.max(top),
        }
    }

    pub fn width(self) -> u32 {
        self.right.abs_diff(self.left)
    }
    pub fn height(self) -> u32 {
        self.bottom.abs_diff(self.top)
    }

    pub fn long_axis(self) -> Axis {
        if self.width() >= self.height() {
            Axis::Vertical
        } else {
            Axis::Horizontal
        }
    }

    pub(crate) fn inset(self, gap: u32, min: Size) -> Self {
        let x = gap.min(self.width().saturating_sub(min.width) / 2);
        let y = gap.min(self.height().saturating_sub(min.height) / 2);
        Self::new(
            self.left.saturating_add_unsigned(x),
            self.top.saturating_add_unsigned(y),
            self.right.saturating_sub_unsigned(x),
            self.bottom.saturating_sub_unsigned(y),
        )
    }

    pub(crate) fn split(
        self,
        axis: Axis,
        ratio: Ratio,
        gap: u32,
        a: Size,
        b: Size,
    ) -> (Self, Self) {
        let length = match axis {
            Axis::Vertical => self.width(),
            Axis::Horizontal => self.height(),
        };
        let (a, b) = (a.span(axis), b.span(axis));
        let total = u64::from(a) + u64::from(b);
        // Preserve minimums before gaps. If even zero gap cannot fit, distribute
        // pixels in proportion to the subtree requirements without overlapping.
        let gap = gap.min(length.saturating_sub(a.saturating_add(b)));
        let room = length - gap;
        let first = if total > u64::from(room) {
            (u64::from(room) * u64::from(a) / total) as u32
        } else {
            ((f64::from(room) * ratio.get()).round() as u32).clamp(a, room - b)
        };
        match axis {
            Axis::Vertical => {
                let x = self.left.saturating_add_unsigned(first);
                (
                    Self { right: x, ..self },
                    Self {
                        left: x.saturating_add_unsigned(gap),
                        ..self
                    },
                )
            }
            Axis::Horizontal => {
                let y = self.top.saturating_add_unsigned(first);
                (
                    Self { bottom: y, ..self },
                    Self {
                        top: y.saturating_add_unsigned(gap),
                        ..self
                    },
                )
            }
        }
    }
}
