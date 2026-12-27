//! Shared display list in DIPs for Direct2D, GDI and the offline SVG example.
use crate::{config::Theme, preview::Preview, strings as s};
use nullshell_core::{MAX_WINDOWS, WindowId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Bounds {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    fn inset(self, n: f32) -> Self {
        Self::new(self.x + n, self.y + n, self.w - 2. * n, self.h - 2. * n)
    }
    fn contains(self, x: f32, y: f32) -> bool {
        self.x <= x && x < self.x + self.w && self.y <= y && y < self.y + self.h
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Button(usize),
    Tile(WindowId),
}
pub enum Shape {
    Box {
        area: Bounds,
        radius: f32,
        color: u32,
    },
    Label {
        area: Bounds,
        text: String,
        size: f32,
        color: u32,
        center: bool,
    },
}
#[derive(Default)]
pub struct Scene {
    pub shapes: Vec<Shape>,
    targets: Vec<(Bounds, Hit)>,
}

struct Colors {
    base: u32,
    layer: u32,
    canvas: u32,
    text: u32,
    muted: u32,
    accent: u32,
    tint: u32,
    edge: u32,
    warn: u32,
}

impl Theme {
    fn colors(self) -> Colors {
        match self {
            Self::Dark => Colors {
                base: 0x15171D,
                layer: 0x242731,
                canvas: 0x101117,
                text: 0xE6E9F2,
                muted: 0xA0A7B5,
                accent: 0xA5A8E8,
                tint: 0x32354F,
                edge: 0x474B60,
                warn: 0xE5B979,
            },
            Self::Light => Colors {
                base: 0xEEF0F5,
                layer: 0xFFFFFF,
                canvas: 0xD9DEEA,
                text: 0x1A2130,
                muted: 0x515A71,
                accent: 0x484E90,
                tint: 0xD7DBFF,
                edge: 0xA9B0C8,
                warn: 0x8C4C05,
            },
        }
    }
}

pub struct View<'a> {
    pub preview: &'a Preview,
    pub theme: Theme,
    pub monitor: usize,
    pub monitors: usize,
    pub hover: Option<Hit>,
}

impl Scene {
    /// Cycle through only tiles large enough to be rendered and selected.
    pub fn step_tile(&self, current: Option<Hit>, backwards: bool) -> Option<Hit> {
        let tiles = self
            .targets
            .iter()
            .filter_map(|(_, hit)| matches!(hit, Hit::Tile(_)).then_some(*hit));
        fn advance(
            mut iter: impl Iterator<Item = Hit> + Clone,
            current: Option<Hit>,
        ) -> Option<Hit> {
            let first = iter.clone().next();
            iter.find(|hit| Some(*hit) == current);
            iter.next().or(first)
        }
        if backwards {
            advance(tiles.rev(), current)
        } else {
            advance(tiles, current)
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.targets
            .iter()
            .find(|(a, _)| a.contains(x, y))
            .map(|(_, h)| *h)
    }
    fn panel(&mut self, area: Bounds, radius: f32, color: u32) {
        self.shapes.push(Shape::Box {
            area,
            radius,
            color,
        });
    }
    fn label(
        &mut self,
        area: Bounds,
        text: impl Into<String>,
        size: f32,
        color: u32,
        center: bool,
    ) {
        self.shapes.push(Shape::Label {
            area,
            text: text.into(),
            size,
            color,
            center,
        });
    }

    pub fn build(view: View<'_>, width: f32, height: f32) -> Self {
        let mut scene = Self::default();
        let c = view.theme.colors();
        let p = view.preview;
        let a = p.display.area;
        let b = Bounds::new;
        scene.panel(b(0., 0., width, height), 0., c.base);
        if width < 520. || height < 340. {
            scene.label(b(0., 0., width, height), s::TITLE, 14., c.text, true);
            return scene;
        }
        // Split-pane emblem shared with the notification icon.
        scene.panel(b(22., 22., 11., 24.), 3., c.accent);
        scene.panel(b(36., 22., 10., 10.), 3., c.text);
        scene.panel(b(36., 35., 10., 11.), 3., c.accent);
        scene.label(b(58., 12., 155., 42.), s::NAME, 23., c.text, false);
        scene.panel(b(width - 162., 20., 140., 28.), 14., c.tint);
        scene.label(
            b(width - 162., 20., 140., 28.),
            s::BADGE,
            13.,
            c.accent,
            true,
        );
        let source = if p.demo {
            s::DEMO.to_owned()
        } else {
            format!("{} {} / {}", s::MONITOR, view.monitor + 1, view.monitors)
        };
        scene.label(
            b(22., 56., width - 158., 26.),
            format!(
                "{}    ·    {} × {} {}    ·    {}%",
                source,
                a.width(),
                a.height(),
                s::UNIT,
                (u64::from(p.display.dpi) * 100 + 48) / 96
            ),
            14.,
            c.muted,
            false,
        );
        scene.label(
            b(width - 130., 56., 108., 26.),
            format!("{}  {}", s::COUNT, p.display.count),
            14.,
            c.text,
            true,
        );
        let canvas = b(20., 94., width - 40., height - 204.);
        scene.panel(canvas, 12., c.canvas);
        if p.tiles.is_empty() || a.width() == 0 || a.height() == 0 {
            scene.label(canvas, s::EMPTY, 16., c.muted, true);
        } else {
            let k = ((canvas.w - 12.) / a.width() as f32).min((canvas.h - 12.) / a.height() as f32);
            let left = (width - k * a.width() as f32) / 2.;
            let top = canvas.y + (canvas.h - k * a.height() as f32) / 2.;
            for t in &p.tiles {
                let r = t.rect;
                let rect = b(
                    left + r.left.abs_diff(a.left) as f32 * k,
                    top + r.top.abs_diff(a.top) as f32 * k,
                    r.width() as f32 * k,
                    r.height() as f32 * k,
                );
                if rect.w < 3. || rect.h < 3. {
                    continue;
                }
                let hit = Hit::Tile(t.id);
                let active = p.selected == Some(t.id) || view.hover == Some(hit);
                let accent = if !t.fits {
                    c.warn
                } else if active {
                    c.accent
                } else {
                    c.edge
                };
                let radius = 9_f32.min(rect.w.min(rect.h) / 3.);
                scene.panel(rect, radius, accent);
                scene.panel(
                    rect.inset(1.),
                    (radius - 1.).max(0.),
                    if active { c.tint } else { c.layer },
                );
                if p.tiles.len() > 1 {
                    scene.targets.push((rect, hit));
                }
                if rect.w >= 36. && rect.h >= 26. {
                    let large = rect.w >= 115. && rect.h >= 76.;
                    let mid = rect.y + rect.h / 2.;
                    scene.label(
                        b(
                            rect.x,
                            mid - if large { 32. } else { 12. },
                            rect.w,
                            if large { 36. } else { 24. },
                        ),
                        format!("{:02}", t.id.0),
                        if large { 26. } else { 14. },
                        if t.fits { c.accent } else { c.warn },
                        true,
                    );
                    if large {
                        scene.label(
                            b(rect.x, mid + 5., rect.w, 22.),
                            format!("{} × {}", r.width(), r.height()),
                            14.,
                            c.muted,
                            true,
                        );
                    }
                }
            }
        }
        let (hint, color) = if p.display.count > MAX_WINDOWS {
            (s::LIMIT, c.warn)
        } else if p.tiles.iter().any(|t| !t.fits) {
            (s::SMALL, c.warn)
        } else if p.selected.is_some() {
            (s::SELECT, c.accent)
        } else if p.tiles.len() > 1 {
            (s::HINT, c.muted)
        } else {
            (s::STATIC, c.muted)
        };
        scene.label(
            b(22., height - 106., width - 44., 34.),
            hint,
            13.,
            color,
            false,
        );
        let buttons: &[usize] = if view.monitors > 1 {
            &[0, 1, 2, 3]
        } else {
            &[0, 1, 3]
        };
        let step = (width - 32.) / buttons.len() as f32;
        for (i, &id) in buttons.iter().enumerate() {
            let rect = b(20. + step * i as f32, height - 60., step - 8., 40.);
            let hit = Hit::Button(id);
            let hot = view.hover == Some(hit);
            let on = (id == 1 && p.demo) || (id == 0 && !p.demo);
            scene.panel(
                rect,
                9.,
                if hot {
                    c.accent
                } else if on {
                    c.tint
                } else {
                    c.layer
                },
            );
            scene.label(
                rect,
                s::BUTTONS[id],
                14.,
                if hot {
                    c.base
                } else if on {
                    c.accent
                } else {
                    c.text
                },
                true,
            );
            scene.targets.push((rect, hit));
        }
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_cycles_only_tiles_in_both_directions() {
        let p = Preview::new(crate::preview::Display::example(), true, Default::default());
        let scene = Scene::build(
            View {
                preview: &p,
                theme: Theme::Dark,
                monitor: 0,
                monitors: 1,
                hover: None,
            },
            768.,
            576.,
        );
        let tile = |n| Some(Hit::Tile(WindowId(n)));
        assert_eq!(scene.step_tile(None, false), tile(1));
        assert_eq!(scene.step_tile(tile(1), true), tile(3));
        assert_eq!(scene.step_tile(tile(3), false), tile(1));
        assert_eq!(scene.step_tile(tile(3), true), tile(2));
        assert_eq!(scene.step_tile(Some(Hit::Button(1)), true), tile(3));
        assert_eq!(Scene::default().step_tile(None, false), None);
    }

    #[test]
    fn visible_buttons_and_cells_match_hit_targets() {
        let p = Preview::new(crate::preview::Display::example(), true, Default::default());
        for theme in [Theme::Light, Theme::Dark] {
            for monitors in [1, 2] {
                let scene = Scene::build(
                    View {
                        preview: &p,
                        theme,
                        monitor: 0,
                        monitors,
                        hover: None,
                    },
                    560.,
                    360.,
                );
                assert_eq!(scene.targets.len(), 5 + monitors);
                for (r, hit) in &scene.targets {
                    assert_eq!(Some(*hit), scene.hit(r.x + r.w / 2., r.y + r.h / 2.));
                    assert!(r.x >= 0. && r.y >= 0. && r.x + r.w <= 560. && r.y + r.h <= 360.);
                }
                assert_eq!(scene.hit(0., 0.), None);
            }
        }
    }
}
