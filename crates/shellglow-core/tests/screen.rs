// SPDX-License-Identifier: GPL-3.0-only
//! RDP and VNC share the same screen and input boundary.
use shellglow_core::desktop::{Rect, Screen};

#[test]
fn fitting_portrait_and_landscape_desktops_keeps_their_shape_at_fractional_scales() {
    use shellglow_core::desktop::Scaling;
    for (width, height) in [(1920, 1080), (1080, 1920), (1024, 768)] {
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            let pane = (641.0 * dpi, 479.0 * dpi);
            let (w, h) = Scaling::Fit.place((width, height), pane);
            assert!(w <= pane.0 + 0.01 && h <= pane.1 + 0.01);
            assert!((w - pane.0).abs() < 0.01 || (h - pane.1).abs() < 0.01);
            assert!((w / h - f32::from(width) / f32::from(height)).abs() < 0.0001);
        }
    }
}

#[test]
#[ignore = "B1 PR: enable once a refused resize keeps the existing pixel buffer"]
fn rejected_resize_preserves_the_frame_and_pending_damage() {
    let screen = Screen::new(8, 4, 32).unwrap();
    screen.take();
    screen.lock().rgba.fill(42);
    screen.damage(Rect { x: 6, y: 3, width: 8, height: 9 });
    assert!(screen.resize(8, 5).is_err());
    assert_eq!(screen.size(), (8, 4));
    assert_eq!(screen.lock().rgba, vec![42; 128]);
    let changes = screen.take();
    assert!(!changes.resized);
    assert_eq!(changes.damage, [Rect { x: 6, y: 3, width: 2, height: 1 }]);
    assert!(screen.take().is_empty());
}

#[test]
fn pending_damage_is_clipped_and_replaced_by_a_full_resize() {
    let screen = Screen::new(8, 4, 32).unwrap();
    screen.take();
    let edge = Rect { x: 6, y: 3, width: 8, height: 9 };
    screen.damage(edge);
    screen.damage(edge);
    assert_eq!(screen.take().damage, [Rect { x: 6, y: 3, width: 2, height: 1 }]);
    screen.damage(edge);
    screen.resize(4, 8).unwrap();
    let changes = screen.take();
    assert!(changes.resized && changes.damage.is_empty());
    assert!(screen.take().is_empty());
}

#[test]
fn a_lock_wipes_all_pixels_after_repeated_resolution_changes() {
    let screen = Screen::new(1, 1, 4096).unwrap();
    for (width, height) in [(16, 32), (64, 64), (1, 32), (4, 1)] {
        screen.resize(width, height).unwrap();
        assert!(screen.take().resized);
        screen.lock().rgba.fill(123);
        screen.damage(Rect { x: 0, y: 0, width, height });
        screen.wipe();
        let changes = screen.take();
        assert!(changes.resized && changes.damage.is_empty());
        assert_eq!(screen.lock().rgba, [0, 0, 0, 255].repeat(usize::from(width) * usize::from(height)));
        assert!(!screen.changed());
    }
}
