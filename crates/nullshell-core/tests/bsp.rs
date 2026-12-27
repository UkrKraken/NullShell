use nullshell_core::{Axis::*, Gaps, MAX_WINDOWS, Ratio, Rect, Size, WindowId as Id, Workspace};

const MIN: Size = Size {
    width: 10,
    height: 8,
};
const NONE: Gaps = Gaps { inner: 0, outer: 0 };
fn pair() -> Workspace {
    let mut w = Workspace::default();
    assert!(w.insert(Id(1), MIN, None, Vertical, Ratio::HALF));
    assert!(w.insert(Id(2), MIN, Some(Id(1)), Vertical, Ratio::HALF));
    w
}

#[test]
fn empty_single_duplicate_and_root_removal() {
    let mut w = Workspace::default();
    let screen = Rect::new(-800, -20, 0, 580);
    assert!(w.layout(screen, NONE).is_empty());
    assert!(!w.insert(Id(1), MIN, Some(Id(2)), Vertical, Ratio::HALF));
    assert!(w.insert(Id(1), MIN, None, Vertical, Ratio::HALF));
    assert!(!w.insert(Id(1), MIN, Some(Id(1)), Horizontal, Ratio::HALF));
    assert_eq!(
        w.layout(screen, Gaps::default())[0].rect,
        Rect::new(-792, -12, -8, 572)
    );
    assert!(w.remove(Id(1)));
    assert!(!w.remove(Id(1)));
    assert_eq!(w, Workspace::default());
}

#[test]
fn adjacent_split_swap_resize_and_compact() {
    let mut w = pair();
    let screen = Rect::new(-100, 0, 0, 80);
    assert!(w.insert(Id(3), MIN, Some(Id(2)), Horizontal, Ratio::HALF));
    assert!(w.resize(Id(3), Ratio::new(0.25).unwrap()));
    assert!(w.swap(Id(1), Id(3)));
    let tiles = w.layout(screen, NONE);
    assert_eq!(tiles[0].id, Id(3));
    assert_eq!(tiles[1].rect, Rect::new(-50, 0, 0, 20));
    assert_eq!(tiles[2].id, Id(1));
    assert_eq!(tiles[2].rect, Rect::new(-50, 20, 0, 80));
    assert!(w.remove(Id(2)));
    assert_eq!(w.layout(screen, NONE)[1].rect, Rect::new(-50, 0, 0, 80));
    assert!(w.remove(Id(3)));
    assert_eq!(w.layout(screen, NONE)[0].rect, screen);
    assert!(!w.resize(Id(1), Ratio::HALF));
    assert!(!w.swap(Id(1), Id(2)));
}

#[test]
fn floating_is_reversible_and_rejects_invalid_target() {
    let mut w = pair();
    assert!(w.float(Id(2)));
    assert!(!w.float(Id(2)));
    assert_eq!(w.layout(Rect::default(), NONE).len(), 1);
    assert!(!w.retile(Id(2), Some(Id(3)), Horizontal, Ratio::HALF));
    assert!(w.retile(Id(2), Some(Id(1)), Vertical, Ratio::HALF));
    assert_eq!(w, pair());
    assert!(w.float(Id(1)));
    assert!(w.remove(Id(1)));
    assert!(!w.retile(Id(1), Some(Id(2)), Vertical, Ratio::HALF));
}

#[test]
fn ratios_are_finite_and_bounded() {
    for r in [f64::NAN, f64::INFINITY, -1., 0.149, 0.851] {
        assert!(Ratio::new(r).is_none());
    }
    for r in [0.15, 0.5, 0.85] {
        assert_eq!(Ratio::new(r).unwrap().get(), r);
    }
}

#[test]
fn minima_follow_the_window_and_take_priority_over_gaps() {
    let mut w = pair();
    w.remove(Id(2));
    let big = Size {
        width: 85,
        height: 20,
    };
    w.insert(Id(2), big, Some(Id(1)), Vertical, Ratio::HALF);
    w.swap(Id(1), Id(2));
    let tiles = w.layout(Rect::new(0, 0, 100, 20), Gaps::default());
    assert_eq!(tiles[0].rect, Rect::new(2, 0, 87, 20));
    assert_eq!(tiles[1].rect, Rect::new(88, 0, 98, 20));
    assert!(tiles.iter().all(|t| t.fits));
    assert!(
        w.layout(Rect::new(0, 0, 20, 10), NONE)
            .iter()
            .any(|t| !t.fits)
    );
}

#[test]
fn all_tiles_stay_inside_without_overlap_even_when_infeasible() {
    let mut w = pair();
    for id in 3..=9 {
        w.insert(
            Id(id),
            MIN,
            Some(Id(id / 2)),
            if id % 2 == 0 { Vertical } else { Horizontal },
            Ratio::HALF,
        );
    }
    for width in [0, 1, 2, 9, 37, 120, 1920] {
        for height in [0, 1, 3, 16, 57, 1080] {
            for gap in [0, 8, 9999, u32::MAX] {
                let screen = Rect::new(-123, -47, width - 123, height - 47);
                let tiles = w.layout(
                    screen,
                    Gaps {
                        inner: gap,
                        outer: gap,
                    },
                );
                assert_eq!(tiles.len(), 9);
                for (index, tile) in tiles.iter().enumerate() {
                    let a = tile.rect;
                    assert!(screen.left <= a.left && a.left <= a.right && a.right <= screen.right);
                    assert!(screen.top <= a.top && a.top <= a.bottom && a.bottom <= screen.bottom);
                    for other in &tiles[..index] {
                        let b = other.rect;
                        assert!(
                            a.right <= b.left
                                || a.left >= b.right
                                || a.bottom <= b.top
                                || a.top >= b.bottom
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn bounded_chain_and_extreme_coordinates() {
    let mut w = pair();
    for i in 3..=MAX_WINDOWS as u64 {
        assert!(w.insert(Id(i), MIN, Some(Id(1)), Vertical, Ratio::HALF));
    }
    assert!(!w.insert(Id(999), MIN, Some(Id(1)), Vertical, Ratio::HALF));
    let tiles = w.layout(Rect::new(i32::MIN, 0, i32::MAX, 400), NONE);
    assert_eq!(tiles.len(), MAX_WINDOWS);
    assert!(tiles.iter().all(|t| t.fits));
}

#[test]
fn repeated_edits_keep_ids_and_rectangles_stable() {
    let mut w = pair();
    let area = Rect::new(0, 0, 801, 601);
    let baseline = w.layout(area, Gaps::default());
    for _ in 0..100 {
        assert!(w.swap(Id(1), Id(2)));
        assert!(!w.insert(Id(1), MIN, Some(Id(2)), Vertical, Ratio::HALF));
        assert!(w.insert(Id(3), MIN, Some(Id(2)), Horizontal, Ratio::HALF));
        assert!(w.remove(Id(3)));
        assert!(!w.remove(Id(3)));
    }
    assert_eq!(w.layout(area, Gaps::default()), baseline);
}

#[test]
fn directional_neighbors_prefer_shared_edges_on_offset_monitor() {
    use nullshell_core::{Direction::*, neighbor};
    let mut tree = pair();
    tree.insert(Id(3), MIN, Some(Id(2)), Horizontal, Ratio::HALF);
    let tiles = tree.layout(Rect::new(-1920, -300, 0, 780), Gaps::default());
    assert_eq!(neighbor(&tiles, Id(1), Left), None);
    assert_eq!(neighbor(&tiles, Id(1), Right), Some(Id(2)));
    assert_eq!(neighbor(&tiles, Id(2), Down), Some(Id(3)));
    assert_eq!(neighbor(&tiles, Id(3), Up), Some(Id(2)));
    assert_eq!(neighbor(&tiles, Id(3), Left), Some(Id(1)));
    assert_eq!(neighbor(&tiles, Id(99), Up), None);
}

#[test]
fn grow_is_relative_to_selected_child_and_clamps() {
    let mut tree = pair();
    let area = Rect::new(0, 0, 1000, 800);
    assert!(tree.grow(Id(2), 0.1));
    assert_eq!(tree.layout(area, NONE)[1].rect.width(), 600);
    assert!(!tree.grow(Id(1), f64::NAN));
    for _ in 0..100 {
        tree.grow(Id(1), 0.05);
    }
    assert_eq!(tree.layout(area, NONE)[0].rect.width(), 850);
    tree.insert(Id(3), MIN, Some(Id(2)), Horizontal, Ratio::HALF);
    tree.grow(Id(2), -9.);
    let tiles = tree.layout(area, NONE);
    assert_eq!(tiles[0].rect.width(), 850);
    assert_eq!(tiles[1].rect.height(), 120);
}
