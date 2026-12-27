//! A snapshot is intentionally anonymous and cannot be used to move a window.
use crate::config::{Config, pixels};
use nullshell_core::{MAX_WINDOWS, Rect, Size, Tile, WindowId, Workspace};

#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub area: Rect,
    pub dpi: u32,
    pub count: usize,
}

impl Display {
    pub fn example() -> Self {
        Self {
            area: Rect::new(0, 0, 1920, 1040),
            dpi: 96,
            count: 3,
        }
    }
}

pub struct Preview {
    pub display: Display,
    pub demo: bool,
    pub selected: Option<WindowId>,
    pub tiles: Vec<Tile>,
    config: Config,
    tree: Workspace,
    previous: Option<Workspace>,
}

impl Preview {
    pub fn new(display: Display, demo: bool, config: Config) -> Self {
        let mut tree = Workspace::default();
        let mut tiles: Vec<Tile> = Vec::new();
        let min = Size {
            width: pixels(160, display.dpi),
            height: pixels(96, display.dpi),
        };
        let gaps = config.gaps(display.dpi);
        for id in 1..=display.count.min(MAX_WINDOWS) {
            // Last on ties, so the three-window example keeps the left pane intact.
            let target = tiles
                .iter()
                .max_by_key(|t| u64::from(t.rect.width()) * u64::from(t.rect.height()));
            let axis = config.axis(target.map_or(display.area, |t| t.rect));
            tree.insert(
                WindowId(id as u64),
                min,
                target.map(|t| t.id),
                axis,
                config.ratio,
            );
            tiles = tree.layout(display.area, gaps);
        }
        Self {
            display,
            demo,
            config,
            tree,
            tiles,
            selected: None,
            previous: None,
        }
    }

    fn update(&mut self) {
        self.tiles = self
            .tree
            .layout(self.display.area, self.config.gaps(self.display.dpi));
    }

    pub fn select(&mut self, id: WindowId) {
        if !self.tiles.iter().any(|t| t.id == id) {
            return;
        }
        if let Some(first) = self.selected.take() {
            if first != id {
                self.previous = Some(self.tree.clone());
                self.tree.swap(first, id);
                self.update();
            }
        } else {
            self.selected = Some(id);
        }
    }

    pub fn cancel(&mut self) {
        if self.selected.take().is_none()
            && let Some(tree) = self.previous.take()
        {
            self.tree = tree;
            self.update();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balanced_dry_run_and_cancel() {
        let mut view = Preview::new(Display::example(), true, Config::default());
        let before = view.tiles.clone();
        assert_eq!(before[0].rect, Rect::new(8, 8, 956, 1032));
        assert_eq!(before[1].rect, Rect::new(964, 8, 1912, 516));
        view.select(WindowId(1));
        view.cancel();
        assert_eq!(view.selected, None);
        view.select(WindowId(2));
        view.select(WindowId(3));
        assert_ne!(view.tiles, before);
        view.cancel();
        view.cancel();
        assert_eq!(view.tiles, before);
    }

    #[test]
    fn manual_split_on_offset_display() {
        let cfg =
            Config::parse(&crate::config::DEFAULT.replace("automatic", "horizontal")).unwrap();
        let display = Display {
            area: Rect::new(-1600, -50, 0, 900),
            dpi: 144,
            count: 2,
        };
        let view = Preview::new(display, false, cfg);
        assert_eq!(view.tiles[0].rect, Rect::new(-1588, -38, -12, 419));
        assert_eq!(view.tiles[1].rect.top, 431);
    }
}
